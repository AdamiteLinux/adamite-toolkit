use serde_json::Value;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, fs, io};

const SPACE: &str = "fedora";
const BAZAAR: &str = "io.github.kolunmi.Bazaar";
const SDK: &str = "adamite-hyprland-plugin-sdk";
const SDK_IDENTITY: &str = "/usr/share/adamite-hyprland-plugin-sdk/hyprland-version.json";
// shortcut: placeholder folder name, rename once the Space build backend settles on one
const BUILD_DIR: &str = "HyprpmBuilds";
const INFO: &str = "/var/lib/spaces/fedora/info.json";
// The signed Adamite package repo the SDK comes from (same as adamite-pkgs/lutvzn-packages.repo).
const REPO_FILE: &str = "/etc/yum.repos.d/lutvzn-packages.repo";
const REPO: &str = "[lutvzn-packages]
name=lutvzn packages
baseurl=https://pkgs.adamite.org/fedora/$releasever/$basearch/
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=https://pkgs.adamite.org/RPM-GPG-KEY-lutvzn-packages
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["check", "hyprpm"] => check(),
        ["setup", "hyprpm"] => match setup() {
            Ok(()) => ExitCode::SUCCESS,
            Err(()) => ExitCode::FAILURE,
        },
        ["install", "bazaar"] => install_bazaar(),
        _ => {
            eprintln!(
                "usage: adamite check hyprpm\n       adamite setup hyprpm\n       adamite install bazaar"
            );
            ExitCode::from(2)
        }
    }
}

/// Installs Bazaar from Flathub for every user, or updates it. Flatpak asks polkit, which lets
/// administrators through without a password.
fn install_bazaar() -> ExitCode {
    let status = Command::new("flatpak")
        .args([
            "install",
            "--system",
            "-y",
            "--or-update",
            "flathub",
            BAZAAR,
        ])
        .status();
    match status {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("adamite: can't run flatpak: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Read-only: reports problems and the fix, never changes the host or the Space.
fn check() -> ExitCode {
    let host = report("Host Hyprland", host_hyprland());
    let info = space_info();
    report(
        "Space",
        info.as_ref()
            .map(|_| format!("'{SPACE}' exists"))
            .map_err(String::clone),
    );
    let (Some(host), Ok(info)) = (host, info) else {
        return ExitCode::FAILURE;
    };
    let results = [
        report("Space release", release_check(&info, &host.fedora)).is_some(),
        report("Shared build folder", folder_check(&info)).is_some(),
        report("Plugin SDK", sdk_check(&host)).is_some(),
    ];
    if results.iter().all(|&ok| ok) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Fixes what `check` reports, one step at a time. Every change goes through an
/// interactive spaces wizard or dnf prompt, so the user sees and confirms it.
fn setup() -> Result<(), ()> {
    let host = report("Host Hyprland", host_hyprland()).ok_or(())?;
    let fedora = &host.fedora;

    // Create the folder first so the spaces wizards offer it for sharing.
    let dir = home().map(|h| h.join(BUILD_DIR));
    report(
        "Build folder",
        dir.and_then(|d| {
            fs::create_dir_all(&d)
                .map(|_| format!("~/{BUILD_DIR}"))
                .map_err(|e| e.to_string())
        }),
    )
    .ok_or(())?;

    if !Path::new(INFO).exists() {
        println!(
            "\nNo '{SPACE}' Space yet. Opening `spaces create {SPACE}`:\n  \
             - choose Fedora {fedora}\n  - under home folders, share {BUILD_DIR}\n"
        );
        report(
            "Create Space",
            interactive(Command::new("spaces").args(["create", SPACE, "--no-enable"])),
        )
        .ok_or(())?;
    }
    let mut info = space_info().map_err(|e| println!("FAIL  Space: {e}"))?;
    println!("ok    Space: '{SPACE}' exists");
    report("Space release", release_check(&info, fedora)).ok_or(())?;

    if !shared_in_info(&info, uid()) {
        println!(
            "\n~/{BUILD_DIR} is not shared with the Space. Opening `spaces configure {SPACE}`:\n  - under home folders, share {BUILD_DIR}\n"
        );
        report(
            "Configure Space",
            interactive(Command::new("spaces").args(["configure", SPACE])),
        )
        .ok_or(())?;
        info = space_info().map_err(|e| println!("FAIL  Space: {e}"))?;
    }
    report("Shared build folder", folder_check(&info)).ok_or(())?;

    if sdk_check(&host).is_err() {
        let pkg = format!("{SDK}-{}", host.vr);
        println!(
            "\nInstalling {pkg} in the Space as root (asks for your password, then dnf asks to confirm):\n"
        );
        let script = r#"set -e; [ -f "$1" ] || printf '%s' "$2" > "$1"; dnf install --setopt=install_weak_deps=False "$3""#;
        // `spaces enter` always exits 0; the sdk_check below is what tells whether it worked.
        let _ = interactive(Command::new("spaces").args([
            "enter", "--root", SPACE, "--", "sh", "-c", script, "sh", REPO_FILE, REPO, &pkg,
        ]));
    }
    report("Plugin SDK", sdk_check(&host)).ok_or(())?;

    println!(
        "\nhyprpm is set up. Add plugins with `hyprpm add <repo>`, or rebuild with `hyprpm update`."
    );
    Ok(())
}

fn report<T: std::fmt::Display>(name: &str, result: Result<T, String>) -> Option<T> {
    match result {
        Ok(v) => {
            println!("ok    {name}: {v}");
            Some(v)
        }
        Err(e) => {
            println!("FAIL  {name}: {e}");
            None
        }
    }
}

struct Hyprland {
    vr: String,
    arch: String,
    fedora: String,
}

impl std::fmt::Display for Hyprland {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "{} {} (built for Fedora {})",
            self.vr, self.arch, self.fedora
        )
    }
}

fn host_hyprland() -> Result<Hyprland, String> {
    let out =
        run(Command::new("rpm").args(["-q", "--qf", "%{VERSION}-%{RELEASE} %{ARCH}", "hyprland"]))
            .map_err(|e| format!("Hyprland RPM not found: {e}"))?;
    let (vr, arch) = out
        .split_once(' ')
        .ok_or(format!("unexpected rpm output: {out}"))?;
    let fedora = fedora_of(vr).ok_or(format!("no .fcNN tag in Hyprland release {vr}"))?;
    Ok(Hyprland {
        vr: vr.into(),
        arch: arch.into(),
        fedora,
    })
}

/// "0.57.2-1.fc45" -> "45"
fn fedora_of(vr: &str) -> Option<String> {
    let (_, after) = vr.rsplit_once(".fc")?;
    let n: String = after.chars().take_while(char::is_ascii_digit).collect();
    (!n.is_empty()).then_some(n)
}

// Read the state file spaces itself uses; `spaces enter` would create a missing Space.
fn space_info() -> Result<Value, String> {
    let path = INFO;
    let text = fs::read_to_string(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => {
            format!("no '{SPACE}' Space. Run `adamite setup hyprpm` to create and set it up")
        }
        _ => format!("cannot read {path}: {e}"),
    })?;
    let info: Value = serde_json::from_str(&text).map_err(|e| format!("invalid {path}: {e}"))?;
    if info["distribution"]["id"] != "fedora" {
        return Err(format!("'{SPACE}' Space is not a Fedora Space"));
    }
    Ok(info)
}

fn release_check(info: &Value, want: &str) -> Result<String, String> {
    match info["distribution"]["version"].as_str() {
        Some(got) if got == want => Ok(format!("Fedora {got}")),
        got => Err(format!(
            "'{SPACE}' Space is Fedora {}, but Hyprland is built for Fedora {want}. \
             Upgrade that Space or create a separate Fedora {want} Space; this tool will not replace it",
            got.unwrap_or("unknown")
        )),
    }
}

fn shared_in_info(info: &Value, uid: u32) -> bool {
    info["permissions"]["users"][uid.to_string()]["permissions"]["home"]
        .as_array()
        .is_some_and(|home| home.iter().any(|n| n == BUILD_DIR))
}

fn home() -> Result<PathBuf, String> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("HOME is not set".into())
}

fn uid() -> u32 {
    fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(u32::MAX)
}

fn folder_check(info: &Value) -> Result<String, String> {
    let dir = home()?.join(BUILD_DIR);
    let share_hint = format!("run `spaces configure {SPACE}` and share {BUILD_DIR}");
    if !dir.is_dir() {
        return Err(format!(
            "~/{BUILD_DIR} does not exist. Run `mkdir ~/{BUILD_DIR}`, then {share_hint}"
        ));
    }
    if !shared_in_info(info, uid()) {
        return Err(format!(
            "~/{BUILD_DIR} is not shared with the Space; {share_hint}"
        ));
    }
    // Prove it is the same folder on both sides: write here, look for it in the Space.
    let probe = format!(".toolkit-probe-{}", std::process::id());
    fs::write(dir.join(&probe), b"").map_err(|e| format!("~/{BUILD_DIR} is not writable: {e}"))?;
    let seen = space_run(&[
        "sh",
        "-c",
        r#"test -f "$HOME/$1/$2" && test -w "$HOME/$1""#,
        "sh",
        BUILD_DIR,
        &probe,
    ]);
    let _ = fs::remove_file(dir.join(&probe));
    seen.map(|_| format!("~/{BUILD_DIR}")).map_err(|e| {
        format!("~/{BUILD_DIR} is not visible or writable inside the Space ({e}); {share_hint}")
    })
}

fn sdk_check(host: &Hyprland) -> Result<String, String> {
    let install = format!(
        "install it with `spaces enter --root {SPACE} -- dnf install {SDK}-{}` (needs the signed Adamite repo in the Space)",
        host.vr
    );
    let got = space_run(&["rpm", "-q", "--qf", "%{VERSION}-%{RELEASE} %{ARCH}", SDK])
        .map_err(|_| format!("{SDK} is not installed in the Space; {install}"))?;
    // Only the ABI decides whether plugins load; a rebuild with a new release but the same ABI is fine.
    if !got.ends_with(&format!(" {}", host.arch)) {
        return Err(format!("found {SDK} {got}, need {}; {install}", host.arch));
    }
    let sdk_abi = abi_hash(&space_run(&["cat", SDK_IDENTITY])?)
        .map_err(|e| format!("{SDK} identity file {SDK_IDENTITY}: {e}; reinstall {SDK}"))?;
    let host_abi = abi_hash(&run(Command::new("Hyprland").arg("--version-json"))?)
        .map_err(|e| format!("installed Hyprland identity: {e}"))?;
    if sdk_abi != host_abi {
        return Err(format!(
            "{SDK} {got} was built with ABI {sdk_abi}, but the installed Hyprland reports {host_abi}; {install}"
        ));
    }
    Ok(format!("{got}, same ABI as the installed Hyprland"))
}

/// The "abiHash" field of `Hyprland --version-json`, which hyprpm uses for plugin ABI checks.
fn abi_hash(json: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    match v["abiHash"].as_str() {
        Some(h) if !h.is_empty() => Ok(h.to_string()),
        _ => Err("no abiHash".into()),
    }
}

// `spaces enter` always exits 0, so the guest prints its real exit status as the last line.
fn space_run(args: &[&str]) -> Result<String, String> {
    let out = run(Command::new("spaces")
        .args([
            "enter",
            SPACE,
            "--",
            "sh",
            "-c",
            r#""$@"; s=$?; printf '\n%s\n' "$s""#,
            "sh",
        ])
        .args(args))?;
    guest_status(&out)
}

fn guest_status(out: &str) -> Result<String, String> {
    let (body, status) = out.rsplit_once('\n').unwrap_or(("", out));
    match status.trim().parse::<i32>() {
        Ok(0) => Ok(body.trim().to_string()),
        Ok(_) => Err(body.trim().to_string()),
        Err(_) => Err(format!("could not run the command in the Space: {out}")),
    }
}

/// Runs a command on the user's terminal, for wizards and password prompts.
fn interactive(cmd: &mut Command) -> Result<String, String> {
    let status = cmd
        .status()
        .map_err(|e| format!("{:?}: {e}", cmd.get_program()))?;
    if status.success() {
        Ok("done".into())
    } else {
        Err(format!("{:?} {status}", cmd.get_program()))
    }
}

fn run(cmd: &mut Command) -> Result<String, String> {
    let out = cmd
        .output()
        .map_err(|e| format!("{:?}: {e}", cmd.get_program()))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(format!("{} {}", stdout, stderr.trim()).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fedora_tag() {
        assert_eq!(fedora_of("0.57.2-1.fc45").as_deref(), Some("45"));
        assert_eq!(
            fedora_of("0.0.0+git.325-1.fc45.ludos").as_deref(),
            Some("45")
        );
        assert_eq!(fedora_of("0.57.2-1.el9"), None);
    }

    #[test]
    fn release() {
        let info = json!({"distribution": {"id": "fedora", "version": "44"}});
        assert!(release_check(&info, "45").is_err());
        assert!(release_check(&info, "44").is_ok());
        assert!(release_check(&json!({}), "45").is_err());
    }

    #[test]
    fn guest_exit_status() {
        assert_eq!(
            guest_status("0.57.2-1.fc45 x86_64\n0"),
            Ok("0.57.2-1.fc45 x86_64".into())
        );
        assert_eq!(guest_status("0"), Ok("".into()));
        assert_eq!(
            guest_status("package x is not installed\n\n1"),
            Err("package x is not installed".into())
        );
        assert!(guest_status("").is_err());
    }

    #[test]
    fn abi() {
        assert_eq!(
            abi_hash(r#"{"commit":"x","abiHash":"x_aq_0.15"}"#),
            Ok("x_aq_0.15".into())
        );
        assert!(abi_hash(r#"{"abiHash":""}"#).is_err());
        assert!(abi_hash("not json").is_err());
    }

    #[test]
    fn shared_folder() {
        let info = json!({"permissions": {"users": {"5997": {"permissions": {"home": ["Projects", BUILD_DIR]}}}}});
        assert!(shared_in_info(&info, 5997));
        assert!(!shared_in_info(&info, 1000));
        assert!(!shared_in_info(&json!({}), 5997));
    }
}
