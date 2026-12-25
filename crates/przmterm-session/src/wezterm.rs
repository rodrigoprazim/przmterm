//! WezTerm's configuration, `wezterm.lua`: a Lua program, which is read
//! and never run. What is written out in it is taken: the `ssh_domains`
//! list (`name`, `remote_address`, `username`, `ssh_option.identityfile`)
//! and the `launch_menu` items that run `ssh` (their `args`), assigned as
//! a table or added with `table.insert`. A list built by code (a loop, a
//! function, another file) cannot be read and is noted.
//!
//! WezTerm also takes the hosts of `~/.ssh/config` by itself; a host that
//! is there too (by name, or by address, port and user) is left out here,
//! with a note: it comes in with *SSH config*.

use std::path::{Path, PathBuf};

use crate::SessionSettings;
use crate::securecrt::{Imported, Report, clean_name, decode_text};

/// The most a file is read.
const MAX_SIZE: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Name(String),
    Str(String),
    Num(String),
    Sym(char),
    /// `..`, `==` and the like: only to keep the rest in step.
    Op,
}

/// The long bracket level at `chars[i]` (`[[` is 0, `[==[` is 2).
fn long_bracket(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i) != Some(&'[') {
        return None;
    }
    let mut level = 0;
    while chars.get(i + 1 + level) == Some(&'=') {
        level += 1;
    }
    (chars.get(i + 1 + level) == Some(&'[')).then_some(level)
}

/// The text of a long string from `i` (at its `[`), and where it ends.
fn long_string(chars: &[char], i: usize, level: usize) -> (String, usize) {
    let start = i + level + 2;
    let mut j = start;
    while j < chars.len() {
        if chars[j] == ']'
            && (1..=level).all(|k| chars.get(j + k) == Some(&'='))
            && chars.get(j + level + 1) == Some(&']')
        {
            let text: String = chars[start..j].iter().collect();
            return (
                text.strip_prefix('\n').unwrap_or(&text).to_string(),
                j + level + 2,
            );
        }
        j += 1;
    }
    (
        chars[start.min(chars.len())..].iter().collect(),
        chars.len(),
    )
}

fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '-' && chars.get(i + 1) == Some(&'-') {
            // A comment, to the end of the line or a long one.
            if let Some(level) = long_bracket(&chars, i + 2) {
                i = long_string(&chars, i + 2, level).1;
            } else {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
        } else if c == '"' || c == '\'' {
            let mut s = String::new();
            i += 1;
            while i < chars.len() && chars[i] != c {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    s.push(match chars[i] {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                } else {
                    s.push(chars[i]);
                }
                i += 1;
            }
            i += 1;
            out.push(Token::Str(s));
        } else if let Some(level) = long_bracket(&chars, i) {
            let (s, end) = long_string(&chars, i, level);
            out.push(Token::Str(s));
            i = end;
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Token::Name(chars[start..i].iter().collect()));
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '.') {
                i += 1;
            }
            out.push(Token::Num(chars[start..i].iter().collect()));
        } else if "=~<>.".contains(c) && matches!(chars.get(i + 1), Some('=') | Some('.')) {
            out.push(Token::Op);
            i += 2;
        } else {
            out.push(Token::Sym(c));
            i += 1;
        }
    }
    out
}

/// A value written out in the file; `Code` for anything worked out when
/// the program runs.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Str(String),
    Num(f64),
    Bool(bool),
    Table(Vec<(Option<String>, Value)>),
    Code,
}

impl Value {
    fn field(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Table(items) => items
                .iter()
                .find(|(k, _)| k.as_deref() == Some(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    fn text(&self, key: &str) -> Option<String> {
        match self.field(key)? {
            Value::Str(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
            _ => None,
        }
    }

    /// The items without a key, in order.
    fn list(&self) -> Vec<&Value> {
        match self {
            Value::Table(items) => items
                .iter()
                .filter(|(k, _)| k.is_none())
                .map(|(_, v)| v)
                .collect(),
            _ => Vec::new(),
        }
    }
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self, ahead: usize) -> Option<&Token> {
        self.tokens.get(self.at + ahead)
    }

    /// A value from here: a table, a string, a number or a boolean when
    /// that is all there is; anything more is `Code`, skipped to the next
    /// `,`, `;` or closing brace at this depth.
    fn value(&mut self) -> Value {
        let value = match self.peek(0) {
            Some(Token::Sym('{')) => {
                self.at += 1;
                self.table()
            }
            Some(Token::Str(s)) => {
                let s = s.clone();
                self.at += 1;
                Value::Str(s)
            }
            Some(Token::Num(n)) => {
                let n = n.parse().unwrap_or(0.0);
                self.at += 1;
                Value::Num(n)
            }
            Some(Token::Name(n)) if n == "true" || n == "false" => {
                let b = n == "true";
                self.at += 1;
                Value::Bool(b)
            }
            _ => Value::Code,
        };
        // An operator after it (`..`, a call, an index…) makes it code.
        let more = match self.peek(0) {
            Some(Token::Op) => true,
            Some(Token::Sym(c)) => ".:([+-*/^%<>#".contains(*c),
            Some(Token::Name(n)) => n == "and" || n == "or",
            _ => false,
        };
        if value != Value::Code && !more {
            return value;
        }
        let mut depth = 0usize;
        while let Some(token) = self.peek(0) {
            match token {
                Token::Sym('{' | '(' | '[') => depth += 1,
                Token::Sym('}' | ')' | ']') if depth == 0 => break,
                Token::Sym('}' | ')' | ']') => depth -= 1,
                Token::Sym(',' | ';') if depth == 0 => break,
                _ => {}
            }
            self.at += 1;
        }
        Value::Code
    }

    /// A table's items, after its `{`, to its `}`.
    fn table(&mut self) -> Value {
        let mut items = Vec::new();
        loop {
            match self.peek(0) {
                None => break,
                Some(Token::Sym('}')) => {
                    self.at += 1;
                    break;
                }
                Some(Token::Sym(',' | ';')) => {
                    self.at += 1;
                }
                Some(Token::Name(key)) if self.peek(1) == Some(&Token::Sym('=')) => {
                    let key = key.clone();
                    self.at += 2;
                    items.push((Some(key), self.value()));
                }
                Some(Token::Sym('['))
                    if matches!(self.peek(1), Some(Token::Str(_)))
                        && self.peek(2) == Some(&Token::Sym(']'))
                        && self.peek(3) == Some(&Token::Sym('=')) =>
                {
                    let Some(Token::Str(key)) = self.peek(1).cloned() else {
                        unreachable!()
                    };
                    self.at += 4;
                    items.push((Some(key), self.value()));
                }
                _ => {
                    let before = self.at;
                    items.push((None, self.value()));
                    if self.at == before {
                        // Not a value at all: step over it.
                        self.at += 1;
                    }
                }
            }
        }
        Value::Table(items)
    }
}

/// What the file says of a list (`ssh_domains`, `launch_menu`): the items
/// written out, and how many places build it by code.
#[derive(Default)]
struct Found {
    items: Vec<Value>,
    code: usize,
}

fn collect(tokens: &[Token], list: &str) -> Found {
    let mut found = Found::default();
    let mut i = 0;
    while i < tokens.len() {
        // `<...>list = <value>` or `list = <value>` in a table.
        if tokens[i] == Token::Name(list.into())
            && tokens.get(i + 1) == Some(&Token::Sym('='))
            && tokens.get(i + 2) != Some(&Token::Sym('='))
        {
            let mut p = Parser { tokens, at: i + 2 };
            match p.value() {
                table @ Value::Table(_) => {
                    for item in table.list() {
                        match item {
                            Value::Table(_) => found.items.push(item.clone()),
                            _ => found.code += 1,
                        }
                    }
                }
                _ => found.code += 1,
            }
            i = p.at;
            continue;
        }
        // `table.insert(<...>list, { ... })`.
        if tokens[i] == Token::Name("table".into())
            && tokens.get(i + 1) == Some(&Token::Sym('.'))
            && tokens.get(i + 2) == Some(&Token::Name("insert".into()))
            && tokens.get(i + 3) == Some(&Token::Sym('('))
        {
            let mut j = i + 4;
            let mut names = false;
            while let Some(t) = tokens.get(j) {
                match t {
                    Token::Sym(',') => break,
                    Token::Name(n) if n == list => names = true,
                    _ => {}
                }
                j += 1;
            }
            if names && tokens.get(j) == Some(&Token::Sym(',')) {
                let mut p = Parser { tokens, at: j + 1 };
                match p.value() {
                    item @ Value::Table(_) => found.items.push(item),
                    _ => found.code += 1,
                }
                i = p.at;
                continue;
            }
        }
        i += 1;
    }
    found
}

/// `host`, `host:port` or `[v6]:port`.
fn address(text: &str) -> (String, Option<u16>) {
    if let Some(rest) = text.strip_prefix('[')
        && let Some((host, port)) = rest.split_once(']')
    {
        return (
            host.to_string(),
            port.strip_prefix(':').and_then(|p| p.parse().ok()),
        );
    }
    match text.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => (host.to_string(), port.parse().ok()),
        _ => (text.to_string(), None),
    }
}

fn domain(item: &Value) -> Option<(String, SessionSettings)> {
    let name = item.text("name")?;
    let (host, port) = address(&item.text("remote_address")?);
    let mut s = SessionSettings {
        host: Some(host),
        port: port.filter(|&p| p != 22 && p != 0),
        username: item.text("username"),
        ..SessionSettings::default()
    };
    if let Some(options) = item.field("ssh_option") {
        s.identity_file = options
            .text("identityfile")
            .map(|f| crate::sshconfig::expand_home(&f));
    }
    Some((name, s))
}

fn launch_item(item: &Value) -> Option<(String, SessionSettings)> {
    let args: Vec<String> = item
        .field("args")?
        .list()
        .into_iter()
        .map(|v| match v {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let first = args.first()?;
    if first != "ssh" && !first.ends_with("/ssh") {
        return None;
    }
    let command = args
        .iter()
        .map(|a| {
            if a.is_empty() || a.contains(char::is_whitespace) || a.contains(['\'', '"']) {
                format!("'{}'", a.replace('\'', "'\\''"))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let s = crate::sshcmd::parse(&command)?;
    let name = item
        .text("label")
        .or_else(|| s.host.clone())
        .unwrap_or_default();
    Some((name, s))
}

/// Whether a session is one of `known` (`~/.ssh/config`'s): by name, by
/// an alias given as the host, or by address, port and user.
fn known_in(name: &str, s: &SessionSettings, known: &[Imported]) -> bool {
    let same = |a: &Option<String>, b: &Option<String>| match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (None, None) => true,
        _ => false,
    };
    known.iter().any(|k| {
        k.name.eq_ignore_ascii_case(name)
            || (s.port.is_none()
                && s.username.is_none()
                && s.host
                    .as_deref()
                    .is_some_and(|h| k.name.eq_ignore_ascii_case(h)))
            || (same(&k.settings.host, &s.host)
                && k.settings.port == s.port
                && same(&k.settings.username, &s.username))
    })
}

/// The configuration in `text`; hosts of `known` (`~/.ssh/config`) are
/// left out.
pub fn parse(text: &str, known: &[Imported]) -> Report {
    let tokens = tokens(text);
    let domains = collect(&tokens, "ssh_domains");
    let menu = collect(&tokens, "launch_menu");
    let mut report = Report::default();
    let mut in_config = Vec::new();
    // A domain whose name or address is worked out by code.
    let mut code = domains.code + menu.code;
    let written: Vec<_> = domains
        .items
        .iter()
        .filter_map(|item| {
            let d = domain(item);
            if d.is_none() {
                code += 1;
            }
            d
        })
        .collect();
    let entries = written
        .into_iter()
        .chain(menu.items.iter().filter_map(launch_item));
    for (name, settings) in entries {
        if known_in(&name, &settings, known) {
            in_config.push(name);
            continue;
        }
        if report.sessions.iter().any(|s| s.name == clean_name(&name)) {
            continue;
        }
        report.sessions.push(Imported {
            folder: Vec::new(),
            name: clean_name(&name),
            settings,
        });
    }
    if !in_config.is_empty() {
        report.notes.push(format!(
            "{} host(s) are in ~/.ssh/config too and were left out: import them from SSH config.",
            in_config.len()
        ));
        report
            .details
            .push(format!("In ~/.ssh/config: {}", in_config.join(", ")));
    }
    if code > 0 {
        report.notes.push(format!(
            "{code} list(s) or item(s) are built by code in wezterm.lua and could not be read."
        ));
    }
    report.finish()
}

fn read_text(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_SIZE).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(decode_text(&bytes))
}

/// `~/.ssh/config`'s hosts, to leave out.
fn ssh_config_hosts() -> Vec<Imported> {
    crate::sshconfig::user_config()
        .and_then(|p| crate::sshconfig::parse_file(&p).ok())
        .map(|r| r.sessions)
        .unwrap_or_default()
}

pub fn parse_file(path: &Path) -> Result<Report, String> {
    Ok(parse(&read_text(path)?, &ssh_config_hosts()))
}

/// How many sessions the file at `path` gives (`~/.ssh/config`'s left out).
pub fn count(path: &Path) -> usize {
    parse_file(path).map_or(0, |r| r.sessions.len())
}

/// Whether a Lua file looks like a WezTerm configuration.
pub fn looks_like(head: &str) -> bool {
    head.contains("wezterm")
}

/// Where WezTerm's configuration is: `~/.wezterm.lua`, else
/// `~/.config/wezterm/wezterm.lua` (or under `XDG_CONFIG_HOME`).
pub fn user_config() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    [
        home.join(".wezterm.lua"),
        config.join("wezterm").join("wezterm.lua"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fictional configuration in the shapes WezTerm's documentation
    /// shows.
    const LUA: &str = r#"
local wezterm = require 'wezterm'
local config = wezterm.config_builder()

-- ssh_domains = { { name = 'commented-out', remote_address = '192.0.2.99' } }
config.ssh_domains = {
  {
    name = 'core-sw',
    remote_address = '192.0.2.10',
    username = "przm-test",
  },
  {
    -- A comment inside.
    name = 'edge-sw',
    remote_address = '192.0.2.11:2222',
    username = 'przm-test',
    ssh_option = { identityfile = '~/.ssh/id_test' },
    multiplexing = 'None',
  },
  {
    name = 'dup',
    remote_address = '198.51.100.7',
    username = 'ops',
  },
  make_domain('generated'),
}

table.insert(config.ssh_domains, {
  name = 'v6-lab',
  remote_address = '[2001:db8::1]:2200',
})

for _, host in ipairs({ 'a', 'b' }) do
  table.insert(config.ssh_domains, { name = host, remote_address = host .. '.example.net' })
end

config.launch_menu = {
  { label = 'Top', args = { 'top' } },
  { label = 'Bastion', args = { 'ssh', '-p', '2200', 'jump@bastion.example.net' } },
  { args = { 'ssh', 'core-sw' } },
}

return config
"#;

    fn known() -> Vec<Imported> {
        crate::sshconfig::parse(
            "Host core-alias\n  HostName 198.51.100.7\n  User ops\n",
            Path::new("/nowhere"),
        )
        .sessions
    }

    #[test]
    fn written_out_domains_and_ssh_menu_items_become_sessions() {
        let report = parse(LUA, &known());
        let names: Vec<&str> = report.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["core-sw", "edge-sw", "v6-lab", "Bastion"]);
        let core = &report.sessions[0].settings;
        assert_eq!(core.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(core.username.as_deref(), Some("przm-test"));
        let edge = &report.sessions[1].settings;
        assert_eq!(edge.port, Some(2222));
        assert!(edge.identity_file.as_deref().unwrap().ends_with("id_test"));
        let v6 = &report.sessions[2].settings;
        assert_eq!(v6.host.as_deref(), Some("2001:db8::1"));
        assert_eq!(v6.port, Some(2200));
        let bastion = &report.sessions[3].settings;
        assert_eq!(bastion.host.as_deref(), Some("bastion.example.net"));
        assert_eq!(bastion.port, Some(2200));
        assert_eq!(bastion.username.as_deref(), Some("jump"));
        let notes = report.notes.join("\n");
        // dup (same address, port and user as core-alias).
        assert!(notes.contains("1 host(s) are in ~/.ssh/config"), "{notes}");
        // make_domain(...) and the loop's `host .. '.example.net'`.
        assert!(
            notes.contains("2 list(s) or item(s) are built by code"),
            "{notes}"
        );
    }

    #[test]
    fn a_menu_item_naming_a_config_alias_is_left_out() {
        let known =
            crate::sshconfig::parse("Host jumpbox\n  HostName 192.0.2.50\n", Path::new("/x"))
                .sessions;
        let report = parse(
            "config.launch_menu = { { label = 'J', args = { 'ssh', 'jumpbox' } } }",
            &known,
        );
        assert!(report.sessions.is_empty());
    }

    #[test]
    fn long_strings_and_comments() {
        let t = tokens("--[==[ a ]] b ]==] x = [[\nline]] -- end");
        assert_eq!(
            t,
            [
                Token::Name("x".into()),
                Token::Sym('='),
                Token::Str("line".into())
            ]
        );
    }
}
