//! PrzmTerm's Settings: its own preferences (General, Appearance, Mouse)
//! and the defaults of every session (the global settings), in one window
//! whose changes are kept until Save.

use std::path::{Path, PathBuf};

use eframe::egui;
use przmterm_session::Folder;
use przmterm_session::preferences::{
    Look, MIN_OPACITY, MouseOptions, PasteButton, Preferences, Transparency, Unfocused,
};

use crate::editor::{Editor, EditorPages};
use crate::shell::{self, Footer, Shell};
use crate::widgets::{section, segmented_control, settings_row, toggle_switch};

/// The PrzmTerm pages of the side menu; the session defaults' pages are
/// the editor's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Nav {
    General,
    Appearance,
    Mouse,
    Tabs,
    Session,
}

impl Nav {
    const APP: [Nav; 4] = [Nav::General, Nav::Appearance, Nav::Mouse, Nav::Tabs];

    fn label(self) -> &'static str {
        match self {
            Nav::General => "General",
            Nav::Appearance => "Appearance",
            Nav::Mouse => "Mouse",
            Nav::Tabs => "Tabs",
            Nav::Session => "Session defaults",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Nav::General => "Updates, where the settings are kept, passwords and shortcuts.",
            Nav::Appearance => "How PrzmTerm's own window looks.",
            Nav::Mouse => "What the mouse does in the terminal, for the whole app.",
            Nav::Tabs => "How tabs are shown, opened, closed and switched.",
            Nav::Session => "",
        }
    }
}

/// What the window asks the app to open (it stays open behind them).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    Vault,
    Shortcuts,
    SettingsFolder,
    BackUp,
    Restore,
    Diagnostics,
}

pub enum SettingsResult {
    Open,
    /// Closed without saving: the look shown goes back to the saved one.
    Cancel,
    /// Saved. `before` is the preferences as they were when the window
    /// opened: only what changed since is taken (Diagnostics may have
    /// changed the rest meanwhile). `sessions`: the session defaults were
    /// saved, with this message.
    Saved {
        prefs: Box<Preferences>,
        before: Box<Preferences>,
        sessions: Option<String>,
    },
}

pub struct SettingsWindow {
    nav: Nav,
    /// The global settings (`defaults.toml`).
    pub editor: Editor,
    /// The preferences being edited, and as they were.
    prefs: Preferences,
    before: Preferences,
    /// The look on screen (previewed before it is saved).
    shown_look: Look,
    /// The settings folder in use, shown on General.
    pub folder: Option<PathBuf>,
    /// Save was pressed while the session defaults ask which sessions
    /// take them.
    saving: bool,
    requests: Vec<Request>,
    shell: Shell,
}

impl SettingsWindow {
    /// The see-through background as being edited: shown at once, before
    /// it is saved.
    pub fn transparency(&self) -> Transparency {
        self.prefs.transparency
    }

    /// Opens on General, or on the session defaults (`sessions`).
    pub fn new(config_dir: &Path, prefs: &Preferences, sessions: bool) -> Self {
        Self {
            nav: if sessions { Nav::Session } else { Nav::General },
            editor: Editor::global(config_dir),
            prefs: prefs.clone(),
            before: prefs.clone(),
            shown_look: prefs.look,
            folder: Some(config_dir.to_path_buf()),
            saving: false,
            requests: Vec::new(),
            shell: Shell::new(egui::Id::unique("przm-settings"), "Settings"),
        }
    }

    /// What was asked for since the last call.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    fn prefs_dirty(&self) -> bool {
        self.prefs != self.before
    }

    /// The page's preferences differ from the built-in ones.
    fn can_restore_app(&self) -> bool {
        let built_in = Preferences::default();
        match self.nav {
            Nav::General => {
                self.prefs.check_for_updates != built_in.check_for_updates
                    || self.prefs.debug_log != built_in.debug_log
            }
            Nav::Appearance => self.prefs.look != built_in.look,
            Nav::Mouse => self.prefs.mouse != MouseOptions::default(),
            Nav::Tabs => self.prefs.tabs != built_in.tabs,
            Nav::Session => false,
        }
    }

    fn restore_app(&mut self) {
        let built_in = Preferences::default();
        match self.nav {
            Nav::General => {
                self.prefs.check_for_updates = built_in.check_for_updates;
                self.prefs.debug_log = built_in.debug_log;
            }
            Nav::Appearance => self.prefs.look = built_in.look,
            Nav::Mouse => self.prefs.mouse = MouseOptions::default(),
            Nav::Tabs => self.prefs.tabs = built_in.tabs,
            Nav::Session => {}
        }
    }

    /// Draws the window. `in_front` is false while a window it opened (the
    /// vault, shortcuts, the folder dialog) is in front.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        config_dir: &Path,
        root: &Folder,
        in_front: bool,
    ) -> SettingsResult {
        let pages = EditorPages::new(&mut self.editor, config_dir, root);
        // The session defaults ask which sessions take the change first.
        if let Some(done) = self.editor.scope_answer(ctx, config_dir) {
            self.saving = false;
            match done {
                Ok(message) => return self.saved(Some(message)),
                Err(e) => self.editor.set_error(e),
            }
        } else if self.saving && !self.editor.asking_scope() {
            // Back from the question: not saved.
            self.saving = false;
        }

        let errors = pages.errors(&self.editor);
        let nav_items = pages.nav_items(&self.editor, &errors);
        let footer = Footer {
            dirty: self.prefs_dirty() || self.editor.is_dirty(),
            errors: errors.len(),
            can_restore: match self.nav {
                Nav::Session => pages.can_restore(&self.editor),
                _ => self.can_restore_app(),
            },
            enter_saves: self.editor.enter_saves(),
        };
        let nav = self.nav;
        let current = pages.page_index(&self.editor);
        let mut picked_app = None;
        let mut picked_page = None;
        let mut to_terminal = false;
        let in_front = in_front && !self.editor.asking_scope() && !self.editor.keyword_popup();
        let asked = self.shell.show(
            ctx,
            footer,
            in_front,
            |ui| {
                shell::nav_group(ui, "PrzmTerm");
                for item in Nav::APP {
                    if shell::nav_item(ui, nav == item, item.label(), false).clicked() {
                        picked_app = Some(item);
                    }
                }
                ui.add_space(crate::theme::SPACE_8);
                shell::nav_group(ui, "Session defaults");
                for (i, (label, error)) in nav_items.iter().enumerate() {
                    let chosen = nav == Nav::Session && current == i;
                    if shell::nav_item(ui, chosen, label, *error).clicked() {
                        picked_page = Some(i);
                    }
                }
            },
            |ui| match nav {
                Nav::Session => pages.page_ui(&mut self.editor, ui, root, &errors),
                Nav::General => {
                    shell::page_title(ui, nav.label(), nav.about());
                    general_page(
                        ui,
                        &mut self.prefs,
                        self.folder.as_deref(),
                        &mut self.requests,
                    );
                }
                Nav::Appearance => {
                    shell::page_title(ui, nav.label(), nav.about());
                    to_terminal = appearance_page(ui, &mut self.prefs);
                }
                Nav::Mouse => {
                    shell::page_title(ui, nav.label(), nav.about());
                    mouse_page(ui, &mut self.prefs.mouse);
                }
                Nav::Tabs => {
                    shell::page_title(ui, nav.label(), nav.about());
                    tabs_page(ui, &mut self.prefs.tabs);
                }
            },
        );
        if let Some(item) = picked_app {
            self.nav = item;
        }
        if to_terminal {
            picked_page = pages.terminal_index(&self.editor);
        }
        if let Some(i) = picked_page {
            self.nav = Nav::Session;
            pages.set_page(&mut self.editor, i);
        }
        // The look is shown as it is chosen; Cancel takes it back.
        if self.prefs.look != self.shown_look {
            crate::theme::set_look(ctx, self.prefs.look);
            self.shown_look = self.prefs.look;
        }
        if asked.restore {
            match self.nav {
                Nav::Session => pages.restore_page(&mut self.editor),
                _ => self.restore_app(),
            }
        }
        if asked.cancel {
            return SettingsResult::Cancel;
        }
        if asked.save {
            if self.editor.is_dirty() {
                match pages.try_save(&mut self.editor) {
                    Ok(Some(message)) => return self.saved(Some(message)),
                    Ok(None) => self.saving = true,
                    Err(e) => {
                        self.editor.set_error(e);
                        self.nav = Nav::Session;
                    }
                }
            } else {
                return self.saved(None);
            }
        }
        SettingsResult::Open
    }

    fn saved(&self, sessions: Option<String>) -> SettingsResult {
        SettingsResult::Saved {
            prefs: Box::new(self.prefs.clone()),
            before: Box::new(self.before.clone()),
            sessions,
        }
    }
}

/// Takes into `prefs` what was changed in the Settings window (`saved`
/// against `before`, as it opened), and keeps what changed elsewhere while
/// it was open (the Diagnostics and Software Update windows, the session
/// list). Every preference the window shows is here.
pub fn apply_saved(prefs: &mut Preferences, saved: &Preferences, before: &Preferences) {
    if saved.look != before.look {
        prefs.look = saved.look;
    }
    if saved.mouse != before.mouse {
        prefs.mouse = saved.mouse;
    }
    if saved.tabs != before.tabs {
        prefs.tabs = saved.tabs.clone();
    }
    if saved.check_for_updates != before.check_for_updates {
        prefs.check_for_updates = saved.check_for_updates;
    }
    if saved.debug_log != before.debug_log {
        prefs.debug_log = saved.debug_log;
    }
    if saved.transparency != before.transparency {
        prefs.transparency = saved.transparency;
    }
    if saved.zmodem_receive != before.zmodem_receive {
        prefs.zmodem_receive = saved.zmodem_receive;
    }
    // Only the option set here: the list's width, page and pin change
    // outside the window and are kept as they are now.
    if saved.session_list.open != before.session_list.open {
        prefs.session_list.open = saved.session_list.open;
    }
}

/// Updates, the settings folder, the vault, shortcuts and the detailed log.
/// How tabs open, close and are switched.
fn tabs_page(ui: &mut egui::Ui, tabs: &mut przmterm_session::preferences::TabOptions) {
    use przmterm_session::preferences::{TabDoubleClick, TabOverflow};
    section(ui, "Tab bar", "", |ui| {
        let why = match tabs.overflow {
            TabOverflow::Wrap => "The bar takes another row for them",
            TabOverflow::Scroll => {
                "The bar stays one row: arrows scroll it, and a list beside them has every tab"
            }
        };
        settings_row(ui, "Tabs that do not fit", why, |ui| {
            segmented_control(
                ui,
                &mut tabs.overflow,
                &[
                    (TabOverflow::Scroll, "One row"),
                    (TabOverflow::Wrap, "More rows"),
                ],
            )
        });
        settings_row(
            ui,
            "Active tab colour",
            "Default: the terminal's background, so the tab and its terminal are one",
            |ui| {
                ui.horizontal(|ui| {
                    let mut own = tabs.active_color.is_some();
                    let before = own;
                    segmented_control(ui, &mut own, &[(false, "Default"), (true, "Custom")]);
                    if own != before {
                        tabs.active_color = own.then(|| "#2563eb".to_string());
                    }
                    if let Some(hex) = &mut tabs.active_color {
                        let mut rgb =
                            przmterm_session::parse_color(hex).unwrap_or([0x25, 0x63, 0xeb]);
                        if crate::colorpick::button(ui, &mut rgb).changed() {
                            *hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                        }
                    }
                });
            },
        );
    });
    section(ui, "Mouse", "", |ui| {
        settings_row(
            ui,
            "Double-click on a tab",
            "A double click on the empty bar still opens a new tab",
            |ui| {
                crate::widgets::combo(ui, "tab-double-click", tabs.double_click.label(), |ui| {
                    for choice in TabDoubleClick::ALL {
                        ui.selectable_value(&mut tabs.double_click, choice, choice.label());
                    }
                });
            },
        );
    });
    section(ui, "Opening and closing", "", |ui| {
        settings_row(
            ui,
            "Confirm closing connected tabs",
            "Ask before a tab, a pane or the window with a connected session closes",
            |ui| toggle_switch(ui, &mut tabs.confirm_close, ""),
        );
        settings_row(
            ui,
            "Reuse disconnected tabs",
            "Opening a session reconnects in its disconnected tab instead of opening another",
            |ui| toggle_switch(ui, &mut tabs.reuse_disconnected, ""),
        );
        settings_row(
            ui,
            "Number tabs of the same session",
            "While a session is open in more than one tab: “router (1)”, “router (2)”…, each keeping its number",
            |ui| toggle_switch(ui, &mut tabs.number_duplicates, ""),
        );
    });
    section(ui, "Keyboard", "", |ui| {
        settings_row(
            ui,
            "Ctrl+Tab goes to the tab used last",
            "Like switching programs: press Tab again, Ctrl held, to go further back. \
             Off, Ctrl+Tab goes to the next tab on the right.",
            |ui| toggle_switch(ui, &mut tabs.recent_first, ""),
        );
        let (keys, why) = if cfg!(target_os = "macos") {
            (
                "⌘1 to ⌘9 go to that tab",
                "⌘1 the first tab, ⌘2 the second…",
            )
        } else {
            (
                "Alt+1 to Alt+9 go to that tab",
                "Off, Alt+number reaches the shell (bash uses it to repeat a command)",
            )
        };
        settings_row(ui, keys, why, |ui| {
            toggle_switch(ui, &mut tabs.number_keys, "")
        });
    });
}

fn general_page(
    ui: &mut egui::Ui,
    prefs: &mut Preferences,
    folder: Option<&Path>,
    requests: &mut Vec<Request>,
) {
    section(ui, "Updates", "", |ui| {
        settings_row(
            ui,
            "Check for updates",
            "Look for a newer PrzmTerm when it starts",
            |ui| toggle_switch(ui, &mut prefs.check_for_updates, ""),
        );
    });
    section(ui, "Settings folder", "", |ui| {
        settings_row(
            ui,
            "Folder",
            "Sessions, defaults, buttons, keywords, scripts and the vault. A synced \
             folder shares them between computers.",
            |ui| {
                let mut shown = folder.map(|f| f.display().to_string()).unwrap_or_default();
                ui.add_enabled_ui(false, |ui| {
                    crate::widgets::mono_field(ui, &mut shown, "");
                });
                if crate::widgets::secondary_button(ui, "Change…").clicked() {
                    requests.push(Request::SettingsFolder);
                }
            },
        );
        settings_row(
            ui,
            "Backup",
            "Everything in one file; passwords stay in the keychain",
            |ui| {
                ui.horizontal(|ui| {
                    if crate::widgets::secondary_button(ui, "Back up…").clicked() {
                        requests.push(Request::BackUp);
                    }
                    if crate::widgets::secondary_button(ui, "Restore or import…").clicked() {
                        requests.push(Request::Restore);
                    }
                });
            },
        );
    });
    section(ui, "Transfers", "", |ui| {
        use przmterm_session::preferences::ZmodemReceive;
        let why = match prefs.zmodem_receive {
            ZmodemReceive::Ask => "Files the other side sends with sz: asks where to save them",
            ZmodemReceive::Downloads => "Files the other side sends with sz go to Downloads",
            ZmodemReceive::Refuse => "Files the other side sends with sz are refused",
        };
        settings_row(ui, "Zmodem downloads", why, |ui| {
            segmented_control(
                ui,
                &mut prefs.zmodem_receive,
                &[
                    (ZmodemReceive::Ask, "Ask"),
                    (ZmodemReceive::Downloads, "Downloads"),
                    (ZmodemReceive::Refuse, "Refuse"),
                ],
            )
        });
    });
    section(ui, "Passwords and keys", "", |ui| {
        settings_row(
            ui,
            "Password vault",
            "User names, passwords and key passphrases, encrypted",
            |ui| {
                if crate::widgets::secondary_button(ui, "Open vault…").clicked() {
                    requests.push(Request::Vault);
                }
            },
        );
        settings_row(
            ui,
            "Keyboard shortcuts",
            "Keys for commands, text, scripts and buttons",
            |ui| {
                if crate::widgets::secondary_button(ui, "Edit shortcuts…").clicked() {
                    requests.push(Request::Shortcuts);
                }
            },
        );
    });
    section(ui, "Troubleshooting", "", |ui| {
        settings_row(
            ui,
            "Detailed log",
            "PrzmTerm's steps in detail in its log file, until turned off",
            |ui| {
                ui.horizontal(|ui| {
                    toggle_switch(ui, &mut prefs.debug_log, "");
                    if crate::widgets::secondary_button(ui, "Diagnostics…").clicked() {
                        requests.push(Request::Diagnostics);
                    }
                });
            },
        );
    });
}

/// The interface's look. True when the link to the terminal's colours was
/// clicked.
fn appearance_page(ui: &mut egui::Ui, prefs: &mut Preferences) -> bool {
    let mut to_terminal = false;
    section(ui, "Interface", "", |ui| {
        settings_row(
            ui,
            "Look",
            "System follows the computer's dark or light mode",
            |ui| segmented_control(ui, &mut prefs.look, &Look::ALL.map(|l| (l, l.label()))),
        );
        use przmterm_session::preferences::SideOpen;
        // Short, and close in length: the window keeps its size whichever
        // is chosen.
        let why = match prefs.session_list.open {
            SideOpen::Delayed => "Unpinned: opens when the pointer rests on a tab",
            SideOpen::Hover => "Unpinned: opens when the pointer is on a tab",
            SideOpen::Click => "Unpinned: opens on a click or its shortcut",
        };
        settings_row(ui, "Open the side panel", why, |ui| {
            segmented_control(
                ui,
                &mut prefs.session_list.open,
                &[
                    (SideOpen::Delayed, "After a moment"),
                    (SideOpen::Hover, "At once"),
                    (SideOpen::Click, "On click"),
                ],
            )
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.weak("The terminal's colours are in ");
            to_terminal = ui.link("Session defaults › Terminal").clicked();
            ui.weak(" (every session) and in Font, Colors and Cursor (one tab).");
        });
    });
    // Not on Windows yet (see main: the window keeps an opaque surface).
    if !cfg!(windows) {
        transparency_section(ui, &mut prefs.transparency);
    }
    to_terminal
}

/// The desktop seen through the window: on or off when PrzmTerm starts,
/// how much at once.
fn transparency_section(ui: &mut egui::Ui, t: &mut Transparency) {
    section(
        ui,
        "Transparency",
        "The terminal, the tabs and the session list let the desktop through; text, menus and dialogs stay solid",
        |ui| {
            let why = if cfg!(target_os = "linux") {
                "Needs a desktop that composites its windows"
            } else {
                ""
            };
            settings_row(ui, "See-through window", why, |ui| {
                toggle_switch(ui, &mut t.enabled, "")
            });
            ui.add_enabled_ui(t.enabled, |ui| {
                settings_row(ui, "Opacity", "How solid the background is", |ui| {
                    ui.add(egui::Slider::new(&mut t.opacity, MIN_OPACITY..=100).suffix(" %"))
                });
                settings_row(ui, "Behind other windows", "", |ui| {
                    segmented_control(
                        ui,
                        &mut t.unfocused,
                        &[
                            (Unfocused::Keep, "See-through"),
                            (Unfocused::Opaque, "Solid"),
                        ],
                    )
                });
            });
        },
    );
}

/// What the mouse does in the terminal.
fn mouse_page(ui: &mut egui::Ui, mouse: &mut MouseOptions) {
    section(ui, "Selecting and pasting", "", |ui| {
        settings_row(
            ui,
            "Copy on select",
            "Copies what is selected at once",
            |ui| toggle_switch(ui, &mut mouse.copy_on_select, ""),
        );
        let mut paste = mouse.paste.then_some(mouse.paste_button);
        settings_row(
            ui,
            "Paste with",
            // Only what the chosen button changes.
            if paste == Some(PasteButton::Right) {
                "The terminal then has no right-click menu"
            } else {
                ""
            },
            |ui| {
                segmented_control(
                    ui,
                    &mut paste,
                    &[
                        (None, "Off"),
                        (Some(PasteButton::Middle), "Middle"),
                        (Some(PasteButton::Right), "Right"),
                    ],
                )
            },
        );
        mouse.paste = paste.is_some();
        if let Some(button) = paste {
            mouse.paste_button = button;
        }
        settings_row(
            ui,
            "Triple-click",
            "Selects the line with its line break",
            |ui| toggle_switch(ui, &mut mouse.triple_click_newline, ""),
        );
        // Turned off and on again, the number chosen before comes back.
        let id = ui.scope_id().with("paste-check-breaks");
        let mut breaks = mouse.paste_check_breaks;
        if breaks > 0 {
            ui.data_mut(|d| d.insert_temp(id, breaks));
        }
        let mut check = breaks > 0;
        settings_row(
            ui,
            "Check pasted text",
            "Text pasted with line breaks, by the keys or the mouse, is shown first: each line runs as a command",
            |ui| {
                ui.horizontal(|ui| {
                    toggle_switch(ui, &mut check, "");
                    if check {
                        if breaks == 0 {
                            breaks = ui.data(|d| d.get_temp(id)).unwrap_or(1);
                        }
                        ui.label("from");
                        ui.add(egui::DragValue::new(&mut breaks).range(1..=99));
                        ui.label(if breaks == 1 {
                            "line break"
                        } else {
                            "line breaks"
                        });
                    }
                })
                .response
            },
        );
        mouse.paste_check_breaks = if check { breaks.max(1) } else { 0 };
        settings_row(
            ui,
            "Pause after each pasted line",
            "Each line of pasted text waits this long after its Enter, for a device that drops text sent too fast. 0 sends it all at once",
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut mouse.paste_line_delay).range(0..=1000));
                    ui.label("ms");
                })
                .response
            },
        );
    });
    section(ui, "Pointer", "", |ui| {
        settings_row(
            ui,
            "Hide the pointer",
            "While typing, until it moves",
            |ui| toggle_switch(ui, &mut mouse.hide_pointer, ""),
        );
        settings_row(
            ui,
            "Open web addresses",
            if cfg!(target_os = "macos") {
                "With ⌘+click"
            } else {
                "With Ctrl+click"
            },
            |ui| toggle_switch(ui, &mut mouse.open_urls, ""),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use przmterm_session::preferences::TabDoubleClick;

    #[test]
    fn saving_keeps_every_page() {
        let before = Preferences::default();
        let mut saved = before.clone();
        saved.look = Look::Light;
        saved.mouse.copy_on_select = true;
        saved.tabs.double_click = TabDoubleClick::Rename;
        saved.tabs.confirm_close = false;
        saved.check_for_updates = !before.check_for_updates;
        saved.debug_log = true;
        saved.transparency.enabled = true;
        saved.transparency.opacity = 70;
        saved.zmodem_receive = przmterm_session::preferences::ZmodemReceive::Refuse;
        saved.session_list.open = przmterm_session::preferences::SideOpen::Click;
        // Changed elsewhere while the window was open.
        let mut prefs = before.clone();
        prefs.quick_connect_history = vec!["10.0.0.1".into()];
        prefs.session_list.width = 300;
        apply_saved(&mut prefs, &saved, &before);
        let mut expected = saved.clone();
        expected.quick_connect_history = vec!["10.0.0.1".into()];
        expected.session_list.width = 300;
        assert_eq!(prefs, expected);
    }
}
