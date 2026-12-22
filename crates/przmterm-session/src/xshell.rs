//! Import from Xshell's session files (`.xsh`, in its `Sessions` folder; a
//! folder there is a session folder).
//!
//! A session file is an INI file (UTF-16 since Xshell 6): `[CONNECTION]`
//! has the host, port and protocol, `[CONNECTION:AUTHENTICATION]` the user
//! name, `[CONNECTION:SSH]` the tunnels (`FwdReq_<n>_…`), `[TERMINAL]` and
//! `[TERMINAL:WINDOW]` the scrollback and font. Passwords are never
//! imported: Xshell stores them encrypted.

use std::collections::BTreeMap;
use std::path::Path;

use przmterm_core::Protocol;
use przmterm_core::forward::{Forward, ForwardKind, HostPort};

use crate::securecrt::{Imported, MAX_SCROLLBACK, Report, clean_name, decode_text, sorted_entries};
use crate::{SessionSettings, TerminalSettings};

/// The sections of an INI file: section → key → value.
type Sections = BTreeMap<String, BTreeMap<String, String>>;

fn sections(text: &str) -> Sections {
    let mut all = Sections::new();
    let mut current = String::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name.to_string();
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            all.entry(current.clone())
                .or_default()
                .insert(key.trim().to_string(), value.to_string());
        }
    }
    all
}

/// The value of `key` in `section`, when it has one.
fn get<'a>(s: &'a Sections, section: &str, key: &str) -> Option<&'a str> {
    s.get(section)
        .and_then(|keys| keys.get(key))
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
}

fn number<T: std::str::FromStr>(s: &Sections, section: &str, key: &str) -> Option<T> {
    get(s, section, key)?.parse().ok()
}

/// What sessions do that PrzmTerm does not take over, for the notes.
#[derive(Default)]
struct Left {
    /// Sessions that run a command after logging in.
    commands: Vec<String>,
    /// Sessions that log in with a key from Xshell's own key store.
    stored_keys: Vec<String>,
    /// Serial sessions with flow control, which is not taken over.
    flow: Vec<String>,
}

/// Reads Xshell's `Sessions` folder.
pub fn parse_dir(dir: &Path) -> Result<Report, String> {
    if !dir.is_dir() {
        return Err(format!("{}: not a folder", dir.display()));
    }
    let mut report = Report::default();
    let mut left = Left::default();
    walk(dir, &mut Vec::new(), &mut report, &mut left);
    if report.sessions.is_empty() && report.skipped.is_empty() {
        return Err(format!(
            "{}: no Xshell sessions (.xsh) in it",
            dir.display()
        ));
    }
    if !left.commands.is_empty() {
        report.notes.push(format!(
            "{} session(s) run a command after logging in, which PrzmTerm does not do: {}.",
            left.commands.len(),
            left.commands.join(", ")
        ));
    }
    if !left.flow.is_empty() {
        report.notes.push(format!(
            "{} serial session(s) use flow control, which was not imported (set it in the \
             session editor): {}.",
            left.flow.len(),
            left.flow.join(", ")
        ));
    }
    if !left.stored_keys.is_empty() {
        report.notes.push(format!(
            "{} session(s) use a key kept in Xshell (Tools › User Key Manager): export it \
             there and choose the file in the session editor: {}.",
            left.stored_keys.len(),
            left.stored_keys.join(", ")
        ));
    }
    Ok(report.finish())
}

fn walk(dir: &Path, trail: &mut Vec<String>, report: &mut Report, left: &mut Left) {
    for path in sorted_entries(dir) {
        let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if path.is_dir() {
            trail.push(clean_name(&file_name));
            walk(&path, trail, report, left);
            trail.pop();
            continue;
        }
        let Some(name) = file_name
            .strip_suffix(".xsh")
            .or_else(|| file_name.strip_suffix(".XSH"))
        else {
            continue;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let file = sections(&decode_text(&bytes));
        if let Some(settings) = convert(name, &file, report, left) {
            report.sessions.push(Imported {
                folder: trail.clone(),
                name: clean_name(name),
                settings,
            });
        }
    }
}

/// One session file as PrzmTerm's settings; `None` when it is left out
/// (with the reason in `report` when there is one to give).
fn convert(
    name: &str,
    f: &Sections,
    report: &mut Report,
    left: &mut Left,
) -> Option<SessionSettings> {
    let protocol = match get(f, "CONNECTION", "Protocol").unwrap_or("SSH") {
        p if p.eq_ignore_ascii_case("SSH") => Protocol::Ssh,
        p if p.eq_ignore_ascii_case("TELNET") => Protocol::Telnet,
        p if p.eq_ignore_ascii_case("SERIAL") => Protocol::Serial,
        // Local shells and remote desktops: PrzmTerm has neither yet.
        p if p.eq_ignore_ascii_case("LOCAL") || p.eq_ignore_ascii_case("RDP") => return None,
        other => {
            report.skipped.push((
                name.to_string(),
                format!("{other} sessions are not supported"),
            ));
            return None;
        }
    };
    if protocol == Protocol::Serial {
        return Some(serial(name, f, report, left));
    }
    let default_port = if protocol == Protocol::Ssh { 22 } else { 23 };
    let mut s = SessionSettings {
        protocol: (protocol != Protocol::Ssh).then_some(protocol),
        host: get(f, "CONNECTION", "Host").map(str::to_string),
        port: number::<u16>(f, "CONNECTION", "Port").filter(|&p| p != default_port),
        username: get(f, "CONNECTION:AUTHENTICATION", "UserName").map(str::to_string),
        ..SessionSettings::default()
    };
    if get(f, "CONNECTION:AUTHENTICATION", "Password").is_some() {
        report.passwords += 1;
    }
    if protocol == Protocol::Ssh {
        if get(f, "CONNECTION:AUTHENTICATION", "UserKey").is_some() {
            left.stored_keys.push(name.to_string());
        }
        if get(f, "CONNECTION:SSH", "RemoteCommand").is_some() {
            left.commands.push(name.to_string());
        }
        if number::<u8>(f, "CONNECTION:SSH", "ForwardX11") == Some(1) {
            s.x11_forwarding = Some(true);
        }
        let forwards = forwards(f, report);
        if !forwards.is_empty() {
            s.forwards = Some(forwards);
        }
    }
    s.terminal = terminal(f, report);
    Some(s)
}

/// Xshell's speeds, in the order of its list (Windows' own): `BaudRate`
/// is a position in it.
const BAUD_RATES: [u32; 15] = [
    110, 300, 600, 1200, 2400, 4800, 9600, 14400, 19200, 38400, 56000, 57600, 115_200, 128_000,
    256_000,
];

/// A serial session: `[CONNECTION:SERIAL]` keeps positions in Xshell's
/// lists: `ComPort` 0 for COM1, `BaudRate` in [`BAUD_RATES`], `DataBits`
/// 0–3 for 5–8, `Parity` none, odd, even, mark, space, `StopBits` 1, 1.5,
/// 2, `FlowCtrl` 0 for none.
fn serial(name: &str, f: &Sections, report: &mut Report, left: &mut Left) -> SessionSettings {
    use przmterm_core::serial::Parity;
    let section = "CONNECTION:SERIAL";
    let mut s = SessionSettings {
        protocol: Some(Protocol::Serial),
        serial_port: number::<u32>(f, section, "ComPort").map(|n| format!("COM{}", n + 1)),
        baud_rate: number::<usize>(f, section, "BaudRate")
            .and_then(|i| BAUD_RATES.get(i).copied())
            .filter(|&b| b != crate::DEFAULT_BAUD_RATE),
        data_bits: number::<u8>(f, section, "DataBits")
            .filter(|&i| i < 3)
            .map(|i| i + 5),
        parity: match number::<u8>(f, section, "Parity") {
            Some(1) => Some(Parity::Odd),
            Some(2) => Some(Parity::Even),
            _ => None,
        },
        stop_bits: (number::<u8>(f, section, "StopBits") == Some(2)).then_some(2),
        ..SessionSettings::default()
    };
    if number::<u8>(f, section, "FlowCtrl").unwrap_or(0) != 0 {
        left.flow.push(name.to_string());
    }
    s.terminal = terminal(f, report);
    s
}

/// The tunnels: `FwdReq_<n>_Incoming` 0 local, 1 remote, 2 dynamic; `_Port`
/// where it listens (on `_Source`, this computer by default), `_Host` and
/// `_HostPort` where connections go, `_Description` its name.
fn forwards(f: &Sections, report: &mut Report) -> Vec<Forward> {
    let ssh = "CONNECTION:SSH";
    let count: usize = number(f, ssh, "FwdReqCount").unwrap_or(0);
    let mut forwards: Vec<Forward> = Vec::new();
    for n in 0..count.min(256) {
        let key = |what: &str| format!("FwdReq_{n}_{what}");
        let kind = match number::<u8>(f, ssh, &key("Incoming")) {
            Some(0) => ForwardKind::Local,
            Some(1) => ForwardKind::Remote,
            Some(2) => ForwardKind::Dynamic,
            _ => continue,
        };
        let Some(port) = number::<u16>(f, ssh, &key("Port")) else {
            continue;
        };
        let listen = match get(f, ssh, &key("Source")) {
            Some(host)
                if !host.eq_ignore_ascii_case("localhost") && kind != ForwardKind::Remote =>
            {
                HostPort {
                    host: host.to_string(),
                    port,
                }
                .to_string()
            }
            _ => port.to_string(),
        };
        let target = match kind {
            ForwardKind::Dynamic => String::new(),
            _ => {
                let (Some(host), Some(port)) = (
                    get(f, ssh, &key("Host")),
                    number::<u16>(f, ssh, &key("HostPort")),
                ) else {
                    continue;
                };
                HostPort {
                    host: host.to_string(),
                    port,
                }
                .to_string()
            }
        };
        let forward = Forward {
            kind,
            listen,
            target,
            description: get(f, ssh, &key("Description")).unwrap_or("").to_string(),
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

fn terminal(f: &Sections, report: &mut Report) -> TerminalSettings {
    let mut t = TerminalSettings {
        font: get(f, "TERMINAL:WINDOW", "FontFace").map(str::to_string),
        font_size: number::<u16>(f, "TERMINAL:WINDOW", "FontSize").filter(|&n| n > 0),
        ..TerminalSettings::default()
    };
    if let Some(lines) = number::<usize>(f, "TERMINAL", "ScrollbackSize") {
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

    /// A fictional session file in the layout of Xshell 8, written as
    /// Xshell writes it (UTF-16 with its mark, CRLF).
    fn write_xsh(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut bytes = vec![0xff, 0xfe];
        for unit in text.replace('\n', "\r\n").encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    const SSH: &str = "[CONNECTION:SSH]
FwdReq_0_Incoming=0
FwdReq_0_Description=Web
FwdReq_1_Incoming=1
FwdReq_1_Description=Back
FwdReq_2_Incoming=2
FwdReq_2_Description=Socks
FwdReq_0_Source=localhost
FwdReq_1_Source=localhost
FwdReq_2_Source=
FwdReq_0_Port=8080
FwdReq_0_Host=192.0.2.20
FwdReq_1_Port=9090
FwdReq_1_Host=localhost
FwdReq_2_Port=1080
FwdReq_2_Host=
FwdReqCount=3
FwdReq_0_HostPort=80
FwdReq_1_HostPort=22
FwdReq_2_HostPort=0
RemoteCommand=uptime
[CONNECTION]
Port=2222
Host=192.0.2.10
Protocol=SSH
[TERMINAL]
ScrollbackSize=200000
[TERMINAL:WINDOW]
FontSize=11
FontFace=DejaVu Sans Mono
[CONNECTION:AUTHENTICATION]
Password=c2VjcmV0LWJ1dC1maWN0aW9uYWw=
UserKey=
UserName=netops
";

    #[test]
    fn reads_a_sessions_folder() {
        let dir = tempfile::tempdir().unwrap();
        write_xsh(&dir.path().join("Lab/Edge/core-sw.xsh"), SSH);
        write_xsh(
            &dir.path().join("router.xsh"),
            "[CONNECTION]\nHost=192.0.2.1\nPort=23\nProtocol=TELNET\n",
        );
        write_xsh(
            &dir.path().join("console.xsh"),
            "[CONNECTION]\nProtocol=SERIAL\n[CONNECTION:SERIAL]\nBaudRate=12\nStopBits=0\n\
             FlowCtrl=1\nParity=2\nDataBits=2\nComPort=2\n",
        );
        write_xsh(
            &dir.path().join("here.xsh"),
            "[CONNECTION]\nProtocol=LOCAL\n",
        );
        std::fs::write(dir.path().join("notes.txt"), "not a session").unwrap();

        let report = parse_dir(dir.path()).unwrap();
        let names: Vec<_> = report
            .sessions
            .iter()
            .map(|s| (s.folder.join("/"), s.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Lab/Edge".into(), "core-sw"),
                (String::new(), "console"),
                (String::new(), "router")
            ]
        );

        let sw = &report.sessions[0].settings;
        assert_eq!(sw.protocol, None, "SSH");
        assert_eq!(sw.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(sw.port, Some(2222));
        assert_eq!(sw.username.as_deref(), Some("netops"));
        let f = sw.forwards.as_deref().unwrap();
        assert_eq!(f.len(), 3);
        assert_eq!(
            (
                f[0].kind,
                f[0].listen.as_str(),
                f[0].target.as_str(),
                f[0].description.as_str()
            ),
            (ForwardKind::Local, "8080", "192.0.2.20:80", "Web")
        );
        assert_eq!(
            (f[1].kind, f[1].listen.as_str(), f[1].target.as_str()),
            (ForwardKind::Remote, "9090", "localhost:22")
        );
        assert_eq!(
            (f[2].kind, f[2].listen.as_str()),
            (ForwardKind::Dynamic, "1080")
        );
        assert_eq!(sw.terminal.font.as_deref(), Some("DejaVu Sans Mono"));
        assert_eq!(sw.terminal.font_size, Some(11));
        assert_eq!(sw.terminal.scrollback, Some(MAX_SCROLLBACK));

        let console = &report.sessions[1].settings;
        assert_eq!(console.protocol, Some(Protocol::Serial));
        assert_eq!(console.serial_port.as_deref(), Some("COM3"));
        assert_eq!(console.baud_rate, Some(115_200));
        assert_eq!(console.data_bits, Some(7));
        assert_eq!(console.parity, Some(przmterm_core::serial::Parity::Even));
        assert_eq!(console.stop_bits, None, "one stop bit");

        let router = &report.sessions[2].settings;
        assert_eq!(router.protocol, Some(Protocol::Telnet));
        assert_eq!(router.port, None, "the Telnet port");

        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        let notes = report.notes.join("\n");
        assert!(notes.contains("1 saved password"), "{notes}");
        assert!(
            notes.contains("run a command after logging in, which PrzmTerm does not do: core-sw"),
            "{notes}"
        );
        assert!(notes.contains("capped"), "{notes}");
        assert!(
            notes.contains("use flow control") && notes.contains("console"),
            "{notes}"
        );
    }

    #[test]
    fn a_folder_without_sessions_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(parse_dir(dir.path()).is_err());
        assert!(parse_dir(&dir.path().join("missing")).is_err());
    }
}
