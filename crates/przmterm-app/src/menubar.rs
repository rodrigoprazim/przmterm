//! The application's menus, as one list: drawn in the window's top bar on
//! Windows and Linux, and put in the menu bar on macOS. An entry's id is a
//! keyboard command's (`keymap::COMMANDS`, whose shortcut it shows), an app
//! command's (`appmenu::AppCommand`), or one of the `act-…` ids the app
//! handles itself.

/// One entry of a menu.
pub enum Entry {
    Item(&'static str, &'static str),
    /// Something shown or hidden: ticked while it is on.
    Check(&'static str, &'static str),
    Separator,
    Sub(&'static str, &'static [Entry]),
}

use Entry::{Check, Item, Separator, Sub};

/// The menus, left to right.
pub const MENUS: &[(&str, &[Entry])] = &[
    (
        "File",
        &[
            Item("act-new-session", "New Session"),
            Item("act-new-folder", "New Folder"),
            Item("new_shell_tab", "New PrzmTerm Tab"),
            Item("new_tab", "New Tab (Same Session)"),
            Separator,
            Item("act-restore", "Restore or Import"),
            Item("act-import", "Import from Another Terminal"),
            Item("act-backup", "Back Up Settings"),
            Separator,
            Item("close_tab", "Close Tab"),
            Separator,
            // On macOS Quit is in the PrzmTerm menu.
            Item("quit", "Quit"),
        ],
    ),
    (
        "Edit",
        &[
            Item("act-copy", "Copy"),
            Item("act-paste", "Paste"),
            Item("act-select-all", "Select All"),
            Separator,
            Item("clear_scrollback", "Clear Scrollback"),
            Item("clear_screen", "Clear Screen"),
            Item("clear_all", "Clear Screen and Scrollback"),
            Separator,
            Item("find", "Find"),
            Item("highlights", "Highlights"),
        ],
    ),
    (
        "View",
        &[
            Check("toggle_sessions", "Session List"),
            Check("toggle_scripts", "Script List"),
            Check("toggle_buttons", "Button Bar"),
            Check("toggle_keywords", "Keyword Colors"),
            Separator,
            Item("zoom_in", "Zoom In"),
            Item("zoom_out", "Zoom Out"),
            Item("zoom_reset", "Reset Zoom"),
            Separator,
            Item("split_grid", "Split: Grid"),
            Item("split_columns", "Split Right"),
            Item("split_rows", "Split Down"),
            Item("act-separate-pane", "Move This Pane to a New Tab"),
            // Only in a split tab: one pane is closed, the tab stays.
            Item("close_pane", "Close This Pane"),
            Item("separate_panes", "Separate Panes into Tabs"),
            Separator,
            Item("next_tab", "Next Tab"),
            Item("previous_tab", "Previous Tab"),
        ],
    ),
    (
        "Session",
        &[
            Item("reconnect", "Reconnect"),
            Item("disconnect", "Disconnect"),
            Item("clone_session", "Clone Session"),
            Item("act-session-settings", "Session Settings"),
            Separator,
            Item("toggle_log", "Start Logging"),
            Item("act-log-to", "Log to File"),
            Item("act-save-history", "Save History As"),
            Item("act-open-log", "Open Log"),
            Item("act-reveal-log", "Show Log in Folder"),
            Item("act-log-settings", "Log Settings"),
            Separator,
            Sub(
                "File Browser",
                &[Item("open_sftp", "SFTP"), Item("open_scp", "SCP")],
            ),
            Item("send_files", "Send Files"),
            Item("receive_files", "Receive Files"),
            Separator,
            Item("send_break", "Send BREAK"),
            Item("reset_terminal", "Reset Terminal"),
            Item("act-broadcast", "Send to All Sessions in This Tab"),
            Item("act-font", "Font, Colors and Cursor"),
        ],
    ),
    (
        "Tools",
        &[
            Item("appearance", "Settings"),
            Item("vault", "Password Vault"),
            Item("shortcuts", "Keyboard Shortcuts"),
            Separator,
            Item("act-script-manager", "Script Manager"),
            Item("act-new-script", "New Script"),
            Item("run_script", "Run Script"),
            Item("stop_script", "Stop Script"),
            Separator,
            Item("act-show-settings-folder", "Show Settings Folder"),
        ],
    ),
    (
        "Help",
        &[
            Item("setup-assistant", "Setup Assistant"),
            Item("script_guide", "Script Guide"),
            Item("diagnostics", "Diagnostics"),
            Item("check-updates", "Check for Updates"),
            Item("website", "PrzmTerm on GitHub"),
            Item("about", "About PrzmTerm"),
        ],
    ),
];

/// The letter that opens a menu with Alt (Windows and Linux): its
/// title's first, underlined while Alt is held.
pub fn mnemonic(title: &str) -> Option<eframe::egui::Key> {
    let letter = title.chars().next()?.to_ascii_uppercase();
    eframe::egui::Key::from_name(&letter.to_string())
}

/// Every id in the menus, submenus included.
#[cfg(test)]
pub fn ids() -> Vec<&'static str> {
    fn walk(entries: &[Entry], out: &mut Vec<&'static str>) {
        for e in entries {
            match e {
                Item(id, _) | Check(id, _) => out.push(id),
                Sub(_, inner) => walk(inner, out),
                Separator => {}
            }
        }
    }
    let mut out = Vec::new();
    for (_, entries) in MENUS {
        walk(entries, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each menu opens with Alt and a letter of its own.
    #[test]
    fn every_menu_has_a_letter_of_its_own() {
        let keys: Vec<_> = MENUS
            .iter()
            .map(|(title, _)| mnemonic(title).unwrap_or_else(|| panic!("{title}")))
            .collect();
        for (i, key) in keys.iter().enumerate() {
            assert!(!keys[..i].contains(key), "{key:?} opens two menus");
        }
    }

    #[test]
    fn every_entry_is_something_the_app_does() {
        let ids = super::ids();
        assert!(ids.len() > 40);
        for id in ids {
            assert!(
                crate::appmenu::AppCommand::from_id(id).is_some()
                    || id.starts_with("act-")
                    || crate::keymap::COMMANDS.iter().any(|c| c.id == id),
                "{id}"
            );
        }
    }
}
