//! What to select next time: the last user, and each user's last session.

use std::error::Error;
use std::path::Path;

use gtk::glib;
use serde_json::{Map, Value, json};

#[derive(Debug, Default, PartialEq)]
pub struct State {
    pub last_user: String,
    sessions: Map<String, Value>,
}

impl State {
    /// A missing or damaged file gives the defaults.
    pub fn load(path: &Path) -> Self {
        let data = std::fs::read(path).unwrap_or_default();
        let value: Value = serde_json::from_slice(&data).unwrap_or_default();
        Self {
            last_user: value["last_user"].as_str().unwrap_or_default().to_owned(),
            sessions: value["sessions"].as_object().cloned().unwrap_or_default(),
        }
    }

    pub fn session(&self, user: &str) -> Option<&str> {
        self.sessions.get(user)?.as_str()
    }

    pub fn remember(&mut self, user: &str, session: &str) {
        self.last_user = user.to_owned();
        self.sessions.insert(user.to_owned(), session.into());
    }

    pub fn save(&self, path: &Path) -> Result<(), Box<dyn Error>> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = json!({"last_user": self.last_user, "sessions": self.sessions}).to_string();
        glib::file_set_contents_full(
            path,
            data.as_bytes(),
            glib::FileSetContentsFlags::CONSISTENT | glib::FileSetContentsFlags::DURABLE,
            0o600,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn round_trip_and_damage() {
        let dir = std::env::temp_dir().join(format!("state-{}", std::process::id()));
        let path = dir.join("new/state.json");
        assert_eq!(State::load(&path), State::default());

        let mut state = State::default();
        state.remember("zoe", "niri");
        state.remember("ana", "labwc");
        state.save(&path).unwrap();
        assert_eq!(State::load(&path), state);
        assert_eq!(State::load(&path).last_user, "ana");
        assert_eq!(state.session("zoe"), Some("niri"));
        assert_eq!(state.session("bob"), None);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        for damaged in [&b""[..], b"{\"last_us", b"\xff\0", b"[1]", b"7"] {
            std::fs::write(&path, damaged).unwrap();
            assert_eq!(State::load(&path), State::default());
        }
        std::fs::write(
            &path,
            r#"{"last_user": 5, "sessions": {"ana": [], "zoe": "niri"}}"#,
        )
        .unwrap();
        let mut state = State::load(&path);
        assert_eq!(state.last_user, "");
        assert_eq!(
            (state.session("ana"), state.session("zoe")),
            (None, Some("niri"))
        );
        state.remember("ana", "niri");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
