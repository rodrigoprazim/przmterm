//! Keyboard shortcuts: the built-in ones, the user's keymap, catching them
//! before the terminal sees the keys, and the window to change them.

use crate::theme::FitScreen as _;
use std::path::Path;

use eframe::egui::{self, Key, Modifiers};
use przmterm_session::buttons::uses_vault;
use przmterm_session::keymap::{
    Binding, Chord, Does, Keymap, read_keymap, reset_keymap, write_keymap,
};

/// An app command a shortcut can run.
pub struct Command {
    pub id: &'static str,
    pub label: &'static str,
    /// The built-in shortcut, if any.
    pub default: Option<&'static str>,
}

pub const COMMANDS: [Command; 39] = [
    Command {
        id: "new_tab",
        label: "New tab (same session)",
        default: Some("Cmd+Shift+T"),
    },
    Command {
        id: "new_shell_tab",
        label: "New PrzmTerm tab",
        default: Some("Cmd+Shift+N"),
    },
    Command {
        id: "close_tab",
        label: "Close tab",
        default: Some("Cmd+Shift+W"),
    },
    Command {
        id: "close_pane",
        label: "Close pane (in a split tab)",
        default: None,
    },
    Command {
        id: "next_tab",
        label: "Next tab",
        default: Some("Ctrl+Tab"),
    },
    Command {
        id: "previous_tab",
        label: "Previous tab",
        default: Some("Ctrl+Shift+Tab"),
    },
    Command {
        id: "split_grid",
        label: "Split: grid",
        default: Some("Cmd+Shift+G"),
    },
    Command {
        id: "split_columns",
        label: "Split: side by side",
        default: Some("Cmd+Shift+D"),
    },
    Command {
        id: "split_rows",
        label: "Split: stacked",
        default: Some("Cmd+Shift+E"),
    },
    Command {
        id: "separate_panes",
        label: "Separate panes into tabs",
        default: None,
    },
    Command {
        id: "clone_session",
        label: "Clone session",
        default: None,
    },
    Command {
        id: "reconnect",
        label: "Reconnect",
        default: None,
    },
    Command {
        id: "disconnect",
        label: "Disconnect",
        default: None,
    },
    Command {
        id: "send_break",
        label: "Send BREAK",
        default: Some("Cmd+Shift+B"),
    },
    Command {
        id: "reset_terminal",
        label: "Reset terminal",
        default: None,
    },
    Command {
        id: "clear_scrollback",
        label: "Clear scrollback",
        default: None,
    },
    Command {
        id: "clear_screen",
        label: "Clear screen",
        default: None,
    },
    Command {
        id: "clear_all",
        label: "Clear screen and scrollback",
        default: None,
    },
    Command {
        id: "toggle_sessions",
        label: "Hide / show the session list",
        default: Some("Cmd+Shift+S"),
    },
    Command {
        id: "toggle_scripts",
        label: "Hide / show the script list",
        default: None,
    },
    Command {
        id: "open_sessions",
        label: "Open the session list",
        default: None,
    },
    Command {
        id: "open_scripts",
        label: "Open the script list",
        default: None,
    },
    Command {
        id: "zoom_in",
        label: "Zoom in (bigger font in this pane)",
        default: Some("Cmd+Equals"),
    },
    Command {
        id: "zoom_out",
        label: "Zoom out (smaller font in this pane)",
        default: Some("Cmd+Minus"),
    },
    Command {
        id: "zoom_reset",
        label: "Reset zoom (the pane's own font size)",
        default: Some("Cmd+0"),
    },
    Command {
        id: "find",
        label: "Find in the session",
        // Ctrl+F belongs to the shell and editors on Windows and Linux.
        default: Some(if cfg!(target_os = "macos") {
            "Cmd+F"
        } else {
            "Ctrl+Shift+F"
        }),
    },
    Command {
        id: "highlights",
        label: "Highlights of the session",
        default: None,
    },
    Command {
        id: "toggle_keywords",
        label: "Hide / show the keyword colours (this tab)",
        default: None,
    },
    Command {
        id: "toggle_buttons",
        label: "Hide / show the button bar",
        default: None,
    },
    Command {
        id: "toggle_log",
        label: "Start / stop the log",
        default: None,
    },
    Command {
        id: "run_script",
        label: "Run a script",
        default: None,
    },
    Command {
        id: "stop_script",
        label: "Stop the script",
        default: None,
    },
    Command {
        id: "script_guide",
        label: "Script guide",
        default: None,
    },
    Command {
        id: "open_sftp",
        label: "File browser (SFTP)",
        default: None,
    },
    Command {
        id: "open_scp",
        label: "File browser (SCP)",
        default: None,
    },
    Command {
        id: "send_files",
        label: "Send files (Zmodem, Ymodem, Xmodem)",
        default: None,
    },
    Command {
        id: "receive_files",
        label: "Receive files (Zmodem, Ymodem, Xmodem)",
        default: None,
    },
    Command {
        id: "lock_tab",
        label: "Lock the tab",
        default: None,
    },
    Command {
        id: "quit",
        label: "Quit PrzmTerm",
        // Ctrl+Q belongs to the terminal on Windows and Linux (it lets
        // output go on after Ctrl+S); ⌘Q quits on macOS from its menu.
        default: if cfg!(target_os = "macos") {
            None
        } else {
            Some("Ctrl+Shift+Q")
        },
    },
];

pub fn command(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// ⌘Q on macOS: the Quit item of the PrzmTerm menu, which macOS gives
/// every app. Not a shortcut of PrzmTerm's own (none is set for Quit
/// there), so it was missing from the list while it quit all the same.
fn menu_quit_keys() -> Option<Keys> {
    Chord::parse("Cmd+Q")
        .and_then(|c| Keys::from_chord(&c))
        .ok()
}

/// Why ⌘Q cannot be changed in the list.
const MENU_QUIT: &str = "Quit in the PrzmTerm menu, as in every Mac app";

/// The built-in shortcuts.
pub fn defaults() -> Keymap {
    Keymap {
        bindings: COMMANDS
            .iter()
            .filter_map(|c| {
                c.default.map(|keys| Binding {
                    keys: keys.into(),
                    command: c.id.into(),
                    ..Default::default()
                })
            })
            .collect(),
        ..Keymap::default()
    }
}

/// A chord as egui sees it, with `Cmd` resolved for this platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub key: Key,
    pub mods: Modifiers,
}

impl Keys {
    pub fn from_chord(chord: &Chord) -> Result<Keys, String> {
        let key = Key::from_name(&chord.key)
            .ok_or_else(|| format!("`{}`: unknown key `{}`", chord.text(), chord.key))?;
        let mac = cfg!(target_os = "macos");
        let mods = Modifiers {
            alt: chord.alt,
            ctrl: chord.ctrl || (chord.cmd && !mac),
            shift: chord.shift,
            mac_cmd: chord.cmd && mac,
            command: chord.cmd || (chord.ctrl && !mac),
        };
        Ok(Keys { key, mods })
    }

    /// Back to the file's notation.
    pub fn chord(&self) -> Chord {
        let mac = cfg!(target_os = "macos");
        Chord {
            cmd: if mac {
                self.mods.mac_cmd
            } else {
                self.mods.ctrl
            },
            ctrl: mac && self.mods.ctrl,
            alt: self.mods.alt,
            shift: self.mods.shift,
            key: self.key.name().to_string(),
        }
    }

    fn matches(&self, key: Key, mods: Modifiers) -> bool {
        // `=` also stands for `+`, the same key with Shift on most
        // layouts: ⌘+ zooms in whether Shift is held or not.
        if self.key == Key::Equals && key == Key::Plus {
            return mods.alt == self.mods.alt
                && mods.ctrl == self.mods.ctrl
                && mods.mac_cmd == self.mods.mac_cmd;
        }
        key == self.key
            && mods.alt == self.mods.alt
            && mods.ctrl == self.mods.ctrl
            && mods.shift == self.mods.shift
            && mods.mac_cmd == self.mods.mac_cmd
    }

    /// How menus show it: `⌘⇧T` on macOS, `Ctrl+Shift+T` elsewhere.
    /// The keys one by one, for key caps: `Ctrl` `Shift` `T` (`⇧` `⌘` `T`
    /// on a Mac).
    pub fn caps(&self) -> Vec<String> {
        let mac = cfg!(target_os = "macos");
        let mut caps: Vec<String> = [
            (self.mods.ctrl, if mac { "⌃" } else { "Ctrl" }),
            (self.mods.alt, if mac { "⌥" } else { "Alt" }),
            (self.mods.shift, if mac { "⇧" } else { "Shift" }),
            (self.mods.mac_cmd, "⌘"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, s)| s.to_string())
        .collect();
        caps.push(self.key.symbol_or_name().to_string());
        caps
    }

    pub fn label(&self) -> String {
        let name = self.key.symbol_or_name();
        if cfg!(target_os = "macos") {
            let mut s = String::new();
            for (on, sym) in [
                (self.mods.ctrl, "⌃"),
                (self.mods.alt, "⌥"),
                (self.mods.shift, "⇧"),
                (self.mods.mac_cmd, "⌘"),
            ] {
                if on {
                    s.push_str(sym);
                }
            }
            s + name
        } else {
            let mut parts = Vec::new();
            for (on, text) in [
                (self.mods.ctrl, "Ctrl"),
                (self.mods.alt, "Alt"),
                (self.mods.shift, "Shift"),
            ] {
                if on {
                    parts.push(text);
                }
            }
            parts.push(name);
            parts.join("+")
        }
    }

    /// Why this would get in the way of typing, if it would.
    pub fn warning(&self) -> Option<&'static str> {
        let modified = self.mods.ctrl || self.mods.alt || self.mods.mac_cmd;
        let function_key = matches!(
            self.key,
            Key::F1
                | Key::F2
                | Key::F3
                | Key::F4
                | Key::F5
                | Key::F6
                | Key::F7
                | Key::F8
                | Key::F9
                | Key::F10
                | Key::F11
                | Key::F12
        );
        if !modified && !function_key {
            Some("Without Ctrl, Alt or ⌘ this key could no longer be typed.")
        } else if self.mods.ctrl && !self.mods.shift && !self.mods.alt && !self.mods.mac_cmd {
            Some("Ctrl with a key is often used by the remote side (Ctrl+C, Ctrl+R…).")
        } else {
            None
        }
    }
}

/// The shortcuts in force.
pub struct Shortcuts {
    pub bindings: Vec<(Keys, Binding)>,
    /// Commands the keymap file leaves without a key on purpose (their
    /// built-in one taken off).
    pub unbound: Vec<String>,
    /// Problems in the keymap file.
    pub errors: Vec<String>,
}

impl Shortcuts {
    pub fn load(config_dir: Option<&Path>) -> Shortcuts {
        let (keymap, mut errors) = match config_dir.map(read_keymap) {
            Some(Ok(Some(k))) => {
                let notes = (!k.unknown.is_empty())
                    .then(|| {
                        format!(
                            "keymap.toml: unknown setting(s) ignored: {}",
                            k.unknown.join(", ")
                        )
                    })
                    .into_iter()
                    .collect();
                (k, notes)
            }
            Some(Err(e)) => (defaults(), vec![e]),
            _ => (defaults(), Vec::new()),
        };
        let (mut bindings, more) = compile(&keymap);
        errors.extend(more);
        let unbound = unbound_in(&keymap);
        add_later_keys(&mut bindings, &unbound);
        Shortcuts {
            bindings,
            unbound,
            errors,
        }
    }

    /// Takes the first shortcut pressed this frame out of the input, so
    /// the terminal does not see it.
    pub fn take(&self, ctx: &egui::Context) -> Option<Binding> {
        ctx.input_mut(|i| self.take_from(&mut i.events))
    }

    fn take_from(&self, events: &mut Vec<egui::Event>) -> Option<Binding> {
        let (n, binding) = events.iter().enumerate().find_map(|(n, event)| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return None;
            };
            self.bindings
                .iter()
                .find(|(keys, _)| keys.matches(*key, *modifiers))
                .map(|(_, b)| (n, b.clone()))
        })?;
        events.remove(n);
        // Alt+key also types a character on some systems; drop it.
        if matches!(events.get(n), Some(egui::Event::Text(_))) {
            events.remove(n);
        }
        Some(binding)
    }

    /// The label of the shortcut for an app command, for menus.
    pub fn label_for(&self, id: &str) -> Option<String> {
        self.bindings
            .iter()
            .find(|(_, b)| b.command == id)
            .map(|(k, _)| k.label())
    }
}

/// Commands that came after keymap files were written, in the groups they
/// came in: a file that binds none of a group gets its built-in keys,
/// where those are free.
const LATER: [&[&str]; 3] = [&["zoom_in", "zoom_out", "zoom_reset"], &["find"], &["quit"]];

/// `unbound`: commands the file takes the key off; a group with one of
/// them is the user's choice, not an older file.
fn add_later_keys(bindings: &mut Vec<(Keys, Binding)>, unbound: &[String]) {
    for group in LATER {
        if unbound.iter().any(|c| group.contains(&c.as_str())) {
            continue;
        }
        add_group_keys(bindings, group);
    }
}

/// The commands a keymap lists with no keys: `keys = ""`, the built-in key
/// taken off.
fn unbound_in(keymap: &Keymap) -> Vec<String> {
    keymap
        .bindings
        .iter()
        .filter(|b| b.keys.trim().is_empty() && command(&b.command).is_some())
        .map(|b| b.command.clone())
        .collect()
}

fn add_group_keys(bindings: &mut Vec<(Keys, Binding)>, group: &[&str]) {
    if bindings
        .iter()
        .any(|(_, b)| group.contains(&b.command.as_str()))
    {
        return;
    }
    for c in COMMANDS.iter().filter(|c| group.contains(&c.id)) {
        let Some(keys) = c
            .default
            .and_then(|d| Chord::parse(d).and_then(|c| Keys::from_chord(&c)).ok())
        else {
            continue;
        };
        if !bindings.iter().any(|(k, _)| *k == keys) {
            bindings.push((
                keys,
                Binding {
                    keys: keys.chord().text(),
                    command: c.id.into(),
                    ..Default::default()
                },
            ));
        }
    }
}

/// Resolves the keys of every binding; unusable ones are reported.
fn compile(keymap: &Keymap) -> (Vec<(Keys, Binding)>, Vec<String>) {
    let mut out: Vec<(Keys, Binding)> = Vec::new();
    let mut errors = Vec::new();
    for b in &keymap.bindings {
        // A command left without a key on purpose (see `unbound_in`).
        if b.keys.trim().is_empty() && !b.command.is_empty() {
            if command(&b.command).is_none() {
                errors.push(format!("unknown command `{}`", b.command));
            }
            continue;
        }
        let keys = match Chord::parse(&b.keys).and_then(|c| Keys::from_chord(&c)) {
            Ok(k) => k,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        match b.does() {
            Err(e) => {
                errors.push(e);
                continue;
            }
            Ok(Does::Command(id)) if command(id).is_none() => {
                errors.push(format!("{}: unknown command `{id}`", b.keys));
                continue;
            }
            Ok(_) => {}
        }
        if out.iter().any(|(k, _)| *k == keys) {
            errors.push(format!(
                "{} is used twice; the first one counts",
                keys.label()
            ));
            continue;
        }
        out.push((keys, b.clone()));
    }
    (out, errors)
}

/// What the editor's form is choosing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Command,
    Send,
    Script,
    Button,
}

struct Edit {
    /// Row being changed; `None` for a new shortcut.
    index: Option<usize>,
    keys: Option<Keys>,
    recording: bool,
    kind: Kind,
    command: &'static str,
    /// Each choice keeps its own: switching between them shows each one's
    /// as it was left, and only the chosen one is saved.
    send: String,
    script: String,
    button: String,
    /// Only when, for Send text.
    only_when: String,
    error: Option<String>,
    /// The master password was given for this dialog: it may save a
    /// shortcut that types from the vault.
    authorized: bool,
    /// One of PrzmTerm's commands, from its pencil: only its keys change.
    fixed: bool,
    /// The keys window was left without a key: the dialog asks for one.
    asked: bool,
}

/// What waits for the master password.
enum Pending {
    /// Changing the shortcut in this row, which types from the vault.
    Change(usize),
    /// Saving the open dialog, whose shortcut types from the vault.
    Save,
}

/// Shift, Control, Alt and Command (or Windows) keys themselves.
fn is_modifier(key: Key) -> bool {
    matches!(
        key,
        Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
    )
}

/// The modifiers held, as key caps, while recording.
fn held_caps(mods: Modifiers) -> Vec<String> {
    let mac = cfg!(target_os = "macos");
    [
        (mods.ctrl, if mac { "⌃" } else { "Ctrl" }),
        (mods.alt, if mac { "⌥" } else { "Alt" }),
        (mods.shift, if mac { "⇧" } else { "Shift" }),
        (mac && mods.mac_cmd, "⌘"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, s)| s.to_string())
    .collect()
}

/// The "Keyboard shortcuts" window.
pub struct KeymapEditor {
    rows: Vec<(Keys, Binding)>,
    edit: Option<Edit>,
    changed: bool,
    error: Option<String>,
    /// The Vault menu asked for the vault to be unlocked.
    pub unlock_request: bool,
    /// A change to a shortcut that types from the vault needs the master
    /// password; answer with [`Self::master_given`] or
    /// [`Self::master_refused`].
    pub master_request: bool,
    pending: Option<Pending>,
    /// Commands whose built-in key was taken off (kept as `keys = ""`).
    unbound: std::collections::BTreeSet<String>,
}

pub enum KeymapResult {
    Open,
    /// Closed; the shortcuts may have changed.
    Closed,
}

impl KeymapEditor {
    pub fn new(shortcuts: &Shortcuts) -> Self {
        Self {
            rows: shortcuts.bindings.clone(),
            edit: None,
            changed: false,
            error: (!shortcuts.errors.is_empty()).then(|| shortcuts.errors.join("\n")),
            unlock_request: false,
            master_request: false,
            pending: None,
            unbound: shortcuts.unbound.iter().cloned().collect(),
        }
    }

    /// The row giving PrzmTerm command `id` its key (its first), if any.
    fn primary(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|(_, b)| {
            b.command == id && b.send.is_empty() && b.script.is_empty() && b.button.is_empty()
        })
    }

    /// Row `i` is a command's own key, listed with the commands; the
    /// others are the user's shortcuts.
    fn is_primary(&self, i: usize) -> bool {
        let b = &self.rows[i].1;
        !b.command.is_empty() && self.primary(&b.command) == Some(i)
    }

    /// What a shortcut of the user's does, in two parts: the verb and what
    /// it acts on.
    fn describe_parts(b: &Binding) -> (String, String) {
        match b.does() {
            Ok(Does::Command(id)) => (
                command(id).map_or(id.to_string(), |c| c.label.to_string()),
                String::new(),
            ),
            Ok(Does::Send(t)) => ("Send".into(), t.to_string()),
            Ok(Does::Script(s)) => ("Run script".into(), s.to_string()),
            Ok(Does::Button(b)) => ("Press button".into(), b.to_string()),
            Err(e) => (e, String::new()),
        }
    }

    /// The master password was given: the dialog may save shortcuts that
    /// type from the vault, and what waited for it goes on.
    pub fn master_given(&mut self) {
        if let Some(edit) = &mut self.edit {
            edit.authorized = true;
        }
        match self.pending.take() {
            Some(Pending::Change(i)) => self.change(i, true),
            Some(Pending::Save) => self.save_edit(),
            None => {}
        }
    }

    pub fn master_refused(&mut self) {
        if let (Some(Pending::Save), Some(edit)) = (self.pending.take(), &mut self.edit) {
            edit.error = Some(
                "Not saved: a shortcut that types from the vault needs the master password.".into(),
            );
        }
    }

    /// Opens the dialog for the shortcut in row `i`.
    fn change(&mut self, i: usize, authorized: bool) {
        let Some((keys, b)) = self.rows.get(i) else {
            return;
        };
        let (kind, command) = match b.does() {
            Ok(Does::Command(id)) => (Kind::Command, command(id).map_or(COMMANDS[0].id, |c| c.id)),
            Ok(Does::Send(_)) => (Kind::Send, COMMANDS[0].id),
            Ok(Does::Script(_)) => (Kind::Script, COMMANDS[0].id),
            Ok(Does::Button(_)) => (Kind::Button, COMMANDS[0].id),
            Err(_) => (Kind::Command, COMMANDS[0].id),
        };
        self.edit = Some(Edit {
            index: Some(i),
            keys: Some(*keys),
            recording: false,
            kind,
            command,
            send: b.send.clone(),
            script: b.script.clone(),
            button: b.button.clone(),
            only_when: b.only_when.clone(),
            error: None,
            authorized,
            fixed: false,
            asked: false,
        });
    }

    fn describe(b: &Binding) -> String {
        match b.does() {
            Ok(Does::Command(id)) => command(id).map_or(id.to_string(), |c| c.label.to_string()),
            Ok(Does::Send(t)) => format!("Send {t}"),
            Ok(Does::Script(s)) => format!("Run script {s}"),
            Ok(Does::Button(b)) => format!("Press button {b}"),
            Err(e) => e,
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        config_dir: &Path,
        buttons: &[String],
        vault: Option<&[String]>,
    ) -> KeymapResult {
        let mut open = true;
        let mut close = false;
        // Esc closes the window only when no dialog is open over it: the Esc
        // that closes a dialog does not close the window too.
        let escape = self.edit.is_none() && ctx.input(|i| i.key_pressed(Key::Escape));
        egui::Window::new(crate::theme::window_title(ctx, "Keyboard shortcuts"))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_width(600.0)
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                if let Some(e) = &self.error {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
                let mut remove = None;
                let mut change = None;
                let mut command_edit: Option<&'static Command> = None;
                let pal = crate::theme::p();
                // Scroll bars that show without the pointer on them.
                ui.style_mut().spacing.scroll = crate::shell::scroll_style();
                heading(
                    ui,
                    "PrzmTerm commands",
                    &format!("{} commands", COMMANDS.len()),
                );
                ui.label(
                    egui::RichText::new("Each can have a key or none; they cannot be deleted.")
                        .font(crate::theme::caption_font())
                        .color(pal.text_secondary),
                );
                ui.add_space(crate::theme::SPACE_4);
                // A border sets the commands apart from your shortcuts.
                egui::Frame::new()
                    .stroke(egui::Stroke::new(1.0, pal.border_strong))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("keymap-commands")
                            .max_height(300.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for (n, c) in COMMANDS.iter().enumerate() {
                                    let keys = self.primary(c.id).map(|i| self.rows[i].0);
                                    // ⌘Q quits from the PrzmTerm menu on
                                    // macOS: shown, and not changed here.
                                    let menu_quit = cfg!(target_os = "macos")
                                        && c.id == "quit"
                                        && keys.is_none();
                                    list_row(ui, n > 0, |ui| {
                                        ui.label(c.label);
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if menu_quit {
                                                    ui.add_space(crate::theme::SPACE_24);
                                                    let caps = ui.scope(|ui| {
                                                        key_caps(ui, menu_quit_keys().as_ref());
                                                    });
                                                    caps.response.on_hover_text(MENU_QUIT);
                                                    return;
                                                }
                                                if crate::icons::tinted_button(
                                                    ui,
                                                    crate::icons::Icon::Edit,
                                                    pal.primary_text,
                                                )
                                                .on_hover_text("Change")
                                                .clicked()
                                                {
                                                    command_edit = Some(c);
                                                }
                                                key_caps(ui, keys.as_ref());
                                            },
                                        );
                                    });
                                }
                            });
                    });
                ui.add_space(crate::theme::SPACE_16);
                heading(ui, "Your shortcuts", "text, scripts and buttons");
                egui::ScrollArea::vertical()
                    .id_salt("keymap-mine")
                    .max_height(150.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let mine: Vec<usize> = (0..self.rows.len())
                            .filter(|&i| !self.is_primary(i))
                            .collect();
                        if mine.is_empty() {
                            ui.add_space(crate::theme::SPACE_4);
                            ui.label(
                                egui::RichText::new(
                                    "None yet. New Shortcut makes a key type a text (a \
                                     command with Enter), run a script or press a button \
                                     of the button bar.",
                                )
                                .color(pal.text_secondary),
                            );
                        }
                        for (n, &i) in mine.iter().enumerate() {
                            let (keys, b) = &self.rows[i];
                            let (verb, what) = Self::describe_parts(b);
                            list_row(ui, n > 0, |ui| {
                                ui.label(verb);
                                ui.label(
                                    egui::RichText::new(what)
                                        .monospace()
                                        .color(pal.text_secondary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if crate::icons::tinted_button(
                                            ui,
                                            crate::icons::Icon::Delete,
                                            pal.danger_text,
                                        )
                                        .on_hover_text("Delete")
                                        .clicked()
                                        {
                                            remove = Some(i);
                                        }
                                        if crate::icons::tinted_button(
                                            ui,
                                            crate::icons::Icon::Edit,
                                            pal.primary_text,
                                        )
                                        .on_hover_text("Change")
                                        .clicked()
                                        {
                                            change = Some(i);
                                        }
                                        key_caps(ui, Some(keys));
                                    },
                                );
                            });
                        }
                    });
                if let Some(i) = remove {
                    self.rows.remove(i);
                    self.changed = true;
                }
                if let Some(i) = change {
                    if uses_vault(&self.rows[i].1.send) {
                        // The master password first: its Only when could
                        // be taken off.
                        self.pending = Some(Pending::Change(i));
                        self.master_request = true;
                    } else {
                        self.change(i, false);
                    }
                }
                if let Some(c) = command_edit {
                    let index = self.primary(c.id);
                    self.edit = Some(Edit {
                        index,
                        keys: index.map(|i| self.rows[i].0),
                        recording: false,
                        kind: Kind::Command,
                        command: c.id,
                        send: String::new(),
                        script: String::new(),
                        button: String::new(),
                        only_when: String::new(),
                        error: None,
                        authorized: false,
                        fixed: true,
                        asked: false,
                    });
                }
                ui.add_space(crate::theme::SPACE_8);
                ui.separator();
                ui.horizontal(|ui| {
                    if crate::widgets::secondary_button(ui, "Reset to Defaults")
                        .on_hover_text("Go back to the built-in shortcuts")
                        .clicked()
                    {
                        self.rows = compile(&defaults()).0;
                        self.unbound.clear();
                        self.changed = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::widgets::primary_button(ui, "New Shortcut").clicked() {
                            self.edit = Some(Edit {
                                index: None,
                                keys: None,
                                recording: true,
                                kind: Kind::Send,
                                command: COMMANDS[0].id,
                                send: String::new(),
                                script: String::new(),
                                button: String::new(),
                                only_when: String::new(),
                                error: None,
                                authorized: false,
                                fixed: false,
                                asked: false,
                            });
                        }
                        if crate::widgets::secondary_button(ui, "Close").clicked() {
                            close = true;
                        }
                    });
                });
                ui.weak(if cfg!(target_os = "macos") {
                    "Copy and paste (⌘C/⌘V) and Quit (⌘Q, the PrzmTerm menu's) cannot be changed."
                } else {
                    "Copy and paste (Ctrl+Shift+C/V) cannot be changed."
                });
            });
        self.edit_dialog(ctx, config_dir, buttons, vault);
        if self.changed {
            self.changed = false;
            let defaults = compile(&defaults()).0;
            // Commands whose built-in key was taken off, kept in the file.
            let off: Vec<Binding> = self
                .unbound
                .iter()
                .filter(|id| self.primary(id).is_none())
                .filter(|id| command(id).is_some_and(|c| c.default.is_some()))
                .map(|id| Binding {
                    command: id.clone(),
                    ..Default::default()
                })
                .collect();
            let same = off.is_empty()
                && defaults.len() == self.rows.len()
                && defaults.iter().zip(&self.rows).all(|(a, b)| a == b);
            let result = if same {
                reset_keymap(config_dir)
            } else {
                write_keymap(
                    config_dir,
                    &Keymap {
                        bindings: self
                            .rows
                            .iter()
                            .map(|(k, b)| Binding {
                                // Keep the text as written ("Ctrl+Tab" stays
                                // Ctrl on macOS) when it still means these keys.
                                keys: match Chord::parse(&b.keys).and_then(|c| Keys::from_chord(&c))
                                {
                                    Ok(same) if same == *k => b.keys.clone(),
                                    _ => k.chord().text(),
                                },
                                ..b.clone()
                            })
                            .chain(off)
                            .collect(),
                        ..Keymap::default()
                    },
                )
            };
            self.error = result.err();
        }
        if !open || close || (escape && self.edit.is_none()) {
            KeymapResult::Closed
        } else {
            KeymapResult::Open
        }
    }

    fn edit_dialog(
        &mut self,
        ctx: &egui::Context,
        config_dir: &Path,
        buttons: &[String],
        vault: Option<&[String]>,
    ) {
        let unlock_request = &mut self.unlock_request;
        // The Send text field, for the Vault menu to type where its cursor is.
        let send_id = egui::Id::unique("keymap-edit-send");
        let Some(edit) = &mut self.edit else { return };
        // Recording: the next key pressed with its modifiers. The modifiers
        // arrive as keys of their own first: they are held, not recorded.
        if edit.recording {
            let pressed = ctx.input_mut(|i| {
                let found = i.events.iter().position(|e| {
                    matches!(e, egui::Event::Key { pressed: true, key, .. }
                        if *key != Key::Escape && !is_modifier(*key))
                });
                let n = found?;
                let egui::Event::Key { key, modifiers, .. } = i.events.remove(n) else {
                    return None;
                };
                if matches!(i.events.get(n), Some(egui::Event::Text(_))) {
                    i.events.remove(n);
                }
                Some(Keys {
                    key,
                    mods: Modifiers {
                        command: modifiers.command,
                        ..modifiers
                    },
                })
            });
            if let Some(keys) = pressed {
                edit.keys = Some(keys);
                edit.recording = false;
                edit.error = None;
                edit.asked = false;
            }
            ctx.request_repaint();
        }
        // The Esc that stops recording does not cancel the dialog too.
        let escape = !edit.recording && ctx.input(|i| i.key_pressed(Key::Escape));
        let mut done = None;
        // A command's "No Shortcut": its key taken off.
        let mut clear = false;
        let shown = egui::Window::new(if edit.index.is_some() || edit.fixed {
            "Change Shortcut"
        } else {
            "New Shortcut"
        })
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
        .resizable(false)
        .show_fit(ctx, |ui| {
            if edit.fixed {
                command_form(ui, edit, &mut done, &mut clear, escape);
                return;
            }
            // One width for the window; every field reaches its right edge.
            const WIDTH: f32 = 470.0;
            const LABEL: f32 = 56.0;
            const GAP: f32 = 12.0;
            // Narrower in a small PrzmTerm window.
            let width = crate::theme::dialog_width(ui, WIDTH);
            let field = width - LABEL - GAP;
            ui.set_width(width);
            let row_h = ui.spacing().interact_size.y;
            egui::Grid::new("keymap-edit")
                .num_columns(2)
                .min_col_width(LABEL)
                .spacing([GAP, 10.0])
                .show(ui, |ui| {
                    ui.label("Keys");
                    ui.allocate_ui_with_layout(
                        egui::vec2(field, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(field);
                            if let Some(keys) = &edit.keys {
                                key_caps_in(ui, Some(keys), false);
                            } else {
                                ui.weak("No key");
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    // With no key yet, recording one is the
                                    // next thing to do.
                                    let record = if edit.keys.is_none() {
                                        crate::widgets::primary_button(ui, "Record")
                                    } else {
                                        crate::widgets::secondary_button(ui, "Record")
                                    };
                                    if record.clicked() {
                                        edit.recording = true;
                                    }
                                },
                            );
                        },
                    );
                    ui.end_row();
                    if edit.asked && edit.keys.is_none() {
                        ui.label("");
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "No key yet: record the keys that will run this shortcut.",
                        );
                        ui.end_row();
                    }
                    if let Some(w) = edit.keys.and_then(|k| k.warning()) {
                        ui.label("");
                        ui.colored_label(ui.visuals().warn_fg_color, w);
                        ui.end_row();
                    }
                    ui.label("Does");
                    let kinds = [Kind::Send, Kind::Command, Kind::Script, Kind::Button];
                    let chosen = kinds.iter().position(|k| *k == edit.kind);
                    if let Some(i) = crate::widgets::segmented_index(
                        ui,
                        chosen,
                        &["Send text", "App command", "Run script", "Press button"],
                    ) {
                        edit.kind = kinds[i];
                    }
                    ui.end_row();
                    ui.label("");
                    match edit.kind {
                        Kind::Command => {
                            let label = command(edit.command).map_or("", |c| c.label);
                            crate::theme::sunken_combos(ui);
                            crate::theme::combo("keymap-command")
                                .width(field)
                                .selected_text(label)
                                .show_ui(ui, |ui| {
                                    crate::theme::menu(ui);
                                    for c in &COMMANDS {
                                        ui.selectable_value(&mut edit.command, c.id, c.label);
                                    }
                                });
                        }
                        Kind::Send => {
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut edit.send)
                                        .id(send_id)
                                        .hint_text("show ip interface brief\\r")
                                        .font(egui::TextStyle::Monospace)
                                        .desired_rows(5)
                                        .desired_width(field),
                                );
                                ui.allocate_ui_with_layout(
                                    egui::vec2(field, row_h),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_min_width(field);
                                        ui.weak("\\r Enter   \\t Tab   \\e Esc   \\p pause 1 s");
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                *unlock_request |= crate::buttonbar::vault_menu(
                                                    ui,
                                                    &mut edit.send,
                                                    send_id,
                                                    vault,
                                                );
                                            },
                                        );
                                    },
                                );
                            });
                        }
                        Kind::Script => {
                            ui.allocate_ui_with_layout(
                                egui::vec2(field, row_h),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Browse…").clicked()
                                        && let Some(name) =
                                            crate::buttonbar::pick_script(Some(config_dir))
                                    {
                                        edit.script = name;
                                    }
                                    ui.add(
                                        egui::TextEdit::singleline(&mut edit.script)
                                            .hint_text("script name")
                                            .desired_width(ui.available_width()),
                                    );
                                },
                            );
                        }
                        Kind::Button => {
                            crate::theme::sunken_combos(ui);
                            crate::theme::combo("keymap-button")
                                .width(field)
                                .selected_text(if edit.button.is_empty() {
                                    "choose a button"
                                } else {
                                    edit.button.as_str()
                                })
                                .show_ui(ui, |ui| {
                                    crate::theme::compact_menu(ui);
                                    if buttons.is_empty() {
                                        ui.weak("No buttons yet");
                                    }
                                    for b in buttons {
                                        ui.selectable_value(&mut edit.button, b.clone(), b);
                                    }
                                });
                        }
                    }
                    ui.end_row();
                    if edit.kind == Kind::Send {
                        ui.label("Only when").on_hover_text(
                            "A regular expression for the end of the line, right before the \
cursor (the prompt): the text is sent only when it matches",
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut edit.only_when)
                                .hint_text("(?i)password:|senha:   (empty: always)")
                                .font(egui::TextStyle::Monospace)
                                .desired_width(field),
                        );
                        ui.end_row();
                    }
                });
            if let Some(e) = &edit.error {
                ui.add_space(4.0);
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            // The form and its buttons, set apart.
            ui.add_space(crate::theme::SPACE_8);
            ui.separator();
            ui.add_space(crate::theme::SPACE_4);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::widgets::primary_button(ui, "Save").clicked() {
                        done = Some(true);
                    }
                    if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                        done = Some(false);
                    }
                });
            });
        });
        // Always over the shortcuts window, even when that one was clicked
        // last: a dialog seen before would otherwise open behind it.
        if let Some(shown) = shown {
            ctx.move_to_top(shown.response.layer_id);
        }
        if edit.recording && record_window(ctx, edit) {
            edit.recording = false;
            // A new shortcut is nothing without its keys.
            edit.asked = edit.keys.is_none() && !edit.fixed;
        }
        if clear {
            if let Some(edit) = self.edit.take() {
                if let Some(i) = edit.index {
                    self.rows.remove(i);
                }
                self.unbound.insert(edit.command.to_string());
                self.changed = true;
            }
            return;
        }
        match done {
            Some(true) => self.save_edit(),
            Some(false) => {
                self.edit = None;
                self.pending = None;
            }
            None => {}
        }
    }

    /// Checks the dialog's shortcut, then saves it and closes the dialog.
    fn save_edit(&mut self) {
        let Some(edit) = &mut self.edit else { return };
        let Some(keys) = edit.keys else {
            if edit.fixed {
                edit.error = Some("Record the keys first.".into());
            } else {
                edit.asked = true;
            }
            return;
        };
        let mut b = Binding {
            keys: keys.chord().text(),
            ..Default::default()
        };
        match edit.kind {
            Kind::Command => b.command = edit.command.into(),
            Kind::Send => {
                b.send = edit.send.clone();
                b.only_when = edit.only_when.trim().to_string();
            }
            Kind::Script => b.script = edit.script.trim().to_string(),
            Kind::Button => b.button = edit.button.trim().to_string(),
        }
        if let Err(e) = b.does() {
            edit.error = Some(match edit.kind {
                Kind::Send => "Type the text to send.".into(),
                Kind::Script => "Choose a script.".into(),
                Kind::Button => "Choose a button.".into(),
                Kind::Command => e,
            });
            return;
        }
        if let Err(e) = crate::buttonbar::check_only_when(&b.only_when) {
            edit.error = Some(e);
            return;
        }
        if uses_vault(&b.send) && !edit.authorized {
            self.pending = Some(Pending::Save);
            self.master_request = true;
            return;
        }
        if let Some((i, _)) = self
            .rows
            .iter()
            .enumerate()
            .find(|(i, (k, _))| *k == keys && Some(*i) != edit.index)
        {
            edit.error = Some(format!(
                "{} already does: {}",
                keys.label(),
                Self::describe(&self.rows[i].1)
            ));
            return;
        }
        if !b.command.is_empty() {
            self.unbound.remove(&b.command);
        }
        match edit.index {
            Some(i) => self.rows[i] = (keys, b),
            None => self.rows.push((keys, b)),
        }
        self.edit = None;
        self.changed = true;
    }
}

/// The dialog of one of PrzmTerm's commands (its pencil): the command,
/// then its keys, then the buttons, each part set apart by a line.
fn command_form(
    ui: &mut egui::Ui,
    edit: &mut Edit,
    done: &mut Option<bool>,
    clear: &mut bool,
    escape: bool,
) {
    const WIDTH: f32 = 400.0;
    let pal = crate::theme::p();
    let Some(cmd) = command(edit.command) else {
        return;
    };
    ui.set_width(WIDTH);
    ui.label(
        egui::RichText::new("PrzmTerm command")
            .font(crate::theme::caption_font())
            .color(pal.text_secondary),
    );
    ui.label(
        egui::RichText::new(cmd.label)
            .font(crate::theme::section_font())
            .color(pal.text_primary),
    );
    ui.add_space(crate::theme::SPACE_8);
    ui.separator();
    ui.add_space(crate::theme::SPACE_4);
    ui.label(egui::RichText::new("Keys").color(pal.text_primary));
    ui.horizontal(|ui| {
        let record_w = 76.0;
        egui::Frame::new()
            .fill(pal.bg_input)
            .corner_radius(crate::theme::RADIUS_CONTROL)
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.set_width(WIDTH - record_w - 12.0 - ui.spacing().item_spacing.x);
                ui.set_min_height(22.0);
                ui.horizontal(|ui| {
                    if let Some(keys) = &edit.keys {
                        key_caps_in(ui, Some(keys), false);
                    } else {
                        ui.label(egui::RichText::new("No key").color(pal.text_disabled));
                    }
                });
            });
        if crate::widgets::secondary_button(ui, "Record").clicked() {
            edit.recording = true;
        }
    });
    if let Some(w) = edit.keys.and_then(|k| k.warning()) {
        ui.colored_label(pal.warning, w);
    }
    let built_in = cmd
        .default
        .and_then(|d| Chord::parse(d).and_then(|c| Keys::from_chord(&c)).ok())
        .map_or("Built in: no key".to_string(), |k| {
            format!("Built in: {}", k.label())
        });
    ui.label(
        egui::RichText::new(built_in)
            .font(crate::theme::caption_font())
            .color(pal.text_secondary),
    );
    if let Some(e) = &edit.error {
        ui.colored_label(pal.danger_text, e);
    }
    ui.add_space(crate::theme::SPACE_8);
    ui.separator();
    ui.add_space(crate::theme::SPACE_4);
    ui.horizontal(|ui| {
        if edit.keys.is_some()
            && crate::widgets::secondary_button(ui, "No Shortcut")
                .on_hover_text("Leave the command without a key")
                .clicked()
        {
            *clear = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::widgets::primary_button(ui, "Save").clicked() {
                *done = Some(true);
            }
            if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                *done = Some(false);
            }
        });
    });
}

/// A section of the shortcuts list: its title, a word about it, a line.
fn heading(ui: &mut egui::Ui, title: &str, aside: &str) {
    let pal = crate::theme::p();
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .font(crate::theme::section_font())
                .color(pal.text_primary),
        );
        ui.label(
            egui::RichText::new(aside)
                .font(crate::theme::caption_font())
                .color(pal.text_secondary),
        );
    });
}

/// A row of the shortcuts list, 30 points tall, with a thin line above it
/// unless it is the first.
fn list_row(ui: &mut egui::Ui, line_above: bool, add: impl FnOnce(&mut egui::Ui)) {
    let rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), 30.0));
    if line_above {
        ui.painter().hline(
            rect.x_range(),
            rect.top(),
            egui::Stroke::new(1.0, crate::theme::p().border_subtle),
        );
    }
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(4.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        add,
    );
    ui.advance_cursor_after_rect(rect);
}

/// Keys as key caps (`Ctrl` `Shift` `T`), or a dash for none. In a
/// right-to-left row: the caps are added last key first.
fn key_caps(ui: &mut egui::Ui, keys: Option<&Keys>) {
    key_caps_in(ui, keys, true);
}

/// [`key_caps`] in a row going right to left (`rtl`) or left to right.
fn key_caps_in(ui: &mut egui::Ui, keys: Option<&Keys>, rtl: bool) {
    let pal = crate::theme::p();
    let Some(keys) = keys else {
        ui.add_space(crate::theme::SPACE_8);
        ui.label(
            egui::RichText::new("—")
                .monospace()
                .color(pal.text_disabled),
        );
        ui.add_space(crate::theme::SPACE_8);
        return;
    };
    ui.add_space(crate::theme::SPACE_4);
    let mut caps = keys.caps();
    if rtl {
        caps.reverse();
    }
    caps_row(ui, &caps);
}

/// The size of one key cap.
fn cap_size(ui: &egui::Ui, text: &str) -> egui::Vec2 {
    let font = egui::FontId::monospace(crate::theme::TEXT_MONO);
    let width = ui.fonts_mut(|f| {
        f.layout_no_wrap(text.to_string(), font, egui::Color32::WHITE)
            .size()
            .x
    });
    egui::vec2((width + 12.0).max(22.0), 20.0)
}

/// Key caps side by side, 4 points apart.
fn caps_row(ui: &mut egui::Ui, caps: &[String]) {
    let pal = crate::theme::p();
    let font = egui::FontId::monospace(crate::theme::TEXT_MONO);
    let spacing = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 4.0;
    for cap in caps {
        let galley = ui
            .painter()
            .layout_no_wrap(cap.clone(), font.clone(), pal.text_primary);
        let (rect, _) = ui.allocate_exact_size(cap_size(ui, cap), egui::Sense::hover());
        let painter = ui.painter();
        // A key: a little deeper at the bottom.
        painter.rect_filled(rect, crate::theme::RADIUS_MARK, pal.border_strong);
        painter.rect_filled(
            rect.with_max_y(rect.max.y - 2.0),
            crate::theme::RADIUS_MARK,
            pal.bg_input,
        );
        painter.rect_stroke(
            rect,
            crate::theme::RADIUS_MARK,
            egui::Stroke::new(1.0, pal.border_strong),
            egui::StrokeKind::Inside,
        );
        painter.galley(
            egui::pos2(
                rect.center().x - galley.size().x / 2.0,
                rect.center().y - galley.size().y / 2.0 - 1.0,
            ),
            galley,
            pal.text_primary,
        );
    }
    ui.spacing_mut().item_spacing.x = spacing;
}

/// The window that records the keys of a shortcut, over its dialog: it
/// shows the modifiers held until a key comes (the caller takes the key).
/// True when it is left without one: Cancel or Esc.
fn record_window(ctx: &egui::Context, edit: &Edit) -> bool {
    let pal = crate::theme::p();
    let held = held_caps(ctx.input(|i| i.modifiers));
    let mut stop = ctx.input(|i| i.key_pressed(Key::Escape));
    let what = if edit.fixed {
        command(edit.command).map_or("this command".to_string(), |c| c.label.to_string())
    } else {
        "this shortcut".to_string()
    };
    egui::Modal::new(egui::Id::unique("keymap-record"))
        .frame(crate::theme::question_frame(ctx))
        .show(ctx, |ui| {
            ui.set_width(crate::theme::DIALOG_WIDTH);
            ui.label(
                egui::RichText::new("Record Keys")
                    .font(crate::theme::section_font())
                    .color(pal.text_primary),
            );
            ui.label(
                egui::RichText::new(format!("Press the keys for {what}."))
                    .color(pal.text_secondary),
            );
            ui.add_space(crate::theme::SPACE_8);
            egui::Frame::new()
                .fill(pal.bg_input)
                .stroke(egui::Stroke::new(1.0, pal.primary))
                .corner_radius(crate::theme::RADIUS_CONTROL)
                .inner_margin(egui::Margin::symmetric(8, 16))
                .show(ui, |ui| {
                    let width = ui.available_width();
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.set_min_height(20.0);
                        if held.is_empty() {
                            let text = egui::RichText::new("Waiting for the keys…")
                                .italics()
                                .color(pal.text_secondary);
                            let galley = egui::WidgetText::from(text.clone()).into_galley(
                                ui,
                                Some(egui::TextWrapMode::Extend),
                                f32::INFINITY,
                                egui::TextStyle::Body,
                            );
                            ui.add_space(((width - galley.size().x) / 2.0).max(0.0));
                            ui.label(text);
                        } else {
                            // The modifiers held, then room for the key.
                            let mut caps = held.clone();
                            caps.push("…".into());
                            let caps_w: f32 = caps.iter().map(|c| cap_size(ui, c).x).sum::<f32>()
                                + 4.0 * (caps.len() - 1) as f32;
                            ui.add_space(((width - caps_w) / 2.0).max(0.0));
                            caps_row(ui, &caps);
                        }
                    });
                });
            ui.add_space(crate::theme::SPACE_8);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Esc cancels")
                        .font(crate::theme::caption_font())
                        .color(pal.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                        stop = true;
                    }
                });
            });
        });
    ctx.request_repaint();
    stop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_compile_without_clashes() {
        let (rows, errors) = compile(&defaults());
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            rows.len(),
            COMMANDS.iter().filter(|c| c.default.is_some()).count()
        );
        for c in &COMMANDS {
            assert!(command(c.id).is_some());
        }
    }

    #[test]
    fn a_key_taken_off_stays_off() {
        // Find and the three zoom keys taken off: kept as `keys = ""`, not
        // added back as an older file's would be.
        let dir = tempfile::tempdir().unwrap();
        let off = |id: &str| Binding {
            command: id.into(),
            ..Default::default()
        };
        let mut bindings = defaults().bindings;
        bindings.retain(|b| {
            !["find", "zoom_in", "zoom_out", "zoom_reset"].contains(&b.command.as_str())
        });
        bindings.extend(["find", "zoom_in", "zoom_out", "zoom_reset"].map(off));
        write_keymap(
            dir.path(),
            &Keymap {
                bindings,
                ..Keymap::default()
            },
        )
        .unwrap();
        let loaded = Shortcuts::load(Some(dir.path()));
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        for id in ["find", "zoom_in", "zoom_out", "zoom_reset"] {
            assert!(loaded.label_for(id).is_none(), "{id} came back");
            assert!(loaded.unbound.iter().any(|u| u == id));
        }
        assert!(loaded.label_for("new_tab").is_some(), "the others stay");
        // The editor shows them with no key and writes them back the same.
        let editor = KeymapEditor::new(&loaded);
        assert!(editor.primary("find").is_none());
        assert!(editor.primary("new_tab").is_some());
    }

    #[test]
    fn older_files_get_free_later_keys_and_equals_takes_plus() {
        let (mut rows, _) = compile(&Keymap {
            bindings: vec![Binding {
                keys: "Cmd+0".into(),
                send: "zero".into(),
                ..Default::default()
            }],
            ..Keymap::default()
        });
        add_later_keys(&mut rows, &[]);
        let commands: Vec<&str> = rows.iter().map(|(_, b)| b.command.as_str()).collect();
        // Quit has a key outside macOS only (⌘Q is the menu's there).
        let quit: &[&str] = if cfg!(target_os = "macos") {
            &[]
        } else {
            &["quit"]
        };
        assert_eq!(
            commands,
            [&["", "zoom_in", "zoom_out", "find"][..], quit].concat()
        );
        // A file that binds one of them keeps its own choice.
        let before = rows.len();
        add_later_keys(&mut rows, &[]);
        assert_eq!(rows.len(), before);
        let (keys, _) = &rows[1];
        let mut plus = keys.mods;
        plus.shift = true;
        assert!(keys.matches(Key::Plus, plus));
        assert!(keys.matches(Key::Equals, keys.mods));
        assert!(!keys.matches(Key::Minus, keys.mods));
    }

    #[test]
    fn keys_round_trip_and_clashes_are_reported() {
        for text in [
            "Cmd+Shift+T",
            "Ctrl+Tab",
            "Alt+F5",
            "F1",
            "Ctrl+Alt+Shift+K",
        ] {
            let keys = Keys::from_chord(&Chord::parse(text).unwrap()).unwrap();
            assert_eq!(
                Keys::from_chord(&keys.chord()).unwrap(),
                keys,
                "{text} → {}",
                keys.chord().text()
            );
        }
        let keymap = Keymap {
            bindings: vec![
                Binding {
                    keys: "F5".into(),
                    send: "a".into(),
                    ..Default::default()
                },
                Binding {
                    keys: "f5".into(),
                    send: "b".into(),
                    ..Default::default()
                },
                Binding {
                    keys: "F6".into(),
                    command: "fly".into(),
                    ..Default::default()
                },
                Binding {
                    keys: "Cmd+Nope".into(),
                    send: "c".into(),
                    ..Default::default()
                },
            ],
            ..Keymap::default()
        };
        let (rows, errors) = compile(&keymap);
        assert_eq!(rows.len(), 1);
        assert_eq!(errors.len(), 3, "{errors:?}");
    }

    #[test]
    fn warnings_for_keys_that_get_in_the_way() {
        let keys = |t: &str| Keys::from_chord(&Chord::parse(t).unwrap()).unwrap();
        assert!(keys("A").warning().is_some());
        assert!(keys("F5").warning().is_none());
        assert!(keys("Cmd+Shift+T").warning().is_none());
        assert!(keys("Alt+1").warning().is_none());
    }

    #[test]
    fn a_shortcut_is_taken_from_the_input_with_exact_modifiers() {
        let shortcuts = Shortcuts {
            bindings: compile(&defaults()).0,
            unbound: Vec::new(),
            errors: Vec::new(),
        };
        let press = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        // What the platform reports for ⌘ / Ctrl.
        let cmd = if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD | Modifiers::COMMAND
        } else {
            Modifiers::CTRL | Modifiers::COMMAND
        };
        let mut events = vec![
            press(Key::T, cmd),
            press(Key::T, cmd | Modifiers::SHIFT),
            egui::Event::Text("x".into()),
        ];
        let taken = shortcuts.take_from(&mut events);
        let other = shortcuts.take_from(&mut events);
        assert_eq!(
            events.len(),
            1,
            "the shortcut and its text are gone: {events:?}"
        );
        assert_eq!(taken.unwrap().command, "new_tab", "only the exact chord");
        assert!(other.is_none(), "Cmd+T alone is not a shortcut");
        assert!(shortcuts.label_for("new_tab").is_some());
    }
}
