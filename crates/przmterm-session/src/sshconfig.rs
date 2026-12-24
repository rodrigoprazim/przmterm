//! OpenSSH's client configuration (`~/.ssh/config`): each host named in a
//! `Host` line (not a pattern) becomes an SSH session, with what applies
//! to it from every block that matches it, the first value winning as in
//! `ssh` itself. `Include` is followed; `Match` blocks are left out.
//!
//! Taken: `HostName` (with `%h` and `%%`), `User`, `Port`, the first
//! `IdentityFile`, `ProxyJump` (one host; of a chain, the last),
//! `LocalForward`, `RemoteForward`, `DynamicForward`, `ForwardX11`,
//! `ServerAliveInterval` and `RemoteCommand` (typed after the login).

use std::path::{Path, PathBuf};

use przmterm_core::forward::{Forward, ForwardKind};

use crate::SessionSettings;
use crate::securecrt::{Imported, Report, clean_name, decode_text};

/// How deep `Include` goes (against loops).
const MAX_INCLUDE: usize = 8;
/// The most a file is read (a config is a few kilobytes).
const MAX_SIZE: u64 = 4 * 1024 * 1024;

/// A `Host` (or `Match`) block: its patterns and its lines, in order.
#[derive(Debug, Default)]
struct Block {
    patterns: Vec<String>,
    /// A `Match` block: never taken.
    is_match: bool,
    lines: Vec<(String, Vec<String>)>,
}

/// The configuration, read: the blocks in order, the first one the lines
/// before any `Host` (which apply to every host).
#[derive(Debug)]
struct Config {
    blocks: Vec<Block>,
}

/// A line's words: split at blanks (or the first `=`), `"…"` kept whole.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if !quoted && (c.is_whitespace() || (c == '=' && out.is_empty())) => {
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

/// `~/x` with the home folder.
pub(crate) fn expand_home(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/").or(path.strip_prefix("~\\"))
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest).display().to_string();
    }
    path.to_string()
}

/// `*` and `?` in `pattern` against `text`, without regard to case.
fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// A `Host` line's patterns against a host: one matches and no `!` one.
fn matches(patterns: &[String], host: &str) -> bool {
    let mut any = false;
    for pattern in patterns {
        if let Some(not) = pattern.strip_prefix('!') {
            if glob(not, host) {
                return false;
            }
        } else if glob(pattern, host) {
            any = true;
        }
    }
    any
}

fn is_pattern(name: &str) -> bool {
    name.contains(['*', '?', '!'])
}

/// The files an `Include` names: a path from the folder of the main file
/// unless absolute, `*` and `?` in its file name.
fn included(arg: &str, base: &Path) -> Vec<PathBuf> {
    let path = PathBuf::from(expand_home(arg));
    let path = if path.is_absolute() {
        path
    } else {
        base.join(path)
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !is_pattern(&name) {
        return vec![path];
    }
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    crate::securecrt::sorted_entries(dir)
        .into_iter()
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .is_some_and(|n| glob(&name, &n.to_string_lossy()))
        })
        .collect()
}

fn read_text(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_SIZE)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(decode_text(&bytes))
}

impl Config {
    fn parse(text: &str, base: &Path) -> Config {
        let mut config = Config {
            blocks: vec![Block {
                patterns: vec!["*".into()],
                ..Block::default()
            }],
        };
        config.add(text, base, 0);
        config
    }

    fn add(&mut self, text: &str, base: &Path, depth: usize) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut w = words(line);
            if w.is_empty() {
                continue;
            }
            let key = w.remove(0).to_ascii_lowercase();
            match key.as_str() {
                "host" => self.blocks.push(Block {
                    patterns: w,
                    ..Block::default()
                }),
                "match" => self.blocks.push(Block {
                    is_match: true,
                    ..Block::default()
                }),
                "include" if depth < MAX_INCLUDE => {
                    for arg in &w {
                        for file in included(arg, base) {
                            if let Some(text) = read_text(&file) {
                                self.add(&text, base, depth + 1);
                            }
                        }
                    }
                }
                _ => {
                    if let Some(block) = self.blocks.last_mut() {
                        block.lines.push((key, w));
                    }
                }
            }
        }
    }

    /// The hosts named, in order, each once.
    fn hosts(&self) -> Vec<String> {
        let mut hosts: Vec<String> = Vec::new();
        for block in self.blocks.iter().filter(|b| !b.is_match) {
            for name in &block.patterns {
                if !is_pattern(name) && !hosts.iter().any(|h| h.eq_ignore_ascii_case(name)) {
                    hosts.push(name.clone());
                }
            }
        }
        hosts
    }

    /// What applies to `host`: of a keyword, the first value; of those
    /// that add up (tunnels), every one.
    fn options(&self, host: &str) -> Vec<(String, Vec<String>)> {
        let many = ["localforward", "remoteforward", "dynamicforward"];
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for block in self
            .blocks
            .iter()
            .filter(|b| !b.is_match && matches(&b.patterns, host))
        {
            for (key, args) in &block.lines {
                if many.contains(&key.as_str()) || !out.iter().any(|(k, _)| k == key) {
                    out.push((key.clone(), args.clone()));
                }
            }
        }
        out
    }

    /// `Match` blocks that set something.
    fn match_blocks(&self) -> usize {
        self.blocks
            .iter()
            .filter(|b| b.is_match && !b.lines.is_empty())
            .count()
    }
}

/// `%h` (the host), `%d` (the home folder), `%r` (the user) and `%%`.
fn tokens(text: &str, host: &str, user: Option<&str>) -> String {
    let home = dirs::home_dir()
        .map(|h| h.display().to_string())
        .unwrap_or_default();
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('h') => out.push_str(host),
            Some('d') => out.push_str(&home),
            Some('r') => out.push_str(user.unwrap_or("")),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// What the hosts do that PrzmTerm does not take over, for the notes.
#[derive(Default)]
struct Left {
    proxy_commands: Vec<String>,
    chains: Vec<String>,
}

fn convert(
    host: &str,
    options: &[(String, Vec<String>)],
    report: &mut Report,
    left: &mut Left,
) -> SessionSettings {
    let get = |key: &str| {
        options
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, args)| args.join(" "))
            .filter(|v| !v.is_empty())
    };
    let target = get("hostname").map_or_else(|| host.to_string(), |h| tokens(&h, host, None));
    let mut s = SessionSettings {
        username: get("user"),
        host: Some(target.clone()),
        ..SessionSettings::default()
    };
    s.port = get("port")
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|&p| p != 22 && p != 0);
    s.identity_file = get("identityfile")
        .filter(|f| !f.eq_ignore_ascii_case("none"))
        .map(|f| expand_home(&tokens(&f, &target, s.username.as_deref())));
    if let Some(jump) = get("proxyjump").filter(|j| !j.eq_ignore_ascii_case("none")) {
        let hops: Vec<&str> = jump
            .split(',')
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .collect();
        if hops.len() > 1 {
            left.chains.push(host.to_string());
        }
        s.jump_host = hops.last().map(|h| {
            h.trim_start_matches("ssh://")
                .trim_end_matches('/')
                .to_string()
        });
    } else if get("proxycommand").is_some_and(|c| !c.eq_ignore_ascii_case("none")) {
        left.proxy_commands.push(host.to_string());
    }
    if get("forwardx11").is_some_and(|v| v.eq_ignore_ascii_case("yes")) {
        s.x11_forwarding = Some(true);
    }
    s.keepalive = get("serveraliveinterval")
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|&n| n > 0);
    s.login_command = get("remotecommand").filter(|c| !c.eq_ignore_ascii_case("none"));
    let forwards = forwards(options, report);
    if !forwards.is_empty() {
        s.forwards = Some(forwards);
    }
    s
}

/// `LocalForward [address:]port host:port`, `RemoteForward` the same
/// (a remote one with only a port, a SOCKS proxy on the server, is left
/// out) and `DynamicForward [address:]port`.
fn forwards(options: &[(String, Vec<String>)], report: &mut Report) -> Vec<Forward> {
    let mut forwards: Vec<Forward> = Vec::new();
    for (key, args) in options {
        let (kind, listen, target) = match (key.as_str(), args.as_slice()) {
            ("localforward", [listen, target, ..]) => (ForwardKind::Local, listen, target.clone()),
            ("remoteforward", [listen, target, ..]) => {
                (ForwardKind::Remote, listen, target.clone())
            }
            ("dynamicforward", [listen, ..]) => (ForwardKind::Dynamic, listen, String::new()),
            _ => continue,
        };
        let forward = Forward {
            kind,
            listen: listen.clone(),
            target,
            ..Forward::default()
        };
        if forward.tunnel().is_err() {
            continue;
        }
        forwards.push(forward);
        let at = forwards.len() - 1;
        if !przmterm_core::forward::clashes(&forwards, at).is_empty() {
            forwards[at].enabled = false;
            report.tunnels_off += 1;
        }
    }
    forwards
}

/// The configuration in `text`, `Include` paths taken from `base`.
pub fn parse(text: &str, base: &Path) -> Report {
    let config = Config::parse(text, base);
    let mut report = Report::default();
    let mut left = Left::default();
    for host in config.hosts() {
        let options = config.options(&host);
        let settings = convert(&host, &options, &mut report, &mut left);
        report.sessions.push(Imported {
            folder: Vec::new(),
            name: clean_name(&host),
            settings,
        });
    }
    for (what, names, note) in [
        (
            "ProxyCommand",
            &left.proxy_commands,
            "session(s) connect through a ProxyCommand, which was not imported.",
        ),
        (
            "jump chain",
            &left.chains,
            "session(s) jump through more than one host: only the last was kept.",
        ),
    ] {
        if !names.is_empty() {
            report.notes.push(format!("{} {note}", names.len()));
            report.details.push(format!("{what}: {}", names.join(", ")));
        }
    }
    let n = config.match_blocks();
    if n > 0 {
        report
            .notes
            .push(format!("{n} Match block(s) were left out."));
    }
    report.finish()
}

/// The configuration file at `path` (its `Include` paths from its folder).
pub fn parse_file(path: &Path) -> Result<Report, String> {
    let text = read_text(path).ok_or_else(|| format!("{} could not be read", path.display()))?;
    Ok(parse(&text, path.parent().unwrap_or(Path::new("."))))
}

/// How many hosts the file at `path` names.
pub fn count(path: &Path) -> usize {
    read_text(path).map_or(0, |text| {
        Config::parse(&text, path.parent().unwrap_or(Path::new(".")))
            .hosts()
            .len()
    })
}

/// Whether `text` looks like an SSH configuration: a `Host` line.
pub fn looks_like(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        l.len() > 5 && l[..5].eq_ignore_ascii_case("host ")
            || l.to_ascii_lowercase().starts_with("host=")
    })
}

/// This user's configuration, `~/.ssh/config`.
pub fn user_config() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".ssh").join("config"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fictional configuration.
    const CONFIG: &str = r#"
# Global
ServerAliveInterval 30

Host core-sw edge-sw
    HostName 192.0.2.10
    User przm-test

Host edge-sw
    HostName 192.0.2.11
    Port 2222
    LocalForward 8080 127.0.0.1:80
    DynamicForward 1080

Host bastion
    HostName bastion.example.net
    User jump
    IdentityFile ~/.ssh/id_test

Host inner
    HostName %h.example.net
    ProxyJump bastion
    ForwardX11 yes
    RemoteCommand tmux attach

Host deep
    HostName 198.51.100.7
    ProxyJump jump@bastion:2200,inner

Host legacy
    HostName 198.51.100.8
    ProxyCommand nc -X 5 -x proxy:1080 %h %p

Host lab-* !lab-off
    User lab
    Port 2200

Host lab-01
    HostName "203.0.113.1"

Match host *.example.net
    User other

Host *
    User fallback
"#;

    fn session<'a>(report: &'a Report, name: &str) -> &'a SessionSettings {
        &report
            .sessions
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name}"))
            .settings
    }

    #[test]
    fn hosts_take_what_applies_the_first_value_winning() {
        let report = parse(CONFIG, Path::new("/nowhere"));
        let names: Vec<&str> = report.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "core-sw", "edge-sw", "bastion", "inner", "deep", "legacy", "lab-01"
            ]
        );
        let core = session(&report, "core-sw");
        assert_eq!(core.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(core.username.as_deref(), Some("przm-test"));
        assert_eq!(core.port, None);
        assert_eq!(core.keepalive, Some(30));
        // The first HostName that applies wins, as in ssh.
        let edge = session(&report, "edge-sw");
        assert_eq!(edge.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(edge.port, Some(2222));
        let forwards = edge.forwards.as_ref().unwrap();
        assert_eq!(forwards.len(), 2);
        assert_eq!(forwards[0].kind, ForwardKind::Local);
        assert_eq!(forwards[0].listen, "8080");
        assert_eq!(forwards[0].target, "127.0.0.1:80");
        assert_eq!(forwards[1].kind, ForwardKind::Dynamic);
        let bastion = session(&report, "bastion");
        assert!(
            bastion
                .identity_file
                .as_deref()
                .unwrap()
                .ends_with("id_test")
        );
        assert!(!bastion.identity_file.as_deref().unwrap().starts_with('~'));
        let inner = session(&report, "inner");
        assert_eq!(inner.host.as_deref(), Some("inner.example.net"));
        assert_eq!(inner.jump_host.as_deref(), Some("bastion"));
        assert_eq!(inner.x11_forwarding, Some(true));
        assert_eq!(inner.login_command.as_deref(), Some("tmux attach"));
        // Match blocks are not taken: the user is the one of `Host *`.
        assert_eq!(inner.username.as_deref(), Some("fallback"));
        assert_eq!(session(&report, "deep").jump_host.as_deref(), Some("inner"));
        assert_eq!(session(&report, "legacy").jump_host, None);
        let lab = session(&report, "lab-01");
        assert_eq!(lab.host.as_deref(), Some("203.0.113.1"));
        assert_eq!(lab.username.as_deref(), Some("lab"));
        assert_eq!(lab.port, Some(2200));
        let notes = report.notes.join("\n");
        assert!(
            notes.contains("1 session(s) connect through a ProxyCommand"),
            "{notes}"
        );
        assert!(
            notes.contains("1 session(s) jump through more than one host"),
            "{notes}"
        );
        assert!(notes.contains("1 Match block(s)"), "{notes}");
    }

    #[test]
    fn negated_patterns_and_equals_signs() {
        let report = parse(
            "Host lab-* !lab-off\n  Port=2200\nHost lab-off lab-on\n",
            Path::new("/nowhere"),
        );
        assert_eq!(session(&report, "lab-on").port, Some(2200));
        assert_eq!(session(&report, "lab-off").port, None);
    }

    #[test]
    fn includes_are_followed_from_the_folder_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("config.d")).unwrap();
        std::fs::write(
            dir.path().join("config.d/a.conf"),
            "Host from-a\n  HostName 192.0.2.20\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("config.d/b.conf"),
            "Host from-b\n  HostName 192.0.2.21\n",
        )
        .unwrap();
        let main = dir.path().join("config");
        std::fs::write(
            &main,
            "Include config.d/*.conf\nHost main\n  HostName 192.0.2.1\n",
        )
        .unwrap();
        let report = parse_file(&main).unwrap();
        let names: Vec<&str> = report.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["from-a", "from-b", "main"]);
        assert_eq!(count(&main), 3);
        assert!(looks_like(&std::fs::read_to_string(&main).unwrap()));
        assert!(!looks_like("[Section]\nHostName=x\n"));
    }

    #[test]
    fn globs() {
        assert!(glob("lab-*", "LAB-01"));
        assert!(glob("10.0.?.1", "10.0.5.1"));
        assert!(!glob("10.0.?.1", "10.0.55.1"));
        assert!(glob("*", ""));
        assert!(glob("a*b*c", "aXXbYc"));
        assert!(!glob("a*b", "aXc"));
    }
}
