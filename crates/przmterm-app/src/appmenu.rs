//! Commands of the application itself (About, Settings, the vault…): in the
//! menu bar on macOS, and in the session panel's **+** menu everywhere.

use std::sync::Mutex;

use eframe::egui;

/// The project's page, shown in About and opened from the Help menu.
pub const WEBSITE: &str = "https://rodrigoprazim.github.io/przmterm/";
/// The developer's page, shown in About.
pub const DEVELOPER_PAGE: &str = "https://github.com/rodrigoprazim";
pub const DEVELOPER: &str = "Rodrigo Prazim";

// Some commands are only in the macOS menu bar.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommand {
    About,
    CheckUpdates,
    /// The app's own settings (look, mouse).
    Appearance,
    /// The system, graphics and log, to send when something goes wrong.
    Diagnostics,
    Shortcuts,
    Vault,
    SettingsFolder,
    ScriptGuide,
    Website,
    /// The setup assistant.
    SetupAssistant,
    /// Quit, asking first when sessions are open (unlike the system's).
    Quit,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl AppCommand {
    const ALL: [AppCommand; 11] = [
        Self::About,
        Self::CheckUpdates,
        Self::Appearance,
        Self::Diagnostics,
        Self::Shortcuts,
        Self::Vault,
        Self::SettingsFolder,
        Self::ScriptGuide,
        Self::Website,
        Self::SetupAssistant,
        Self::Quit,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::About => "about",
            Self::CheckUpdates => "check-updates",
            Self::Appearance => "appearance",
            Self::Diagnostics => "diagnostics",
            Self::Shortcuts => "shortcuts",
            Self::Vault => "vault",
            Self::SettingsFolder => "settings-folder",
            Self::ScriptGuide => "script-guide",
            Self::Website => "website",
            Self::SetupAssistant => "setup-assistant",
            Self::Quit => "quit",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }
}

/// Menu entries chosen in the menu bar (their ids: an [`AppCommand`]'s or
/// one of [`crate::menubar::MENUS`]), waiting for the next frame.
static CHOSEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// What was chosen in the menu bar since the last call.
pub fn take() -> Vec<String> {
    CHOSEN
        .lock()
        .map(|mut c| std::mem::take(&mut *c))
        .unwrap_or_default()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn choose(id: &str, ctx: &egui::Context) {
    if let Ok(mut chosen) = CHOSEN.lock() {
        chosen.push(id.to_string());
    }
    ctx.request_repaint();
}

/// The menu bar; it stays while this is kept.
pub struct MenuBar {
    #[cfg(target_os = "macos")]
    _menu: muda::Menu,
    /// The entries of [`crate::menubar::MENUS`], to keep up to date.
    #[cfg(target_os = "macos")]
    entries: Vec<Live>,
}

/// An entry of the menu bar, and what it last showed: its text, whether it
/// could be used, and its tick.
#[cfg(target_os = "macos")]
struct Live {
    id: &'static str,
    label: &'static str,
    item: LiveItem,
    shown: Option<(String, bool, bool)>,
}

#[cfg(target_os = "macos")]
enum LiveItem {
    Plain(muda::MenuItem),
    Check(muda::CheckMenuItem),
}

impl MenuBar {
    /// Brings the entries up to date: `state` gives an entry's text, whether
    /// it can be used now and whether it is ticked, from its id and label.
    /// Only what changed is set.
    pub fn sync(&mut self, state: impl Fn(&'static str, &'static str) -> (String, bool, bool)) {
        #[cfg(target_os = "macos")]
        for live in &mut self.entries {
            let now = state(live.id, live.label);
            if live.shown.as_ref() == Some(&now) {
                continue;
            }
            match &live.item {
                LiveItem::Plain(item) => {
                    item.set_text(&now.0);
                    item.set_enabled(now.1);
                }
                LiveItem::Check(item) => {
                    item.set_text(&now.0);
                    item.set_enabled(now.1);
                    item.set_checked(now.2);
                }
            }
            live.shown = Some(now);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = state;
    }
}

/// Puts PrzmTerm's menus in the macOS menu bar, replacing the one winit
/// makes (whose items say the executable's name, "przmterm"). Nothing
/// elsewhere: Windows and Linux windows have no menu bar.
#[cfg(target_os = "macos")]
pub fn install(ctx: &egui::Context) -> Option<MenuBar> {
    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

    let item = |command: AppCommand, text: &str, key: Option<Code>| {
        MenuItem::with_id(
            command.id(),
            text,
            true,
            key.map(|k| Accelerator::new(Modifiers::META, k)),
        )
    };
    let app = Submenu::with_items(
        "PrzmTerm",
        true,
        &[
            &item(AppCommand::About, "About PrzmTerm", None),
            &item(AppCommand::CheckUpdates, "Check for Updates", None),
            &item(AppCommand::Diagnostics, "Diagnostics", None),
            &PredefinedMenuItem::separator(),
            &item(AppCommand::Appearance, "Settings", Some(Code::Comma)),
            &item(AppCommand::Shortcuts, "Keyboard Shortcuts", None),
            &item(AppCommand::Vault, "Password Vault", None),
            &item(AppCommand::SettingsFolder, "Settings Folder", None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Hide PrzmTerm")),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &item(AppCommand::Quit, "Quit PrzmTerm", Some(Code::KeyQ)),
        ],
    )
    .ok()?;
    let menu = Menu::with_items(&[&app]).ok()?;
    // The same menus as in the window elsewhere (File, Edit, View…).
    fn fill(
        menu: &Submenu,
        entries: &'static [crate::menubar::Entry],
        live: &mut Vec<Live>,
    ) -> Option<()> {
        use crate::menubar::Entry;
        for entry in entries {
            match entry {
                // Quit is in the PrzmTerm menu.
                Entry::Item("quit", _) => {}
                Entry::Item(id, label) => {
                    let item = MenuItem::with_id(*id, *label, true, None);
                    menu.append(&item).ok()?;
                    live.push(Live {
                        id,
                        label,
                        item: LiveItem::Plain(item),
                        shown: None,
                    });
                }
                Entry::Check(id, label) => {
                    let item = CheckMenuItem::with_id(*id, *label, true, false, None);
                    menu.append(&item).ok()?;
                    live.push(Live {
                        id,
                        label,
                        item: LiveItem::Check(item),
                        shown: None,
                    });
                }
                Entry::Separator => menu.append(&PredefinedMenuItem::separator()).ok()?,
                Entry::Sub(title, inner) => {
                    let sub = Submenu::new(*title, true);
                    fill(&sub, inner, live)?;
                    menu.append(&sub).ok()?;
                }
            }
        }
        Some(())
    }
    let mut entries = Vec::new();
    for (title, inner) in crate::menubar::MENUS {
        let submenu = Submenu::new(*title, true);
        fill(&submenu, inner, &mut entries)?;
        menu.append(&submenu).ok()?;
    }
    menu.init_for_nsapp();
    let ctx = ctx.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        choose(event.id().as_ref(), &ctx)
    }));
    Some(MenuBar {
        _menu: menu,
        entries,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn install(_ctx: &egui::Context) -> Option<MenuBar> {
    None
}

/// The About window's contents.
pub fn about(ui: &mut egui::Ui, icon: Option<&egui::TextureHandle>) {
    ui.set_max_width(300.0);
    ui.vertical_centered(|ui| {
        if let Some(icon) = icon {
            ui.add(egui::Image::new(icon).fit_to_exact_size(egui::vec2(96.0, 96.0)));
        }
        ui.heading("PrzmTerm");
        // A test build of the release workflow says which one it is.
        let version = option_env!("PRZMTERM_BUILD").unwrap_or(env!("CARGO_PKG_VERSION"));
        ui.label(format!("Version {version}"));
        // When it was released, or for a test build when it was built.
        let date = match (
            option_env!("PRZMTERM_RELEASED"),
            option_env!("PRZMTERM_BUILT"),
        ) {
            (Some(date), _) => format!("Released {date}"),
            (None, Some(date)) => format!("Built {date}"),
            (None, None) => String::new(),
        };
        ui.label(egui::RichText::new(date).small().weak());
        ui.add_space(6.0);
        ui.label("A fast, lightweight terminal for SSH, Telnet and serial, built in Rust.");
        ui.add_space(6.0);
        ui.label(format!("Developed by {DEVELOPER}"));
        ui.hyperlink_to("github.com/rodrigoprazim", DEVELOPER_PAGE);
        ui.hyperlink_to("rodrigoprazim.github.io/przmterm", WEBSITE);
        ui.add_space(6.0);
        ui.weak("MIT OR Apache-2.0");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_come_back_from_their_ids() {
        for command in AppCommand::ALL {
            assert_eq!(AppCommand::from_id(command.id()), Some(command));
        }
        assert_eq!(AppCommand::from_id("nothing"), None);
        let ctx = egui::Context::default();
        choose("vault", &ctx);
        choose("split_grid", &ctx);
        assert_eq!(take(), ["vault", "split_grid"]);
        assert!(take().is_empty());
    }
}
