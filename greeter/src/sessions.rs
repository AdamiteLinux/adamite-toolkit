//! Wayland sessions from /usr/share/wayland-sessions.

use std::path::Path;

use gtk::glib;

const GROUP: &str = "Desktop Entry";

#[derive(Debug, PartialEq)]
pub struct Session {
    /// File name without `.desktop`.
    pub id: String,
    pub name: String,
    pub cmd: Vec<String>,
    /// Ready for XDG_CURRENT_DESKTOP. Can be empty.
    pub desktops: String,
}

impl Session {
    pub fn env(&self) -> Vec<String> {
        let mut env = vec![
            "XDG_SESSION_TYPE=wayland".to_owned(),
            format!("XDG_SESSION_DESKTOP={}", self.id),
        ];
        if !self.desktops.is_empty() {
            env.push(format!("XDG_CURRENT_DESKTOP={}", self.desktops));
        }
        env
    }
}

/// The usable sessions, by name. Damaged files are skipped.
pub fn load(dir: &Path) -> Vec<Session> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut sessions: Vec<_> = files.filter_map(|file| parse(&file.path())).collect();
    sessions.sort_by_key(|s| s.name.to_lowercase());
    sessions
}

fn parse(path: &Path) -> Option<Session> {
    if path.extension()? != "desktop" {
        return None;
    }
    let file = glib::KeyFile::new();
    file.load_from_file(path, glib::KeyFileFlags::NONE).ok()?;
    let is_true = |key| file.boolean(GROUP, key).unwrap_or(false);
    if is_true("Hidden") || is_true("NoDisplay") {
        return None;
    }
    if let Ok(program) = file.string(GROUP, "TryExec") {
        glib::find_program_in_path(program.as_str())?;
    }
    let name = file.locale_string(GROUP, "Name", None).ok()?.to_string();
    let exec = file.string(GROUP, "Exec").ok()?;
    let desktops = file.string_list(GROUP, "DesktopNames").ok();
    Some(Session {
        id: path.file_stem()?.to_str()?.to_owned(),
        cmd: parse_exec(&exec, &name, path.to_str()?)?,
        name,
        desktops: desktops
            .map(|list| {
                list.iter()
                    .map(|d| d.as_str())
                    .collect::<Vec<_>>()
                    .join(":")
            })
            .unwrap_or_default(),
    })
}

/// Splits `Exec` and fills in its field codes. Those for files, URLs and icons have no value here.
fn parse_exec(exec: &str, name: &str, path: &str) -> Option<Vec<String>> {
    let mut cmd = Vec::new();
    for arg in glib::shell_parse_argv(exec).ok()? {
        let arg = arg.into_string().ok()?;
        let mut filled = String::new();
        let mut chars = arg.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                filled.push(c);
                continue;
            }
            match chars.next()? {
                '%' => filled.push('%'),
                'c' => filled.push_str(name),
                'k' => filled.push_str(path),
                _ => {}
            }
        }
        if !filled.is_empty() || arg.is_empty() {
            cmd.push(filled);
        }
    }
    (!cmd.is_empty()).then_some(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec() {
        let parse = |exec| parse_exec(exec, "My Desktop", "/s/my.desktop");
        let cmd = |args: &[&str]| Some(args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(parse("niri-session"), cmd(&["niri-session"]));
        assert_eq!(
            parse(r#"run "two words" "a\"b\$c" """#),
            cmd(&["run", "two words", "a\"b$c", ""])
        );
        assert_eq!(
            parse("run %U %i --name=%c --file=%k 100%%"),
            cmd(&["run", "--name=My Desktop", "--file=/s/my.desktop", "100%"])
        );
        assert_eq!(parse("run; rm $(id)"), cmd(&["run;", "rm", "$(id)"]));
        for bad in ["", "   ", "run \"open", "run %", "%f"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn files() {
        let dir = std::env::temp_dir().join(format!("sessions-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let entry = "[Desktop Entry]\nType=Application\n";
        for (file, text) in [
            (
                "labwc.desktop",
                "Name=labwc\nExec=labwc\nDesktopNames=labwc;wlroots\n",
            ),
            (
                "hyprland.desktop",
                "Name=Hyprland\nTryExec=sh\nExec=/usr/bin/start-hyprland\n",
            ),
            ("hidden.desktop", "Name=A\nExec=a\nHidden=true\n"),
            ("nodisplay.desktop", "Name=A\nExec=a\nNoDisplay=true\n"),
            ("gone.desktop", "Name=A\nExec=a\nTryExec=/no/such/program\n"),
            ("noexec.desktop", "Name=A\n"),
            ("noname.desktop", "Exec=a\n"),
            ("readme.txt", "Name=A\nExec=a\n"),
        ] {
            std::fs::write(dir.join(file), format!("{entry}{text}")).unwrap();
        }
        std::fs::write(dir.join("damaged.desktop"), b"\xff\xfe[[[\0").unwrap();
        let sessions = load(&dir);
        std::fs::remove_dir_all(&dir).unwrap();

        let ids: Vec<_> = sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["hyprland", "labwc"]);
        assert_eq!(sessions[0].env().len(), 2);
        assert_eq!(
            sessions[1].env(),
            [
                "XDG_SESSION_TYPE=wayland",
                "XDG_SESSION_DESKTOP=labwc",
                "XDG_CURRENT_DESKTOP=labwc:wlroots"
            ]
        );
        assert!(load(Path::new("/no/such/folder")).is_empty());
    }
}
