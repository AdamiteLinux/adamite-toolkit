//! Runs the launcher scripts with pretend programs in place of the real ones.
use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

/// An empty folder with these programs in it, and a `PATH` that finds them first.
fn programs(name: &str, scripts: &[(&str, &str)]) -> (PathBuf, String) {
    let dir = env::temp_dir().join(format!("adamite-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    for (name, script) in scripts {
        fs::write(dir.join(name), format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", dir.display(), env::var("PATH").unwrap());
    (dir, path)
}

#[test]
fn scale_fits_the_screen() {
    let wlr_randr = "[ $# = 0 ] && echo \"$SCREEN\" || echo \"$@\"";
    let (dir, path) = programs(
        "scale",
        &[("wlr-randr", wlr_randr), ("yes", "echo waiting")],
    );
    for (size, mode, scale) in [
        ("155x87", "1920x1080", Some(2)),  // 7 inches
        ("340x190", "1920x1080", None),    // a laptop
        ("597x336", "3840x2160", None),    // 27 inches
        ("344x194", "3840x2160", Some(2)), // a 4K laptop
        ("155x87", "1280x720", None),      // too few pixels to scale
        ("160x90", "3840x2160", None),     // a shape, not a size
        ("0x0", "1920x1080", None),
    ] {
        let screen = format!(
            "eDP-1 \"A screen\"\n  Physical size: {size} mm\n  Enabled: yes\n  Modes:\n    \
             640x480 px, 60.0 Hz\n    {mode} px, 120.0 Hz (preferred, current)\n  Scale: 1.0"
        );
        let out = Command::new("sh")
            .arg("data/adamite-greeter-screen")
            .env("PATH", &path)
            .env("SCREEN", screen)
            .env("WAYLAND_DISPLAY", "wayland-7")
            .output()
            .unwrap();
        let set = scale.map_or(String::new(), |s| format!("--output eDP-1 --scale {s}\n"));
        let out = String::from_utf8(out.stdout).unwrap();
        assert_eq!(out, set + "wayland-7\nwaiting\n", "{size} mm, {mode}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cage_gets_the_keyboard_layout() {
    let cage = "echo \"$XKB_DEFAULT_LAYOUT/$XKB_DEFAULT_MODEL/$XKB_DEFAULT_VARIANT/$XKB_DEFAULT_OPTIONS\"; exec yes";
    let (dir, path) = programs("layout", &[("cage", cage), ("adamite-greeter", "head -n1")]);
    let xorg = |layout| {
        format!(
            "# Read by localed\nSection \"InputClass\"\n        Identifier \"system-keyboard\"\n        \
             MatchIsKeyboard \"on\"\n        Option \"XkbLayout\" \"{layout}\"\n        \
             Option \"XkbVariant\" \",nodeadkeys\"\nEndSection\n"
        )
    };
    for (vconsole, xorg, expected) in [
        (None, None, "///"),
        // As localectl writes it. It wins over the other file.
        (
            Some(
                "KEYMAP=br-abnt2\nXKBLAYOUT=br\nXKBMODEL=abnt2\nXKBOPTIONS=\"terminate:ctrl_alt_bksp\"\n",
            ),
            Some(xorg("us")),
            "br/abnt2//terminate:ctrl_alt_bksp",
        ),
        // As the installer writes them.
        (
            Some("KEYMAP=\"de\"\nFONT=\"eurlatgr\"\n"),
            Some(xorg("us,de")),
            "us,de//,nodeadkeys/",
        ),
        // Cage would do without a keyboard if one of these didn't exist.
        (Some("XKBLAYOUT=zz\nXKBMODEL=abnt2"), None, "///"),
        (
            Some("XKBLAYOUT=zz"),
            Some(xorg("us,de")),
            "us,de//,nodeadkeys/",
        ),
        (Some("XKBLAYOUT=us,br\nXKBVARIANT=,nothing"), None, "///"),
        (
            Some("XKBLAYOUT=us\nXKBVARIANT=alt-intl"),
            None,
            "us//alt-intl/",
        ),
        // Damaged files change nothing, and nothing in them runs.
        (
            Some("XKBLAYOUT=$(echo us)\nXKBMODEL=a b\nif ((\n\""),
            None,
            "///",
        ),
    ] {
        let script = fs::read_to_string("data/adamite-greeter-session").unwrap();
        let (a, b) = (dir.join("vconsole.conf"), dir.join("00-keyboard.conf"));
        for (file, text) in [(&a, vconsole.map(String::from)), (&b, xorg)] {
            let _ = fs::remove_file(file);
            if let Some(text) = text {
                fs::write(file, text).unwrap();
            }
        }
        let script = script
            .replace("/etc/vconsole.conf", a.to_str().unwrap())
            .replace("/etc/X11/xorg.conf.d/00-keyboard.conf", b.to_str().unwrap());
        let out = Command::new("sh")
            .arg("-c")
            .arg(script)
            .env("PATH", &path)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap().trim_end(), expected);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cage_only_skips_the_graphics_driver_with_one_card() {
    // The pretend greeter prints what Cage said first, then ends, as after a login.
    let cage = "echo \"$* $WLR_RENDERER $WLR_DRM_DEVICES\"; exec yes";
    let (dir, path) = programs("cards", &[("cage", cage), ("adamite-greeter", "head -n1")]);
    for (n, (screens, chosen)) in [
        ("card1-eDP-1=connected", "pixman /dev/dri/card1"),
        (
            "card0-HDMI-A-2=disconnected card1-DP-1=connected card1-eDP-1=connected",
            "pixman /dev/dri/card1",
        ),
        ("card0-HDMI-A-2=connected card1-eDP-1=connected", ""),
        ("card0-HDMI-A-2=disconnected card1-eDP-1=unknown", ""),
        ("", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let drm = dir.join(format!("drm{n}"));
        fs::create_dir(&drm).unwrap();
        for screen in screens.split_whitespace() {
            let (name, state) = screen.split_once('=').unwrap();
            fs::create_dir(drm.join(name)).unwrap();
            fs::write(drm.join(name).join("status"), format!("{state}\n")).unwrap();
        }
        let script = fs::read_to_string("data/adamite-greeter-session").unwrap();
        let out = Command::new("sh")
            .arg("-c")
            .arg(script.replace("/sys/class/drm", drm.to_str().unwrap()))
            .env("PATH", &path)
            .env_remove("WLR_RENDERER")
            .env_remove("WLR_DRM_DEVICES")
            .output()
            .unwrap();
        let out = String::from_utf8(out.stdout).unwrap();
        let expected = format!("-s -m last -- adamite-greeter-screen {chosen}");
        assert_eq!(out.trim_end(), expected.trim_end(), "{screens}");
    }
    fs::remove_dir_all(dir).unwrap();
}
