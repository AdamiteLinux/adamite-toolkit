//! The people who can log in.

use std::process::Command;

/// Regular accounts, then the range systemd-homed uses. Everything else is a system account.
const PEOPLE: std::ops::RangeInclusive<u32> = 1000..=60513;

#[derive(Debug, PartialEq)]
pub struct User {
    pub name: String,
    pub label: String,
}

pub fn load() -> Vec<User> {
    match Command::new("getent").arg("passwd").output() {
        Ok(output) => parse(&String::from_utf8_lossy(&output.stdout)),
        Err(e) => {
            eprintln!("can't list the users: {e}");
            Vec::new()
        }
    }
}

/// Whoever runs this, even if it's an account that `load` leaves out.
pub fn me() -> User {
    let name = gtk::glib::user_name().to_string_lossy().into_owned();
    let known = load().into_iter().find(|user| user.name == name);
    known.unwrap_or_else(|| User {
        label: name.clone(),
        name,
    })
}

/// Turns the list until this user, or else the first one, is in the middle. Returns that position.
pub fn center(users: &mut [User], name: &str) -> usize {
    let middle = users.len() / 2;
    let now = users.iter().position(|u| u.name == name).unwrap_or(0);
    if now > middle {
        users.rotate_left(now - middle);
    } else {
        users.rotate_right(middle - now);
    }
    middle
}

fn parse(passwd: &str) -> Vec<User> {
    let mut users: Vec<_> = passwd.lines().filter_map(parse_line).collect();
    users.sort_by_key(|u| u.label.to_lowercase());
    users
}

fn parse_line(line: &str) -> Option<User> {
    let fields: Vec<_> = line.split(':').collect();
    let [name, _, uid, _, gecos, _, shell] = fields[..] else {
        return None;
    };
    if name.is_empty()
        || !PEOPLE.contains(&uid.parse().ok()?)
        || shell.ends_with("/nologin")
        || shell.ends_with("/false")
    {
        return None;
    }
    let full_name = gecos.split(',').next().unwrap_or_default().trim();
    Some(User {
        name: name.to_owned(),
        label: match full_name {
            "" => name.to_owned(),
            _ if full_name == name => name.to_owned(),
            _ => format!("{full_name} ({name})"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people() {
        let users = parse(
            "root:x:0:0:Super User:/root:/bin/bash\n\
             greetd:x:980:980::/var/lib/greetd:/usr/sbin/nologin\n\
             zoe:x:1001:1001::/home/zoe:/bin/zsh\n\
             ana:x:1000:1000:Ana Souza,Room 1:/home/ana:/bin/bash\n\
             robot:x:1002:1002::/home/robot:/sbin/nologin\n\
             nobody:x:65534:65534:Kernel Overflow User:/:/usr/sbin/nologin\n\
             broken:x:abc:1::/:/bin/sh\n\
             short:x:1003\n\n",
        );
        let found: Vec<_> = users.iter().map(|u| (&*u.name, &*u.label)).collect();
        assert_eq!(found, [("ana", "Ana Souza (ana)"), ("zoe", "zoe")]);
    }

    #[test]
    fn last_user_in_the_middle() {
        for (last, order) in [("a", "cab"), ("b", "abc"), ("c", "bca"), ("gone", "cab")] {
            let mut users =
                parse("a:x:1000:::/:/bin/sh\nb:x:1001:::/:/bin/sh\nc:x:1002:::/:/bin/sh");
            assert_eq!(center(&mut users, last), 1);
            assert_eq!(users.iter().map(|u| &*u.name).collect::<String>(), order);
        }
        assert_eq!(center(&mut [], "a"), 0);
    }
}
