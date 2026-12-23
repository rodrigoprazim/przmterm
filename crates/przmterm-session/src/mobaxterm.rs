//! Import from MobaXterm: its `MobaXterm.ini` (in `%APPDATA%\MobaXterm`,
//! `Documents\MobaXterm`, or next to the program in the portable edition)
//! or a `.mxtsessions` file exported from it, which has the same sections.
//! Both are Windows-1252 text.
//!
//! Each `[Bookmarks]`, `[Bookmarks_1]`… section is a folder: `SubRep=` its
//! path (`\` between levels; empty at the top), `ImgNum=` its icon, then a
//! line per session: `name=#icon#type%field%field…#font%size%…#…`. Types 0
//! (SSH), 1 (Telnet) and 8 (serial) are imported; the others (remote
//! desktops, file transfers, shells…) are left out. Passwords are never
//! imported: MobaXterm keeps them encrypted, apart from the sessions.

use std::path::Path;

use przmterm_core::Protocol;
use przmterm_core::serial::{FlowControl, Parity};

use crate::securecrt::{Imported, Report, clean_name, decode_text};
use crate::{SessionSettings, TerminalSettings};

/// What sessions do that PrzmTerm does not take over, for the notes.
#[derive(Default)]
struct Left {
    /// Sessions with a PuTTY key (`.ppk`).
    ppk: Vec<String>,
    /// Sessions whose key path starts with a MobaXterm folder name PrzmTerm
    /// does not know.
    key_places: Vec<String>,
    /// Serial sessions with DSR/DTR flow control.
    dsr_dtr: Vec<String>,
    /// SSH through a proxy.
    proxies: Vec<String>,
}

/// Reads a `MobaXterm.ini` or `.mxtsessions` file.
pub fn parse_file(path: &Path) -> Result<Report, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let report = parse(&decode_text(&bytes));
    if report.sessions.is_empty() && report.skipped.is_empty() {
        return Err(format!("{}: no MobaXterm sessions in it", path.display()));
    }
    Ok(report)
}

/// The sessions in the text of a `MobaXterm.ini` or `.mxtsessions` file.
fn parse(text: &str) -> Report {
    let mut report = Report::default();
    let mut left = Left::default();
    // In a Bookmarks section, and its folder.
    let mut folder: Option<Vec<String>> = None;
    // In [SSH_Hostkeys]: PuTTY's form, `rsa2@22:host=0x…,0x…`.
    let mut host_keys = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let bookmarks = name == "Bookmarks" || name.starts_with("Bookmarks_");
            folder = bookmarks.then(Vec::new);
            host_keys = name == "SSH_Hostkeys";
            continue;
        }
        if host_keys {
            if let Some((name, value)) = line.split_once('=')
                && let Some(key) = crate::hostkeys::from_putty(name.trim(), value.trim())
            {
                report.known_hosts.push(key);
            }
            continue;
        }
        let Some(trail) = folder.as_mut() else {
            continue;
        };
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "SubRep" => {
                *trail = value
                    .split('\\')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(clean_name)
                    .collect();
            }
            "ImgNum" => {}
            name if value.starts_with('#') => {
                if let Some(settings) = convert(name, value, &mut report, &mut left) {
                    report.sessions.push(Imported {
                        folder: trail.clone(),
                        name: clean_name(name),
                        settings,
                    });
                }
            }
            _ => {}
        }
    }
    for (what, names, note) in [
        (
            "PuTTY key",
            &left.ppk,
            "session(s) use a PuTTY key (.ppk): convert it in PuTTYgen (Conversions › Export OpenSSH key) and choose it in the session editor.",
        ),
        (
            "key in a MobaXterm folder",
            &left.key_places,
            "session(s) use a key in a folder of MobaXterm's: choose it in the session editor.",
        ),
        (
            "proxy",
            &left.proxies,
            "session(s) connect through a proxy, which was not imported.",
        ),
        (
            "DSR/DTR flow control",
            &left.dsr_dtr,
            "serial session(s) use DSR/DTR flow control, which PrzmTerm does not have.",
        ),
    ] {
        if !names.is_empty() {
            report.notes.push(format!("{} {note}", names.len()));
            report.details.push(format!("{what}: {}", names.join(", ")));
        }
    }
    report.finish()
}

/// One session line's value (`#icon#type%fields#terminal#…`) as PrzmTerm's
/// settings; `None` when it is left out (with the reason in `report`).
fn convert(
    name: &str,
    value: &str,
    report: &mut Report,
    left: &mut Left,
) -> Option<SessionSettings> {
    // "", icon, "type%fields", "font%size%…", …
    let parts: Vec<&str> = value.split('#').collect();
    let mut fields = parts.get(2)?.split('%');
    let kind = fields.next()?;
    let fields: Vec<&str> = fields.collect();
    let field = |i: usize| fields.get(i).map(|f| f.trim()).filter(|f| !f.is_empty());
    let mut s = match kind {
        "0" | "1" => {
            let ssh = kind == "0";
            let default_port = if ssh { 22 } else { 23 };
            let mut s = SessionSettings {
                protocol: (!ssh).then_some(Protocol::Telnet),
                host: field(0).map(str::to_string),
                port: field(1)
                    .and_then(|p| p.parse::<u16>().ok())
                    .filter(|&p| p != default_port),
                username: field(2).map(str::to_string),
                ..SessionSettings::default()
            };
            if ssh {
                // X11 (on by default in MobaXterm) is not taken over: here
                // it is trusted forwarding, to turn on where it is wanted.
                s.login_command = field(6).map(str::to_string);
                // The SSH gateway: its host, port and user at 7, 8 and 9.
                if let Some(host) = field(7) {
                    let user = field(9).map(|u| format!("{u}@")).unwrap_or_default();
                    let port = field(8)
                        .and_then(|p| p.parse::<u16>().ok())
                        .filter(|&p| p != 22)
                        .map(|p| format!(":{p}"))
                        .unwrap_or_default();
                    s.jump_host = Some(format!("{user}{host}{port}"));
                }
                // A proxy: its type at 18 (0 none), its host at 19.
                if field(18).is_some_and(|t| t != "0") && field(19).is_some() {
                    left.proxies.push(name.to_string());
                }
                if let Some(key) = field(13) {
                    if key.to_ascii_lowercase().ends_with(".ppk") {
                        left.ppk.push(name.to_string());
                    } else if let Some(path) = key_path(key) {
                        s.identity_file = Some(path);
                    } else {
                        left.key_places.push(name.to_string());
                    }
                }
            }
            s
        }
        "8" => serial(name, &fields, left),
        _ => {
            report.skipped.push((
                name.to_string(),
                "sessions other than SSH, Telnet and serial are not supported".into(),
            ));
            return None;
        }
    };
    s.terminal = terminal(parts.get(3).copied().unwrap_or(""));
    Some(s)
}

/// A key path, with MobaXterm's folder names (`_ProfileDir_\.ssh\id_rsa`)
/// made real; `None` when it starts with one PrzmTerm does not know.
fn key_path(key: &str) -> Option<String> {
    let Some(rest) = key.strip_prefix('_') else {
        return Some(key.to_string());
    };
    let (place, rest) = rest.split_once('_')?;
    let dir = match place {
        "ProfileDir" => dirs::home_dir()?,
        "MyDocuments" => dirs::document_dir()?,
        _ => return None,
    };
    let rest = rest.trim_start_matches(['\\', '/']);
    Some(
        dir.join(rest.replace('\\', std::path::MAIN_SEPARATOR_STR))
            .display()
            .to_string(),
    )
}

/// A serial session: the port's position (0 for COM1), the speed after a
/// `1` (`1009600`), data bits − 5, stop bits (0 one, 1 two), parity (none,
/// odd, even, mark, space), flow control (none, Xon/Xoff, RTS/CTS,
/// DSR/DTR), then the port's name as Windows gives it (`COM1  (…)`).
fn serial(name: &str, fields: &[&str], left: &mut Left) -> SessionSettings {
    let number = |i: usize| fields.get(i).and_then(|f| f.trim().parse::<u32>().ok());
    // The port's name says which; its position is the fallback.
    let port = fields
        .get(7)
        .and_then(|f| com_port(f))
        .or_else(|| number(0).map(|n| format!("COM{}", n + 1)));
    let mut s = SessionSettings {
        protocol: Some(Protocol::Serial),
        serial_port: port,
        baud_rate: number(1)
            .map(|b| b % 1_000_000)
            .filter(|&b| b > 0 && b != crate::DEFAULT_BAUD_RATE),
        data_bits: number(2).filter(|&b| b < 3).map(|b| b as u8 + 5),
        stop_bits: (number(3) == Some(1)).then_some(2),
        parity: match number(4) {
            Some(1) => Some(Parity::Odd),
            Some(2) => Some(Parity::Even),
            _ => None,
        },
        ..SessionSettings::default()
    };
    s.flow_control = match number(5) {
        Some(1) => Some(FlowControl::Software),
        Some(2) => Some(FlowControl::Hardware),
        Some(3) => {
            left.dsr_dtr.push(name.to_string());
            None
        }
        _ => None,
    };
    s
}

/// `COM3` out of `COM3  (Communications Port (COM3))`.
fn com_port(text: &str) -> Option<String> {
    let start = text.find("COM")?;
    let digits: String = text[start + 3..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (!digits.is_empty()).then(|| format!("COM{digits}"))
}

/// The terminal part: the font and its size first, the text's,
/// background's and cursor's colours (`r,g,b`) at 6, 7 and 8, the terminal
/// type at 13 (xterm, MobaXterm's default, left to PrzmTerm's).
fn terminal(part: &str) -> TerminalSettings {
    let fields: Vec<&str> = part.split('%').map(str::trim).collect();
    let field = |i: usize| fields.get(i).copied().filter(|f| !f.is_empty());
    TerminalSettings {
        font: field(0).map(str::to_string),
        font_size: field(1)
            .and_then(|f| f.parse::<u16>().ok())
            .filter(|&n| n > 0),
        foreground: field(6).and_then(crate::common::rgb_triple),
        background: field(7).and_then(crate::common::rgb_triple),
        cursor_color: field(8).and_then(crate::common::rgb_triple),
        term_type: field(13)
            .filter(|t| !t.eq_ignore_ascii_case("xterm"))
            .map(str::to_string),
        ..TerminalSettings::default()
    }
}

/// How many sessions a `MobaXterm.ini` has, for the list of what is on
/// this computer.
pub fn count(path: &Path) -> usize {
    let Ok(bytes) = std::fs::read(path) else {
        return 0;
    };
    let text = decode_text(&bytes);
    let mut bookmarks = false;
    let mut n = 0;
    for line in text.lines() {
        if let Some(name) = line.trim_end().strip_prefix('[') {
            bookmarks = name.starts_with("Bookmarks]") || name.starts_with("Bookmarks_");
        } else if bookmarks
            && line
                .split_once('=')
                .is_some_and(|(k, v)| k != "SubRep" && k != "ImgNum" && v.starts_with('#'))
        {
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fictional sessions in the layout of MobaXterm 25, as a shared
    /// `.mxtsessions` file writes them (Windows-1252, CRLF).
    fn sample() -> Vec<u8> {
        let lines = [
            "[SharedSettings]",
            "AllowedEditors=someone",
            "",
            "[Bookmarks]",
            "SubRep=Lab",
            "ImgNum=41",
            "core sw=#109#0%192.0.2.10%2222%netops%%-1%-1%sudo -i%192.0.2.1%2200%jump%-1%0%0%_ProfileDir_\\.ssh\\id_lab%%-1%0%0%5%192.0.2.2%1080%%0%0%1%%0%%%%0%-1%-1%0#Consolas%12%0%0%-1%15%236,236,236%30,30,30%0,255,0%4%-1%-1%_MyDocuments_\\MobaXterm Logs%xterm%-1%0%_Std_Colors_0_%80%24%0%1%-1%<none>%%0%0%-1%0%#0# #-1",
            "router=#98#1%192.0.2.20%23%admin%%2%%%%%0%0%%1080%%%0%-1%0#Consolas%12%0%0%-1%15#0# #-1",
            "",
            "[Bookmarks_1]",
            "SubRep=Lab\\Consoles",
            "ImgNum=41",
            "COM3  (Porta de comunica\u{e7}\u{e3}o (COM3))=#131#8%2%1115200%2%1%2%2%2%COM3  (Porta de comunica\u{e7}\u{e3}o (COM3))#Consolas%12%0#0# #-1",
            "plain=#131#8%0%1009600%3%0%0%0%2%COM1  (x)#Consolas%12#0# #-1",
            "desktop=#91#4%192.0.2.30%3389%%%#Consolas%12#0# #-1",
            "",
            "[SSH_Hostkeys]",
            "ssh-ed25519@22:192.0.2.10=ED_X,ED_Y",
            "",
        ];
        let text = lines
            .join("\r\n")
            .replace("ED_X", crate::hostkeys::tests::ED_X)
            .replace("ED_Y", crate::hostkeys::tests::ED_Y);
        // To Windows-1252: these characters are Latin-1.
        text.chars().map(|c| c as u32 as u8).collect()
    }

    fn session<'a>(r: &'a Report, name: &str) -> &'a SessionSettings {
        &r.sessions
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name} not imported"))
            .settings
    }

    #[test]
    fn reads_a_sessions_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.mxtsessions");
        std::fs::write(&path, sample()).unwrap();
        assert_eq!(count(&path), 5);
        let r = parse_file(&path).unwrap();

        let sw = session(&r, "core sw");
        assert_eq!(sw.protocol, None, "SSH");
        assert_eq!(sw.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(sw.port, Some(2222));
        assert_eq!(sw.username.as_deref(), Some("netops"));
        assert_eq!(sw.login_command.as_deref(), Some("sudo -i"));
        assert_eq!(sw.jump_host.as_deref(), Some("jump@192.0.2.1:2200"));
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("1 session(s) connect through a proxy"))
        );
        assert_eq!(sw.x11_forwarding, None, "not taken over");
        let key = sw.identity_file.as_deref().unwrap();
        assert!(
            key.ends_with("id_lab") && !key.contains("_ProfileDir_"),
            "{key}"
        );
        assert_eq!(sw.terminal.font.as_deref(), Some("Consolas"));
        assert_eq!(sw.terminal.font_size, Some(12));
        assert_eq!(sw.terminal.foreground.as_deref(), Some("#ececec"));
        assert_eq!(sw.terminal.background.as_deref(), Some("#1e1e1e"));
        assert_eq!(sw.terminal.cursor_color.as_deref(), Some("#00ff00"));
        assert_eq!(sw.terminal.term_type, None, "xterm");

        let router = session(&r, "router");
        assert_eq!(router.protocol, Some(Protocol::Telnet));
        assert_eq!(router.port, None, "the Telnet port");
        assert_eq!(router.username.as_deref(), Some("admin"));
        assert_eq!(router.login_command, None);

        let console = r
            .sessions
            .iter()
            .find(|s| s.name.starts_with("COM3"))
            .unwrap();
        assert_eq!(console.name, "COM3  (Porta de comunicação (COM3))");
        assert_eq!(console.folder, ["Lab", "Consoles"]);
        let c = &console.settings;
        assert_eq!(c.protocol, Some(Protocol::Serial));
        assert_eq!(c.serial_port.as_deref(), Some("COM3"));
        assert_eq!(c.baud_rate, Some(115_200));
        assert_eq!(c.data_bits, Some(7));
        assert_eq!(c.stop_bits, Some(2));
        assert_eq!(c.parity, Some(Parity::Even));
        assert_eq!(c.flow_control, Some(FlowControl::Hardware));

        let plain = session(&r, "plain");
        assert_eq!(plain.serial_port.as_deref(), Some("COM1"));
        assert_eq!(plain.baud_rate, None, "9600 is the default");
        assert_eq!(plain.data_bits, None, "8 is the default");
        assert_eq!(plain.stop_bits, None);
        assert_eq!(plain.parity, None);
        assert_eq!(plain.flow_control, None);

        assert_eq!(r.sessions.len(), 4);
        assert_eq!(r.skipped.len(), 1, "the remote desktop");
        assert_eq!(
            r.known_hosts,
            [format!(
                "192.0.2.10 ssh-ed25519 {}",
                crate::hostkeys::tests::ED
            )]
        );
        assert_eq!(r.sessions[0].folder, ["Lab"]);
    }

    #[test]
    fn serial_lines_and_keys() {
        let mut left = Left::default();
        // 57600, 6 bits, odd, one stop bit, Xon/Xoff.
        let fields = ["0", "1057600", "1", "0", "1", "1", "2", "COM1  (x)"];
        let s = serial("a", &fields, &mut left);
        assert_eq!(s.baud_rate, Some(57_600));
        assert_eq!(s.data_bits, Some(6));
        assert_eq!(s.parity, Some(Parity::Odd));
        assert_eq!(s.stop_bits, None);
        assert_eq!(s.flow_control, Some(FlowControl::Software));
        // No name: the position.
        let s = serial("b", &["4", "1009600", "3", "0", "0", "3"], &mut left);
        assert_eq!(s.serial_port.as_deref(), Some("COM5"));
        assert_eq!(s.flow_control, None);
        assert_eq!(left.dsr_dtr, ["b"]);

        assert_eq!(key_path(r"C:\keys\lab").as_deref(), Some(r"C:\keys\lab"));
        assert_eq!(key_path(r"_SomewhereElse_\lab"), None);
        assert_eq!(
            com_port("COM12  (USB Serial Port (COM12))").as_deref(),
            Some("COM12")
        );
        assert_eq!(com_port("ttyUSB0"), None);
    }

    #[test]
    fn a_file_without_sessions_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("MobaXterm.ini");
        std::fs::write(&path, "[Misc]\r\nTheme=1\r\n").unwrap();
        assert!(parse_file(&path).is_err());
    }
}
