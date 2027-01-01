//! Checks the password of whoever locked the screen, as greetd isn't there for that. It speaks greetd's
//! protocol, so the window talks to both in the same way. Nothing here may print an answer.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::ptr;
use std::thread;

use gtk::glib;
use serde_json::{Value, json};

use crate::greetd::{Client, Error, receive, send};

const SERVICE: &CStr = c"adamite-lock";
/// Asks for a finger instead of the password.
const FINGER_SERVICE: &CStr = c"adamite-lock-fingerprint";

const SUCCESS: c_int = 0;
const BUF_ERR: c_int = 5;
const AUTH_ERR: c_int = 7;
const CONV_ERR: c_int = 19;

const ECHO_OFF: c_int = 1;
const ECHO_ON: c_int = 2;
const ERROR_MSG: c_int = 3;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    unused: c_int,
}

#[repr(C)]
struct Conversation {
    call: extern "C" fn(c_int, *const *const Message, *mut *mut Response, *mut c_void) -> c_int,
    data: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start_confdir(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        folder: *const c_char,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    fn pam_strerror(handle: *mut c_void, code: c_int) -> *const c_char;
}

unsafe extern "C" {
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn strdup(text: *const c_char) -> *mut c_char;
}

/// Without its file, PAM would refuse every password, and the screen could never be unlocked.
pub fn is_set_up() -> bool {
    let name = SERVICE.to_str().unwrap_or_default();
    ["/etc/pam.d", "/usr/lib/pam.d"]
        .iter()
        .any(|folder| Path::new(folder).join(name).exists())
}

/// Something that answers like greetd, but only checks the password of the user running this.
pub fn connect() -> Result<Client, Error> {
    let user = CString::new(glib::user_name().into_encoded_bytes())?;
    let (ours, theirs) = UnixStream::pair()?;
    thread::Builder::new().spawn(move || serve(theirs, |login| check(login, &user, None)))?;
    Ok(Client::new(ours))
}

/// Why PAM refused, and whether that's about the answers it got.
struct Refusal {
    auth: bool,
    text: String,
}

/// The side of greetd in one login.
struct Login<'a> {
    stream: &'a UnixStream,
    check: &'a dyn Fn(&mut Login) -> Result<(), Refusal>,
    finger: bool,
    answered: bool,
    cancelled: bool,
}

impl Login<'_> {
    /// Passes on what PAM says. Nothing comes back if the login was cancelled.
    fn ask(&mut self, kind: &str, text: &str) -> Option<String> {
        let ask = json!({"type": "auth_message", "auth_message_type": kind, "auth_message": text});
        send(self.stream, &ask).ok()?;
        loop {
            let mut request = receive(self.stream).ok()?;
            match request["type"].as_str() {
                Some("post_auth_message_response") => {
                    self.answered |= matches!(kind, "secret" | "visible");
                    return Some(match request["response"].take() {
                        Value::String(answer) => answer,
                        _ => String::new(),
                    });
                }
                // Starting over before the first answer changes nothing. PAM would count it as a wrong
                // password, and wait 2 seconds.
                Some("cancel_session") if !self.answered => {
                    send(self.stream, &json!({"type": "success"})).ok()?;
                }
                // Checked while the password question waits, which goes on if this fails.
                Some("create_session") if request["finger"] == true => {
                    let mut login = Login {
                        finger: true,
                        answered: false,
                        cancelled: false,
                        ..*self
                    };
                    let matches = (self.check)(&mut login).is_ok();
                    let success = json!({"type": "success"});
                    send(self.stream, if matches { &success } else { &ask }).ok()?;
                }
                Some("create_session") => send(self.stream, &ask).ok()?,
                _ => {
                    self.cancelled = true;
                    return None;
                }
            }
        }
    }
}

/// Answers requests until the window hangs up.
fn serve(stream: UnixStream, check: impl Fn(&mut Login) -> Result<(), Refusal>) {
    while let Ok(request) = receive(&stream) {
        let success = json!({"type": "success"});
        let reply = if request["type"] == "create_session" {
            let mut login = Login {
                stream: &stream,
                check: &check,
                finger: request["finger"] == true,
                answered: false,
                cancelled: false,
            };
            match check(&mut login) {
                // This answers the request that cancelled it.
                _ if login.cancelled => success,
                Ok(()) => success,
                Err(Refusal { auth, text }) => {
                    let kind = if auth { "auth_error" } else { "error" };
                    json!({"type": "error", "error_type": kind, "description": text})
                }
            }
        } else {
            success
        };
        if send(&stream, &reply).is_err() {
            return;
        }
    }
}

/// Asks PAM. Only tests read its files from a `folder` of their own.
fn check(login: &mut Login, user: &CStr, folder: Option<&CStr>) -> Result<(), Refusal> {
    let service = if login.finger {
        FINGER_SERVICE
    } else {
        SERVICE
    };
    let conversation = Conversation {
        call: converse,
        data: ptr::from_mut(login).cast(),
    };
    let mut handle = ptr::null_mut();
    // SAFETY: PAM only calls `converse` in here, while `login` and all strings are alive.
    unsafe {
        let mut code = pam_start_confdir(
            service.as_ptr(),
            user.as_ptr(),
            &conversation,
            folder.map_or(ptr::null(), CStr::as_ptr),
            &mut handle,
        );
        if code == SUCCESS {
            code = pam_authenticate(handle, 0);
        }
        if code == SUCCESS {
            code = pam_acct_mgmt(handle, 0);
        }
        let refusal = (code != SUCCESS).then(|| Refusal {
            auth: code == AUTH_ERR,
            text: CStr::from_ptr(pam_strerror(handle, code))
                .to_string_lossy()
                .into_owned(),
        });
        if !handle.is_null() {
            pam_end(handle, code);
        }
        refusal.map_or(Ok(()), Err)
    }
}

/// What PAM calls with its questions. It frees the answers.
extern "C" fn converse(
    count: c_int,
    messages: *const *const Message,
    responses: *mut *mut Response,
    login: *mut c_void,
) -> c_int {
    let count = usize::try_from(count).unwrap_or_default();
    // SAFETY: these are PAM's promises for this call, and `check` gave it the login.
    unsafe {
        let login = &mut *login.cast::<Login>();
        let mut answers = Vec::with_capacity(count);
        for i in 0..count {
            let message = &**messages.add(i);
            let kind = match message.style {
                ECHO_OFF => "secret",
                ECHO_ON => "visible",
                ERROR_MSG => "error",
                _ => "info",
            };
            let text = if message.text.is_null() {
                c""
            } else {
                CStr::from_ptr(message.text)
            };
            let Some(answer) = login.ask(kind, &text.to_string_lossy()) else {
                return CONV_ERR;
            };
            let Ok(answer) = CString::new(answer) else {
                return CONV_ERR;
            };
            answers.push(answer);
        }
        let given = calloc(count.max(1), size_of::<Response>()).cast::<Response>();
        if given.is_null() {
            return BUF_ERR;
        }
        for (i, answer) in answers.iter().enumerate() {
            (*given.add(i)).text = strdup(answer.as_ptr());
        }
        *responses = given;
    }
    SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::greetd::Reply;
    use std::fs;

    fn client(check: impl Fn(&mut Login) -> Result<(), Refusal> + Send + 'static) -> Client {
        let (ours, theirs) = UnixStream::pair().unwrap();
        thread::spawn(move || serve(theirs, check));
        Client::new(ours)
    }

    fn question(text: &str, secret: bool) -> Reply {
        Reply::Question {
            text: text.into(),
            secret,
        }
    }

    /// Uses the real PAM, with these lines as its settings.
    fn with_pam(name: &str, settings: &str) -> Client {
        let folder =
            std::env::temp_dir().join(format!("adamite-pam-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("adamite-lock"), settings).unwrap();
        let folder = CString::new(folder.into_os_string().into_encoded_bytes()).unwrap();
        client(move |login| check(login, c"ana", Some(&folder)))
    }

    #[test]
    fn a_wrong_password_then_the_right_one() {
        let script = std::env::temp_dir().join(format!("adamite-pam-check-{}", std::process::id()));
        // PAM ends the password with a zero byte.
        fs::write(&script, "[ \"$(tr -d '\\0')\" = 'right one' ]\n").unwrap();
        let settings = format!(
            "auth required pam_exec.so expose_authtok quiet /bin/sh {}\naccount required pam_permit.so\n",
            script.display()
        );
        let c = with_pam("password", &settings);
        let Reply::Question { secret: true, .. } = c.create_session("ana").unwrap() else {
            panic!("no question");
        };
        for wrong in ["", "wrong", "right one\nx", "right\0one"] {
            let reply = c.answer(Some(wrong)).unwrap();
            assert!(matches!(reply, Reply::Failure { .. }), "{wrong:?}");
            assert_eq!(c.cancel_session().unwrap(), Reply::Success);
            c.create_session("ana").unwrap();
        }
        assert_eq!(c.answer(Some("right one")).unwrap(), Reply::Success);
        fs::remove_file(script).unwrap();
    }

    #[test]
    fn no_password_refused_and_no_settings() {
        let c = with_pam(
            "open",
            "auth required pam_permit.so\naccount required pam_permit.so\n",
        );
        assert_eq!(c.create_session("ana").unwrap(), Reply::Success);
        for (name, settings) in [
            (
                "deny",
                "auth required pam_deny.so\naccount required pam_permit.so\n",
            ),
            (
                "account",
                "auth required pam_permit.so\naccount required pam_deny.so\n",
            ),
            ("missing", "auth required pam_nothing_like_this.so\n"),
            ("empty", ""),
        ] {
            let reply = with_pam(name, settings).create_session("ana").unwrap();
            assert!(matches!(reply, Reply::Failure { .. }), "{name}");
        }
    }

    #[test]
    fn several_questions_and_starting_over() {
        let c = client(|login| {
            let cancelled = || Refusal {
                auth: false,
                text: "cancelled".into(),
            };
            login.ask("info", "Hello").ok_or_else(cancelled)?;
            let password = login.ask("secret", "Password:").ok_or_else(cancelled)?;
            let sum = login.ask("visible", "7 + 2:").ok_or_else(cancelled)?;
            if (password.as_str(), sum.as_str()) == ("secret", "9") {
                return Ok(());
            }
            Err(Refusal {
                auth: true,
                text: "wrong".into(),
            })
        });
        assert_eq!(
            c.create_session("ana").unwrap(),
            Reply::Notice("Hello".into())
        );
        assert_eq!(c.answer(None).unwrap(), question("Password:", true));
        // Before an answer, PAM doesn't hear of it.
        assert_eq!(c.cancel_session().unwrap(), Reply::Success);
        assert_eq!(
            c.create_session("ana").unwrap(),
            question("Password:", true)
        );
        assert_eq!(c.answer(Some("secret")).unwrap(), question("7 + 2:", false));
        // After one, it's a new login.
        assert_eq!(c.cancel_session().unwrap(), Reply::Success);
        assert_eq!(
            c.create_session("ana").unwrap(),
            Reply::Notice("Hello".into())
        );
        assert_eq!(c.answer(None).unwrap(), question("Password:", true));
        assert_eq!(c.answer(Some("secret")).unwrap(), question("7 + 2:", false));
        assert_eq!(c.answer(Some("9")).unwrap(), Reply::Success);
    }

    #[test]
    fn a_finger_while_the_password_is_asked() {
        for (finger_matches, first) in
            [(true, Reply::Success), (false, question("Password:", true))]
        {
            let c = client(move |login| {
                let right = if login.finger {
                    login.ask("info", "Touch the reader");
                    finger_matches
                } else {
                    login.ask("secret", "Password:").as_deref() == Some("right")
                };
                right.then_some(()).ok_or(Refusal {
                    auth: true,
                    text: "wrong".into(),
                })
            });
            assert_eq!(
                c.create_session("ana").unwrap(),
                question("Password:", true)
            );
            assert_eq!(c.cancel_session().unwrap(), Reply::Success);
            assert_eq!(
                c.create_session_with_finger("ana").unwrap(),
                Reply::Notice("Touch the reader".into())
            );
            assert_eq!(c.answer(None).unwrap(), first);
            // The password question is still the first one.
            assert_eq!(c.answer(Some("right")).unwrap(), Reply::Success);
        }
    }
}
