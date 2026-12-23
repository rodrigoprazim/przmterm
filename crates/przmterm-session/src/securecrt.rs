//! Import from SecureCRT's XML export (*File › Export Settings*), or from
//! its configuration folder (`Config`) as it is on disk.
//!
//! The export holds the session tree (`<key name="Sessions">`), the keyword
//! lists, the button bars, the saved credentials, the global options and the
//! known host keys. What PrzmTerm can use is taken over: sessions (SSH,
//! Telnet and serial; local shells and RDP wait until PrzmTerm has them)
//! with their host, user, key file, jump
//! host, terminal, font, colours, cursor, logging, anti-idle and keyword
//! list (a saved credential gives its user name); the keyword lists; the
//! button bars; the host keys; and the global options
//! that PrzmTerm also has. Passwords and logon actions are never imported:
//! SecureCRT stores them encrypted.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use przmterm_core::Protocol;
use przmterm_core::forward::{Forward, ForwardKind, HostPort};
use przmterm_core::serial::{FlowControl, Parity};

use przmterm_core::keywords::{Keyword, KeywordSet, format_color};

use crate::buttons::{ButtonTab, MacroButton};
use crate::preferences::{PasteButton, Preferences};
use crate::{
    Backspace, CursorShape, DEFAULT_KEEPALIVE, LogSettings, SessionSettings, TerminalSettings,
};

/// Scrollback above this many lines is capped on import (SecureCRT allows
/// far more than is sensible to keep in memory per pane).
pub const MAX_SCROLLBACK: usize = 100_000;

/// One value of a SecureCRT setting.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Text(String),
    Number(u32),
    /// `<array>`: its entries.
    List(Vec<String>),
    /// `<binary>`: its bytes.
    Bytes(Vec<u8>),
}

type Fields = BTreeMap<String, Value>;

/// A session ready to be written.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    /// Folder names from the import folder down.
    pub folder: Vec<String>,
    pub name: String,
    pub settings: SessionSettings,
}

/// The global options that PrzmTerm also has. `None`: not in the export.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportedPreferences {
    pub copy_on_select: Option<bool>,
    /// The mouse button that pastes; `Some(None)`: none does.
    pub paste: Option<Option<PasteButton>>,
    /// Text with line breaks is shown before it is pasted.
    pub check_paste: Option<bool>,
    pub hide_pointer: Option<bool>,
    pub open_urls: Option<bool>,
    pub triple_click_newline: Option<bool>,
    /// Alt+number goes to that tab.
    pub number_keys: Option<bool>,
    pub reuse_disconnected: Option<bool>,
    pub number_duplicates: Option<bool>,
}

impl ImportedPreferences {
    /// What would change, one line each, for showing before importing.
    pub fn lines(&self) -> Vec<String> {
        let on = |b: bool| if b { "on" } else { "off" };
        let mut lines = Vec::new();
        let mut add = |what: &str, value: Option<bool>| {
            if let Some(v) = value {
                lines.push(format!("{what}: {}", on(v)));
            }
        };
        add("Copy on select", self.copy_on_select);
        add("Check pasted text with line breaks", self.check_paste);
        add("Hide the pointer while typing", self.hide_pointer);
        add("Open web addresses with a click", self.open_urls);
        add(
            "Triple-click takes the line break",
            self.triple_click_newline,
        );
        add("Alt+number goes to that tab", self.number_keys);
        add("Reuse a disconnected tab", self.reuse_disconnected);
        add("Number tabs of the same session", self.number_duplicates);
        if let Some(paste) = self.paste {
            lines.push(match paste {
                Some(PasteButton::Middle) => "Paste with the middle button".into(),
                Some(PasteButton::Right) => "Paste with the right button".into(),
                None => "Paste with a mouse button: off".into(),
            });
        }
        lines
    }

    pub fn is_empty(&self) -> bool {
        self.lines().is_empty()
    }

    /// Puts these options into `prefs`.
    pub fn apply(&self, prefs: &mut Preferences) {
        let set = |to: &mut bool, value: Option<bool>| {
            if let Some(v) = value {
                *to = v;
            }
        };
        set(&mut prefs.mouse.copy_on_select, self.copy_on_select);
        set(&mut prefs.mouse.hide_pointer, self.hide_pointer);
        set(&mut prefs.mouse.open_urls, self.open_urls);
        set(
            &mut prefs.mouse.triple_click_newline,
            self.triple_click_newline,
        );
        set(&mut prefs.tabs.number_keys, self.number_keys);
        set(&mut prefs.tabs.reuse_disconnected, self.reuse_disconnected);
        set(&mut prefs.tabs.number_duplicates, self.number_duplicates);
        match self.check_paste {
            Some(false) => prefs.mouse.paste_check_breaks = 0,
            Some(true) if prefs.mouse.paste_check_breaks == 0 => {
                prefs.mouse.paste_check_breaks = 1;
            }
            _ => {}
        }
        if let Some(paste) = self.paste {
            prefs.mouse.paste = paste.is_some();
            if let Some(button) = paste {
                prefs.mouse.paste_button = button;
            }
        }
    }
}

/// What an import found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub sessions: Vec<Imported>,
    /// Keyword highlighting lists, by name.
    pub keyword_sets: Vec<(String, KeywordSet)>,
    /// Button bars, as button groups.
    pub button_groups: Vec<ButtonTab>,
    /// Known host keys, as `known_hosts` lines.
    pub known_hosts: Vec<String>,
    /// The global options PrzmTerm also has.
    pub preferences: ImportedPreferences,
    /// Sessions left out, with the reason.
    pub skipped: Vec<(String, String)>,
    /// Things worth telling, e.g. "12 saved passwords were not imported".
    pub notes: Vec<String>,
    /// Which sessions the notes count, for the diagnostic log (not shown).
    pub details: Vec<String>,
    pub(crate) passwords: usize,
    tunnels: usize,
    /// Tunnels imported switched off: their port was taken by another.
    pub(crate) tunnels_off: usize,
    pub(crate) capped: usize,
    /// Sessions that run logon actions (Expect/Send) after connecting.
    scripted: Vec<String>,
    /// Sessions without a host (or serial port): written, but not listed
    /// until that is filled in.
    incomplete: Vec<String>,
    /// Buttons that type a credential.
    credential_buttons: Vec<String>,
    /// Sessions that log in with a saved credential.
    credential_sessions: usize,
    /// Buttons whose label says they type a password, in plain text.
    plain_passwords: Vec<String>,
    /// Sessions whose key file is a path of the machine the export came from.
    foreign_keys: usize,
    /// Key files carried in the export (not imported).
    key_files: usize,
    /// Keyword lists sessions use that the export does not have.
    missing_keyword_sets: BTreeSet<String>,
}

impl Report {
    /// The notes, one short line each with a count: what to look at, not
    /// which session (the session list shows that). The names go to
    /// `details`, for the diagnostic log.
    pub(crate) fn finish(mut self) -> Self {
        for (what, names) in [
            ("logon actions", &self.scripted),
            ("no host or serial port", &self.incomplete),
        ] {
            if !names.is_empty() {
                self.details.push(format!("{what}: {}", names.join(", ")));
            }
        }
        let mut note = |n: usize, text: String| {
            if n > 0 {
                self.notes.push(text);
            }
        };
        let n = self.passwords;
        note(
            n,
            format!(
                "{n} saved password(s) not imported (stored encrypted): PrzmTerm asks at the first login."
            ),
        );
        let n = self.tunnels;
        note(
            n,
            format!(
                "{n} session(s) with port forwards that could not be read: add them in the session editor."
            ),
        );
        let n = self.tunnels_off;
        note(
            n,
            format!(
                "{n} tunnel(s) imported switched off: another tunnel of their session takes the port."
            ),
        );
        let n = self.scripted.len();
        note(
            n,
            format!("{n} session(s) with logon actions, which were not imported."),
        );
        let n = self.credential_sessions;
        note(
            n,
            format!("{n} session(s) use a saved credential: they got its user name."),
        );
        let n = self.credential_buttons.len();
        note(
            n,
            format!(
                "{n} button(s) type the password of a vault entry: give those entries their password."
            ),
        );
        let n = self.plain_passwords.len();
        note(
            n,
            format!(
                "{n} button(s) seem to type a password written in them: keep it in the vault instead."
            ),
        );
        let n = self.incomplete.len();
        note(
            n,
            format!("{n} session(s) without a host or serial port: listed once one is filled in."),
        );
        let n = self.capped;
        note(
            n,
            format!("Scrollback capped at {MAX_SCROLLBACK} lines in {n} session(s)."),
        );
        let n = self.foreign_keys;
        note(
            n,
            format!(
                "{n} session(s) use a key file from another computer: choose the key in the session editor."
            ),
        );
        let n = self.key_files;
        note(
            n,
            format!("{n} key file(s) in the export were not imported."),
        );
        let found: HashSet<&str> = self.keyword_sets.iter().map(|(n, _)| n.as_str()).collect();
        let missing = self
            .missing_keyword_sets
            .iter()
            .filter(|n| !found.contains(n.as_str()))
            .count();
        if missing > 0 {
            self.notes.push(format!(
                "{missing} keyword list(s) used by sessions are not in the export."
            ));
        }
        self
    }
}

fn text<'a>(f: &'a Fields, key: &str) -> Option<&'a str> {
    match f.get(key) {
        Some(Value::Text(s)) if !s.trim().is_empty() => Some(s.trim()),
        _ => None,
    }
}

fn number(f: &Fields, key: &str) -> Option<u32> {
    match f.get(key) {
        Some(Value::Number(n)) => Some(*n),
        _ => None,
    }
}

fn list<'a>(f: &'a Fields, key: &str) -> &'a [String] {
    match f.get(key) {
        Some(Value::List(l)) => l,
        _ => &[],
    }
}

fn bytes<'a>(f: &'a Fields, key: &str) -> Option<&'a [u8]> {
    match f.get(key) {
        Some(Value::Bytes(b)) if !b.is_empty() => Some(b),
        _ => None,
    }
}

/// SecureCRT paths often point into its own folders or another machine
/// (`${VDS_USER_DATA_PATH}\SSH Logs\%H.log`, `C:\Users\…`). Those only
/// make sense on the machine they came from.
fn foreign_path(path: &str) -> bool {
    path.contains("${") || path.contains('\\') || path.get(1..2) == Some(":")
}

/// `RRGGBB00`, the colours of the colour schemes.
fn rgb_hex(text: &str) -> Option<[u8; 3]> {
    let n = u32::from_str_radix(text.trim(), 16).ok()?;
    let [_, b, g, r] = n.to_le_bytes();
    Some([r, g, b])
}

/// A COLORREF (`0x00BBGGRR`), as the cursor colour is stored.
fn colorref(n: u32) -> [u8; 3] {
    let [r, g, b, _] = n.to_le_bytes();
    [r, g, b]
}

/// What the sessions take from the export's global part.
#[derive(Debug, Default)]
struct Globals {
    /// Colour schemes by name: foreground and background.
    schemes: BTreeMap<String, ([u8; 3], [u8; 3])>,
    /// The key file of sessions that use the global one.
    identity: Option<String>,
    auto_reconnect: bool,
    /// Credentials by name: their user name.
    credentials: BTreeMap<String, String>,
}

/// The font of a session (`Normal Font v2`, a Windows LOGFONT followed by
/// the size in tenths of a point): its family and size in points.
fn logfont(b: &[u8]) -> Option<(String, u16)> {
    let height = i32::from_le_bytes(b.get(0..4)?.try_into().ok()?);
    let face: Vec<u16> = b
        .get(28..92)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&c| c != 0)
        .collect();
    let face = String::from_utf16(&face).ok()?.trim().to_string();
    if face.is_empty() {
        return None;
    }
    let tenths = b
        .get(92..96)
        .map(|t| i32::from_le_bytes(t.try_into().expect("four bytes")))
        .filter(|&t| t > 0);
    let points = match tenths {
        Some(t) => (t as f32 / 10.0).round(),
        // Pixels at 96 dots per inch.
        None => (height.unsigned_abs() as f32 * 72.0 / 96.0).round(),
    };
    let points = points.clamp(6.0, 72.0) as u16;
    Some((face, points))
}

/// SecureCRT's per-line log stamp codes, as strftime codes.
fn stamp_format(custom: &str) -> String {
    let mut out = String::new();
    let mut chars = custom.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('Y') => out.push_str("%Y"),
            Some('M') => out.push_str("%m"),
            Some('D') => out.push_str("%d"),
            Some('h') => out.push_str("%H"),
            Some('m') => out.push_str("%M"),
            Some('s') => out.push_str("%S"),
            Some('t') => out.push_str("%3f"),
            Some('%') => out.push_str("%%"),
            // Session, host and the like have no strftime code.
            _ => {}
        }
    }
    out.trim().to_string()
}

/// Turns one SecureCRT session into PrzmTerm settings, noting what is lost.
fn convert(name: &str, f: &Fields, g: &Globals, report: &mut Report) -> Option<SessionSettings> {
    let protocol = match text(f, "Protocol Name").unwrap_or("SSH2") {
        "SSH2" | "SSH1" => Protocol::Ssh,
        "Telnet" => Protocol::Telnet,
        "Serial" => Protocol::Serial,
        // PrzmTerm has neither yet: left out without a word, to be taken
        // once it does.
        "Local Shell" | "RDP" => return None,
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
        Protocol::Ssh => {
            s.host = text(f, "Hostname").map(str::to_string);
            let port_key = if text(f, "Protocol Name") == Some("SSH1") {
                "[SSH1] Port"
            } else {
                "[SSH2] Port"
            };
            s.port = number(f, port_key)
                .and_then(|p| u16::try_from(p).ok())
                .filter(|&p| p != 22);
            s.username = text(f, "Username").map(str::to_string);
            // 0: the session's own key file; 1: the global one.
            let key = match number(f, "Use Global Public Key") {
                Some(0) => text(f, "Identity Filename V2").map(str::to_string),
                _ => g.identity.clone(),
            };
            if let Some(key) = key {
                if foreign_path(&key) {
                    report.foreign_keys += 1;
                } else {
                    s.identity_file = Some(key);
                }
            }
            // A saved credential: its user name (its password is encrypted).
            if let Some(credential) = text(f, "Credential Title") {
                report.credential_sessions += 1;
                if s.username.is_none() {
                    s.username = g
                        .credentials
                        .get(credential)
                        .filter(|u| !u.is_empty())
                        .cloned();
                }
            }
            // A jump host is a "firewall" of type session: `Session:Folder/Name`.
            if let Some(fw) = text(f, "Firewall Name")
                && let Some(session) = fw.strip_prefix("Session:")
            {
                let jump = session.rsplit('/').next().unwrap_or(session).trim();
                if !jump.is_empty() {
                    s.jump_host = Some(jump.to_string());
                }
            }
            if number(f, "Forward X11") == Some(1) {
                s.x11_forwarding = Some(true);
            }
            let mut forwards: Vec<Forward> = Vec::new();
            let mut unread = false;
            let tables = [
                ("Port Forward Table V3", ForwardKind::Local),
                ("Reverse Forward Table V3", ForwardKind::Remote),
            ];
            for (table, kind) in tables {
                for line in list(f, table) {
                    match forward_line(line, kind) {
                        Some(forward) => {
                            forwards.push(forward);
                            // A port an earlier one takes: kept, switched off.
                            let at = forwards.len() - 1;
                            if !przmterm_core::forward::clashes(&forwards, at).is_empty() {
                                forwards[at].enabled = false;
                                report.tunnels_off += 1;
                            }
                        }
                        None => unread = true,
                    }
                }
            }
            // Older exports' tables: not known.
            let older = ["Port Forward Table V2", "Reverse Forward Table V2"];
            if unread || older.iter().any(|t| !list(f, t).is_empty()) {
                report.tunnels += 1;
            }
            if !forwards.is_empty() {
                s.forwards = Some(forwards);
            }
        }
        Protocol::Telnet => {
            s.host = text(f, "Hostname").map(str::to_string);
            s.port = number(f, "Port")
                .and_then(|p| u16::try_from(p).ok())
                .filter(|&p| p != 23);
        }
        Protocol::Serial => {
            s.serial_port = text(f, "Com Port").map(str::to_string);
            s.baud_rate = number(f, "Baud Rate").filter(|&b| b != crate::DEFAULT_BAUD_RATE);
            s.data_bits = number(f, "Data Bits")
                .and_then(|b| u8::try_from(b).ok())
                .filter(|&b| (5..8).contains(&b));
            s.parity = match number(f, "Parity") {
                Some(1) => Some(Parity::Odd),
                Some(2) => Some(Parity::Even),
                _ => None,
            };
            // 0 = one stop bit, 1 = one and a half, 2 = two.
            s.stop_bits = (number(f, "Stop Bits") == Some(2)).then_some(2);
            s.flow_control = if number(f, "CTS Flow").unwrap_or(0) != 0
                || number(f, "RTS Flow Control").unwrap_or(0) == 2
            {
                Some(FlowControl::Hardware)
            } else if number(f, "XON Flow").unwrap_or(0) != 0 {
                Some(FlowControl::Software)
            } else {
                None
            };
        }
        Protocol::Local => {}
    }
    if text(f, "Password V2").is_some() || text(f, "Password").is_some() {
        report.passwords += 1;
    }
    if number(f, "Use Login Script") == Some(1) {
        report.scripted.push(name.to_string());
    }
    let reachable = match protocol {
        Protocol::Serial => s.serial_port.is_some(),
        Protocol::Local => true,
        _ => s.host.is_some(),
    };
    if !reachable {
        report.incomplete.push(name.to_string());
    }

    s.terminal = terminal(f, g, report);

    // "Send protocol NO-OP every N seconds".
    if number(f, "Idle NO-OP Check") == Some(1) {
        s.keepalive = number(f, "Idle NO-OP Timeout").filter(|&t| t != DEFAULT_KEEPALIVE);
    }
    // Anti-idle: "Send string … every N seconds".
    if number(f, "Idle Check") == Some(1)
        && let Some(idle) = text_raw(f, "Idle String").filter(|t| !t.is_empty())
    {
        s.anti_idle = Some(idle.chars().take(crate::ANTI_IDLE_MAX).collect());
        s.anti_idle_interval =
            number(f, "Idle Timeout").filter(|&t| t != crate::DEFAULT_ANTI_IDLE_INTERVAL && t > 0);
    }
    if let Some(set) = text(f, "Keyword Set").filter(|s| *s != "<None>") {
        let set = clean_name(set);
        report.missing_keyword_sets.insert(set.clone());
        s.keywords = Some(set);
    }
    // 2: as the global option says.
    let reconnect = match number(f, "Auto Reconnect") {
        Some(1) => true,
        Some(2) => g.auto_reconnect,
        _ => false,
    };
    if reconnect {
        s.auto_reconnect = Some(true);
    }

    if number(f, "Start Log Upon Connect") == Some(1) {
        let path = text(f, "Log Filename V2").map(|p| {
            // Keep the file name pattern; the folder belongs to the old machine.
            if foreign_path(p) {
                p.rsplit(['\\', '/']).next().unwrap_or(p).to_string()
            } else {
                p.to_string()
            }
        });
        let custom = text(f, "Custom Log Message Each Line")
            .map(stamp_format)
            .filter(|s| !s.is_empty());
        let stamped = number(f, "Log Timestamp Each Line") == Some(1) || custom.is_some();
        s.log = LogSettings {
            enabled: Some(true),
            path: path.filter(|p| !p.is_empty() && p != crate::DEFAULT_LOG_TEMPLATE),
            timestamp: stamped.then_some(true),
            timestamp_format: custom.filter(|c| c != crate::DEFAULT_LOG_TIMESTAMP),
            ..LogSettings::default()
        };
    }
    // A description is kept as lines (an array).
    let description = list(f, "Description").join("\n");
    let description = description.trim();
    if !description.is_empty() {
        s.description = Some(description.to_string());
    }
    Some(s)
}

/// A port forward: `1|name|listen|other host|host|port|…`, where `listen`
/// is a port, or `address,port` to listen on one address only. With "other
/// host" 0 the destination is `localhost` as the far end sees it: the SSH
/// server for a local forward, this computer for a remote one. `None` for
/// what does not read so.
fn forward_line(line: &str, kind: ForwardKind) -> Option<Forward> {
    let parts: Vec<&str> = line.split('|').map(str::trim).collect();
    if parts.len() < 6 || parts[0] != "1" {
        return None;
    }
    let listen = match parts[2].rsplit_once(',') {
        Some((address, port)) if !address.trim().is_empty() => HostPort {
            host: address.trim().to_string(),
            port: port.trim().parse().ok()?,
        }
        .to_string(),
        _ => parts[2].parse::<u16>().ok()?.to_string(),
    };
    let port: u16 = parts[5].parse().ok()?;
    let host = if parts[3] == "1" && !parts[4].is_empty() {
        parts[4]
    } else {
        "localhost"
    };
    let forward = Forward {
        kind,
        listen,
        target: HostPort {
            host: host.to_string(),
            port,
        }
        .to_string(),
        // SecureCRT names its tunnels.
        description: parts[1].to_string(),
        ..Forward::default()
    };
    forward.tunnel().is_ok().then_some(forward)
}

/// Like [`text`], keeping spaces: an anti-idle string is often one space.
fn text_raw<'a>(f: &'a Fields, key: &str) -> Option<&'a str> {
    match f.get(key) {
        Some(Value::Text(s)) => Some(s),
        _ => None,
    }
}

/// The terminal part of a session: type, scrollback, font, colours, cursor
/// and Backspace.
fn terminal(f: &Fields, g: &Globals, report: &mut Report) -> TerminalSettings {
    let term_type = match text(f, "Emulation").unwrap_or("Xterm") {
        "Xterm" if number(f, "Enable Xterm-256color") == Some(1) => "xterm-256color",
        "Xterm" => "xterm",
        "VT100" => "vt100",
        "VT102" => "vt102",
        "VT220" | "VT320" => "vt220",
        "Linux" => "linux",
        "ANSI" | "SCOANSI" => "ansi",
        _ => "xterm-256color",
    };
    let scrollback = number(f, "Scrollback").map(|n| n as usize);
    if scrollback.is_some_and(|n| n > MAX_SCROLLBACK) {
        report.capped += 1;
    }
    let mut t = TerminalSettings {
        term_type: (term_type != crate::DEFAULT_TERM_TYPE).then(|| term_type.to_string()),
        scrollback: scrollback
            .map(|n| n.min(MAX_SCROLLBACK))
            .filter(|&n| n != crate::DEFAULT_SCROLLBACK),
        ..TerminalSettings::default()
    };
    // SecureCRT's own default font is no choice of the user's: PrzmTerm's
    // stays.
    if let Some((face, size)) = bytes(f, "Normal Font v2").and_then(logfont)
        && !(face == "Lucida Console" && size == 10)
    {
        t.font = Some(face);
        t.font_size = Some(size);
    }
    if let Some((fg, bg)) = text(f, "Color Scheme").and_then(|n| g.schemes.get(n)) {
        t.foreground = Some(crate::color_text(*fg));
        t.background = Some(crate::color_text(*bg));
    }
    t.cursor = match number(f, "Cursor Style") {
        // Short and normal block underline; vertical bar, wide or not.
        Some(1 | 2) => Some(CursorShape::Underline),
        Some(3 | 4) => Some(CursorShape::Bar),
        _ => None,
    };
    if number(f, "Blinking Cursor") == Some(1) {
        t.cursor_blink = Some(true);
    }
    if number(f, "Use Cursor Color") == Some(1)
        && let Some(color) = number(f, "Cursor Color")
    {
        t.cursor_color = Some(crate::color_text(colorref(color)));
    }
    // "Backspace sends delete".
    if number(f, "Map Backspace") == Some(1) {
        t.backspace = Some(Backspace::Delete);
    }
    t
}

/// A file or folder name usable on every OS.
pub(crate) fn clean_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').trim().to_string();
    if cleaned.is_empty() || cleaned == "folder" {
        format!("session-{cleaned}")
    } else {
        cleaned
    }
}

// ---------------------------------------------------------------- XML export

/// Reads a SecureCRT XML export from a file.
pub fn parse_file(path: &Path) -> Result<Report, String> {
    if path.is_dir() {
        return parse_config_dir(path);
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    parse_xml(&text)
}

/// Text from a file another program wrote: UTF-8 (with or without its
/// mark) or UTF-16 with its mark (Windows' "Unicode").
pub(crate) fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |le: bool| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| {
                if le {
                    u16::from_le_bytes(c)
                } else {
                    u16::from_be_bytes(c)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, ..] => utf16(true),
        [0xfe, 0xff, ..] => utf16(false),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        // Without a mark: UTF-8 when it is, else Windows-1252 (MobaXterm,
        // older Windows programs).
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => windows_1252(bytes),
        },
    }
}

/// Windows-1252 text: Latin-1 but for 0x80–0x9F.
pub(crate) fn windows_1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9f => HIGH[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect()
}

/// The settings of one of SecureCRT's `.ini` files: a line per value,
/// `T:"Name"=value`, the type `S` text, `D` a number in hexadecimal, `Z` a
/// list (its count, then one indented line per entry) or `B` bytes (their
/// count, then indented lines of hexadecimal pairs).
fn ini_fields(text: &str) -> Fields {
    let mut fields = Fields::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let Some((kind, rest)) = line.split_once(':') else {
            continue;
        };
        let Some((name, value)) = rest.strip_prefix('"').and_then(|r| r.split_once("\"=")) else {
            continue;
        };
        let mut continuation = || {
            let mut more = Vec::new();
            while let Some(next) = lines.next_if(|l| l.starts_with(' ')) {
                more.push(next[1..].to_string());
            }
            more
        };
        let value = match kind {
            "S" => Value::Text(value.to_string()),
            "D" => match u32::from_str_radix(value.trim(), 16) {
                Ok(n) => Value::Number(n),
                Err(_) => continue,
            },
            "Z" => Value::List(continuation()),
            "B" => {
                let hex: String = continuation()
                    .concat()
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                let decoded: Option<Vec<u8>> = (0..hex.len() / 2)
                    .map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok())
                    .collect();
                match decoded {
                    Some(b) => Value::Bytes(b),
                    None => continue,
                }
            }
            _ => continue,
        };
        fields.insert(name.to_string(), value);
    }
    fields
}

/// The `.ini` file at `path`, `None` when it cannot be read.
fn ini_file(path: &Path) -> Option<Fields> {
    std::fs::read(path)
        .ok()
        .map(|bytes| ini_fields(&decode_text(&bytes)))
}

/// The entries of `dir`, folders and files, sorted by name.
pub(crate) fn sorted_entries(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    entries.sort();
    entries
}

/// Reads SecureCRT's configuration folder (`Config`, the folder its
/// options name): the session files under `Sessions` (a folder per session
/// folder), the global options (`Global.ini`, `SSH2.ini`), the saved
/// credentials' user names, the keyword lists, the button bars and the
/// known host keys.
pub fn parse_config_dir(dir: &Path) -> Result<Report, String> {
    let sessions = dir.join("Sessions");
    if !sessions.is_dir() {
        return Err(format!(
            "{}: not SecureCRT's configuration folder (it has no Sessions folder)",
            dir.display()
        ));
    }
    let mut report = Report::default();
    let mut g = Globals::default();
    if let Some(f) = ini_file(&dir.join("Global.ini")) {
        g.schemes = color_schemes(list(&f, "Color Schemes"));
        g.auto_reconnect = number(&f, "Auto Reconnect") == Some(1);
        report.preferences = preferences(&f);
    }
    if let Some(f) = ini_file(&dir.join("SSH2.ini")) {
        g.identity = text(&f, "Identity Filename V2").map(str::to_string);
    }
    for path in sorted_entries(&dir.join("Credentials")) {
        if path.extension().is_some_and(|e| e == "ini")
            && let (Some(name), Some(f)) = (path.file_stem(), ini_file(&path))
        {
            g.credentials.insert(
                name.to_string_lossy().into_owned(),
                text(&f, "Username").unwrap_or("").to_string(),
            );
        }
    }
    walk_dir(&sessions, &mut Vec::new(), &g, &mut report);
    for path in sorted_entries(&dir.join("Keywords")) {
        if path.extension().is_some_and(|e| e == "ini")
            && let (Some(name), Some(f)) = (path.file_stem(), ini_file(&path))
            && let Some(set) = keyword_set(&name.to_string_lossy(), &f)
        {
            report.keyword_sets.push(set);
        }
    }
    if let Some(f) = ini_file(&dir.join("ButtonBarV5.ini")) {
        for (name, value) in &f {
            if let Value::List(items) = value {
                button_bar(name, items, &mut report);
            }
        }
    }
    for path in sorted_entries(&dir.join("KnownHosts")) {
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        if let (Some(file_name), Ok(contents)) = (file_name, std::fs::read_to_string(&path))
            && let Some(line) = known_host_line(&file_name, &contents)
        {
            report.known_hosts.push(line);
        }
    }
    Ok(report.finish())
}

/// The session files of `dir` and its folders.
fn walk_dir(dir: &Path, trail: &mut Vec<String>, g: &Globals, report: &mut Report) {
    for path in sorted_entries(dir) {
        let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if path.is_dir() {
            trail.push(clean_name(&file_name));
            walk_dir(&path, trail, g, report);
            trail.pop();
            continue;
        }
        let Some(name) = file_name.strip_suffix(".ini") else {
            continue;
        };
        if name.starts_with("__") || is_template(name, trail) {
            continue;
        }
        let Some(fields) = ini_file(&path) else {
            continue;
        };
        if number(&fields, "Is Session") == Some(1)
            && let Some(settings) = convert(name, &fields, g, report)
        {
            report.sessions.push(Imported {
                folder: trail.clone(),
                name: clean_name(name),
                settings,
            });
        }
    }
}

/// The child `<key name="…">` of `node`.
fn key<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    node.children()
        .find(|n| n.has_tag_name("key") && n.attribute("name") == Some(name))
}

/// Reads a SecureCRT XML export.
pub fn parse_xml(xml: &str) -> Result<Report, String> {
    let xml = xml.trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("not valid XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "VanDyke" {
        return Err("not a SecureCRT export (no <VanDyke> element)".into());
    }
    let mut report = Report::default();
    let mut g = Globals::default();
    if let Some(global) = key(root, "Global") {
        let f = xml_fields(global);
        g.schemes = color_schemes(list(&f, "Color Schemes"));
        g.auto_reconnect = number(&f, "Auto Reconnect") == Some(1);
        report.preferences = preferences(&f);
    }
    if let Some(ssh) = key(root, "SSH2") {
        g.identity = text(&xml_fields(ssh), "Identity Filename V2").map(str::to_string);
    }
    if let Some(credentials) = key(root, "Credentials") {
        for entry in credentials.children().filter(|c| c.has_tag_name("key")) {
            let Some(name) = entry.attribute("name").filter(|n| !n.trim().is_empty()) else {
                continue;
            };
            let f = xml_fields(entry);
            g.credentials.insert(
                name.to_string(),
                text(&f, "Username").unwrap_or("").to_string(),
            );
        }
    }
    let sessions = key(root, "Sessions");
    if let Some(sessions) = sessions {
        walk_xml(sessions, &mut Vec::new(), &g, &mut report);
    }
    if let Some(keywords) = key(root, "Keywords") {
        for list in keywords.children().filter(|c| c.has_tag_name("key")) {
            let name = list.attribute("name").unwrap_or("");
            if let Some(set) = keyword_set(name, &xml_fields(list)) {
                report.keyword_sets.push(set);
            }
        }
    }
    if let Some(bars) = key(root, "ButtonBarV5") {
        // In the export's order: the bars are listed as written.
        for bar in bars.children().filter(|c| c.has_tag_name("array")) {
            let name = bar.attribute("name").unwrap_or("Buttons");
            let items: Vec<String> = bar
                .children()
                .filter(|c| c.is_element())
                .map(|c| c.text().unwrap_or("").to_string())
                .collect();
            button_bar(name, &items, &mut report);
        }
    }
    if let Some(files) = key(root, "Files") {
        known_hosts(files, &mut report);
    }
    if sessions.is_none()
        && report.keyword_sets.is_empty()
        && report.button_groups.is_empty()
        && report.known_hosts.is_empty()
    {
        return Err("the export has no sessions (no <key name=\"Sessions\">)".into());
    }
    Ok(report.finish())
}

fn xml_fields(node: roxmltree::Node) -> Fields {
    let mut fields = Fields::new();
    for child in node.children().filter(|c| c.is_element()) {
        let Some(name) = child.attribute("name") else {
            continue;
        };
        let value = match child.tag_name().name() {
            "string" => Value::Text(child.text().unwrap_or("").to_string()),
            "dword" => match child.text().unwrap_or("").trim().parse() {
                Ok(n) => Value::Number(n),
                Err(_) => continue,
            },
            "array" => Value::List(
                child
                    .children()
                    .filter(|c| c.is_element())
                    .map(|c| c.text().unwrap_or("").to_string())
                    .collect(),
            ),
            "binary" => {
                let hex: String = child
                    .text()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                let decoded: Option<Vec<u8>> = (0..hex.len() / 2)
                    .map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok())
                    .collect();
                match decoded {
                    Some(b) => Value::Bytes(b),
                    None => continue,
                }
            }
            _ => continue,
        };
        fields.insert(name.to_string(), value);
    }
    fields
}

/// The colour schemes: `Name,flags,8 foregrounds,8 backgrounds,palette`,
/// colours as `RRGGBB00`; the first of each is the plain text's.
fn color_schemes(entries: &[String]) -> BTreeMap<String, ([u8; 3], [u8; 3])> {
    entries
        .iter()
        .filter_map(|e| {
            let parts: Vec<&str> = e.split(',').collect();
            let name = parts.first()?.trim();
            let fg = rgb_hex(parts.get(2)?)?;
            let bg = rgb_hex(parts.get(10)?)?;
            (!name.is_empty()).then(|| (name.to_string(), (fg, bg)))
        })
        .collect()
}

/// The global options PrzmTerm also has.
fn preferences(f: &Fields) -> ImportedPreferences {
    let flag = |key: &str| number(f, key).map(|n| n != 0);
    let paste = match (
        flag("Paste On Right Button"),
        flag("Paste On Middle Button"),
    ) {
        (Some(true), _) => Some(Some(PasteButton::Right)),
        (_, Some(true)) => Some(Some(PasteButton::Middle)),
        (None, None) => None,
        _ => Some(None),
    };
    ImportedPreferences {
        copy_on_select: flag("Copy On Select"),
        paste,
        check_paste: flag("Prompt On Multi-Line Paste"),
        hide_pointer: flag("Hide Mouse Pointer On Keypress"),
        open_urls: flag("Open URL with CTRL+click"),
        triple_click_newline: flag("Triple-Click Selection Includes Newline"),
        number_keys: flag("ALT+N Switches To Nth Tab"),
        reuse_disconnected: flag("Reuse Disconnected Tabs"),
        number_duplicates: flag("Append Number When Connecting Same Session"),
    }
}

/// SecureCRT's per-protocol session templates at the top of the tree.
pub(crate) fn is_template(name: &str, trail: &[String]) -> bool {
    trail.is_empty() && (name == "Default" || name.starts_with("Default_"))
}

fn walk_xml(node: roxmltree::Node, trail: &mut Vec<String>, g: &Globals, report: &mut Report) {
    for key in node.children().filter(|c| c.has_tag_name("key")) {
        let name = key.attribute("name").unwrap_or("unnamed");
        if is_template(name, trail) {
            continue;
        }
        let fields = xml_fields(key);
        if number(&fields, "Is Session") == Some(1) {
            if let Some(settings) = convert(name, &fields, g, report) {
                report.sessions.push(Imported {
                    folder: trail.clone(),
                    name: clean_name(name),
                    settings,
                });
            }
        } else {
            trail.push(clean_name(name));
            walk_xml(key, trail, g, report);
            trail.pop();
        }
    }
}

/// A keyword list. Newer exports: `"text",COLORREF,style,flags` with a
/// `List Name`, where flag bit 1 marks a regular expression; older ones:
/// `"text",COLORREF,style`, named by the key.
fn keyword_set(key_name: &str, f: &Fields) -> Option<(String, KeywordSet)> {
    let (entries, with_flags) = match (list(f, "Keyword List V3"), list(f, "Keyword List V2")) {
        (v3, _) if !v3.is_empty() => (v3, true),
        (_, v2) if !v2.is_empty() => (v2, false),
        _ => return None,
    };
    let name = text(f, "List Name").unwrap_or(key_name);
    if name.trim().is_empty() {
        return None;
    }
    let rules = entries
        .iter()
        .filter_map(|line| {
            // The text may contain commas, so take the numbers from the right.
            let mut parts = line.trim().rsplitn(if with_flags { 4 } else { 3 }, ',');
            let flags = if with_flags {
                u32::from_str_radix(parts.next()?.trim(), 16).ok()?
            } else {
                0
            };
            let _style = parts.next()?;
            let color = u32::from_str_radix(parts.next()?.trim(), 16).ok()?;
            let quoted = parts.next()?.trim();
            let word = quoted.strip_prefix('"')?.strip_suffix('"')?.to_string();
            if word.is_empty() {
                return None;
            }
            // Entries flagged as expressions that are plain words (`on`,
            // `permit`) would match inside other words ("connection"):
            // they are kept as whole words.
            let regex = flags & 2 != 0 && word.contains(|c| "\\^$.|?*+()[]{}".contains(c));
            Some(Keyword {
                text: if regex { String::new() } else { word.clone() },
                regex: if regex { word } else { String::new() },
                color: Some(format_color(colorref(color))),
                ..Keyword::default()
            })
        })
        .collect();
    Some((
        clean_name(name),
        KeywordSet {
            match_case: number(f, "Match Case") == Some(1),
            rules,
            ..KeywordSet::default()
        },
    ))
}

/// A prompt that asks for a password, for the Only when of imported
/// buttons that type one.
const PASSWORD_PROMPT: &str = "(?i)(password|senha|passcode).*:";

/// Whether a button's label says it types a password.
fn looks_like_password(label: &str) -> bool {
    let label = label.to_lowercase();
    ["password", "passwd", "senha", "secret"]
        .iter()
        .any(|w| label.contains(w))
}

/// One button bar: buttons `<function>,<argument>,<label>,…`. Send String
/// buttons keep their text (the same escapes as PrzmTerm's: `\r`, `\n`,
/// `\t`, `\p`…); Send Credentials buttons type the vault entry of the same
/// name; other functions are left out and reported.
fn button_bar(bar: &str, items: &[String], report: &mut Report) {
    let mut group = ButtonTab {
        name: clean_name(bar),
        buttons: Vec::new(),
    };
    for item in items {
        if let Some(button) = convert_button(bar, item, report) {
            group.buttons.push(button);
        }
    }
    if !group.buttons.is_empty() {
        report.button_groups.push(group);
    }
}

/// Splits a button's line into its fields: commas separate them, `\,` is
/// a comma inside a field and `\\` a backslash (so `\\n` in the file is
/// the escape `\n` of the text to send).
fn button_fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        let field = fields.last_mut().expect("one at least");
        match c {
            '\\' => match chars.next() {
                Some(next @ (',' | '\\')) => field.push(next),
                Some(next) => {
                    field.push('\\');
                    field.push(next);
                }
                None => field.push('\\'),
            },
            ',' => fields.push(String::new()),
            c => field.push(c),
        }
    }
    fields
}

/// One button of a bar; `None` (and a note) for what PrzmTerm cannot do.
fn convert_button(bar: &str, item: &str, report: &mut Report) -> Option<MacroButton> {
    let parts = button_fields(item.trim_start());
    if parts.len() < 3 {
        return None;
    }
    let (function, argument, label) = (&parts[0], &parts[1], &parts[2]);
    let field = parts.get(4);
    let label = if label.trim().is_empty() {
        argument.chars().take(20).collect()
    } else {
        label.trim().to_string()
    };
    let shown = format!("{bar}/{label}");
    let text = argument.clone();
    match function.trim() {
        "SEND" => {
            let mut button = MacroButton {
                label: label.clone(),
                send: text,
                ..MacroButton::default()
            };
            if looks_like_password(&label) {
                button.only_when = PASSWORD_PROMPT.to_string();
                report.plain_passwords.push(shown);
            }
            Some(button)
        }
        "CREDENTIALS" => {
            let entry = text.trim();
            if entry.is_empty() {
                return None;
            }
            let what = match field.map(|f| f.trim()) {
                Some("username") => ":username",
                _ => "",
            };
            if !report.credential_buttons.iter().any(|c| c == entry) {
                report.credential_buttons.push(entry.to_string());
            }
            Some(MacroButton {
                label,
                send: format!("{{vault:{entry}{what}}}\\r"),
                only_when: if what.is_empty() {
                    PASSWORD_PROMPT.to_string()
                } else {
                    String::new()
                },
                ..MacroButton::default()
            })
        }
        other => {
            report.skipped.push((
                format!("button {shown}"),
                format!("{other} buttons have no equivalent in PrzmTerm"),
            ));
            None
        }
    }
}

/// The host keys SecureCRT accepted (`KnownHosts\<host>[<address>]<port>.pub`,
/// RFC 4716 public keys), as `known_hosts` lines. Other files in the export
/// are key files of the user's: counted, not imported.
fn known_hosts(files: roxmltree::Node, report: &mut Report) {
    for file in files.children().filter(|c| c.has_tag_name("key")) {
        let f = xml_fields(file);
        let Some(path) = text(&f, "Path") else {
            continue;
        };
        let file_name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        let in_known_hosts = path.to_ascii_lowercase().contains("knownhosts");
        if !in_known_hosts {
            report.key_files += 1;
            continue;
        }
        let Some(contents) = bytes(&f, "Contents") else {
            continue;
        };
        if let Some(line) = known_host_line(file_name, &String::from_utf8_lossy(contents)) {
            report.known_hosts.push(line);
        }
    }
}

/// One host key file as a `known_hosts` line, `None` for other files (the
/// index, `HostKeyDB.txt`).
fn known_host_line(file_name: &str, contents: &str) -> Option<String> {
    let stem = file_name.strip_suffix(".pub")?;
    let (host, rest) = stem.split_once('[')?;
    let (address, port) = rest.split_once(']')?;
    let port: u16 = port.trim().parse().ok()?;
    let mut names: Vec<&str> = vec![host.trim()];
    if !address.trim().is_empty() && address.trim() != host.trim() {
        names.push(address.trim());
    }
    if names[0].is_empty() {
        names.remove(0);
    }
    if names.is_empty() {
        return None;
    }
    // RFC 4716: header lines (`Name: value`, continued with `\`) and the
    // key in base64 between the BEGIN and END lines.
    let mut body = String::new();
    let mut continued = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with("----") || line.is_empty() {
            continue;
        }
        if continued || line.contains(':') {
            continued = line.ends_with('\\');
            continue;
        }
        body.push_str(line);
    }
    let blob = B64.decode(&body).ok()?;
    let len = u32::from_be_bytes(blob.get(0..4)?.try_into().ok()?) as usize;
    let kind = std::str::from_utf8(blob.get(4..4 + len)?).ok()?;
    if !kind.starts_with("ssh-") && !kind.starts_with("ecdsa-") {
        return None;
    }
    let hosts: Vec<String> = names
        .iter()
        .map(|n| {
            if port == 22 {
                n.to_string()
            } else {
                format!("[{n}]:{port}")
            }
        })
        .collect();
    Some(format!("{} {kind} {body}", hosts.join(",")))
}

// ---------------------------------------------------------------- writing

/// What to do with an imported session or keyword set that is already
/// there (same folder and name).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Existing {
    /// Leave the one there; import the others. Importing again adds nothing.
    #[default]
    Skip,
    /// Write the imported one over it.
    Replace,
    /// Import it under another name: ` (2)`, ` (3)`…
    KeepBoth,
}

/// The folder an imported session goes to, below `sessions/`.
fn target_folder(into: &str, s: &Imported) -> String {
    let into = into.trim().trim_matches('/');
    std::iter::once(into)
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .chain(s.folder.iter().cloned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether the session `s` is already there when imported into `into`.
pub fn session_exists(config_dir: &Path, into: &str, s: &Imported) -> bool {
    config_dir
        .join(crate::SESSIONS_DIR)
        .join(target_folder(into, s))
        .join(format!("{}.toml", s.name))
        .exists()
}

/// Whether a keyword set of this name is already there.
pub fn keyword_set_exists(config_dir: &Path, name: &str) -> bool {
    crate::keyword_sets(config_dir).iter().any(|n| n == name)
}

/// How many of a button group's buttons are not in `buttons.toml` yet.
pub fn new_buttons(config_dir: &Path, group: &ButtonTab) -> usize {
    let bar = crate::buttons::read_buttons(config_dir).unwrap_or_default();
    let there = bar.tabs.iter().find(|t| t.name == group.name);
    group
        .buttons
        .iter()
        .filter(|b| {
            !there.is_some_and(|t| {
                t.buttons
                    .iter()
                    .any(|o| o.label == b.label && o.send == b.send)
            })
        })
        .count()
}

/// What an import wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Written {
    pub sessions: usize,
    /// Sessions already there, left alone ([`Existing::Skip`]).
    pub kept: usize,
    pub keyword_sets: usize,
    pub buttons: usize,
    /// Host keys added to `known_hosts`.
    pub known_hosts: usize,
}

/// Writes the imported sessions under `<config>/sessions/<into>/…`, keeping
/// SecureCRT's folders; names already taken get ` (2)`, ` (3)`…, and jump
/// hosts follow renamed sessions. Returns how many sessions were written.
pub fn write(config_dir: &Path, into: &str, report: &Report) -> Result<usize, String> {
    write_with(config_dir, into, report, Existing::KeepBoth).map(|w| w.sessions)
}

/// [`write`], with `existing` deciding about what is already there.
pub fn write_with(
    config_dir: &Path,
    into: &str,
    report: &Report,
    existing: Existing,
) -> Result<Written, String> {
    let mut written = Written::default();
    let mut taken: HashSet<(String, String)> = HashSet::new();
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    let mut plan = Vec::new();
    for s in &report.sessions {
        let folder = target_folder(into, s);
        let dir = config_dir.join(crate::SESSIONS_DIR).join(&folder);
        let there = dir.join(format!("{}.toml", s.name)).exists();
        match existing {
            Existing::Skip if there => {
                written.kept += 1;
                continue;
            }
            Existing::Replace if there => {
                taken.insert((folder.clone(), s.name.clone()));
                plan.push((folder, s.name.clone(), s.settings.clone()));
                continue;
            }
            _ => {}
        }
        let mut name = s.name.clone();
        let mut n = 2;
        while dir.join(format!("{name}.toml")).exists()
            || taken.contains(&(folder.clone(), name.clone()))
        {
            name = format!("{} ({n})", s.name);
            n += 1;
        }
        if name != s.name {
            renamed.entry(s.name.clone()).or_insert(name.clone());
        }
        taken.insert((folder.clone(), name.clone()));
        plan.push((folder, name, s.settings.clone()));
    }
    for (folder, name, mut settings) in plan {
        if let Some(jump) = &settings.jump_host
            && let Some(new) = renamed.get(jump)
        {
            settings.jump_host = Some(new.clone());
        }
        crate::write_session(config_dir, &folder, &name, &settings).map_err(|e| e.to_string())?;
        written.sessions += 1;
    }
    for (name, set) in &report.keyword_sets {
        // A set is referred to by its name: kept, or replaced.
        if existing == Existing::Skip && keyword_set_exists(config_dir, name) {
            continue;
        }
        crate::write_keyword_set(config_dir, name, set).map_err(|e| e.to_string())?;
        written.keyword_sets += 1;
    }
    written.buttons = report
        .button_groups
        .iter()
        .map(|g| new_buttons(config_dir, g))
        .sum();
    write_buttons(config_dir, &report.button_groups)?;
    written.known_hosts = write_known_hosts(config_dir, &report.known_hosts)?;
    Ok(written)
}

/// Adds the host keys that `known_hosts` does not have yet (same hosts and
/// key type); returns how many.
fn write_known_hosts(config_dir: &Path, lines: &[String]) -> Result<usize, String> {
    if lines.is_empty() {
        return Ok(0);
    }
    let path = config_dir.join(crate::KNOWN_HOSTS_FILE);
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    let head = |line: &str| -> String {
        line.split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut known: HashSet<String> = text.lines().map(head).collect();
    let mut added = 0;
    for line in lines {
        if known.insert(head(line)) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(line);
            text.push('\n');
            added += 1;
        }
    }
    if added > 0 {
        std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(added)
}

/// Adds the imported button groups to `buttons.toml`: into the group of
/// the same name, without the buttons it already has (same label and
/// text), so importing twice adds nothing.
fn write_buttons(config_dir: &Path, groups: &[ButtonTab]) -> Result<(), String> {
    if groups.is_empty() {
        return Ok(());
    }
    let mut bar = crate::buttons::read_buttons(config_dir).map_err(|e| e.to_string())?;
    for group in groups {
        let index = match bar.tabs.iter().position(|t| t.name == group.name) {
            Some(i) => i,
            None => {
                bar.tabs.push(ButtonTab {
                    name: group.name.clone(),
                    buttons: Vec::new(),
                });
                bar.tabs.len() - 1
            }
        };
        let target = &mut bar.tabs[index];
        for button in &group.buttons {
            let known = target
                .buttons
                .iter()
                .any(|b| b.label == button.label && b.send == button.send);
            if !known {
                target.buttons.push(button.clone());
            }
        }
    }
    crate::buttons::write_buttons(config_dir, &bar).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fictional export in the layout of a recent SecureCRT.
    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<VanDyke version="3.0">
  <string name="Product Version">Version 9 (fictional)</string>
  <key name="Security"><string name="Passphrase">03:abc</string></key>
  <key name="Global">
    <array name="Color Schemes">
      <string>Lab Green,010101,00FF0000,00FF0000,00FF0000,00FF0000,00FF0000,00FF0000,00FF0000,00FF0000,10203000,10203000,10203000,10203000,10203000,10203000,10203000,10203000,Standard</string>
    </array>
    <dword name="Auto Reconnect">1</dword>
    <dword name="Copy On Select">1</dword>
    <dword name="Paste On Middle Button">1</dword>
    <dword name="Paste On Right Button">0</dword>
    <dword name="ALT+N Switches To Nth Tab">1</dword>
    <dword name="Prompt On Multi-Line Paste">0</dword>
  </key>
  <key name="SSH2">
    <string name="Identity Filename V2">/home/lab/.ssh/id_lab</string>
  </key>
  <key name="Credentials">
    <key name="LAB_ADMIN">
      <string name="Username">labadmin</string>
      <string name="Password V2">03:deadbeef</string>
    </key>
  </key>
  <key name="Sessions">
    <key name="Lab">
      <key name="Core">
        <key name="core-sw/01">
          <dword name="Is Session">1</dword>
          <string name="Protocol Name">SSH2</string>
          <string name="Hostname">192.0.2.1</string>
          <dword name="[SSH2] Port">2222</dword>
          <string name="Username">admin</string>
          <string name="Password V2">03:deadbeef</string>
          <dword name="Use Global Public Key">0</dword>
          <string name="Identity Filename V2">C:\Users\lab\.ssh\id_rsa</string>
          <string name="Firewall Name">Session:Lab/bastion</string>
          <string name="Emulation">Xterm</string>
          <dword name="Enable Xterm-256color">1</dword>
          <dword name="Scrollback">1024000</dword>
          <dword name="Start Log Upon Connect">1</dword>
          <string name="Log Filename V2">${VDS_USER_DATA_PATH}\SSH Logs\%H_%D%M%Y-%h%m%s.log</string>
          <string name="Custom Log Message Each Line">[%h:%m:%s.%t] </string>
          <dword name="Idle NO-OP Check">1</dword>
          <dword name="Idle NO-OP Timeout">60</dword>
          <dword name="Idle Check">1</dword>
          <string name="Idle String"> </string>
          <dword name="Idle Timeout">300</dword>
          <dword name="Use Login Script">1</dword>
          <array name="Login Script V4"><string>03:00</string></array>
          <dword name="Forward X11">1</dword>
          <array name="Port Forward Table V3"><string>1|web|8080|0||80||</string><string>1|db|15432|1|192.0.2.30|5432||</string></array>
          <array name="Reverse Forward Table V3"><string>1|ops|192.0.2.5,9000|0||9000||</string><string>1|ops b|9000|1|192.0.2.6|9000||</string><string>1|any|8022|1|192.0.2.7|22||</string></array>
          <array name="Port Forward Table V2"><string>fictional</string></array>
          <string name="Keyword Set">Alarms</string>
          <string name="Color Scheme">Lab Green</string>
          <binary name="Normal Font v2">f0 ff ff ff 00 00 00 00 00 00 00 00 00 00 00 00 90 01 00 00 00 00 00 00 00 00 00 00 43 00 6f 00 6e 00 73 00 6f 00 6c 00 61 00 73 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 78 00 00 00</binary>
          <dword name="Cursor Style">2</dword>
          <dword name="Blinking Cursor">1</dword>
          <dword name="Use Cursor Color">1</dword>
          <dword name="Cursor Color">4259584</dword>
          <dword name="Auto Reconnect">2</dword>
        </key>
      </key>
      <key name="bastion">
        <dword name="Is Session">1</dword>
        <string name="Protocol Name">SSH2</string>
        <string name="Hostname">bastion.example</string>
        <dword name="[SSH2] Port">22</dword>
        <dword name="Use Global Public Key">1</dword>
        <string name="Credential Title">LAB_ADMIN</string>
        <string name="Firewall Name">None</string>
        <string name="Keyword Set">&lt;None&gt;</string>
        <string name="Color Scheme">System Color Scheme</string>
        <binary name="Normal Font v2">f3ffffff0000000000000000000000009001000000000000000000004c0075006300690064006100200043006f006e0073006f006c00650000000000000000000000000000000000000000000000000000000000000000000000000061000000</binary>
        <dword name="Cursor Style">4</dword>
        <dword name="Auto Reconnect">0</dword>
      </key>
    </key>
    <key name="rtr">
      <dword name="Is Session">1</dword>
      <string name="Protocol Name">Telnet</string>
      <string name="Hostname">rtr.example</string>
      <dword name="Port">2327</dword>
      <dword name="Map Backspace">1</dword>
      <array name="Description"><string>Core router</string><string>call the lab</string></array>
    </key>
    <key name="console">
      <dword name="Is Session">1</dword>
      <string name="Protocol Name">Serial</string>
      <string name="Com Port">COM3</string>
      <dword name="Baud Rate">115200</dword>
      <dword name="Data Bits">7</dword>
      <dword name="Parity">2</dword>
      <dword name="Stop Bits">2</dword>
      <dword name="CTS Flow">1</dword>
    </key>
    <key name="here">
      <dword name="Is Session">1</dword>
      <string name="Protocol Name">Local Shell</string>
      <dword name="Map Backspace">1</dword>
    </key>
    <key name="blank">
      <dword name="Is Session">1</dword>
      <string name="Protocol Name">SSH2</string>
    </key>
    <key name="Default"><dword name="Is Session">1</dword></key>
    <key name="Default_RDP"><dword name="Is Session">1</dword></key>
    <key name="Remote desktop">
      <dword name="Is Session">1</dword>
      <string name="Protocol Name">RDP</string>
    </key>
  </key>
  <key name="Keywords">
    <key name="Alarms">
      <array name="Keyword List V3">
        <string>"down",000000ff,00000000,00000001</string>
        <string>"up",0000ff00,00000000,00000001</string>
        <string>"([0-9]{1,3})\.([0-9]{1,3})",00ff55ff,00000005,00000007</string>
        <string>"permit",00ffff00,00000000,00000003</string>
      </array>
      <dword name="Match Case">0</dword>
      <string name="List Name">Alarms</string>
    </key>
    <key name="Older">
      <array name="Keyword List V2"><string>"error, fatal",0000ffff,00000000</string></array>
      <dword name="Match Case">1</dword>
    </key>
  </key>
  <key name="ButtonBarV5">
    <array name="Lab">
      <string>SEND,Fict-Pass-1\\n,Password,,,1,2,,</string>
      <string>CREDENTIALS,LAB_ADMIN,Lab login,,password,1,1,,</string>
      <string>MENU,MENU_TAB_CLONE,Clone,,,0,1,,</string>
    </array>
    <array name="Show">
      <string>SEND,show running-config\\n,show run,,,0,1,,</string>
      <string>SEND,teste\,virgula\\r\\p,eco\, dois,,,0,1,,</string>
    </array>
    <array name="Empty"/>
  </key>
  <key name="Files">
    <key name="File 0">
      <string name="Path">${VDS_CONFIG_PATH}\KnownHosts\lab.example.com[192.0.2.10]22.pub</string>
      <binary name="Contents">2d2d2d2d20424547494e2053534832205055424c4943204b4559202d2d2d2d0d0a436f6d6d656e743a20226c6162206b6579220d0a4141414143334e7a6143316c5a4449314e544535414141414941414241674d454251594843416b4b0d0a4377774e4467385145524954464255574678675a47687363485234660d0a2d2d2d2d20454e442053534832205055424c4943204b4559202d2d2d2d0d0a</binary>
    </key>
    <key name="File 1">
      <string name="Path">${VDS_CONFIG_PATH}\KnownHosts\lab.example.com[192.0.2.10]2222.pub</string>
      <binary name="Contents">2d2d2d2d20424547494e2053534832205055424c4943204b4559202d2d2d2d0d0a436f6d6d656e743a20226c6162206b6579220d0a4141414143334e7a6143316c5a4449314e544535414141414941414241674d454251594843416b4b0d0a4377774e4467385145524954464255574678675a47687363485234660d0a2d2d2d2d20454e442053534832205055424c4943204b4559202d2d2d2d0d0a</binary>
    </key>
    <key name="File 2">
      <string name="Path">${VDS_CONFIG_PATH}\KnownHosts\HostKeyDB.txt</string>
      <binary name="Contents">322c6c61622e6578616d706c652e636f6d2c3139322e302e322e31303a32322c6c61622e6578616d706c652e636f6d5b3139322e302e322e31305d32322e7075620d0a</binary>
    </key>
    <key name="File 3">
      <string name="Path">C:\Users\lab\.ssh\id_lab</string>
      <binary name="Contents">2d2d2d2d2d</binary>
    </key>
  </key>
</VanDyke>"#;

    const KEY: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f";

    fn session<'a>(r: &'a Report, name: &str) -> &'a SessionSettings {
        &r.sessions
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no session {name}"))
            .settings
    }

    #[test]
    fn reads_the_sessions() {
        let r = parse_xml(XML).unwrap();
        let names: Vec<&str> = r.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["core-sw-01", "bastion", "rtr", "console", "blank"],
            "local shells and RDP left out"
        );
        assert_eq!(r.sessions[0].folder, ["Lab", "Core"]);
        let s = session(&r, "core-sw-01");
        assert_eq!(s.protocol, None, "ssh is the default");
        assert_eq!(s.host.as_deref(), Some("192.0.2.1"));
        assert_eq!(s.port, Some(2222));
        assert_eq!(s.username.as_deref(), Some("admin"));
        assert_eq!(s.identity_file, None, "a path of the other machine");
        assert_eq!(s.jump_host.as_deref(), Some("bastion"));
        assert_eq!(s.terminal.term_type, None, "xterm-256color is the default");
        assert_eq!(s.terminal.scrollback, Some(MAX_SCROLLBACK));
        assert_eq!(s.keepalive, Some(60));
        assert_eq!(s.anti_idle.as_deref(), Some(" "), "the space is kept");
        assert_eq!(s.anti_idle_interval, Some(300));
        assert_eq!(s.x11_forwarding, Some(true));
        let forwards = s.forwards.as_deref().unwrap();
        assert_eq!(forwards.len(), 5);
        let remote: Vec<(&str, &str, bool)> = forwards[2..]
            .iter()
            .map(|f| {
                assert_eq!(f.kind, ForwardKind::Remote);
                (f.listen.as_str(), f.target.as_str(), f.enabled)
            })
            .collect();
        assert_eq!(
            remote,
            [
                ("192.0.2.5:9000", "localhost:9000", true),
                ("9000", "192.0.2.6:9000", false),
                ("8022", "192.0.2.7:22", true),
            ],
            "address,port; this computer; the second on 9000 switched off"
        );
        assert_eq!(forwards[3].description, "ops b");
        assert_eq!(forwards[0].kind, ForwardKind::Local);
        assert_eq!(
            (forwards[0].listen.as_str(), forwards[0].target.as_str()),
            ("8080", "localhost:80"),
            "the server itself"
        );
        assert_eq!(forwards[0].description, "web", "its name");
        assert!(forwards[0].enabled);
        assert_eq!(
            (forwards[1].listen.as_str(), forwards[1].target.as_str()),
            ("15432", "192.0.2.30:5432")
        );
        let local = |line| forward_line(line, ForwardKind::Local);
        assert_eq!(local("1|x|notaport|0||80||"), None);
        assert_eq!(local("2|x|80|0||80||"), None);
        assert_eq!(
            local("1|x|127.0.0.2,8080|1|192.0.2.20|8443||").map(|f| f.listen),
            Some("127.0.0.2:8080".into()),
            "a local address too"
        );
        assert_eq!(local("1|x|127.0.0.2,port|0||80||"), None);
        assert_eq!(s.keywords.as_deref(), Some("Alarms"));
        assert_eq!(s.auto_reconnect, Some(true), "2 is the global option");
        assert_eq!(s.log.enabled, Some(true));
        assert_eq!(s.log.path.as_deref(), Some("%H_%D%M%Y-%h%m%s.log"));
        assert_eq!(s.log.timestamp, Some(true));
        assert_eq!(s.log.timestamp_format.as_deref(), Some("[%H:%M:%S.%3f]"));

        let b = session(&r, "bastion");
        assert_eq!(b.port, None, "port 22 left to the default");
        assert_eq!(b.identity_file.as_deref(), Some("/home/lab/.ssh/id_lab"));
        assert_eq!(b.credential, None, "no vault entry is made");
        assert_eq!(b.username.as_deref(), Some("labadmin"), "the credential's");
        assert_eq!(b.keywords, None, "<None> is no list");
        assert_eq!(b.auto_reconnect, None);

        let t = session(&r, "rtr");
        assert_eq!((t.protocol, t.port), (Some(Protocol::Telnet), Some(2327)));
        assert_eq!(t.description.as_deref(), Some("Core router\ncall the lab"));
        let c = session(&r, "console");
        assert_eq!(c.serial_port.as_deref(), Some("COM3"));
        assert_eq!(c.baud_rate, Some(115_200));
        assert_eq!(c.data_bits, Some(7));
        assert_eq!(c.parity, Some(Parity::Even));
        assert_eq!(c.stop_bits, Some(2));
        assert_eq!(c.flow_control, Some(FlowControl::Hardware));
        assert_eq!(t.terminal.backspace, Some(Backspace::Delete));

        // Only the menu button is listed: no word on local shells or RDP.
        assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
        assert!(r.skipped[0].0.starts_with("button "));
        assert!(r.skipped.iter().all(|(n, _)| !n.starts_with("Default")));
        let notes = r.notes.join("\n");
        assert!(notes.contains("1 saved password"), "{notes}");
        assert!(notes.contains("port forwards"), "the older table: {notes}");
        assert!(
            notes.contains("1 tunnel(s) imported switched off"),
            "{notes}"
        );
        assert!(notes.contains("capped"), "{notes}");
        // Counts only: the names go to the log.
        assert!(notes.contains("1 session(s) with logon actions"), "{notes}");
        assert!(notes.contains("without a host"), "{notes}");
        assert!(
            !notes.contains("core-sw/01") && !notes.contains("blank"),
            "{notes}"
        );
        let details = r.details.join("\n");
        assert!(details.contains("logon actions: core-sw/01"), "{details}");
        assert!(details.contains("blank"), "{details}");
        assert!(r.notes.iter().all(|n| n.len() < 120), "{notes}");
        assert!(notes.contains("1 session(s) use a key file"), "{notes}");
        assert!(notes.contains("1 key file(s) in the export"), "{notes}");
        assert!(
            !notes.contains("Alarms"),
            "the list is in the export: {notes}"
        );
        assert!(parse_xml("<other/>").is_err());
    }

    /// Writes a fictional SecureCRT configuration folder.
    fn config_dir(root: &Path) {
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            // As SecureCRT writes them: UTF-8 with its mark, CRLF.
            let mut bytes = vec![0xef, 0xbb, 0xbf];
            bytes.extend(text.replace('\n', "\r\n").into_bytes());
            std::fs::write(path, bytes).unwrap();
        };
        write(
            "Sessions/Lab/Edge/core-sw.ini",
            "S:\"Username\"=netops\n\
             S:\"Password V2\"=03:0011aa\n\
             D:\"Session Password Saved\"=00000001\n\
             D:\"Is Session\"=00000001\n\
             Z:\"Port Forward Table V3\"=00000002\n \
             1|Web|8080|0||80||\n \
             1|VNC|5900|0||5900||\n\
             S:\"Protocol Name\"=SSH2\n\
             S:\"Hostname\"=192.0.2.10\n\
             D:\"[SSH2] Port\"=000008ae\n\
             B:\"Normal Font v2\"=00000060\n \
             f3 ff ff ff 00 00 00 00 00 00 00 00 00 00 00 00 90 01 00 00 00 00 00 01 00 00 00 01 4c 00 75 00\n \
             63 00 69 00 64 00 61 00 20 00 43 00 6f 00 6e 00 73 00 6f 00 6c 00 65 00 00 00 00 00 00 00 00 00\n \
             00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 6e 00 00 00\n\
             S:\"Keyword Set\"=Alarms\n",
        );
        write(
            "Sessions/Lab/__FolderData__.ini",
            "S:\"Folder List\"=Edge\n",
        );
        write(
            "Sessions/Default.ini",
            "D:\"Is Session\"=00000001\nS:\"Hostname\"=template.invalid\n",
        );
        write(
            "Sessions/console.ini",
            "D:\"Is Session\"=00000001\n\
             S:\"Protocol Name\"=Serial\n\
             S:\"Com Port\"=COM3\n\
             D:\"Baud Rate\"=0001c200\n",
        );
        write(
            "Keywords/Alarms.ini",
            "Z:\"Keyword List V3\"=00000001\n \"CRITICAL\",000000ff,0,0\n",
        );
        write("Global.ini", "D:\"Copy On Select\"=00000001\n");
    }

    #[test]
    fn reads_the_configuration_folder() {
        let dir = tempfile::tempdir().unwrap();
        config_dir(dir.path());
        let report = parse_file(dir.path()).unwrap();
        let names: Vec<_> = report
            .sessions
            .iter()
            .map(|s| (s.folder.join("/"), s.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [("Lab/Edge".into(), "core-sw"), (String::new(), "console")]
        );

        let sw = &report.sessions[0].settings;
        assert_eq!(sw.protocol.unwrap_or_default(), Protocol::Ssh);
        assert_eq!(sw.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(sw.port, Some(2222));
        assert_eq!(sw.username.as_deref(), Some("netops"));
        let forwards = sw.forwards.as_deref().unwrap();
        assert_eq!(forwards.len(), 2);
        assert_eq!(forwards[0].listen, "8080");
        assert_eq!(forwards[0].target, "localhost:80");
        assert_eq!(forwards[0].description, "Web");
        assert_eq!(sw.keywords.as_deref(), Some("Alarms"));

        let console = &report.sessions[1].settings;
        assert_eq!(console.protocol, Some(Protocol::Serial));
        assert_eq!(report.keyword_sets[0].0, "Alarms");
        assert_eq!(report.preferences.copy_on_select, Some(true));
        assert!(
            report.notes.iter().any(|n| n.contains("1 saved password")),
            "{:?}",
            report.notes
        );

        // Not a Config folder.
        assert!(parse_file(&dir.path().join("Keywords")).is_err());
    }

    #[test]
    fn decodes_the_text_of_other_programs() {
        assert_eq!(decode_text(b"\xef\xbb\xbfab"), "ab");
        assert_eq!(decode_text(&[0xff, 0xfe, b'a', 0, b'b', 0]), "ab");
        assert_eq!(decode_text(&[0xfe, 0xff, 0, b'a', 0, b'b']), "ab");
        assert_eq!(decode_text(b"ab"), "ab");
        assert_eq!(decode_text("comunicação".as_bytes()), "comunicação");
        assert_eq!(decode_text(b"comunica\xe7\xe3o \x80"), "comunicação €");
    }

    #[test]
    fn reads_font_colours_and_cursor() {
        let r = parse_xml(XML).unwrap();
        let t = &session(&r, "core-sw-01").terminal;
        assert_eq!(t.font.as_deref(), Some("Consolas"));
        assert_eq!(t.font_size, Some(12));
        assert_eq!(t.foreground.as_deref(), Some("#00ff00"));
        assert_eq!(t.background.as_deref(), Some("#102030"));
        assert_eq!(t.cursor, Some(CursorShape::Underline));
        assert_eq!(t.cursor_blink, Some(true));
        assert_eq!(
            t.cursor_color.as_deref(),
            Some("#00ff40"),
            "COLORREF is BGR"
        );
        let t = &session(&r, "bastion").terminal;
        assert_eq!(t.font, None, "the default font is no choice");
        assert_eq!(t.foreground, None, "the system scheme is no choice");
        assert_eq!(t.cursor, Some(CursorShape::Bar), "wide bar");
        assert_eq!(t.cursor_blink, None);
        assert_eq!(logfont(&[0; 10]), None);
    }

    #[test]
    fn a_credential_gives_its_user_name() {
        let r = parse_xml(XML).unwrap();
        // The session's own user name stays.
        let xml = XML.replace(
            "<string name=\"Credential Title\">LAB_ADMIN</string>",
            "<string name=\"Credential Title\">LAB_ADMIN</string><string name=\"Username\">own</string>",
        );
        let own = parse_xml(&xml).unwrap();
        assert_eq!(session(&own, "bastion").username.as_deref(), Some("own"));
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("1 session(s) use a saved credential"))
        );
    }

    #[test]
    fn reads_the_global_options() {
        let r = parse_xml(XML).unwrap();
        let p = &r.preferences;
        assert_eq!(p.copy_on_select, Some(true));
        assert_eq!(p.paste, Some(Some(PasteButton::Middle)));
        assert_eq!(p.number_keys, Some(true));
        assert_eq!(p.check_paste, Some(false));
        assert_eq!(p.hide_pointer, None, "not in the export");
        let mut prefs = Preferences::default();
        p.apply(&mut prefs);
        assert!(prefs.mouse.copy_on_select && prefs.mouse.paste && prefs.tabs.number_keys);
        assert_eq!(prefs.mouse.paste_button, PasteButton::Middle);
        assert_eq!(prefs.mouse.paste_check_breaks, 0);
        assert!(p.lines().iter().any(|l| l == "Copy on select: on"));
        assert!(ImportedPreferences::default().is_empty());
    }

    #[test]
    fn reads_button_bars() {
        let r = parse_xml(XML).unwrap();
        let names: Vec<&str> = r.button_groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Lab", "Show"], "the empty bar is left out");
        let lab = &r.button_groups[0].buttons;
        assert_eq!(lab.len(), 2, "the menu function is left out");
        assert_eq!(lab[0].send, "Fict-Pass-1\\n");
        assert_eq!(lab[0].only_when, PASSWORD_PROMPT, "labelled as a password");
        assert_eq!(lab[1].send, "{vault:LAB_ADMIN}\\r");
        assert_eq!(lab[1].only_when, PASSWORD_PROMPT);
        let show = &r.button_groups[1].buttons;
        assert_eq!(show[0].send, "show running-config\\n");
        assert_eq!(show[0].only_when, "");
        assert_eq!(show[1].send, "teste,virgula\\r\\p", "`\\,` is a comma");
        assert_eq!(show[1].label, "eco, dois");
        assert!(
            r.skipped
                .iter()
                .any(|(n, why)| n == "button Lab/Clone" && why.contains("MENU"))
        );
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("1 button(s) type the password"))
        );
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("1 button(s) seem to type"))
        );

        // Written into buttons.toml, once.
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Imported", &r).unwrap();
        write(dir.path(), "Imported", &r).unwrap();
        let bar = crate::buttons::read_buttons(dir.path()).unwrap();
        let show = bar.tabs.iter().find(|t| t.name == "Show").unwrap();
        assert_eq!(show.buttons.len(), 2);
    }

    #[test]
    fn reads_keyword_lists() {
        let r = parse_xml(XML).unwrap();
        let (name, set) = &r.keyword_sets[0];
        assert_eq!(name, "Alarms");
        assert!(!set.match_case);
        assert_eq!(set.rules.len(), 4);
        assert_eq!(set.rules[3].text, "permit", "a plain word stays a word");
        assert_eq!(set.rules[0].text, "down");
        assert_eq!(set.rules[0].color.as_deref(), Some("#ff0000"));
        assert_eq!(
            set.rules[1].color.as_deref(),
            Some("#00ff00"),
            "COLORREF is BGR"
        );
        assert_eq!(
            set.rules[2].regex, r"([0-9]{1,3})\.([0-9]{1,3})",
            "commas kept"
        );
        assert_eq!(set.rules[2].color.as_deref(), Some("#ff55ff"));
        // The older format: no flags, named by its key.
        let (name, set) = &r.keyword_sets[1];
        assert_eq!(name, "Older");
        assert!(set.match_case);
        assert_eq!(set.rules[0].text, "error, fatal");
        assert_eq!(set.rules[0].color.as_deref(), Some("#ffff00"));

        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Imported", &r).unwrap();
        assert_eq!(crate::keyword_sets(dir.path()), ["Alarms", "Older"]);
        assert_eq!(
            &crate::read_keyword_set(dir.path(), "Alarms").unwrap(),
            &r.keyword_sets[0].1
        );
    }

    #[test]
    fn lists_used_keyword_lists_the_export_lacks() {
        let xml = XML.replace(
            "<string name=\"List Name\">Alarms</string>",
            "<string name=\"List Name\">Other</string>",
        );
        let r = parse_xml(&xml).unwrap();
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("1 keyword list(s) used by sessions"))
        );
    }

    #[test]
    fn reads_and_writes_known_hosts() {
        let r = parse_xml(XML).unwrap();
        assert_eq!(
            r.known_hosts,
            [
                format!("lab.example.com,192.0.2.10 ssh-ed25519 {KEY}"),
                format!("[lab.example.com]:2222,[192.0.2.10]:2222 ssh-ed25519 {KEY}"),
            ]
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::KNOWN_HOSTS_FILE);
        std::fs::write(
            &path,
            format!("lab.example.com,192.0.2.10 ssh-ed25519 {KEY}"),
        )
        .unwrap();
        let w = write_with(dir.path(), "Imported", &r, Existing::Skip).unwrap();
        assert_eq!(w.known_hosts, 1, "the one there is not doubled");
        let again = write_with(dir.path(), "Imported", &r, Existing::Skip).unwrap();
        assert_eq!(again.known_hosts, 0);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert_eq!(known_host_line("HostKeyDB.txt", ""), None);
    }

    #[test]
    fn writes_into_a_folder_and_renames_clashes() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = parse_xml(XML).unwrap();
        assert_eq!(write(dir.path(), "Imported", &r).unwrap(), 5);
        // A second import does not overwrite, and jump hosts follow renames.
        r.sessions.reverse();
        write(dir.path(), "Imported", &r).unwrap();
        let tree = crate::SessionTree::load(dir.path());
        let all = tree.root.all_sessions();
        let copy = all.iter().find(|s| s.name == "core-sw-01 (2)").unwrap();
        assert_eq!(copy.folder, ["Imported", "Lab", "Core"]);
        assert_eq!(copy.jump_host.as_deref(), Some("bastion (2)"));
    }

    #[test]
    fn importing_again_skips_or_replaces_what_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let r = parse_xml(XML).unwrap();
        let first = write_with(dir.path(), "Imported", &r, Existing::Skip).unwrap();
        assert_eq!((first.sessions, first.kept), (5, 0));
        assert!(
            r.sessions
                .iter()
                .all(|s| session_exists(dir.path(), "Imported", s))
        );
        let again = write_with(dir.path(), "Imported", &r, Existing::Skip).unwrap();
        assert_eq!((again.sessions, again.kept), (0, 5), "nothing doubled");
        let replaced = write_with(dir.path(), "Imported", &r, Existing::Replace).unwrap();
        assert_eq!(replaced.sessions, 5);
        let tree = crate::SessionTree::load(dir.path());
        assert_eq!(
            tree.root.all_sessions().len(),
            4,
            "the one without a host is not listed"
        );
    }

    #[test]
    fn a_file_with_a_byte_order_mark_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.xml");
        std::fs::write(&path, format!("\u{feff}{XML}")).unwrap();
        assert_eq!(parse_file(&path).unwrap().sessions.len(), 5);
        assert!(parse_file(&dir.path().join("none.xml")).is_err());
    }
}
