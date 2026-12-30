//! Session files for PrzmTerm.
//!
//! Layout of the configuration directory:
//!
//! ```text
//! <config>/
//!   defaults.toml          # global defaults (optional)
//!   sessions/
//!     folder.toml          # settings inherited by everything below (optional)
//!     core-sw-01.toml      # one session per file
//!     Cisco/
//!       folder.toml
//!       edge-rtr-01.toml
//! ```
//!
//! Settings resolve in three levels: global defaults, then each `folder.toml`
//! from the root down, then the session file. Passwords never live here; they
//! go to the OS keychain.

mod archive;
pub mod bundle;
pub mod buttons;
pub mod commands;
mod common;
mod hostkeys;
pub mod iterm2;
pub mod keymap;
pub mod location;
pub mod mobaxterm;
pub mod mtputty;
pub mod others;
pub mod preferences;
pub mod putty;
pub mod royal;
pub mod scripts;
pub mod securecrt;
pub(crate) mod sshcmd;
pub mod sshconfig;
pub mod vault;
pub mod wezterm;
pub mod xshell;
pub mod zoc;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Timelike};
use przmterm_core::Protocol;
pub use przmterm_core::forward::{Forward, ForwardKind, Tunnel};
pub use przmterm_core::keywords::{Keyword, KeywordSet};
pub use przmterm_core::serial::{
    COMMON_BAUD_RATES, DEFAULT_BAUD_RATE, DEFAULT_DATA_BITS, DEFAULT_STOP_BITS, FlowControl,
    Parity, SerialLine,
};
pub use przmterm_core::triggers::Trigger;
use serde::{Deserialize, Serialize};

pub const DEFAULTS_FILE: &str = "defaults.toml";
pub const FOLDER_FILE: &str = "folder.toml";
pub const SESSIONS_DIR: &str = "sessions";
/// PrzmTerm's own SSH known-hosts file, in OpenSSH format.
pub const KNOWN_HOSTS_FILE: &str = "known_hosts";

pub const DEFAULT_TERM_TYPE: &str = "xterm-256color";
pub const DEFAULT_SCROLLBACK: usize = 10_000;
/// The most lines of history a session keeps: more is taken as this. Each
/// line holds the terminal's whole width, so a history with no limit can
/// take gigabytes, and searching it stalls the window.
pub const MAX_SCROLLBACK: usize = 128_000;
/// Seconds between keepalives.
pub const DEFAULT_KEEPALIVE: u32 = 30;
/// Seconds without typing before the anti-idle text is sent.
pub const DEFAULT_ANTI_IDLE_INTERVAL: u32 = 60;
/// Longest anti-idle text, in characters; more is cut off.
pub const ANTI_IDLE_MAX: usize = 1;
/// Log file name used when logging is on and no `path` is set, relative to `<config>/logs`.
pub const DEFAULT_LOG_TEMPLATE: &str = "%S-%Y%M%D-%h%m%s.log";
/// The stamp at the start of each log line when none is set (strftime).
pub const DEFAULT_LOG_TIMESTAMP: &str = "[%Y-%m-%d %H:%M:%S]";
pub const LOGS_DIR: &str = "logs";
/// Keyword highlighting sets, one `<name>.toml` each.
pub const KEYWORDS_DIR: &str = "keywords";
/// Scripts named without a folder are looked for here.
pub const SCRIPTS_DIR: &str = "scripts";

/// Where a script named in a setting or button is: a full path (or `~/…`)
/// as it is, a bare name in `<config>/scripts`.
pub fn script_path(config_dir: Option<&Path>, name: &str) -> PathBuf {
    let name = name.trim();
    let path = expand_tilde(name);
    match config_dir {
        Some(dir) if path.is_relative() => dir.join(SCRIPTS_DIR).join(path),
        _ => path,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("{path}: {reason}")]
    Invalid { path: PathBuf, reason: String },
    /// The file was read, but these keys mean nothing to this version (a
    /// newer one wrote them, or they are misspelt); they were left out.
    #[error("{path}: unknown setting(s) ignored: {}", keys.join(", "))]
    Unknown { path: PathBuf, keys: Vec<String> },
}

impl SessionError {
    /// The file the problem is in.
    pub fn path(&self) -> &Path {
        match self {
            SessionError::Io { path, .. }
            | SessionError::Parse { path, .. }
            | SessionError::Invalid { path, .. }
            | SessionError::Unknown { path, .. } => path,
        }
    }

    /// What is wrong, without the file's path.
    pub fn reason(&self) -> String {
        match self {
            SessionError::Io { source, .. } => source.to_string(),
            SessionError::Parse { source, .. } => source.to_string(),
            SessionError::Invalid { reason, .. } => reason.clone(),
            SessionError::Unknown { keys, .. } => {
                format!("Unknown setting(s), ignored: {}", keys.join(", "))
            }
        }
    }
}

/// Writes a settings file (a session's, a folder's or the defaults) again
/// with only the settings this version knows: unknown keys go, the rest
/// stays.
pub fn drop_unknown_settings(path: &Path) -> Result<(), SessionError> {
    let settings = read_session_settings(path)?;
    fs::write(path, settings.to_toml()).map_err(|source| SessionError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Reads TOML into `T`, leaving out keys `T` does not know, so a file
/// written by a newer version still opens. Returns those keys' dotted
/// paths (`terminal.colour`, `forward.0.via`) to point them out.
pub fn from_toml_lenient<T: serde::de::DeserializeOwned>(
    text: &str,
) -> Result<(T, Vec<String>), toml::de::Error> {
    let de = toml::Deserializer::parse(text)?;
    let mut unknown = Vec::new();
    let value = serde_ignored::deserialize(de, |path| {
        // `?` marks an optional value on the way: not part of the key.
        let path = path.to_string().replace(".?", "").replace("?.", "");
        unknown.push(path);
    })?;
    unknown.sort();
    Ok((value, unknown))
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Terminal options of a settings layer. `None` = inherit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub term_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrollback: Option<usize>,
    /// Font family of the terminal text (an installed monospace font);
    /// `""` is the built-in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Font size in points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<CursorShape>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_blink: Option<bool>,
    /// Cursor colour as `#rrggbb`; `""` is the default one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_color: Option<String>,
    /// The terminal's background as `#rrggbb`; `""` is the default one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The colour of plain text as `#rrggbb`; `""` is the default one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<String>,
    /// What the Backspace key sends (Huawei and Nokia want ^H).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backspace: Option<Backspace>,
}

/// What the Backspace key sends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backspace {
    /// DEL, `^?` (0x7F): what Linux terminals send. Over SSH either one is
    /// the remote terminal's erase character, so `read` and password
    /// prompts erase with it.
    Delete,
    /// BS, `^H` (0x08), as SecureCRT sends: shells and network equipment
    /// (Huawei VRP and Nokia read DEL as "delete the character under the
    /// cursor") erase with it.
    #[default]
    Backspace,
}

impl Backspace {
    pub const ALL: [Backspace; 2] = [Backspace::Delete, Backspace::Backspace];

    pub fn name(self) -> &'static str {
        match self {
            Backspace::Delete => "delete",
            Backspace::Backspace => "backspace",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Backspace::Delete => "Delete (^?)",
            Backspace::Backspace => "Backspace (^H)",
        }
    }

    /// The byte it sends.
    pub fn byte(self) -> u8 {
        match self {
            Backspace::Delete => 0x7f,
            Backspace::Backspace => 0x08,
        }
    }
}

/// The terminal's background when none is chosen.
pub const DEFAULT_BACKGROUND: [u8; 3] = [24, 26, 31];
/// The colour of plain text when none is chosen.
pub const DEFAULT_FOREGROUND: [u8; 3] = [216, 222, 233];

/// `#rrggbb` (or `rrggbb`) as red, green and blue.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// Red, green and blue as `#rrggbb`.
pub fn color_text([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// How the terminal draws its cursor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Bar,
}

impl CursorShape {
    pub const ALL: [CursorShape; 3] =
        [CursorShape::Block, CursorShape::Underline, CursorShape::Bar];

    pub fn name(self) -> &'static str {
        match self {
            CursorShape::Block => "block",
            CursorShape::Underline => "underline",
            CursorShape::Bar => "bar",
        }
    }
}

/// What an AI assistant connected through `przm mcp` may do with a session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpAccess {
    /// Not listed, cannot be opened.
    #[default]
    None,
    /// Opened and read, nothing typed.
    Read,
    /// Commands and scripts too, except those the block list stops.
    Full,
}

impl McpAccess {
    pub const ALL: [McpAccess; 3] = [McpAccess::None, McpAccess::Read, McpAccess::Full];

    pub fn name(self) -> &'static str {
        match self {
            McpAccess::None => "none",
            McpAccess::Read => "read",
            McpAccess::Full => "full",
        }
    }
}

/// Commands an AI assistant may never send, when no list is set: restarts,
/// erasing configuration or disks, deleting files, with the abbreviations
/// network equipment takes (`relo`, `wr er`, `req sys reb`). Regular
/// expressions, matched against each line typed, case ignored. A guard
/// against mistakes, not a security boundary: read access, or an account
/// with few rights on the device, is what keeps a session safe.
pub const DEFAULT_MCP_BLOCK: [&str; 9] = [
    r"(^|[;&|(`]|\$\()\s*(?:rel(?:o(?:a(?:d)?)?)?|reboot|shutdown|halt|poweroff|init\s+[06])\b",
    r#"\b(?:sudo|doas|nohup|exec|su)\b.*[\s'"](?:reload|reboot|shutdown|halt|poweroff|init\s+[06])\b"#,
    r"(^|[;&|(]|\b(?:sudo|doas)\b.*\s)\s*(?:wr(?:i(?:t(?:e)?)?)?\s+er(?:a(?:s(?:e)?)?)?|era(?:s(?:e)?)?|form(?:a(?:t)?)?|del(?:e(?:t(?:e)?)?)?)\b",
    r"\bsystemctl\s+(?:reboot|poweroff|halt|kexec)\b",
    r"\brm\s+(?:-\w*\s+)*-\w*[rR]\w*\s",
    r"\brm\s.*--recursive\b",
    r"\bmkfs\b",
    r"\bdd\b.*\bof=/dev/",
    r"^\s*req(?:u(?:e(?:s(?:t)?)?)?)?\s+sys(?:t(?:e(?:m)?)?)?\s+(?:reb(?:o(?:o(?:t)?)?)?|hal(?:t)?|pow(?:e(?:r(?:-(?:o(?:f(?:f)?)?)?)?)?)?|zer(?:o(?:i(?:z(?:e)?)?)?)?)\b",
];

/// AI access options of a settings layer (`[mcp]`). `None` = inherit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<McpAccess>,
    /// Lines matching one of these regular expressions are never sent.
    /// Unset: [`DEFAULT_MCP_BLOCK`]; `[]` blocks nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<Vec<String>>,
}

/// Font size when none is set.
pub const DEFAULT_FONT_SIZE: u16 = 14;
/// Sizes a font may have.
pub const FONT_SIZES: std::ops::RangeInclusive<u16> = 8..=36;

/// Logging options of a settings layer. `None` = inherit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// File name template, e.g. `%S-%Y%M%D.log`. See [`expand_log_template`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Folder for log files whose name is relative (default `<config>/logs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// Each line of the log starts with the time it arrived (default no).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<bool>,
    /// The stamp, in strftime codes (default [`DEFAULT_LOG_TIMESTAMP`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp_format: Option<String>,
    /// Times in UTC instead of local time: the stamps and the date and time
    /// in the file name (default no).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utc: Option<bool>,
}

/// One settings layer: defaults, a folder or a session. `None` = inherit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<Protocol>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// SSH: name of a password vault entry; its user name, password and key
    /// passphrase are used to log in. `""` turns an inherited one off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    /// SSH private key tried before the agent's and the default ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    /// Save passwords in the OS keychain: unset asks, `true` always, `false` never.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_password: Option<bool>,
    /// SSH: show every step of the connection and login (like `ssh -v`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debug: Option<bool>,
    /// Seconds between keepalives (SSH keepalive, Telnet NOP); 0 turns them off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keepalive: Option<u32>,
    /// Reconnect on its own when the connection drops or cannot be made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_reconnect: Option<bool>,
    /// SSH: connect through this server first: the name of another session,
    /// or `user@host:port`. Its own jump host is used too (chained).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jump_host: Option<String>,
    /// SSH: also offer old algorithms (SHA-1 key exchange, CBC, HMAC-SHA1,
    /// DSA) for equipment that knows nothing newer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legacy_algorithms: Option<bool>,
    /// SSH: forward X11 to the local display (`ssh -X`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x11_forwarding: Option<bool>,
    /// The colour of a folder (in `folder.toml`) or of a session's icon in
    /// the session list, `#rrggbb`. Not passed down to what is inside.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Free text about the session (or folder): what it is, who to call…
    /// Shown in the session list. Not passed down to what is inside.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Keyword set used to highlight the output (`<config>/keywords/<name>.toml`);
    /// `""` turns an inherited one off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
    /// Script run each time the session connects: a file in
    /// `<config>/scripts`, or a full path. `""` turns an inherited one off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logon_script: Option<String>,
    /// SSH: a command typed at the first prompt after the login, followed
    /// by Enter, each time the session connects (`sudo -i`, `tmux attach`…).
    /// The shell stays open. `""` turns an inherited one off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_command: Option<String>,
    /// Anti-idle: one character ([`ANTI_IDLE_MAX`]) sent as it is (no
    /// Enter after it) when nothing has been typed for
    /// `anti_idle_interval` seconds, so the far end does not close an idle
    /// session. `""` turns an inherited one off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anti_idle: Option<String>,
    /// Seconds without typing before `anti_idle` is sent; 0 turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anti_idle_interval: Option<u32>,
    /// The shell SCP sessions run their commands in: `Default` (the login
    /// shell), `/bin/bash`, `sudo su -`… `""` turns an inherited one off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scp_shell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial_port: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baud_rate: Option<u32>,
    /// 5 to 8.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_bits: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parity: Option<Parity>,
    /// 1 or 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_bits: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow_control: Option<FlowControl>,
    /// SSH tunnels, `[[forward]]` tables. A layer that sets any replaces
    /// the inherited list.
    #[serde(rename = "forward", skip_serializing_if = "Option::is_none")]
    pub forwards: Option<Vec<Forward>>,
    /// Automatic answers to text in the output, `[[trigger]]` tables. A layer
    /// that sets any replaces the inherited list.
    #[serde(rename = "trigger", skip_serializing_if = "Option::is_none")]
    pub triggers: Option<Vec<Trigger>>,
    #[serde(skip_serializing_if = "is_default")]
    pub terminal: TerminalSettings,
    #[serde(skip_serializing_if = "is_default")]
    pub log: LogSettings,
    #[serde(skip_serializing_if = "is_default")]
    pub mcp: McpSettings,
    /// Accepted and ignored: written by a development build of 0.3.
    #[doc(hidden)]
    #[serde(rename = "force", skip_serializing)]
    pub legacy_force: Vec<String>,
}

/// Keys of the individual settings, used to compare and copy them.
pub const FIELDS: [&str; 45] = [
    "protocol",
    "host",
    "port",
    "username",
    "credential",
    "identity_file",
    "save_password",
    "debug",
    "keepalive",
    "auto_reconnect",
    "jump_host",
    "legacy_algorithms",
    "x11_forwarding",
    "keywords",
    "logon_script",
    "login_command",
    "anti_idle",
    "anti_idle_interval",
    "scp_shell",
    "forward",
    "trigger",
    "serial_port",
    "baud_rate",
    "data_bits",
    "parity",
    "stop_bits",
    "flow_control",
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
    "log.enabled",
    "log.path",
    "log.dir",
    "log.timestamp",
    "log.timestamp_format",
    "log.utc",
    "mcp.access",
    "mcp.block",
];

impl SessionSettings {
    /// Copies the field `key` (see [`FIELDS`]) from `from`, set or not.
    pub fn copy_field(&mut self, from: &SessionSettings, key: &str) {
        match key {
            "protocol" => self.protocol = from.protocol,
            "host" => self.host = from.host.clone(),
            "port" => self.port = from.port,
            "username" => self.username = from.username.clone(),
            "credential" => self.credential = from.credential.clone(),
            "identity_file" => self.identity_file = from.identity_file.clone(),
            "save_password" => self.save_password = from.save_password,
            "debug" => self.debug = from.debug,
            "keepalive" => self.keepalive = from.keepalive,
            "auto_reconnect" => self.auto_reconnect = from.auto_reconnect,
            "jump_host" => self.jump_host = from.jump_host.clone(),
            "legacy_algorithms" => self.legacy_algorithms = from.legacy_algorithms,
            "x11_forwarding" => self.x11_forwarding = from.x11_forwarding,
            "keywords" => self.keywords = from.keywords.clone(),
            "logon_script" => self.logon_script = from.logon_script.clone(),
            "login_command" => self.login_command = from.login_command.clone(),
            "anti_idle" => self.anti_idle = from.anti_idle.clone(),
            "anti_idle_interval" => self.anti_idle_interval = from.anti_idle_interval,
            "scp_shell" => self.scp_shell = from.scp_shell.clone(),
            "forward" => self.forwards = from.forwards.clone(),
            "trigger" => self.triggers = from.triggers.clone(),
            "serial_port" => self.serial_port = from.serial_port.clone(),
            "baud_rate" => self.baud_rate = from.baud_rate,
            "data_bits" => self.data_bits = from.data_bits,
            "parity" => self.parity = from.parity,
            "stop_bits" => self.stop_bits = from.stop_bits,
            "flow_control" => self.flow_control = from.flow_control,
            "terminal.term_type" => self.terminal.term_type = from.terminal.term_type.clone(),
            "terminal.scrollback" => self.terminal.scrollback = from.terminal.scrollback,
            "terminal.font" => self.terminal.font = from.terminal.font.clone(),
            "terminal.font_size" => self.terminal.font_size = from.terminal.font_size,
            "terminal.cursor" => self.terminal.cursor = from.terminal.cursor,
            "terminal.cursor_blink" => self.terminal.cursor_blink = from.terminal.cursor_blink,
            "terminal.cursor_color" => {
                self.terminal.cursor_color = from.terminal.cursor_color.clone();
            }
            "terminal.background" => self.terminal.background = from.terminal.background.clone(),
            "terminal.foreground" => self.terminal.foreground = from.terminal.foreground.clone(),
            "terminal.backspace" => self.terminal.backspace = from.terminal.backspace,
            "log.enabled" => self.log.enabled = from.log.enabled,
            "log.path" => self.log.path = from.log.path.clone(),
            "log.dir" => self.log.dir = from.log.dir.clone(),
            "log.timestamp" => self.log.timestamp = from.log.timestamp,
            "log.timestamp_format" => {
                self.log.timestamp_format = from.log.timestamp_format.clone();
            }
            "log.utc" => self.log.utc = from.log.utc,
            "mcp.access" => self.mcp.access = from.mcp.access,
            "mcp.block" => self.mcp.block = from.mcp.block.clone(),
            _ => {}
        }
    }

    /// The field `key` as text, if set.
    pub fn field_text(&self, key: &str) -> Option<String> {
        let yes_no = |b: bool| if b { "yes" } else { "no" }.to_string();
        match key {
            "protocol" => self.protocol.map(|p| p.to_string()),
            "host" => self.host.clone(),
            "port" => self.port.map(|v| v.to_string()),
            "username" => self.username.clone(),
            "credential" => self.credential.clone(),
            "identity_file" => self.identity_file.clone(),
            "save_password" => self.save_password.map(yes_no),
            "debug" => self.debug.map(yes_no),
            "keepalive" => self.keepalive.map(|v| v.to_string()),
            "auto_reconnect" => self.auto_reconnect.map(yes_no),
            "jump_host" => self.jump_host.clone(),
            "legacy_algorithms" => self.legacy_algorithms.map(yes_no),
            "x11_forwarding" => self.x11_forwarding.map(yes_no),
            "keywords" => self.keywords.clone(),
            "logon_script" => self.logon_script.clone(),
            "login_command" => self.login_command.clone(),
            "anti_idle" => self.anti_idle.clone(),
            "anti_idle_interval" => self.anti_idle_interval.map(|v| v.to_string()),
            "scp_shell" => self.scp_shell.clone(),
            "forward" => self.forwards.as_ref().map(|f| {
                if f.is_empty() {
                    "none".to_string()
                } else {
                    f.iter()
                        .map(|f| {
                            let mut text = f.to_string();
                            if !f.description.is_empty() {
                                text.push_str(&format!(" ({})", f.description));
                            }
                            if !f.enabled {
                                text.push_str(" [off]");
                            }
                            text
                        })
                        .collect::<Vec<_>>()
                        .join("; ")
                }
            }),
            "trigger" => self.triggers.as_ref().map(|t| {
                if t.is_empty() {
                    "none".to_string()
                } else {
                    t.iter()
                        .map(|t| format!("{} → {}", t.pattern, t.send))
                        .collect::<Vec<_>>()
                        .join("; ")
                }
            }),
            "serial_port" => self.serial_port.clone(),
            "baud_rate" => self.baud_rate.map(|v| v.to_string()),
            "data_bits" => self.data_bits.map(|v| v.to_string()),
            "parity" => self.parity.map(|v| v.name().to_string()),
            "stop_bits" => self.stop_bits.map(|v| v.to_string()),
            "flow_control" => self.flow_control.map(|v| v.name().to_string()),
            "terminal.term_type" => self.terminal.term_type.clone(),
            "terminal.scrollback" => self.terminal.scrollback.map(|v| v.to_string()),
            "terminal.font" => self.terminal.font.clone(),
            "terminal.font_size" => self.terminal.font_size.map(|v| v.to_string()),
            "terminal.cursor" => self.terminal.cursor.map(|c| c.name().to_string()),
            "terminal.cursor_blink" => self.terminal.cursor_blink.map(yes_no),
            "terminal.cursor_color" => self.terminal.cursor_color.clone(),
            "terminal.background" => self.terminal.background.clone(),
            "terminal.foreground" => self.terminal.foreground.clone(),
            "terminal.backspace" => self.terminal.backspace.map(|b| b.label().to_string()),
            "log.enabled" => self.log.enabled.map(yes_no),
            "log.path" => self.log.path.clone(),
            "log.dir" => self.log.dir.clone(),
            "log.timestamp" => self.log.timestamp.map(yes_no),
            "log.timestamp_format" => self.log.timestamp_format.clone(),
            "log.utc" => self.log.utc.map(yes_no),
            "mcp.access" => self.mcp.access.map(|a| a.name().to_string()),
            "mcp.block" => self.mcp.block.as_ref().map(|b| {
                if b.is_empty() {
                    "none".to_string()
                } else {
                    b.join("; ")
                }
            }),
            _ => None,
        }
    }

    /// Settings from TOML; keys this version does not know are left out.
    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        from_toml_lenient(text).map(|(settings, _)| settings)
    }

    /// The anti-idle text and interval these settings give
    /// ([`Session::anti_idle`]); `None` when off.
    pub fn anti_idle(&self) -> Option<(String, std::time::Duration)> {
        let secs = self
            .anti_idle_interval
            .unwrap_or(DEFAULT_ANTI_IDLE_INTERVAL);
        match self.anti_idle.as_deref() {
            Some(text) if !text.is_empty() && secs > 0 => Some((
                text.chars().take(ANTI_IDLE_MAX).collect(),
                std::time::Duration::from_secs(u64::from(secs)),
            )),
            _ => None,
        }
    }

    /// TOML with only the keys that are set.
    pub fn to_toml(&self) -> String {
        toml::to_string(self).unwrap_or_default()
    }

    /// Returns these settings with every value set in `over` replacing ours.
    pub fn overlay(&self, over: &SessionSettings) -> SessionSettings {
        fn pick<T: Clone>(base: &Option<T>, over: &Option<T>) -> Option<T> {
            over.clone().or_else(|| base.clone())
        }
        SessionSettings {
            protocol: pick(&self.protocol, &over.protocol),
            host: pick(&self.host, &over.host),
            port: pick(&self.port, &over.port),
            username: pick(&self.username, &over.username),
            credential: pick(&self.credential, &over.credential),
            identity_file: pick(&self.identity_file, &over.identity_file),
            save_password: pick(&self.save_password, &over.save_password),
            debug: pick(&self.debug, &over.debug),
            keepalive: pick(&self.keepalive, &over.keepalive),
            auto_reconnect: pick(&self.auto_reconnect, &over.auto_reconnect),
            jump_host: pick(&self.jump_host, &over.jump_host),
            legacy_algorithms: pick(&self.legacy_algorithms, &over.legacy_algorithms),
            // A folder's own: what is inside does not take it.
            color: over.color.clone(),
            description: over.description.clone(),
            x11_forwarding: pick(&self.x11_forwarding, &over.x11_forwarding),
            keywords: pick(&self.keywords, &over.keywords),
            logon_script: pick(&self.logon_script, &over.logon_script),
            login_command: pick(&self.login_command, &over.login_command),
            anti_idle: pick(&self.anti_idle, &over.anti_idle),
            anti_idle_interval: pick(&self.anti_idle_interval, &over.anti_idle_interval),
            scp_shell: pick(&self.scp_shell, &over.scp_shell),
            forwards: pick(&self.forwards, &over.forwards),
            triggers: pick(&self.triggers, &over.triggers),
            serial_port: pick(&self.serial_port, &over.serial_port),
            baud_rate: pick(&self.baud_rate, &over.baud_rate),
            data_bits: pick(&self.data_bits, &over.data_bits),
            parity: pick(&self.parity, &over.parity),
            stop_bits: pick(&self.stop_bits, &over.stop_bits),
            flow_control: pick(&self.flow_control, &over.flow_control),
            terminal: TerminalSettings {
                term_type: pick(&self.terminal.term_type, &over.terminal.term_type),
                scrollback: pick(&self.terminal.scrollback, &over.terminal.scrollback),
                font: pick(&self.terminal.font, &over.terminal.font),
                font_size: pick(&self.terminal.font_size, &over.terminal.font_size),
                cursor: pick(&self.terminal.cursor, &over.terminal.cursor),
                cursor_blink: pick(&self.terminal.cursor_blink, &over.terminal.cursor_blink),
                cursor_color: pick(&self.terminal.cursor_color, &over.terminal.cursor_color),
                background: pick(&self.terminal.background, &over.terminal.background),
                foreground: pick(&self.terminal.foreground, &over.terminal.foreground),
                backspace: pick(&self.terminal.backspace, &over.terminal.backspace),
            },
            log: LogSettings {
                enabled: pick(&self.log.enabled, &over.log.enabled),
                path: pick(&self.log.path, &over.log.path),
                dir: pick(&self.log.dir, &over.log.dir),
                timestamp: pick(&self.log.timestamp, &over.log.timestamp),
                timestamp_format: pick(&self.log.timestamp_format, &over.log.timestamp_format),
                utc: pick(&self.log.utc, &over.log.utc),
            },
            mcp: McpSettings {
                access: pick(&self.mcp.access, &over.mcp.access),
                block: pick(&self.mcp.block, &over.mcp.block),
            },
            legacy_force: Vec::new(),
        }
    }

    /// The built-in value of `key` as a setting, for the fields that have one
    /// that can be written down (not e.g. the user name, which is asked).
    pub fn builtin(key: &str, protocol: Protocol) -> Option<SessionSettings> {
        let mut s = SessionSettings::default();
        match key {
            "protocol" => s.protocol = Some(Protocol::Ssh),
            "port" => s.port = protocol.default_port(),
            "baud_rate" => s.baud_rate = Some(DEFAULT_BAUD_RATE),
            "data_bits" => s.data_bits = Some(DEFAULT_DATA_BITS),
            "parity" => s.parity = Some(Parity::None),
            "stop_bits" => s.stop_bits = Some(DEFAULT_STOP_BITS),
            "flow_control" => s.flow_control = Some(FlowControl::None),
            "terminal.term_type" => s.terminal.term_type = Some(DEFAULT_TERM_TYPE.into()),
            "terminal.scrollback" => s.terminal.scrollback = Some(DEFAULT_SCROLLBACK),
            "terminal.font_size" => s.terminal.font_size = Some(DEFAULT_FONT_SIZE),
            "terminal.cursor" => s.terminal.cursor = Some(CursorShape::Block),
            "terminal.cursor_blink" => s.terminal.cursor_blink = Some(false),
            "terminal.background" => s.terminal.background = Some(color_text(DEFAULT_BACKGROUND)),
            "terminal.foreground" => s.terminal.foreground = Some(color_text(DEFAULT_FOREGROUND)),
            "terminal.backspace" => s.terminal.backspace = Some(Backspace::Backspace),
            "log.enabled" => s.log.enabled = Some(true),
            "debug" => s.debug = Some(false),
            "keepalive" => s.keepalive = Some(DEFAULT_KEEPALIVE),
            "anti_idle_interval" => s.anti_idle_interval = Some(DEFAULT_ANTI_IDLE_INTERVAL),
            "auto_reconnect" => s.auto_reconnect = Some(false),
            "legacy_algorithms" => s.legacy_algorithms = Some(true),
            "x11_forwarding" => s.x11_forwarding = Some(false),
            "log.path" => s.log.path = Some(DEFAULT_LOG_TEMPLATE.into()),
            "log.timestamp" => s.log.timestamp = Some(false),
            "log.timestamp_format" => s.log.timestamp_format = Some(DEFAULT_LOG_TIMESTAMP.into()),
            "log.utc" => s.log.utc = Some(false),
            "mcp.access" => s.mcp.access = Some(McpAccess::None),
            _ => return None,
        }
        s.field_text(key).is_some().then_some(s)
    }

    /// Keys whose value differs between `self` and `other`.
    pub fn changed_fields(&self, other: &SessionSettings) -> Vec<&'static str> {
        FIELDS
            .iter()
            .copied()
            .filter(|k| self.field_text(k) != other.field_text(k))
            .collect()
    }
}

/// Where a session connects to, after inheritance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Network {
        host: String,
        port: u16,
        username: Option<String>,
    },
    Serial(SerialLine),
    Local,
}

/// A fully resolved session, ready to connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub name: String,
    /// See [`SessionSettings::description`].
    pub description: Option<String>,
    /// Its icon's colour in the session list ([`SessionSettings::color`]).
    pub color: Option<String>,
    /// Folder names from the root to the session's folder.
    pub folder: Vec<String>,
    pub path: PathBuf,
    pub protocol: Protocol,
    pub target: Target,
    /// See [`SessionSettings::credential`].
    pub credential: Option<String>,
    /// SSH private key, with `~` expanded.
    pub identity_file: Option<PathBuf>,
    /// See [`SessionSettings::save_password`].
    pub save_password: Option<bool>,
    /// See [`SessionSettings::debug`].
    pub debug: bool,
    /// `None` when keepalives are off.
    pub keepalive: Option<std::time::Duration>,
    pub auto_reconnect: bool,
    /// See [`SessionSettings::jump_host`].
    pub jump_host: Option<String>,
    pub tunnels: Vec<Tunnel>,
    pub triggers: Vec<Trigger>,
    pub legacy_algorithms: bool,
    pub x11_forwarding: bool,
    /// Name of the keyword set for highlighting, if any.
    pub keywords: Option<String>,
    /// See [`SessionSettings::logon_script`]; resolve with [`script_path`].
    pub logon_script: Option<String>,
    /// See [`SessionSettings::login_command`]; SSH sessions only.
    pub login_command: Option<String>,
    /// Text to send and the time without typing before it is sent (see
    /// [`SessionSettings::anti_idle`]); `None` when off.
    pub anti_idle: Option<(String, std::time::Duration)>,
    /// See [`SessionSettings::scp_shell`]; `None` is the login shell.
    pub scp_shell: Option<String>,
    pub term_type: String,
    pub scrollback: usize,
    /// Installed font family for the text; `None` is the built-in one.
    pub font: Option<String>,
    pub font_size: u16,
    pub cursor: CursorShape,
    pub cursor_blink: bool,
    /// `None`: the default colour.
    pub cursor_color: Option<[u8; 3]>,
    /// The terminal's background; `None`: the default one.
    pub background: Option<[u8; 3]>,
    /// The colour of plain text; `None`: the default one.
    pub foreground: Option<[u8; 3]>,
    pub backspace: Backspace,
    pub log_enabled: bool,
    pub log_path: Option<String>,
    /// Folder for relative log file names, with `~` expanded.
    pub log_dir: Option<PathBuf>,
    /// Each log line starts with the time it arrived.
    pub log_timestamp: bool,
    /// The stamp, in strftime codes.
    pub log_timestamp_format: String,
    /// Log times (stamps, file name) in UTC instead of local time.
    pub log_utc: bool,
    /// What `przm mcp` may do with the session.
    pub mcp_access: McpAccess,
    /// Regular expressions of lines `przm mcp` never sends.
    pub mcp_block: Vec<String>,
}

impl Session {
    /// Resolves merged settings into a session, checking required fields.
    pub fn resolve(
        name: impl Into<String>,
        folder: Vec<String>,
        path: impl Into<PathBuf>,
        settings: &SessionSettings,
    ) -> Result<Session, SessionError> {
        let path = path.into();
        let protocol = settings.protocol.unwrap_or_default();
        let invalid = |reason: &str| SessionError::Invalid {
            path: path.clone(),
            reason: reason.to_string(),
        };
        let target = match protocol {
            Protocol::Ssh | Protocol::Telnet => {
                let host = settings
                    .host
                    .clone()
                    .filter(|h| !h.trim().is_empty())
                    .ok_or_else(|| invalid("`host` is required for ssh and telnet"))?;
                let port = settings
                    .port
                    .or(protocol.default_port())
                    .ok_or_else(|| invalid("`port` is required"))?;
                Target::Network {
                    host,
                    port,
                    username: settings.username.clone(),
                }
            }
            Protocol::Serial => {
                let port = settings
                    .serial_port
                    .clone()
                    .filter(|p| !p.trim().is_empty())
                    .ok_or_else(|| invalid("`serial_port` is required for serial"))?;
                let data_bits = settings.data_bits.unwrap_or(DEFAULT_DATA_BITS);
                if !(5..=8).contains(&data_bits) {
                    return Err(invalid("`data_bits` must be 5, 6, 7 or 8"));
                }
                let stop_bits = settings.stop_bits.unwrap_or(DEFAULT_STOP_BITS);
                if !(1..=2).contains(&stop_bits) {
                    return Err(invalid("`stop_bits` must be 1 or 2"));
                }
                let baud_rate = settings.baud_rate.unwrap_or(DEFAULT_BAUD_RATE);
                if baud_rate == 0 {
                    return Err(invalid("`baud_rate` must be above 0"));
                }
                Target::Serial(SerialLine {
                    port,
                    baud_rate,
                    data_bits,
                    parity: settings.parity.unwrap_or_default(),
                    stop_bits,
                    flow_control: settings.flow_control.unwrap_or_default(),
                })
            }
            Protocol::Local => Target::Local,
        };
        Ok(Session {
            name: name.into(),
            color: settings.color.clone().filter(|c| !c.trim().is_empty()),
            description: settings
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(str::to_string),
            folder,
            protocol,
            target,
            credential: settings.credential.clone().filter(|c| !c.trim().is_empty()),
            identity_file: settings.identity_file.as_deref().map(expand_tilde),
            save_password: settings.save_password,
            debug: settings.debug.unwrap_or(false),
            keepalive: match settings.keepalive.unwrap_or(DEFAULT_KEEPALIVE) {
                0 => None,
                secs => Some(std::time::Duration::from_secs(u64::from(secs))),
            },
            auto_reconnect: settings.auto_reconnect.unwrap_or(false),
            legacy_algorithms: settings.legacy_algorithms.unwrap_or(true),
            x11_forwarding: settings.x11_forwarding.unwrap_or(false),
            keywords: settings.keywords.clone().filter(|k| !k.trim().is_empty()),
            logon_script: settings
                .logon_script
                .clone()
                .filter(|k| !k.trim().is_empty()),
            login_command: settings
                .login_command
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty() && protocol == Protocol::Ssh)
                .map(str::to_string),
            anti_idle: settings.anti_idle(),
            scp_shell: settings
                .scp_shell
                .clone()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default")),
            jump_host: settings.jump_host.clone().filter(|j| !j.trim().is_empty()),
            triggers: settings.triggers.clone().unwrap_or_default(),
            tunnels: settings
                .forwards
                .iter()
                .flatten()
                .filter(|f| f.enabled)
                .enumerate()
                .map(|(i, f)| {
                    f.tunnel()
                        .map_err(|e| invalid(&format!("tunnel {}: {e}", i + 1)))
                })
                .collect::<Result<_, _>>()?,
            term_type: settings
                .terminal
                .term_type
                .clone()
                .unwrap_or_else(|| DEFAULT_TERM_TYPE.to_string()),
            scrollback: settings
                .terminal
                .scrollback
                .unwrap_or(DEFAULT_SCROLLBACK)
                .min(MAX_SCROLLBACK),
            font: settings
                .terminal
                .font
                .clone()
                .map(|f| f.trim().to_string())
                .filter(|f| !f.is_empty()),
            font_size: settings
                .terminal
                .font_size
                .unwrap_or(DEFAULT_FONT_SIZE)
                .clamp(*FONT_SIZES.start(), *FONT_SIZES.end()),
            cursor: settings.terminal.cursor.unwrap_or_default(),
            cursor_blink: settings.terminal.cursor_blink.unwrap_or(false),
            cursor_color: settings
                .terminal
                .cursor_color
                .as_deref()
                .and_then(parse_color),
            background: settings
                .terminal
                .background
                .as_deref()
                .and_then(parse_color),
            foreground: settings
                .terminal
                .foreground
                .as_deref()
                .and_then(parse_color),
            backspace: settings.terminal.backspace.unwrap_or_default(),
            log_enabled: settings.log.enabled.unwrap_or(true),
            log_path: settings.log.path.clone(),
            log_dir: settings.log.dir.as_deref().map(expand_tilde),
            log_timestamp: settings.log.timestamp.unwrap_or(false),
            log_timestamp_format: settings
                .log
                .timestamp_format
                .clone()
                .unwrap_or_else(|| DEFAULT_LOG_TIMESTAMP.into()),
            log_utc: settings.log.utc.unwrap_or(false),
            mcp_access: settings.mcp.access.unwrap_or_default(),
            mcp_block: settings
                .mcp
                .block
                .clone()
                .unwrap_or_else(|| DEFAULT_MCP_BLOCK.iter().map(|b| b.to_string()).collect()),
            path,
        })
    }

    /// Builds a session from a quick-connect string:
    /// `host`, `user@host`, `host:port`, `user@[::1]:2222`, `telnet://host`,
    /// or `serial://PORT[@BAUD]` (`serial:///dev/ttyUSB0@115200`, `serial://COM3`).
    /// A leading `-v` turns on [`Session::debug`], as with `ssh -v`.
    pub fn quick_connect(target: &str) -> Result<Session, String> {
        Self::quick_connect_with(target, &SessionSettings::default())
    }

    /// [`Session::quick_connect`] on top of `defaults` (the global
    /// settings): what the string gives (protocol, host, port, user, serial
    /// port and speed) wins, the rest (terminal, anti-idle, logging…) comes
    /// from `defaults`.
    pub fn quick_connect_with(target: &str, defaults: &SessionSettings) -> Result<Session, String> {
        let target = target.trim();
        if let Some(rest) = target
            .strip_prefix("-v ")
            .or_else(|| target.strip_prefix("-vvv "))
        {
            let mut session = Session::quick_connect_with(rest, defaults)?;
            session.debug = true;
            return Ok(session);
        }
        let (protocol, rest) = match target.split_once("://") {
            Some(("ssh", rest)) => (Protocol::Ssh, rest),
            Some(("telnet", rest)) => (Protocol::Telnet, rest),
            Some(("serial", rest)) => return Self::quick_serial(target, rest, defaults),
            Some((scheme, _)) => return Err(format!("unsupported protocol `{scheme}`")),
            None => (Protocol::Ssh, target),
        };
        let (username, hostport) = match rest.rsplit_once('@') {
            Some((u, h)) if !u.is_empty() => (Some(u.to_string()), h),
            Some((_, h)) => (None, h),
            None => (None, rest),
        };
        let (host, port) = if let Some(inner) = hostport.strip_prefix('[') {
            let (host, after) = inner
                .split_once(']')
                .ok_or("missing `]` after IPv6 address")?;
            let port = match after.strip_prefix(':') {
                Some(p) => Some(p),
                None if after.is_empty() => None,
                None => return Err(format!("unexpected `{after}` after `]`")),
            };
            (host, port)
        } else if hostport.matches(':').count() == 1 {
            let (h, p) = hostport.split_once(':').unwrap_or((hostport, ""));
            (h, Some(p))
        } else {
            // No colon, or a bare IPv6 address without brackets.
            (hostport, None)
        };
        if host.is_empty() || host.contains(char::is_whitespace) {
            return Err("enter a host, e.g. admin@10.0.0.1:22".into());
        }
        let port = match port {
            Some(p) => p
                .parse::<u16>()
                .map_err(|_| format!("invalid port `{p}`"))?,
            None => protocol.default_port().unwrap_or(22),
        };
        let settings = SessionSettings {
            protocol: Some(protocol),
            host: Some(host.to_string()),
            port: Some(port),
            username,
            ..SessionSettings::default()
        };
        Session::resolve(
            target,
            Vec::new(),
            PathBuf::new(),
            &defaults.overlay(&settings),
        )
        .map_err(|e| e.to_string())
    }

    fn quick_serial(
        target: &str,
        rest: &str,
        defaults: &SessionSettings,
    ) -> Result<Session, String> {
        let (port, baud) = match rest.rsplit_once('@') {
            Some((port, baud)) => {
                let baud = baud
                    .parse::<u32>()
                    .map_err(|_| format!("invalid baud rate `{baud}`"))?;
                (port, Some(baud))
            }
            None => (rest, None),
        };
        if port.is_empty() {
            return Err("enter a port, e.g. serial:///dev/ttyUSB0@9600 or serial://COM3".into());
        }
        let settings = SessionSettings {
            protocol: Some(Protocol::Serial),
            serial_port: Some(port.to_string()),
            baud_rate: baud,
            ..SessionSettings::default()
        };
        Session::resolve(
            target,
            Vec::new(),
            PathBuf::new(),
            &defaults.overlay(&settings),
        )
        .map_err(|e| e.to_string())
    }

    /// Keychain account for saved passwords (`user@host:port`), when the user is known.
    pub fn password_account(&self) -> Option<String> {
        match &self.target {
            Target::Network {
                host,
                port,
                username: Some(user),
            } => Some(format!("{user}@{host}:{port}")),
            _ => None,
        }
    }

    /// The keychain accounts (`user@host:port`) that may hold this
    /// session's saved password: its own, or with no user name set, those of
    /// `logins` (passwords saved for a user name typed at `login as:`) to its
    /// host and port.
    pub fn password_accounts(&self, logins: &std::collections::BTreeSet<String>) -> Vec<String> {
        match &self.target {
            Target::Network {
                host,
                port,
                username,
            } if username.as_deref().is_none_or(str::is_empty) => {
                let at = format!("@{host}:{port}");
                logins
                    .iter()
                    .filter(|a| a.ends_with(&at))
                    .cloned()
                    .collect()
            }
            _ => self.password_account().into_iter().collect(),
        }
    }

    /// Host name, serial port or `local`, as used in log file names.
    pub fn host_label(&self) -> &str {
        match &self.target {
            Target::Network { host, .. } => host,
            Target::Serial(line) => &line.port,
            Target::Local => "local",
        }
    }

    /// Log file for a connection starting at `now`. Relative names go in the
    /// session's log folder, by default `<config>/logs`.
    pub fn log_file(&self, config_dir: Option<&Path>, now: &(impl Datelike + Timelike)) -> PathBuf {
        let template = self.log_path.as_deref().unwrap_or(DEFAULT_LOG_TEMPLATE);
        let path = expand_log_template(template, &self.name, self.host_label(), now);
        if path.is_absolute() {
            return path;
        }
        let dir = match &self.log_dir {
            Some(dir) => dir.clone(),
            None => config_dir.map(|d| d.join(LOGS_DIR)).unwrap_or_default(),
        };
        dir.join(path)
    }

    /// Short description such as `admin@10.0.0.1:22` or `/dev/ttyUSB0 9600 8N1`.
    pub fn display_target(&self) -> String {
        match &self.target {
            Target::Network {
                host,
                port,
                username,
            } => {
                let user = username
                    .as_deref()
                    .map(|u| format!("{u}@"))
                    .unwrap_or_default();
                format!("{user}{host}:{port}")
            }
            Target::Serial(line) => line.to_string(),
            Target::Local => "local shell".to_string(),
        }
    }
}

/// A folder of the session tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    /// Directory on disk.
    pub dir: PathBuf,
    /// Folder names from the root to this folder (empty for the root).
    pub trail: Vec<String>,
    /// Settings this folder passes down: defaults plus every `folder.toml`
    /// from the root to here.
    pub settings: SessionSettings,
    /// Settings this folder receives from above (without its own `folder.toml`).
    pub inherited: SessionSettings,
    /// This folder's own settings (`folder.toml`).
    pub own: SessionSettings,
    pub folders: Vec<Folder>,
    pub sessions: Vec<Session>,
}

impl Folder {
    /// The folder at `trail` below this one (`[]` is this folder).
    pub fn find(&self, trail: &[String]) -> Option<&Folder> {
        match trail.split_first() {
            None => Some(self),
            Some((first, rest)) => self
                .folders
                .iter()
                .find(|f| f.name == *first)
                .and_then(|f| f.find(rest)),
        }
    }

    /// Number of sessions in this folder and below.
    pub fn session_count(&self) -> usize {
        self.all_sessions().len()
    }

    /// Paths of this folder and every folder below it, e.g. `["", "Cisco", "Cisco/Core"]`.
    pub fn folder_paths(&self) -> Vec<String> {
        fn walk(folder: &Folder, prefix: &str, out: &mut Vec<String>) {
            for f in &folder.folders {
                let path = if prefix.is_empty() {
                    f.name.clone()
                } else {
                    format!("{prefix}/{}", f.name)
                };
                out.push(path.clone());
                walk(f, &path, out);
            }
        }
        let mut out = vec![String::new()];
        walk(self, "", &mut out);
        out
    }

    /// Every session in this folder and below, depth first.
    pub fn all_sessions(&self) -> Vec<&Session> {
        let mut out: Vec<&Session> = self.sessions.iter().collect();
        for f in &self.folders {
            out.extend(f.all_sessions());
        }
        out
    }
}

/// The loaded session tree plus the files that could not be used.
#[derive(Debug, Default)]
pub struct SessionTree {
    pub root: Folder,
    pub errors: Vec<SessionError>,
}

impl SessionTree {
    /// Loads `<config>/defaults.toml` and the tree under `<config>/sessions`.
    /// A missing directory yields an empty tree; broken files land in `errors`.
    pub fn load(config_dir: &Path) -> SessionTree {
        let mut tree = SessionTree::default();
        let defaults_path = config_dir.join(DEFAULTS_FILE);
        let defaults = match read_settings_noting(&defaults_path, &mut tree.errors) {
            Ok(Some(s)) => s,
            Ok(None) => SessionSettings::default(),
            Err(e) => {
                tree.errors.push(e);
                SessionSettings::default()
            }
        };
        let sessions_dir = config_dir.join(SESSIONS_DIR);
        if sessions_dir.is_dir() {
            tree.root = load_folder(
                &sessions_dir,
                String::new(),
                &[],
                &defaults,
                &mut tree.errors,
            );
        } else {
            tree.root = Folder {
                dir: sessions_dir,
                settings: defaults.clone(),
                inherited: defaults,
                ..Folder::default()
            };
        }
        tree
    }
}

/// Reads the settings written in one file, without inheritance.
pub fn read_session_settings(path: &Path) -> Result<SessionSettings, SessionError> {
    Ok(read_settings(path)?.unwrap_or_default())
}

/// Checks a session or folder name for use as a file name.
/// Characters that cannot appear in session and folder names (they are file
/// names on every OS).
pub const FORBIDDEN_NAME_CHARS: &str = "/\\:*?\"<>|";

/// Removes the characters a name cannot have, e.g. while it is typed.
/// Returns true if anything was removed.
pub fn strip_forbidden(name: &mut String) -> bool {
    let before = name.len();
    name.retain(|c| !c.is_control() && !FORBIDDEN_NAME_CHARS.contains(c));
    name.len() != before
}

pub fn validate_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the name is empty".into());
    }
    if name.starts_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || FORBIDDEN_NAME_CHARS.contains(c))
    {
        return Err(format!("`{name}` cannot be used as a file name"));
    }
    if format!("{name}.toml") == FOLDER_FILE {
        return Err("`folder` is reserved for folder settings".into());
    }
    Ok(())
}

/// Writes a session file `<config>/sessions/<folder>/<name>.toml` and returns
/// its path. `folder` uses `/` between levels; `""` is the top level.
pub fn write_session(
    config_dir: &Path,
    folder: &str,
    name: &str,
    settings: &SessionSettings,
) -> Result<PathBuf, SessionError> {
    let name = name.trim();
    let mut dir = config_dir.join(SESSIONS_DIR);
    for part in folder.split('/').map(str::trim).filter(|p| !p.is_empty()) {
        validate_name(part).map_err(|reason| SessionError::Invalid {
            path: dir.join(part),
            reason,
        })?;
        dir.push(part);
    }
    let path = dir.join(format!("{name}.toml"));
    validate_name(name).map_err(|reason| SessionError::Invalid {
        path: path.clone(),
        reason,
    })?;
    fs::create_dir_all(&dir).map_err(|source| SessionError::Io {
        path: dir.clone(),
        source,
    })?;
    fs::write(&path, settings.to_toml()).map_err(|source| SessionError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

/// Changes some settings of the session file at `path`, keeping the rest.
pub fn update_session_file(
    path: &Path,
    change: impl FnOnce(&mut SessionSettings),
) -> Result<(), SessionError> {
    let mut settings = read_session_settings(path)?;
    change(&mut settings);
    fs::write(path, settings.to_toml()).map_err(|source| SessionError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Creates the folder `name` inside `parent` and returns its path.
pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf, SessionError> {
    let path = parent.join(name.trim());
    validate_name(name).map_err(|reason| SessionError::Invalid {
        path: path.clone(),
        reason,
    })?;
    if path.exists() {
        return Err(SessionError::Invalid {
            path,
            reason: "a folder with this name already exists".into(),
        });
    }
    fs::create_dir_all(&path).map_err(|source| SessionError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

/// Renames the folder at `dir` and returns its new path.
pub fn rename_folder(dir: &Path, new_name: &str) -> Result<PathBuf, SessionError> {
    let parent = dir.parent().unwrap_or(dir);
    let path = parent.join(new_name.trim());
    validate_name(new_name).map_err(|reason| SessionError::Invalid {
        path: path.clone(),
        reason,
    })?;
    if path == dir {
        return Ok(path);
    }
    // On macOS and Windows `GeoFibra` "exists" when `GeOFibra` does: that is
    // the same folder, and renaming it only changes the case.
    if path.exists() && !is_case_change(dir, &path) {
        return Err(SessionError::Invalid {
            path,
            reason: "a folder with this name already exists".into(),
        });
    }
    fs::rename(dir, &path).map_err(|source| SessionError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    Ok(path)
}

/// True if `to` names `from` with different letter case only, and no other
/// entry has exactly that name (so on a case-insensitive file system, `to`
/// "existing" is `from` itself).
fn is_case_change(from: &Path, to: &Path) -> bool {
    let (Some(a), Some(b)) = (from.file_name(), to.file_name()) else {
        return false;
    };
    if from.parent() != to.parent()
        || a == b
        || a.to_string_lossy().to_lowercase() != b.to_string_lossy().to_lowercase()
    {
        return false;
    }
    let Some(parent) = to.parent() else {
        return false;
    };
    // The real names on disk: is there an entry spelled exactly like `to`?
    !fs::read_dir(parent)
        .map(|entries| entries.flatten().any(|e| e.file_name() == b))
        .unwrap_or(false)
}

/// Saves a session edited in the GUI: `original` is its file before the
/// edit (`None` for a new session). Refuses to overwrite another session,
/// handles renames that only change letter case, and removes the old file
/// when the name or folder changed.
pub fn save_session(
    config_dir: &Path,
    folder: &str,
    name: &str,
    settings: &SessionSettings,
    original: Option<&Path>,
) -> Result<PathBuf, SessionError> {
    let name = name.trim();
    let mut dir = config_dir.join(SESSIONS_DIR);
    for part in folder.split('/').map(str::trim).filter(|p| !p.is_empty()) {
        dir.push(part);
    }
    let path = dir.join(format!("{name}.toml"));
    // Whether the old file is now the new one (same path, or renamed).
    let kept = match original {
        Some(original) if original == path => true,
        Some(original) if is_case_change(original, &path) => {
            fs::rename(original, &path).map_err(|source| SessionError::Io {
                path: original.to_path_buf(),
                source,
            })?;
            true
        }
        _ if path.exists() => {
            return Err(SessionError::Invalid {
                path,
                reason: "a session with this name already exists in that folder".into(),
            });
        }
        _ => false,
    };
    let written = write_session(config_dir, folder, name, settings)?;
    if let Some(original) = original
        && !kept
        && original.exists()
    {
        fs::remove_file(original).map_err(|source| SessionError::Io {
            path: original.to_path_buf(),
            source,
        })?;
    }
    Ok(written)
}

/// Names of the keyword sets in `<config>/keywords`, sorted.
pub fn keyword_sets(config_dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(config_dir.join(KEYWORDS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            (path.extension()? == "toml").then(|| path.file_stem()?.to_str().map(str::to_string))?
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

pub fn read_keyword_set(config_dir: &Path, name: &str) -> Result<KeywordSet, SessionError> {
    let path = config_dir.join(KEYWORDS_DIR).join(format!("{name}.toml"));
    let text = fs::read_to_string(&path).map_err(|source| SessionError::Io {
        path: path.clone(),
        source,
    })?;
    let (mut set, unknown) = from_toml_lenient::<KeywordSet>(&text)
        .map_err(|source| SessionError::Parse { path, source })?;
    set.unknown = unknown;
    Ok(set)
}

/// Writes `<config>/keywords/<name>.toml`, replacing a set of that name.
pub fn write_keyword_set(
    config_dir: &Path,
    name: &str,
    set: &KeywordSet,
) -> Result<PathBuf, SessionError> {
    let dir = config_dir.join(KEYWORDS_DIR);
    let path = dir.join(format!("{}.toml", name.trim()));
    validate_name(name).map_err(|reason| SessionError::Invalid {
        path: path.clone(),
        reason,
    })?;
    fs::create_dir_all(&dir).map_err(|source| SessionError::Io {
        path: dir.clone(),
        source,
    })?;
    let text = toml::to_string(set).unwrap_or_default();
    fs::write(&path, text).map_err(|source| SessionError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

/// Deletes `<config>/keywords/<name>.toml`. Sessions, folders and the
/// global settings that chose it no longer name it (they take what is
/// above them, as if they had never chosen one).
pub fn delete_keyword_set(config_dir: &Path, name: &str) -> Result<(), SessionError> {
    let path = config_dir.join(KEYWORDS_DIR).join(format!("{name}.toml"));
    fs::remove_file(&path).map_err(|source| SessionError::Io { path, source })?;
    rename_keyword_references(config_dir, name, None).map(|_| ())
}

/// The settings files (session, folder, global) that choose the keyword
/// set `name`.
pub fn keyword_set_users(config_dir: &Path, name: &str) -> Vec<PathBuf> {
    settings_files(config_dir)
        .into_iter()
        .filter(|path| {
            fs::read_to_string(path)
                .ok()
                .and_then(|text| toml::from_str::<toml::Table>(&text).ok())
                .and_then(|t| t.get("keywords")?.as_str().map(|k| k == name))
                .unwrap_or(false)
        })
        .collect()
}

/// Points the files that choose the keyword set `old` at `new` (after a
/// rename), or at none (`None`, after it was deleted). Returns how many
/// files changed.
pub fn rename_keyword_references(
    config_dir: &Path,
    old: &str,
    new: Option<&str>,
) -> Result<usize, SessionError> {
    let files = keyword_set_users(config_dir, old);
    for path in &files {
        let io = |source| SessionError::Io {
            path: path.clone(),
            source,
        };
        let text = fs::read_to_string(path).map_err(io)?;
        let Ok(mut table) = toml::from_str::<toml::Table>(&text) else {
            continue;
        };
        match new {
            Some(new) => table.insert("keywords".into(), toml::Value::String(new.into())),
            None => table.remove("keywords"),
        };
        fs::write(path, toml::to_string(&table).unwrap_or_default()).map_err(io)?;
    }
    Ok(files.len())
}

/// The global settings and every session and folder file.
fn settings_files(config_dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "toml") {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    let defaults = config_dir.join(DEFAULTS_FILE);
    if defaults.is_file() {
        found.push(defaults);
    }
    walk(&config_dir.join(SESSIONS_DIR), &mut found);
    found
}

/// Deletes the folder at `dir` with everything in it.
pub fn delete_folder(dir: &Path) -> Result<(), SessionError> {
    fs::remove_dir_all(dir).map_err(|source| SessionError::Io {
        path: dir.to_path_buf(),
        source,
    })
}

/// Deletes the folder `dir` but keeps what is in it: its sessions and
/// subfolders move up into the folder above. They keep this folder's
/// settings, written into each of them where they set nothing of their own,
/// so they connect as before. Nothing moves if a name is taken above.
/// Returns how many sessions and folders moved.
pub fn dissolve_folder(dir: &Path) -> Result<Dissolved, SessionError> {
    let invalid = |path: &Path, reason: String| SessionError::Invalid {
        path: path.to_path_buf(),
        reason,
    };
    let io = |path: &Path| {
        let path = path.to_path_buf();
        move |source| SessionError::Io { path, source }
    };
    let parent = dir
        .parent()
        .ok_or_else(|| invalid(dir, "not a folder".into()))?;
    let mut own = read_session_settings(&dir.join(FOLDER_FILE))?;
    // The folder's colour and description go with it.
    own.color = None;
    own.description = None;
    let mut items = Vec::new();
    let mut renamed = Vec::new();
    let mut taken = std::collections::HashSet::new();
    for entry in fs::read_dir(dir).map_err(io(dir))?.flatten() {
        let name = entry.file_name();
        if name == FOLDER_FILE {
            continue;
        }
        let from = entry.path();
        // A name already above: this one takes " (2)", " (3)"…
        let (stem, ext) = if from.is_dir() {
            (name.to_string_lossy().into_owned(), String::new())
        } else {
            let path = Path::new(&name);
            (
                path.file_stem()
                    .unwrap_or(&name)
                    .to_string_lossy()
                    .into_owned(),
                path.extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default(),
            )
        };
        let mut target = parent.join(&name);
        let mut n = 2;
        while target.exists() || taken.contains(&target) {
            target = parent.join(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        if n > 2 {
            renamed.push((stem.clone(), format!("{stem} ({})", n - 1)));
        }
        taken.insert(target.clone());
        items.push((from, target));
    }
    let keep_settings = own != SessionSettings::default();
    for (from, to) in &items {
        if keep_settings {
            if from.is_dir() {
                let sub = read_session_settings(&from.join(FOLDER_FILE))?;
                write_folder_settings(from, &own.overlay(&sub))?;
            } else if from.extension().is_some_and(|e| e == "toml") {
                let session = read_session_settings(from)?;
                fs::write(from, own.overlay(&session).to_toml()).map_err(io(from))?;
            }
        }
        fs::rename(from, to).map_err(io(from))?;
    }
    fs::remove_dir_all(dir).map_err(io(dir))?;
    Ok(Dissolved {
        moved: items.len(),
        renamed,
    })
}

/// What [`dissolve_folder`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dissolved {
    /// Sessions and folders moved up.
    pub moved: usize,
    /// Those whose name was taken above: old and new name.
    pub renamed: Vec<(String, String)>,
}

impl Dissolved {
    /// "; X became X (2)" for a notice, empty when nothing was renamed.
    pub fn renames(&self) -> String {
        if self.renamed.is_empty() {
            return String::new();
        }
        let list: Vec<String> = self
            .renamed
            .iter()
            .map(|(old, new)| format!("“{old}” became “{new}”"))
            .collect();
        format!("; names taken above: {}", list.join(", "))
    }
}

/// Sets the colour of the folder `dir` in the session list (`#rrggbb`), or
/// takes it away; its other settings stay.
pub fn set_folder_color(dir: &Path, color: Option<&str>) -> Result<(), SessionError> {
    let mut own = read_session_settings(&dir.join(FOLDER_FILE))?;
    own.color = color.map(str::to_string);
    write_folder_settings(dir, &own)
}

/// Sets the colour of the session's icon in the session list (`#rrggbb`),
/// or takes it away; its other settings stay.
pub fn set_session_color(path: &Path, color: Option<&str>) -> Result<(), SessionError> {
    let mut own = read_session_settings(path)?;
    own.color = color.map(str::to_string);
    fs::write(path, own.to_toml()).map_err(|source| SessionError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Writes a folder's own settings (`folder.toml`); empty settings remove the file.
pub fn write_folder_settings(dir: &Path, settings: &SessionSettings) -> Result<(), SessionError> {
    let path = dir.join(FOLDER_FILE);
    let io = |source| SessionError::Io {
        path: path.clone(),
        source,
    };
    if *settings == SessionSettings::default() {
        match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
            _ => Ok(()),
        }
    } else {
        fs::create_dir_all(dir).map_err(|source| SessionError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        fs::write(&path, settings.to_toml()).map_err(io)
    }
}

/// Before the global defaults change, keeps the old value in the sessions that
/// take it from the global defaults (neither the session nor a folder above
/// it sets the field): for each key in `keys`, writes `old_global`'s value (or
/// the built-in one) into those session files. Returns how many files changed
/// and how many sessions could not keep a value (fields with no written form,
/// such as an unset user name, which is asked at login).
pub fn keep_old_defaults(
    config_dir: &Path,
    old_global: &SessionSettings,
    keys: &[&str],
) -> Result<(usize, usize), SessionError> {
    fn walk(
        folder: &Folder,
        set_above: &[&str],
        old_global: &SessionSettings,
        keys: &[&str],
        counts: &mut (usize, usize),
    ) -> Result<(), SessionError> {
        // Keys a folder on the way down already sets are not global for its sessions.
        let mut set_here: Vec<&str> = set_above.to_vec();
        for key in keys {
            if folder.own.field_text(key).is_some() {
                set_here.push(key);
            }
        }
        for session in &folder.sessions {
            let mut own = read_session_settings(&session.path)?;
            let mut changed = false;
            for key in keys {
                if set_here.contains(key) || own.field_text(key).is_some() {
                    continue;
                }
                let value = if old_global.field_text(key).is_some() {
                    Some(old_global.clone())
                } else {
                    SessionSettings::builtin(key, session.protocol)
                };
                match value {
                    Some(v) => {
                        own.copy_field(&v, key);
                        changed = true;
                    }
                    None => counts.1 += 1,
                }
            }
            if changed {
                fs::write(&session.path, own.to_toml()).map_err(|source| SessionError::Io {
                    path: session.path.clone(),
                    source,
                })?;
                counts.0 += 1;
            }
        }
        for f in &folder.folders {
            walk(f, &set_here, old_global, keys, counts)?;
        }
        Ok(())
    }
    let tree = SessionTree::load(config_dir);
    let mut counts = (0, 0);
    walk(&tree.root, &[], old_global, keys, &mut counts)?;
    Ok(counts)
}

/// Drops `keys` from every folder's and session's own settings, so they all
/// follow the global value. The session's address (`protocol`, `host`) is
/// never touched. Returns how many files changed.
pub fn clear_overrides(config_dir: &Path, keys: &[&str]) -> Result<usize, SessionError> {
    fn walk(folder: &Folder, keys: &[&str], changed: &mut usize) -> Result<(), SessionError> {
        let unset = SessionSettings::default();
        let clear = |own: &mut SessionSettings| {
            let mut any = false;
            for key in keys {
                if matches!(*key, "protocol" | "host") || own.field_text(key).is_none() {
                    continue;
                }
                own.copy_field(&unset, key);
                any = true;
            }
            any
        };
        if !folder.trail.is_empty() {
            let mut own = folder.own.clone();
            if clear(&mut own) {
                write_folder_settings(&folder.dir, &own)?;
                *changed += 1;
            }
        }
        for session in &folder.sessions {
            let mut own = read_session_settings(&session.path)?;
            if clear(&mut own) {
                fs::write(&session.path, own.to_toml()).map_err(|source| SessionError::Io {
                    path: session.path.clone(),
                    source,
                })?;
                *changed += 1;
            }
        }
        for f in &folder.folders {
            walk(f, keys, changed)?;
        }
        Ok(())
    }
    let tree = SessionTree::load(config_dir);
    let mut changed = 0;
    walk(&tree.root, keys, &mut changed)?;
    Ok(changed)
}

/// Moves a session file into `folder_dir` and returns its new path.
pub fn move_session(path: &Path, folder_dir: &Path) -> Result<PathBuf, SessionError> {
    let file_name = path.file_name().ok_or_else(|| SessionError::Invalid {
        path: path.to_path_buf(),
        reason: "not a session file".into(),
    })?;
    let target = folder_dir.join(file_name);
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        return Err(SessionError::Invalid {
            path: target,
            reason: "a session with this name already exists there".into(),
        });
    }
    fs::create_dir_all(folder_dir).map_err(|source| SessionError::Io {
        path: folder_dir.to_path_buf(),
        source,
    })?;
    fs::rename(path, &target).map_err(|source| SessionError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(target)
}

/// Moves the folder `dir` (with its sessions and subfolders) into
/// `into`. Returns its new path.
pub fn move_folder(dir: &Path, into: &Path) -> Result<PathBuf, SessionError> {
    let invalid = |path: &Path, reason: &str| SessionError::Invalid {
        path: path.to_path_buf(),
        reason: reason.into(),
    };
    let name = dir
        .file_name()
        .ok_or_else(|| invalid(dir, "not a folder"))?;
    let target = into.join(name);
    if target == dir {
        return Ok(target);
    }
    if into.starts_with(dir) {
        return Err(invalid(into, "a folder cannot go inside itself"));
    }
    if target.exists() {
        return Err(invalid(
            &target,
            "a folder with this name already exists there",
        ));
    }
    fs::create_dir_all(into).map_err(|source| SessionError::Io {
        path: into.to_path_buf(),
        source,
    })?;
    fs::rename(dir, &target).map_err(|source| SessionError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    Ok(target)
}

/// Writes the global defaults (`<config>/defaults.toml`).
pub fn write_defaults(config_dir: &Path, settings: &SessionSettings) -> Result<(), SessionError> {
    let path = config_dir.join(DEFAULTS_FILE);
    fs::create_dir_all(config_dir).map_err(|source| SessionError::Io {
        path: config_dir.to_path_buf(),
        source,
    })?;
    fs::write(&path, settings.to_toml()).map_err(|source| SessionError::Io { path, source })
}

/// The configuration directory: `$PRZMTERM_HOME`, else a portable copy's
/// own (beside it), else the folder chosen in PrzmTerm, else the OS config
/// dir (see [`location`]).
pub fn default_config_dir() -> Option<PathBuf> {
    location::env_dir()
        .or_else(location::portable_dir)
        .or_else(|| location::standard_dir().map(|d| location::resolve(&d)))
}

/// Expands a log file name template:
///
/// | Code | Meaning |
/// | --- | --- |
/// | `%S` | session name |
/// | `%H` | host (or serial port) |
/// | `%Y` `%M` `%D` | year, month, day |
/// | `%h` `%m` `%s` | hour, minute, second |
/// | `%%` | a literal `%` |
///
/// Characters that are not valid in file names are replaced with `_` in the
/// session name and host. A leading `~` is expanded.
pub fn expand_log_template(
    template: &str,
    session: &str,
    host: &str,
    now: &(impl Datelike + Timelike),
) -> PathBuf {
    let safe = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_control() || "/\\:*?\"<>|".contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect()
    };
    let mut out = String::new();
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('S') => out.push_str(&safe(session)),
            Some('H') => out.push_str(&safe(host)),
            Some('Y') => out.push_str(&format!("{:04}", now.year())),
            Some('M') => out.push_str(&format!("{:02}", now.month())),
            Some('D') => out.push_str(&format!("{:02}", now.day())),
            Some('h') => out.push_str(&format!("{:02}", now.hour())),
            Some('m') => out.push_str(&format!("{:02}", now.minute())),
            Some('s') => out.push_str(&format!("{:02}", now.second())),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    expand_tilde(&out)
}

/// Expands a leading `~` or `~/` to the home directory.
pub fn expand_tilde(path: &str) -> PathBuf {
    match (path.strip_prefix('~'), dirs::home_dir()) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(path),
    }
}

fn read_settings(path: &Path) -> Result<Option<SessionSettings>, SessionError> {
    read_settings_noting(path, &mut Vec::new())
}

/// [`read_settings`], noting keys it did not know in `notes`.
fn read_settings_noting(
    path: &Path,
    notes: &mut Vec<SessionError>,
) -> Result<Option<SessionSettings>, SessionError> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(SessionError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let (settings, unknown) =
        from_toml_lenient::<SessionSettings>(&text).map_err(|source| SessionError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
    if !unknown.is_empty() {
        notes.push(SessionError::Unknown {
            path: path.to_path_buf(),
            keys: unknown,
        });
    }
    Ok(Some(settings))
}

/// Loads a folder that inherits `inherited` from above.
fn load_folder(
    dir: &Path,
    name: String,
    parents: &[String],
    inherited: &SessionSettings,
    errors: &mut Vec<SessionError>,
) -> Folder {
    let own = match read_settings_noting(&dir.join(FOLDER_FILE), errors) {
        Ok(own) => own.unwrap_or_default(),
        Err(e) => {
            errors.push(e);
            SessionSettings::default()
        }
    };
    let settings = inherited.overlay(&own);
    let mut trail = parents.to_vec();
    if !name.is_empty() {
        trail.push(name.clone());
    }

    let mut entries: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).collect(),
        Err(source) => {
            errors.push(SessionError::Io {
                path: dir.to_path_buf(),
                source,
            });
            Vec::new()
        }
    };
    entries.sort();

    let mut folder = Folder {
        name,
        dir: dir.to_path_buf(),
        trail: trail.clone(),
        settings: settings.clone(),
        inherited: inherited.clone(),
        own,
        ..Folder::default()
    };
    for path in entries {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if file_name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            folder.folders.push(load_folder(
                &path,
                file_name.to_string(),
                &trail,
                &settings,
                errors,
            ));
        } else if file_name != FOLDER_FILE && path.extension().is_some_and(|e| e == "toml") {
            let session_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let result = read_settings_noting(&path, errors).and_then(|own| {
                let merged = settings.overlay(&own.unwrap_or_default());
                Session::resolve(session_name, trail.clone(), &path, &merged)
            });
            match result {
                Ok(s) => folder.sessions.push(s),
                Err(e) => errors.push(e),
            }
        }
    }
    folder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_saved_with_a_scrollback_above_the_most_keeps_the_most() {
        let mut settings = SessionSettings {
            host: Some("192.0.2.1".into()),
            ..SessionSettings::default()
        };
        settings.terminal.scrollback = Some(999_999_999);
        let s = Session::resolve("big", vec![], "big.toml", &settings).unwrap();
        assert_eq!(s.scrollback, MAX_SCROLLBACK);
        settings.terminal.scrollback = Some(500);
        let s = Session::resolve("small", vec![], "small.toml", &settings).unwrap();
        assert_eq!(s.scrollback, 500);
    }

    #[test]
    fn colors_as_text() {
        assert_eq!(parse_color("#6ec8ff"), Some([0x6e, 0xc8, 0xff]));
        assert_eq!(parse_color("FF0000"), Some([255, 0, 0]));
        assert_eq!(parse_color("#fff"), None);
        assert_eq!(parse_color(""), None);
        assert_eq!(color_text([0x6e, 0xc8, 0xff]), "#6ec8ff");
    }

    #[test]
    fn deleting_or_renaming_a_keyword_set_updates_who_chose_it() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let set = KeywordSet::default();
        write_keyword_set(dir, "Cores", &set).unwrap();
        write_keyword_set(dir, "Other", &set).unwrap();
        write(dir, DEFAULTS_FILE, "keywords = \"Cores\"\n");
        write(dir, "sessions/Lab/folder.toml", "keywords = \"Cores\"\n");
        write(
            dir,
            "sessions/Lab/r1.toml",
            "host = \"10.0.0.1\"\nkeywords = \"Cores\"\n",
        );
        write(
            dir,
            "sessions/r2.toml",
            "host = \"10.0.0.2\"\nkeywords = \"Other\"\n",
        );
        assert_eq!(keyword_set_users(dir, "Cores").len(), 3);

        assert_eq!(
            rename_keyword_references(dir, "Cores", Some("Core")).unwrap(),
            3
        );
        assert!(keyword_set_users(dir, "Cores").is_empty());
        assert_eq!(keyword_set_users(dir, "Core").len(), 3);

        write_keyword_set(dir, "Core", &set).unwrap();
        delete_keyword_set(dir, "Core").unwrap();
        assert!(keyword_set_users(dir, "Core").is_empty());
        let r1 = std::fs::read_to_string(dir.join("sessions/Lab/r1.toml")).unwrap();
        assert!(r1.contains("10.0.0.1") && !r1.contains("keywords"), "{r1}");
        assert_eq!(keyword_set_users(dir, "Other").len(), 1, "others untouched");
        let tree = SessionTree::load(dir);
        let r1 = tree
            .root
            .all_sessions()
            .into_iter()
            .find(|s| s.name == "r1")
            .cloned();
        assert_eq!(r1.unwrap().keywords, None);
    }

    #[test]
    fn backspace_inherits() {
        let defaults =
            SessionSettings::from_toml("[terminal]\nbackspace = \"backspace\"\n").unwrap();
        let both = defaults.overlay(&SessionSettings::default());
        assert_eq!(both.terminal.backspace, Some(Backspace::Backspace));
        assert_eq!(Backspace::Backspace.byte(), 0x08);
        assert!(both.to_toml().contains("backspace = \"backspace\""));
        let mine = SessionSettings::from_toml("[terminal]\nbackspace = \"delete\"\n").unwrap();
        assert_eq!(
            defaults.overlay(&mine).terminal.backspace,
            Some(Backspace::Delete)
        );
    }

    fn write(dir: &Path, rel: &str, text: &str) {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn overlay_prefers_the_upper_layer() {
        let base = SessionSettings::from_toml("username = 'admin'\nport = 2222").unwrap();
        let over = SessionSettings::from_toml("port = 22\n[terminal]\nscrollback = 500").unwrap();
        let merged = base.overlay(&over);
        assert_eq!(merged.username.as_deref(), Some("admin"));
        assert_eq!(merged.port, Some(22));
        assert_eq!(merged.terminal.scrollback, Some(500));
    }

    #[test]
    fn quick_connect_takes_the_global_settings() {
        let defaults = SessionSettings {
            username: Some("admin".into()),
            port: Some(2222),
            anti_idle: Some("#".into()),
            anti_idle_interval: Some(30),
            ..SessionSettings::default()
        };
        // Not the port: it belongs to the protocol typed (or SSH).
        let s = Session::quick_connect_with("10.0.0.1", &defaults).unwrap();
        assert_eq!(s.display_target(), "admin@10.0.0.1:22");
        assert_eq!(
            s.anti_idle,
            Some(("#".into(), std::time::Duration::from_secs(30)))
        );
        // What is typed wins.
        let s = Session::quick_connect_with("-v root@10.0.0.1:22", &defaults).unwrap();
        assert_eq!(s.display_target(), "root@10.0.0.1:22");
        assert!(s.debug && s.anti_idle.is_some());
    }

    #[test]
    fn quick_connect_forms() {
        let t = |s: &str| Session::quick_connect(s).map(|s| (s.protocol, s.display_target()));
        assert_eq!(t("10.0.0.1"), Ok((Protocol::Ssh, "10.0.0.1:22".into())));
        assert_eq!(
            t("admin@sw1:2222"),
            Ok((Protocol::Ssh, "admin@sw1:2222".into()))
        );
        assert_eq!(t("a@b@host"), Ok((Protocol::Ssh, "a@b@host:22".into())));
        assert_eq!(t("u@[::1]:2200"), Ok((Protocol::Ssh, "u@::1:2200".into())));
        assert_eq!(t("fe80::1"), Ok((Protocol::Ssh, "fe80::1:22".into())));
        assert_eq!(t("telnet://rtr"), Ok((Protocol::Telnet, "rtr:23".into())));
        assert_eq!(
            t("serial:///dev/ttyUSB0@115200"),
            Ok((Protocol::Serial, "/dev/ttyUSB0 115200 8N1".into()))
        );
        assert_eq!(
            t("serial://COM3"),
            Ok((Protocol::Serial, "COM3 9600 8N1".into()))
        );
        assert!(t("serial://COM3@fast").is_err());
        let debug = Session::quick_connect("-v admin@sw1").unwrap();
        assert!(debug.debug);
        assert_eq!(debug.display_target(), "admin@sw1:22");
        assert!(!Session::quick_connect("admin@sw1").unwrap().debug);
        assert!(t("serial://").is_err());
        assert!(t("host:99999").is_err());
        assert!(t("").is_err());
        assert!(t("ftp://x").is_err());
    }

    #[test]
    fn identity_file_expands_tilde() {
        let s = SessionSettings::from_toml("host = 'h'\nidentity_file = '~/.ssh/lab'").unwrap();
        let session = Session::resolve("h", vec![], "h.toml", &s).unwrap();
        let expected = dirs::home_dir().unwrap().join(".ssh/lab");
        assert_eq!(session.identity_file, Some(expected));
        assert_eq!(expand_tilde("/abs"), PathBuf::from("/abs"));
        assert_eq!(expand_tilde("~user/x"), PathBuf::from("~user/x"));
    }

    #[test]
    fn log_templates() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 7)
            .unwrap()
            .and_hms_opt(9, 5, 2)
            .unwrap();
        assert_eq!(
            expand_log_template(
                "/var/log/%S_%H_%Y%M%D-%h%m%s.log",
                "core/sw:1",
                "10.0.0.1",
                &now
            ),
            PathBuf::from("/var/log/core_sw_1_10.0.0.1_20260307-090502.log")
        );
        assert_eq!(
            expand_log_template("100%%-%x", "s", "h", &now),
            PathBuf::from("100%-%x")
        );

        let s = Session::quick_connect("admin@rtr").unwrap();
        let file = s.log_file(Some(Path::new("/cfg")), &now);
        assert_eq!(
            file,
            PathBuf::from("/cfg/logs/admin@rtr-20260307-090502.log")
        );
    }

    #[test]
    fn writes_only_the_keys_that_are_set() {
        let tmp = tempfile::tempdir().unwrap();
        let settings = SessionSettings {
            host: Some("10.0.0.9".into()),
            save_password: Some(false),
            log: LogSettings {
                enabled: Some(true),
                ..LogSettings::default()
            },
            ..SessionSettings::default()
        };
        let path = write_session(tmp.path(), "Lab/Core", "sw9", &settings).unwrap();
        assert_eq!(path, tmp.path().join("sessions/Lab/Core/sw9.toml"));
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "host = \"10.0.0.9\"\nsave_password = false\n\n[log]\nenabled = true\n"
        );
        assert_eq!(read_session_settings(&path).unwrap(), settings);

        let tree = SessionTree::load(tmp.path());
        assert_eq!(tree.root.folder_paths(), vec!["", "Lab", "Lab/Core"]);
        assert!(write_session(tmp.path(), "", "a/b", &settings).is_err());
        assert!(write_session(tmp.path(), "", "folder", &settings).is_err());
        assert!(write_session(tmp.path(), "../x", "ok", &settings).is_err());
    }

    #[test]
    fn folder_operations_and_effective_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "defaults.toml", "username = 'root'");
        let lab = create_folder(&dir.join(SESSIONS_DIR), "Lab").unwrap();
        assert!(create_folder(&dir.join(SESSIONS_DIR), "Lab").is_err());
        let core = create_folder(&lab, "Core").unwrap();
        write_folder_settings(&lab, &SessionSettings::from_toml("port = 2222").unwrap()).unwrap();
        write(dir, "sessions/Lab/Core/sw.toml", "host = 'sw'");

        let tree = SessionTree::load(dir);
        let core_folder = tree.root.find(&["Lab".into(), "Core".into()]).unwrap();
        assert_eq!(core_folder.dir, core);
        assert_eq!(
            core_folder.trail,
            vec!["Lab".to_string(), "Core".to_string()]
        );
        assert_eq!(core_folder.settings.port, Some(2222));
        assert_eq!(core_folder.settings.username.as_deref(), Some("root"));
        let lab_folder = tree.root.find(&["Lab".into()]).unwrap();
        assert_eq!(
            lab_folder.inherited.port, None,
            "own folder.toml not inherited"
        );
        assert_eq!(lab_folder.session_count(), 1);

        let renamed = rename_folder(&lab, "Datacenter").unwrap();
        let tree = SessionTree::load(dir);
        let sw = tree.root.all_sessions()[0];
        assert_eq!(
            sw.folder,
            vec!["Datacenter".to_string(), "Core".to_string()]
        );
        assert_eq!(sw.display_target(), "root@sw:2222");

        write_folder_settings(&renamed, &SessionSettings::default()).unwrap();
        assert!(!renamed.join(FOLDER_FILE).exists());
        delete_folder(&renamed).unwrap();
        assert!(SessionTree::load(dir).root.all_sessions().is_empty());
    }

    #[test]
    fn keep_old_defaults_pins_only_sessions_that_inherit_from_global() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "defaults.toml", "port = 2200");
        write(dir, "sessions/a.toml", "host = 'a'");
        write(dir, "sessions/b.toml", "host = 'b'\nport = 9");
        write(dir, "sessions/Lab/folder.toml", "port = 2222");
        write(dir, "sessions/Lab/c.toml", "host = 'c'");

        let old = read_session_settings(&dir.join(DEFAULTS_FILE)).unwrap();
        let new = SessionSettings::from_toml("port = 22\nusername = 'ops'").unwrap();
        let keys = old.changed_fields(&new);
        assert_eq!(keys, vec!["port", "username"]);
        let (changed, skipped) = keep_old_defaults(dir, &old, &keys).unwrap();
        write_defaults(dir, &new).unwrap();
        assert_eq!(changed, 1, "only a.toml takes the port from global");
        assert_eq!(skipped, 3, "an unset user name cannot be written down");

        let tree = SessionTree::load(dir);
        let target = |n: &str| {
            tree.root
                .all_sessions()
                .into_iter()
                .find(|s| s.name == n)
                .unwrap()
                .display_target()
        };
        assert_eq!(
            target("a"),
            "ops@a:2200",
            "kept the old port, got the new user"
        );
        assert_eq!(target("b"), "ops@b:9");
        assert_eq!(target("c"), "ops@c:2222");
    }

    #[test]
    fn terminal_colors_come_from_defaults_folders_and_sessions() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "defaults.toml", "[terminal]\nbackground = '#ffffff'");
        write(dir, "sessions/a.toml", "host = 'a'");
        write(
            dir,
            "sessions/b.toml",
            "host = 'b'\n[terminal]\nbackground = '#000000'\nforeground = '#00ff00'",
        );
        let tree = SessionTree::load(dir);
        let find = |n: &str| {
            tree.root
                .all_sessions()
                .into_iter()
                .find(|s| s.name == n)
                .unwrap()
                .clone()
        };
        assert_eq!(find("a").background, Some([255, 255, 255]));
        assert_eq!(find("a").foreground, None);
        assert_eq!(find("b").background, Some([0, 0, 0]));
        assert_eq!(find("b").foreground, Some([0, 255, 0]));
    }

    #[test]
    fn clear_overrides_makes_every_session_follow_global() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "defaults.toml", "port = 2200");
        write(dir, "sessions/a.toml", "host = 'a'");
        write(
            dir,
            "sessions/b.toml",
            "host = 'b'\nport = 9\nusername = 'me'",
        );
        write(dir, "sessions/Lab/folder.toml", "port = 2222");
        write(dir, "sessions/Lab/c.toml", "host = 'c'");

        let new = SessionSettings::from_toml("port = 22").unwrap();
        assert_eq!(clear_overrides(dir, &["port", "host"]).unwrap(), 2);
        write_defaults(dir, &new).unwrap();
        assert!(!dir.join("sessions/Lab").join(FOLDER_FILE).exists());

        let tree = SessionTree::load(dir);
        let target = |n: &str| {
            tree.root
                .all_sessions()
                .into_iter()
                .find(|s| s.name == n)
                .unwrap()
                .display_target()
        };
        assert_eq!(target("a"), "a:22");
        assert_eq!(target("b"), "me@b:22", "keeps its host and user");
        assert_eq!(target("c"), "c:22");
    }

    #[test]
    fn a_session_has_a_colour_of_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "sessions/Lab/folder.toml", "color = '#46a758'");
        write(dir, "sessions/Lab/r1.toml", "host = 'r1'\nport = 2222");
        let session = |dir: &Path| {
            let tree = SessionTree::load(dir);
            tree.root
                .all_sessions()
                .into_iter()
                .find(|s| s.name == "r1")
                .cloned()
                .unwrap()
        };
        assert_eq!(session(dir).color, None, "not the folder's");
        let path = dir.join("sessions/Lab/r1.toml");
        set_session_color(&path, Some("#e5484d")).unwrap();
        let r1 = session(dir);
        assert_eq!(r1.color.as_deref(), Some("#e5484d"));
        assert_eq!(r1.display_target(), "r1:2222", "the rest kept");
        set_session_color(&path, None).unwrap();
        assert_eq!(session(dir).color, None);
    }

    #[test]
    fn a_folder_colour_is_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "sessions/Lab/folder.toml", "username = 'ops'");
        write(dir, "sessions/Lab/Core/r1.toml", "host = 'r1'");
        let lab = dir.join("sessions/Lab");
        set_folder_color(&lab, Some("#46a758")).unwrap();
        let tree = SessionTree::load(dir);
        let lab_folder = &tree.root.folders[0];
        assert_eq!(lab_folder.own.color.as_deref(), Some("#46a758"));
        assert_eq!(lab_folder.own.username.as_deref(), Some("ops"), "kept");
        assert_eq!(lab_folder.folders[0].own.color, None);
        assert_eq!(lab_folder.folders[0].settings.color, None, "not inherited");
        set_folder_color(&lab, None).unwrap();
        let text = std::fs::read_to_string(lab.join(FOLDER_FILE)).unwrap();
        assert!(!text.contains("color"), "{text}");
    }

    #[test]
    fn dissolving_a_folder_moves_its_contents_up_with_its_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(
            dir,
            "sessions/Lab/folder.toml",
            "username = 'ops'\nport = 2222",
        );
        write(dir, "sessions/Lab/r1.toml", "host = 'r1'");
        write(
            dir,
            "sessions/Lab/r2.toml",
            "host = 'r2'\nusername = 'admin'",
        );
        write(dir, "sessions/Lab/Core/folder.toml", "port = 22");
        write(dir, "sessions/Lab/Core/c1.toml", "host = 'c1'");
        let sessions = dir.join(SESSIONS_DIR);
        let done = dissolve_folder(&sessions.join("Lab")).unwrap();
        assert_eq!((done.moved, done.renamed.len()), (3, 0));
        assert_eq!(done.renames(), "");
        assert!(!sessions.join("Lab").exists());
        let r1 = read_session_settings(&sessions.join("r1.toml")).unwrap();
        assert_eq!(
            (r1.host.as_deref(), r1.username.as_deref(), r1.port),
            (Some("r1"), Some("ops"), Some(2222))
        );
        let r2 = read_session_settings(&sessions.join("r2.toml")).unwrap();
        assert_eq!(r2.username.as_deref(), Some("admin"), "its own value stays");
        let core = read_session_settings(&sessions.join("Core").join(FOLDER_FILE)).unwrap();
        assert_eq!(
            (core.username.as_deref(), core.port),
            (Some("ops"), Some(22))
        );
        assert!(sessions.join("Core/c1.toml").is_file());

        // Names taken above: renamed, the ones there kept.
        write(dir, "sessions/Edge/r1.toml", "host = 'other'");
        write(dir, "sessions/Edge/10.0.0.1.toml", "host = '10.0.0.1'");
        write(dir, "sessions/10.0.0.1.toml", "host = 'mine'");
        write(dir, "sessions/10.0.0.1 (2).toml", "host = 'mine too'");
        write(dir, "sessions/Edge/Core/folder.toml", "");
        write(dir, "sessions/Edge/e1.toml", "host = 'e1'");
        let done = dissolve_folder(&sessions.join("Edge")).unwrap();
        assert_eq!(done.moved, 4);
        let mut renamed = done.renamed.clone();
        renamed.sort();
        assert_eq!(
            renamed,
            [
                ("10.0.0.1".to_string(), "10.0.0.1 (3)".to_string()),
                ("Core".to_string(), "Core (2)".to_string()),
                ("r1".to_string(), "r1 (2)".to_string()),
            ]
        );
        assert!(done.renames().contains("“r1” became “r1 (2)”"));
        let host = |f: &str| read_session_settings(&sessions.join(f)).unwrap().host;
        assert_eq!(
            host("r1.toml").as_deref(),
            Some("r1"),
            "the one above stays"
        );
        assert_eq!(host("r1 (2).toml").as_deref(), Some("other"));
        assert_eq!(host("10.0.0.1.toml").as_deref(), Some("mine"));
        assert_eq!(host("10.0.0.1 (3).toml").as_deref(), Some("10.0.0.1"));
        assert!(sessions.join("Core (2)").is_dir());
        assert!(sessions.join("e1.toml").is_file());
        assert!(!sessions.join("Edge").exists());
    }

    #[test]
    fn legacy_algorithms_are_offered_unless_turned_off() {
        let on = Session::quick_connect("admin@10.0.0.1").unwrap();
        assert!(on.legacy_algorithms, "on by default");
        let off = SessionSettings {
            host: Some("10.0.0.1".into()),
            legacy_algorithms: Some(false),
            ..SessionSettings::default()
        };
        let session = Session::resolve("r1", Vec::new(), PathBuf::new(), &off).unwrap();
        assert!(!session.legacy_algorithms);
        assert_eq!(
            SessionSettings::builtin("legacy_algorithms", Protocol::Ssh)
                .and_then(|s| s.legacy_algorithms),
            Some(true)
        );
    }

    #[test]
    fn log_timestamps_inherit_and_old_files_go_without() {
        // A file from before has none of the keys: no stamps, local time.
        let old: SessionSettings = toml::from_str("host = 'r1'\n[log]\nenabled = true\n").unwrap();
        assert_eq!(old.log.timestamp, None);
        let session = Session::resolve("r1", Vec::new(), PathBuf::new(), &old).unwrap();
        assert!(!session.log_timestamp && !session.log_utc);
        assert_eq!(session.log_timestamp_format, DEFAULT_LOG_TIMESTAMP);
        // A folder turns them on in UTC; the session picks its own format.
        let folder: SessionSettings =
            toml::from_str("[log]\ntimestamp = true\nutc = true\n").unwrap();
        let own: SessionSettings =
            toml::from_str("host = 'r1'\n[log]\ntimestamp_format = '[%H:%M:%S]'\n").unwrap();
        let session =
            Session::resolve("r1", Vec::new(), PathBuf::new(), &folder.overlay(&own)).unwrap();
        assert!(session.log_timestamp && session.log_utc);
        assert_eq!(session.log_timestamp_format, "[%H:%M:%S]");
        assert_eq!(
            own.field_text("log.timestamp_format").as_deref(),
            Some("[%H:%M:%S]")
        );
        let mut copy = SessionSettings::default();
        copy.copy_field(&folder, "log.utc");
        assert_eq!(copy.log.utc, Some(true));
    }

    #[test]
    fn moves_sessions_and_reads_legacy_force() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "sessions/a.toml", "host = 'a'");
        let lab = create_folder(&dir.join(SESSIONS_DIR), "Lab").unwrap();
        let moved = move_session(&dir.join("sessions/a.toml"), &lab).unwrap();
        assert_eq!(moved, lab.join("a.toml"));
        write(dir, "sessions/a.toml", "host = 'other'");
        assert!(move_session(&dir.join("sessions/a.toml"), &lab).is_err());

        // Folders move with what they hold, but not into themselves.
        let core = create_folder(&lab, "Core").unwrap();
        write(dir, "sessions/Lab/Core/r1.toml", "host = 'r1'");
        let sessions = dir.join(SESSIONS_DIR);
        let moved = move_folder(&core, &sessions).unwrap();
        assert_eq!(moved, sessions.join("Core"));
        assert!(moved.join("r1.toml").is_file());
        assert!(move_folder(&lab, &lab.join("deeper")).is_err());
        assert!(move_folder(&lab, &lab).is_err());
        assert_eq!(move_folder(&moved, &sessions).unwrap(), moved);
        create_folder(&lab, "Core").unwrap();
        assert!(move_folder(&moved, &lab).is_err(), "name taken");

        let legacy = SessionSettings::from_toml("port = 1\nforce = ['port']").unwrap();
        assert_eq!(legacy.to_toml(), "port = 1\n");
    }

    #[test]
    fn log_folder_setting() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 1, 2)
            .unwrap()
            .and_hms_opt(3, 4, 5)
            .unwrap();
        let s = SessionSettings::from_toml("host = 'h'\n[log]\ndir = '/var/przm'\npath = '%H.log'")
            .unwrap();
        let session = Session::resolve("h", vec![], "h.toml", &s).unwrap();
        assert_eq!(
            session.log_file(Some(Path::new("/cfg")), &now),
            PathBuf::from("/var/przm/h.log")
        );
    }

    /// Every TOML example in docs/CONFIG.md reads without unknown keys, so
    /// the reference keeps up with the files.
    #[test]
    fn the_configuration_reference_examples_read_cleanly() {
        let doc = include_str!("../../../docs/CONFIG.md");
        let mut section = "";
        let mut checked = 0;
        let mut lines = doc.lines();
        while let Some(line) = lines.next() {
            if let Some(title) = line.strip_prefix("## ") {
                section = title;
                continue;
            }
            if line != "```toml" {
                continue;
            }
            let block: String = lines
                .by_ref()
                .take_while(|l| *l != "```")
                .map(|l| format!("{l}\n"))
                .collect();
            fn unknown<T: serde::de::DeserializeOwned>(text: &str) -> Vec<String> {
                from_toml_lenient::<T>(text)
                    .unwrap_or_else(|e| panic!("{e}\n{text}"))
                    .1
            }
            let unknown = match section {
                s if s.starts_with("Sessions") => unknown::<SessionSettings>(&block),
                s if s.starts_with("Button bar") => unknown::<buttons::ButtonBar>(&block),
                s if s.starts_with("Keyboard") => unknown::<keymap::Keymap>(&block),
                s if s.starts_with("Keyword") => unknown::<KeywordSet>(&block),
                s if s.starts_with("App preferences") => {
                    unknown::<preferences::Preferences>(&block)
                }
                s if s.starts_with("Backups") => unknown::<bundle::Bundle>(&block),
                other => panic!("a TOML example under `{other}`: which file is it?"),
            };
            assert!(unknown.is_empty(), "{section}: {unknown:?}\n{block}");
            checked += 1;
        }
        assert_eq!(checked, 7);
        // And every session setting has its row.
        for key in FIELDS {
            let name = key.rsplit('.').next().unwrap();
            let row = format!("| `{name}` |");
            let list = format!("### `[[{name}]]`");
            assert!(
                doc.contains(&row) || doc.contains(&list),
                "{key} is not in the reference"
            );
        }
        // The sample configuration reads cleanly too.
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/config");
        let tree = SessionTree::load(&sample);
        assert!(tree.errors.is_empty(), "{:?}", tree.errors);
        assert!(!tree.root.all_sessions().is_empty());
    }

    #[test]
    fn leaves_out_unknown_keys_and_points_them_out() {
        let s = SessionSettings::from_toml("hots = 'typo'\nport = 2").unwrap();
        assert_eq!(s.port, Some(2));

        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "defaults.toml", "port = 22\nfuture = 1");
        write(
            dir,
            "sessions/a.toml",
            "host = 'a'\n[terminal]\nglow = true\n[[forward]]\ntype = 'dynamic'\nlisten = '1'\nvia = 'x'",
        );
        let tree = SessionTree::load(dir);
        assert_eq!(tree.root.sessions.len(), 1, "the session still loads");
        let notes: Vec<String> = tree.errors.iter().map(|e| e.to_string()).collect();
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes[0].ends_with("unknown setting(s) ignored: future"),
            "{notes:?}"
        );
        assert!(
            notes[1].ends_with("unknown setting(s) ignored: forward.0.via, terminal.glow"),
            "{notes:?}"
        );
    }

    #[test]
    fn loads_tree_with_three_level_inheritance() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(
            dir,
            "defaults.toml",
            "username = 'rodrigo'\n[log]\nenabled = true",
        );
        write(dir, "sessions/core-sw-01.toml", "host = '10.0.0.1'");
        write(
            dir,
            "sessions/Cisco/folder.toml",
            "username = 'netadmin'\nprotocol = 'telnet'",
        );
        write(dir, "sessions/Cisco/edge-rtr-01.toml", "host = '10.0.1.1'");
        write(
            dir,
            "sessions/Console/lab.toml",
            "protocol = 'serial'\nserial_port = '/dev/ttyUSB0'\nbaud_rate = 115200",
        );

        let tree = SessionTree::load(dir);
        assert!(tree.errors.is_empty(), "{:?}", tree.errors);

        let core = &tree.root.sessions[0];
        assert_eq!(core.name, "core-sw-01");
        assert_eq!(core.display_target(), "rodrigo@10.0.0.1:22");
        assert!(core.log_enabled);

        let cisco = &tree.root.folders[0];
        assert_eq!(cisco.name, "Cisco");
        let edge = &cisco.sessions[0];
        assert_eq!(edge.folder, vec!["Cisco".to_string()]);
        assert_eq!(edge.protocol, Protocol::Telnet);
        assert_eq!(edge.display_target(), "netadmin@10.0.1.1:23");

        let lab = &tree.root.folders[1].sessions[0];
        assert_eq!(lab.display_target(), "/dev/ttyUSB0 115200 8N1");
        assert_eq!(tree.root.all_sessions().len(), 3);
    }

    #[test]
    fn serial_line_settings_resolve_and_validate() {
        let settings = SessionSettings::from_toml(
            "protocol = 'serial'\nserial_port = 'COM4'\nbaud_rate = 19200\n\
             data_bits = 7\nparity = 'even'\nstop_bits = 2\nflow_control = 'hardware'",
        )
        .unwrap();
        let s = Session::resolve("con", Vec::new(), "con.toml", &settings).unwrap();
        assert_eq!(s.display_target(), "COM4 19200 7E2 RTS/CTS");
        assert_eq!(s.keepalive, Some(std::time::Duration::from_secs(30)));
        assert!(!s.auto_reconnect);
        let mut off = settings.clone();
        off.keepalive = Some(0);
        off.auto_reconnect = Some(true);
        let s = Session::resolve("con", Vec::new(), "con.toml", &off).unwrap();
        assert_eq!(s.keepalive, None);
        assert!(s.auto_reconnect);
        assert_eq!(s.host_label(), "COM4");
        assert_eq!(settings.field_text("parity").as_deref(), Some("even"));
        assert_eq!(
            settings.field_text("flow_control").as_deref(),
            Some("hardware")
        );
        assert!(settings.to_toml().contains("flow_control = \"hardware\""));

        let mut bad = settings.clone();
        bad.data_bits = Some(9);
        assert!(Session::resolve("con", Vec::new(), "con.toml", &bad).is_err());
        bad = settings.clone();
        bad.stop_bits = Some(3);
        assert!(Session::resolve("con", Vec::new(), "con.toml", &bad).is_err());
        assert!(SessionSettings::from_toml("parity = 'mark'").is_err());
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    // Runs on case-insensitive file systems too (macOS CI), where these
    // renames used to fail or lose the file.
    #[test]
    fn renames_that_only_change_case() {
        let tmp = tempfile::tempdir().unwrap();
        let sessions = tmp.path().join(SESSIONS_DIR);
        let folder = create_folder(&sessions, "GeOFibra").unwrap();
        let folder = rename_folder(&folder, "GeoFibra").unwrap();
        assert_eq!(names_in(&sessions), ["GeoFibra"]);

        let host = |h: &str| SessionSettings {
            host: Some(h.into()),
            ..SessionSettings::default()
        };
        let vm = save_session(tmp.path(), "GeoFibra", "VM", &host("a"), None).unwrap();
        let vm = save_session(tmp.path(), "GeoFibra", "vm", &host("b"), Some(&vm)).unwrap();
        assert_eq!(names_in(&folder), ["vm.toml"]);
        assert_eq!(
            read_session_settings(&vm).unwrap().host.as_deref(),
            Some("b")
        );
    }

    #[test]
    fn saving_never_overwrites_another_session() {
        let tmp = tempfile::tempdir().unwrap();
        let host = |h: &str| SessionSettings {
            host: Some(h.into()),
            ..SessionSettings::default()
        };
        let a = save_session(tmp.path(), "", "a", &host("1"), None).unwrap();
        let b = save_session(tmp.path(), "", "b", &host("2"), None).unwrap();
        assert!(save_session(tmp.path(), "", "a", &host("x"), None).is_err());
        assert!(save_session(tmp.path(), "", "a", &host("x"), Some(&b)).is_err());
        assert_eq!(
            read_session_settings(&a).unwrap().host.as_deref(),
            Some("1")
        );
        assert!(b.exists());
        // Renaming and moving remove the old file.
        let c = save_session(tmp.path(), "Lab", "c", &host("2"), Some(&b)).unwrap();
        assert!(c.exists() && !b.exists());
    }

    #[test]
    fn forbidden_characters_are_stripped() {
        let mut name = "FiBrasil/Nada: a*b?".to_string();
        assert!(strip_forbidden(&mut name));
        assert_eq!(name, "FiBrasilNada ab");
        assert!(validate_name(&name).is_ok());
        assert!(!strip_forbidden(&mut name));
    }

    #[test]
    fn triggers_are_inherited_as_a_list() {
        let folder =
            SessionSettings::from_toml("[[trigger]]\nmatch = '--More--'\nsend = ' '").unwrap();
        let own = SessionSettings::from_toml(
            "host = 'sw'\n[[trigger]]\nmatch = '\\[confirm\\]$'\nregex = true\nsend = '\\r'",
        )
        .unwrap();
        let none = SessionSettings::from_toml("host = 'sw'").unwrap();
        let inherited = Session::resolve("a", vec![], "a.toml", &folder.overlay(&none)).unwrap();
        assert_eq!(inherited.triggers.len(), 1);
        let replaced = Session::resolve("b", vec![], "b.toml", &folder.overlay(&own)).unwrap();
        assert_eq!(replaced.triggers.len(), 1);
        assert!(replaced.triggers[0].regex);
        assert_eq!(
            folder.field_text("trigger").as_deref(),
            Some("--More-- →  ")
        );
        let toml = own.to_toml();
        assert!(
            toml.contains("[[trigger]]") && toml.contains("match = "),
            "{toml}"
        );
        assert_eq!(SessionSettings::from_toml(&toml).unwrap(), own);
    }

    #[test]
    fn anti_idle_needs_text_and_an_interval() {
        let resolve = |toml: &str| {
            let s = SessionSettings::from_toml(toml).unwrap();
            Session::resolve("r1", Vec::new(), "r1.toml", &s)
                .unwrap()
                .anti_idle
        };
        let minute = std::time::Duration::from_secs(60);
        assert_eq!(resolve("host = 'r1'"), None);
        assert_eq!(
            resolve("host = 'r1'\nanti_idle = ' '"),
            Some((" ".to_string(), minute))
        );
        // Sent as typed, cut to one character.
        assert_eq!(
            resolve("host = 'r1'\nanti_idle = '\\r123'\nanti_idle_interval = 300"),
            Some(("\\".to_string(), minute * 5))
        );
        assert_eq!(
            resolve("host = 'r1'\nanti_idle = ' '\nanti_idle_interval = 0"),
            None
        );
        assert_eq!(resolve("host = 'r1'\nanti_idle = ''"), None);
    }

    #[test]
    fn the_command_after_login_is_for_ssh() {
        let resolve = |toml: &str| {
            let s = SessionSettings::from_toml(toml).unwrap();
            Session::resolve("r1", Vec::new(), "r1.toml", &s)
                .unwrap()
                .login_command
        };
        assert_eq!(
            resolve("host = 'r1'\nlogin_command = '  sudo -i '"),
            Some("sudo -i".into())
        );
        assert_eq!(resolve("host = 'r1'\nlogin_command = ''"), None);
        assert_eq!(
            resolve("host = 'r1'\nprotocol = 'telnet'\nlogin_command = 'sudo -i'"),
            None,
            "Telnet's first prompt is the login's"
        );
    }

    #[test]
    fn scripts_are_found_by_name_or_path() {
        let config = Path::new("/cfg");
        assert_eq!(
            script_path(Some(config), "login.rhai"),
            Path::new("/cfg/scripts/login.rhai")
        );
        assert_eq!(
            script_path(Some(config), "/opt/x.rhai"),
            Path::new("/opt/x.rhai")
        );
        let s = SessionSettings::from_toml("host = 'r1'\nlogon_script = 'cisco.rhai'").unwrap();
        let session = Session::resolve("r1", Vec::new(), "r1.toml", &s).unwrap();
        assert_eq!(session.logon_script.as_deref(), Some("cisco.rhai"));
        let off = s.overlay(&SessionSettings {
            logon_script: Some(String::new()),
            ..Default::default()
        });
        let session = Session::resolve("r1", Vec::new(), "r1.toml", &off).unwrap();
        assert_eq!(
            session.logon_script, None,
            "\"\" turns an inherited one off"
        );
    }

    #[test]
    fn tunnels_and_jump_hosts() {
        let folder = SessionSettings::from_toml(
            "jump_host = 'bastion'\n[[forward]]\ntype = 'dynamic'\nlisten = '1080'",
        )
        .unwrap();
        let own = SessionSettings::from_toml(
            "host = 'db'\n[[forward]]\nlisten = '5432'\ntarget = 'localhost:5432'\n\
             [[forward]]\nlisten = '5432'\ntarget = 'other:5432'\nenabled = false",
        )
        .unwrap();
        // The session's list replaces the folder's; the jump host is inherited.
        let merged = folder.overlay(&own);
        let s = Session::resolve("db", Vec::new(), "db.toml", &merged).unwrap();
        assert_eq!(s.jump_host.as_deref(), Some("bastion"));
        assert_eq!(s.tunnels.len(), 1);
        assert_eq!(
            s.tunnels[0].to_string(),
            "L 127.0.0.1:5432 → localhost:5432"
        );
        assert_eq!(
            folder.field_text("forward").as_deref(),
            Some("D 127.0.0.1:1080")
        );
        // Written back as [[forward]] tables.
        let toml = own.to_toml();
        assert!(toml.contains("[[forward]]"), "{toml}");
        assert_eq!(SessionSettings::from_toml(&toml).unwrap(), own);

        let bad = SessionSettings::from_toml("host = 'x'\n[[forward]]\nlisten = '80'").unwrap();
        let err = Session::resolve("x", Vec::new(), "x.toml", &bad).unwrap_err();
        assert!(err.to_string().contains("tunnel 1"), "{err}");
    }

    #[test]
    fn broken_files_are_reported_not_fatal() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "sessions/ok.toml", "host = 'a'");
        write(dir, "sessions/no-host.toml", "username = 'x'");
        write(dir, "sessions/bad.toml", "host = ");

        let tree = SessionTree::load(dir);
        assert_eq!(tree.root.sessions.len(), 1);
        assert_eq!(tree.errors.len(), 2);
        assert!(
            tree.errors
                .iter()
                .any(|e| matches!(e, SessionError::Invalid { .. }))
        );
        assert!(
            tree.errors
                .iter()
                .any(|e| matches!(e, SessionError::Parse { .. }))
        );
    }

    #[test]
    fn missing_directory_is_empty() {
        let tree = SessionTree::load(Path::new("/nonexistent/przmterm"));
        assert!(tree.root.all_sessions().is_empty());
        assert!(tree.errors.is_empty());
    }
}
