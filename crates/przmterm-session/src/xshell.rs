//! Import from Xshell's session files (`.xsh`, in its `Sessions` folder; a
//! folder there is a session folder), or from its export (*File › Export*,
//! an `.xts` file: a ZIP archive whose `Xshell` folder holds the sessions
//! as they are in `Sessions`).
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

use std::collections::HashMap;

use przmterm_core::keywords::{Keyword, KeywordSet};

use crate::archive::Archive;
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
    /// Sessions that log in with a key from Xshell's own key store.
    stored_keys: Vec<String>,
    /// Serial sessions with flow control, which is not taken over.
    flow: Vec<String>,
    /// The colour scheme each session names: its place in the report.
    schemes: Vec<(usize, String)>,
}

/// Xshell's files beside its sessions: quick buttons
/// (`QuickButton Files\*.qbl`), highlight sets (`HighlightSet Files\*.hls`)
/// and colour schemes (`ColorScheme Files\*.scs`).
#[derive(Default)]
struct Extras {
    /// Each file's name (without its extension) and text.
    buttons: Vec<(String, String)>,
    highlights: Vec<(String, String)>,
    /// By name, lower case: the text's and the background's colours.
    schemes: HashMap<String, (Option<String>, Option<String>)>,
}

impl Extras {
    /// Takes `file` if it is one of these, in a folder named `folder`.
    fn take(&mut self, folder: &str, file: &str, bytes: &[u8]) {
        let folder = folder.to_ascii_lowercase();
        let lower = file.to_ascii_lowercase();
        let stem = |ext: &str| {
            lower
                .strip_suffix(ext)
                .map(|_| file[..file.len() - ext.len()].to_string())
        };
        if folder == "quickbutton files"
            && let Some(name) = stem(".qbl")
        {
            self.buttons.push((name, decode_text(bytes)));
        } else if folder == "highlightset files"
            && let Some(name) = stem(".hls")
        {
            self.highlights.push((name, decode_text(bytes)));
        } else if folder == "colorscheme files"
            && let Some(name) = stem(".scs")
        {
            let f = sections(&decode_text(bytes));
            let colour = |key: &str| get(&f, "Color Scheme", key).and_then(crate::common::rgb_hex);
            self.schemes
                .insert(name.to_lowercase(), (colour("text"), colour("background")));
        }
    }

    /// The files in the folders beside a `Sessions` folder.
    fn beside(sessions: &Path) -> Extras {
        let mut extras = Extras::default();
        let Some(xshell) = sessions.parent() else {
            return extras;
        };
        // The files in the folder and in the folders in it.
        fn files(dir: &Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
            for path in sorted_entries(dir) {
                if path.is_dir() {
                    if depth < 3 {
                        files(&path, depth + 1, out);
                    }
                } else {
                    out.push(path);
                }
            }
        }
        for folder in [
            "QuickButton Files",
            "HighlightSet Files",
            "ColorScheme Files",
        ] {
            let mut found = Vec::new();
            files(&xshell.join(folder), 0, &mut found);
            for path in found {
                if let (Some(name), Ok(bytes)) = (
                    path.file_name().map(|n| n.to_string_lossy().into_owned()),
                    std::fs::read(&path),
                ) {
                    extras.take(folder, &name, &bytes);
                }
            }
        }
        extras
    }

    /// Buttons, keyword sets and the sessions' colours, into `report`.
    fn apply(self, report: &mut Report, left: &Left) {
        for (name, text) in &self.buttons {
            quick_buttons(name, text, report);
        }
        for (name, text) in &self.highlights {
            if let Some(set) = highlight_set(text) {
                report.keyword_sets.push((clean_name(name), set));
            }
        }
        for (index, scheme) in &left.schemes {
            if let (Some((text, background)), Some(session)) = (
                self.schemes.get(&scheme.to_lowercase()),
                report.sessions.get_mut(*index),
            ) {
                session.settings.terminal.foreground = text.clone();
                session.settings.terminal.background = background.clone();
            }
        }
    }
}

/// A quick button set (`[QuickButton]`: `Button_<n>_Name`, `_Desc`,
/// `_Type` 1 for sending text, `_Action` the text with `\\r`-style escapes)
/// as a button group of the same name.
fn quick_buttons(name: &str, text: &str, report: &mut Report) {
    let f = sections(text);
    let group_name = clean_name(name);
    let mut group = crate::buttons::ButtonTab {
        name: group_name.clone(),
        buttons: Vec::new(),
    };
    let count: usize = number(&f, "Info", "Count").unwrap_or(0);
    for n in 0..count.min(1000) {
        let key = |what: &str| format!("Button_{n}_{what}");
        let label = get(&f, "QuickButton", &key("Name")).unwrap_or_default();
        if get(&f, "QuickButton", &key("Type")) != Some("1") {
            report.other_buttons += 1;
            continue;
        }
        // In the file `\\` is a backslash: `\\r` is the escape `\r`, as
        // PrzmTerm writes it.
        let send = f
            .get("QuickButton")
            .and_then(|q| q.get(&key("Action")))
            .map(|a| a.replace("\\\\", "\\"))
            .unwrap_or_default();
        let description = get(&f, "QuickButton", &key("Desc")).unwrap_or_default();
        group.buttons.push(crate::common::send_button(
            &group_name,
            label,
            send,
            description,
            report,
        ));
    }
    if !group.buttons.is_empty() {
        report.button_groups.push(group);
    }
}

/// A highlight set (`[Keyword_<n>]`: `Keyword`, `UseRegex`, `CaseSens`,
/// `Bold`, `Enable`; colours as `TextColorRGB`/`BackColorRGB`, or a place
/// in `[Colors] Colors` from 281 on; `TermBackColor=1` keeps the
/// background) as a keyword set.
fn highlight_set(text: &str) -> Option<KeywordSet> {
    let f = sections(text);
    let palette: Vec<&str> = get(&f, "Colors", "Colors")
        .map(|c| c.split(',').collect())
        .unwrap_or_default();
    let colour = |section: &str, rgb: &str, index: &str| {
        get(&f, section, rgb)
            .and_then(crate::common::rgb_hex)
            .or_else(|| {
                let i = number::<usize>(&f, section, index)?.checked_sub(281)?;
                palette.get(i).and_then(|c| crate::common::rgb_hex(c))
            })
    };
    let mut rules = Vec::new();
    let mut case = Vec::new();
    for n in 0..1000 {
        let section = format!("Keyword_{n}");
        if !f.contains_key(&section) {
            break;
        }
        let Some(word) = get(&f, &section, "Keyword") else {
            continue;
        };
        if get(&f, &section, "Enable") == Some("0") {
            continue;
        }
        let regex = get(&f, &section, "UseRegex") == Some("1");
        case.push(get(&f, &section, "CaseSens") == Some("1"));
        rules.push(Keyword {
            text: if regex {
                String::new()
            } else {
                word.to_string()
            },
            regex: if regex {
                word.to_string()
            } else {
                String::new()
            },
            color: colour(&section, "TextColorRGB", "TextColorIndex"),
            background: if get(&f, &section, "TermBackColor") == Some("1") {
                None
            } else {
                colour(&section, "BackColorRGB", "BackColorIndex")
            },
            bold: get(&f, &section, "Bold") == Some("1"),
        });
    }
    (!rules.is_empty()).then(|| KeywordSet {
        // One setting for the whole set here: case only when every word
        // has it.
        match_case: case.iter().all(|&c| c),
        rules,
        unknown: Vec::new(),
    })
}

/// Reads Xshell's `Sessions` folder, an export of it (`.xts`) or one
/// session file (`.xsh`).
pub fn parse_path(path: &Path) -> Result<Report, String> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref() {
        _ if path.is_dir() => parse_dir(path),
        Some("xts") => parse_xts(path),
        Some("xsh") => {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut report = Report::default();
            let mut left = Left::default();
            add(&name, Vec::new(), &bytes, &mut report, &mut left);
            finish(report, left, path)
        }
        _ => Err(format!(
            "{}: not Xshell's Sessions folder, an export (.xts) or a session (.xsh)",
            path.display()
        )),
    }
}

/// Reads Xshell's `Sessions` folder.
pub fn parse_dir(dir: &Path) -> Result<Report, String> {
    if !dir.is_dir() {
        return Err(format!("{}: not a folder", dir.display()));
    }
    let mut report = Report::default();
    let mut left = Left::default();
    walk(dir, &mut Vec::new(), &mut report, &mut left);
    report.known_hosts = host_keys_beside(dir);
    Extras::beside(dir).apply(&mut report, &left);
    finish(report, left, dir)
}

/// The `.xsh` files of an export (`.xts`): those in its `Xshell` folder,
/// with the folders under it.
fn xts_sessions(archive: &mut Archive) -> Vec<(usize, Vec<String>, String)> {
    archive
        .names()
        .into_iter()
        .filter_map(|(i, name)| {
            let mut parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
            let file = parts.pop()?;
            let stem = file
                .strip_suffix(".xsh")
                .or_else(|| file.strip_suffix(".XSH"))?;
            if !parts.first()?.eq_ignore_ascii_case("Xshell") {
                return None;
            }
            let folder = parts[1..].iter().map(|p| clean_name(p)).collect();
            Some((i, folder, stem.to_string()))
        })
        .collect()
}

/// Reads an export of Xshell's sessions (`.xts`).
pub fn parse_xts(path: &Path) -> Result<Report, String> {
    let mut archive = Archive::open(path)?;
    let mut report = Report::default();
    let mut left = Left::default();
    for (i, folder, name) in xts_sessions(&mut archive) {
        if let Ok(bytes) = archive.read(i, MAX_SESSION_FILE) {
            add(&name, folder, &bytes, &mut report, &mut left);
        }
    }
    // The host keys it accepted (com/SECSH/HostKeys/key_<host>_<port>.pub),
    // and the buttons, highlight sets and colour schemes (xsl/<folder>/…).
    let mut extras = Extras::default();
    for (i, name) in archive.names() {
        // In one of those folders, or a folder in it.
        let parts: Vec<&str> = name.split('/').collect();
        if let Some((file, folders)) = parts.split_last()
            && let Some(folder) = folders.iter().find(|f| {
                [
                    "quickbutton files",
                    "highlightset files",
                    "colorscheme files",
                ]
                .contains(&f.to_ascii_lowercase().as_str())
            })
            && let Ok(bytes) = archive.read(i, MAX_SESSION_FILE)
        {
            extras.take(folder, file, &bytes);
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.contains("/hostkeys/")
            && let Some(file_name) = name.rsplit('/').next()
            && let Ok(bytes) = archive.read(i, MAX_SESSION_FILE)
            && let Some(key) = host_key(file_name, &bytes)
        {
            report.known_hosts.push(key);
        }
    }
    extras.apply(&mut report, &left);
    finish(report, left, path)
}

/// One of Xshell's host key files, `key_<host>_<port>.pub` (RFC 4716), as
/// a `known_hosts` line.
fn host_key(file_name: &str, bytes: &[u8]) -> Option<String> {
    let stem = file_name.strip_suffix(".pub")?.strip_prefix("key_")?;
    let (host, port) = stem.rsplit_once('_')?;
    crate::hostkeys::from_rfc4716(&[host], port.parse().ok()?, &decode_text(bytes))
}

/// The host keys of the data folder a `Sessions` folder is in
/// (`<data>\Xshell\Sessions`): its `HostKeys` folder, a few levels down.
fn host_keys_beside(sessions: &Path) -> Vec<String> {
    let is = |p: &Path, name: &str| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
    };
    let Some(data) = Some(sessions)
        .filter(|s| is(s, "Sessions"))
        .and_then(Path::parent)
        .filter(|x| is(x, "Xshell"))
        .and_then(Path::parent)
    else {
        return Vec::new();
    };
    fn find(dir: &Path, depth: usize) -> Option<std::path::PathBuf> {
        for path in sorted_entries(dir) {
            if !path.is_dir() {
                continue;
            }
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("HostKeys"))
            {
                return Some(path);
            }
            if depth < 3
                && let Some(found) = find(&path, depth + 1)
            {
                return Some(found);
            }
        }
        None
    }
    let Some(keys) = find(data, 0) else {
        return Vec::new();
    };
    sorted_entries(&keys)
        .iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            host_key(&name, &std::fs::read(p).ok()?)
        })
        .collect()
}

/// How many sessions an export (`.xts`) has.
pub fn xts_count(path: &Path) -> usize {
    Archive::open(path).map_or(0, |mut a| xts_sessions(&mut a).len())
}

/// A session file is a few kilobytes; one larger is not one.
const MAX_SESSION_FILE: u64 = 1 << 20;

/// One session file's contents, into `report`.
fn add(name: &str, folder: Vec<String>, bytes: &[u8], report: &mut Report, left: &mut Left) {
    let file = sections(&decode_text(bytes));
    if let Some(mut settings) = convert(name, &file, report, left) {
        session_extras(&file, &mut settings, report);
        if let Some(scheme) = get(&file, "TERMINAL:WINDOW", "ColorScheme") {
            left.schemes
                .push((report.sessions.len(), scheme.to_string()));
        }
        report.sessions.push(Imported {
            folder,
            name: clean_name(name),
            settings,
        });
    }
}

/// What every kind of session has: the log (`[LOGGING]`: `AutoStart`,
/// `FilePath` with `%n` the session's name, `%h` the host, `%Y` `%m` `%d`
/// the date, `%t` the time; `WriteFileTimestamp`), the description, the
/// terminal type (xterm, Xshell's default, left to PrzmTerm's) and the
/// cursor's blinking and colour.
fn session_extras(f: &Sections, s: &mut SessionSettings, report: &mut Report) {
    if number::<u8>(f, "LOGGING", "AutoStart") == Some(1) {
        s.log.enabled = Some(true);
    }
    if let Some(path) = get(f, "LOGGING", "FilePath") {
        let codes = [
            ('n', "%S"),
            ('h', "%H"),
            ('Y', "%Y"),
            ('m', "%M"),
            ('d', "%D"),
            ('t', "%h%m%s"),
        ];
        // Its own `%` codes: PrzmTerm's are the same letter for some only.
        let mut text = String::new();
        let mut chars = path.chars().peekable();
        let mut lost = false;
        while let Some(c) = chars.next() {
            if c != '%' {
                text.push(c);
                continue;
            }
            match chars.next() {
                Some('%') => text.push_str("%%"),
                Some(code) => match codes.iter().find(|(k, _)| *k == code) {
                    Some((_, ours)) => text.push_str(ours),
                    None => lost = true,
                },
                None => {}
            }
        }
        if lost {
            report.log_codes += 1;
        }
        s.log.path = Some(text);
    }
    if number::<u8>(f, "LOGGING", "WriteFileTimestamp") == Some(1) {
        s.log.timestamp = Some(true);
    }
    s.description = get(f, "CONNECTION", "Description").map(str::to_string);
    s.terminal.term_type = get(f, "TERMINAL", "Type")
        .filter(|t| !t.eq_ignore_ascii_case("xterm"))
        .map(str::to_string);
    s.terminal.cursor_blink = number::<u8>(f, "TERMINAL:WINDOW", "CursorBlink").map(|b| b == 1);
    s.terminal.cursor_color =
        number::<u32>(f, "TERMINAL:WINDOW", "CursorColor").map(crate::common::rgb_colorref);
}

/// The notes, once every session is read; an error when there was none.
fn finish(mut report: Report, left: Left, from: &Path) -> Result<Report, String> {
    if report.sessions.is_empty() && report.skipped.is_empty() {
        return Err(format!(
            "{}: no Xshell sessions (.xsh) in it",
            from.display()
        ));
    }
    for (what, names, note) in [
        (
            "flow control",
            &left.flow,
            "serial session(s) use flow control, which was not imported.",
        ),
        (
            "key kept in Xshell",
            &left.stored_keys,
            "session(s) use a key kept in Xshell: export it there and choose it in the session editor.",
        ),
    ] {
        if !names.is_empty() {
            report.notes.push(format!("{} {note}", names.len()));
            report.details.push(format!("{what}: {}", names.join(", ")));
        }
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
        add(name, trail.clone(), &bytes, report, left);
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
        s.login_command = get(f, "CONNECTION:SSH", "RemoteCommand").map(str::to_string);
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
        assert_eq!(sw.login_command.as_deref(), Some("uptime"));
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
        assert!(!notes.contains("command"), "imported, not a note: {notes}");
        assert!(notes.contains("capped"), "{notes}");
        assert!(
            notes.contains("1 serial session(s) use flow control"),
            "{notes}"
        );
    }

    #[test]
    fn reads_an_export_and_a_single_session() {
        let dir = tempfile::tempdir().unwrap();
        let utf16 = |text: &str| {
            let mut bytes = vec![0xff, 0xfe];
            for unit in text.replace('\n', "\r\n").encode_utf16() {
                bytes.extend(unit.to_le_bytes());
            }
            bytes
        };
        let session = utf16(SSH);
        use crate::hostkeys::tests::ED;
        let key =
            format!("---- BEGIN SSH2 PUBLIC KEY ----\r\n{ED}\r\n---- END SSH2 PUBLIC KEY ----\r\n");
        let xts = dir.path().join("backup.xts");
        crate::archive::write_test_archive(
            &xts,
            &[
                ("xts.zcf", b"[SessionInfo]\r\nVersion=6.0\r\n"),
                ("Xshell/core-sw.xsh", &session),
                ("Xshell/Lab/Edge/edge.xsh", &session),
                ("xsl/not-a-session.xsh", &session),
                ("com/SECSH/HostKeys/key_192.0.2.10_22.pub", key.as_bytes()),
            ],
        );
        assert_eq!(
            parse_path(&xts).unwrap().known_hosts,
            [format!("192.0.2.10 ssh-ed25519 {ED}")]
        );
        assert_eq!(xts_count(&xts), 2);
        let r = parse_path(&xts).unwrap();
        let got: Vec<_> = r
            .sessions
            .iter()
            .map(|s| (s.folder.join("/"), s.name.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("".to_string(), "core-sw"),
                ("Lab/Edge".to_string(), "edge")
            ]
        );
        assert_eq!(r.sessions[0].settings.host.as_deref(), Some("192.0.2.10"));

        let one = dir.path().join("router.xsh");
        std::fs::write(&one, &session).unwrap();
        let r = parse_path(&one).unwrap();
        assert_eq!(r.sessions.len(), 1);
        assert_eq!(r.sessions[0].name, "router");
        assert!(parse_path(&dir.path().join("x.txt")).is_err());
    }

    #[test]
    fn host_keys_beside_the_sessions_folder() {
        use crate::hostkeys::tests::ED;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("NetSarang Computer").join("8");
        let sessions = data.join("Xshell").join("Sessions");
        write_xsh(&sessions.join("a.xsh"), SSH);
        let keys = data.join("Common").join("SECSH").join("HostKeys");
        std::fs::create_dir_all(&keys).unwrap();
        std::fs::write(
            keys.join("key_192.0.2.10_2222.pub"),
            format!("---- BEGIN SSH2 PUBLIC KEY ----\n{ED}\n---- END SSH2 PUBLIC KEY ----\n"),
        )
        .unwrap();
        std::fs::write(keys.join("notes.txt"), "x").unwrap();
        assert_eq!(
            parse_dir(&sessions).unwrap().known_hosts,
            [format!("[192.0.2.10]:2222 ssh-ed25519 {ED}")]
        );
    }

    #[test]
    fn reads_buttons_highlights_schemes_and_logs() {
        let dir = tempfile::tempdir().unwrap();
        let xshell = dir.path().join("Xshell");
        write_xsh(
            &xshell.join("Sessions/lab.xsh"),
            "[CONNECTION]\nHost=192.0.2.10\nDescription=Lab router\n[LOGGING]\nAutoStart=1\n\
             FilePath=C:\\Logs\\%n_%Y-%m-%d_%t_%x.log\nWriteFileTimestamp=1\n\
             [TERMINAL]\nType=vt100\n[TERMINAL:WINDOW]\nColorScheme=Lab Dark\nCursorBlink=0\n\
             CursorColor=255\n",
        );
        write_xsh(
            &xshell.join("Sessions/plain.xsh"),
            "[CONNECTION]\nHost=192.0.2.11\n[TERMINAL]\nType=xterm\n",
        );
        write_xsh(
            &xshell.join("QuickButton Files/Lab/commands.qbl"),
            "[Info]\nCount=3\n[QuickButton]\nButton_0_Name=version\nButton_0_Type=1\n\
             Button_0_Action=show version\\\\r\nButton_0_Desc=The version\n\
             Button_1_Name=Senha lab\nButton_1_Type=1\nButton_1_Action=not-a-password\\\\r\n\
             Button_2_Name=script\nButton_2_Type=4\nButton_2_Action=x.js\n",
        );
        write_xsh(
            &xshell.join("HighlightSet Files/lab.hls"),
            "[Keyword_0]\nKeyword=up\nTermBackColor=1\nTextColorRGB=FF0000\nTextColorIndex=290\n\
             UseRegex=0\nCaseSens=0\nBold=1\nEnable=1\n[Keyword_1]\nKeyword=d(own|n)\nUseRegex=1\n\
             TermBackColor=0\nBackColorRGB=0000FF\nTextColorIndex=296\nEnable=1\n[Keyword_2]\n\
             Keyword=off\nEnable=0\n[Colors]\nColors=000000,111111,222222,333333,444444,555555,\
             666666,777777,888888,999999,AAAAAA,BBBBBB,CCCCCC,DDDDDD,EEEEEE,FFFFFF\n",
        );
        write_xsh(
            &xshell.join("ColorScheme Files/Lab Dark.scs"),
            "[Color Scheme]\ntext=d0d0d0\nbackground=101010\n",
        );
        let r = parse_dir(&xshell.join("Sessions")).unwrap();

        let lab = &r
            .sessions
            .iter()
            .find(|s| s.name == "lab")
            .unwrap()
            .settings;
        assert_eq!(lab.log.enabled, Some(true));
        assert_eq!(
            lab.log.path.as_deref(),
            Some("C:\\Logs\\%S_%Y-%M-%D_%h%m%s_.log")
        );
        assert_eq!(lab.log.timestamp, Some(true));
        assert_eq!(
            r.notes
                .iter()
                .filter(|n| n.contains("lost a placeholder"))
                .count(),
            1
        );
        assert_eq!(lab.description.as_deref(), Some("Lab router"));
        assert_eq!(lab.terminal.term_type.as_deref(), Some("vt100"));
        assert_eq!(lab.terminal.cursor_blink, Some(false));
        assert_eq!(lab.terminal.cursor_color.as_deref(), Some("#ff0000"));
        assert_eq!(lab.terminal.foreground.as_deref(), Some("#d0d0d0"));
        assert_eq!(lab.terminal.background.as_deref(), Some("#101010"));
        let plain = &r
            .sessions
            .iter()
            .find(|s| s.name == "plain")
            .unwrap()
            .settings;
        assert_eq!(plain.terminal.term_type, None, "xterm is Xshell's default");
        assert_eq!(plain.terminal.foreground, None);

        let group = &r.button_groups[0];
        assert_eq!(group.name, "commands");
        assert_eq!(group.buttons.len(), 2);
        assert_eq!(group.buttons[0].send, "show version\\r");
        assert_eq!(group.buttons[0].description, "The version");
        assert!(
            !group.buttons[1].only_when.is_empty(),
            "a password: at its prompt"
        );
        let notes = r.notes.join("\n");
        assert!(notes.contains("1 button(s) do something other"), "{notes}");

        let (name, set) = &r.keyword_sets[0];
        assert_eq!(name, "lab");
        assert_eq!(set.rules.len(), 2, "the one turned off is left out");
        assert_eq!(set.rules[0].text, "up");
        assert_eq!(set.rules[0].color.as_deref(), Some("#ff0000"));
        assert_eq!(set.rules[0].background, None);
        assert!(set.rules[0].bold);
        assert_eq!(set.rules[1].regex, "d(own|n)");
        assert_eq!(set.rules[1].color.as_deref(), Some("#ffffff"), "281 + 15");
        assert_eq!(set.rules[1].background.as_deref(), Some("#0000ff"));
        assert!(!set.match_case);
    }

    #[test]
    fn a_folder_without_sessions_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(parse_dir(dir.path()).is_err());
        assert!(parse_dir(&dir.path().join("missing")).is_err());
    }
}
