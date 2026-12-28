//! Editor window for sessions, folders and the global defaults.
//!
//! Only the values set in the file itself are written. Every empty field
//! shows the value it inherits. Changing the global defaults asks first
//! whether existing sessions that use them should follow the change.

use std::path::{Path, PathBuf};

use eframe::egui;
use przmterm_core::Protocol;
use przmterm_session::{
    Backspace, COMMON_BAUD_RATES, DEFAULT_DATA_BITS, DEFAULT_STOP_BITS, FlowControl, Folder,
    Forward, ForwardKind, LogSettings, McpAccess, McpSettings, Parity, Session, SessionSettings,
    TerminalSettings, Trigger,
};
use przmterm_transport::serial::{PortInfo, available_ports};

use crate::theme::{CONTROL_COLUMN, FIELD_WIDTH};
use crate::widgets::{Field, section, settings_row, settings_row_help, text_field};

/// Terminal types offered in the list. Any other value can still be typed in
/// the session file.
const TERM_TYPES: [&str; 9] = [
    "xterm-256color",
    "xterm",
    "vt100",
    "vt102",
    "vt220",
    "linux",
    "ansi",
    "screen-256color",
    "tmux-256color",
];

const LOG_HELP: &str = "\
Variables
  %S  session name      %H  host or serial port
  %Y  year (2026)       %M  month (01-12)
  %D  day (01-31)       %h  hour (00-23)
  %m  minute (00-59)    %s  second (00-59)
  %%  a literal %

Examples
  %S-%Y%M%D-%h%m%s.log  core-sw-01-20261101-221530.log
  %S-%Y%M%D.log         one file per session per day
  %H/%Y-%M-%D.log       a subfolder per host
  ~/logs/%S.log         absolute: ignores the log folder";

/// The file names offered in the list; anything else is *Custom*.
const LOG_FILE_TEMPLATES: [&str; 4] = [
    przmterm_session::DEFAULT_LOG_TEMPLATE,
    "%S_%Y-%M-%D_%h-%m-%s.log",
    "%S-%Y%M%D.log",
    "%H-%Y%M%D-%h%m%s.log",
];

/// The stamps offered in the list; anything else is *Custom*.
const LOG_STAMPS: [&str; 4] = [
    przmterm_session::DEFAULT_LOG_TIMESTAMP,
    "[%Y-%m-%d %H:%M:%S%.3f]",
    "[%H:%M:%S]",
    "%Y-%m-%dT%H:%M:%S%:z",
];

const STAMP_HELP: &str = "\
Codes (strftime)
  %Y  year (2026)       %m  month (01-12)     %d  day (01-31)
  %H  hour (00-23)      %M  minute (00-59)    %S  second (00-59)
  %.3f  milliseconds    %z  offset (-0300)    %:z  offset (-03:00)
  %b  month (Nov)       %a  weekday (Mon)     %%  a literal %
Anything else is written as it is.";

#[derive(Clone, PartialEq, Eq)]
enum Target {
    /// A session file; `original` is `None` for a new one.
    Session {
        original: Option<PathBuf>,
        trail: Vec<String>,
    },
    /// A folder's own settings (`folder.toml`), with rename.
    Folder { dir: PathBuf, trail: Vec<String> },
    /// `defaults.toml`.
    Global,
}

/// The confirmation shown before changing the global defaults.
struct Confirm {
    keys: Vec<&'static str>,
    /// Which existing sessions take the new values.
    scope: Scope,
}

/// Which existing sessions a change to the global settings reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Only new sessions; existing ones get the old value written in.
    NewOnly,
    /// Sessions that use the default; their own values stay.
    Inheriting,
    /// Every session and folder: their own values for these fields go.
    All,
}

/// The pages of the editor's side menu.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Page {
    General,
    Login,
    Ssh,
    Serial,
    Terminal,
    Keywords,
    Automation,
    Logging,
    Mcp,
}

impl Page {
    fn label(self) -> &'static str {
        match self {
            Page::General => "Connection",
            Page::Login => "Authentication",
            Page::Ssh => "SSH",
            Page::Serial => "Serial port",
            Page::Terminal => "Terminal",
            Page::Keywords => "Keywords",
            Page::Automation => "Automation",
            Page::Logging => "Logging",
            Page::Mcp => "AI access",
        }
    }

    /// The line under the page's title: what it controls.
    fn about(self, kind: Kind) -> &'static str {
        match (self, kind) {
            (Page::General, Kind::Session) => {
                "Where the session connects, and how it stays connected."
            }
            (Page::General, _) => "How sessions connect and stay connected.",
            (Page::Login, _) => "Who logs in, and with what.",
            (Page::Ssh, _) => "Jump host, tunnels and the other SSH options.",
            (Page::Serial, _) => "The line settings of serial consoles.",
            (Page::Terminal, _) => "Emulation, history, font, colours and cursor.",
            (Page::Keywords, _) => "Words and patterns coloured in the output.",
            (Page::Automation, _) => "A script at each login, and answers typed for you.",
            (Page::Logging, _) => {
                "A plain-text copy of what the session shows. Applies to logs started after saving."
            }
            (Page::Mcp, _) => "What an AI assistant connected with przm mcp may do.",
        }
    }
}

pub struct Editor {
    target: Target,
    title: String,
    /// The settings as they were in the file, to see what changed.
    original: SessionSettings,
    name: String,
    protocol: Option<Protocol>,
    host: String,
    port: String,
    username: String,
    /// Vault entry name; `Some("")` turns an inherited one off.
    credential: Option<String>,
    /// Names in the vault, while it is unlocked (set by the app each frame).
    pub vault_names: Option<Vec<String>>,
    /// The entries the session files name, for when the vault is locked.
    pub known_vault_names: Option<Vec<String>>,
    /// The vault window was asked for.
    vault_request: bool,
    /// Unlocking (only) was asked for, to list the entries.
    unlock_request: bool,
    identity_file: String,
    serial_port: String,
    baud_rate: String,
    /// A folder's colour in the session list (`#rrggbb`).
    color: Option<String>,
    /// About the session or folder, shown in the session list.
    description: String,
    /// A multi-line field (the description, the blocked commands) has the
    /// keyboard: Enter is a new line there, not Save.
    in_description: bool,
    /// The folder list's search and the folders made in it (on disk only
    /// once the session is saved).
    folder_pick: FolderPick,
    data_bits: Option<u8>,
    parity: Option<Parity>,
    stop_bits: Option<u8>,
    flow_control: Option<FlowControl>,
    /// Serial ports found, listed when the port menu opens.
    ports: Option<Vec<PortInfo>>,
    /// Which tunnel was switched off for taking another's port.
    tunnel_note: Option<String>,
    term_type: Option<String>,
    scrollback: String,
    /// `Some("")` is the built-in font (over an inherited one).
    font: Option<String>,
    font_size: String,
    cursor: Option<przmterm_session::CursorShape>,
    cursor_blink: Option<bool>,
    /// `#rrggbb`; `Some("")` is the default colour (over an inherited one).
    cursor_color: Option<String>,
    background: Option<String>,
    foreground: Option<String>,
    /// What Backspace sends.
    backspace: Option<Backspace>,
    /// The installed monospace fonts, given by the app once read.
    pub font_families: Option<crate::fonts::FontList>,
    log: Option<bool>,
    log_path: String,
    log_dir: String,
    log_timestamp: Option<bool>,
    log_stamp_format: String,
    log_utc: Option<bool>,
    /// The file name's and the stamp's own fields are shown (Custom picked,
    /// or a value that is none of the listed ones).
    log_path_custom: bool,
    log_stamp_custom: bool,
    /// The timestamp codes are listed under the format.
    show_stamp_help: bool,
    save_password: Option<bool>,
    debug: Option<bool>,
    keepalive: String,
    auto_reconnect: Option<bool>,
    jump_host: String,
    legacy_algorithms: Option<bool>,
    x11_forwarding: Option<bool>,
    keywords: Option<String>,
    logon_script: String,
    login_command: String,
    /// Kept as typed: a single space is a usual anti-idle text.
    anti_idle: String,
    anti_idle_interval: String,
    scp_shell: String,
    /// The keyword sets' editor on the Keywords page (made when first shown).
    keyword_ed: Option<crate::keywords::KeywordEditor>,
    /// Sets saved, renamed or deleted, for the app (open sessions follow).
    keyword_changes: Vec<crate::keywords::KeywordChange>,
    /// Tunnels set here; `None` inherits the list from above.
    forwards: Option<Vec<Forward>>,
    /// Triggers set here; `None` inherits the list from above.
    triggers: Option<Vec<Trigger>>,
    show_log_help: bool,
    mcp_access: Option<McpAccess>,
    /// One regular expression per line; empty inherits.
    mcp_block: String,
    /// The name and folder as they were, to see what changed.
    original_name: String,
    original_trail: Option<Vec<String>>,
    /// The window's frame (side menu, footer, the discard question).
    shell: Option<crate::shell::Shell>,
    /// Scroll to the log settings when the window first shows.
    scroll_to_log: bool,
    /// The page shown (side menu).
    page: Page,
    confirm: Option<Confirm>,
    error: Option<String>,
}

pub enum EditorResult {
    Open,
    Cancel,
    Saved(String),
}

fn text(v: &Option<impl ToString>) -> String {
    v.as_ref().map(|x| x.to_string()).unwrap_or_default()
}

fn opt(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// `/home/me/.ssh/id` → `~/.ssh/id`.
fn tilde(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

/// Human name of a settings key, for the confirmation.
/// `reason` with its `key`s named as the form names them, capitalised:
/// "`serial_port` is required" becomes "Serial port is required".
pub fn readable(reason: &str) -> String {
    let mut out = String::new();
    let mut parts = reason.split('`');
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (i, part) in parts.enumerate() {
        out.push_str(if i % 2 == 0 { field_label(part) } else { part });
    }
    let mut chars = out.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn field_label(key: &str) -> &'static str {
    match key {
        "protocol" => "protocol",
        "port" => "port",
        "username" => "user name",
        "credential" => "vault entry",
        "identity_file" => "key file",
        "save_password" => "save password",
        "debug" => "debug login",
        "keepalive" => "keepalive",
        "auto_reconnect" => "auto reconnect",
        "jump_host" => "jump host",
        "legacy_algorithms" => "legacy algorithms",
        "x11_forwarding" => "X11 forwarding",
        "keywords" => "keyword highlighting",
        "logon_script" => "logon script",
        "login_command" => "command after login",
        "anti_idle" => "anti-idle text",
        "anti_idle_interval" => "anti-idle interval",
        "scp_shell" => "SCP shell",
        "forward" => "tunnels",
        "trigger" => "triggers",
        "baud_rate" => "baud rate",
        "data_bits" => "data bits",
        "parity" => "parity",
        "stop_bits" => "stop bits",
        "flow_control" => "flow control",
        "terminal.term_type" => "terminal type",
        "terminal.scrollback" => "scrollback",
        "terminal.font" => "font",
        "terminal.font_size" => "font size",
        "terminal.cursor" => "cursor",
        "terminal.cursor_blink" => "cursor blink",
        "terminal.cursor_color" => "cursor color",
        "terminal.background" => "background color",
        "terminal.foreground" => "text color",
        "log.enabled" => "log to file",
        "log.path" => "log file",
        "log.dir" => "log folder",
        "log.timestamp" => "timestamp each line",
        "log.timestamp_format" => "timestamp format",
        "log.utc" => "log times in UTC",
        "mcp.access" => "AI access",
        "mcp.block" => "AI blocked commands",
        "host" => "host",
        "serial_port" => "serial port",
        _ => "setting",
    }
}

/// Everything a row needs to know about inheritance.
struct Context {
    /// Effective values coming from above.
    inherited: SessionSettings,
    /// The folders above, nearest first, with their own settings: where an
    /// inherited value comes from.
    chain: Vec<(String, SessionSettings)>,
    /// `defaults.toml`, for the same.
    defaults: SessionSettings,
    /// Names of the saved SSH sessions, for the jump host list.
    ssh_sessions: Vec<String>,
    /// Keyword sets in `<config>/keywords`.
    keyword_sets: Vec<String>,
    protocol: Protocol,
    /// Default log folder, `<config>/logs`.
    logs_dir: String,
    config_dir: PathBuf,
}

impl Context {
    fn builtin(&self, key: &str) -> String {
        match key {
            "protocol" => "ssh".into(),
            "port" => self.protocol.default_port().unwrap_or(22).to_string(),
            "username" => "asked at login".into(),
            "credential" => "none".into(),
            "identity_file" => "agent and ~/.ssh keys".into(),
            "save_password" => "ask".into(),
            "debug" => "no".into(),
            "keepalive" => format!("{} (0 = off)", przmterm_session::DEFAULT_KEEPALIVE),
            "auto_reconnect" => "no".into(),
            "jump_host" => "none (direct), or a session name or user@host".into(),
            "legacy_algorithms" => "yes".into(),
            "x11_forwarding" => "no".into(),
            "keywords" => "none".into(),
            "logon_script" => "none".into(),
            "login_command" => "none".into(),
            "anti_idle" => "off".into(),
            "anti_idle_interval" => przmterm_session::DEFAULT_ANTI_IDLE_INTERVAL.to_string(),
            "scp_shell" => "Default".into(),
            "forward" => "none".into(),
            "trigger" => "none".into(),
            "serial_port" => "/dev/ttyUSB0 or COM3".into(),
            "baud_rate" => przmterm_session::DEFAULT_BAUD_RATE.to_string(),
            "data_bits" => DEFAULT_DATA_BITS.to_string(),
            "parity" => "none".into(),
            "stop_bits" => DEFAULT_STOP_BITS.to_string(),
            "flow_control" => "none".into(),
            "terminal.term_type" => "xterm-256color".into(),
            "terminal.scrollback" => "10000".into(),
            "terminal.font" => crate::fonts::BUILT_IN.into(),
            "terminal.font_size" => przmterm_session::DEFAULT_FONT_SIZE.to_string(),
            "terminal.cursor" => "block".into(),
            "terminal.cursor_blink" => "no".into(),
            "terminal.cursor_color" => "default".into(),
            "terminal.background" => "default".into(),
            "terminal.foreground" => "default".into(),
            "terminal.backspace" => "Backspace (^H)".into(),
            "log.enabled" => "yes".into(),
            "log.path" => przmterm_session::DEFAULT_LOG_TEMPLATE.into(),
            "log.dir" => self.logs_dir.clone(),
            "log.timestamp" => "no".into(),
            "log.timestamp_format" => przmterm_session::DEFAULT_LOG_TIMESTAMP.into(),
            "log.utc" => "no".into(),
            "mcp.access" => "none".into(),
            "mcp.block" => przmterm_session::DEFAULT_MCP_BLOCK.join("\n"),
            _ => String::new(),
        }
    }

    /// The inherited value, shown in grey in an empty field.
    fn hint(&self, key: &str) -> String {
        self.inherited
            .field_text(key)
            .unwrap_or_else(|| self.builtin(key))
    }

    /// Where the inherited value of `key` is set.
    fn source(&self, key: &str) -> String {
        self.chain
            .iter()
            .find(|(_, own)| own.field_text(key).is_some())
            .map(|(label, _)| label.clone())
            .unwrap_or_else(|| {
                if self.defaults.field_text(key).is_some() {
                    "Global settings".to_string()
                } else {
                    "PrzmTerm's default".to_string()
                }
            })
    }

    /// The inherited value and where it comes from, for ↺.
    fn note(&self, key: &str) -> String {
        format!("{}, from {}", self.hint(key), self.source(key))
    }
}

/// Two switched-on tunnels of `list` that take the same port, said.
fn port_clash(list: &[Forward]) -> Option<String> {
    let (i, j) = (0..list.len()).find_map(|i| {
        przmterm_core::forward::clashes(list, i)
            .first()
            .map(|&j| (i, j))
    })?;
    Some(format!(
        "Tunnels {} and {} take the same port: switch one off",
        i + 1,
        j + 1
    ))
}

impl Editor {
    pub fn new_session(trail: &[String]) -> Self {
        Self::from_settings(
            Target::Session {
                original: None,
                trail: trail.to_vec(),
            },
            "New session",
            "",
            &SessionSettings::default(),
        )
    }

    /// A new saved session from one opened with Quick connect.
    pub fn save_quick(session: &Session) -> Self {
        let mut s = SessionSettings {
            protocol: (session.protocol != Protocol::Ssh).then_some(session.protocol),
            debug: session.debug.then_some(true),
            ..SessionSettings::default()
        };
        let name = match &session.target {
            przmterm_session::Target::Network {
                host,
                port,
                username,
            } => {
                s.host = Some(host.clone());
                s.port = (Some(*port) != session.protocol.default_port()).then_some(*port);
                s.username = username.clone();
                host.clone()
            }
            przmterm_session::Target::Serial(line) => {
                s.serial_port = Some(line.port.clone());
                s.baud_rate = Some(line.baud_rate);
                line.port
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or("serial")
                    .to_string()
            }
            przmterm_session::Target::Local => "local".into(),
        };
        let mut name = name;
        przmterm_session::strip_forbidden(&mut name);
        Self::from_settings(
            Target::Session {
                original: None,
                trail: Vec::new(),
            },
            "Save session",
            &name,
            &s,
        )
    }

    pub fn edit(session: &Session) -> Self {
        let settings = przmterm_session::read_session_settings(&session.path).unwrap_or_default();
        Self::from_settings(
            Target::Session {
                original: Some(session.path.clone()),
                trail: session.folder.clone(),
            },
            &format!("Edit {}", session.name),
            &session.name,
            &settings,
        )
    }

    /// Opens a session file that could not be listed (a required setting
    /// is missing, say), to fix it. `None` if `path` is not a session file
    /// below `config_dir`.
    pub fn fix(path: &Path, config_dir: &Path) -> Option<Self> {
        let sessions = config_dir.join(przmterm_session::SESSIONS_DIR);
        let folder = path.parent()?.strip_prefix(&sessions).ok()?;
        if path.extension()? != "toml" || path.file_name()? == przmterm_session::FOLDER_FILE {
            return None;
        }
        let name = path.file_stem()?.to_string_lossy().into_owned();
        let trail = folder
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let settings = przmterm_session::read_session_settings(path).unwrap_or_default();
        Some(Self::from_settings(
            Target::Session {
                original: Some(path.to_path_buf()),
                trail,
            },
            &format!("Fix {name}"),
            &name,
            &settings,
        ))
    }

    /// Like [`Editor::edit`], opened at the log settings.
    pub fn edit_log(session: &Session) -> Self {
        let mut editor = Self::edit(session);
        editor.scroll_to_log = true;
        editor.page = Page::Logging;
        editor
    }

    pub fn duplicate(session: &Session) -> Self {
        let settings = przmterm_session::read_session_settings(&session.path).unwrap_or_default();
        Self::from_settings(
            Target::Session {
                original: None,
                trail: session.folder.clone(),
            },
            &format!("Duplicate {}", session.name),
            &format!("{}-copy", session.name),
            &settings,
        )
    }

    pub fn folder(folder: &Folder) -> Self {
        Self::from_settings(
            Target::Folder {
                dir: folder.dir.clone(),
                trail: folder.trail.clone(),
            },
            &format!("Folder {}", folder.name),
            &folder.name,
            &folder.own,
        )
    }

    pub fn global(config_dir: &Path) -> Self {
        let settings = przmterm_session::read_session_settings(
            &config_dir.join(przmterm_session::DEFAULTS_FILE),
        )
        .unwrap_or_default();
        Self::from_settings(Target::Global, "Global settings", "", &settings)
    }

    fn from_settings(target: Target, title: &str, name: &str, s: &SessionSettings) -> Self {
        Self {
            target: target.clone(),
            title: title.to_string(),
            original: s.clone(),
            name: name.to_string(),
            protocol: s.protocol,
            host: text(&s.host),
            port: text(&s.port),
            username: text(&s.username),
            credential: s.credential.clone(),
            vault_names: None,
            color: s.color.clone(),
            description: text(&s.description),
            in_description: false,
            folder_pick: FolderPick::default(),
            known_vault_names: None,
            vault_request: false,
            unlock_request: false,
            identity_file: text(&s.identity_file),
            serial_port: text(&s.serial_port),
            baud_rate: text(&s.baud_rate),
            data_bits: s.data_bits,
            parity: s.parity,
            stop_bits: s.stop_bits,
            flow_control: s.flow_control,
            ports: None,
            tunnel_note: None,
            term_type: s.terminal.term_type.clone(),
            scrollback: text(&s.terminal.scrollback),
            font: s.terminal.font.clone(),
            font_size: text(&s.terminal.font_size),
            cursor: s.terminal.cursor,
            cursor_blink: s.terminal.cursor_blink,
            cursor_color: s.terminal.cursor_color.clone(),
            background: s.terminal.background.clone(),
            foreground: s.terminal.foreground.clone(),
            backspace: s.terminal.backspace,
            font_families: None,
            log: s.log.enabled,
            log_path: text(&s.log.path),
            log_dir: text(&s.log.dir),
            log_timestamp: s.log.timestamp,
            log_stamp_format: text(&s.log.timestamp_format),
            log_utc: s.log.utc,
            log_path_custom: s
                .log
                .path
                .as_deref()
                .is_some_and(|p| !LOG_FILE_TEMPLATES.contains(&p)),
            log_stamp_custom: s
                .log
                .timestamp_format
                .as_deref()
                .is_some_and(|f| !LOG_STAMPS.contains(&f)),
            show_stamp_help: false,
            save_password: s.save_password,
            debug: s.debug,
            keepalive: text(&s.keepalive),
            auto_reconnect: s.auto_reconnect,
            jump_host: text(&s.jump_host),
            legacy_algorithms: s.legacy_algorithms,
            x11_forwarding: s.x11_forwarding,
            keywords: s.keywords.clone(),
            logon_script: text(&s.logon_script),
            login_command: text(&s.login_command),
            anti_idle: s.anti_idle.clone().unwrap_or_default(),
            anti_idle_interval: text(&s.anti_idle_interval),
            scp_shell: text(&s.scp_shell),
            keyword_ed: None,
            keyword_changes: Vec::new(),
            forwards: s.forwards.clone(),
            triggers: s.triggers.clone(),
            show_log_help: false,
            mcp_access: s.mcp.access,
            mcp_block: s
                .mcp
                .block
                .as_ref()
                .map(|b| b.join("\n"))
                .unwrap_or_default(),
            original_name: name.trim().to_string(),
            original_trail: match &target {
                Target::Session { trail, .. } => Some(trail.clone()),
                _ => None,
            },
            shell: None,
            scroll_to_log: false,
            page: Page::General,
            confirm: None,
            error: None,
        }
    }

    /// The vault window was asked for (once).
    pub fn take_vault_request(&mut self) -> bool {
        std::mem::take(&mut self.vault_request)
    }

    pub fn take_unlock_request(&mut self) -> bool {
        std::mem::take(&mut self.unlock_request)
    }

    /// The keyword sets saved, renamed or deleted since the last call.
    pub fn take_keyword_changes(&mut self) -> Vec<crate::keywords::KeywordChange> {
        std::mem::take(&mut self.keyword_changes)
    }

    /// Takes the keyword editor's changes: this form follows sets renamed
    /// or deleted, and the app hears of them.
    fn absorb_keyword_changes(&mut self) {
        use crate::keywords::KeywordChange;
        let Some(ed) = &mut self.keyword_ed else {
            return;
        };
        let changes = ed.take_changes();
        for change in &changes {
            match change {
                KeywordChange::Renamed(old, new) if self.keywords.as_ref() == Some(old) => {
                    self.keywords = Some(new.clone());
                }
                KeywordChange::Deleted(name) if self.keywords.as_ref() == Some(name) => {
                    self.keywords = None;
                }
                _ => {}
            }
        }
        self.keyword_changes.extend(changes);
    }

    fn is_session(&self) -> bool {
        matches!(self.target, Target::Session { .. })
    }

    fn settings(&self) -> Result<SessionSettings, String> {
        fn number<T: std::str::FromStr>(field: &str, s: &str) -> Result<Option<T>, String> {
            match opt(s) {
                None => Ok(None),
                Some(v) => v
                    .parse()
                    .map(Some)
                    .map_err(|_| format!("{field}: `{v}` is not a valid number")),
            }
        }
        let session = self.is_session();
        Ok(SessionSettings {
            protocol: self.protocol,
            host: if session { opt(&self.host) } else { None },
            port: number("Port", &self.port)?,
            username: opt(&self.username),
            credential: self.credential.clone(),
            identity_file: opt(&self.identity_file),
            save_password: self.save_password,
            debug: self.debug,
            keepalive: number("Keepalive", &self.keepalive)?,
            auto_reconnect: self.auto_reconnect,
            jump_host: opt(&self.jump_host),
            legacy_algorithms: self.legacy_algorithms,
            x11_forwarding: self.x11_forwarding,
            keywords: self.keywords.clone(),
            logon_script: opt(&self.logon_script),
            login_command: opt(&self.login_command),
            anti_idle: (!self.anti_idle.is_empty()).then(|| self.anti_idle.clone()),
            anti_idle_interval: number("Anti-idle interval", &self.anti_idle_interval)?,
            scp_shell: opt(&self.scp_shell),
            triggers: match &self.triggers {
                None => None,
                Some(list) => {
                    let list: Vec<Trigger> = list
                        .iter()
                        .filter(|t| !t.pattern.is_empty())
                        .cloned()
                        .collect();
                    let (_, problems) = przmterm_term::triggers::TriggerEngine::new(&list);
                    if let Some(p) = problems.first() {
                        return Err(format!("Triggers: {p}"));
                    }
                    Some(list)
                }
            },
            forwards: match &self.forwards {
                None => None,
                Some(list) => {
                    let list: Vec<Forward> = list
                        .iter()
                        .filter(|f| !f.listen.trim().is_empty() || !f.target.trim().is_empty())
                        .cloned()
                        .collect();
                    for (i, f) in list.iter().enumerate() {
                        f.tunnel().map_err(|e| format!("Tunnel {}: {e}", i + 1))?;
                    }
                    if let Some(clash) = port_clash(&list) {
                        return Err(clash);
                    }
                    Some(list)
                }
            },
            serial_port: if session {
                opt(&self.serial_port)
            } else {
                None
            },
            baud_rate: number("Baud rate", &self.baud_rate)?,
            data_bits: self.data_bits,
            parity: self.parity,
            stop_bits: self.stop_bits,
            flow_control: self.flow_control,
            terminal: TerminalSettings {
                term_type: self.term_type.clone(),
                scrollback: number::<usize>("Scrollback", &self.scrollback)?
                    .map(|n| n.min(przmterm_session::MAX_SCROLLBACK)),
                font: self.font.clone(),
                font_size: match number::<u16>("Font size", &self.font_size)? {
                    Some(n) if !przmterm_session::FONT_SIZES.contains(&n) => {
                        return Err(format!(
                            "Font size: from {} to {} points",
                            przmterm_session::FONT_SIZES.start(),
                            przmterm_session::FONT_SIZES.end()
                        ));
                    }
                    n => n,
                },
                cursor: self.cursor,
                cursor_blink: self.cursor_blink,
                cursor_color: self.cursor_color.clone(),
                background: self.background.clone(),
                foreground: self.foreground.clone(),
                backspace: self.backspace,
            },
            log: LogSettings {
                enabled: self.log,
                path: opt(&self.log_path),
                dir: opt(&self.log_dir),
                timestamp: self.log_timestamp,
                timestamp_format: opt(&self.log_stamp_format),
                utc: self.log_utc,
            },
            mcp: McpSettings {
                access: self.mcp_access,
                block: match self.mcp_block.trim() {
                    "" => None,
                    text => {
                        let list: Vec<String> = text
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(String::from)
                            .collect();
                        for line in &list {
                            fancy_regex::Regex::new(line)
                                .map_err(|e| format!("AI access, blocked `{line}`: {e}"))?;
                        }
                        Some(list)
                    }
                },
            },
            color: self.color.clone(),
            description: Some(self.description.trim().to_string()).filter(|d| !d.is_empty()),
            ..SessionSettings::default()
        })
    }

    /// A session must connect with what it sets and inherits: one without
    /// a serial port, say, would be saved but not listed.
    fn check_session(&self, inherited: &SessionSettings) -> Result<(), String> {
        let Target::Session { trail, .. } = &self.target else {
            return Ok(());
        };
        let settings = inherited.overlay(&self.settings()?);
        przmterm_session::Session::resolve(
            self.name.trim(),
            trail.clone(),
            PathBuf::new(),
            &settings,
        )
        .map(drop)
        .map_err(|e| match e {
            przmterm_session::SessionError::Invalid { reason, .. } => readable(&reason),
            e => e.to_string(),
        })
    }

    /// Saves, or for the global defaults with changes, asks first.
    fn save_or_confirm(&mut self, config_dir: &Path) -> Result<Option<String>, String> {
        // A keyword set being edited is saved with the settings.
        if let Some(ed) = &mut self.keyword_ed {
            let saved = ed.save_if_dirty();
            self.absorb_keyword_changes();
            if let Err(e) = saved {
                self.page = Page::Keywords;
                return Err(e);
            }
        }
        if self.target == Target::Global {
            let new = self.settings()?;
            let keys = self.original.changed_fields(&new);
            if !keys.is_empty() {
                self.confirm = Some(Confirm {
                    keys,
                    scope: Scope::Inheriting,
                });
                return Ok(None);
            }
        }
        self.save(config_dir, Scope::Inheriting).map(Some)
    }

    /// Writes the file. For the global defaults, `apply_existing == false`
    /// first keeps the old values in the sessions that use them.
    fn save(&self, config_dir: &Path, scope: Scope) -> Result<String, String> {
        let settings = self.settings()?;
        match &self.target {
            Target::Session { original, trail } => {
                przmterm_session::validate_name(&self.name)?;
                let name = self.name.trim().to_string();
                przmterm_session::save_session(
                    config_dir,
                    &trail.join("/"),
                    &name,
                    &settings,
                    original.as_deref(),
                )
                .map_err(|e| e.to_string())?;
                Ok(name)
            }
            Target::Folder { dir, .. } => {
                przmterm_session::validate_name(&self.name)?;
                let name = self.name.trim().to_string();
                przmterm_session::write_folder_settings(dir, &settings)
                    .map_err(|e| e.to_string())?;
                przmterm_session::rename_folder(dir, &name).map_err(|e| e.to_string())?;
                Ok(format!("folder {name}"))
            }
            Target::Global => {
                let mut note = String::new();
                let keys = self.original.changed_fields(&settings);
                if scope == Scope::All {
                    let cleared = przmterm_session::clear_overrides(config_dir, &keys)
                        .map_err(|e| e.to_string())?;
                    if cleared > 0 {
                        note = format!(" {cleared} session(s) or folder(s) now follow it.");
                    }
                }
                if scope == Scope::NewOnly {
                    let (kept, skipped) =
                        przmterm_session::keep_old_defaults(config_dir, &self.original, &keys)
                            .map_err(|e| e.to_string())?;
                    note = format!(" {kept} session(s) kept their old values");
                    if skipped > 0 {
                        note.push_str(&format!(" ({skipped} unset value(s) could not be kept)"));
                    }
                    note.push('.');
                }
                przmterm_session::write_defaults(config_dir, &settings)
                    .map_err(|e| e.to_string())?;
                Ok(format!("global settings.{note}"))
            }
        }
    }

    /// What is set above this layer, and what the pages need to show it.
    fn context(&self, config_dir: &Path, root: &Folder) -> Context {
        let (inherited, above): (SessionSettings, Vec<String>) = match &self.target {
            Target::Session { trail, .. } => (
                root.find(trail)
                    .map(|f| f.settings.clone())
                    .unwrap_or_default(),
                trail.clone(),
            ),
            Target::Folder { trail, .. } => (
                root.find(trail)
                    .map(|f| f.inherited.clone())
                    .unwrap_or_default(),
                trail[..trail.len().saturating_sub(1)].to_vec(),
            ),
            Target::Global => (SessionSettings::default(), Vec::new()),
        };
        // The folders a value can come from, nearest first.
        let mut chain = Vec::new();
        if self.target != Target::Global {
            for i in (0..=above.len()).rev() {
                if let Some(f) = root.find(&above[..i]) {
                    let label = if i == 0 {
                        "the sessions folder".to_string()
                    } else {
                        format!("folder {}", f.name)
                    };
                    chain.push((label, f.own.clone()));
                }
            }
        }
        let defaults = if self.target == Target::Global {
            SessionSettings::default()
        } else {
            root.inherited.clone()
        };
        let protocol = self.protocol.or(inherited.protocol).unwrap_or_default();
        Context {
            ssh_sessions: root
                .all_sessions()
                .into_iter()
                .filter(|s| s.protocol == Protocol::Ssh)
                .map(|s| s.name.clone())
                .collect(),
            keyword_sets: przmterm_session::keyword_sets(config_dir),
            protocol,
            logs_dir: tilde(&config_dir.join(przmterm_session::LOGS_DIR)),
            config_dir: config_dir.to_path_buf(),
            inherited,
            chain,
            defaults,
        }
    }

    /// Something differs from what is saved (a new session always does).
    fn dirty(&self) -> bool {
        if matches!(self.target, Target::Session { original: None, .. }) {
            return true;
        }
        let trail = match &self.target {
            Target::Session { trail, .. } => Some(trail),
            _ => None,
        };
        let settings_changed = match self.settings() {
            Ok(s) => {
                !self.original.changed_fields(&s).is_empty()
                    || s.color != self.original.color
                    || s.description != self.original.description
            }
            Err(_) => true,
        };
        settings_changed
            || self.name.trim() != self.original_name
            || trail != self.original_trail.as_ref()
            || self.keyword_ed.as_ref().is_some_and(|k| k.dirty())
    }

    /// The values that cannot be saved, by key, with what is wrong.
    fn errors(&self, cx: &Context) -> Errors {
        let mut errors = Errors::new();
        let mut number = |key: &'static str, text: &str, ok: fn(u64) -> bool, message: &str| {
            if let Some(v) = opt(text)
                && !v.parse::<u64>().is_ok_and(ok)
            {
                errors.insert(key, message.to_string());
            }
        };
        number(
            "port",
            &self.port,
            |n| (1..=65535).contains(&n),
            "From 1 to 65535",
        );
        number(
            "keepalive",
            &self.keepalive,
            |n| n <= u64::from(u32::MAX),
            "Seconds (0 for none)",
        );
        number(
            "anti_idle_interval",
            &self.anti_idle_interval,
            |n| n <= u64::from(u32::MAX),
            "Seconds (0 for none)",
        );
        number(
            "baud_rate",
            &self.baud_rate,
            |n| n > 0 && n <= u64::from(u32::MAX),
            "A rate such as 9600 or 115200",
        );
        number(
            "terminal.scrollback",
            &self.scrollback,
            |n| usize::try_from(n).is_ok(),
            "A number of lines",
        );
        number(
            "terminal.font_size",
            &self.font_size,
            |n| u16::try_from(n).is_ok_and(|n| przmterm_session::FONT_SIZES.contains(&n)),
            "From 8 to 36 points",
        );
        if self.target != Target::Global
            && let Err(e) = przmterm_session::validate_name(&self.name)
        {
            errors.insert("name", readable(&e));
        }
        if self.is_session() {
            let network = matches!(cx.protocol, Protocol::Ssh | Protocol::Telnet);
            if network && opt(&self.host).is_none() && cx.inherited.host.is_none() {
                errors.insert("host", "Required: the address to connect to".into());
            }
            if cx.protocol == Protocol::Serial
                && opt(&self.serial_port).is_none()
                && cx.inherited.serial_port.is_none()
            {
                errors.insert("serial_port", "Required for a serial session".into());
            }
        }
        if let Some(path) = opt(&self.identity_file)
            && !przmterm_session::expand_tilde(&path).is_file()
        {
            errors.insert("identity_file", "No such file".into());
        }
        if let Some(list) = &self.triggers {
            let list: Vec<Trigger> = list
                .iter()
                .filter(|t| !t.pattern.is_empty())
                .cloned()
                .collect();
            let (_, problems) = przmterm_term::triggers::TriggerEngine::new(&list);
            if let Some(p) = problems.first() {
                errors.insert("trigger", p.to_string());
            }
        }
        if let Some(list) = &self.forwards {
            let wrong = list
                .iter()
                .filter(|f| !f.listen.trim().is_empty() || !f.target.trim().is_empty())
                .enumerate()
                .find_map(|(i, f)| f.tunnel().err().map(|e| format!("Tunnel {}: {e}", i + 1)));
            if let Some(wrong) = wrong {
                errors.insert("forward", wrong);
            } else if let Some(clash) = port_clash(list) {
                errors.insert("forward", clash);
            }
        }
        if let Some(format) = opt(&self.log_stamp_format)
            && let Err(e) = przmterm_term::log::check_format(&format)
        {
            errors.insert("log.timestamp_format", e);
        }
        for line in self
            .mcp_block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            if let Err(e) = fancy_regex::Regex::new(line) {
                errors.insert("mcp.block", format!("`{line}`: {e}"));
                break;
            }
        }
        errors
    }

    /// The page a key's field is on.
    fn page_of(&self, key: &str) -> Page {
        let serial_session = self.is_session()
            && matches!(
                key,
                "baud_rate" | "data_bits" | "parity" | "stop_bits" | "flow_control"
            );
        match key {
            _ if serial_session => Page::General,
            "baud_rate" | "data_bits" | "parity" | "stop_bits" | "flow_control" => Page::Serial,
            "username" | "credential" | "identity_file" | "save_password" | "debug" => Page::Login,
            "jump_host" | "x11_forwarding" | "forward" | "legacy_algorithms" | "scp_shell" => {
                Page::Ssh
            }
            "keywords" => Page::Keywords,
            "logon_script" | "login_command" | "trigger" => Page::Automation,
            k if k.starts_with("terminal.") => Page::Terminal,
            k if k.starts_with("log.") => Page::Logging,
            k if k.starts_with("mcp.") => Page::Mcp,
            _ => Page::General,
        }
    }

    /// The keys *Restore defaults* clears on `page` (not the session's name,
    /// folder, host or protocol: what it is).
    fn page_fields(&self, page: Page, cx: &Context) -> Vec<&'static str> {
        let serial = [
            "baud_rate",
            "data_bits",
            "parity",
            "stop_bits",
            "flow_control",
        ];
        match page {
            Page::General => {
                let mut keys = vec![
                    "port",
                    "keepalive",
                    "auto_reconnect",
                    "anti_idle",
                    "anti_idle_interval",
                ];
                if !self.is_session() {
                    keys.push("protocol");
                } else if cx.protocol == Protocol::Serial {
                    keys.extend(serial);
                }
                keys
            }
            Page::Login => vec![
                "username",
                "credential",
                "identity_file",
                "save_password",
                "debug",
            ],
            Page::Ssh => vec![
                "jump_host",
                "x11_forwarding",
                "forward",
                "legacy_algorithms",
                "scp_shell",
            ],
            Page::Serial => serial.to_vec(),
            Page::Terminal => vec![
                "terminal.term_type",
                "terminal.scrollback",
                "terminal.font",
                "terminal.font_size",
                "terminal.cursor",
                "terminal.cursor_blink",
                "terminal.cursor_color",
                "terminal.background",
                "terminal.foreground",
                "terminal.backspace",
            ],
            Page::Keywords => vec!["keywords"],
            Page::Automation => vec!["login_command", "logon_script", "trigger"],
            Page::Logging => vec![
                "log.enabled",
                "log.path",
                "log.dir",
                "log.timestamp",
                "log.timestamp_format",
                "log.utc",
            ],
            Page::Mcp => vec!["mcp.access", "mcp.block"],
        }
    }

    /// The page shown has values set here.
    fn can_restore(&self, cx: &Context) -> bool {
        let keys = self.page_fields(self.page, cx);
        match self.settings() {
            Ok(s) => keys.iter().any(|k| s.field_text(k).is_some()),
            Err(_) => true,
        }
    }

    /// Clears the page's values: they are inherited again.
    fn restore_page(&mut self, cx: &Context) {
        for key in self.page_fields(self.page, cx) {
            self.clear_field(key);
        }
    }

    fn clear_field(&mut self, key: &str) {
        match key {
            "protocol" => self.protocol = None,
            "port" => self.port.clear(),
            "keepalive" => self.keepalive.clear(),
            "auto_reconnect" => self.auto_reconnect = None,
            "anti_idle" => self.anti_idle.clear(),
            "anti_idle_interval" => self.anti_idle_interval.clear(),
            "baud_rate" => self.baud_rate.clear(),
            "data_bits" => self.data_bits = None,
            "parity" => self.parity = None,
            "stop_bits" => self.stop_bits = None,
            "flow_control" => self.flow_control = None,
            "username" => self.username.clear(),
            "credential" => self.credential = None,
            "identity_file" => self.identity_file.clear(),
            "save_password" => self.save_password = None,
            "debug" => self.debug = None,
            "jump_host" => self.jump_host.clear(),
            "x11_forwarding" => self.x11_forwarding = None,
            "forward" => self.forwards = None,
            "legacy_algorithms" => self.legacy_algorithms = None,
            "scp_shell" => self.scp_shell.clear(),
            "terminal.term_type" => self.term_type = None,
            "terminal.scrollback" => self.scrollback.clear(),
            "terminal.font" => self.font = None,
            "terminal.font_size" => self.font_size.clear(),
            "terminal.cursor" => self.cursor = None,
            "terminal.cursor_blink" => self.cursor_blink = None,
            "terminal.cursor_color" => self.cursor_color = None,
            "terminal.background" => self.background = None,
            "terminal.foreground" => self.foreground = None,
            "terminal.backspace" => self.backspace = None,
            "keywords" => self.keywords = None,
            "logon_script" => self.logon_script.clear(),
            "login_command" => self.login_command.clear(),
            "trigger" => self.triggers = None,
            "log.enabled" => self.log = None,
            "log.path" => {
                self.log_path.clear();
                self.log_path_custom = false;
            }
            "log.dir" => self.log_dir.clear(),
            "log.timestamp" => self.log_timestamp = None,
            "log.timestamp_format" => {
                self.log_stamp_format.clear();
                self.log_stamp_custom = false;
            }
            "log.utc" => self.log_utc = None,
            "mcp.access" => self.mcp_access = None,
            "mcp.block" => self.mcp_block.clear(),
            _ => {}
        }
    }

    /// The side menu's pages, with whether each has a field to fix.
    fn nav_items(&self, cx: &Context, errors: &Errors) -> Vec<(Page, bool)> {
        self.pages(cx)
            .into_iter()
            .map(|page| (page, errors.keys().any(|k| self.page_of(k) == page)))
            .collect()
    }

    /// Saves what the form holds, after the keyword set being edited; for
    /// the global defaults with changes, `Ok(None)`: the question of which
    /// sessions take them comes first ([`Editor::scope_question`]).
    fn try_save(&mut self, cx: &Context) -> Result<Option<String>, String> {
        self.check_session(&cx.inherited)?;
        self.save_or_confirm(&cx.config_dir)
    }

    /// Which sessions take a change to the global defaults, over the
    /// window. `Some` once answered: saved, or the error.
    fn scope_question(
        &mut self,
        ctx: &egui::Context,
        config_dir: &Path,
    ) -> Option<Result<String, String>> {
        let confirm = self.confirm.as_mut()?;
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut back = escape;
        let mut go = false;
        egui::Modal::new(egui::Id::unique("przm-global-scope"))
            .frame(crate::theme::question_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(crate::theme::DIALOG_WIDTH + 60.0);
                ui.label(
                    egui::RichText::new("Apply the new values to")
                        .font(crate::theme::section_font())
                        .color(crate::theme::p().text_primary),
                );
                let names: Vec<&str> = confirm.keys.iter().map(|k| field_label(k)).collect();
                ui.weak(format!("Changed: {}.", names.join(", ")));
                ui.add_space(crate::theme::SPACE_8);
                for (scope, text, hint) in [
                    (
                        Scope::Inheriting,
                        "Sessions that use the default",
                        "Sessions and folders with their own value keep it.",
                    ),
                    (
                        Scope::All,
                        "All sessions, including customized ones",
                        "Their own values for these fields are removed.",
                    ),
                    (
                        Scope::NewOnly,
                        "New sessions only",
                        "Existing sessions keep their current value.",
                    ),
                ] {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if crate::theme::radio(ui, confirm.scope == scope, text).clicked() {
                            confirm.scope = scope;
                        }
                        ui.horizontal(|ui| {
                            ui.add_space(22.0);
                            ui.weak(hint);
                        });
                    });
                    ui.add_space(2.0);
                }
                ui.add_space(crate::theme::SPACE_8);
                ui.label(egui::RichText::new("This cannot be undone.").strong());
                ui.add_space(crate::theme::SPACE_8);
                match crate::widgets::question_buttons(
                    ui,
                    ("Save", crate::widgets::Yes::Primary),
                    "Back",
                    false,
                ) {
                    Some(true) => go = true,
                    Some(false) => back = true,
                    None => {}
                }
            });
        if go {
            let scope = confirm.scope;
            self.confirm = None;
            Some(self.save(config_dir, scope))
        } else {
            if back {
                self.confirm = None;
            }
            None
        }
    }

    /// The page of the side menu shown.
    fn page_ui(&mut self, ui: &mut egui::Ui, cx: &Context, root: &Folder, errors: &Errors) {
        crate::shell::page_title(ui, self.page.label(), self.page.about(self.target_kind()));
        if let Some(err) = &self.error {
            ui.colored_label(crate::theme::p().danger_text, err);
        }
        self.in_description = false;
        match self.page {
            Page::General => self.connection_page(ui, cx, root, errors),
            Page::Login => self.login_page(ui, cx, errors),
            Page::Ssh => self.ssh_page(ui, cx, errors),
            Page::Serial => section(ui, "Line", "", |ui| self.serial_rows(ui, cx, errors)),
            Page::Terminal => self.terminal_page(ui, cx, errors),
            Page::Keywords => self.keywords_page(ui, cx),
            Page::Automation => self.automation_page(ui, cx, errors),
            Page::Logging => self.logging_page(ui, cx, errors),
            Page::Mcp => self.mcp_page(ui, cx, errors),
        }
    }

    fn target_kind(&self) -> Kind {
        match self.target {
            Target::Session { .. } => Kind::Session,
            Target::Folder { .. } => Kind::Folder,
            Target::Global => Kind::Global,
        }
    }

    /// Draws the window. `root` is the session tree, for the folder picker
    /// and the inherited values. `in_front` is false while a window it
    /// opened (the vault) is in front.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        config_dir: &Path,
        root: &Folder,
        in_front: bool,
    ) -> EditorResult {
        let cx = self.context(config_dir, root);
        if !self.pages(&cx).contains(&self.page) {
            self.page = Page::General;
        }
        if let Some(done) = self.scope_question(ctx, config_dir) {
            match done {
                Ok(message) => return EditorResult::Saved(message),
                Err(e) => self.error = Some(e),
            }
        }
        let errors = self.errors(&cx);
        let nav = self.nav_items(&cx, &errors);
        let footer = crate::shell::Footer {
            dirty: self.dirty(),
            errors: errors.len(),
            can_restore: self.can_restore(&cx),
            enter_saves: !self.in_description && !self.keyword_popup(),
        };
        let current = self.page;
        let mut picked = None;
        let mut shell = self.shell.take().unwrap_or_else(|| {
            crate::shell::Shell::new(egui::Id::unique(&self.title), &self.title)
        });
        // A keyword set's popup (rename, delete) has the keyboard: its Esc
        // is not this window's.
        let in_front = in_front && self.confirm.is_none() && !self.keyword_popup();
        let asked = shell.show(
            ctx,
            footer,
            in_front,
            |ui| {
                for (page, error) in &nav {
                    if crate::shell::nav_item(ui, *page == current, page.label(), *error).clicked()
                    {
                        picked = Some(*page);
                    }
                }
            },
            |ui| self.page_ui(ui, &cx, root, &errors),
        );
        self.shell = Some(shell);
        if let Some(page) = picked {
            self.page = page;
        }
        if asked.restore {
            self.restore_page(&cx);
        }
        if asked.cancel {
            return EditorResult::Cancel;
        }
        if asked.save {
            match self.try_save(&cx) {
                Ok(Some(message)) => return EditorResult::Saved(message),
                Ok(None) => {}
                Err(e) => self.error = Some(e),
            }
        }
        EditorResult::Open
    }

    /// The log file name's variables, and the next file's name.
    fn log_help(&self, ui: &mut egui::Ui, cx: &Context, utc: bool) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new(LOG_HELP).monospace());
            let template = opt(&self.log_path).unwrap_or_else(|| {
                cx.inherited
                    .log
                    .path
                    .clone()
                    .unwrap_or(przmterm_session::DEFAULT_LOG_TEMPLATE.into())
            });
            let name = opt(&self.name).unwrap_or_else(|| "session".into());
            let host = opt(&self.host).unwrap_or_else(|| "host".into());
            let file = if utc {
                przmterm_session::expand_log_template(&template, &name, &host, &chrono::Utc::now())
            } else {
                przmterm_session::expand_log_template(
                    &template,
                    &name,
                    &host,
                    &chrono::Local::now(),
                )
            };
            let file = if file.is_absolute() {
                file
            } else {
                let dir = opt(&self.log_dir)
                    .or_else(|| cx.inherited.log.dir.clone())
                    .map(|d| przmterm_session::expand_tilde(&d))
                    .unwrap_or_else(|| cx.config_dir.join(przmterm_session::LOGS_DIR));
                dir.join(file)
            };
            ui.add_space(4.0);
            ui.label(format!("Next log file: {}", tilde(&file)));
        });
    }

    /// The pages this editor shows, in the side menu's order.
    fn pages(&self, cx: &Context) -> Vec<Page> {
        let session = self.is_session();
        let mut pages = vec![Page::General];
        let telnet_session = session && cx.protocol == Protocol::Telnet;
        let serial_session = session && cx.protocol == Protocol::Serial;
        if !telnet_session && !serial_session {
            pages.push(Page::Login);
            pages.push(Page::Ssh);
        }
        // Folders and the defaults also carry serial settings.
        if !session {
            pages.push(Page::Serial);
        }
        pages.extend([
            Page::Terminal,
            Page::Keywords,
            Page::Automation,
            Page::Logging,
            Page::Mcp,
        ]);
        pages
    }

    /// Name, folder, where it connects, and keeping the connection.
    fn connection_page(&mut self, ui: &mut egui::Ui, cx: &Context, root: &Folder, errors: &Errors) {
        let session = self.is_session();
        if self.target != Target::Global {
            section(ui, if session { "Session" } else { "Folder" }, "", |ui| {
                settings_row(ui, "Name", "", |ui| {
                    name_field(ui, &mut self.name, "", FIELD_WIDTH);
                    error_line(ui, errors.get("name"));
                });
                if let Target::Session { trail, .. } = &mut self.target {
                    let pick = &mut self.folder_pick;
                    settings_row(ui, "Folder", "Where it is in the session list", |ui| {
                        folder_picker(ui, root, trail, pick)
                    });
                }
                settings_row(
                    ui,
                    "Description",
                    "What it is, who to call: shown in the session list",
                    |ui| {
                        let field = ui.add(
                            egui::TextEdit::multiline(&mut self.description)
                                .hint_text("optional")
                                .desired_rows(2)
                                .desired_width(FIELD_WIDTH),
                        );
                        self.in_description |= field.has_focus();
                    },
                );
                if matches!(self.target, Target::Folder { .. }) {
                    settings_row(
                        ui,
                        "Color",
                        "The folder's colour in the session list",
                        |ui| {
                            if let Some(color) = crate::theme::color_swatches(
                                ui,
                                &crate::theme::LIST_COLORS,
                                self.color.as_deref(),
                            ) {
                                self.color = color;
                            }
                        },
                    );
                }
            });
        }
        section(ui, "Connection", "", |ui| {
            settings_row(ui, "Protocol", "", |ui| {
                ui.horizontal(|ui| {
                    let shown_protocol =
                        shown(self.protocol.map(|p| p.to_string()), cx.hint("protocol"));
                    crate::widgets::combo(ui, "protocol", shown_protocol, |ui| {
                        for p in [Protocol::Ssh, Protocol::Telnet, Protocol::Serial] {
                            ui.selectable_value(&mut self.protocol, Some(p), p.to_string());
                        }
                    });
                    reset(ui, &mut self.protocol, &cx.note("protocol"));
                });
            });
            if session && cx.protocol == Protocol::Serial {
                self.serial_rows(ui, cx, errors);
            } else {
                if session {
                    settings_row(ui, "Host", "Name or address of the equipment", |ui| {
                        Field::new(&mut self.host)
                            .hint("10.0.0.1 or router.example.com")
                            .mono()
                            .error(err(errors, "host"))
                            .show(ui);
                    });
                }
                let hint = cx.hint("port");
                settings_row(ui, "Port", "", |ui| {
                    Field::new(&mut self.port)
                        .hint(&hint)
                        .mono()
                        .width(PORT_WIDTH)
                        .error(err(errors, "port"))
                        .show(ui);
                });
            }
        });
        section(ui, "Keep alive", "", |ui| {
            if !(session && cx.protocol == Protocol::Serial) {
                let hint = cx.hint("keepalive");
                settings_row_help(
                    ui,
                    "Keepalive",
                    "Seconds between keepalives; 0 turns them off",
                    "SSH keepalive messages or Telnet NOPs, so firewalls and NAT \
                     do not drop an idle connection",
                    |ui| {
                        Field::new(&mut self.keepalive)
                            .hint(&hint)
                            .mono()
                            .width(PORT_WIDTH)
                            .error(err(errors, "keepalive"))
                            .show(ui);
                    },
                );
            }
            settings_row_help(
                ui,
                "Auto reconnect",
                "When the connection drops or cannot be made",
                "Not after a normal logout or a failed login",
                |ui| {
                    bool_pick(
                        ui,
                        &mut self.auto_reconnect,
                        cx.inherited.auto_reconnect.unwrap_or(false),
                        &cx.note("auto_reconnect"),
                    )
                },
            );
            settings_row_help(
                ui,
                "Anti-idle",
                "A character sent when nothing was typed for a while",
                "So the far end does not close an idle session. One character \
                 (a space, say), no Enter after it. Empty: off.",
                |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.anti_idle)
                                .char_limit(przmterm_session::ANTI_IDLE_MAX)
                                .font(egui::TextStyle::Monospace)
                                .hint_text(cx.hint("anti_idle"))
                                .desired_width(48.0),
                        )
                        .on_hover_text("One character, sent as typed");
                        ui.label("every");
                        let hint = cx.hint("anti_idle_interval");
                        Field::new(&mut self.anti_idle_interval)
                            .hint(&hint)
                            .mono()
                            .width(64.0)
                            .show(ui);
                        ui.label("seconds");
                    });
                    error_line(ui, errors.get("anti_idle_interval"));
                },
            );
        });
    }

    /// How SSH logs in: user, vault entry, key, saved password.
    fn login_page(&mut self, ui: &mut egui::Ui, cx: &Context, errors: &Errors) {
        section(ui, "Login", "", |ui| {
            // A user name for every session makes no sense globally.
            if self.target != Target::Global {
                let hint = cx.hint("username");
                settings_row(ui, "User name", "", |ui| {
                    text_field(ui, &mut self.username, &hint);
                });
            }
            self.credential_row(ui, cx);
            let hint = cx.hint("identity_file");
            settings_row(
                ui,
                "Key file",
                "An SSH private key, tried before the agent's",
                |ui| {
                    crate::widgets::path_field(
                        ui,
                        &mut self.identity_file,
                        &hint,
                        FIELD_WIDTH,
                        err(errors, "identity_file"),
                        || pick_key_file().map(|path| tilde(&path)),
                    );
                },
            );
            settings_row(
                ui,
                "Save password",
                "In the system keychain, never in a file",
                |ui| save_pick(ui, &mut self.save_password, cx.inherited.save_password),
            );
        });
        advanced(ui, "login-advanced", self.debug.is_some(), |ui| {
            settings_row(
                ui,
                "Debug login",
                "Each step of the connection and login, like ssh -v",
                |ui| {
                    bool_pick(
                        ui,
                        &mut self.debug,
                        cx.inherited.debug.unwrap_or(false),
                        &cx.note("debug"),
                    )
                },
            );
        });
    }

    /// SSH extras: jump host, tunnels, X11; old algorithms and the SCP shell.
    fn ssh_page(&mut self, ui: &mut egui::Ui, cx: &Context, errors: &Errors) {
        section(ui, "Jump host and X11", "", |ui| {
            settings_row_help(
                ui,
                "Jump host",
                "A session name or user@host:port",
                "Connect through this SSH server first (ProxyJump); its own \
                 jump host is used too",
                |ui| {
                    ui.horizontal(|ui| {
                        Field::new(&mut self.jump_host)
                            .hint(&cx.hint("jump_host"))
                            .mono()
                            .width(FIELD_WIDTH)
                            .show(ui);
                        let pick_jump =
                            crate::icons::button(ui, crate::icons::Icon::ChevronDown, false)
                                .on_hover_text("Your SSH sessions");
                        egui::Popup::menu(&pick_jump).show(|ui| {
                            crate::theme::compact_menu(ui);
                            egui::ScrollArea::vertical()
                                .max_height(240.0)
                                .show(ui, |ui| {
                                    if ui
                                        .selectable_label(self.jump_host.is_empty(), "none")
                                        .clicked()
                                    {
                                        self.jump_host.clear();
                                        ui.close();
                                    }
                                    for name in &cx.ssh_sessions {
                                        if Some(name.as_str()) == opt(&self.name).as_deref() {
                                            continue; // not through itself
                                        }
                                        if ui
                                            .selectable_label(self.jump_host == *name, name)
                                            .clicked()
                                        {
                                            self.jump_host = name.clone();
                                            ui.close();
                                        }
                                    }
                                });
                        });
                    });
                },
            );
            settings_row_help(
                ui,
                "X11 forwarding",
                "Remote graphical programs on this computer, like ssh -Y; for servers you trust",
                "Needs an X server here: XQuartz on macOS, VcXsrv or similar on Windows. \
                 Programs from the server are trusted by it: one on a compromised server \
                 could read keys typed in other X windows",
                |ui| {
                    bool_pick(
                        ui,
                        &mut self.x11_forwarding,
                        cx.inherited.x11_forwarding.unwrap_or(false),
                        &cx.note("x11_forwarding"),
                    )
                },
            );
        });
        crate::widgets::section_header(ui, "Tunnels", |ui| {
            crate::widgets::help_icon(
                ui,
                "Port forwarding, opened after login and closed with the session. \
                 Local: a port here reaches host:port through the server. Remote: a \
                 port on the server reaches host:port from here. SOCKS: a proxy here \
                 that goes out through the server.",
            );
        });
        self.tunnels_ui(ui, cx);
        error_line(ui, errors.get("forward"));
        advanced(
            ui,
            "ssh-advanced",
            self.legacy_algorithms.is_some() || !self.scp_shell.is_empty(),
            |ui| {
                settings_row_help(
                    ui,
                    "Legacy algorithms",
                    "For equipment that knows nothing newer",
                    "Also offer SHA-1 key exchange, CBC and 3DES ciphers, HMAC-SHA1 and \
                     DSA host keys. A modern server never picks them; a connection using \
                     them shows a \"legacy\" badge.",
                    |ui| {
                        bool_pick(
                            ui,
                            &mut self.legacy_algorithms,
                            cx.inherited.legacy_algorithms.unwrap_or(true),
                            &cx.note("legacy_algorithms"),
                        )
                    },
                );
                settings_row_help(
                    ui,
                    "SCP shell",
                    "Where SCP runs its commands",
                    "Default is the login shell; sudo su - or su - work as root (the \
                     password is asked when needed)",
                    |ui| {
                        ui.horizontal(|ui| {
                            Field::new(&mut self.scp_shell)
                                .hint(&cx.hint("scp_shell"))
                                .mono()
                                .width(FIELD_WIDTH)
                                .show(ui);
                            let pick_shell =
                                crate::icons::button(ui, crate::icons::Icon::ChevronDown, false)
                                    .on_hover_text("Common shells");
                            egui::Popup::menu(&pick_shell).show(|ui| {
                                crate::theme::compact_menu(ui);
                                for shell in przmterm_transport::scp::SHELLS {
                                    let current = if shell == "Default" {
                                        self.scp_shell.is_empty()
                                    } else {
                                        self.scp_shell == shell
                                    };
                                    if ui.selectable_label(current, shell).clicked() {
                                        self.scp_shell = if shell == "Default" {
                                            String::new()
                                        } else {
                                            shell.to_string()
                                        };
                                        ui.close();
                                    }
                                }
                            });
                        });
                    },
                );
            },
        );
    }

    fn triggers_ui(&mut self, ui: &mut egui::Ui, cx: &Context) {
        ui.vertical(|ui| {
            let Some(list) = &mut self.triggers else {
                // Not set here: the ones from above, if any; + copies them
                // in to change.
                let inherited = cx.inherited.triggers.clone().unwrap_or_default();
                if !inherited.is_empty() {
                    ui.weak(format!("From above: {}", cx.hint("trigger")));
                }
                if add_below(ui, "Add trigger") {
                    let mut list = inherited;
                    list.push(Trigger::default());
                    self.triggers = Some(list);
                }
                return;
            };
            let mut remove = None;
            for (i, t) in list.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut t.pattern)
                            .hint_text("--More--")
                            .font(egui::TextStyle::Monospace)
                            .desired_width(140.0),
                    );
                    crate::theme::checkbox(ui, &mut t.regex, "regex")
                        .on_hover_text("The text is a regular expression");
                    crate::icons::label(ui, crate::icons::Icon::Right, ui.visuals().text_color());
                    ui.add(
                        egui::TextEdit::singleline(&mut t.send)
                            .hint_text("\\r or text")
                            .font(egui::TextStyle::Monospace)
                            .desired_width(120.0),
                    )
                    .on_hover_text("\\r Enter, \\t Tab, \\e Esc, \\p pause 1 s");
                    crate::theme::checkbox(ui, &mut t.once, "once")
                        .on_hover_text("Only the first time per connection");
                    if crate::icons::button(ui, crate::icons::Icon::Close, false)
                        .on_hover_text("Remove")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            }
            // Under the last trigger: a new one goes there.
            let add = add_below(ui, "Add trigger");
            if let Some(i) = remove {
                list.remove(i);
            }
            if add {
                list.push(Trigger::default());
            }
            // None left: back to the ones from above.
            if list.is_empty() {
                self.triggers = None;
            }
        });
    }

    fn tunnels_ui(&mut self, ui: &mut egui::Ui, cx: &Context) {
        ui.vertical(|ui| {
            let Some(list) = &mut self.forwards else {
                // Not set here: the ones from above, if any; + copies them
                // in to change.
                let inherited = cx.inherited.forwards.clone().unwrap_or_default();
                if !inherited.is_empty() {
                    ui.weak(format!("From above: {}", cx.hint("forward")));
                }
                if add_below(ui, "Add tunnel") {
                    let mut list = inherited;
                    list.push(Forward::default());
                    self.forwards = Some(list);
                }
                return;
            };
            let mut remove = None;
            let mut changed = None;
            // Room kept at the end of each row for ×.
            let buttons = ui.spacing().interact_size.y + ui.spacing().item_spacing.x;
            let mut indent = 0.0;
            for (i, f) in list.iter_mut().enumerate() {
                let before = (f.enabled, f.kind);
                // The port is checked once typed (the field left), not at
                // each digit: "80" on the way to "8080" takes nothing.
                let mut port_typed = false;
                ui.horizontal(|ui| {
                    let start = ui.cursor().min.x;
                    crate::theme::checkbox(ui, &mut f.enabled, "")
                        .on_hover_text("On: opened when the session connects");
                    indent = ui.cursor().min.x - start;
                    crate::theme::combo(("tunnel-kind", i))
                        .width(90.0)
                        .selected_text(match f.kind {
                            ForwardKind::Local => "local",
                            ForwardKind::Remote => "remote",
                            ForwardKind::Dynamic => "SOCKS",
                        })
                        .show_ui(ui, |ui| {
                            for k in ForwardKind::ALL {
                                ui.selectable_value(&mut f.kind, k, k.label());
                            }
                        });
                    port_typed = ui
                        .add(
                            egui::TextEdit::singleline(&mut f.listen)
                                .hint_text(match f.kind {
                                    ForwardKind::Remote => "server port",
                                    _ => "local port",
                                })
                                .font(egui::TextStyle::Monospace)
                                .desired_width(90.0),
                        )
                        .lost_focus();
                    if f.kind == ForwardKind::Dynamic {
                        ui.weak("SOCKS proxy");
                        // × at the end of the row, as on the others.
                        ui.add_space(
                            (ui.available_width() - buttons + ui.spacing().item_spacing.x).max(0.0),
                        );
                    } else {
                        crate::icons::label(
                            ui,
                            crate::icons::Icon::Right,
                            ui.visuals().text_color(),
                        );
                        // The rest of the row: an address shows whole.
                        let width = (ui.available_width() - buttons).max(110.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut f.target)
                                .hint_text("host:port")
                                .font(egui::TextStyle::Monospace)
                                .desired_width(width),
                        );
                    }
                    if crate::icons::button(ui, crate::icons::Icon::Close, false)
                        .on_hover_text("Remove")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
                // Under it, what it is for.
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    let width = (ui.available_width() - buttons).max(110.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut f.description)
                            .hint_text("description")
                            .desired_width(width),
                    );
                });
                ui.add_space(4.0);
                if (f.enabled, f.kind) != before || port_typed {
                    changed = Some(i);
                }
            }
            // The one just switched on or changed keeps its port; others
            // that take it are switched off.
            if let Some(i) = changed.filter(|&i| list[i].enabled) {
                let off = przmterm_core::forward::clashes(list, i);
                for &j in &off {
                    list[j].enabled = false;
                }
                if let (Some(&j), Some((_, port))) = (off.first(), list[i].port()) {
                    self.tunnel_note = Some(format!(
                        "Tunnel {} switched off: port {port} is tunnel {}'s",
                        j + 1,
                        i + 1
                    ));
                }
            }
            if let Some(note) = &self.tunnel_note {
                ui.colored_label(ui.visuals().warn_fg_color, note);
            }
            // Under the last tunnel: a new one goes there.
            let add = add_below(ui, "Add tunnel");
            if let Some(i) = remove {
                list.remove(i);
                self.tunnel_note = None;
            }
            if add {
                list.push(Forward::default());
            }
            // None left: back to the ones from above.
            if list.is_empty() {
                self.forwards = None;
            }
        });
    }

    /// Port and line settings for serial consoles.
    fn serial_rows(&mut self, ui: &mut egui::Ui, cx: &Context, errors: &Errors) {
        if self.is_session() {
            settings_row(ui, "Serial port", "", |ui| {
                ui.horizontal(|ui| {
                    Field::new(&mut self.serial_port)
                        .hint(&cx.hint("serial_port"))
                        .mono()
                        .width(200.0)
                        .show(ui);
                    crate::theme::menu_button(
                        ui,
                        ("Ports", crate::icons::rich(crate::icons::Icon::ChevronDown)),
                        |ui| {
                            crate::theme::compact_menu(ui);
                            let ports = self.ports.get_or_insert_with(available_ports);
                            if ports.is_empty() {
                                ui.weak("No serial ports found.");
                            }
                            for p in ports.iter() {
                                let text = if p.description.is_empty() {
                                    p.name.clone()
                                } else {
                                    format!("{}  —  {}", p.name, p.description)
                                };
                                if ui
                                    .selectable_label(self.serial_port == p.name, text)
                                    .clicked()
                                {
                                    self.serial_port = p.name.clone();
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui
                                .button((crate::icons::rich(crate::icons::Icon::Reload), "Refresh"))
                                .clicked()
                            {
                                self.ports = None;
                            }
                        },
                    );
                });
                error_line(ui, errors.get("serial_port"));
            });
        }
        settings_row(ui, "Baud rate", "", |ui| {
            ui.horizontal(|ui| {
                Field::new(&mut self.baud_rate)
                    .hint(&cx.hint("baud_rate"))
                    .mono()
                    .width(200.0)
                    .show(ui);
                crate::theme::menu_button(
                    ui,
                    ("Rates", crate::icons::rich(crate::icons::Icon::ChevronDown)),
                    |ui| {
                        crate::theme::compact_menu(ui);
                        for rate in COMMON_BAUD_RATES {
                            let rate = rate.to_string();
                            if ui.selectable_label(self.baud_rate == rate, &rate).clicked() {
                                self.baud_rate = rate;
                                ui.close();
                            }
                        }
                    },
                );
            });
            error_line(ui, errors.get("baud_rate"));
        });
        settings_row(ui, "Data bits", "", |ui| {
            choice_pick(
                ui,
                &mut self.data_bits,
                cx.inherited.data_bits.unwrap_or(DEFAULT_DATA_BITS),
                &[(5, "5"), (6, "6"), (7, "7"), (8, "8")],
                &cx.note("data_bits"),
            )
        });
        settings_row(ui, "Parity", "", |ui| {
            choice_pick(
                ui,
                &mut self.parity,
                cx.inherited.parity.unwrap_or_default(),
                &Parity::ALL.map(|p| (p, p.name())),
                &cx.note("parity"),
            )
        });
        settings_row(ui, "Stop bits", "", |ui| {
            choice_pick(
                ui,
                &mut self.stop_bits,
                cx.inherited.stop_bits.unwrap_or(DEFAULT_STOP_BITS),
                &[(1, "1"), (2, "2")],
                &cx.note("stop_bits"),
            )
        });
        settings_row(ui, "Flow control", "", |ui| {
            choice_pick(
                ui,
                &mut self.flow_control,
                cx.inherited.flow_control.unwrap_or_default(),
                &FlowControl::ALL.map(|f| (f, f.label())),
                &cx.note("flow_control"),
            )
        });
    }

    /// The vault entry picker.
    fn credential_row(&mut self, ui: &mut egui::Ui, cx: &Context) {
        settings_row_help(
            ui,
            "Vault entry",
            "User name, password and key passphrase from the vault",
            "Log in with an entry of the password vault; its user name replaces the \
             one above",
            |ui| {
                ui.horizontal(|ui| {
                    let shown_name = self.credential.as_ref().map(|c| {
                        if c.is_empty() {
                            "none".to_string()
                        } else {
                            c.clone()
                        }
                    });
                    crate::theme::combo("credential")
                        .width(FIELD_WIDTH - 76.0)
                        .selected_text(shown(shown_name, cx.hint("credential")))
                        .show_ui(ui, |ui| {
                            // "" turns off an entry inherited from above.
                            ui.selectable_value(&mut self.credential, Some(String::new()), "none");
                            match &self.vault_names {
                                Some(names) => {
                                    for name in names {
                                        ui.selectable_value(
                                            &mut self.credential,
                                            Some(name.clone()),
                                            name,
                                        );
                                    }
                                }
                                None => {
                                    // Locked: the names the sessions use, and
                                    // the one set here, so a chosen entry is
                                    // never missing from the list.
                                    let mut names =
                                        self.known_vault_names.clone().unwrap_or_default();
                                    if let Some(current) =
                                        self.credential.clone().filter(|c| !c.is_empty())
                                        && !names.contains(&current)
                                    {
                                        names.push(current);
                                    }
                                    for name in &names {
                                        ui.selectable_value(
                                            &mut self.credential,
                                            Some(name.clone()),
                                            name,
                                        );
                                    }
                                    ui.separator();
                                    if ui.button("Unlock to see every entry").clicked() {
                                        self.unlock_request = true;
                                        ui.close();
                                    }
                                }
                            }
                        });
                    let label = if self.vault_names.is_some() {
                        "Vault…"
                    } else {
                        "Unlock…"
                    };
                    if crate::widgets::secondary_button(ui, label)
                        .on_hover_text("Open the password vault")
                        .clicked()
                    {
                        self.vault_request = true;
                    }
                    reset(ui, &mut self.credential, &cx.note("credential"));
                });
            },
        );
    }

    /// The command after login, the logon script and the triggers.
    fn automation_page(&mut self, ui: &mut egui::Ui, cx: &Context, errors: &Errors) {
        section(ui, "Command after login", "", |ui| {
            settings_row_help(
                ui,
                "Command",
                "Typed at the first prompt (SSH)",
                "Typed with Enter once the login is over and the prompt is up, each \
                 time the session connects: sudo -i, tmux attach… The shell stays \
                 open. Saved as plain text: keep passwords out of it.",
                |ui| {
                    Field::new(&mut self.login_command)
                        .hint(&cx.hint("login_command"))
                        .mono()
                        .width(FIELD_WIDTH)
                        .show(ui);
                },
            );
        });
        section(ui, "Logon script", "", |ui| {
            let hint = cx.hint("logon_script");
            settings_row_help(
                ui,
                "Script",
                "Run each time the session connects",
                "A Rhai script in the scripts folder (or a full path), e.g. to answer \
                 the login prompts",
                |ui| {
                    crate::widgets::path_field(
                        ui,
                        &mut self.logon_script,
                        &hint,
                        FIELD_WIDTH,
                        None,
                        || crate::buttonbar::pick_script(Some(cx.config_dir.as_path())),
                    );
                },
            );
        });
        crate::widgets::section_header(ui, "Triggers", |ui| {
            crate::widgets::help_icon(
                ui,
                "When a text shows up in the output, type an answer: --More-- → space, \
                 [confirm] → \\r (Enter), a device's prompt → a command. In the answer \
                 \\r is Enter, \\t Tab, \\e Esc and \\p a pause of 1 s. Once: only the \
                 first time per connection. Saved as plain text: keep passwords in the \
                 keychain, not here.",
            );
        });
        self.triggers_ui(ui, cx);
        error_line(ui, errors.get("trigger"));
    }

    /// AI access: the level, and the commands never sent.
    fn mcp_page(&mut self, ui: &mut egui::Ui, cx: &Context, errors: &Errors) {
        section(ui, "Access", "", |ui| {
            settings_row_help(
                ui,
                "Access",
                "What an assistant connected with przm mcp may do",
                "None: it does not see the session. Read: open it and read the \
                 screen. Full: also send commands and run scripts, except lines that \
                 match the blocked list.",
                |ui| {
                    choice_pick(
                        ui,
                        &mut self.mcp_access,
                        cx.inherited.mcp.access.unwrap_or_default(),
                        &[
                            (McpAccess::None, "none"),
                            (McpAccess::Read, "read"),
                            (McpAccess::Full, "full"),
                        ],
                        &cx.note("mcp.access"),
                    )
                },
            );
        });
        section(
            ui,
            "Blocked commands",
            "Regular expressions, one per line, case ignored; empty uses the list in grey",
            |ui| {
                let hint = match &cx.inherited.mcp.block {
                    Some(list) if list.is_empty() => "nothing".to_string(),
                    Some(list) => list.join("\n"),
                    None => przmterm_session::DEFAULT_MCP_BLOCK.join("\n"),
                };
                let field = ui.add(
                    egui::TextEdit::multiline(&mut self.mcp_block)
                        .hint_text(hint)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
                self.in_description |= field.has_focus();
                error_line(ui, errors.get("mcp.block"));
            },
        );
    }

    /// Emulation, history, font, colours and cursor.
    fn terminal_page(&mut self, ui: &mut egui::Ui, cx: &Context, errors: &Errors) {
        section(ui, "Emulation", "", |ui| {
            settings_row(
                ui,
                "Terminal type",
                "What the far end is told (TERM)",
                |ui| {
                    ui.horizontal(|ui| {
                        let selected = shown(self.term_type.clone(), cx.hint("terminal.term_type"));
                        crate::widgets::combo(ui, "term-type", selected, |ui| {
                            for t in TERM_TYPES {
                                ui.selectable_value(&mut self.term_type, Some(t.to_string()), t);
                            }
                            if let Some(custom) = self.term_type.clone()
                                && !TERM_TYPES.contains(&custom.as_str())
                            {
                                ui.selectable_value(
                                    &mut self.term_type,
                                    Some(custom.clone()),
                                    custom,
                                );
                            }
                        });
                        reset(ui, &mut self.term_type, &cx.note("terminal.term_type"));
                    });
                },
            );
            settings_row_help(
                ui,
                "Backspace sends",
                "",
                "^H, as SecureCRT sends, erases in shells and on Huawei and Nokia \
                 equipment. ^? (what Linux terminals send) is for the rare program \
                 that erases only with it",
                |ui| {
                    ui.horizontal(|ui| {
                        let effective = self
                            .backspace
                            .unwrap_or(cx.inherited.terminal.backspace.unwrap_or_default());
                        let options = [Backspace::Backspace, Backspace::Delete];
                        let labels = options.map(|b| b.label());
                        let chosen = options.iter().position(|b| *b == effective);
                        if let Some(i) = crate::widgets::segmented_index(ui, chosen, &labels) {
                            self.backspace = Some(options[i]);
                        }
                        reset(ui, &mut self.backspace, &cx.note("terminal.backspace"));
                    });
                },
            );
            let hint = cx.hint("terminal.scrollback");
            let most = przmterm_session::MAX_SCROLLBACK;
            settings_row(
                ui,
                "Scrollback",
                &format!("Lines of history kept, up to {most}"),
                |ui| {
                    let field = Field::new(&mut self.scrollback)
                        .hint(&hint)
                        .mono()
                        .width(PORT_WIDTH)
                        .error(err(errors, "terminal.scrollback"))
                        .show(ui);
                    // More than the most becomes the most, once the field is left.
                    if !field.has_focus()
                        && self
                            .scrollback
                            .trim()
                            .parse::<usize>()
                            .is_ok_and(|n| n > most)
                    {
                        self.scrollback = most.to_string();
                    }
                },
            );
        });
        section(ui, "Font", "", |ui| {
            settings_row(ui, "Family", "Built in, or one installed here", |ui| {
                ui.horizontal(|ui| {
                    let shown_name = self.font.as_ref().map(|f| {
                        if f.is_empty() {
                            crate::fonts::BUILT_IN.to_string()
                        } else {
                            f.clone()
                        }
                    });
                    crate::theme::combo("terminal-font")
                        .width(FIELD_WIDTH)
                        .height(320.0)
                        .selected_text(shown(shown_name, cx.hint("terminal.font")))
                        .show_ui(ui, |ui| {
                            let current = match self.font.as_deref() {
                                Some("") | None => None,
                                Some(f) => Some(f),
                            };
                            match crate::fonts::font_menu(ui, self.font_families.as_ref(), current)
                            {
                                Some(crate::fonts::FontChoice::BuiltIn) => {
                                    self.font = Some(String::new())
                                }
                                Some(crate::fonts::FontChoice::Family(f)) => self.font = Some(f),
                                None => {}
                            }
                        });
                    reset(ui, &mut self.font, &cx.note("terminal.font"));
                });
            });
            let hint = cx.hint("terminal.font_size");
            settings_row(ui, "Size", "Points", |ui| {
                Field::new(&mut self.font_size)
                    .hint(&hint)
                    .mono()
                    .width(PORT_WIDTH)
                    .error(err(errors, "terminal.font_size"))
                    .show(ui);
            });
        });
        section(ui, "Colors", "", |ui| self.color_rows(ui, cx));
        section(ui, "Cursor", "", |ui| self.cursor_rows(ui, cx));
    }

    /// The keyword set used, and the sets themselves.
    fn keywords_page(&mut self, ui: &mut egui::Ui, cx: &Context) {
        // A set named here that is gone (deleted before it was taken out of
        // the sessions, or not copied to this computer).
        let missing = self
            .keywords
            .clone()
            .filter(|k| !k.is_empty() && !cx.keyword_sets.contains(k));
        section(ui, "Highlighting", "", |ui| {
            settings_row(ui, "Keyword set", "", |ui| {
                ui.horizontal(|ui| {
                    let shown_name: Option<egui::WidgetText> = match (&self.keywords, &missing) {
                        (_, Some(gone)) => Some(
                            egui::RichText::new(format!("{gone} (not found)"))
                                .color(ui.visuals().warn_fg_color)
                                .into(),
                        ),
                        (Some(k), None) if k.is_empty() => Some("none".into()),
                        (Some(k), None) => Some(k.clone().into()),
                        (None, None) => None,
                    };
                    let selected = shown_name
                        .unwrap_or_else(|| egui::RichText::new(cx.hint("keywords")).weak().into());
                    crate::widgets::combo(ui, "keywords", selected, |ui| {
                        // "" turns off a set inherited from above.
                        ui.selectable_value(&mut self.keywords, Some(String::new()), "none");
                        for name in &cx.keyword_sets {
                            ui.selectable_value(&mut self.keywords, Some(name.clone()), name);
                        }
                    });
                    reset(ui, &mut self.keywords, &cx.note("keywords"));
                });
                if let Some(gone) = &missing {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("There is no set {gone} any more: choose another, or none."),
                    );
                }
            });
        });
        crate::widgets::section_header(ui, "Keyword sets", |_| {});
        let select = self
            .keywords
            .clone()
            .or_else(|| cx.inherited.keywords.clone())
            .filter(|k| !k.is_empty());
        self.keyword_ed
            .get_or_insert_with(|| {
                crate::keywords::KeywordEditor::new(&cx.config_dir, select.as_deref())
            })
            .ui(ui);
        self.absorb_keyword_changes();
    }

    /// The terminal's background and text colours, with a sample.
    fn color_rows(&mut self, ui: &mut egui::Ui, cx: &Context) {
        // The colour in effect: set here, else inherited, else default.
        let effective = |own: &Option<String>, inherited: &Option<String>, default: [u8; 3]| {
            own.clone()
                .or_else(|| inherited.clone())
                .and_then(|c| przmterm_session::parse_color(&c))
                .unwrap_or(default)
        };
        let mut bg = effective(
            &self.background,
            &cx.inherited.terminal.background,
            przmterm_session::DEFAULT_BACKGROUND,
        );
        let mut fg = effective(
            &self.foreground,
            &cx.inherited.terminal.foreground,
            przmterm_session::DEFAULT_FOREGROUND,
        );
        settings_row(ui, "Background", "", |ui| {
            ui.horizontal(|ui| {
                if crate::colorpick::button(ui, &mut bg).changed() {
                    self.background = Some(przmterm_session::color_text(bg));
                }
                reset(ui, &mut self.background, &cx.note("terminal.background"));
            });
        });
        settings_row(ui, "Text", "", |ui| {
            ui.horizontal(|ui| {
                if crate::colorpick::button(ui, &mut fg).changed() {
                    self.foreground = Some(przmterm_session::color_text(fg));
                }
                reset(ui, &mut self.foreground, &cx.note("terminal.foreground"));
            });
        });
        settings_row(ui, "Sample", "", |ui| color_sample(ui, bg, fg));
    }

    /// The cursor's shape, colour and blinking.
    fn cursor_rows(&mut self, ui: &mut egui::Ui, cx: &Context) {
        settings_row(ui, "Shape", "", |ui| {
            ui.horizontal(|ui| {
                let effective = self
                    .cursor
                    .unwrap_or(cx.inherited.terminal.cursor.unwrap_or_default());
                let shapes = przmterm_session::CursorShape::ALL;
                let labels = shapes.map(crate::cursor_label);
                let chosen = shapes.iter().position(|s| *s == effective);
                if let Some(i) = crate::widgets::segmented_index(ui, chosen, &labels) {
                    self.cursor = Some(shapes[i]);
                }
                reset(ui, &mut self.cursor, &cx.note("terminal.cursor"));
            });
        });
        settings_row(ui, "Color", "", |ui| {
            ui.horizontal(|ui| {
                // The colour in effect: set here, else inherited, else default.
                let effective = self
                    .cursor_color
                    .clone()
                    .or_else(|| cx.inherited.terminal.cursor_color.clone())
                    .and_then(|c| przmterm_session::parse_color(&c));
                let mut color = effective.unwrap_or(default_cursor());
                if crate::colorpick::button(ui, &mut color).changed() {
                    self.cursor_color = Some(przmterm_session::color_text(color));
                }
                reset(
                    ui,
                    &mut self.cursor_color,
                    &cx.note("terminal.cursor_color"),
                );
            });
        });
        settings_row(ui, "Blinking", "", |ui| {
            bool_pick(
                ui,
                &mut self.cursor_blink,
                cx.inherited.terminal.cursor_blink.unwrap_or(false),
                &cx.note("terminal.cursor_blink"),
            )
        });
    }

    /// Logging to a file, and the time at the start of each line.
    fn logging_page(&mut self, ui: &mut egui::Ui, cx: &Context, errors: &Errors) {
        let utc = self
            .log_utc
            .unwrap_or(cx.inherited.log.utc.unwrap_or(false));
        let now = std::time::SystemTime::now();
        section(ui, "Session log", "", |ui| {
            let row = settings_row(
                ui,
                "Log to file",
                "A plain-text copy of the output, without colours",
                |ui| {
                    bool_pick(
                        ui,
                        &mut self.log,
                        cx.inherited.log.enabled.unwrap_or(true),
                        &cx.note("log.enabled"),
                    )
                },
            );
            if std::mem::take(&mut self.scroll_to_log) {
                row.scroll_to_me(Some(egui::Align::Center));
            }
            let hint = cx.hint("log.dir");
            settings_row(
                ui,
                "Folder",
                "For file names that are not a full path",
                |ui| {
                    crate::widgets::path_field(
                        ui,
                        &mut self.log_dir,
                        &hint,
                        FIELD_WIDTH,
                        None,
                        || {
                            rfd::FileDialog::new()
                                .set_title("Folder for log files")
                                .pick_folder()
                                .map(|dir| tilde(&dir))
                        },
                    );
                },
            );
            let name = opt(&self.name).unwrap_or_else(|| "session".into());
            let host = opt(&self.host).unwrap_or_else(|| "host".into());
            let file_name = |template: &str| {
                let path = if utc {
                    przmterm_session::expand_log_template(
                        template,
                        &name,
                        &host,
                        &chrono::Utc::now(),
                    )
                } else {
                    przmterm_session::expand_log_template(
                        template,
                        &name,
                        &host,
                        &chrono::Local::now(),
                    )
                };
                path.display().to_string()
            };
            let inherited = cx.hint("log.path");
            settings_row_help(
                ui,
                "File name",
                "What a new log file is called",
                "Pick one, or Custom to write your own with the variables \
                     listed by the (?) beside it.",
                |ui| {
                    template_pick(
                        ui,
                        TemplatePick {
                            id: "log-file-name",
                            value: &mut self.log_path,
                            custom: &mut self.log_path_custom,
                            presets: &LOG_FILE_TEMPLATES,
                            inherited: &inherited,
                            note: &cx.note("log.path"),
                            error: None,
                            help: &mut self.show_log_help,
                        },
                        &file_name,
                    );
                },
            );
        });
        // Right under the file name it explains.
        if self.show_log_help {
            self.log_help(ui, cx, utc);
        }
        section(
            ui,
            "Timestamps",
            "The time each line arrived, at its start",
            |ui| {
                let on = self
                    .log_timestamp
                    .unwrap_or(cx.inherited.log.timestamp.unwrap_or(false));
                settings_row(
                    ui,
                    "Timestamp each line",
                    "Empty lines too; not the log's start and end lines",
                    |ui| {
                        bool_pick(ui, &mut self.log_timestamp, on, &cx.note("log.timestamp"));
                    },
                );
                let inherited = cx.hint("log.timestamp_format");
                let error = errors.get("log.timestamp_format").map(String::as_str);
                let stamp = |format: &str| {
                    przmterm_term::log::Stamp::new(format, utc)
                        .map(|s| s.format(now))
                        .unwrap_or_else(|_| format.to_string())
                };
                ui.add_enabled_ui(on, |ui| {
                    settings_row(ui, "Format", "", |ui| {
                        template_pick(
                            ui,
                            TemplatePick {
                                id: "log-stamp",
                                value: &mut self.log_stamp_format,
                                custom: &mut self.log_stamp_custom,
                                presets: &LOG_STAMPS,
                                inherited: &inherited,
                                note: &cx.note("log.timestamp_format"),
                                error,
                                help: &mut self.show_stamp_help,
                            },
                            &stamp,
                        );
                    });
                });
                if on && self.show_stamp_help {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.label(egui::RichText::new(STAMP_HELP).monospace());
                    });
                }
                settings_row(
                    ui,
                    "Time zone",
                    "For the timestamps and the date in the file name",
                    |ui| {
                        choice_pick(
                            ui,
                            &mut self.log_utc,
                            cx.inherited.log.utc.unwrap_or(false),
                            &[(false, "Local"), (true, "UTC")],
                            &cx.note("log.utc"),
                        );
                    },
                );
                if on {
                    let format = opt(&self.log_stamp_format).unwrap_or(inherited);
                    let sample = match przmterm_term::log::Stamp::new(&format, utc) {
                        Ok(s) => format!("{} router# show clock", s.format(now)),
                        Err(_) => "router# show clock".into(),
                    };
                    settings_row(ui, "Preview", "A line of the log", |ui| {
                        log_sample(ui, &sample);
                    });
                }
            },
        );
    }
}

/// What a file name or timestamp row edits: a value set here (empty: the
/// inherited one), picked from `presets` or written in its own field.
struct TemplatePick<'a> {
    id: &'static str,
    value: &'a mut String,
    /// The own field is shown.
    custom: &'a mut bool,
    presets: &'a [&'static str],
    /// The inherited value, shown in grey while none is set here.
    inherited: &'a str,
    note: &'a str,
    error: Option<&'a str>,
    /// The codes are listed (the (?) beside the field toggles it).
    help: &'a mut bool,
}

/// A list of `presets`, each shown as what it gives (`show`), and
/// *Custom*, which opens a field to write one; ↺ when a value is set here.
fn template_pick(ui: &mut egui::Ui, pick: TemplatePick, show: &dyn Fn(&str) -> String) {
    let TemplatePick {
        id,
        value,
        custom,
        presets,
        inherited,
        note,
        error,
        help,
    } = pick;
    let mono = |text: String| egui::RichText::new(text).monospace();
    let effective = if value.trim().is_empty() {
        inherited.to_string()
    } else {
        value.clone()
    };
    let listed = presets.contains(&effective.as_str());
    let custom_shown = *custom || !listed;
    ui.horizontal(|ui| {
        let selected: egui::WidgetText = match (custom_shown, value.trim().is_empty()) {
            (true, _) => "Custom".into(),
            (false, true) => mono(show(&effective)).weak().into(),
            (false, false) => mono(show(&effective)).into(),
        };
        let picked = crate::widgets::combo(ui, id, selected, |ui| {
            for preset in presets {
                if ui
                    .selectable_label(!custom_shown && effective == *preset, mono(show(preset)))
                    .on_hover_text(*preset)
                    .clicked()
                {
                    *value = preset.to_string();
                    *custom = false;
                }
            }
            ui.separator();
            if ui.selectable_label(custom_shown, "Custom").clicked() {
                *custom = true;
                // Start from what is used now, to change it.
                if value.trim().is_empty() {
                    *value = effective.clone();
                }
            }
        });
        // The whole name, which the list may cut short.
        if !custom_shown {
            picked.response.on_hover_text(show(&effective));
        }
        if !value.is_empty()
            && crate::icons::button(ui, crate::icons::Icon::Reset, false)
                .on_hover_text(format!("Use the inherited value: {note}"))
                .clicked()
        {
            value.clear();
            *custom = false;
        }
    });
    if custom_shown {
        ui.horizontal(|ui| {
            Field::new(value)
                .hint(inherited)
                .mono()
                .width(FIELD_WIDTH)
                .error(error)
                .show(ui);
            if crate::widgets::help_icon(ui, "The codes, with examples")
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *help = !*help;
            }
        });
        if error.is_none() {
            ui.label(
                egui::RichText::new(show(&effective))
                    .monospace()
                    .font(crate::theme::caption_font())
                    .color(crate::theme::p().text_secondary),
            );
        }
    }
}

/// A line of log text, in a box as wide as a field.
fn log_sample(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(crate::theme::p().bg_input)
        .stroke(egui::Stroke::new(1.0, crate::theme::p().border_subtle))
        .corner_radius(crate::theme::RADIUS_CONTROL)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(CONTROL_COLUMN - 16.0);
            ui.add(egui::Label::new(egui::RichText::new(text).monospace()).wrap());
        });
}

/// The session defaults' pages inside the Settings window: what is
/// inherited, worked out once a frame, and the editor's pages drawn and
/// saved through it.
pub struct EditorPages {
    cx: Context,
}

impl EditorPages {
    pub fn new(editor: &mut Editor, config_dir: &Path, root: &Folder) -> Self {
        let cx = editor.context(config_dir, root);
        if !editor.pages(&cx).contains(&editor.page) {
            editor.page = Page::General;
        }
        Self { cx }
    }

    pub fn errors(&self, editor: &Editor) -> Errors {
        editor.errors(&self.cx)
    }

    /// The side menu's pages: label, and whether a field on it needs fixing.
    pub fn nav_items(&self, editor: &Editor, errors: &Errors) -> Vec<(&'static str, bool)> {
        editor
            .nav_items(&self.cx, errors)
            .into_iter()
            .map(|(page, error)| (page.label(), error))
            .collect()
    }

    /// The page shown, as its place in [`EditorPages::nav_items`].
    pub fn page_index(&self, editor: &Editor) -> usize {
        editor
            .pages(&self.cx)
            .iter()
            .position(|p| *p == editor.page)
            .unwrap_or(0)
    }

    pub fn set_page(&self, editor: &mut Editor, index: usize) {
        if let Some(page) = editor.pages(&self.cx).get(index) {
            editor.page = *page;
        }
    }

    /// The place of the Terminal page.
    pub fn terminal_index(&self, editor: &Editor) -> Option<usize> {
        editor
            .pages(&self.cx)
            .iter()
            .position(|p| *p == Page::Terminal)
    }

    pub fn can_restore(&self, editor: &Editor) -> bool {
        editor.can_restore(&self.cx)
    }

    pub fn restore_page(&self, editor: &mut Editor) {
        editor.restore_page(&self.cx);
    }

    pub fn page_ui(&self, editor: &mut Editor, ui: &mut egui::Ui, root: &Folder, errors: &Errors) {
        editor.page_ui(ui, &self.cx, root, errors);
    }

    /// See [`Editor::try_save`].
    pub fn try_save(&self, editor: &mut Editor) -> Result<Option<String>, String> {
        editor.try_save(&self.cx)
    }
}

impl Editor {
    /// The answer to the question of which sessions take a change to the
    /// global defaults, once given (see [`Editor::scope_question`]).
    pub fn scope_answer(
        &mut self,
        ctx: &egui::Context,
        config_dir: &Path,
    ) -> Option<Result<String, String>> {
        self.scope_question(ctx, config_dir)
    }

    /// That question is up.
    pub fn asking_scope(&self) -> bool {
        self.confirm.is_some()
    }

    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }

    /// Something differs from what is saved.
    pub fn is_dirty(&self) -> bool {
        self.dirty()
    }

    /// Enter saves: no multi-line field or keyword pop-up has it.
    pub fn enter_saves(&self) -> bool {
        !self.in_description && !self.keyword_popup()
    }

    /// A keyword set's popup (rename, delete) is open over the window.
    pub fn keyword_popup(&self) -> bool {
        self.keyword_ed.as_ref().is_some_and(|k| k.modal_open())
    }
}

/// What kind of settings an editor has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Session,
    Folder,
    Global,
}

/// The values that cannot be saved, by key, with what is wrong.
pub type Errors = std::collections::BTreeMap<&'static str, String>;

/// The error of `key`, if any.
fn err<'a>(errors: &'a Errors, key: &str) -> Option<&'a str> {
    errors.get(key).map(String::as_str)
}

/// An error under a control that is not a [`Field`].
fn error_line(ui: &mut egui::Ui, error: Option<&String>) {
    if let Some(error) = error {
        ui.label(
            egui::RichText::new(error)
                .font(crate::theme::caption_font())
                .color(crate::theme::p().danger_text),
        );
    }
}

/// A short field: a port, a number of seconds or points.
const PORT_WIDTH: f32 = 96.0;

/// Options most never change, folded under *Advanced* (open when one is
/// set here).
fn advanced(ui: &mut egui::Ui, id: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(crate::theme::SPACE_12);
    egui::CollapsingHeader::new(
        egui::RichText::new("Advanced")
            .font(crate::theme::section_font())
            .color(crate::theme::p().text_primary),
    )
    .id_salt(id)
    .icon(crate::icons::toggle_arrow)
    .default_open(open)
    .show_unindented(ui, add);
}

/// A text field for a session or folder name. Characters a file name cannot
/// have (`/ \ : * ? " < > |`) are dropped as they are typed, with a note.
/// A field for a session, folder or set name, `width` wide
/// (`f32::INFINITY`: to the edge).
pub fn name_field(ui: &mut egui::Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let id = ui.make_persistent_id(("name-field-dropped", hint));
    let response = ui
        .add(
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(width),
        )
        .on_hover_text("Not allowed: / \\ : * ? \" < > |");
    if response.changed() && przmterm_session::strip_forbidden(value) {
        ui.data_mut(|d| d.insert_temp(id, std::time::Instant::now()));
    }
    let recent = ui
        .data(|d| d.get_temp::<std::time::Instant>(id))
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(4));
    if recent {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "/ \\ : * ? \" < > | cannot be used in names",
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
    response
}

/// One button per option with the effective value selected, plus ↺ when
/// the value is set here.
fn choice_pick<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    value: &mut Option<T>,
    inherited: T,
    options: &[(T, &str)],
    hint: &str,
) {
    ui.horizontal(|ui| {
        let effective = value.unwrap_or(inherited);
        let labels: Vec<&str> = options.iter().map(|o| o.1).collect();
        let chosen = options.iter().position(|o| o.0 == effective);
        if let Some(i) = crate::widgets::segmented_index(ui, chosen, &labels) {
            *value = Some(options[i].0);
        }
        reset(ui, value, hint);
    });
}

fn pick_key_file() -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title("Choose an SSH private key");
    if let Some(ssh) = dirs::home_dir()
        .map(|h| h.join(".ssh"))
        .filter(|d| d.is_dir())
    {
        dialog = dialog.set_directory(ssh);
    }
    // Picking `key.pub` means the private key next to it.
    dialog
        .pick_file()
        .map(|path| przmterm_transport::ssh::private_key_for(&path).unwrap_or(path))
}

/// A compact folder chooser: a button showing the path, opening a scrollable tree.
/// The folder list of the session form: its search, and a folder being
/// made (`new_name`), and those made, which exist only in the form until
/// the session is saved into one of them.
#[derive(Default)]
struct FolderPick {
    filter: String,
    new_name: Option<String>,
    made: Vec<Vec<String>>,
    error: Option<String>,
    /// Focus the new name.
    focus: bool,
    /// The list showed last time: when not, it just opened.
    open: bool,
}

/// The session's folder: a list with every folder, a search, and New
/// folder (made when the session is saved).
fn folder_picker(ui: &mut egui::Ui, root: &Folder, trail: &mut Vec<String>, pick: &mut FolderPick) {
    // Every folder, by path, with its depth and colour; then those made here.
    let mut all: Vec<(Vec<String>, Option<egui::Color32>, bool)> = Vec::new();
    fn walk(f: &Folder, out: &mut Vec<(Vec<String>, Option<egui::Color32>, bool)>) {
        for sub in &f.folders {
            out.push((
                sub.trail.clone(),
                crate::theme::folder_color(sub.own.color.as_deref()),
                false,
            ));
            walk(sub, out);
        }
    }
    walk(root, &mut all);
    pick.made.retain(|m| root.find(m).is_none());
    for made in &pick.made {
        if !all.iter().any(|(t, ..)| t == made) {
            // Right after its parent (and the parent's other folders).
            let at = all
                .iter()
                .rposition(|(t, ..)| {
                    t.starts_with(&made[..made.len() - 1]) && !made[..made.len() - 1].is_empty()
                })
                .map_or(all.len(), |i| i + 1);
            all.insert(at, (made.clone(), None, true));
        }
    }
    let shown = |t: &[String]| {
        if t.is_empty() {
            "Top level".to_string()
        } else {
            t.join(" › ")
        }
    };
    let new_here = !trail.is_empty() && root.find(trail).is_none();
    crate::theme::sunken_combos(ui);
    let mut showing = false;
    crate::theme::combo("session-folder")
        .width(crate::theme::combo_width(ui))
        .height(400.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .selected_text(shown(trail))
        .show_ui(ui, |ui| {
            ui.set_min_width(crate::theme::combo_width(ui));
            showing = true;
            let opened = !std::mem::replace(&mut pick.open, true);
            if opened {
                // A fresh start each time the list opens.
                pick.filter.clear();
                pick.new_name = None;
                pick.error = None;
            }
            let naming = pick.new_name.is_some();
            let search = ui.add_enabled(
                !naming,
                egui::TextEdit::singleline(&mut pick.filter)
                    .hint_text("Search folders")
                    .desired_width(f32::INFINITY),
            );
            if opened {
                search.request_focus();
            }
            ui.add_space(2.0);
            let wanted = pick.filter.trim().to_lowercase();
            let filtering = !wanted.is_empty();
            let matches = |t: &[String]| t.join("/").to_lowercase().contains(&wanted);
            // Enter in the search takes the first folder found.
            if filtering
                && search.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some((t, ..)) = all.iter().find(|(t, ..)| matches(t))
            {
                *trail = t.clone();
                ui.close();
            }
            // One height whatever shows (every folder, those found, the new
            // folder's name): the list keeps the size it opened with.
            let row_h = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
            let list_h = ((all.len() + 1) as f32 * row_h).clamp(5.0 * row_h, 240.0);
            let width = ui.available_width();
            let mut create = false;
            let mut cancel = false;
            ui.allocate_ui(egui::vec2(width, list_h), |ui| {
                ui.set_min_size(egui::vec2(width, list_h));
                let Some(name) = pick.new_name.as_mut() else {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .max_height(list_h)
                        .show(ui, |ui| {
                            if !filtering && folder_row(ui, &[], 0, None, false, trail.is_empty()) {
                                trail.clear();
                                ui.close();
                            }
                            for (t, color, made) in &all {
                                if filtering && !matches(t) {
                                    continue;
                                }
                                // Searching, the whole path shows; else the
                                // name, indented.
                                let depth = if filtering { 0 } else { t.len() - 1 };
                                let label: Vec<String> = if filtering {
                                    t.clone()
                                } else {
                                    t[t.len() - 1..].to_vec()
                                };
                                if folder_row(ui, &label, depth, *color, *made, trail == t) {
                                    *trail = t.clone();
                                    ui.close();
                                }
                            }
                        });
                    return;
                };
                ui.add_space(4.0);
                ui.label(format!("New folder in {}:", shown(trail)));
                let field = ui.add(
                    egui::TextEdit::singleline(name)
                        .hint_text("name")
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut pick.focus) {
                    field.request_focus();
                }
                create = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if let Some(e) = &pick.error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                ui.weak("It is made when the session is saved.");
            });
            ui.separator();
            if pick.new_name.is_none() {
                let parent = shown(trail);
                if new_folder_row(ui, &format!("New folder in {parent}")) {
                    pick.new_name = Some(String::new());
                    pick.error = None;
                    pick.focus = true;
                }
            } else {
                ui.horizontal(|ui| {
                    create |= crate::widgets::primary_button(ui, "Create").clicked();
                    cancel = crate::widgets::secondary_button(ui, "Cancel").clicked();
                });
            }
            if cancel {
                pick.new_name = None;
                pick.error = None;
            } else if create && let Some(name) = &pick.new_name {
                let name = name.trim().to_string();
                match przmterm_session::validate_name(&name) {
                    Err(e) => {
                        pick.error = Some(e);
                        pick.focus = true;
                    }
                    Ok(()) => {
                        let mut made = trail.clone();
                        // One there already, letter case aside: that one.
                        let existing = all.iter().find(|(t, ..)| {
                            t.len() == made.len() + 1
                                && t.starts_with(&made)
                                && t[made.len()].eq_ignore_ascii_case(&name)
                        });
                        match existing {
                            Some((t, ..)) => made = t.clone(),
                            None => {
                                made.push(name);
                                pick.made.push(made.clone());
                            }
                        }
                        *trail = made;
                        pick.new_name = None;
                        pick.error = None;
                        ui.close();
                    }
                }
            }
        });
    if !showing {
        pick.open = false;
    }
    if new_here {
        ui.weak("A new folder: it is made when you save.");
    }
}

/// The list's *New folder* line: a plus icon (drawn, so it shows whatever
/// the fonts) and `text`, lit under the pointer. Returns whether it was clicked.
fn new_folder_row(ui: &mut egui::Ui, text: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        egui::Sense::click(),
    );
    let visuals = ui.style().interact_selectable(&response, false);
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, visuals.bg_fill);
    }
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::vec2(15.0, 15.0),
    );
    let accent = ui.visuals().selection.stroke.color;
    crate::icons::draw(ui.painter(), crate::icons::Icon::Plus, icon, accent);
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.width() - 34.0,
        egui::TextStyle::Body,
    );
    let pos = egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, visuals.text_color());
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// One folder in the list: its icon (in its colour), indented by `depth`;
/// a folder made in the form is in italics. Returns whether it was picked.
fn folder_row(
    ui: &mut egui::Ui,
    path: &[String],
    depth: usize,
    color: Option<egui::Color32>,
    made: bool,
    selected: bool,
) -> bool {
    let text = if path.is_empty() {
        "Top level".to_string()
    } else {
        path.join(" › ")
    };
    let mut rich = egui::RichText::new(text);
    if made {
        rich = rich.italics();
    }
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        egui::Sense::click(),
    );
    let visuals = ui.style().interact_selectable(&response, selected);
    if selected || response.hovered() {
        ui.painter().rect_filled(rect, 3.0, visuals.bg_fill);
    }
    let x = rect.left() + 6.0 + depth as f32 * 16.0;
    let icon =
        egui::Rect::from_center_size(egui::pos2(x + 8.0, rect.center().y), egui::vec2(15.0, 15.0));
    let tint = color.unwrap_or(ui.visuals().weak_text_color());
    crate::icons::draw(ui.painter(), crate::icons::Icon::Folder, icon, tint);
    let galley = egui::WidgetText::from(rich).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.right() - x - 24.0,
        egui::TextStyle::Body,
    );
    let text_pos = egui::pos2(x + 20.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(text_pos, galley, visuals.text_color());
    if made {
        let tag = egui::RichText::new("new").small().weak();
        let tag = egui::WidgetText::from(tag).into_galley(
            ui,
            None,
            f32::INFINITY,
            egui::TextStyle::Small,
        );
        let pos = egui::pos2(
            rect.right() - tag.size().x - 6.0,
            rect.center().y - tag.size().y / 2.0,
        );
        ui.painter()
            .galley(pos, tag, ui.visuals().weak_text_color());
    }
    response.clicked()
}

/// The value a list shows: the one set here, or the inherited one in grey.
fn shown(value: Option<String>, inherited: String) -> egui::WidgetText {
    match value {
        Some(v) => v.into(),
        None => egui::RichText::new(inherited).weak().into(),
    }
}

/// The default cursor colour as red, green and blue.
fn default_cursor() -> [u8; 3] {
    let c = crate::view::CURSOR;
    [c.r(), c.g(), c.b()]
}

/// A small ↺ button that clears a value set here, back to the inherited one.
fn reset<T>(ui: &mut egui::Ui, value: &mut Option<T>, note: &str) {
    if value.is_some()
        && crate::icons::button(ui, crate::icons::Icon::Reset, false)
            .on_hover_text(format!("Use the inherited value: {note}"))
            .clicked()
    {
        *value = None;
    }
}

/// A line of terminal text in `fg` on `bg`, as wide as a field.
pub fn color_sample(ui: &mut egui::Ui, bg: [u8; 3], fg: [u8; 3]) {
    egui::Frame::new()
        .fill(crate::view::rgb(bg))
        .stroke(egui::Stroke::new(1.0, crate::theme::p().border_subtle))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(crate::theme::FIELD_WIDTH - 16.0);
            ui.label(
                egui::RichText::new("user@host:~$ ls -l")
                    .monospace()
                    .color(crate::view::rgb(fg)),
            );
        });
}

/// A switch with the effective value, plus ↺ when the value is set here.
fn bool_pick(
    ui: &mut egui::Ui,
    value: &mut Option<bool>,
    inherited: bool,
    note: &str,
) -> egui::Response {
    ui.horizontal(|ui| {
        let mut on = value.unwrap_or(inherited);
        let response = crate::widgets::toggle_switch(ui, &mut on, "");
        if response.changed() {
            *value = Some(on);
        }
        reset(ui, value, note);
        response
    })
    .inner
}

/// Ask / always / never for saving passwords. “Ask” is the unset state.
fn save_pick(ui: &mut egui::Ui, value: &mut Option<bool>, inherited: Option<bool>) {
    let effective = value.or(inherited);
    let options = [None, Some(true), Some(false)];
    let chosen = options.iter().position(|o| *o == effective);
    if let Some(i) = crate::widgets::segmented_index(ui, chosen, &["ask", "always", "never"]) {
        *value = options[i];
    }
}

/// The button under a list (tunnels, triggers) that adds a row: it stays
/// under the last row, so a new row appears where it was and it moves one
/// line down, under the pointer's reach; × keeps its place on each row.
fn add_below(ui: &mut egui::Ui, label: &str) -> bool {
    let text = ui.visuals().text_color();
    crate::icons::icon_text_button(ui, crate::icons::Icon::Plus, text, label, None, None).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx() -> Context {
        Context {
            inherited: SessionSettings::default(),
            chain: Vec::new(),
            defaults: SessionSettings::default(),
            ssh_sessions: Vec::new(),
            keyword_sets: Vec::new(),
            protocol: Protocol::Ssh,
            logs_dir: String::new(),
            config_dir: PathBuf::new(),
        }
    }

    #[test]
    fn changes_are_seen_and_undone() {
        let saved = SessionSettings {
            port: Some(22),
            // Read from an old file, never written back: no change.
            legacy_force: vec!["x".into()],
            ..SessionSettings::default()
        };
        let mut e = Editor::from_settings(Target::Global, "Global settings", "", &saved);
        assert!(!e.dirty());
        e.port = "23".into();
        assert!(e.dirty());
        e.port = "22".into();
        assert!(!e.dirty(), "back as it was");
        e.port = "abc".into();
        assert!(e.dirty(), "a value that cannot be read is a change");
        // A new session can always be saved.
        assert!(Editor::new_session(&[]).dirty());
    }

    #[test]
    fn errors_name_their_field_and_page() {
        let mut e = Editor::new_session(&[]);
        e.name = "edge".into();
        e.port = "70000".into();
        e.font_size = "99".into();
        let errors = e.errors(&cx());
        assert_eq!(
            errors.get("port").map(String::as_str),
            Some("From 1 to 65535")
        );
        assert!(errors.contains_key("host"), "an SSH session needs a host");
        assert!(errors.contains_key("terminal.font_size"));
        assert_eq!(e.page_of("port"), Page::General);
        assert_eq!(e.page_of("terminal.font_size"), Page::Terminal);
        let pages = e.nav_items(&cx(), &errors);
        assert!(pages.contains(&(Page::General, true)));
        assert!(pages.contains(&(Page::Login, false)));
        e.host = "10.0.0.1".into();
        e.port = "22".into();
        e.font_size = "14".into();
        assert!(e.errors(&cx()).is_empty());
    }

    #[test]
    fn restore_clears_only_the_page_shown() {
        let mut e = Editor::new_session(&[]);
        e.host = "10.0.0.1".into();
        e.port = "2222".into();
        e.term_type = Some("vt100".into());
        e.page = Page::Terminal;
        assert!(e.can_restore(&cx()));
        e.restore_page(&cx());
        assert_eq!(e.term_type, None);
        assert_eq!(e.port, "2222", "another page's value stays");
        assert!(!e.can_restore(&cx()));
        e.page = Page::General;
        e.restore_page(&cx());
        assert_eq!(e.port, "");
        assert_eq!(e.host, "10.0.0.1", "what the session is stays");
    }

    #[test]
    fn a_session_that_cannot_connect_is_not_saved() {
        let none = SessionSettings::default();
        let mut e = Editor::new_session(&[]);
        e.name = "console".into();
        e.protocol = Some(Protocol::Serial);
        assert_eq!(
            e.check_session(&none),
            Err("Serial port is required for serial".to_string())
        );
        e.serial_port = "COM3".into();
        assert_eq!(e.check_session(&none), Ok(()));
        e.protocol = Some(Protocol::Telnet);
        assert!(e.check_session(&none).is_err(), "no host");
        let inherited = SessionSettings {
            host: Some("10.0.0.1".into()),
            ..SessionSettings::default()
        };
        assert_eq!(
            e.check_session(&inherited),
            Ok(()),
            "an inherited host does"
        );
    }

    #[test]
    fn a_scrollback_above_the_most_is_saved_as_the_most() {
        let tmp = tempfile::tempdir().unwrap();
        let mut e = Editor::new_session(&[]);
        e.name = "big".into();
        e.host = "192.0.2.1".into();
        e.scrollback = "999999999".into();
        e.save(tmp.path(), Scope::Inheriting).unwrap();
        let tree = przmterm_session::SessionTree::load(tmp.path());
        let big = tree.root.all_sessions()[0];
        assert_eq!(big.scrollback, przmterm_session::MAX_SCROLLBACK);
        let toml = std::fs::read_to_string(tmp.path().join("sessions/big.toml")).unwrap();
        assert!(toml.contains("scrollback = 128000"), "{toml}");
    }

    #[test]
    fn serial_settings_survive_an_edit() {
        let tmp = tempfile::tempdir().unwrap();
        let mut e = Editor::new_session(&[]);
        e.name = "console".into();
        e.protocol = Some(Protocol::Serial);
        e.serial_port = "/dev/ttyUSB0".into();
        e.baud_rate = "115200".into();
        e.parity = Some(Parity::Even);
        e.flow_control = Some(FlowControl::Software);
        e.save(tmp.path(), Scope::Inheriting).unwrap();

        let tree = przmterm_session::SessionTree::load(tmp.path());
        let console = tree.root.all_sessions()[0];
        assert_eq!(console.display_target(), "/dev/ttyUSB0 115200 8E1 XON/XOFF");
        // Editing something else keeps the line settings.
        let mut e = Editor::edit(console);
        e.scrollback = "500".into();
        e.save(tmp.path(), Scope::Inheriting).unwrap();
        let toml = std::fs::read_to_string(tmp.path().join("sessions/console.toml")).unwrap();
        assert!(toml.contains("parity = \"even\""), "{toml}");
        assert!(toml.contains("flow_control = \"software\""), "{toml}");
        assert!(
            !toml.contains("data_bits"),
            "unset values stay unset: {toml}"
        );
    }

    #[test]
    fn tunnels_are_checked_and_saved() {
        let tmp = tempfile::tempdir().unwrap();
        let mut e = Editor::new_session(&[]);
        e.name = "db".into();
        e.host = "10.0.0.5".into();
        e.jump_host = "bastion".into();
        e.forwards = Some(vec![
            Forward {
                kind: ForwardKind::Local,
                listen: "5432".into(),
                target: "localhost".into(),
                ..Forward::default()
            },
            Forward::default(),
        ]);
        let err = e.save(tmp.path(), Scope::Inheriting).unwrap_err();
        assert!(err.contains("Tunnel 1"), "{err}");
        e.forwards.as_mut().unwrap()[0].target = "localhost:5432".into();
        // Two switched on for one port: not saved.
        let mut twin = e.forwards.as_ref().unwrap()[0].clone();
        twin.listen = "0.0.0.0:5432".into();
        e.forwards.as_mut().unwrap().push(twin);
        let err = e.save(tmp.path(), Scope::Inheriting).unwrap_err();
        assert!(err.contains("same port"), "{err}");
        e.forwards.as_mut().unwrap()[2].enabled = false;
        e.save(tmp.path(), Scope::Inheriting).unwrap();
        let toml = std::fs::read_to_string(tmp.path().join("sessions/db.toml")).unwrap();
        assert!(toml.contains("jump_host = \"bastion\""), "{toml}");
        assert_eq!(
            toml.matches("[[forward]]").count(),
            2,
            "blank rows dropped: {toml}"
        );
        assert_eq!(toml.matches("enabled = false").count(), 1, "{toml}");
    }

    #[test]
    fn sessions_and_folders_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let sessions = tmp.path().join(przmterm_session::SESSIONS_DIR);
        przmterm_session::create_folder(&sessions, "Lab").unwrap();

        let mut e = Editor::new_session(&["Lab".to_string()]);
        e.name = "sw1".into();
        e.host = "10.0.0.1".into();
        e.term_type = Some("vt220".into());
        e.log_dir = "/var/log/przm".into();
        e.save(tmp.path(), Scope::Inheriting).unwrap();
        assert!(sessions.join("Lab/sw1.toml").exists());

        let tree = przmterm_session::SessionTree::load(tmp.path());
        let lab = tree.root.find(&["Lab".to_string()]).unwrap();
        let mut f = Editor::folder(lab);
        f.port = "2222".into();
        f.name = "Lab2".into();
        f.host = "ignored for folders".into();
        f.save(tmp.path(), Scope::Inheriting).unwrap();
        let folder_toml = std::fs::read_to_string(sessions.join("Lab2/folder.toml")).unwrap();
        assert_eq!(folder_toml, "port = 2222\n");

        let tree = przmterm_session::SessionTree::load(tmp.path());
        let sw1 = tree.root.all_sessions()[0];
        assert_eq!(sw1.display_target(), "10.0.0.1:2222");
        assert_eq!(sw1.term_type, "vt220");
        assert_eq!(sw1.log_dir, Some(PathBuf::from("/var/log/przm")));

        let mut e = Editor::edit(sw1);
        assert!(e.port.is_empty(), "inherited values are not copied in");
        e.target = Target::Session {
            original: Some(sw1.path.clone()),
            trail: vec![],
        };
        e.save(tmp.path(), Scope::Inheriting).unwrap();
        assert!(sessions.join("sw1.toml").exists());
        assert!(
            !sessions.join("Lab2/sw1.toml").exists(),
            "moved to the top level"
        );

        let mut bad = Editor::new_session(&[]);
        bad.name = "x".into();
        bad.port = "abc".into();
        assert!(
            bad.save(tmp.path(), Scope::Inheriting)
                .unwrap_err()
                .contains("Port")
        );
    }

    #[test]
    fn global_change_asks_and_can_keep_old_values() {
        let tmp = tempfile::tempdir().unwrap();
        let sessions = tmp.path().join(przmterm_session::SESSIONS_DIR);
        std::fs::create_dir_all(&sessions).unwrap();
        std::fs::write(sessions.join("a.toml"), "host = \"a\"\n").unwrap();

        // No change: saves at once.
        let mut g = Editor::global(tmp.path());
        assert!(g.save_or_confirm(tmp.path()).unwrap().is_some());

        // A change: asks first.
        let mut g = Editor::global(tmp.path());
        g.scrollback = "50000".into();
        assert!(g.save_or_confirm(tmp.path()).unwrap().is_none());
        let confirm = g.confirm.as_ref().unwrap();
        assert_eq!(confirm.keys, vec!["terminal.scrollback"]);

        // Keep old values: the session gets the old (built-in) value written in.
        let msg = g.save(tmp.path(), Scope::NewOnly).unwrap();
        assert!(msg.contains("1 session(s) kept"), "{msg}");
        let a = std::fs::read_to_string(sessions.join("a.toml")).unwrap();
        assert!(a.contains("scrollback = 10000"), "{a}");

        // New sessions use the new default.
        std::fs::write(sessions.join("b.toml"), "host = \"b\"\n").unwrap();
        let tree = przmterm_session::SessionTree::load(tmp.path());
        let b = tree.root.sessions.iter().find(|s| s.name == "b").unwrap();
        assert_eq!(b.scrollback, 50000);

        // All sessions: the value a.toml kept goes away.
        let mut g = Editor::global(tmp.path());
        g.scrollback = "20000".into();
        assert!(g.save_or_confirm(tmp.path()).unwrap().is_none());
        let msg = g.save(tmp.path(), Scope::All).unwrap();
        assert!(msg.contains("1 session(s) or folder(s)"), "{msg}");
        let a = std::fs::read_to_string(sessions.join("a.toml")).unwrap();
        assert!(!a.contains("scrollback"), "{a}");
    }

    #[test]
    fn tilde_shortens_home_paths() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(tilde(&home.join(".ssh/id_lab")), "~/.ssh/id_lab");
        assert_eq!(tilde(Path::new("/etc/x")), "/etc/x");
    }
}
