//! Import from PuTTY's saved sessions: on Windows the registry
//! (`HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions`, a key per
//! session) or a `.reg` file exported from it; on Linux and macOS the
//! `~/.putty/sessions` folder (a file per session, `Key=value` lines).
//! Session names are URL-encoded (`%20` for a space) in all three.
//!
//! PuTTY keeps no passwords. Its keys are `.ppk` files, which PrzmTerm does
//! not read: the notes say to convert them.

use std::collections::BTreeMap;
use std::path::Path;

use przmterm_core::Protocol;
use przmterm_core::forward::{Forward, ForwardKind};
use przmterm_core::serial::{FlowControl, Parity};

use crate::securecrt::{Imported, MAX_SCROLLBACK, Report, clean_name, decode_text};
use crate::{SessionSettings, TerminalSettings};

/// The registry key that holds the sessions, under `HKEY_CURRENT_USER`.
pub const REGISTRY_KEY: &str = r"Software\SimonTatham\PuTTY\Sessions";

/// One value of a session: text, or a number (a registry DWORD).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Number(u32),
}

/// A session's values by name.
pub type Values = BTreeMap<String, Value>;

/// `%XX` escapes decoded (PuTTY's session names).
fn unescape(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = name
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn text<'a>(v: &'a Values, key: &str) -> Option<&'a str> {
    match v.get(key) {
        Some(Value::Text(s)) if !s.trim().is_empty() => Some(s.trim()),
        _ => None,
    }
}

fn number(v: &Values, key: &str) -> Option<u32> {
    match v.get(key) {
        Some(Value::Number(n)) => Some(*n),
        // The files of Linux and macOS have numbers as text.
        Some(Value::Text(s)) => s.trim().parse().ok(),
        None => None,
    }
}

/// The sessions of a `.reg` file exported from PuTTY's key (`reg export`,
/// or *Export* in the Registry Editor): UTF-16 or UTF-8.
pub fn parse_reg(text: &str) -> Result<Report, String> {
    let mut sessions: Vec<(String, Values)> = Vec::new();
    // PuTTY's accepted host keys, when the export has them (all of PuTTY's
    // key exported, not only its sessions).
    let mut host_keys: Vec<String> = Vec::new();
    let mut in_host_keys = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(path) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_host_keys = path
                .to_ascii_lowercase()
                .ends_with(r"\simontatham\putty\sshhostkeys");
            let marker = r"\simontatham\putty\sessions\";
            // Another key (the host keys, PuTTY's own): an empty name, so
            // that its values are dropped below.
            let name = path
                .to_ascii_lowercase()
                .find(marker)
                .map(|at| unescape(&path[at + marker.len()..]))
                .unwrap_or_default();
            sessions.push((name, Values::new()));
            continue;
        }
        let Some((_, values)) = sessions.last_mut() else {
            continue;
        };
        let Some(rest) = line.strip_prefix('"') else {
            continue;
        };
        let Some((name, value)) = rest.split_once("\"=") else {
            continue;
        };
        if in_host_keys {
            if let Some(key) = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .and_then(|v| crate::hostkeys::from_putty(name, v))
            {
                host_keys.push(key);
            }
            continue;
        }
        let value = if let Some(hex) = value.strip_prefix("dword:") {
            match u32::from_str_radix(hex.trim(), 16) {
                Ok(n) => Value::Number(n),
                Err(_) => continue,
            }
        } else if let Some(quoted) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            Value::Text(quoted.replace("\\\"", "\"").replace("\\\\", "\\"))
        } else {
            continue;
        };
        values.insert(name.to_string(), value);
    }
    sessions.retain(|(name, _)| !name.is_empty());
    if sessions.is_empty() {
        return Err("no PuTTY sessions in it (no …\\SimonTatham\\PuTTY\\Sessions\\… keys)".into());
    }
    let mut report = convert_all(sessions);
    report.known_hosts = host_keys;
    Ok(report)
}

/// The sessions of PuTTY's folder on Linux and macOS (`~/.putty/sessions`).
pub fn parse_dir(dir: &Path) -> Result<Report, String> {
    let mut sessions = Vec::new();
    for path in crate::securecrt::sorted_entries(dir) {
        let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if !path.is_file() {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let values: Values = decode_text(&bytes)
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_string(), Value::Text(v.to_string())))
            .collect();
        sessions.push((unescape(&file_name), values));
    }
    if sessions.is_empty() {
        return Err(format!("{}: no PuTTY sessions in it", dir.display()));
    }
    let mut report = convert_all(sessions);
    // ~/.putty/sshhostkeys: `rsa2@22:host 0x…,0x…` a line.
    if let Some(file) = dir.parent().map(|p| p.join("sshhostkeys"))
        && let Ok(bytes) = std::fs::read(file)
    {
        report.known_hosts = decode_text(&bytes)
            .lines()
            .filter_map(|l| l.trim().split_once(' '))
            .filter_map(|(name, value)| crate::hostkeys::from_putty(name, value.trim()))
            .collect();
    }
    Ok(report)
}

/// A `.reg` file, or PuTTY's `sessions` folder.
pub fn parse_file(path: &Path) -> Result<Report, String> {
    if path.is_dir() {
        return parse_dir(path);
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_reg(&decode_text(&bytes))
}

/// The sessions in this user's registry.
#[cfg(windows)]
pub fn parse_registry() -> Result<Report, String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, RegType};
    let root = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(REGISTRY_KEY)
        .map_err(|e| format!("PuTTY's sessions: {e}"))?;
    let mut sessions = Vec::new();
    for name in root.enum_keys().filter_map(Result::ok) {
        let Ok(key) = root.open_subkey(&name) else {
            continue;
        };
        let mut values = Values::new();
        for (value_name, raw) in key.enum_values().filter_map(Result::ok) {
            let value = match raw.vtype {
                RegType::REG_DWORD => match <[u8; 4]>::try_from(&raw.bytes[..]) {
                    Ok(b) => Value::Number(u32::from_le_bytes(b)),
                    Err(_) => continue,
                },
                RegType::REG_SZ | RegType::REG_EXPAND_SZ => Value::Text(raw.to_string()),
                _ => continue,
            };
            values.insert(value_name, value);
        }
        sessions.push((unescape(&name), values));
    }
    if sessions.is_empty() {
        return Err("PuTTY has no saved sessions".into());
    }
    let mut report = convert_all(sessions);
    if let Ok(keys) =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\SimonTatham\PuTTY\SshHostKeys")
    {
        report.known_hosts = keys
            .enum_values()
            .filter_map(Result::ok)
            .filter_map(|(name, raw)| crate::hostkeys::from_putty(&name, raw.to_string().trim()))
            .collect();
    }
    Ok(report)
}

/// How many sessions this user's registry has, without reading them.
#[cfg(windows)]
pub fn registry_count() -> usize {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(REGISTRY_KEY)
        .map(|k| {
            k.enum_keys()
                .filter_map(Result::ok)
                .filter(|n| n != "Default%20Settings")
                .count()
        })
        .unwrap_or(0)
}

/// What sessions do that PrzmTerm does not take over, for the notes.
#[derive(Default)]
struct Left {
    ppk: Vec<String>,
    proxies: Vec<String>,
}

fn convert_all(sessions: Vec<(String, Values)>) -> Report {
    let mut report = Report::default();
    let mut left = Left::default();
    for (name, values) in sessions {
        // The settings new sessions start from, not a session.
        if name == "Default Settings" {
            continue;
        }
        if let Some(settings) = convert(&name, &values, &mut report, &mut left) {
            report.sessions.push(Imported {
                folder: Vec::new(),
                name: clean_name(&name),
                settings,
            });
        }
    }
    for (what, names, note) in [
        (
            "PuTTY key",
            &left.ppk,
            "session(s) use a PuTTY key (.ppk): convert it in PuTTYgen (Conversions › Export OpenSSH key) and choose it in the session editor.",
        ),
        (
            "proxy",
            &left.proxies,
            "session(s) connect through a proxy, which was not imported.",
        ),
    ] {
        if !names.is_empty() {
            report.notes.push(format!("{} {note}", names.len()));
            report.details.push(format!("{what}: {}", names.join(", ")));
        }
    }
    report.finish()
}

fn convert(
    name: &str,
    v: &Values,
    report: &mut Report,
    left: &mut Left,
) -> Option<SessionSettings> {
    let protocol = match text(v, "Protocol").unwrap_or("ssh") {
        "ssh" => Protocol::Ssh,
        "telnet" => Protocol::Telnet,
        "serial" => Protocol::Serial,
        other => {
            report.skipped.push((
                name.to_string(),
                format!("{other} sessions are not supported"),
            ));
            return None;
        }
    };
    let mut s = SessionSettings {
        protocol: (protocol != Protocol::Ssh).then_some(protocol),
        ..SessionSettings::default()
    };
    match protocol {
        Protocol::Ssh | Protocol::Telnet => {
            let default_port = if protocol == Protocol::Ssh { 22 } else { 23 };
            // PuTTY takes `user@host` as the host too.
            let (user, host) = match text(v, "HostName") {
                Some(h) => match h.rsplit_once('@') {
                    Some((u, h)) => (Some(u), Some(h)),
                    None => (None, Some(h)),
                },
                None => (None, None),
            };
            s.host = host.map(str::to_string);
            s.username = text(v, "UserName").or(user).map(str::to_string);
            s.port = number(v, "PortNumber")
                .and_then(|p| u16::try_from(p).ok())
                .filter(|&p| p != default_port && p != 0);
        }
        Protocol::Serial => {
            s.serial_port = text(v, "SerialLine").map(str::to_string);
            s.baud_rate =
                number(v, "SerialSpeed").filter(|&b| b != 0 && b != crate::DEFAULT_BAUD_RATE);
            s.data_bits = number(v, "SerialDataBits")
                .and_then(|b| u8::try_from(b).ok())
                .filter(|&b| (5..8).contains(&b));
            // In half bits: 2 is one stop bit.
            s.stop_bits = (number(v, "SerialStopHalfbits") == Some(4)).then_some(2);
            s.parity = match number(v, "SerialParity") {
                Some(1) => Some(Parity::Odd),
                Some(2) => Some(Parity::Even),
                _ => None,
            };
            s.flow_control = match number(v, "SerialFlowControl") {
                Some(1) => Some(FlowControl::Software),
                Some(2) => Some(FlowControl::Hardware),
                // 0 none, 3 DSR/DTR (not a choice in PrzmTerm).
                _ => None,
            };
        }
        Protocol::Local => {}
    }
    if protocol == Protocol::Ssh {
        if text(v, "PublicKeyFile").is_some() {
            left.ppk.push(name.to_string());
        }
        s.login_command = text(v, "RemoteCommand").map(str::to_string);
        if number(v, "X11Forward") == Some(1) {
            s.x11_forwarding = Some(true);
        }
        let forwards = forwards(text(v, "PortForwardings").unwrap_or(""), report);
        if !forwards.is_empty() {
            s.forwards = Some(forwards);
        }
    }
    if protocol != Protocol::Serial && number(v, "ProxyMethod").unwrap_or(0) != 0 {
        left.proxies.push(name.to_string());
    }
    s.terminal = terminal(v, report);
    extras(v, &mut s, report);
    Some(s)
}

/// The log (`LogType` 1 or 2: printable or all output; `LogFileName` with
/// `&H` the host, `&Y` `&M` `&D` the date, `&T` the time), the keepalive
/// (`PingIntervalSecs`), the terminal type (xterm, PuTTY's default, left
/// to PrzmTerm's) and the colours changed from PuTTY's own (`Colour0` the
/// text, `Colour2` the background, `Colour5` the cursor).
fn extras(v: &Values, s: &mut SessionSettings, report: &mut Report) {
    if matches!(number(v, "LogType"), Some(1 | 2)) {
        s.log.enabled = Some(true);
    }
    if let Some(name) = text(v, "LogFileName") {
        let codes = [
            ('H', "%H"),
            ('Y', "%Y"),
            ('M', "%M"),
            ('D', "%D"),
            ('T', "%h%m%s"),
        ];
        s.log.path = Some(crate::common::log_template(name, '&', &codes, report));
    }
    if let Some(secs) = number(v, "PingIntervalSecs").filter(|&n| n > 0) {
        s.keepalive = Some(secs);
    }
    s.terminal.term_type = text(v, "TerminalType")
        .filter(|t| !t.eq_ignore_ascii_case("xterm"))
        .map(str::to_string);
    let colour = |key: &str, putty_default: &str| {
        text(v, key)
            .filter(|c| c.replace(' ', "") != putty_default)
            .and_then(crate::common::rgb_triple)
    };
    s.terminal.foreground = colour("Colour0", "187,187,187");
    s.terminal.background = colour("Colour2", "0,0,0");
    s.terminal.cursor_color = colour("Colour5", "0,255,0");
}

/// `PortForwardings`: comma-separated `L8080=host:80`, `R9090=host:22`,
/// `D1080` (or `D1080=`), the listening side optionally `address:port`,
/// optionally after `4` or `6` (the address family).
fn forwards(list: &str, report: &mut Report) -> Vec<Forward> {
    let mut forwards: Vec<Forward> = Vec::new();
    for item in list.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        let item = item.trim_start_matches(['4', '6']);
        let mut chars = item.chars();
        let kind = match chars.next() {
            Some('L') => ForwardKind::Local,
            Some('R') => ForwardKind::Remote,
            Some('D') => ForwardKind::Dynamic,
            _ => continue,
        };
        let rest = chars.as_str();
        let (listen, target) = rest.split_once('=').unwrap_or((rest, ""));
        let forward = Forward {
            kind,
            listen: listen.trim().to_string(),
            target: if kind == ForwardKind::Dynamic {
                String::new()
            } else {
                target.trim().to_string()
            },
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

fn terminal(v: &Values, report: &mut Report) -> TerminalSettings {
    let mut t = TerminalSettings {
        font: text(v, "Font").map(str::to_string),
        font_size: number(v, "FontHeight")
            .and_then(|n| u16::try_from(n).ok())
            .filter(|&n| n > 0),
        ..TerminalSettings::default()
    };
    if let Some(lines) = number(v, "ScrollbackLines").and_then(|n| usize::try_from(n).ok()) {
        if lines > MAX_SCROLLBACK {
            report.capped += 1;
        }
        t.scrollback = Some(lines.min(MAX_SCROLLBACK));
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fictional export in the layout of `reg export`.
    const REG: &str = r#"Windows Registry Editor Version 5.00

[HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions\Default%20Settings]
"HostName"=""

[HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions\core%20sw]
"Present"=dword:00000001
"HostName"="192.0.2.10"
"Protocol"="ssh"
"PortNumber"=dword:000008ae
"UserName"="netops"
"RemoteCommand"="sudo -i"
"LogType"=dword:00000002
"LogFileName"="C:\\logs\\&H-&Y&M&D-&P.log"
"PingIntervalSecs"=dword:0000003c
"TerminalType"="vt220"
"Colour0"="200,200,200"
"Colour2"="0,0,0"
"PublicKeyFile"="C:\\Users\\someone\\keys\\lab.ppk"
"ProxyMethod"=dword:00000000
"Font"="Consolas"
"FontHeight"=dword:0000000b
"ScrollbackLines"=dword:000009c4
"PortForwardings"="L8080=192.0.2.20:80,D1080=,R9090=localhost:22,4L127.0.0.1:8443=192.0.2.20:443"

[HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions\router]
"HostName"="admin@192.0.2.1"
"Protocol"="telnet"
"PortNumber"=dword:00000017

[HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions\console]
"Protocol"="serial"
"SerialLine"="COM3"
"SerialSpeed"=dword:0001c200
"SerialDataBits"=dword:00000008
"SerialStopHalfbits"=dword:00000002
"SerialParity"=dword:00000000
"SerialFlowControl"=dword:00000002

[HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions\old]
"Protocol"="rlogin"

[HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\SshHostKeys]
"ssh-ed25519@2222:192.0.2.10"="ED_X,ED_Y"
"unknown@22:192.0.2.11"="0x1"

[HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\SshHostKeys]
"ssh-ed25519@22:192.0.2.10"="0x1234"
"#;

    fn session<'a>(r: &'a Report, name: &str) -> &'a SessionSettings {
        &r.sessions.iter().find(|s| s.name == name).unwrap().settings
    }

    #[test]
    fn reads_an_exported_registry_file() {
        use crate::hostkeys::tests::{ED, ED_X, ED_Y};
        let r = parse_reg(&REG.replace("ED_X", ED_X).replace("ED_Y", ED_Y)).unwrap();
        assert_eq!(
            r.known_hosts,
            [format!("[192.0.2.10]:2222 ssh-ed25519 {ED}")]
        );
        let names: Vec<_> = r.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["core sw", "router", "console"]);

        let sw = session(&r, "core sw");
        assert_eq!(sw.protocol, None, "SSH");
        assert_eq!(sw.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(sw.port, Some(2222));
        assert_eq!(sw.username.as_deref(), Some("netops"));
        assert_eq!(sw.login_command.as_deref(), Some("sudo -i"));
        assert_eq!(sw.log.enabled, Some(true));
        assert_eq!(sw.log.path.as_deref(), Some(r"C:\logs\%H-%Y%M%D-.log"));
        assert_eq!(sw.keepalive, Some(60));
        assert_eq!(sw.terminal.term_type.as_deref(), Some("vt220"));
        assert_eq!(sw.terminal.foreground.as_deref(), Some("#c8c8c8"));
        assert_eq!(sw.terminal.background, None, "PuTTY's own");
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("1 log file name(s) lost"))
        );
        assert_eq!(sw.identity_file, None, "a .ppk key is not read");
        assert_eq!(sw.terminal.font.as_deref(), Some("Consolas"));
        assert_eq!(sw.terminal.font_size, Some(11));
        assert_eq!(sw.terminal.scrollback, Some(2500));
        let f = sw.forwards.as_deref().unwrap();
        let got: Vec<_> = f
            .iter()
            .map(|f| (f.kind, f.listen.as_str(), f.target.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (ForwardKind::Local, "8080", "192.0.2.20:80"),
                (ForwardKind::Dynamic, "1080", ""),
                (ForwardKind::Remote, "9090", "localhost:22"),
                (ForwardKind::Local, "127.0.0.1:8443", "192.0.2.20:443"),
            ]
        );

        let router = session(&r, "router");
        assert_eq!(router.protocol, Some(Protocol::Telnet));
        assert_eq!(router.host.as_deref(), Some("192.0.2.1"));
        assert_eq!(router.username.as_deref(), Some("admin"));
        assert_eq!(router.port, None);

        let console = session(&r, "console");
        assert_eq!(console.protocol, Some(Protocol::Serial));
        assert_eq!(console.serial_port.as_deref(), Some("COM3"));
        assert_eq!(console.baud_rate, Some(115_200));
        assert_eq!(console.stop_bits, None, "one stop bit");
        assert_eq!(console.flow_control, Some(FlowControl::Hardware));

        assert_eq!(
            r.skipped,
            [("old".into(), "rlogin sessions are not supported".into())]
        );
        let notes = r.notes.join("\n");
        assert!(
            notes.contains("1 session(s) use a PuTTY key (.ppk)"),
            "{notes}"
        );
        assert!(r.details.join("\n").contains("PuTTY key: core sw"));
    }

    #[test]
    fn reads_a_utf16_file_and_the_unix_folder() {
        let dir = tempfile::tempdir().unwrap();
        let reg = dir.path().join("putty.reg");
        let mut bytes = vec![0xff, 0xfe];
        for unit in REG.replace('\n', "\r\n").encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        std::fs::write(&reg, bytes).unwrap();
        assert_eq!(parse_file(&reg).unwrap().sessions.len(), 3);

        let sessions = dir.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        std::fs::write(
            sessions.join("lab%20box"),
            "HostName=192.0.2.30\nProtocol=ssh\nPortNumber=2200\nUserName=ops\n",
        )
        .unwrap();
        let r = parse_file(&sessions).unwrap();
        assert_eq!(r.sessions[0].name, "lab box");
        assert_eq!(r.sessions[0].settings.port, Some(2200));
        assert_eq!(r.sessions[0].settings.username.as_deref(), Some("ops"));

        assert!(parse_reg("Windows Registry Editor Version 5.00\n").is_err());
    }
}
