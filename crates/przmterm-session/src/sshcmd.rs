//! An `ssh` command line, as other terminals keep it for a profile
//! (iTerm2's *Command*): the destination and the options PrzmTerm has a
//! setting for. `ssh` itself (or a path to it) may come first or not.

use przmterm_core::forward::{Forward, ForwardKind};

use crate::SessionSettings;

/// Words as a POSIX shell splits them: blanks between, `'…'` and `"…"`
/// kept whole, `\` taking the next character as it is.
pub(crate) fn shell_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut any = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                any = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    word.push(c);
                }
            }
            '"' => {
                any = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => {
                            if let Some(next) = chars.next() {
                                word.push(next);
                            }
                        }
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                any = true;
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            c if c.is_whitespace() => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    out
}

/// `ssh`'s options that take a value (the rest are flags).
const WITH_VALUE: &str = "BbcDEeFIiJLlmOoPpQRSWw";

/// What an `ssh` command line asks for, as a session; `None` when it is
/// not one (another program, or no destination).
pub(crate) fn parse(command: &str) -> Option<SessionSettings> {
    let mut words = shell_words(command);
    if words
        .first()
        .is_some_and(|w| w == "ssh" || w.ends_with("/ssh"))
    {
        words.remove(0);
    }
    let mut s = SessionSettings::default();
    let mut forwards: Vec<Forward> = Vec::new();
    let mut destination: Option<String> = None;
    let mut rest = words.into_iter();
    while let Some(word) = rest.next() {
        if destination.is_some() {
            // What follows the destination is the command run there.
            let mut command = vec![word];
            command.extend(rest.by_ref());
            s.login_command = Some(command.join(" "));
            break;
        }
        let Some(flags) = word.strip_prefix('-').filter(|f| !f.is_empty()) else {
            destination = Some(word);
            continue;
        };
        for (i, flag) in flags.char_indices() {
            if WITH_VALUE.contains(flag) {
                let attached = &flags[i + flag.len_utf8()..];
                let value = if attached.is_empty() {
                    rest.next().unwrap_or_default()
                } else {
                    attached.to_string()
                };
                option(flag, &value, &mut s, &mut forwards);
                break;
            }
            if matches!(flag, 'X' | 'Y') {
                s.x11_forwarding = Some(true);
            }
        }
    }
    let destination = destination?;
    let (user, host, port) = split_destination(&destination);
    if host.is_empty() {
        return None;
    }
    s.host = Some(host);
    if user.is_some() {
        s.username = user;
    }
    if port.is_some() {
        s.port = port;
    }
    s.port = s.port.filter(|&p| p != 22 && p != 0);
    if !forwards.is_empty() {
        s.forwards = Some(forwards);
    }
    Some(s)
}

/// `[user@]host` or `ssh://[user@]host[:port]`.
fn split_destination(text: &str) -> (Option<String>, String, Option<u16>) {
    let (text, uri) = match text.strip_prefix("ssh://") {
        Some(rest) => (rest.trim_end_matches('/'), true),
        None => (text, false),
    };
    let (user, host) = match text.rsplit_once('@') {
        Some((u, h)) => (Some(u.to_string()), h),
        None => (None, text),
    };
    if uri
        && let Some((h, p)) = host.rsplit_once(':')
        && let Ok(p) = p.parse::<u16>()
    {
        return (user, h.trim_matches(['[', ']']).to_string(), Some(p));
    }
    (user, host.to_string(), None)
}

pub(crate) fn option(
    flag: char,
    value: &str,
    s: &mut SessionSettings,
    forwards: &mut Vec<Forward>,
) {
    match flag {
        'p' => s.port = value.parse().ok(),
        'l' => s.username = Some(value.to_string()),
        'i' => {
            if s.identity_file.is_none() {
                s.identity_file = Some(crate::sshconfig::expand_home(value));
            }
        }
        'J' => {
            s.jump_host = value
                .split(',')
                .map(str::trim)
                .rfind(|h| !h.is_empty())
                .map(|h| h.trim_start_matches("ssh://").to_string());
        }
        'L' | 'R' | 'D' => {
            let kind = match flag {
                'L' => ForwardKind::Local,
                'R' => ForwardKind::Remote,
                _ => ForwardKind::Dynamic,
            };
            // [address:]port:host:hostport, or [address:]port for -D.
            let (listen, target) = if kind == ForwardKind::Dynamic {
                (value.to_string(), String::new())
            } else {
                let parts: Vec<&str> = value.rsplitn(3, ':').collect();
                match parts.as_slice() {
                    [hostport, host, listen] => (listen.to_string(), format!("{host}:{hostport}")),
                    _ => return,
                }
            };
            let forward = Forward {
                kind,
                listen,
                target,
                ..Forward::default()
            };
            if forward.tunnel().is_ok() {
                forwards.push(forward);
            }
        }
        'o' => {
            let (key, value) = value
                .split_once(['=', ' '])
                .map_or((value, ""), |(k, v)| (k, v.trim()));
            match key.to_ascii_lowercase().as_str() {
                "port" => s.port = value.parse().ok(),
                "user" => s.username = Some(value.to_string()),
                "identityfile" => s.identity_file = Some(crate::sshconfig::expand_home(value)),
                "proxyjump" => option('J', value, s, forwards),
                "serveraliveinterval" => s.keepalive = value.parse().ok().filter(|&n| n > 0),
                "forwardx11" if value.eq_ignore_ascii_case("yes") => {
                    s.x11_forwarding = Some(true);
                }
                _ => {}
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_as_a_shell_splits_them() {
        assert_eq!(
            shell_words(r#"ssh -o "User=a b" 'x y' z\ w"#),
            ["ssh", "-o", "User=a b", "x y", "z w"]
        );
    }

    #[test]
    fn a_command_line_becomes_a_session() {
        let s = parse("ssh przm-test@192.0.2.10").unwrap();
        assert_eq!(s.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(s.username.as_deref(), Some("przm-test"));
        assert_eq!(s.port, None);

        // iTerm2's SSH choice keeps only the arguments.
        let s = parse("-p 2222 przm-test@192.0.2.11").unwrap();
        assert_eq!(s.port, Some(2222));

        let s = parse(
            "/usr/bin/ssh -4 -A -i ~/.ssh/id_test -J jump@bastion:2200 -L 8080:127.0.0.1:80 \
             -D1080 -X -o ServerAliveInterval=30 -l admin ssh://lab.example.net:2022 tmux attach",
        )
        .unwrap();
        assert_eq!(s.host.as_deref(), Some("lab.example.net"));
        assert_eq!(s.port, Some(2022));
        assert_eq!(s.username.as_deref(), Some("admin"));
        assert!(s.identity_file.as_deref().unwrap().ends_with("id_test"));
        assert_eq!(s.jump_host.as_deref(), Some("jump@bastion:2200"));
        assert_eq!(s.x11_forwarding, Some(true));
        assert_eq!(s.keepalive, Some(30));
        assert_eq!(s.login_command.as_deref(), Some("tmux attach"));
        let f = s.forwards.unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(
            (f[0].listen.as_str(), f[0].target.as_str()),
            ("8080", "127.0.0.1:80")
        );
        assert_eq!(f[1].kind, ForwardKind::Dynamic);

        assert!(parse("ssh -v").is_none());
        assert!(parse("").is_none());
    }
}
