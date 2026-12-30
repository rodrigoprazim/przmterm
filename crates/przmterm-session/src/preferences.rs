//! Preferences of the app itself, not of sessions: `preferences.toml` in the
//! settings folder.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::SessionError;

pub const PREFERENCES_FILE: &str = "preferences.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Look for a newer release on GitHub when the app starts.
    pub check_for_updates: bool,
    /// The interface's look (not the terminal's colours, which are the
    /// sessions').
    pub look: Look,
    /// A release the user chose to skip: not announced at startup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_version: Option<String>,
    /// What the mouse does in the terminal.
    pub mouse: MouseOptions,
    /// How tabs open, close and are switched (`[tabs]`).
    pub tabs: TabOptions,
    /// The session list: pinned or folded away, and how wide
    /// (`[session_list]`).
    pub session_list: SessionList,
    /// The desktop seen through the window's background
    /// (`[transparency]`).
    pub transparency: Transparency,
    /// The log file has PrzmTerm's steps in detail (*Diagnostics…*).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub debug_log: bool,
    /// Files the other side sends with Zmodem (`sz`) that were not asked
    /// for here.
    pub zmodem_receive: ZmodemReceive,
    /// Other terminals' sessions on this computer were looked for (at the
    /// first start, once) and offered for import.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub others_checked: bool,
    /// Folders of the session list left closed, as their path from the
    /// sessions folder (`"Data Center/Network"`); the others open.
    /// Keychain accounts (`user@host:port`, never a password) of passwords
    /// saved for sessions whose user name is typed at `login as:`: what
    /// Forget saved password, and deleting such a session, remove.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub keychain_logins: std::collections::BTreeSet<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub closed_folders: std::collections::BTreeSet<String>,
    /// Folders of the script list left closed, as their path from the
    /// scripts folder.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub closed_script_folders: std::collections::BTreeSet<String>,
    /// What was opened with Quick connect, newest first (at most
    /// [`QUICK_CONNECT_HISTORY`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quick_connect_history: Vec<String>,
}

/// How many Quick connect entries are kept.
pub const QUICK_CONNECT_HISTORY: usize = 20;

impl Preferences {
    /// Puts `target` first in the Quick connect history (once), dropping
    /// the oldest past [`QUICK_CONNECT_HISTORY`].
    pub fn remember_quick_connect(&mut self, target: &str) {
        let target = target.trim();
        if target.is_empty() {
            return;
        }
        self.quick_connect_history.retain(|t| t != target);
        self.quick_connect_history.insert(0, target.to_string());
        self.quick_connect_history.truncate(QUICK_CONNECT_HISTORY);
    }
}

/// What the mouse does in the terminal (`[mouse]`). Everything is off
/// unless chosen, but the check of pasted text with line breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseOptions {
    /// Copy what is selected at once.
    pub copy_on_select: bool,
    /// A mouse button pastes: `paste_button`.
    pub paste: bool,
    /// The button that pastes, when `paste` is on.
    pub paste_button: PasteButton,
    /// Hide the pointer while typing, until it moves.
    pub hide_pointer: bool,
    /// Ctrl+click (⌘+click on a Mac) on a web address opens it.
    pub open_urls: bool,
    /// A triple-click selects the line with its line break.
    pub triple_click_newline: bool,
    /// Pasted text (by the keys or the mouse) with at least this many line
    /// breaks is shown to check first, since each line runs as a command;
    /// 0 pastes everything at once.
    pub paste_check_breaks: u32,
    /// Milliseconds to wait after each line of pasted text is sent (after
    /// its Enter), so that a slow device takes every line; 0 sends it all
    /// at once. Typed text waits its turn behind the lines.
    pub paste_line_delay: u32,
}

impl Default for MouseOptions {
    fn default() -> Self {
        Self {
            copy_on_select: false,
            paste: false,
            paste_button: PasteButton::default(),
            hide_pointer: false,
            open_urls: false,
            triple_click_newline: false,
            paste_check_breaks: 1,
            paste_line_delay: 5,
        }
    }
}

impl MouseOptions {
    /// Whether pasted `text` is shown to check first: it has at least
    /// `paste_check_breaks` line breaks (a CR LF counts once).
    pub fn paste_needs_check(&self, text: &str) -> bool {
        if self.paste_check_breaks == 0 {
            return false;
        }
        let breaks = text.replace("\r\n", "\n").matches(['\n', '\r']).count();
        breaks >= self.paste_check_breaks as usize
    }
}

/// The session list at the side (`[session_list]`), as it was left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionList {
    /// Pinned beside the terminal; off, folded into a strip that opens it
    /// over the terminal.
    pub pinned: bool,
    /// Its width, in points.
    pub width: u32,
    /// What it shows: the sessions or the scripts.
    pub page: SidePage,
    /// The Sessions tab is on its edge (*View › Session List*).
    pub sessions_tab: bool,
    /// The Scripts tab is on its edge (*View › Script List*).
    pub scripts_tab: bool,
    /// Unpinned, what opens it from the tabs on its edge (a click and its
    /// shortcut always do, at once).
    pub open: SideOpen,
}

/// What opens the unpinned side panel from the tabs on its edge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideOpen {
    /// The pointer resting on a tab a moment ([`SIDE_OPEN_DELAY`]): passing
    /// over it on the way to the start of a line does not.
    #[default]
    Delayed,
    /// The pointer on a tab, at once.
    Hover,
    /// Only a click (or the shortcut).
    Click,
}

/// How long the pointer rests on a tab before [`SideOpen::Delayed`] opens
/// the panel, in seconds.
pub const SIDE_OPEN_DELAY: f64 = 0.4;

impl SessionList {
    /// Whether the tab of `page` is on the edge.
    pub fn has_tab(&self, page: SidePage) -> bool {
        match page {
            SidePage::Sessions => self.sessions_tab,
            SidePage::Scripts => self.scripts_tab,
        }
    }

    /// What the panel shows: its page, or the other one when that page's
    /// tab is off; none when both are.
    pub fn shown(&self) -> Option<SidePage> {
        let other = match self.page {
            SidePage::Sessions => SidePage::Scripts,
            SidePage::Scripts => SidePage::Sessions,
        };
        [self.page, other].into_iter().find(|p| self.has_tab(*p))
    }
}

/// What the side panel shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidePage {
    #[default]
    Sessions,
    Scripts,
}

impl Default for SessionList {
    fn default() -> Self {
        Self {
            pinned: true,
            width: 220,
            page: SidePage::Sessions,
            sessions_tab: true,
            scripts_tab: true,
            open: SideOpen::Delayed,
        }
    }
}

/// The desktop seen through the window (`[transparency]`): the terminal,
/// the tab strip and the session list only, never text, menus or dialogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transparency {
    /// Takes effect when PrzmTerm starts again: the window is made for it.
    pub enabled: bool,
    /// How solid the background is, in percent: [`MIN_OPACITY`] to 100.
    pub opacity: u8,
    /// What the window does while another one is in front.
    pub unfocused: Unfocused,
}

/// The least opacity there is: below it, text over a busy desktop is hard
/// to read.
pub const MIN_OPACITY: u8 = 60;

impl Default for Transparency {
    fn default() -> Self {
        Self {
            enabled: false,
            opacity: 85,
            unfocused: Unfocused::Keep,
        }
    }
}

impl Transparency {
    /// The background's alpha (255: solid), in a window that is or is not
    /// in front.
    pub fn alpha(&self, focused: bool) -> u8 {
        if !self.enabled || (!focused && self.unfocused == Unfocused::Opaque) {
            return u8::MAX;
        }
        let percent = u32::from(self.opacity.clamp(MIN_OPACITY, 100));
        u8::try_from((percent * 255 + 50) / 100).unwrap_or(u8::MAX)
    }
}

/// A see-through window while another one is in front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unfocused {
    /// Stays as it is.
    #[default]
    Keep,
    /// Turns solid, until it is in front again.
    Opaque,
}

/// How tabs open, close and are switched (`[tabs]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabOptions {
    /// What a double click on a tab does.
    pub double_click: TabDoubleClick,
    /// Ask before closing a tab (or the window) with a connected session.
    pub confirm_close: bool,
    /// Ctrl+Tab goes to the tab used last, as Alt+Tab does between
    /// programs; off, to the next one on the right.
    pub recent_first: bool,
    /// Alt+1 to Alt+9 (⌘1 to ⌘9 on a Mac) go to that tab. Off by default on
    /// Windows and Linux, where Alt+number also reaches the shell.
    pub number_keys: bool,
    /// Opening a session that has a disconnected tab reconnects in that tab
    /// instead of opening another.
    pub reuse_disconnected: bool,
    /// Tabs of the same session are numbered while more than one is open,
    /// "router (1)", "router (2)"…, each keeping its number.
    pub number_duplicates: bool,
    /// What the bar does with tabs that do not fit in it.
    pub overflow: TabOverflow,
    /// The active tab's colour, `#rrggbb`; none: its terminal's background.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_color: Option<String>,
}

impl Default for TabOptions {
    fn default() -> Self {
        Self {
            double_click: TabDoubleClick::Nothing,
            confirm_close: true,
            recent_first: false,
            number_keys: cfg!(target_os = "macos"),
            reuse_disconnected: true,
            number_duplicates: true,
            overflow: TabOverflow::Scroll,
            active_color: None,
        }
    }
}

/// Files sent from the other side with Zmodem (`sz`) without being asked
/// for here: a host, or a file shown with `cat`, can start a transfer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZmodemReceive {
    /// Ask where to save them (Cancel refuses them).
    #[default]
    Ask,
    /// Save them in the Downloads folder.
    Downloads,
    /// Refuse them.
    Refuse,
}

/// What the tab bar does with tabs that do not fit in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabOverflow {
    /// The bar takes another row.
    Wrap,
    /// The bar stays one row, scrolled with arrows, with a list of every
    /// tab.
    #[default]
    Scroll,
}

/// What a double click on a tab does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabDoubleClick {
    #[default]
    Nothing,
    /// Closes it (asking first if it is connected).
    Close,
    /// A new connection of its session, in a tab of its own.
    Clone,
    /// The same, in a new window.
    CloneToWindow,
    /// The tab itself, connection and all, to a new window.
    MoveToWindow,
    /// Connects its session again.
    Reconnect,
    /// Asks for a new name.
    Rename,
}

impl TabDoubleClick {
    pub const ALL: [TabDoubleClick; 7] = [
        TabDoubleClick::Nothing,
        TabDoubleClick::Close,
        TabDoubleClick::Clone,
        TabDoubleClick::CloneToWindow,
        TabDoubleClick::MoveToWindow,
        TabDoubleClick::Reconnect,
        TabDoubleClick::Rename,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TabDoubleClick::Nothing => "Nothing",
            TabDoubleClick::Close => "Close tab",
            TabDoubleClick::Clone => "Clone tab",
            TabDoubleClick::CloneToWindow => "Clone tab to a new window",
            TabDoubleClick::MoveToWindow => "Move tab to a new window",
            TabDoubleClick::Reconnect => "Reconnect tab",
            TabDoubleClick::Rename => "Rename tab",
        }
    }
}

/// The mouse button that pastes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PasteButton {
    #[default]
    Middle,
    /// The right button: the terminal then has no right-click menu.
    Right,
}

/// Dark, light, or as the system is (the default).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Dark,
    Light,
    #[default]
    System,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Dark, Look::Light, Look::System];

    pub fn label(self) -> &'static str {
        match self {
            Look::Dark => "Dark",
            Look::Light => "Light",
            Look::System => "System",
        }
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            check_for_updates: true,
            look: Look::System,
            skipped_version: None,
            mouse: MouseOptions::default(),
            tabs: TabOptions::default(),
            session_list: SessionList::default(),
            transparency: Transparency::default(),
            debug_log: false,
            zmodem_receive: ZmodemReceive::default(),
            others_checked: false,
            keychain_logins: Default::default(),
            closed_folders: Default::default(),
            closed_script_folders: Default::default(),
            quick_connect_history: Vec::new(),
        }
    }
}

impl Preferences {
    /// The preferences in `dir`; the defaults when there are none (or the
    /// file is broken: preferences are never worth refusing to start for).
    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join(PREFERENCES_FILE))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), SessionError> {
        let path = dir.join(PREFERENCES_FILE);
        let io = |source| SessionError::Io {
            path: path.clone(),
            source,
        };
        fs::create_dir_all(dir).map_err(io)?;
        fs::write(&path, toml::to_string(self).unwrap_or_default()).map_err(io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_text_is_checked_from_its_line_breaks() {
        let mut mouse = MouseOptions::default();
        assert_eq!(mouse.paste_check_breaks, 1);
        assert!(!mouse.paste_needs_check("one line"));
        assert!(mouse.paste_needs_check("ls\n"));
        assert!(mouse.paste_needs_check("ls\r\n"));
        mouse.paste_check_breaks = 3;
        assert!(!mouse.paste_needs_check("a\r\nb\r\nc"));
        assert!(mouse.paste_needs_check("a\nb\rc\n"));
        mouse.paste_check_breaks = 0;
        assert!(!mouse.paste_needs_check("a\nb\nc\nd\n"));
    }

    #[test]
    fn transparency_is_off_and_never_below_its_least() {
        let t = Transparency::default();
        assert_eq!(t.alpha(true), 255);
        let mut t = Transparency { enabled: true, ..t };
        assert_eq!(t.alpha(true), 217); // 85 %
        t.opacity = 10; // From a file edited by hand.
        assert_eq!(t.alpha(true), 153); // 60 %
        t.opacity = 200;
        assert_eq!(t.alpha(true), 255);
        t.opacity = 70;
        assert_eq!(t.alpha(false), t.alpha(true));
        t.unfocused = Unfocused::Opaque;
        assert_eq!(t.alpha(false), 255);
        // Read from and written to the file as a table of its own.
        let p = Preferences {
            transparency: t,
            ..Preferences::default()
        };
        let text = toml::to_string(&p).unwrap();
        assert!(
            text.contains("[transparency]\nenabled = true\nopacity = 70\nunfocused = \"opaque\""),
            "{text}"
        );
        assert_eq!(toml::from_str::<Preferences>(&text).unwrap(), p);
    }

    #[test]
    fn quick_connect_history_is_newest_first_and_short() {
        let mut p = Preferences::default();
        p.remember_quick_connect("admin@10.0.0.1");
        p.remember_quick_connect("  telnet://olt-1 ");
        p.remember_quick_connect("admin@10.0.0.1");
        assert_eq!(
            p.quick_connect_history,
            ["admin@10.0.0.1", "telnet://olt-1"]
        );
        for i in 0..30 {
            p.remember_quick_connect(&format!("10.0.0.{i}"));
        }
        assert_eq!(p.quick_connect_history.len(), QUICK_CONNECT_HISTORY);
        assert_eq!(p.quick_connect_history[0], "10.0.0.29");
        p.remember_quick_connect("");
        assert_eq!(p.quick_connect_history[0], "10.0.0.29");
    }

    #[test]
    fn zmodem_files_nobody_asked_for_are_asked_about() {
        let old: Preferences = toml::from_str("look = \"light\"\n").unwrap();
        assert_eq!(old.zmodem_receive, ZmodemReceive::Ask);
        let set: Preferences = toml::from_str("zmodem_receive = \"refuse\"\n").unwrap();
        assert_eq!(set.zmodem_receive, ZmodemReceive::Refuse);
        let text = toml::to_string(&Preferences::default()).unwrap();
        assert!(text.contains("zmodem_receive = \"ask\""), "{text}");
    }

    #[test]
    fn tab_options_default_and_read_back() {
        // A file from before has no [tabs]: what tabs did then, plus the
        // new defaults.
        let old: Preferences = toml::from_str("look = \"light\"\n").unwrap();
        assert_eq!(old.tabs, TabOptions::default());
        assert_eq!(old.tabs.double_click, TabDoubleClick::Nothing);
        assert!(old.tabs.confirm_close && old.tabs.reuse_disconnected);
        assert!(old.tabs.number_duplicates && !old.tabs.recent_first);
        assert_eq!(old.tabs.overflow, TabOverflow::Scroll, "one row");
        let tmp = tempfile::tempdir().unwrap();
        let prefs = Preferences {
            tabs: TabOptions {
                double_click: TabDoubleClick::CloneToWindow,
                confirm_close: false,
                recent_first: true,
                number_keys: true,
                reuse_disconnected: false,
                number_duplicates: false,
                overflow: TabOverflow::Wrap,
                active_color: Some("#2563eb".into()),
            },
            ..Preferences::default()
        };
        prefs.save(tmp.path()).unwrap();
        let text = std::fs::read_to_string(tmp.path().join(PREFERENCES_FILE)).unwrap();
        assert!(
            text.contains("double_click = \"clone_to_window\"")
                && text.contains("overflow = \"wrap\"")
                && text.contains("active_color = \"#2563eb\""),
            "{text}"
        );
        assert_eq!(Preferences::load(tmp.path()), prefs);
    }

    #[test]
    fn session_list_kept() {
        let old: Preferences = toml::from_str("look = \"light\"\n").unwrap();
        assert!(old.session_list.pinned);
        assert_eq!(old.session_list.width, 220);
        assert!(old.session_list.sessions_tab && old.session_list.scripts_tab);
        assert_eq!(old.session_list.open, SideOpen::Delayed, "after a moment");
        // The page shown falls back to the tab that is on, or none.
        let mut list = SessionList {
            page: SidePage::Scripts,
            scripts_tab: false,
            ..SessionList::default()
        };
        assert_eq!(list.shown(), Some(SidePage::Sessions));
        list.sessions_tab = false;
        assert_eq!(list.shown(), None);
        let tmp = tempfile::tempdir().unwrap();
        let prefs = Preferences {
            session_list: SessionList {
                pinned: false,
                width: 310,
                page: SidePage::Scripts,
                sessions_tab: true,
                scripts_tab: false,
                open: SideOpen::Click,
            },
            ..Preferences::default()
        };
        prefs.save(tmp.path()).unwrap();
        let text = std::fs::read_to_string(tmp.path().join(PREFERENCES_FILE)).unwrap();
        assert!(text.contains("[session_list]"), "{text}");
        assert!(text.contains("open = \"click\""), "{text}");
        assert_eq!(Preferences::load(tmp.path()), prefs);
    }

    #[test]
    fn saved_and_read_back_with_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(Preferences::load(tmp.path()).check_for_updates);
        let off = Preferences {
            check_for_updates: false,
            look: Look::Light,
            skipped_version: Some("1.0.0-rc.2".into()),
            mouse: MouseOptions {
                copy_on_select: true,
                paste: true,
                paste_button: PasteButton::Right,
                paste_check_breaks: 0,
                ..MouseOptions::default()
            },
            tabs: TabOptions::default(),
            session_list: SessionList::default(),
            transparency: Transparency::default(),
            debug_log: true,
            zmodem_receive: ZmodemReceive::Refuse,
            others_checked: true,
            keychain_logins: ["ops@10.0.0.1:22".to_string()].into(),
            closed_folders: ["Data Center/Network".to_string()].into(),
            closed_script_folders: ["Nokia".to_string()].into(),
            quick_connect_history: vec!["admin@10.0.0.1".into()],
        };
        assert_eq!(
            Preferences::load(tmp.path()).look,
            Look::System,
            "the system's when nothing is chosen"
        );
        off.save(tmp.path()).unwrap();
        assert_eq!(Preferences::load(tmp.path()), off);
        fs::write(tmp.path().join(PREFERENCES_FILE), "nonsense = [").unwrap();
        assert_eq!(Preferences::load(tmp.path()), Preferences::default());
    }
}
