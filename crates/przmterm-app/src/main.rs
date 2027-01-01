//! PrzmTerm desktop application.

// A window program on Windows: no console window opens with it. Debug
// builds keep the console, for the logs.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appmenu;
mod atlas;
mod buttonbar;
mod colorpick;
mod desktop;
mod diagnostics;
mod editor;
mod findbar;
mod fonts;
mod grid;
mod highlights;
mod icons;
mod importstart;
mod importui;
mod importwizard;
mod input;
mod keymap;
mod keywords;
mod launcher;
mod marks;
mod menubar;
mod opener;
mod openpgp;
mod othersfind;
mod pane;
mod picks;
mod problems;
mod scripteditor;
mod scriptguide;
mod scriptlist;
mod settings;
mod setup;
mod sftp;
mod shell;
#[cfg(test)]
mod snapshot;
mod theme;
mod titlebar;
mod transfer;
mod treenav;
mod update;
mod vault;
mod view;
mod widgets;

use crate::theme::FitScreen as _;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Key};
use przmterm_session::preferences::{SIDE_OPEN_DELAY, SideOpen, SidePage};
use przmterm_session::{Folder, Session, SessionTree};
use przmterm_transport::ssh::PasswordStore;
use przmterm_transport::{TransportError, Waker};

use crate::editor::{Editor, EditorResult};
use crate::pane::{Env, Pane};
use przmterm_connect::Keychain;

/// The graphics setup. A terminal needs little of the GPU, so the
/// integrated one is asked for: on a laptop with two, drawing on the fast one
/// and showing on the other made a maximized window flicker. On Windows,
/// Direct3D 12 rather than Vulkan, for the same reason. `WGPU_BACKEND` and
/// `WGPU_POWER_PREF` still choose otherwise.
///
/// The GPU's memory is taken in small blocks (`MemoryHints::MemoryUsage`):
/// wgpu's default takes it 128 to 256 MB at a time, for games, and on an
/// integrated GPU that memory is the computer's own, counted as the app's:
/// PrzmTerm took 310 MB with nothing open on Direct3D 12 (80 MB with
/// OpenGL, which does not take blocks).
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetupCreateNew, wgpu};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    let device = setup.device_descriptor.clone();
    setup.device_descriptor = std::sync::Arc::new(move |adapter| wgpu::DeviceDescriptor {
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..device(adapter)
    });
    setup.power_preference =
        wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower);
    if cfg!(windows) {
        setup.instance_descriptor.backends =
            wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12);
    }
    WgpuConfiguration {
        wgpu_setup: setup.into(),
        ..Default::default()
    }
}

/// macOS 26 puts icons on some menu items by itself (Settings, Hide, Quit…)
/// and not on the others: none at all, so every item looks the same. Read
/// by AppKit when it starts, so before the window is made.
#[cfg(target_os = "macos")]
fn plain_menus() {
    use objc2_foundation::{NSString, NSUserDefaults};
    NSUserDefaults::standardUserDefaults()
        .setBool_forKey(false, &NSString::from_str("NSMenuEnableActionImages"));
    no_system_tabs();
}

/// macOS can put windows together as tabs of its own, and adds *Show Tab
/// Bar* and *Show All Tabs* to the View menu for it: confusing beside
/// PrzmTerm's tabs, so it is turned off (the windows PrzmTerm opens itself
/// are not affected).
#[cfg(target_os = "macos")]
fn no_system_tabs() {
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        objc2_app_kit::NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
    }
}

fn main() -> eframe::Result {
    // Windows: the copy of PrzmTerm that installs an update once PrzmTerm
    // has ended (src/update.rs). Before the log, which is PrzmTerm's.
    if let Some(code) = update::finish_update(std::env::args_os()) {
        std::process::exit(code);
    }
    // The detailed level, if chosen, follows once the preferences are read.
    diagnostics::init(false);

    // A backup or export opened from the file manager: shown here, or by
    // the copy already running (then this one is done).
    let opened = opener::file_argument(std::env::args_os().skip(1));
    let config_dir = przmterm_session::default_config_dir();
    let instance = match opener::start(config_dir.as_deref(), opened.as_deref()) {
        opener::Start::HandedOver => {
            tracing::info!("a backup or export went to the PrzmTerm already running");
            return Ok(());
        }
        opener::Start::Run(instance) => instance,
    };

    // On macOS and Linux the window is always made so it can be seen
    // through: the transparency then goes on and off at once. Not on
    // Windows: Direct3D lets the desktop through only by DirectComposition,
    // and a window eframe makes keeps an opaque surface under it there (the
    // first size of the window stays grey).
    let see_through = !cfg!(windows);
    theme::set_see_through(see_through);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PrzmTerm")
            .with_transparent(see_through)
            .with_fullsize_content_view(MAC_TITLE)
            .with_titlebar_shown(!MAC_TITLE)
            // Quick connect has the title's place (the title still names the
            // window in Mission Control and the Window menu).
            .with_title_shown(!MAC_TITLE)
            // Linux: the menu entry it belongs to (the .desktop file's name).
            .with_app_id("io.github.rodrigoprazim.przmterm")
            .with_inner_size([1100.0, 700.0])
            // Opens filling the screen; the size above is for un-maximizing.
            .with_maximized(true)
            .with_min_inner_size([480.0, 320.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-256.png"))
                    .unwrap_or_default(),
            ),
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    plain_menus();
    eframe::run_native(
        "PrzmTerm",
        options,
        Box::new(|cc| {
            if let Some(state) = &cc.wgpu_render_state {
                diagnostics::graphics_found(state);
                grid::install(state);
            } else {
                tracing::warn!("no wgpu: the terminal is drawn by egui");
            }
            let fonts = fonts::TermFonts::new(&cc.egui_ctx);
            let mut app = PrzmApp::new(fonts);
            if app.prefs.debug_log {
                diagnostics::set_detailed(true);
            }
            theme::apply(&cc.egui_ctx, app.prefs.look);
            // ⌘+, ⌘− and ⌘0 zoom the terminal's font (shortcuts), not the
            // whole window.
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            // egui quits on ⌘Q, which is Ctrl+Q outside macOS: there it is
            // the terminal's (it lets output go on after Ctrl+S). Quitting
            // is a shortcut of its own there (Ctrl+Shift+Q, which can be
            // changed); macOS keeps ⌘Q, which never reaches the terminal.
            if !cfg!(target_os = "macos") {
                cc.egui_ctx.options_mut(|o| o.quit_shortcuts.clear());
            }
            app.look_shown = app.prefs.look;
            app.menu_bar = appmenu::install(&cc.egui_ctx);
            update::clean_up();
            if app.prefs.check_for_updates {
                app.update = Some(update::Check::start(&cc.egui_ctx));
            }
            // At the first start: the setup assistant (other terminals'
            // sessions to import are one of its steps); else, once, other
            // terminals' sessions to import.
            if app.first_start {
                app.open_setup(&cc.egui_ctx, true);
            } else if !app.prefs.others_checked && app.config_dir.is_some() {
                app.others = Some(othersfind::OthersWindow::search(&cc.egui_ctx, true));
            }
            app.share_sessions();
            if let (Some(_), Some(dir)) = (&instance, &config_dir) {
                let ctx = cc.egui_ctx.clone();
                app.open_requests = Some(opener::watch(dir.clone(), move || ctx.request_repaint()));
            }
            app.instance = instance;
            if let Some(path) = opened {
                app.open_bundle_file(&path);
            }
            Ok(Box::new(app))
        }),
    )
}

/// How the panes of a tab are arranged.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// Two per row, as many rows as needed.
    Grid,
    /// Side by side.
    Columns,
    /// Stacked.
    Rows,
}

/// A script's question to the user.
struct ScriptPrompt {
    script: String,
    question: String,
    secret: bool,
    reply: std::sync::mpsc::Sender<Option<String>>,
    answer: String,
    focused: bool,
}

impl Drop for ScriptPrompt {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.answer);
    }
}

/// The "Split" dialog: what goes next to the current session.
struct SplitDialog {
    layout: Layout,
    /// A new PrzmTerm shell goes next to the session too.
    shell: bool,
    /// Panes of other tabs (tab, pane) and whether they are picked.
    others: Vec<(usize, usize, bool)>,
}

/// Height of the caption above each pane of a split tab.
const PANE_CAPTION: f32 = 18.0;

/// The session's name, with the title the remote side set when it differs.
fn pane_name(pane: &Pane) -> String {
    let title = pane.title();
    match &pane.origin {
        Some(s) if s.name != title => format!("{} — {title}", s.name),
        _ => title,
    }
}

/// The font list of the Font dialog and the session editor: the built-in
/// font, then the installed monospace ones.
pub fn font_picker(
    ui: &mut egui::Ui,
    id: &str,
    name: &mut Option<String>,
    families: Option<&fonts::FontList>,
) {
    let shown = name.clone().unwrap_or_else(|| fonts::BUILT_IN.to_string());
    crate::theme::combo(id)
        .width(240.0)
        .selected_text(shown)
        .height(360.0)
        .show_ui(ui, |ui| {
            match fonts::font_menu(ui, families, name.as_deref()) {
                Some(fonts::FontChoice::BuiltIn) => *name = None,
                Some(fonts::FontChoice::Family(f)) => *name = Some(f),
                None => {}
            }
        });
}

pub fn cursor_label(shape: przmterm_session::CursorShape) -> &'static str {
    match shape {
        przmterm_session::CursorShape::Block => "▌ Block",
        przmterm_session::CursorShape::Underline => "▁ Underline",
        przmterm_session::CursorShape::Bar => "▏ Vertical bar",
    }
}

/// A session tab, as editors draw them: flat on the tab strip; the active
/// one in the terminal's colour, joined to it, with rounded top corners.
/// The × shows on the active tab and under the pointer. Returns the tab's
/// response (click selects, right-click opens its menu) and whether × was
/// clicked.
/// What a connection's tab shows before its title.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    /// Connected, nothing new: a plug, green.
    Connected,
    /// Output coming in now in a tab not looked at: a pulse, green.
    Busy,
    /// Output came in and stopped (a command ended) in a tab not looked
    /// at: a bell, green.
    Done,
    /// The connection ended: an unplugged plug, red.
    Disconnected,
    /// Ended, and reconnecting on its own: arrows going round, amber.
    Reconnecting,
    /// A highlight set to alert turned up in a tab not looked at: a
    /// marker, in the highlight's colour.
    Alert([u8; 3]),
}

/// Output this recent counts as still coming in.
const BUSY_FOR: std::time::Duration = std::time::Duration::from_millis(1500);

impl Status {
    /// The status of a pane, `None` for one without a connection.
    fn of(pane: &Pane) -> Option<Status> {
        pane.origin.as_ref()?;
        Some(if pane.transport.is_closed() && pane.retry().is_some() {
            Status::Reconnecting
        } else if pane.transport.is_closed() {
            Status::Disconnected
        } else if let Some(color) = pane.alert {
            Status::Alert(color)
        } else if !pane.unseen {
            Status::Connected
        } else if pane.last_output.is_some_and(|t| t.elapsed() < BUSY_FOR) {
            Status::Busy
        } else {
            Status::Done
        })
    }

    /// A tab's status: the most telling of its panes'.
    fn of_tab(tab: &Tab) -> Option<Status> {
        let rank = |s: &Status| match s {
            Status::Disconnected => 0,
            Status::Reconnecting => 1,
            Status::Alert(_) => 2,
            Status::Done => 3,
            Status::Busy => 4,
            Status::Connected => 5,
        };
        tab.panes.iter().filter_map(Status::of).min_by_key(rank)
    }

    fn icon(self) -> icons::Icon {
        match self {
            Status::Connected => icons::Icon::Connected,
            Status::Busy => icons::Icon::Busy,
            Status::Done => icons::Icon::Done,
            Status::Disconnected => icons::Icon::Disconnected,
            Status::Reconnecting => icons::Icon::Reload,
            Status::Alert(_) => icons::Icon::Highlight,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Status::Connected => "Connected",
            Status::Busy => "Connected, new output coming in",
            Status::Done => "Connected, new output (it stopped)",
            Status::Disconnected => "Disconnected",
            Status::Reconnecting => "Disconnected, reconnecting",
            Status::Alert(_) => "Connected, a highlighted text turned up",
        }
    }

    fn color(self) -> egui::Color32 {
        match self {
            Status::Alert(c) => view::rgb(c),
            Status::Reconnecting => theme::p().warning,
            _ => status_color(self != Status::Disconnected),
        }
    }

    fn draw(self, painter: &egui::Painter, rect: egui::Rect) {
        icons::draw(painter, self.icon(), rect, self.color());
    }

    /// The icon on a tab of colour `fill` (a plate under it if they are
    /// too alike).
    fn draw_on(self, painter: &egui::Painter, rect: egui::Rect, fill: egui::Color32) {
        guarded_icon(painter, self.icon(), rect, self.color(), fill);
    }
}

/// The colour of a connection's status: green while connected, red once
/// it has ended.
fn status_color(connected: bool) -> egui::Color32 {
    if connected {
        theme::p().success
    } else {
        theme::p().danger
    }
}

/// A tab; `status`: a connection's tab, its icon before the title.
/// `name` fit for a file name: characters file systems refuse become `_`.
fn file_safe(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let safe = safe.trim().trim_matches('.').to_string();
    if safe.is_empty() {
        "session".to_string()
    } else {
        safe
    }
}

/// Where a tab dropped at `at` goes, among the tabs `placed` (index and
/// place in the bar): before which tab (an index; one past the last tab of
/// the row for its end), and the line to show there (x, and the row's
/// height). `None` off the bar.
fn drop_slot(placed: &[(usize, egui::Rect)], at: egui::Pos2) -> Option<(usize, f32, egui::Rangef)> {
    let row: Vec<&(usize, egui::Rect)> = placed
        .iter()
        .filter(|(_, r)| r.expand2(egui::vec2(0.0, 6.0)).y_range().contains(at.y))
        .collect();
    for (i, r) in &row {
        if at.x < r.center().x {
            return Some((*i, r.left() - 1.0, r.y_range()));
        }
    }
    let (i, r) = row.last()?;
    Some((i + 1, r.right() + 1.0, r.y_range()))
}

/// What a tab shows: its whole title, whether it is (locked, logged, on
/// weak algorithms), and its connection's status.
fn tab_face(tab: &Tab) -> (String, (bool, bool, bool), Option<Status>) {
    let status = Status::of_tab(tab);
    let weak = status.is_some_and(|s| s != Status::Disconnected)
        && !tab.pane().transport.weak_algorithms().is_empty();
    let logged = tab
        .panes
        .iter()
        .any(|p| p.log.is_some() && p.log_path.is_some());
    // A paste going out in it, shown in any pane: how far it got.
    // (The least far, if pasting in more than one; all gone: 100%.)
    let percent = |p: &pane::Pane| match p.view.pasting? {
        pane::PasteShown::Going(percent) => Some(percent),
        pane::PasteShown::Waiting => Some(100),
    };
    let title = match tab.panes.iter().filter_map(percent).min() {
        Some(percent) => format!("{} · {percent}%", tab.title()),
        None => tab.title(),
    };
    (title, (tab.lock.is_some(), logged, weak), status)
}

/// A title cut to fit a tab as wide as its title.
fn short_title(title: String) -> String {
    if title.chars().count() > 28 {
        title.chars().take(27).collect::<String>() + "…"
    } else {
        title
    }
}

/// How wide a tab is besides its title: margins, icons and ×.
fn tab_base_width((locked, recording, weak): (bool, bool, bool), status: Option<Status>) -> f32 {
    let (pad, close_w) = (12.0, 22.0);
    let lock_w = if locked { 18.0 } else { 0.0 };
    let weak_w = if weak { 18.0 } else { 0.0 };
    let dot_w = if status.is_some() { 18.0 } else { 0.0 };
    let rec_w = if recording { 20.0 } else { 0.0 };
    pad + lock_w + weak_w + dot_w + rec_w + 6.0 + close_w + 6.0
}

/// A tab in rows of equal tabs (`grid`: their width, and where the last row
/// ended) above the last row: drawn as a box of its own, as it does not
/// touch the terminal.
fn tab_boxed(rect: egui::Rect, grid: Option<(f32, f32)>) -> bool {
    matches!(grid, Some((_, bottom)) if rect.bottom() < bottom - 0.5)
}

#[allow(clippy::too_many_arguments)]
fn tab_widget(
    ui: &mut egui::Ui,
    title: &str,
    active: bool,
    (locked, recording, weak): (bool, bool, bool),
    status: Option<Status>,
    group: Option<egui::Color32>,
    // The terminal's colours, and the tab's own if one was chosen.
    (ink, own): (view::Ink, Option<egui::Color32>),
    grid: Option<(f32, f32)>,
) -> (egui::Response, bool) {
    let font = egui::TextStyle::Button.resolve(ui.style());
    // The active tab wears the terminal's colours, or the one chosen for it
    // (Settings › Tabs) with text that reads on it.
    let fill = own.unwrap_or_else(|| theme::backdrop(view::rgb(ink.bg)));
    let text_color = match (active, own) {
        (false, _) => theme::p().text_secondary,
        (true, None) => view::rgb(ink.fg),
        (true, Some(c)) => readable_on(c),
    };
    let base = tab_base_width((locked, recording, weak), status);
    // In rows of equal tabs the title ends with … where it does not fit.
    let galley = match grid {
        Some((width, _)) => {
            let mut job =
                egui::text::LayoutJob::simple_singleline(title.to_string(), font, text_color);
            job.wrap = egui::text::TextWrapping::truncate_at_width((width - base).max(12.0));
            ui.painter().layout_job(job)
        }
        None => ui
            .painter()
            .layout_no_wrap(title.to_string(), font, text_color),
    };
    let (pad, close_w, height) = (12.0, 22.0, 32.0);
    // Weak algorithms: Lucide's warning before the title; the log
    // button's icon after it while the tab's session is logged.
    let (weak_w, dot_w) = (
        if weak { 18.0 } else { 0.0 },
        if status.is_some() { 18.0 } else { 0.0 },
    );
    let width = grid.map_or(base + galley.size().x, |(width, _)| width);
    // Dragged, a tab moves to another place in the bar.
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 6.0 - close_w / 2.0, rect.center().y),
        egui::vec2(close_w, close_w - 2.0),
    );
    // The × on top of the tab, so its clicks are its own.
    let close = ui.interact(close_rect, response.id.with("close"), egui::Sense::click());
    let hovered = response.hovered() || close.hovered();
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        // Shaped as a tab, or as a box above the last row.
        let top = if tab_boxed(rect, grid) {
            egui::CornerRadius::same(6)
        } else {
            egui::CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            }
        };
        // The active tab in the terminal's colour, the one under the pointer
        // a shade lighter than the strip: both shaped as a tab.
        if active {
            painter.rect_filled(rect, top, fill);
        } else if hovered {
            painter.rect_filled(rect, top, theme::backdrop(theme::p().tab_hover));
        }
        // A tab of a group starts with a bar in the group's colour.
        if let Some(color) = group {
            let bar = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 3.0, rect.top() + 8.0),
                egui::pos2(rect.left() + 6.0, rect.bottom() - 8.0),
            );
            painter.rect_filled(bar, 2, color);
        }
        let mut x = rect.left() + pad;
        // The lock and log icons sit at the right, by the ×: in rows of
        // equal tabs the room left goes between them and the title.
        let mut right = close_rect.left() - 4.0;
        if recording {
            let at = egui::Rect::from_center_size(
                egui::pos2(right - 7.0, rect.center().y),
                egui::vec2(14.0, 14.0),
            );
            guarded_icon(painter, icons::Icon::Logging, at, theme::p().logging, fill);
            right -= 20.0;
        }
        if locked {
            let lock_rect = egui::Rect::from_center_size(
                egui::pos2(right - 6.0, rect.center().y),
                egui::vec2(12.0, 12.0),
            );
            icons::draw(painter, icons::Icon::Lock, lock_rect, text_color);
        }
        if let Some(status) = status {
            let icon = egui::Rect::from_center_size(
                egui::pos2(x + 6.0, rect.center().y),
                egui::vec2(14.0, 14.0),
            );
            status.draw_on(painter, icon, fill);
            x += dot_w;
        }
        if weak {
            let at = egui::Rect::from_center_size(
                egui::pos2(x + 6.0, rect.center().y),
                egui::vec2(12.0, 12.0),
            );
            guarded_icon(painter, icons::Icon::Warning, at, theme::p().warning, fill);
            x += weak_w;
        }
        painter.galley(
            egui::pos2(x, rect.center().y - galley.size().y / 2.0),
            galley,
            text_color,
        );
        if active || hovered {
            if close.hovered() {
                painter.rect_filled(close_rect, 4, theme::p().bg_pressed);
            }
            let mark = if close.hovered() && !active {
                theme::p().text_primary
            } else {
                text_color
            };
            icons::draw(painter, icons::Icon::Close, close_rect, mark);
        }
    }
    let close = close.on_hover_text("Close tab").clicked();
    (response, close)
}

/// The Font and Cursor dialog: its tab, and how the panes looked before,
/// for Cancel.
#[derive(Clone)]
struct FontDialog {
    tab: usize,
    before: Vec<view::Look>,
}

/// A multi-line paste waiting to be confirmed, in its tab.
struct PasteConfirm {
    /// The pane it goes to ([`Pane::id`]): it is dropped if that pane
    /// closes, never sent to another.
    pane: u64,
    text: String,
    /// Too long to edit: its lines, counted once.
    big: Option<BigPaste>,
    /// The keyboard was in it (its text or a button) as the last frame
    /// ended.
    keys_here: bool,
}

/// The numbers of tabs of the same session (`keys`, in the tabs' order,
/// with the numbers they have now): while more than one is open, each
/// keeps its number wherever it is moved or grouped, and a tab without one
/// takes the lowest that is free (left to right); none for a session open
/// once, for the PrzmTerm shell (`None` keys) or when `on` is off.
fn copy_numbers<K: Eq + std::hash::Hash>(
    keys: &[Option<K>],
    now: &[Option<u32>],
    on: bool,
) -> Vec<Option<u32>> {
    use std::collections::{HashMap, HashSet};
    let mut count: HashMap<&K, u32> = HashMap::new();
    for key in keys.iter().flatten() {
        *count.entry(key).or_default() += 1;
    }
    // The numbers kept: each once per session.
    let mut taken: HashMap<&K, HashSet<u32>> = HashMap::new();
    let mut out: Vec<Option<u32>> = keys
        .iter()
        .zip(now.iter().copied().chain(std::iter::repeat(None)))
        .map(|(key, n)| {
            let key = key.as_ref().filter(|k| on && count[k] > 1)?;
            let n = n?;
            taken.entry(key).or_default().insert(n).then_some(n)
        })
        .collect();
    for (i, key) in keys.iter().enumerate() {
        let Some(key) = key.as_ref().filter(|k| on && count[k] > 1) else {
            continue;
        };
        if out[i].is_none() {
            let used = taken.entry(key).or_default();
            let n = (1..).find(|n| !used.contains(n)).expect("a free number");
            used.insert(n);
            out[i] = Some(n);
        }
    }
    out
}

/// `Cmd+key` on macOS, `Ctrl+key` elsewhere, for hints.
fn keys_label(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

/// Where a pane is connected, for tooltips: `user@host:port` (the port only
/// when it is not the protocol's usual one), the serial line, or `None`.
fn pane_target(pane: &Pane) -> Option<String> {
    let session = pane.origin.as_ref()?;
    match &session.target {
        przmterm_session::Target::Network {
            host,
            port,
            username,
        } => {
            let usual = session.protocol.default_port().unwrap_or(0);
            let user = username
                .as_ref()
                .map(|u| format!("{u}@"))
                .unwrap_or_default();
            let port = if *port == usual {
                String::new()
            } else {
                format!(":{port}")
            };
            let protocol = match session.protocol {
                przmterm_core::Protocol::Telnet => "Telnet",
                _ => "SSH",
            };
            Some(format!("{protocol} {user}{host}{port}"))
        }
        przmterm_session::Target::Serial(line) => Some(format!("Serial {line}")),
        przmterm_session::Target::Local => None,
    }
}

/// The room around the words of the window's menus.
const MENU_PADDING: egui::Vec2 = egui::vec2(8.0, 3.0);

/// The narrowest the session list is made, and the narrowest it opens over
/// the terminal when unpinned.
const SESSIONS_NARROWEST: f32 = 120.0;
const SESSIONS_MIN_PEEK: f32 = 180.0;
/// The rail at the side panel's edge, with the Sessions and Scripts tabs.
const FOLDED_WIDTH: f32 = 20.0;
/// How long the unpinned list stays open after the pointer leaves it.
const PEEK_CLOSE_DELAY: f64 = 0.3;

/// The narrowest Quick connect's field gets in a narrow window.
const QUICK_CONNECT_MIN: f32 = 160.0;

/// Quick connect's field.
const QUICK_CONNECT_ID: &str = "quick-connect";

/// The menus are drawn in the window's top row (macOS has them in its
/// menu bar).
const MENUS_IN_WINDOW: bool = !cfg!(target_os = "macos");

/// macOS: the system's title bar is drawn see-through (its title and
/// buttons stay), over a solid strip of PrzmTerm's ([`title_strip`]): it
/// draws the bar in the window's background, which is clear in a window
/// that can be seen through.
const MAC_TITLE: bool = cfg!(target_os = "macos");

/// The height of macOS's title bar, in points.
const MAC_TITLE_HEIGHT: f32 = 32.0;

/// macOS: the solid strip under the system's see-through title bar. The
/// system still moves the window from it; its double click reaches
/// PrzmTerm, which does what the system's own does.
fn title_strip(ui: &mut egui::Ui) {
    if !MAC_TITLE {
        return;
    }
    egui::Panel::top("mac-title")
        .frame(egui::Frame::new().fill(ui.visuals().panel_fill))
        .exact_size(MAC_TITLE_HEIGHT)
        .resizable(false)
        .show_separator_line(false)
        .show(ui, |ui| {
            // A drag here is AppKit's own: with the title bar see-through
            // over the content, it asks the view under the pointer whether
            // a press may move the window, and winit's view (not opaque)
            // says yes, so the system moves it before PrzmTerm sees the
            // drag. Moving it again from here (StartDrag) made two drags,
            // and the window left the pointer on the way to another screen.
            // The double click is PrzmTerm's to pass on.
            title_bar_clicks(ui);
        });
}

/// macOS: the double click on the empty part of a row under the title bar
/// (the widgets in it take their own clicks), as the system's title bar
/// does it. Called before the row's widgets, which come on top.
fn title_bar_clicks(ui: &mut egui::Ui) -> egui::Response {
    let response = ui.interact(
        ui.max_rect(),
        ui.scope_id().with("title-bar-clicks"),
        egui::Sense::click(),
    );
    if response.double_clicked() {
        title_double_click(ui.ctx());
        redraw_after_resize(ui.ctx());
    }
    response
}

/// macOS: draws the window again a few times over the next seconds, woken
/// from another thread. AppKit animates a zoom in a loop of its own, and
/// the frame asked for at its end can be lost: the window then kept its
/// last drawing, stretched, until something else asked for one (the
/// pointer moving, a key). A frame asking for the next one is no remedy:
/// one lost breaks the chain; a wake from outside comes through.
fn redraw_after_resize(ctx: &egui::Context) {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    if !MAC_TITLE {
        return;
    }
    *REDRAW_UNTIL.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Instant::now() + Duration::from_millis(2500));
    // One waker at a time: a resize by hand changes the size every frame.
    if REDRAW_WAKER.swap(true, Ordering::AcqRel) {
        return;
    }
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("redraw-after-resize".into())
        .spawn(move || {
            let pending = || {
                REDRAW_UNTIL
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_some_and(|t| Instant::now() < t)
            };
            loop {
                std::thread::sleep(Duration::from_millis(150));
                ctx.request_repaint();
                if pending() {
                    continue;
                }
                REDRAW_WAKER.store(false, Ordering::Release);
                // A resize noticed just now, while this one was stopping.
                if !pending() || REDRAW_WAKER.swap(true, Ordering::AcqRel) {
                    break;
                }
            }
        });
    if let Err(e) = spawned {
        REDRAW_WAKER.store(false, Ordering::Release);
        tracing::warn!("redraw after a resize: {e}");
    }
}

/// Until when the window is woken to be drawn again after a resize.
static REDRAW_UNTIL: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// A thread waking the window is running.
static REDRAW_WAKER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The main window's size last drawn, to notice it changing.
static DRAWN_SIZE: std::sync::Mutex<Option<egui::Vec2>> = std::sync::Mutex::new(None);

/// macOS: a size of the window not drawn yet (a zoom from the system's
/// button or the Window menu as well as the title bar's double click):
/// draws again over the next seconds (see [`redraw_after_resize`]).
fn notice_resize(ctx: &egui::Context) {
    if !MAC_TITLE {
        return;
    }
    let size = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
    let mut drawn = DRAWN_SIZE.lock().unwrap_or_else(|e| e.into_inner());
    if size.is_some() && *drawn != size {
        let first = drawn.is_none();
        *drawn = size;
        if !first {
            redraw_after_resize(ctx);
        }
    }
}

/// macOS: whether a press in the title bar may move the window. AppKit
/// moves it from anywhere in the bar, the widgets in it too, before
/// PrzmTerm sees the press: selecting text in Quick connect moved the
/// window. While the pointer is on a widget of the bar (not on its empty
/// part, `background`) the window is not movable; elsewhere it is, and
/// AppKit drags it as from its own title bar.
fn title_bar_movable(ui: &egui::Ui, background: &egui::Response) {
    let on_widget = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|p| ui.max_rect().contains(p))
        && !background.hovered();
    set_windows_movable(!on_widget);
}

/// Whether the windows were last made movable (0 no, 1 yes, 2 not yet).
static WINDOWS_MOVABLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

#[cfg(target_os = "macos")]
fn set_windows_movable(movable: bool) {
    use objc2_app_kit::NSApplication;
    use std::sync::atomic::Ordering;
    if WINDOWS_MOVABLE.swap(u8::from(movable), Ordering::Relaxed) == u8::from(movable) {
        return;
    }
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(mtm).windows().iter() {
        window.setMovable(movable);
    }
}

#[cfg(not(target_os = "macos"))]
fn set_windows_movable(movable: bool) {
    WINDOWS_MOVABLE.store(u8::from(movable), std::sync::atomic::Ordering::Relaxed);
}

/// macOS: where the row under the title bar starts, past the system's
/// three buttons.
const MAC_TITLE_INSET: f32 = 78.0;

/// macOS: the widest Quick connect gets in the title bar, centred there
/// with room to move the window on both sides.
const MAC_QUICK_CONNECT_WIDTH: f32 = 560.0;

/// What a double click on the title bar does.
#[derive(Debug, PartialEq, Eq)]
enum TitleClick {
    Zoom,
    Minimize,
    Nothing,
}

impl TitleClick {
    /// From macOS's `AppleActionOnDoubleClick` (System Settings › Desktop &
    /// Dock); zooming when it is not set, as the system does.
    fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("Minimize") => TitleClick::Minimize,
            Some("None") => TitleClick::Nothing,
            _ => TitleClick::Zoom,
        }
    }
}

/// What the system settings say a double click on a title bar does.
#[cfg(target_os = "macos")]
fn title_double_click_setting() -> TitleClick {
    use objc2_foundation::{NSString, NSUserDefaults};
    let setting = NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str("AppleActionOnDoubleClick"))
        .map(|v| v.to_string());
    TitleClick::from_setting(setting.as_deref())
}

/// Elsewhere the system draws the title bar: the strip is never shown.
#[cfg(not(target_os = "macos"))]
fn title_double_click_setting() -> TitleClick {
    TitleClick::from_setting(None)
}

/// A double click on the title bar: the window zooms or minimizes, as
/// from the system's own title bar, or nothing. Through viewport commands,
/// carried out once the frame is drawn: AppKit's zoom runs its animation
/// before it returns, and run from inside a frame (performZoom:) it held
/// that frame for the whole animation, a third of a second, after which
/// the frame was drawn at the old size and could stay so, stretched.
fn title_double_click(ctx: &egui::Context) {
    match title_double_click_setting() {
        TitleClick::Zoom => {
            let zoomed = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!zoomed));
        }
        TitleClick::Minimize => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
        TitleClick::Nothing => {}
    }
}

/// The ⚡ before Quick connect's field: says what the field is; clicked
/// (it returns true), the keyboard goes to the field.
fn quick_connect_icon(ui: &mut egui::Ui) -> bool {
    let size = egui::vec2(icons::BUTTON.y, ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let pal = theme::p();
    let color = if response.hovered() {
        pal.text_primary
    } else {
        pal.text_secondary
    };
    icons::draw(ui.painter(), icons::Icon::QuickConnect, rect, color);
    response
        .on_hover_text("Quick connect")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// What Quick connect takes, listed by its (?): a click on one puts it in
/// the field.
const QUICK_CONNECT_EXAMPLES: [&str; 8] = [
    "10.0.0.1",
    "admin@10.0.0.1",
    "admin@router.example.com:2222",
    "admin@[2001:db8::1]:22",
    "telnet://10.0.0.1",
    "serial://COM3@9600",
    "serial:///dev/ttyUSB0@115200",
    "-v admin@10.0.0.1",
];

/// The protocol and where a pane is connected, for the status bar:
/// `admin@10.0.0.1:22`, `/dev/ttyUSB0 9600 8N1`; a pane with no session
/// shows its label.
fn status_target(pane: &Pane) -> (Option<&'static str>, String) {
    let Some(session) = pane.origin.as_ref() else {
        return (None, pane.label.clone());
    };
    match &session.target {
        przmterm_session::Target::Network {
            host,
            port,
            username,
        } => {
            let user = username
                .as_ref()
                .map(|u| format!("{u}@"))
                .unwrap_or_default();
            let protocol = match session.protocol {
                przmterm_core::Protocol::Telnet => "Telnet",
                _ => "SSH",
            };
            (Some(protocol), format!("{user}{host}:{port}"))
        }
        przmterm_session::Target::Serial(line) => (Some("Serial"), line.to_string()),
        przmterm_session::Target::Local => (Some("Shell"), pane.label.clone()),
    }
}

/// Moves the panes `picks` (tab, pane) of other tabs into the tab `into`,
/// after its active pane, and drops the tabs left empty. Returns the new
/// index of `into`.
fn merge_panes(tabs: &mut Vec<Tab>, into: usize, picks: &[(usize, usize)]) -> usize {
    let mut picks: Vec<(usize, usize)> = picks
        .iter()
        .copied()
        .filter(|&(t, p)| t != into && t < tabs.len() && p < tabs[t].panes.len())
        .collect();
    picks.sort_unstable();
    picks.dedup();
    // Take from the back so the indices stay right, then keep the order.
    let mut moved = Vec::new();
    for &(t, p) in picks.iter().rev() {
        let tab = &mut tabs[t];
        moved.push(tab.panes.remove(p));
        if tab.active >= tab.panes.len() {
            tab.active = tab.panes.len().saturating_sub(1);
        } else if tab.active > p {
            tab.active -= 1;
        }
    }
    moved.reverse();
    let target = &mut tabs[into];
    let at = target.active + 1;
    let count = moved.len();
    for (i, pane) in moved.into_iter().enumerate() {
        target.panes.insert(at + i, pane);
    }
    if count > 0 {
        target.active = at + count - 1;
    }
    let mut into = into;
    let mut t = tabs.len();
    while t > 0 {
        t -= 1;
        if tabs[t].panes.is_empty() {
            tabs.remove(t);
            if t < into {
                into -= 1;
            }
        }
    }
    into
}

/// Moves the panes of tab `t` into tabs of their own, right after it: all
/// but the first, or only pane `only`. Returns the tab to show.
fn separate_panes(tabs: &mut Vec<Tab>, t: usize, only: Option<usize>) -> usize {
    let tab = &mut tabs[t];
    if tab.panes.len() < 2 {
        return t;
    }
    let moved: Vec<Pane> = match only {
        Some(p) if p < tab.panes.len() => vec![tab.panes.remove(p)],
        Some(_) => return t,
        None => tab.panes.drain(1..).collect(),
    };
    tab.active = tab.active.min(tab.panes.len() - 1);
    for (k, pane) in moved.into_iter().enumerate() {
        tabs.insert(t + 1 + k, Tab::new(pane));
    }
    // A pane moved out alone is the one being looked at.
    if only.is_some() { t + 1 } else { t }
}

/// A tab: one or more panes, one of them active.
struct Tab {
    /// Stays the same while the tab lives, whatever moves around it.
    id: u64,
    /// The window it shows in: 0 the main one ([`UNPLACED`] until placed).
    window: u32,
    /// The tab group it belongs to.
    group: Option<u32>,
    /// Locked with a password: the screen is hidden, and nothing is typed
    /// and the tab does not close until it is given again.
    lock: Option<przmterm_session::vault::Lock>,
    panes: Vec<Pane>,
    active: usize,
    layout: Layout,
    /// Set with "Rename": shown instead of the session's title, until the
    /// tab closes (the session itself keeps its name).
    name: Option<String>,
    /// Its number among the open tabs of the same session, left to right:
    /// "(1)", "(2)"… after its title while there is more than one
    /// (Settings › Tabs). Worked out again as tabs open, close and move.
    copy: Option<u32>,
    /// Finding text in the tab's sessions.
    find: findbar::FindBar,
    /// A paste with line breaks waiting to be confirmed, for one of its
    /// panes: shown while the tab is the one in front.
    paste: Option<PasteConfirm>,
}

impl Layout {
    const ALL: [Layout; 3] = [Layout::Grid, Layout::Columns, Layout::Rows];

    fn label(self) -> &'static str {
        match self {
            Layout::Grid => "Grid (two per row)",
            Layout::Columns => "Side by side",
            Layout::Rows => "Stacked",
        }
    }

    /// Where pane `i` of `n` goes in `area`.
    fn rect(self, area: egui::Rect, i: usize, n: usize, gap: f32) -> egui::Rect {
        let cell = |col: usize, cols: usize, row: usize, rows: usize| {
            let w = (area.width() - gap * (cols - 1) as f32) / cols as f32;
            let h = (area.height() - gap * (rows - 1) as f32) / rows as f32;
            egui::Rect::from_min_size(
                area.min + egui::vec2(col as f32 * (w + gap), row as f32 * (h + gap)),
                egui::vec2(w, h),
            )
        };
        match self {
            Layout::Columns => cell(i, n, 0, 1),
            Layout::Rows => cell(0, 1, i, n),
            Layout::Grid => {
                let rows = n.div_ceil(2);
                // A pane alone on the last row takes the whole width.
                if n % 2 == 1 && i == n - 1 {
                    cell(0, 1, i / 2, rows)
                } else {
                    cell(i % 2, 2.min(n), i / 2, rows)
                }
            }
        }
    }

    /// The gaps between the `n` panes in `area`: the strip right of each
    /// pane (down past its bottom, through the corner) and the one under
    /// it, inside `area`. With the panes they cover it once.
    fn gaps(self, area: egui::Rect, n: usize, gap: f32) -> Vec<egui::Rect> {
        let mut gaps = Vec::new();
        for i in 0..n {
            let r = self.rect(area, i, n, gap);
            let right = egui::Rect::from_min_max(
                egui::pos2(r.right(), r.top()),
                egui::pos2(r.right() + gap, r.bottom() + gap),
            );
            let under = egui::Rect::from_min_max(
                egui::pos2(r.left(), r.bottom()),
                egui::pos2(r.right(), r.bottom() + gap),
            );
            for strip in [right, under] {
                let strip = strip.intersect(area);
                if strip.is_positive() {
                    gaps.push(strip);
                }
            }
        }
        gaps
    }
}

/// A new tab's window, until it is placed in the window it was made in.
const UNPLACED: u32 = u32::MAX;

impl Tab {
    fn new(pane: Pane) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            window: UNPLACED,
            group: None,
            lock: None,
            panes: vec![pane],
            active: 0,
            layout: Layout::Grid,
            name: None,
            copy: None,
            find: findbar::FindBar::default(),
            paste: None,
        }
    }

    /// The session the tab was opened for (its first pane's), to know two
    /// tabs of the same one; none for the PrzmTerm shell.
    fn session_key(&self) -> Option<(String, std::path::PathBuf)> {
        let s = self.panes.first()?.origin.as_ref()?;
        Some((s.name.clone(), s.path.clone()))
    }

    fn pane(&self) -> &Pane {
        &self.panes[self.active]
    }

    fn pane_mut(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }

    /// Panes still connected to a session.
    fn connected(&self) -> usize {
        self.panes
            .iter()
            .filter(|p| p.origin.is_some() && !p.transport.is_closed())
            .count()
    }

    fn title(&self) -> String {
        let title = match (&self.name, self.copy) {
            (Some(name), _) => name.clone(),
            (None, Some(n)) => format!("{} ({n})", self.pane().title()),
            (None, None) => self.pane().title(),
        };
        if self.panes.len() > 1 {
            format!("{title} (+{})", self.panes.len() - 1)
        } else {
            title
        }
    }
}

/// Another window, with tabs of its own.
struct Win {
    id: u32,
    /// Its active tab (by id).
    active: u64,
}

/// A tab group: its tabs sit together, under a coloured label.
struct Group {
    id: u32,
    name: String,
    color: egui::Color32,
}

/// The group name being typed: for this group, or (`None`) a new one made
/// of `tabs` (by id) only once the name is confirmed.
struct GroupName {
    group: Option<u32>,
    tabs: Vec<u64>,
    name: String,
}

/// User actions, collected while drawing and applied afterwards.
enum Action {
    Open(Box<Session>),
    /// Opens a session in place of this pane (tab, pane): asked by the
    /// PrzmTerm shell there.
    OpenHere(usize, usize, Box<Session>),
    NewTab,
    /// A tab with the PrzmTerm shell.
    NewShellTab,
    CloseTab(usize),
    SelectTab(usize),
    /// Ctrl+Tab with "most recent first": one tab further back in the order
    /// tabs were used (`true`), or forward again.
    RecentTab(bool),
    /// Moves a tab (by index) to before the tab now at the second index
    /// (the number of tabs: to the end).
    MoveTab(usize, usize),
    /// Asks what to put next to the current session.
    Split(Layout),
    /// Splits the current tab: the panes `others` (tab, pane) move in from
    /// other tabs.
    SplitWith {
        layout: Layout,
        others: Vec<(usize, usize)>,
        /// And a new PrzmTerm shell.
        shell: bool,
    },
    /// Changes how the current tab's panes are arranged.
    Arrange(Layout),
    /// Moves the current tab's active pane into a tab of its own.
    SeparatePane,
    /// Gives every pane of this tab a tab of its own.
    SeparateAll(usize),
    /// Picks a script and runs it on the active pane of this tab.
    RunScript(usize),
    /// Runs this script in the tab's pane.
    RunScriptFile(usize, PathBuf),
    /// Stops the script of the active pane of this tab.
    StopScript(usize),
    /// Opens the script guide.
    ScriptGuide,
    /// Quit PrzmTerm (asks first while sessions are connected).
    Quit,
    /// Opens an SFTP browser on the active pane's connection of this tab.
    OpenSftp(usize),
    /// Opens an SCP browser on the active pane's connection of this tab,
    /// in the session's SCP shell.
    OpenScp(usize),
    /// Connects a session and opens its file browser once logged in:
    /// SCP with `true`, SFTP with `false`.
    BrowseFor(Box<Session>, bool),
    /// The Xmodem/Ymodem/Zmodem dialog for this tab: sending or receiving.
    TransferDialog(usize, bool),
    /// Stops the transfer of this tab's active pane.
    CancelTransfer(usize),
    ClosePane,
    FocusPane(usize),
    /// Swaps two panes of the active tab (dragged by the caption).
    SwapPanes(usize, usize),
    Reconnect,
    ToggleLog,
    /// Asks for a file and logs the active pane to it, for this pane only.
    LogTo,
    /// Asks for a file and writes the active pane's history to it.
    SaveHistory,
    /// Opens the active pane's log file (the running one, or the last).
    OpenLog,
    /// Shows that file in Finder / Explorer.
    RevealLog,
    /// Opens the session editor, where the log file is set.
    LogSettings,
    SendBreak,
    /// Edit › Copy, Paste, Select All in the active pane.
    Copy,
    Paste,
    SelectAll,
    /// A tab's terminal back to its defaults (*Reset terminal*): one pane,
    /// or all of the tab's (from the tab's menu).
    ResetTerminal(usize, Option<usize>),
    /// Clear the scrollback, the screen or both of a tab's pane.
    Clear(usize, usize, view::Clear),
    Macro(buttonbar::Press),
    ToggleBroadcast,
    ToggleButtons,
    /// Hides (or shows again) the keyword colours of a tab's panes.
    ToggleKeywords(usize),
    /// Close these tabs, asking first if any is connected.
    RequestClose(Vec<usize>),
    /// Close the active pane, asking first if it is connected.
    RequestClosePane,
    RenameTab(usize),
    ReconnectTab(usize),
    DisconnectTab(usize),
    CloneTab(usize),
    SessionOptions(usize),
    FontTab(usize),
    /// Pins the side panel on the sessions, or hides it when it shows them.
    ToggleSessions,
    /// The same for the scripts.
    ToggleScripts,
    /// Opens the side panel on this page with its search ready: unpinned,
    /// over the terminal until Escape or a session or script is opened.
    OpenSide(SidePage),
    /// Pins or unpins the side panel, on the page it shows.
    TogglePin,
    /// The font of the active pane, by points (not saved).
    Zoom(f32),
    ZoomReset,
    /// Puts these tabs in a new group.
    NewGroup(Vec<usize>),
    /// Puts the tab in this group (`None`: out of its group).
    SetGroup(usize, Option<u32>),
    RenameGroup(u32),
    /// Asks what to send to every session of the group.
    SendToGroup(u32),
    /// Closes the group's tabs (asking first if any is connected).
    CloseGroup(u32),
    /// The group's tabs stay, without the group.
    Ungroup(u32),
    /// Moves the tab to a new window; with `true`, a copy of it (a new
    /// connection to its session) goes instead.
    NewWindow(usize, bool),
    /// Moves the tab to the main window.
    ToMainWindow(usize),
    /// Asks a password and locks the tab.
    LockTab(usize),
    /// Opens the find bar of the active tab, looking for this text (if
    /// not empty).
    Find(String),
    /// Opens the highlights of this pane of the active tab, adding this
    /// text (if not empty).
    Highlight(usize, String),
    /// Highlights what the find bar looks for, in these panes of the
    /// active tab.
    HighlightSearch(Vec<usize>),
}

struct PrzmApp {
    /// Interface fonts and the installed fonts the terminal can use.
    fonts: fonts::TermFonts,
    config_dir: Option<PathBuf>,
    sessions: SessionTree,
    tabs: Vec<Tab>,
    /// The active tab of the window being drawn (see `cur_window`).
    active_tab: usize,
    /// The window being drawn and acted on: 0 the main one.
    cur_window: u32,
    /// The other windows, each with tabs of its own.
    windows: Vec<Win>,
    next_window: u32,
    /// Tab groups, by id.
    groups: Vec<Group>,
    next_group: u32,
    /// The "Send to group" dialog: group, text, Enter after it.
    group_send: Option<(u32, String, bool)>,
    /// The dialog naming a new group, or renaming one.
    group_rename: Option<GroupName>,
    /// The "Lock" dialog: tab id, password, again.
    lock_dialog: Option<(u64, String, String)>,
    /// The password typed on a locked tab, and whether the last one was
    /// wrong.
    unlock_text: (String, bool),
    title: String,
    quick_connect: String,
    quick_error: Option<String>,
    editor: Option<Editor>,
    confirm_delete: Option<Deletion>,
    name_dialog: Option<NameDialog>,
    /// Sessions can be dragged between folders only while unlocked.
    drag_unlocked: bool,
    /// The session list is folded away for more terminal room.
    sessions_hidden: bool,
    /// Unpinned, the list is open over the terminal; with when the pointer
    /// left it, while it is away.
    sessions_peek: Option<Option<f64>>,
    /// The rail's tab the pointer rests on, and since when (unpinned, to
    /// open its page after [`SIDE_OPEN_DELAY`]).
    side_hover: Option<(SidePage, f64)>,
    /// The unpinned list was opened by its shortcut: it stays open, the
    /// pointer away or not, until Escape, the shortcut again, or a session
    /// or script is opened from it.
    side_held: bool,
    /// The side panel's search takes the keys at its next frame.
    side_search_focus: bool,
    /// The arrows and Enter in the session list and in the script list.
    session_nav: treenav::TreeNav,
    /// Sessions and folders picked in the unlocked list.
    session_picks: picks::Picks,
    /// The search the picks were last checked against: what it hides
    /// leaves the picks.
    picks_filter: String,
    script_nav: treenav::TreeNav,
    /// How wide the list is, pinned or opened over the terminal.
    sessions_width: f32,
    /// Counts the times the list was pinned: each time is a new panel,
    /// which opens at `sessions_width` (maybe changed while unpinned).
    sessions_pinnings: u32,
    /// Text the session list is filtered by (name, host or IP).
    session_filter: String,
    /// The window's state, as last written to the log.
    window_watch: diagnostics::WindowWatch,
    /// Where the one-row tab bar is scrolled to next (by its arrows).
    tab_scroll: Option<f32>,
    /// The tab last scrolled into view in the tab bar.
    tab_revealed: Option<usize>,
    /// Where the active tab was drawn (what of it showed), its colour, and
    /// whether it is on the bar's last row, for the outline that joins it to
    /// the terminal.
    active_tab_place: Option<(egui::Rect, egui::Color32, bool)>,
    /// With more rows of tabs than one: the width every tab takes, so the
    /// rows line up.
    tab_grid: Option<f32>,
    /// Where the tab bar's last row ended, as last drawn.
    tab_rows_bottom: f32,
    /// A message for the status bar, set anywhere during a frame.
    notice: Option<String>,
    /// The message the status bar shows, and since when.
    status: Option<(String, std::time::Instant)>,
    /// What the last SecureCRT import did, shown until dismissed.
    import_result: Option<Vec<String>>,
    /// What a SecureCRT import found, to choose from.
    import_wizard: Option<importwizard::ImportWizard>,
    /// The Import window: where from, and which file.
    import_start: Option<importstart::ImportStart>,
    /// The Import window as it was left, for Back in the step after it.
    import_back: Option<importstart::ImportStart>,
    /// Other terminals' sessions found on this computer, offered for import
    /// (hidden while the import wizard is open).
    others: Option<othersfind::OthersWindow>,
    /// The setup assistant, while it is open.
    setup: Option<setup::SetupWizard>,
    /// No settings were there when PrzmTerm started (a new install, a new
    /// portable copy): the setup assistant opens.
    first_start: bool,
    /// The row of `others` being imported.
    others_row: Option<usize>,
    /// The password vault and its windows.
    vault: vault::VaultUi,
    /// What to do once the vault is unlocked (opening a session that uses it).
    after_unlock: Option<Action>,
    /// A vault entry's new password from a login (its old one refused, the
    /// one typed kept), saved once the vault is open; and whether the
    /// unlock prompt was opened for it.
    vault_update: Option<(String, zeroize::Zeroizing<String>)>,
    vault_update_asked: bool,
    /// Which window the master password prompt answers.
    master_for: Option<MasterFor>,
    /// The settings files with problems, and what to do about them.
    problems: problems::Problems,
    /// Open (`true`) or close every folder of the session list next frame.
    tree_expand: Option<bool>,
    /// Macro buttons above the status bar.
    buttons: buttonbar::ButtonBarUi,
    /// What is typed goes to every connected pane of the current tab.
    broadcast: bool,
    /// Asking before turning `broadcast` on.
    confirm_broadcast: bool,
    /// Asking before quitting with sessions open.
    confirm_quit: bool,
    /// Whether the window is in front, keys arriving included.
    in_front: InFront,
    /// What macOS was last told of the main window: see-through or not.
    window_clear: Option<bool>,
    /// Asking before closing connected tabs or panes.
    confirm_close: Option<CloseRequest>,
    /// Tabs by when they were last the active one, newest first (their ids),
    /// for Ctrl+Tab to the tab used last.
    recent_tabs: Vec<u64>,
    /// Ctrl+Tab held down and pressed again goes further back: how far.
    tab_walk: Option<usize>,
    /// The "Rename" dialog: tab and the name being typed.
    tab_rename: Option<(usize, String)>,
    /// The "Font…" dialog, for this tab.
    font_dialog: Option<FontDialog>,
    /// The "Split" dialog.
    split_dialog: Option<SplitDialog>,
    /// The keyboard shortcuts in force.
    shortcuts: keymap::Shortcuts,
    /// The keyboard shortcut editor, when open.
    keymap_editor: Option<keymap::KeymapEditor>,
    /// The Xmodem/Ymodem/Zmodem dialog.
    transfer_dialog: Option<transfer::TransferDialog>,
    /// Pasted text with line breaks, shown to check before it is sent.
    /// SFTP browsers.
    sftp_windows: Vec<sftp::SftpBrowser>,
    sftp_next: u64,
    /// A session whose file browser opens once it is logged in (SCP when
    /// true).
    sftp_pending: Option<(PathBuf, std::time::Instant, bool)>,
    /// The script guide, when open.
    script_guide: Option<scriptguide::ScriptGuide>,
    /// The scripts folder, as the Scripts page shows it.
    scripts: przmterm_session::scripts::ScriptFolder,
    /// Text the script list is filtered by.
    script_filter: String,
    /// Expand all / Collapse all asked for the script list.
    script_tree_expand: Option<bool>,
    script_editor: Option<scripteditor::ScriptEditor>,
    script_deletion: Option<scriptlist::ScriptDeletion>,
    /// The macOS menu bar (none elsewhere), kept while the app runs.
    menu_bar: Option<appmenu::MenuBar>,
    /// The About window, with the icon once loaded.
    about: Option<Option<egui::TextureHandle>>,
    /// The app's own preferences (`preferences.toml`).
    prefs: przmterm_session::preferences::Preferences,
    /// The last check for a newer release, and whether its window is open
    /// (a check at startup only shows in the status bar).
    update: Option<update::Check>,
    /// A check asked for again (the status bar's link, the menu) while the
    /// last one's answer stays shown: it takes its place once it answers,
    /// unless it failed where a newer release was known.
    update_next: Option<update::Check>,
    /// A newer release being downloaded and installed.
    download: Option<update::Download>,
    update_window: bool,
    /// The newer release found when PrzmTerm started was shown (or did not
    /// need to be): its window opens once.
    update_announced: bool,
    /// The Appearance window is open.
    /// The Settings window: PrzmTerm's preferences and the session defaults.
    settings_window: Option<settings::SettingsWindow>,
    /// The Diagnostics window is open.
    diagnostics_window: bool,
    /// The scale last written to the log.
    logged_ppp: f32,
    /// The interface look last set, to follow `prefs.look`.
    look_shown: przmterm_session::preferences::Look,
    /// Windows: the title bar in the interface's colours.
    title_bar: titlebar::TitleBar,
    /// Questions from scripts, asked one at a time.
    script_prompts: std::collections::VecDeque<ScriptPrompt>,
    /// A backup or export being restored or imported, and the folder name
    /// for an import.
    /// A backup or export opened: the folder to import into, and for a
    /// backup the parts it holds (with their files) and which to restore.
    bundle_dialog: Option<BundleDialog>,
    /// This copy's lock as the first one running, and the backups and
    /// exports later copies hand to it ([`opener`]).
    instance: Option<opener::Instance>,
    open_requests: Option<std::sync::mpsc::Receiver<std::path::PathBuf>>,
    /// Back Up asked: which parts go in.
    backup_choice: Option<Vec<(przmterm_session::bundle::Part, bool)>>,
    /// The "Settings folder" dialog: the folder being typed.
    folder_dialog: Option<String>,
    /// The quit was confirmed: let the window close.
    quitting: bool,
    /// The Highlights window of a session.
    highlights_dialog: Option<highlights::HighlightsDialog>,
}

/// Folder SecureCRT sessions are imported into.
/// An import that found nothing PrzmTerm takes.
/// Whether `dir` holds no PrzmTerm settings yet: no preferences, no
/// session defaults and no sessions (a new install, a new portable copy).
fn no_settings_yet(dir: &std::path::Path) -> bool {
    let empty = |d: std::path::PathBuf| {
        std::fs::read_dir(d).map_or(true, |mut entries| entries.next().is_none())
    };
    !dir.join(przmterm_session::preferences::PREFERENCES_FILE)
        .exists()
        && !dir.join(przmterm_session::DEFAULTS_FILE).exists()
        && empty(dir.join(przmterm_session::SESSIONS_DIR))
}

/// The log choices of the session defaults in `dir`, for the setup
/// assistant.
fn log_choice(dir: &std::path::Path) -> setup::LogChoice {
    let defaults =
        przmterm_session::read_session_settings(&dir.join(przmterm_session::DEFAULTS_FILE))
            .unwrap_or_default();
    setup::LogChoice {
        enabled: defaults.log.enabled.unwrap_or(true),
        dir: defaults.log.dir,
        timestamp: defaults.log.timestamp.unwrap_or(false),
        scrollback: defaults
            .terminal
            .scrollback
            .unwrap_or(przmterm_session::DEFAULT_SCROLLBACK)
            .min(przmterm_session::MAX_SCROLLBACK),
    }
}

/// The terminal colours and cursor of the session defaults in `dir`, for
/// the setup assistant.
fn term_choice(dir: &std::path::Path) -> setup::TermChoice {
    let defaults =
        przmterm_session::read_session_settings(&dir.join(przmterm_session::DEFAULTS_FILE))
            .unwrap_or_default();
    let t = &defaults.terminal;
    let color = |c: &Option<String>, default: [u8; 3]| {
        c.as_deref()
            .and_then(przmterm_session::parse_color)
            .unwrap_or(default)
    };
    let cursor = crate::view::CURSOR;
    setup::TermChoice {
        background: color(&t.background, przmterm_session::DEFAULT_BACKGROUND),
        foreground: color(&t.foreground, przmterm_session::DEFAULT_FOREGROUND),
        cursor: t.cursor.unwrap_or_default(),
        cursor_color: color(&t.cursor_color, [cursor.r(), cursor.g(), cursor.b()]),
        cursor_blink: t.cursor_blink.unwrap_or(false),
    }
}

fn nothing_to_import(report: &przmterm_session::securecrt::Report) -> bool {
    report.sessions.is_empty()
        && report.keyword_sets.is_empty()
        && report.button_groups.is_empty()
        && report.known_hosts.is_empty()
}

/// How long a status bar message stays.
const STATUS_TIME: std::time::Duration = std::time::Duration::from_secs(8);

/// What the user picked in the session tree.
/// A window that asked for the master password (to change a button or a
/// shortcut that types from the vault).
#[derive(Clone, Copy)]
enum MasterFor {
    Buttons,
    Keymap,
}

enum TreeAction {
    Connect(Session),
    /// Connect (if needed) and open an SFTP browser.
    /// The file browser for a session, connecting it first if needed;
    /// `true` for SCP, `false` for SFTP.
    Browse(Session, bool),
    Edit(Session),
    Duplicate(Session),
    Delete(Session),
    ForgetPassword(Session),
    NewSession(Vec<String>),
    NewFolder(PathBuf),
    RenameFolder(PathBuf, String),
    FolderSettings(Vec<String>),
    DeleteFolder(PathBuf, String, usize),
    /// Move a session file into a folder.
    Move(PathBuf, PathBuf),
    /// Export a session file or folder to a `.przm` file (path, name).
    Export(PathBuf, String),
    /// Set or take away a folder's colour.
    FolderColor(PathBuf, Option<String>),
    /// A session's icon colour, or none.
    SessionColor(PathBuf, Option<String>),
    /// Open (`true`) or close every folder.
    ExpandAll(bool),
    /// A folder opened (`true`) or closed, by its path in the list: kept
    /// for the next start.
    FolderOpen(String, bool),
    /// Read the sessions again.
    Reload,
    /// A row clicked while the list is unlocked: picked as said.
    Pick(PathBuf, picks::How),
    /// Delete what is picked.
    DeletePicks,
    GlobalSettings,
    /// Show the settings folder in the file manager.
    ShowSettingsFolder,
}

/// Drag-and-drop payload: the session file being moved.
/// A session file or a folder being dragged in the session list.
struct DragItem(PathBuf);

/// A small dialog asking for a folder name.
struct NameDialog {
    title: &'static str,
    /// For a new folder: the parent. For a rename: the folder itself.
    dir: PathBuf,
    rename: bool,
    value: String,
    error: Option<String>,
    /// A new folder's colour (`#rrggbb`), none by default.
    color: Option<String>,
    /// A folder of scripts (no colour), not of sessions.
    scripts: bool,
}

/// A backup or export opened, the folder to import it into, and the parts
/// of a backup (with their number of files) and which to restore.
type BundleDialog = (
    przmterm_session::bundle::Bundle,
    String,
    Vec<(przmterm_session::bundle::Part, usize, bool)>,
);

/// What the close confirmation would close.
#[derive(Clone)]
enum CloseRequest {
    Tabs(Vec<usize>),
    Pane,
    /// Disconnecting a tab whose connection has transfers running.
    Disconnect(usize),
}

/// What a confirmation dialog would delete.
#[derive(Clone)]
enum Deletion {
    Session(Box<Session>),
    /// Several sessions and folders picked in the list.
    Many {
        sessions: Vec<Session>,
        /// Folders: path, name and how many sessions are in them.
        folders: Vec<(PathBuf, String, usize)>,
        /// The folders' sessions move up a level instead of going too.
        keep: bool,
    },
    Folder {
        dir: PathBuf,
        name: String,
        sessions: usize,
        /// Its sessions move up a level instead of going with it.
        keep: bool,
    },
}

impl PrzmApp {
    fn new(fonts: fonts::TermFonts) -> Self {
        let config_dir = przmterm_session::default_config_dir();
        let first_start = config_dir.as_deref().is_some_and(no_settings_yet);
        let prefs = config_dir
            .as_deref()
            .map(przmterm_session::preferences::Preferences::load)
            .unwrap_or_default();
        let shortcuts = keymap::Shortcuts::load(config_dir.as_deref());
        let buttons = buttonbar::ButtonBarUi::load(config_dir.as_deref());
        let scripts = config_dir
            .as_deref()
            .map(przmterm_session::scripts::script_tree)
            .unwrap_or_default();
        let sessions = config_dir
            .as_deref()
            .map(SessionTree::load)
            .unwrap_or_default();
        for err in &sessions.errors {
            tracing::warn!("{err}");
        }
        Self {
            config_dir,
            sessions,
            tabs: vec![Tab::new(Pane::launcher())],
            active_tab: 0,
            title: String::new(),
            quick_connect: String::new(),
            quick_error: None,
            editor: None,
            confirm_delete: None,
            name_dialog: None,
            drag_unlocked: false,
            sessions_hidden: !prefs.session_list.pinned,
            sessions_peek: None,
            side_hover: None,
            side_held: false,
            side_search_focus: false,
            session_nav: treenav::TreeNav::default(),
            session_picks: picks::Picks::default(),
            picks_filter: String::new(),
            script_nav: treenav::TreeNav::default(),
            sessions_width: (prefs.session_list.width as f32).max(SESSIONS_NARROWEST),
            sessions_pinnings: 0,
            session_filter: String::new(),
            tab_scroll: None,
            window_watch: diagnostics::WindowWatch::default(),
            tab_revealed: None,
            active_tab_place: None,
            tab_grid: None,
            tab_rows_bottom: 0.0,
            notice: None,
            status: None,
            import_result: None,
            import_wizard: None,
            import_start: None,
            import_back: None,
            others: None,
            setup: None,
            first_start,
            others_row: None,
            vault: vault::VaultUi::new(),
            after_unlock: None,
            vault_update: None,
            vault_update_asked: false,
            master_for: None,
            problems: problems::Problems::default(),
            tree_expand: None,
            buttons,
            broadcast: false,
            confirm_broadcast: false,
            confirm_quit: false,
            in_front: InFront::default(),
            window_clear: None,
            confirm_close: None,
            recent_tabs: Vec::new(),
            tab_walk: None,
            tab_rename: None,
            cur_window: 0,
            windows: Vec::new(),
            next_window: 1,
            groups: Vec::new(),
            next_group: 1,
            group_send: None,
            group_rename: None,
            lock_dialog: None,
            unlock_text: (String::new(), false),
            font_dialog: None,
            split_dialog: None,
            script_prompts: Default::default(),
            script_guide: None,
            scripts,
            script_filter: String::new(),
            script_tree_expand: None,
            script_editor: None,
            script_deletion: None,
            menu_bar: None,
            about: None,
            prefs,
            update: None,
            download: None,
            update_window: false,
            update_announced: false,
            update_next: None,
            settings_window: None,
            diagnostics_window: false,
            logged_ppp: 0.0,
            look_shown: przmterm_session::preferences::Look::Dark,
            title_bar: titlebar::TitleBar::default(),
            transfer_dialog: None,
            fonts,
            sftp_windows: Vec::new(),
            sftp_next: 0,
            sftp_pending: None,
            shortcuts,
            keymap_editor: None,
            bundle_dialog: None,
            instance: None,
            open_requests: None,
            backup_choice: None,
            folder_dialog: None,
            quitting: false,
            highlights_dialog: None,
        }
    }

    /// Opens the setup assistant, looking for other terminals' sessions for
    /// its Import step (`automatic` at the first start: offered once).
    fn open_setup(&mut self, ctx: &egui::Context, automatic: bool) {
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        self.setup = Some(setup::SetupWizard::new(
            &self.prefs,
            log_choice(&dir),
            term_choice(&dir),
        ));
        let mut others = othersfind::OthersWindow::search(ctx, automatic);
        others.embedded = true;
        self.others = Some(others);
    }

    /// Keeps the log choices of the setup assistant in the session
    /// defaults (`defaults.toml`), leaving the rest of them as they are.
    fn save_log_choice(&mut self, choice: &setup::LogChoice) {
        self.edit_defaults(|defaults| {
            // What is the default is left unset, to be inherited.
            defaults.log.enabled = (!choice.enabled).then_some(false);
            defaults.log.dir = choice.dir.clone();
            defaults.log.timestamp = choice.timestamp.then_some(true);
            defaults.terminal.scrollback = (choice.scrollback
                != przmterm_session::DEFAULT_SCROLLBACK)
                .then_some(choice.scrollback);
        });
    }

    /// Keeps the terminal colours and cursor of the setup assistant in the
    /// session defaults; a default value is left unset, to be inherited.
    fn save_term_choice(&mut self, choice: &setup::TermChoice) {
        use przmterm_session::{DEFAULT_BACKGROUND, DEFAULT_FOREGROUND, color_text};
        let cursor = crate::view::CURSOR;
        let default_cursor = [cursor.r(), cursor.g(), cursor.b()];
        let set = |value: [u8; 3], default: [u8; 3]| (value != default).then(|| color_text(value));
        self.edit_defaults(|defaults| {
            let t = &mut defaults.terminal;
            t.background = set(choice.background, DEFAULT_BACKGROUND);
            t.foreground = set(choice.foreground, DEFAULT_FOREGROUND);
            t.cursor_color = set(choice.cursor_color, default_cursor);
            t.cursor = (choice.cursor != przmterm_session::CursorShape::default())
                .then_some(choice.cursor);
            t.cursor_blink = choice.cursor_blink.then_some(true);
        });
    }

    /// Changes the session defaults (`defaults.toml`) and reloads the
    /// sessions, which inherit them.
    fn edit_defaults(&mut self, change: impl FnOnce(&mut przmterm_session::SessionSettings)) {
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        let path = dir.join(przmterm_session::DEFAULTS_FILE);
        let mut defaults = if path.is_file() {
            match przmterm_session::read_session_settings(&path) {
                Ok(d) => d,
                Err(e) => {
                    self.notice = Some(format!("Defaults not saved: {e}"));
                    return;
                }
            }
        } else {
            przmterm_session::SessionSettings::default()
        };
        change(&mut defaults);
        if let Err(e) = przmterm_session::write_defaults(&dir, &defaults) {
            self.notice = Some(format!("Defaults not saved: {e}"));
            return;
        }
        self.reload_sessions();
    }

    /// The setup assistant, unless another window of its steps (Import,
    /// the vault, the settings folder) is in front.
    fn setup_ui(&mut self, ctx: &egui::Context) {
        if self.setup.is_none()
            || self.import_wizard.is_some()
            || self.import_start.is_some()
            || self.import_result.is_some()
            || self.folder_dialog.is_some()
            || self.vault.modal()
        {
            return;
        }
        use przmterm_session::location;
        let folder_fixed = if location::env_dir().is_some() {
            Some("PRZMTERM_HOME is set: it decides the folder while it is.")
        } else if location::portable_dir().is_some() {
            Some("This is a portable copy: its settings stay in PrzmTerm Data, beside it.")
        } else {
            None
        };
        let vault_made = self
            .config_dir
            .as_deref()
            .is_some_and(|d| d.join(przmterm_session::vault::VAULT_FILE).is_file());
        let Some(wizard) = &mut self.setup else {
            return;
        };
        let result = wizard.show(
            ctx,
            setup::Context {
                folder: self.config_dir.as_deref(),
                folder_fixed,
                others: self.others.as_mut().filter(|o| o.embedded),
                vault_made,
            },
        );
        match result {
            setup::SetupResult::Open => {}
            setup::SetupResult::Look(look) => {
                self.prefs.look = look;
                self.save_prefs();
            }
            setup::SetupResult::Mouse {
                copy_on_select,
                paste,
            } => {
                self.prefs.mouse.copy_on_select = copy_on_select;
                self.prefs.mouse.paste = paste.is_some();
                if let Some(button) = paste {
                    self.prefs.mouse.paste_button = button;
                }
                self.save_prefs();
            }
            setup::SetupResult::Logging(choice) => self.save_log_choice(&choice),
            setup::SetupResult::Terminal(choice) => self.save_term_choice(&choice),
            setup::SetupResult::ChooseFolder => {
                self.app_command(ctx, appmenu::AppCommand::SettingsFolder);
            }
            setup::SetupResult::Import(row) => self.import_other(row),
            setup::SetupResult::ImportFile => self.open_import(importstart::Source::PrzmTerm),
            setup::SetupResult::CreateVault => self.vault.open_window(),
            setup::SetupResult::Close => {
                self.setup = None;
                if self.others.as_ref().is_some_and(|o| o.embedded) {
                    self.others = None;
                }
                // Offered: not again by itself.
                self.prefs.others_checked = true;
                self.save_prefs();
            }
        }
    }

    /// Opens the Import window with `source` chosen.
    fn open_import(&mut self, source: importstart::Source) {
        self.import_back = None;
        self.import_start = Some(importstart::ImportStart::new(source));
    }

    /// Does what was chosen in the settings problems window.
    fn fix_problem(&mut self, fix: problems::Fix, config_dir: &std::path::Path) {
        use problems::Fix;
        let done = match fix {
            Fix::Edit(path) => {
                match Editor::fix(&path, config_dir) {
                    Some(editor) => self.editor = Some(editor),
                    None => self.notice = Some(format!("{} is not a session.", path.display())),
                }
                return;
            }
            Fix::DropUnknown(path) => przmterm_session::drop_unknown_settings(&path)
                .map(|()| "Removed the unknown settings.".to_string())
                .map_err(|e| e.to_string()),
            Fix::Delete(path) => std::fs::remove_file(&path)
                .map(|()| format!("Deleted {}.", path.display()))
                .map_err(|e| format!("{}: {e}", path.display())),
            Fix::Reveal(path) => {
                if let Err(e) = desktop::reveal(&path) {
                    self.notice = Some(format!("Cannot show {}: {e}", path.display()));
                }
                return;
            }
            Fix::OpenText(path) => {
                if let Err(e) = desktop::open_text(&path) {
                    self.notice = Some(format!("Cannot open {}: {e}", path.display()));
                }
                return;
            }
            Fix::Reload => Ok("Read the settings again.".to_string()),
        };
        self.notice = Some(match done {
            Ok(text) => text,
            Err(e) => e,
        });
        self.reload_sessions();
    }

    /// Reads the sessions again; open sessions take what changed in their
    /// settings. Returns the open sessions with a changed connection
    /// setting, which they take when they reconnect.
    /// After keyword sets were saved, renamed or deleted: renamed or deleted
    /// ones changed session files, read again (open sessions follow); saved
    /// ones are read again by the open sessions that use them.
    fn keyword_sets_changed(&mut self, changes: &[keywords::KeywordChange]) {
        if changes.is_empty() {
            return;
        }
        for change in changes {
            tracing::info!("keyword set {change:?}");
        }
        if changes
            .iter()
            .any(|c| !matches!(c, keywords::KeywordChange::Saved(_)))
        {
            self.reload_sessions();
        }
        let saved: Vec<String> = changes
            .iter()
            .filter_map(|c| match c {
                keywords::KeywordChange::Saved(name) => Some(name.clone()),
                _ => None,
            })
            .collect();
        self.reload_keyword_sets(&saved);
    }

    /// Open sessions using one of the keyword sets `names` read it again.
    fn reload_keyword_sets(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        tracing::debug!("keyword sets changed: {}", names.join(", "));
        let env = self.env();
        for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            if pane
                .origin
                .as_ref()
                .and_then(|s| s.keywords.as_ref())
                .is_some_and(|k| names.contains(k))
            {
                pane.reload_keywords(&env);
            }
        }
    }

    /// The saved passwords that go with the sessions `deletion` deletes:
    /// those no other session uses (the keychain keeps one per
    /// user@host:port, shared by sessions to the same place).
    fn passwords_to_forget(&self, deletion: &Deletion) -> Vec<String> {
        let leaving: Vec<&Session> = match deletion {
            Deletion::Session(s) => vec![s.as_ref()],
            Deletion::Many { sessions, .. } => sessions.iter().collect(),
            Deletion::Folder { .. } => Vec::new(),
        };
        unused_accounts(
            &leaving,
            &self.sessions.root.all_sessions(),
            &self.prefs.keychain_logins,
        )
    }

    /// Removes `accounts`' passwords from the keychain, and from the
    /// accounts noted for sessions with no user name, saying so.
    fn forget_accounts(&mut self, accounts: Vec<String>) {
        if accounts.is_empty() {
            return;
        }
        self.notice = Some(match accounts.as_slice() {
            [one] => format!("Forgot the password for {one}."),
            many => format!("Forgot {} saved passwords.", many.len()),
        });
        self.unnote_logins(&accounts);
        forget_passwords(accounts);
    }

    /// Drops `accounts`, whose passwords are being removed, from those
    /// noted for sessions with no user name; their connections no longer
    /// report them either (or they would be noted again).
    fn unnote_logins(&mut self, accounts: &[String]) {
        for pane in self.tabs.iter().flat_map(|t| &t.panes) {
            if pane
                .transport
                .keychain_account()
                .is_some_and(|a| accounts.contains(&a))
            {
                pane.transport.forget_keychain_account();
            }
        }
        let before = self.prefs.keychain_logins.len();
        for account in accounts {
            self.prefs.keychain_logins.remove(account);
        }
        if self.prefs.keychain_logins.len() != before {
            self.save_prefs();
        }
    }

    /// Saves a vault entry's new password a login handed over, unlocking
    /// the vault first if it was locked meanwhile.
    fn save_vault_update(&mut self) {
        if let Some(update) = self
            .tabs
            .iter()
            .flat_map(|t| &t.panes)
            .find_map(|p| p.transport.take_vault_update())
        {
            self.vault_update = Some(update);
            self.vault_update_asked = false;
        }
        let (Some((name, password)), Some(dir)) = (&self.vault_update, &self.config_dir) else {
            return;
        };
        if !self.vault.is_unlocked() {
            if !self.vault_update_asked {
                self.vault_update_asked = true;
                self.vault.ask_unlock(format!(
                    "Unlock the vault to update the entry {name} with the new password."
                ));
            }
            return;
        }
        self.notice = Some(match self.vault.set_password(name, password, dir) {
            Ok(0 | 1) => format!("Vault entry {name} updated."),
            Ok(n) => format!("Vault entry {name} updated: {n} sessions and folders use it."),
            Err(e) => format!("The vault entry {name} was not updated: {e}."),
        });
        self.vault_update = None;
    }

    /// Notes the keychain accounts that connections without a user name in
    /// their session logged in with (typed at `login as:`), so that Forget
    /// saved password, and deleting the session, can find them.
    fn note_logins(&mut self) {
        let new: Vec<String> = self
            .tabs
            .iter()
            .flat_map(|t| &t.panes)
            .filter(|p| {
                p.origin
                    .as_ref()
                    .is_none_or(|s| s.password_account().is_none())
            })
            .filter_map(|p| p.transport.keychain_account())
            .filter(|a| !self.prefs.keychain_logins.contains(a))
            .collect();
        if !new.is_empty() {
            self.prefs.keychain_logins.extend(new);
            self.save_prefs();
        }
    }

    /// The deletion of what is picked in the session list (what is inside
    /// a picked folder goes with it).
    fn picks_deletion(&self) -> Option<Deletion> {
        let mut sessions = Vec::new();
        let mut folders = Vec::new();
        let all = self.sessions.root.all_sessions();
        for path in self.session_picks.top() {
            if let Some(f) = find_folder(&self.sessions.root, &path) {
                folders.push((f.dir.clone(), f.name.clone(), f.session_count()));
            } else if let Some(s) = all.iter().find(|s| s.path == path) {
                sessions.push((*s).clone());
            }
        }
        (sessions.len() + folders.len() > 0).then_some(Deletion::Many {
            sessions,
            folders,
            keep: false,
        })
    }

    /// Moves what is picked into `dir` (not a folder into itself or inside
    /// itself).
    fn move_picks(&mut self, dir: &std::path::Path) {
        let mut moved = 0;
        let mut errors = Vec::new();
        for path in self.session_picks.top() {
            if path == dir || dir.starts_with(&path) || path.parent() == Some(dir) {
                continue;
            }
            let result = if path.is_dir() {
                przmterm_session::move_folder(&path, dir)
            } else {
                przmterm_session::move_session(&path, dir)
            };
            match result {
                Ok(_) => moved += 1,
                Err(e) => errors.push(format!(
                    "{}: {e}",
                    path.file_stem().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        self.notice = Some(if errors.is_empty() {
            match moved {
                0 => "Already there.".to_string(),
                1 => "Moved 1 item.".to_string(),
                n => format!("Moved {n} items."),
            }
        } else {
            format!("Moved {moved}; cannot move {}", errors.join("; "))
        });
        // The picks moved: their paths are gone.
        self.session_picks.clear();
        self.reload_sessions();
    }

    fn reload_sessions(&mut self) -> Vec<String> {
        self.session_picks.retain(|p| p.exists());
        if let Some(dir) = &self.config_dir {
            self.sessions = SessionTree::load(dir);
            tracing::debug!(
                "sessions read from {}: {} sessions, {} problems",
                dir.display(),
                self.sessions.root.all_sessions().len(),
                self.sessions.errors.len()
            );
            for problem in &self.sessions.errors {
                tracing::warn!("settings: {problem}");
            }
        }
        self.share_sessions();
        self.refresh_open_sessions()
    }

    /// Open sessions take their settings as saved now: a saved session from
    /// its file (and folders), a quick connect the global anti-idle.
    fn refresh_open_sessions(&mut self) -> Vec<String> {
        let saved = self.sessions.root.all_sessions();
        let global = self.sessions.root.inherited.anti_idle();
        let env = self.env();
        let mut reconnect = Vec::new();
        for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            if pane.is_launcher() {
                continue;
            }
            let Some(origin) = &mut pane.origin else {
                continue;
            };
            if origin.path.as_os_str().is_empty() {
                origin.anti_idle = global.clone();
                continue;
            }
            let Some(session) = saved.iter().find(|s| s.path == origin.path) else {
                continue;
            };
            let name = session.name.clone();
            if pane.apply_saved((*session).clone(), &env)
                && !pane.transport.is_closed()
                && !reconnect.contains(&name)
            {
                reconnect.push(name);
            }
        }
        reconnect
    }

    /// Tells the PrzmTerm shells which sessions there are, and gives them the
    /// font and cursor of the global settings.
    fn share_sessions(&mut self) {
        let mut defaults = self.sessions.root.inherited.clone();
        defaults.host = Some("localhost".into());
        if let Ok(session) = Session::resolve("PrzmTerm", Vec::new(), "", &defaults) {
            let look = view::TerminalView::for_session(&session).look();
            // Shells already open take a changed look too.
            if pane::shell_look().as_ref() != Some(&look) {
                pane::set_shell_look(look.clone());
                for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
                    if pane.is_launcher() {
                        pane.view.set_look(&look);
                    }
                }
            }
        }
        launcher::set_config_dir(self.config_dir.clone());
        launcher::set_catalog(
            self.sessions
                .root
                .all_sessions()
                .into_iter()
                .map(launcher::Entry::of)
                .collect(),
        );
    }

    fn env(&self) -> Env {
        Env {
            known_hosts: self
                .config_dir
                .clone()
                .unwrap_or_else(std::env::temp_dir)
                .join(przmterm_session::KNOWN_HOSTS_FILE),
            config_dir: self.config_dir.clone(),
            sessions: self
                .sessions
                .root
                .all_sessions()
                .into_iter()
                .cloned()
                .collect(),
            credentials: self.vault.credentials(),
            headless: false,
        }
    }

    /// Why the vault must be unlocked before `action`, if it must: a session
    /// it connects logs in with a vault entry.
    fn needs_unlock(&self, action: &Action, env: &Env) -> Option<String> {
        if self.vault.is_unlocked() {
            return None;
        }
        let dir = self.config_dir.as_deref()?;
        if !przmterm_session::vault::vault_path(dir).is_file() {
            return None;
        }
        let closed_origins = |panes: &[Pane]| -> Vec<Session> {
            panes
                .iter()
                .filter(|p| p.transport.is_closed())
                .filter_map(|p| p.origin.clone())
                .collect()
        };
        if let Action::Macro(press) = action {
            let names = przmterm_session::buttons::vault_entries(&press.chunks);
            return (!names.is_empty())
                .then(|| format!("Typing from the vault entry {}.", names.join(" and ")));
        }
        let sessions = match action {
            Action::Open(session) | Action::OpenHere(_, _, session) => vec![(**session).clone()],
            Action::Reconnect => closed_origins(std::slice::from_ref(self.tab().pane())),
            Action::ReconnectTab(t) => closed_origins(&self.tabs[*t].panes),
            _ => return None,
        };
        sessions.iter().find_map(|s| {
            let names = pane::vault_entries_used(s, env);
            (!names.is_empty()).then(|| {
                format!(
                    "{} logs in with the vault entry {}.",
                    s.name,
                    names.join(" and ")
                )
            })
        })
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    /// A pane on `session`. Already connected to it? Another channel on that
    /// connection instead of logging in (and 2FA) again.
    fn pane_for(&self, session: &Session, env: &Env, waker: Waker) -> Pane {
        let live = self.tabs.iter().flat_map(|t| &t.panes).find(|p| {
            !p.transport.is_closed()
                && p.origin
                    .as_ref()
                    .is_some_and(|o| o.path == session.path && o.name == session.name)
        });
        match live {
            Some(p) => p.clone_session(env, waker),
            None => {
                let size = self.tab().pane().size();
                Pane::open(session, env, size, waker)
            }
        }
    }

    /// What the PrzmTerm shells asked for, as actions.
    fn launcher_requests(&mut self) -> Vec<Action> {
        // What `add -c` checks against, and Tab after it lists.
        launcher::set_vault_names(self.vault.names());
        let mut actions = Vec::new();
        let mut reload = false;
        for (t, tab) in self.tabs.iter_mut().enumerate() {
            for (p, pane) in tab.panes.iter_mut().enumerate() {
                for request in pane.take_requests() {
                    let session = match request {
                        launcher::Request::Reload => {
                            reload = true;
                            continue;
                        }
                        launcher::Request::UnlockVault => {
                            if !self.vault.is_unlocked() {
                                self.vault.ask_unlock(
                                    "Unlock the vault to check the entry add -c names.".into(),
                                );
                            }
                            continue;
                        }
                        launcher::Request::Connect(target) => {
                            Session::quick_connect_with(&target, &self.sessions.root.inherited).ok()
                        }
                        launcher::Request::Open(label) => self
                            .sessions
                            .root
                            .all_sessions()
                            .into_iter()
                            .find(|s| launcher::Entry::of(s).label == label)
                            .cloned(),
                    };
                    match session {
                        Some(s) => actions.push(Action::OpenHere(t, p, Box::new(s))),
                        None => pane
                            .term
                            .feed(b"\x1b[31mThat session is gone; try sessions.\x1b[0m\r\n"),
                    }
                }
            }
        }
        // `add` or `delete` changed the session files.
        if reload {
            self.reload_sessions();
        }
        actions
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active_tab]
    }

    fn apply(&mut self, action: Action, ctx: &egui::Context) {
        if self.locked_target(&action) {
            self.notice = Some("The tab is locked: unlock it first.".into());
            return;
        }
        self.apply_inner(action, ctx);
        self.settle_tabs();
    }

    /// Whether `action` would type into, close or reach the session of a
    /// locked tab.
    fn locked_target(&self, action: &Action) -> bool {
        let locked = |t: usize| self.tabs.get(t).is_some_and(|tab| tab.lock.is_some());
        let active = self.active_tab;
        match action {
            Action::Macro(_)
            | Action::SendBreak
            | Action::Reconnect
            | Action::RequestClosePane
            | Action::ClosePane
            | Action::Split(_)
            | Action::SplitWith { .. }
            | Action::SeparatePane
            | Action::NewTab
            | Action::ToggleBroadcast => locked(active),
            Action::CloseTab(t)
            | Action::ReconnectTab(t)
            | Action::DisconnectTab(t)
            | Action::CloneTab(t)
            | Action::SeparateAll(t)
            | Action::SessionOptions(t)
            | Action::RunScript(t)
            | Action::StopScript(t)
            | Action::OpenSftp(t)
            | Action::OpenScp(t)
            | Action::TransferDialog(t, _)
            | Action::NewWindow(t, true) => locked(*t),
            Action::RequestClose(tabs) => tabs.iter().any(|&t| locked(t)),
            _ => false,
        }
    }

    /// After tabs moved: new ones go in the current window, groups keep
    /// their tabs together, and the current window's active tab is one of
    /// its own (the main window always has one).
    fn settle_tabs(&mut self) {
        let window = self.cur_window;
        for tab in &mut self.tabs {
            if tab.window == UNPLACED {
                tab.window = window;
            }
        }
        let active = self.tabs.get(self.active_tab).map(|t| t.id);
        // Each group's tabs right after its first one.
        let mut order: Vec<Tab> = Vec::with_capacity(self.tabs.len());
        for tab in std::mem::take(&mut self.tabs) {
            match tab.group {
                Some(g) => match order.iter().rposition(|t| t.group == Some(g)) {
                    Some(last) => order.insert(last + 1, tab),
                    None => order.push(tab),
                },
                None => order.push(tab),
            }
        }
        self.tabs = order;
        self.groups
            .retain(|g| self.tabs.iter().any(|t| t.group == Some(g.id)));
        let mine = |t: &Tab| t.window == window;
        let found = active.and_then(|id| self.tabs.iter().position(|t| t.id == id && mine(t)));
        self.active_tab = match found {
            Some(i) => i,
            None => {
                // The nearest tab of this window, before the one that went.
                let before = self.active_tab.min(self.tabs.len());
                match self.tabs[..before]
                    .iter()
                    .rposition(mine)
                    .or_else(|| self.tabs.iter().position(mine))
                {
                    Some(i) => i,
                    None if window == 0 => {
                        let mut tab = Tab::new(Pane::launcher());
                        tab.window = 0;
                        self.tabs.push(tab);
                        self.tabs.len() - 1
                    }
                    // An emptied window closes; any tab will do meanwhile.
                    None => 0,
                }
            }
        };
    }

    /// Whether the window lets the desktop through now: made for it, and
    /// the transparency on. Off, a solid colour is drawn under everything.
    fn clear_window(&self) -> bool {
        theme::see_through() && self.transparency().enabled
    }

    /// The see-through background: as Settings has it while open (a
    /// preview), else as saved.
    fn transparency(&self) -> przmterm_session::preferences::Transparency {
        self.settings_window
            .as_ref()
            .map_or(self.prefs.transparency, |w| w.transparency())
    }

    /// Draws the other windows: each its tabs and its active tab's panes.
    /// Dialogs open in the main window.
    fn show_windows(&mut self, ctx: &egui::Context) {
        let main = self.tabs.get(self.active_tab).map(|t| t.id);
        let clear = self.clear_window();
        let ids: Vec<u32> = self.windows.iter().map(|w| w.id).collect();
        for id in ids {
            let Some(w) = self.windows.iter().position(|w| w.id == id) else {
                continue;
            };
            let active = self.windows[w].active;
            let Some(index) = self
                .tabs
                .iter()
                .position(|t| t.id == active && t.window == id)
                .or_else(|| self.tabs.iter().position(|t| t.window == id))
            else {
                continue;
            };
            self.cur_window = id;
            self.active_tab = index;
            let title = format!("{} — PrzmTerm", self.tabs[index].title());
            let mut actions = Vec::new();
            let mut closing = false;
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of(("przm-window", id)),
                egui::ViewportBuilder::default()
                    .with_title(title)
                    .with_fullsize_content_view(MAC_TITLE)
                    .with_titlebar_shown(!MAC_TITLE)
                    // macOS is told at once, as the main window is; the
                    // others are made for it or not.
                    .with_transparent(if cfg!(target_os = "macos") {
                        clear
                    } else {
                        theme::see_through()
                    })
                    .with_inner_size([960.0, 600.0])
                    .with_min_inner_size([420.0, 260.0]),
                |ui, _| {
                    let ctx = ui.ctx().clone();
                    theme::set_backdrop(self.transparency().alpha(ctx.input(|i| i.focused)));
                    if ctx.input(|i| i.viewport().close_requested()) {
                        // Its tabs close first (asking if connected).
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        closing = true;
                    }
                    actions.extend(self.shortcuts(&ctx));
                    title_strip(ui);
                    self.tab_strip(ui, &mut actions);
                    self.terminal_area(ui, &mut actions);
                },
            );
            if closing {
                actions.push(Action::RequestClose(self.window_tabs()));
                // The question shows in the main window.
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
            for action in actions {
                self.apply(action, ctx);
            }
            if let Some(tab) = self.tabs.get(self.active_tab).filter(|t| t.window == id)
                && let Some(win) = self.windows.iter_mut().find(|w| w.id == id)
            {
                win.active = tab.id;
            }
        }
        // Back to the main window.
        self.cur_window = 0;
        self.windows
            .retain(|w| self.tabs.iter().any(|t| t.window == w.id));
        self.active_tab = main
            .and_then(|id| self.tabs.iter().position(|t| t.id == id && t.window == 0))
            .or_else(|| self.tabs.iter().position(|t| t.window == 0))
            .unwrap_or(0);
        self.settle_tabs();
    }

    /// The dialogs of tab groups and locking: naming a group, sending to
    /// it, and the password that locks a tab.
    fn group_dialogs(
        &mut self,
        ctx: &egui::Context,
        center: egui::Pos2,
        enter: bool,
        escape: bool,
    ) {
        let window = |title: &'static str| {
            egui::Window::new(title)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(center)
                .collapsible(false)
                .resizable(false)
        };
        let buttons = |ui: &mut egui::Ui, ok: &str, can: bool, answer: &mut Option<bool>| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(can, egui::Button::new(ok)).clicked() {
                        *answer = Some(true);
                    }
                    if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                        *answer = Some(false);
                    }
                });
            });
        };
        if let Some(naming) = &mut self.group_rename {
            let mut answer = None;
            let title = if naming.group.is_some() {
                "Rename group"
            } else {
                "New group"
            };
            window(title).show_fit(ctx, |ui| {
                ui.set_width(theme::DIALOG_WIDTH);
                ui.add(egui::TextEdit::singleline(&mut naming.name).desired_width(f32::INFINITY))
                    .request_focus();
                ui.add_space(8.0);
                buttons(ui, "OK", true, &mut answer);
            });
            if enter {
                answer = Some(true);
            }
            if let Some(yes) = answer {
                let naming = self.group_rename.take().expect("open");
                let name = naming.name.trim().to_string();
                if yes {
                    match naming.group {
                        Some(g) => {
                            if !name.is_empty()
                                && let Some(group) = self.groups.iter_mut().find(|x| x.id == g)
                            {
                                group.name = name;
                            }
                        }
                        // Only now does the group exist.
                        None => self.new_group(&naming.tabs, name),
                    }
                }
            }
        }
        if let Some((g, text, enter_after)) = &mut self.group_send {
            let g = *g;
            let name = self
                .groups
                .iter()
                .find(|x| x.id == g)
                .map(|x| x.name.clone())
                .unwrap_or_default();
            let targets: Vec<(usize, usize)> = self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.group == Some(g) && t.lock.is_none())
                .flat_map(|(ti, t)| {
                    t.panes
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.origin.is_some() && !p.transport.is_closed())
                        .map(move |(pi, _)| (ti, pi))
                })
                .collect();
            let mut answer = None;
            window("Send to group").show_fit(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(format!(
                    "To {} connected session{} of {name}:",
                    targets.len(),
                    if targets.len() == 1 { "" } else { "s" }
                ));
                ui.add(
                    egui::TextEdit::multiline(text)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("one command per line"),
                )
                .request_focus();
                crate::theme::checkbox(ui, enter_after, "Press Enter after each line");
                ui.weak("Locked tabs are left out.");
                buttons(
                    ui,
                    "Send",
                    !targets.is_empty() && !text.is_empty(),
                    &mut answer,
                );
            });
            if let Some(yes) = answer {
                if yes {
                    let mut bytes = Vec::new();
                    if *enter_after {
                        for line in text.lines() {
                            bytes.extend_from_slice(line.as_bytes());
                            bytes.push(b'\r');
                        }
                    } else {
                        bytes.extend_from_slice(text.as_bytes());
                    }
                    for (t, p) in &targets {
                        self.tabs[*t].panes[*p].send(&bytes);
                    }
                    self.notice = Some(format!("Sent to {} session(s) of {name}.", targets.len()));
                }
                self.group_send = None;
            }
        }
        if let Some((id, first, again)) = &mut self.lock_dialog {
            let mut answer = None;
            let can = !first.is_empty() && first == again;
            window("Lock tab").show_fit(ctx, |ui| {
                ui.set_max_width(300.0);
                ui.label(
                    "The tab hides its screen, and nothing is typed in it nor closes it \
                     until this password is given again. It is not saved anywhere.",
                );
                ui.add_space(4.0);
                let field = ui.add(
                    egui::TextEdit::singleline(first)
                        .password(true)
                        .hint_text("Password")
                        .desired_width(f32::INFINITY),
                );
                // Focus once, so Tab can move on to the second field.
                if ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
                ui.add(
                    egui::TextEdit::singleline(again)
                        .password(true)
                        .hint_text("Again")
                        .desired_width(f32::INFINITY),
                );
                if !again.is_empty() && first != again {
                    ui.colored_label(ui.visuals().warn_fg_color, "The two do not match.");
                }
                buttons(ui, "Lock", can, &mut answer);
            });
            if enter && can {
                answer = Some(true);
            }
            if let Some(yes) = answer {
                if yes {
                    let id = *id;
                    match przmterm_session::vault::Lock::new(first) {
                        Ok(lock) => {
                            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                                tab.lock = Some(lock);
                            }
                            self.broadcast = false;
                        }
                        Err(e) => self.notice = Some(format!("Failed: {e}")),
                    }
                }
                self.lock_dialog = None;
            }
        }
    }

    /// "Group N" with the lowest N no open group is called.
    fn free_group_name(&self) -> String {
        (1..)
            .map(|n| format!("Group {n}"))
            .find(|name| {
                !self
                    .groups
                    .iter()
                    .any(|g| g.name.eq_ignore_ascii_case(name))
            })
            .unwrap_or_default()
    }

    /// A group of the tabs `tabs` (by id) called `name`.
    fn new_group(&mut self, tabs: &[u64], name: String) {
        let id = self.next_group;
        self.next_group += 1;
        let used: Vec<egui::Color32> = self.groups.iter().map(|g| g.color).collect();
        let color = theme::GROUP_COLORS
            .iter()
            .copied()
            .find(|c| !used.contains(c))
            .unwrap_or(theme::GROUP_COLORS[id as usize % theme::GROUP_COLORS.len()]);
        self.groups.push(Group {
            id,
            name: if name.is_empty() {
                self.free_group_name()
            } else {
                name
            },
            color,
        });
        for tab in &mut self.tabs {
            if tabs.contains(&tab.id) {
                tab.group = Some(id);
            }
        }
        self.settle_tabs();
    }

    /// A locked tab: in place of its panes, the password that opens it.
    fn locked_ui(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
        let mut unlock = false;
        let dialog = self.modal_open();
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((rect.height() / 2.0 - 70.0).max(10.0));
                let (icon, _) =
                    ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                icons::draw_scaled(
                    ui.painter(),
                    icons::Icon::Lock,
                    icon,
                    ui.visuals().text_color(),
                    2.2,
                );
                ui.add_space(6.0);
                ui.strong("This tab is locked");
                ui.add_space(6.0);
                let (text, wrong) = &mut self.unlock_text;
                let field = ui.add(
                    egui::TextEdit::singleline(text)
                        .password(true)
                        .hint_text("Password")
                        .desired_width(220.0),
                );
                if !dialog {
                    field.request_focus();
                }
                if field.changed() {
                    *wrong = false;
                }
                if *wrong {
                    ui.colored_label(ui.visuals().error_fg_color, "Wrong password.");
                }
                ui.add_space(4.0);
                unlock = ui.button("Unlock").clicked()
                    || (field.has_focus() || field.lost_focus())
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
        });
        if unlock {
            let tab = &mut self.tabs[self.active_tab];
            let (text, wrong) = &mut self.unlock_text;
            if tab.lock.as_ref().is_some_and(|l| l.opens(text)) {
                tab.lock = None;
            } else {
                *wrong = true;
            }
            text.clear();
        }
    }

    /// The tabs of the current window, in order.
    /// The New folder dialog, for a folder at the top level.
    fn new_folder(&mut self) {
        self.name_dialog = Some(NameDialog {
            title: "New folder",
            dir: self.sessions.root.dir.clone(),
            rename: false,
            value: String::new(),
            error: None,
            color: None,
            scripts: false,
        });
    }

    /// A menu entry's text: some say what they would do now.
    fn menu_label(&self, id: &str, label: &'static str) -> String {
        let pane = self.tab().pane();
        match id {
            "toggle_log" if pane.log.is_some() => "Stop Logging".into(),
            "act-broadcast" if self.broadcast => "Stop Sending to All Sessions".into(),
            "act-session-settings"
                if pane
                    .origin
                    .as_ref()
                    .is_some_and(|s| s.path.as_os_str().is_empty()) =>
            {
                "Save Session".into()
            }
            _ => label.into(),
        }
    }

    /// Whether a ticked menu entry (`menubar::Entry::Check`) is on.
    fn menu_checked(&self, id: &str) -> bool {
        let tab = self.tab();
        match id {
            "toggle_sessions" => self.prefs.session_list.sessions_tab,
            "toggle_scripts" => self.prefs.session_list.scripts_tab,
            "toggle_buttons" => self.buttons.visible,
            "toggle_keywords" => {
                tab.panes.iter().any(|p| p.view.highlighter.is_some())
                    && !tab.panes.iter().any(|p| p.view.keywords_off)
            }
            _ => false,
        }
    }

    /// Whether a menu entry can be used now.
    fn menu_enabled(&self, id: &str) -> bool {
        let tab = self.tab();
        let pane = tab.pane();
        let session = pane.origin.is_some();
        let live = session && !pane.transport.is_closed();
        let ssh_live = live
            && pane
                .origin
                .as_ref()
                .is_some_and(|s| s.protocol == przmterm_core::Protocol::Ssh);
        let has_log = pane.log_path.as_ref().is_some_and(|p| p.is_file());
        match id {
            "act-new-session"
            | "act-new-folder"
            | "act-import"
            | "act-restore"
            | "act-backup"
            | "act-show-settings-folder"
            | "act-script-manager"
            | "act-new-script" => self.config_dir.is_some(),
            "reconnect" => tab
                .panes
                .iter()
                .any(|p| p.origin.is_some() && p.transport.is_closed()),
            "disconnect" => tab.connected() > 0,
            // Only a session with a keyword set has colours to hide.
            "toggle_keywords" => tab.panes.iter().any(|p| p.view.highlighter.is_some()),
            // One pane: closing it is closing the tab (that entry).
            "close_pane" => tab.panes.len() > 1,
            "clone_session" | "act-session-settings" => session,
            "act-open-log" | "act-reveal-log" => has_log,
            "act-log-settings" => pane.origin.as_ref().is_some_and(|s| s.path.is_file()),
            "open_sftp" | "open_scp" => ssh_live,
            "send_files" | "receive_files" => live && pane.transfer().is_none(),
            "send_break" => pane.view.offer_break && !pane.transport.is_closed(),
            "act-separate-pane" | "separate_panes" | "act-broadcast" => tab.panes.len() > 1,
            "stop_script" => pane.script_name().is_some(),
            "zoom_reset" => pane.view.zoom_base.is_some(),
            // A full-screen program would draw the screen again.
            "clear_screen" | "clear_all" => !pane.term.screen().in_alt_screen(),
            _ => true,
        }
    }

    /// Does what a menu entry (`menubar::MENUS`, or the macOS menu bar) is
    /// for.
    fn menu_pick(&mut self, ctx: &egui::Context, id: &str, actions: &mut Vec<Action>) {
        if let Some(command) = appmenu::AppCommand::from_id(id) {
            self.app_command(ctx, command);
            return;
        }
        let t = self.active_tab;
        let action = match id {
            "act-new-session" => {
                self.editor = Some(Editor::new_session(&[]));
                None
            }
            "act-new-folder" => {
                self.new_folder();
                None
            }
            "act-import" => {
                self.open_import(importstart::Source::SecureCrt);
                None
            }
            "act-restore" => {
                self.open_import(importstart::Source::PrzmTerm);
                None
            }
            "act-backup" => {
                self.back_up();
                None
            }
            "act-script-manager" => {
                // The editor, on the first script (or a new one).
                let first = self.scripts.all_scripts().first().map(|s| s.path.clone());
                let root = self.scripts.dir.clone();
                self.open_script_editor(match first {
                    Some(path) => scripteditor::ScriptEditor::edit(&path),
                    None => Ok(scripteditor::ScriptEditor::new(&root, "", "")),
                });
                None
            }
            "act-new-script" => {
                let root = self.scripts.dir.clone();
                self.open_script_editor(Ok(scripteditor::ScriptEditor::new(&root, "", "")));
                None
            }
            "act-show-settings-folder" => {
                if let Some(dir) = &self.config_dir
                    && let Err(e) = desktop::reveal(dir)
                {
                    self.notice = Some(format!("Cannot show it: {e}"));
                }
                None
            }
            "act-copy" => Some(Action::Copy),
            "act-paste" => Some(Action::Paste),
            "act-select-all" => Some(Action::SelectAll),
            "act-separate-pane" => Some(Action::SeparatePane),
            "act-session-settings" => Some(Action::SessionOptions(t)),
            "act-log-to" => Some(Action::LogTo),
            "act-save-history" => Some(Action::SaveHistory),
            "act-open-log" => Some(Action::OpenLog),
            "act-reveal-log" => Some(Action::RevealLog),
            "act-log-settings" => Some(Action::LogSettings),
            "act-broadcast" => Some(Action::ToggleBroadcast),
            "act-font" => Some(Action::FontTab(t)),
            other => self.command_action(other),
        };
        actions.extend(action);
    }

    /// The menu bar in the window (Windows and Linux; macOS has its own).
    /// Its entries' padding is [`MENU_PADDING`].
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    /// Quick connect: its field, the (?) of examples and the arrow of what
    /// was opened with it (in that order), and its error, in a
    /// right-to-left row: the field takes the width left of the row.
    /// `focus`: its icon was clicked, so the keyboard goes to the field.
    fn quick_connect_field(&mut self, ui: &mut egui::Ui, focus: bool, actions: &mut Vec<Action>) {
        // What was opened here before, newest first.
        let history = icons::button(ui, icons::Icon::ChevronDown, false)
            .on_hover_text("Opened with Quick connect before");
        let mut go = false;
        let mut clear = false;
        egui::Popup::menu(&history).show(|ui| {
            theme::menu(ui);
            if self.prefs.quick_connect_history.is_empty() {
                ui.weak("Nothing opened with Quick connect yet.");
            }
            for target in &self.prefs.quick_connect_history {
                if ui.button(egui::RichText::new(target).monospace()).clicked() {
                    self.quick_connect = target.clone();
                    go = true;
                    ui.close();
                }
            }
            if !self.prefs.quick_connect_history.is_empty() {
                ui.separator();
                if ui.button("Clear History").clicked() {
                    clear = true;
                    ui.close();
                }
            }
        });
        // (?) opens the examples; one clicked goes in the field, with the
        // cursor at its end to edit it.
        ui.spacing_mut().item_spacing.x = theme::SPACE_4;
        let examples = crate::widgets::help_icon(ui, "Examples")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut focus = focus;
        egui::Popup::menu(&examples).show(|ui| {
            theme::compact_menu(ui);
            for text in QUICK_CONNECT_EXAMPLES {
                if ui.button(egui::RichText::new(text).monospace()).clicked() {
                    self.quick_connect = text.to_string();
                    focus = true;
                    ui.close();
                }
            }
        });
        ui.spacing_mut().item_spacing.x = theme::SPACE_8;
        let width = ui.available_width().max(QUICK_CONNECT_MIN);
        let id = egui::Id::unique(QUICK_CONNECT_ID);
        let edit = ui.add(
            egui::TextEdit::singleline(&mut self.quick_connect)
                .id(id)
                .hint_text("Quick connect: host or user@host:port, then Enter")
                .font(egui::TextStyle::Monospace)
                .desired_width(width),
        );
        if focus {
            edit.request_focus();
            let end = self.quick_connect.chars().count();
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(end),
                )));
            state.store(ui.ctx(), id);
            ui.ctx().request_repaint();
        }
        if edit.changed() {
            self.quick_error = None;
        }
        // What is wrong with it: a red outline and the reason under the
        // field, until it is changed (the row has no room for a sentence).
        if let Some(err) = &self.quick_error {
            let pal = theme::p();
            ui.painter().rect_stroke(
                edit.rect,
                theme::RADIUS_CONTROL,
                egui::Stroke::new(1.0, pal.danger),
                egui::StrokeKind::Inside,
            );
            egui::Area::new(egui::Id::unique("quick-connect-error"))
                .order(egui::Order::Foreground)
                .fixed_pos(edit.rect.left_bottom() + egui::vec2(0.0, theme::SPACE_4))
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(edit.rect.width().max(280.0));
                        ui.colored_label(pal.danger_text, err);
                    });
                });
        }
        go |= edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if clear {
            self.prefs.quick_connect_history.clear();
            self.save_prefs();
        }
        if go {
            match Session::quick_connect_with(&self.quick_connect, &self.sessions.root.inherited) {
                Ok(session) => {
                    self.quick_error = None;
                    self.prefs.remember_quick_connect(&self.quick_connect);
                    self.save_prefs();
                    actions.push(Action::Open(Box::new(session)));
                }
                Err(e) => {
                    self.quick_error = Some(e);
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    /// The session list: its header (pin, reload, lock, settings, +), the
    /// search and the tree. `pinned`: shown as a panel; otherwise it is the
    /// list opened over the terminal from the folded strip.
    /// With a page: puts its tab on the side panel's edge, or takes it off
    /// (*View › Session List*, *Script List*), as the button bar is shown or
    /// hidden; a tab put back is the one shown. Without: pins or unpins the
    /// panel.
    fn toggle_side(&mut self, page: Option<SidePage>) {
        let list = &mut self.prefs.session_list;
        match page {
            Some(p) => {
                let on = !list.has_tab(p);
                match p {
                    SidePage::Sessions => list.sessions_tab = on,
                    SidePage::Scripts => list.scripts_tab = on,
                }
                if on {
                    list.page = p;
                }
            }
            None => {
                self.sessions_hidden = !self.sessions_hidden;
                self.sessions_pinnings += 1;
                list.pinned = !self.sessions_hidden;
            }
        }
        // Kept for the next start.
        self.save_prefs();
    }

    /// The side panel on `page`, its search taking the keys. Unpinned, it
    /// opens over the terminal and stays until Escape or a session or
    /// script is opened; the shortcut again while it shows closes it.
    fn open_side(&mut self, page: SidePage) {
        let pinned = !self.sessions_hidden;
        if !pinned && self.side_held && self.prefs.session_list.page == page {
            self.close_side();
            return;
        }
        if self.prefs.session_list.page != page {
            self.prefs.session_list.page = page;
            self.save_prefs();
        }
        if !pinned {
            self.sessions_peek = Some(None);
            self.side_held = true;
        }
        self.side_search_focus = true;
    }

    /// Closes the unpinned list opened by its shortcut.
    fn close_side(&mut self) {
        self.side_held = false;
        self.sessions_peek = None;
    }

    /// The side panel's pin: lit while pinned; unpinned, the panel hides to
    /// the rail and opens while the pointer is on it.
    fn pin_button(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>, pinned: bool) {
        let pin_hint = if pinned {
            "Auto hide: fold the panel to the edge"
        } else {
            "Keep the panel open"
        };
        if icons::button(ui, icons::Icon::Pin, pinned)
            .on_hover_text(pin_hint)
            .clicked()
        {
            actions.push(Action::TogglePin);
        }
    }

    /// The lock of dragging in the side panel's lists (of `what`).
    fn drag_lock_button(&mut self, ui: &mut egui::Ui, what: &str) {
        let hint = if self.drag_unlocked {
            format!(
                "Dragging is on: drag {what} and folders by their dots onto a folder. Click to lock."
            )
        } else {
            format!("Unlock to drag {what} and folders between folders")
        };
        let lock = if self.drag_unlocked {
            icons::Icon::Unlock
        } else {
            icons::Icon::Lock
        };
        if icons::button(ui, lock, self.drag_unlocked)
            .on_hover_text(hint)
            .clicked()
        {
            self.drag_unlocked = !self.drag_unlocked;
            self.session_picks.clear();
        }
    }

    /// What the side panel shows now.
    fn side_page_ui(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, pinned: bool) {
        match self.prefs.session_list.shown() {
            Some(SidePage::Sessions) => self.sessions_ui(ui, actions, pinned),
            Some(SidePage::Scripts) => self.scripts_ui(ui, actions, pinned),
            None => {}
        }
    }

    fn sessions_ui(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, pinned: bool) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            self.pin_button(ui, actions, pinned);
            ui.add_space(2.0);
            ui.strong("Sessions");
            ui.add_space(2.0);
            if icons::button(ui, icons::Icon::Reload, false)
                .on_hover_text("Reload")
                .clicked()
            {
                self.reload_sessions();
            }
            self.drag_lock_button(ui, "sessions");
            if self.config_dir.is_some()
                && icons::button(ui, icons::Icon::Gear, false)
                    .on_hover_text("Settings: the defaults of every session")
                    .clicked()
            {
                self.open_settings(true);
            }
            if self.config_dir.is_some() {
                let plus = icons::button(ui, icons::Icon::Plus, false)
                    .on_hover_text("New session or folder, or import");
                egui::Popup::menu(&plus).show(|ui| {
                    crate::theme::compact_menu(ui);
                    if ui.button("New session").clicked() {
                        self.editor = Some(Editor::new_session(&[]));
                        ui.close();
                    }
                    if ui.button("New folder").clicked() {
                        self.new_folder();
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .button("Restore or Import")
                        .on_hover_text("A backup or sessions exported from PrzmTerm")
                        .clicked()
                    {
                        ui.close();
                        self.open_import(importstart::Source::PrzmTerm);
                    }
                    if ui
                        .button("Import from Another Terminal")
                        .on_hover_text(
                            "Another terminal's export: sessions, keyword lists, buttons",
                        )
                        .clicked()
                    {
                        ui.close();
                        self.open_import(importstart::Source::SecureCrt);
                    }
                });
            }
        });
        // While the search has the keys, the arrows move through the list
        // and Enter opens what is marked (the first match, to begin with).
        let search_id = egui::Id::unique("session-search");
        let searching = ui.memory(|m| m.has_focus(search_id));
        let filter_now = self.session_filter.trim().to_lowercase();
        self.session_nav.keys(ui, searching, &filter_now);
        let search = ui.add(
            egui::TextEdit::singleline(&mut self.session_filter)
                .id(search_id)
                .hint_text(icons::hint(ui, "Name, host or IP"))
                .desired_width(f32::INFINITY),
        );
        // Opened by its shortcut: ready to type.
        if std::mem::take(&mut self.side_search_focus) {
            search.request_focus();
        }
        // Esc clears the search (it takes the focus off the field before
        // we see it).
        if (search.has_focus() || search.lost_focus())
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.session_filter.clear();
        }
        ui.separator();
        // Long names stay on one line; the list scrolls sideways.
        // Solid scroll bars take their own room, so they never cover
        // the last session (or the end of a long name).
        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                // Rows as close as a file tree's.
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().interact_size.y = 22.0;
                let mut picked = Vec::new();
                // Empty folders are shown too: one just made has no
                // sessions yet.
                if self.sessions.root.all_sessions().is_empty()
                    && self.sessions.root.folders.is_empty()
                {
                    let hint = match &self.config_dir {
                        Some(_) => "No sessions yet.\n+ › New session… adds one.",
                        None => "No configuration directory.",
                    };
                    ui.weak(hint);
                } else {
                    let drag = self.drag_unlocked;
                    // Always shown while unlocked, so the tree does not move mid-drag.
                    if drag {
                        let (_, dropped) = ui.dnd_drop_zone::<DragItem, _>(
                            egui::Frame::default().inner_margin(4.0),
                            |ui| {
                                ui.weak("Drop here for the top level");
                            },
                        );
                        if let Some(payload) = dropped {
                            picked.push(TreeAction::Move(
                                payload.0.clone(),
                                self.sessions.root.dir.clone(),
                            ));
                        }
                    }
                    let filter = self.session_filter.trim().to_lowercase();
                    if !filter.is_empty()
                        && !self
                            .sessions
                            .root
                            .all_sessions()
                            .iter()
                            .any(|s| session_matches(s, &filter))
                    {
                        ui.weak("No session matches.");
                    }
                    let open: std::collections::HashSet<PathBuf> = self
                        .tabs
                        .iter()
                        .flat_map(|t| &t.panes)
                        .filter(|p| !p.transport.is_closed())
                        .filter_map(|p| p.origin.as_ref().map(|o| o.path.clone()))
                        .filter(|p| !p.as_os_str().is_empty())
                        .collect();
                    folder_ui(
                        ui,
                        &self.sessions.root,
                        &mut picked,
                        drag,
                        &filter,
                        &open,
                        self.tree_expand.take(),
                        &self.prefs.closed_folders,
                        &self.prefs.keychain_logins,
                        &mut self.session_nav,
                        &self.session_picks,
                    );
                }
                self.session_nav.end();
                // A new search: what it hides leaves the picks.
                let filter = self.session_filter.trim().to_lowercase();
                if filter != self.picks_filter {
                    if !filter.is_empty() {
                        let shown = self.session_nav.order_paths();
                        self.session_picks
                            .retain(|p| shown.contains(&p.to_path_buf()));
                    }
                    self.picks_filter = filter;
                }
                // Esc with the pointer on the list lets the picks go.
                if !self.session_picks.is_empty()
                    && ui.rect_contains_pointer(ui.max_rect())
                    && ui.input(|i| i.key_pressed(Key::Escape))
                {
                    self.session_picks.clear();
                }
                if !self.sessions.errors.is_empty() {
                    ui.separator();
                    let n = self.sessions.errors.len();
                    let text = if n == 1 {
                        "1 file with a problem".to_string()
                    } else {
                        format!("{n} files with problems")
                    };
                    let warn = ui.visuals().warn_fg_color;
                    if icons::icon_text_button(
                        ui,
                        icons::Icon::Warning,
                        warn,
                        &text,
                        None,
                        Some(warn),
                    )
                    .on_hover_text("See which and fix them")
                    .clicked()
                    {
                        self.problems.open = true;
                    }
                }
                // The free space below: right-click for what the
                // list as a whole can do.
                if self.config_dir.is_some() {
                    let room = ui.available_size().max(egui::vec2(0.0, 40.0));
                    let (_, rest) = ui.allocate_exact_size(room, egui::Sense::click());
                    if rest.clicked() {
                        self.session_picks.clear();
                    }
                    rest.context_menu(|ui| list_menu(ui, &mut picked));
                }
                {
                    for p in picked {
                        match p {
                            TreeAction::Connect(s) => actions.push(Action::Open(Box::new(s))),
                            TreeAction::Browse(s, scp) => {
                                actions.push(Action::BrowseFor(Box::new(s), scp));
                            }
                            TreeAction::Edit(s) => self.editor = Some(Editor::edit(&s)),
                            TreeAction::Duplicate(s) => self.editor = Some(Editor::duplicate(&s)),
                            TreeAction::Delete(s) => {
                                self.confirm_delete = Some(Deletion::Session(Box::new(s)))
                            }
                            TreeAction::Pick(path, how) => {
                                let order = self.session_nav.order_paths();
                                self.session_picks.click(&path, how, &order);
                            }
                            TreeAction::DeletePicks => {
                                self.confirm_delete = self.picks_deletion();
                            }
                            // Dragging one of several picked: all of them go.
                            TreeAction::Move(path, dir)
                                if self.session_picks.len() > 1
                                    && self.session_picks.contains(&path) =>
                            {
                                self.move_picks(&dir);
                            }
                            TreeAction::Move(path, dir) => {
                                let moved = if path.is_dir() {
                                    przmterm_session::move_folder(&path, &dir)
                                } else {
                                    przmterm_session::move_session(&path, &dir)
                                };
                                self.notice = Some(match moved {
                                    Ok(new) if new == path => "Already there.".into(),
                                    Ok(_) => format!(
                                        "Moved {}.",
                                        path.file_stem().unwrap_or_default().to_string_lossy()
                                    ),
                                    Err(e) => format!("Cannot move: {e}"),
                                });
                                self.reload_sessions();
                            }
                            TreeAction::NewSession(trail) => {
                                self.editor = Some(Editor::new_session(&trail))
                            }
                            TreeAction::NewFolder(parent) => {
                                // An empty path: the top level.
                                let parent = if parent.as_os_str().is_empty() {
                                    self.sessions.root.dir.clone()
                                } else {
                                    parent
                                };
                                self.name_dialog = Some(NameDialog {
                                    title: "New folder",
                                    dir: parent,
                                    rename: false,
                                    value: String::new(),
                                    error: None,
                                    color: None,
                                    scripts: false,
                                })
                            }
                            TreeAction::RenameFolder(dir, name) => {
                                self.name_dialog = Some(NameDialog {
                                    title: "Rename folder",
                                    dir,
                                    rename: true,
                                    value: name,
                                    error: None,
                                    color: None,
                                    scripts: false,
                                })
                            }
                            TreeAction::FolderSettings(trail) => {
                                if let Some(f) = self.sessions.root.find(&trail) {
                                    self.editor = Some(Editor::folder(f));
                                }
                            }
                            TreeAction::DeleteFolder(dir, name, sessions) => {
                                self.confirm_delete = Some(Deletion::Folder {
                                    dir,
                                    name,
                                    sessions,
                                    keep: true,
                                })
                            }
                            TreeAction::Export(path, name) => self.export(&path, &name),
                            TreeAction::ForgetPassword(s) => {
                                let accounts = s.password_accounts(&self.prefs.keychain_logins);
                                self.forget_accounts(accounts);
                            }
                            TreeAction::FolderColor(dir, color) => {
                                if let Err(e) =
                                    przmterm_session::set_folder_color(&dir, color.as_deref())
                                {
                                    self.notice = Some(format!("Cannot set the colour: {e}"));
                                }
                                self.reload_sessions();
                            }
                            TreeAction::SessionColor(path, color) => {
                                if let Err(e) =
                                    przmterm_session::set_session_color(&path, color.as_deref())
                                {
                                    self.notice = Some(format!("Cannot set the colour: {e}"));
                                }
                                self.reload_sessions();
                            }
                            TreeAction::ExpandAll(open) => {
                                self.tree_expand = Some(open);
                                let mut closed = std::collections::BTreeSet::new();
                                if !open {
                                    all_folder_keys(&self.sessions.root, &mut closed);
                                }
                                self.prefs.closed_folders = closed;
                                self.save_prefs();
                            }
                            TreeAction::FolderOpen(key, open) => {
                                if open {
                                    self.prefs.closed_folders.remove(&key);
                                } else {
                                    self.prefs.closed_folders.insert(key);
                                }
                                self.save_prefs();
                            }
                            TreeAction::Reload => {
                                self.reload_sessions();
                                self.notice = Some("Read the sessions again.".into());
                            }
                            TreeAction::GlobalSettings => self.open_settings(true),
                            TreeAction::ShowSettingsFolder => {
                                if let Some(dir) = &self.config_dir
                                    && let Err(e) = desktop::reveal(dir)
                                {
                                    self.notice = Some(format!("Cannot show it: {e}"));
                                }
                            }
                        }
                    }
                }
            });
    }

    /// The side panel's rail at the left edge: a tab for the sessions and
    /// one for the scripts below it, written up the rail. Pinned, a click
    /// shows that page; unpinned, the pointer on a tab opens its page over
    /// the terminal. Returns the rail's rectangle.
    fn side_rail(&mut self, ui: &mut egui::Ui) -> egui::Rect {
        let pinned = !self.sessions_hidden;
        let hints = [
            self.keys_hint("toggle_sessions"),
            self.keys_hint("toggle_scripts"),
        ];
        let shown = egui::Panel::left("side-rail")
            .frame(theme::sidebar(ui.style()).inner_margin(0))
            .resizable(false)
            .exact_size(FOLDED_WIDTH)
            .show(ui, |ui| {
                let rect = ui.max_rect();
                ui.allocate_rect(rect, egui::Sense::hover());
                let pal = theme::p();
                let now = ui.input(|i| i.time);
                // A button held: something is being dragged (a selection),
                // not the pointer coming to open the panel.
                let pressed = ui.input(|i| i.pointer.any_down());
                let mut resting = None;
                // The tabs one under the other, touching.
                let mut top = rect.top();
                let tabs = [
                    (SidePage::Sessions, "Sessions"),
                    (SidePage::Scripts, "Scripts"),
                ];
                for (i, (page, label)) in tabs.into_iter().enumerate() {
                    // A tab taken off in View is not on the edge.
                    if !self.prefs.session_list.has_tab(page) {
                        continue;
                    }
                    let hint = &hints[i];
                    let galley = ui.painter().layout_no_wrap(
                        label.into(),
                        theme::caption_font(),
                        pal.text_secondary,
                    );
                    let tab = egui::Rect::from_min_size(
                        egui::pos2(rect.left(), top),
                        egui::vec2(
                            rect.width(),
                            2.0 * (galley.size().x + 2.0 * theme::SPACE_16),
                        ),
                    );
                    top = tab.bottom();
                    let response = ui.interact(
                        tab,
                        egui::Id::unique(("side-tab", label)),
                        egui::Sense::click(),
                    );
                    let showing = self.prefs.session_list.shown() == Some(page)
                        && (pinned || self.sessions_peek.is_some());
                    let color = if showing || response.hovered() {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    };
                    if showing {
                        // As the item chosen in Settings, in the panel's own
                        // greys: a lighter tab with a bar the tab's full
                        // height on its left, square.
                        ui.painter().rect_filled(tab, 0, pal.bg_hover);
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                tab.left_top(),
                                egui::vec2(shell::SELECTED_BAR, tab.height()),
                            ),
                            0,
                            pal.text_secondary,
                        );
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(tab, 0, pal.bg_hover.gamma_multiply(0.6));
                    }
                    let galley =
                        ui.painter()
                            .layout_no_wrap(label.into(), theme::caption_font(), color);
                    let at = egui::pos2(
                        tab.center().x - galley.size().y / 2.0,
                        tab.center().y + galley.size().x / 2.0,
                    );
                    ui.painter().add(
                        egui::epaint::TextShape::new(at, galley, color)
                            .with_angle(-std::f32::consts::FRAC_PI_2),
                    );
                    // A line under each tab parts them.
                    ui.painter().hline(
                        tab.x_range(),
                        tab.bottom() - 0.5,
                        egui::Stroke::new(1.0, pal.border_subtle),
                    );
                    let response = response.on_hover_text(if pinned {
                        format!("{label}{hint}")
                    } else {
                        match self.prefs.session_list.open {
                            SideOpen::Delayed => {
                                format!("{label}: opens when the pointer rests here{hint}")
                            }
                            SideOpen::Hover => {
                                format!("{label}: opens while the pointer is here{hint}")
                            }
                            SideOpen::Click => format!("{label}: click to open{hint}"),
                        }
                    });
                    // Unpinned, the pointer opens the page: at once, after
                    // resting a moment, or not at all, as chosen. Once the
                    // panel is open, moving to the other tab switches at once.
                    let hovered = !pinned && response.hovered() && !pressed;
                    if hovered {
                        let since = match self.side_hover {
                            Some((p, since)) if p == page => since,
                            _ => now,
                        };
                        resting = Some((page, since));
                    }
                    let by_pointer = hovered
                        && (self.sessions_peek.is_some()
                            || match self.prefs.session_list.open {
                                SideOpen::Hover => true,
                                SideOpen::Delayed => {
                                    let rested = now - resting.map_or(now, |(_, s)| s);
                                    if rested < SIDE_OPEN_DELAY {
                                        ui.ctx().request_repaint_after(
                                            std::time::Duration::from_secs_f64(
                                                SIDE_OPEN_DELAY - rested,
                                            ),
                                        );
                                    }
                                    rested >= SIDE_OPEN_DELAY
                                }
                                SideOpen::Click => false,
                            });
                    let choose = response.clicked() || by_pointer;
                    if choose && self.prefs.session_list.page != page {
                        self.prefs.session_list.page = page;
                        self.save_prefs();
                    }
                    if !pinned && choose {
                        self.sessions_peek = Some(None);
                    }
                }
                self.side_hover = resting;
                rect
            });
        shown.inner
    }

    /// The side panel unpinned: its page over the terminal, beside the rail,
    /// while the pointer is on the rail or on it (or a menu of it is open),
    /// so the terminal keeps its size.
    fn side_peek(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, strip: egui::Rect) {
        let ctx = ui.ctx().clone();
        let pointer = ctx.pointer_latest_pos();
        let now = ctx.input(|i| i.time);
        if self.sessions_peek.is_none() {
            return;
        }
        // Opened by its shortcut: Escape closes it (its search takes the
        // keys, and lets go of them on Escape before anyone looks).
        if self.side_held && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close_side();
            return;
        }
        let width = self.sessions_width.max(SESSIONS_MIN_PEEK);
        let mut resized = None;
        let before = actions.len();
        let shown = egui::Area::new(egui::Id::unique("sessions-peek"))
            .order(egui::Order::Middle)
            .fixed_pos(strip.right_top())
            .show(&ctx, |ui| {
                // Solid: it lies over the terminal, whose text would show
                // through a see-through background.
                let list = theme::sidebar_solid(ui.style())
                    .shadow(ui.style().visuals.popup_shadow)
                    .show(ui, |ui| {
                        let size = egui::vec2(width, strip.height())
                            - theme::sidebar_solid(ui.style()).total_margin().sum();
                        ui.set_min_size(size);
                        ui.set_max_size(size);
                        self.side_page_ui(ui, actions, false);
                    });
                // Its right edge widens or narrows it, as the pinned list's.
                let rect = list.response.rect;
                let edge =
                    egui::Rect::from_x_y_ranges(rect.right() - 6.0..=rect.right(), rect.y_range());
                let handle = ui
                    .interact(
                        edge,
                        egui::Id::unique("sessions-peek-edge"),
                        egui::Sense::drag(),
                    )
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if handle.hovered() || handle.dragged() {
                    let stroke = if handle.dragged() {
                        ui.visuals().widgets.active.fg_stroke
                    } else {
                        ui.visuals().widgets.hovered.fg_stroke
                    };
                    ui.painter()
                        .vline(rect.right() - 0.5, rect.y_range(), stroke);
                }
                if handle.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    let most = (ctx.content_rect().width() * 0.6).max(SESSIONS_MIN_PEEK);
                    resized = Some((width + handle.drag_delta().x).clamp(SESSIONS_MIN_PEEK, most));
                }
            });
        if let Some(width) = resized {
            self.sessions_width = width;
        }
        self.keep_sessions_width(&ctx);
        if self.side_held {
            // Held open until a session or script is opened from it.
            let opened = actions[before..].iter().any(|a| {
                matches!(
                    a,
                    Action::Open(_) | Action::OpenHere(..) | Action::RunScriptFile(..)
                )
            });
            if opened {
                self.close_side();
                ctx.request_repaint();
            } else {
                self.sessions_peek = Some(None);
            }
            return;
        }
        // Kept open while the pointer is on the strip or the list, a menu
        // or a dialog of it is open, or something is being dragged; closed a
        // moment after the pointer leaves.
        let inside = pointer.is_some_and(|p| strip.contains(p) || shown.response.rect.contains(p));
        let busy = egui::Popup::is_any_open(&ctx) || ctx.dragged_id().is_some();
        let check_again = |after: f64| {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(after.max(0.02)));
        };
        if inside {
            self.sessions_peek = Some(None);
        } else if busy {
            // A menu (or a tooltip) may close without a frame: look again.
            self.sessions_peek = Some(None);
            check_again(PEEK_CLOSE_DELAY);
        } else {
            let left = self.sessions_peek.flatten().unwrap_or(now);
            if now - left >= PEEK_CLOSE_DELAY {
                // Drawn this frame: the next one goes without it.
                self.sessions_peek = None;
                ctx.request_repaint();
            } else {
                self.sessions_peek = Some(Some(left));
                check_again(PEEK_CLOSE_DELAY - (now - left));
            }
        }
    }

    /// Keeps the session list's width for the next start, once the mouse
    /// that resized it is let go.
    fn keep_sessions_width(&mut self, ctx: &egui::Context) {
        let width = self.sessions_width.round() as u32;
        if width != self.prefs.session_list.width && ctx.input(|i| i.pointer.any_released()) {
            self.prefs.session_list.width = width;
            self.save_prefs();
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let mut picked = None;
        let ctx = ui.ctx().clone();
        // Alt and a menu's letter opens it, as in other programs on Windows
        // and Linux; not over a dialog, and a shortcut of the user's on the
        // same keys (taken before the menus are drawn) comes first.
        let alt = ui.input(|i| {
            i.modifiers.alt && !i.modifiers.ctrl && !i.modifiers.shift && !i.modifiers.command
        });
        let mut by_key = None;
        if alt && !self.modal_open() {
            by_key = ui.input_mut(|i| {
                let n = menubar::MENUS.iter().position(|(title, _)| {
                    menubar::mnemonic(title).is_some_and(|k| i.consume_key(egui::Modifiers::ALT, k))
                })?;
                // Some systems type the letter too: it does not reach the
                // terminal.
                i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
                Some(n)
            });
        }
        let focus_first = egui::Id::unique("menu-focus-first");
        // A menu bar takes the whole row: given only the room its titles
        // need, Quick connect and the rest follow on the same row.
        let font = egui::TextStyle::Button.resolve(ui.style());
        let spacing = ui.spacing().item_spacing.x;
        let pad = MENU_PADDING.x * 2.0 + spacing;
        // Spacing between the titles, none after the last.
        let width: f32 = menubar::MENUS
            .iter()
            .map(|(title, _)| {
                ui.fonts_mut(|f| {
                    f.layout_no_wrap(title.to_string(), font.clone(), egui::Color32::PLACEHOLDER)
                        .size()
                        .x
                }) + pad
            })
            .sum::<f32>()
            - spacing;
        // No spacing after the bar (set before it: egui spaces after each
        // widget): Help's own padding stands it off the separator, as far
        // as the separator is from Quick connect's icon.
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut titles: Vec<egui::Id> = Vec::new();
        ui.allocate_ui_with_layout(
            egui::vec2(width, ui.spacing().interact_size.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                let style = |s: &mut egui::Style| {
                    egui::containers::menu::menu_style(s);
                    // Room around the words of titles and entries.
                    s.spacing.button_padding = MENU_PADDING;
                };
                egui::MenuBar::new()
                    .style(style)
                    .config(egui::containers::menu::MenuConfig::new().style(style))
                    .ui(ui, |ui| {
                        for (n, (title, entries)) in menubar::MENUS.iter().enumerate() {
                            let shown = crate::theme::menu_button(ui, *title, |ui| {
                                theme::menu(ui);
                                // Opened with the keyboard: its first entry
                                // has the keys.
                                let mut first =
                                    ctx.data(|d| d.get_temp::<usize>(focus_first)) == Some(n);
                                if first {
                                    ctx.data_mut(|d| d.remove_temp::<usize>(focus_first));
                                }
                                self.menu_entries(ui, entries, &mut picked, &mut first);
                            });
                            // While Alt is held, a line under the title's
                            // first letter, as wide as the letter; the text
                            // stays whole, so its spacing does not change.
                            if alt {
                                menu_letter_line(ui, &shown.response, title, &font);
                            }
                            let popup = egui::Popup::default_response_id(&shown.response);
                            titles.push(popup);
                            if by_key == Some(n) {
                                egui::Popup::open_id(&ctx, popup);
                                ctx.data_mut(|d| d.insert_temp(focus_first, n));
                                ctx.request_repaint();
                            }
                        }
                    });
            },
        );
        ui.spacing_mut().item_spacing.x = spacing;
        // Left and Right go to the menu beside the open one.
        let open = titles
            .iter()
            .position(|&id| egui::Popup::is_id_open(&ctx, id));
        if let Some(open) = open {
            let step = ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                    Some(1)
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                    Some(titles.len() - 1)
                } else {
                    None
                }
            });
            if let Some(step) = step {
                let next = (open + step) % titles.len();
                egui::Popup::open_id(&ctx, titles[next]);
                ctx.data_mut(|d| d.insert_temp(focus_first, next));
                ctx.request_repaint();
            }
        }
        if let Some(id) = picked {
            self.menu_pick(&ui.ctx().clone(), id, actions);
        }
    }

    /// A menu's entries; `focus_first` gives the keyboard to the first one
    /// that can be used (a menu opened with Alt and its letter).
    fn menu_entries(
        &self,
        ui: &mut egui::Ui,
        entries: &'static [menubar::Entry],
        picked: &mut Option<&'static str>,
        focus_first: &mut bool,
    ) {
        // A menu with ticks keeps their room on every entry, so the words
        // line up.
        let ticks = entries
            .iter()
            .any(|e| matches!(e, menubar::Entry::Check(..)));
        for entry in entries {
            match entry {
                menubar::Entry::Separator => {
                    ui.separator();
                }
                menubar::Entry::Item(id, label) | menubar::Entry::Check(id, label) => {
                    let keys = self.shortcuts.label_for(id).unwrap_or_default();
                    let text = self.menu_label(id, label);
                    let ticked =
                        matches!(entry, menubar::Entry::Check(..)) && self.menu_checked(id);
                    let enabled = self.menu_enabled(id);
                    let response = if ticks {
                        let mark = egui::IdSalt::new("menu-tick");
                        let shown = ui
                            .add_enabled_ui(enabled, |ui| {
                                egui::Button::new((
                                    egui::Atom::custom(mark, egui::vec2(12.0, 12.0)),
                                    text,
                                ))
                                .shortcut_text(keys)
                                .atom_ui(ui)
                            })
                            .inner;
                        if ticked && let Some(rect) = shown.rect(mark) {
                            let color = ui.style().interact(&shown.response).text_color();
                            icons::draw(ui.painter(), icons::Icon::Check, rect, color);
                        }
                        shown.response
                    } else {
                        let button = egui::Button::new(text).shortcut_text(keys);
                        ui.add_enabled(enabled, button)
                    };
                    if enabled && std::mem::take(focus_first) {
                        response.request_focus();
                    }
                    let clicked = response.clicked();
                    if clicked {
                        *picked = Some(id);
                        ui.close();
                    }
                }
                menubar::Entry::Sub(title, inner) => {
                    let shown = crate::theme::menu_button(ui, *title, |ui| {
                        theme::compact_menu(ui);
                        self.menu_entries(ui, inner, picked, &mut false);
                    });
                    if std::mem::take(focus_first) {
                        shown.response.request_focus();
                    }
                }
            }
        }
    }

    /// Keeps the order tabs were used in (for Ctrl+Tab to the last one) and
    /// numbers a second tab of the same session.
    fn tab_bookkeeping(&mut self, ctx: &egui::Context) {
        // A walk back with Ctrl+Tab ends when the keys are let go; the tab
        // it stopped on is then the newest.
        if self.tab_walk.is_some() && ctx.input(|i| i.modifiers.is_none()) {
            self.tab_walk = None;
        }
        if self.tab_walk.is_none()
            && let Some(id) = self.tabs.get(self.active_tab).map(|t| t.id)
            && self.recent_tabs.first() != Some(&id)
        {
            self.recent_tabs.retain(|&r| r != id);
            self.recent_tabs.insert(0, id);
        }
        let live: std::collections::HashSet<u64> = self.tabs.iter().map(|t| t.id).collect();
        self.recent_tabs.retain(|r| live.contains(r));

        let keys: Vec<_> = self.tabs.iter().map(Tab::session_key).collect();
        let now: Vec<_> = self.tabs.iter().map(|t| t.copy).collect();
        let numbers = copy_numbers(&keys, &now, self.prefs.tabs.number_duplicates);
        for (tab, copy) in self.tabs.iter_mut().zip(numbers) {
            tab.copy = copy;
        }
    }

    fn window_tabs(&self) -> Vec<usize> {
        (0..self.tabs.len())
            .filter(|&i| self.tabs[i].window == self.cur_window)
            .collect()
    }

    fn apply_inner(&mut self, action: Action, ctx: &egui::Context) {
        let ctx2 = ctx.clone();
        let waker: Waker = Arc::new(move || ctx2.request_repaint());
        let env = self.env();
        // A button's Only when: the end of the line at the cursor must
        // match, or
        // nothing is typed (and the vault is not asked for).
        if let Action::Macro(press) = &action {
            let line = self.tab().pane().term.screen().text_before_cursor();
            match buttonbar::guard_allows(&press.only_when, &line) {
                Ok(true) => {}
                Ok(false) => {
                    self.notice = Some(format!(
                        "Nothing sent: the prompt at the cursor does not end with {}",
                        press.only_when
                    ));
                    return;
                }
                Err(e) => {
                    self.notice = Some(format!("Nothing sent: {e}."));
                    return;
                }
            }
        }
        if let Some(why) = self.needs_unlock(&action, &env) {
            self.vault.ask_unlock(why);
            self.after_unlock = Some(action);
            return;
        }
        match action {
            Action::OpenHere(t, p, session) => {
                let here = self
                    .tabs
                    .get(t)
                    .and_then(|tab| tab.panes.get(p))
                    .is_some_and(|pane| pane.is_launcher());
                if !here {
                    // The tabs changed meanwhile (the vault was asked first).
                    return self.apply(Action::Open(session), ctx);
                }
                let pane = self.pane_for(&session, &env, waker);
                let old = std::mem::replace(&mut self.tabs[t].panes[p], pane);
                drop(old);
                self.active_tab = t;
                self.tabs[t].active = p;
            }
            Action::Open(session) => {
                // A tab of this session left disconnected takes it again
                // (Settings › Tabs).
                let key = (session.name.clone(), session.path.clone());
                let reuse = self.prefs.tabs.reuse_disconnected.then(|| {
                    self.window_tabs().into_iter().find(|&t| {
                        let tab = &self.tabs[t];
                        tab.panes.len() == 1
                            && tab.pane().transport.is_closed()
                            && tab.pane().retry().is_none()
                            && tab.session_key().as_ref() == Some(&key)
                    })
                });
                if let Some(Some(t)) = reuse {
                    let pane = self.pane_for(&session, &env, waker);
                    self.tabs[t].panes[0] = pane;
                    self.tabs[t].active = 0;
                    self.active_tab = t;
                    return;
                }
                let pane = self.pane_for(&session, &env, waker);
                // The first PrzmTerm shell is just a starting point: replace it.
                let tab = self.tab_mut();
                if tab.panes.len() == 1 && tab.pane().origin.is_none() {
                    *tab = Tab::new(pane);
                } else {
                    self.tabs.push(Tab::new(pane));
                    self.active_tab = self.tabs.len() - 1;
                }
            }
            Action::NewTab => {
                let pane = self.tab().pane().clone_session(&env, waker);
                self.tabs.push(Tab::new(pane));
                self.active_tab = self.tabs.len() - 1;
            }
            Action::CloseTab(index) => {
                tracing::debug!("tab {index} closed");
                let mut tab = self.tabs.remove(index);
                for pane in &mut tab.panes {
                    let _ = pane.transport.close();
                }
                if self.tabs.is_empty() {
                    self.tabs.push(Tab::new(Pane::launcher()));
                }
                // The tab before it in the same window, as browsers do.
                if self.active_tab >= index && self.active_tab > 0 {
                    self.active_tab -= 1;
                }
                self.active_tab = self.active_tab.min(self.tabs.len() - 1);
            }
            Action::SelectTab(index) => {
                self.active_tab = index;
                self.broadcast = false;
            }
            Action::RecentTab(back) => {
                // This window's tabs by when they were used, newest first.
                let mine = self.window_tabs();
                let mut order: Vec<usize> = self
                    .recent_tabs
                    .iter()
                    .filter_map(|id| self.tabs.iter().position(|t| t.id == *id))
                    .filter(|i| mine.contains(i))
                    .collect();
                let rest: Vec<usize> = mine
                    .iter()
                    .copied()
                    .filter(|i| !order.contains(i))
                    .collect();
                order.extend(rest);
                if order.len() > 1 {
                    let at = self.tab_walk.unwrap_or(0);
                    let to = if back {
                        (at + 1) % order.len()
                    } else {
                        (at + order.len() - 1) % order.len()
                    };
                    self.tab_walk = Some(to);
                    self.active_tab = order[to];
                    self.broadcast = false;
                }
            }
            Action::Split(layout) => {
                let others: Vec<(usize, usize, bool)> = self
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|&(t, _)| t != self.active_tab)
                    .flat_map(|(t, tab)| {
                        tab.panes
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| p.origin.is_some())
                            .map(move |(p, _)| (t, p, false))
                    })
                    .collect();
                // With no other session, the shell is the only choice.
                let shell = others.is_empty();
                self.split_dialog = Some(SplitDialog {
                    layout,
                    shell,
                    others,
                });
            }
            Action::SplitWith {
                layout,
                others,
                shell,
            } => {
                self.active_tab = merge_panes(&mut self.tabs, self.active_tab, &others);
                let tab = self.tab_mut();
                tab.layout = layout;
                if shell {
                    tab.panes.push(Pane::launcher());
                    tab.active = tab.panes.len() - 1;
                }
            }
            Action::NewShellTab => {
                self.tabs.push(Tab::new(Pane::launcher()));
                self.active_tab = self.tabs.len() - 1;
            }
            Action::Arrange(layout) => self.tab_mut().layout = layout,
            Action::SeparatePane => {
                let active = self.tab().active;
                self.active_tab = separate_panes(&mut self.tabs, self.active_tab, Some(active));
                self.broadcast = false;
            }
            Action::SeparateAll(t) => {
                self.active_tab = separate_panes(&mut self.tabs, t, None);
                self.broadcast = false;
            }
            Action::ClosePane => {
                let tab = self.tab_mut();
                if tab.panes.len() == 1 {
                    let index = self.active_tab;
                    self.apply(Action::CloseTab(index), ctx);
                    return;
                }
                let mut pane = tab.panes.remove(tab.active);
                let _ = pane.transport.close();
                tab.active = tab.active.min(tab.panes.len() - 1);
            }
            Action::FocusPane(index) => self.tab_mut().active = index,
            Action::SwapPanes(a, b) => {
                let tab = self.tab_mut();
                if a != b && a < tab.panes.len() && b < tab.panes.len() {
                    tab.panes.swap(a, b);
                    // The keyboard stays with the pane that moved.
                    tab.active = b;
                }
            }
            Action::ToggleSessions => self.toggle_side(Some(SidePage::Sessions)),
            Action::ToggleScripts => self.toggle_side(Some(SidePage::Scripts)),
            Action::OpenSide(page) => {
                // The keys go to its search, not back to the terminal.
                self.open_side(page);
                return;
            }
            Action::TogglePin => self.toggle_side(None),
            Action::Zoom(points) => self.tab_mut().pane_mut().view.zoom(points),
            Action::ZoomReset => self.tab_mut().pane_mut().view.reset_zoom(),
            Action::Find(text) => self.tab_mut().find.open_with(&text),
            Action::Highlight(p, text) => {
                let tab = self.tab_mut();
                let id = tab.id;
                if let Some(pane) = tab.panes.get_mut(p) {
                    let highlights = &mut pane.view.marks.highlights;
                    // Something to type in when there is nothing yet.
                    let add = !text.is_empty() || highlights.rules().is_empty();
                    if add {
                        let color = highlights.next_color();
                        highlights.add(marks::Rule::new(&text, false, false, color));
                    }
                    self.highlights_dialog = Some(highlights::HighlightsDialog::new(
                        id,
                        p,
                        add && text.is_empty(),
                    ));
                }
            }
            Action::HighlightSearch(panes) => {
                let tab = self.tab_mut();
                let id = tab.id;
                let (text, regex, case) =
                    (tab.find.text.clone(), tab.find.regex, tab.find.match_case);
                for &p in &panes {
                    if let Some(pane) = tab.panes.get_mut(p) {
                        let highlights = &mut pane.view.marks.highlights;
                        if !highlights
                            .rules()
                            .iter()
                            .any(|r| r.text == text && r.regex == regex)
                        {
                            let color = highlights.next_color();
                            highlights.add(marks::Rule::new(&text, regex, case, color));
                        }
                    }
                }
                let show = if panes.contains(&tab.active) {
                    tab.active
                } else {
                    panes.first().copied().unwrap_or(tab.active)
                };
                self.highlights_dialog = Some(highlights::HighlightsDialog::new(id, show, false));
            }
            Action::NewGroup(tabs) => {
                // Made once it is named; Cancel leaves the tabs as they are.
                self.group_rename = Some(GroupName {
                    group: None,
                    tabs: tabs
                        .iter()
                        .filter_map(|&t| self.tabs.get(t).map(|tab| tab.id))
                        .collect(),
                    name: self.free_group_name(),
                });
            }
            Action::MoveTab(from, to) => {
                if from < self.tabs.len() {
                    let active = self.tabs.get(self.active_tab).map(|t| t.id);
                    let mut tab = self.tabs.remove(from);
                    let to = if to > from { to - 1 } else { to }.min(self.tabs.len());
                    // Dropped among a group's tabs it joins the group; next
                    // to its own it stays; elsewhere it leaves it.
                    let before = to.checked_sub(1).and_then(|i| self.tabs.get(i)?.group);
                    let after = self.tabs.get(to).and_then(|t| t.group);
                    tab.group = if before.is_some() && before == after {
                        before
                    } else if tab.group.is_some() && (before == tab.group || after == tab.group) {
                        tab.group
                    } else {
                        None
                    };
                    self.tabs.insert(to, tab);
                    if let Some(i) = active.and_then(|id| self.tabs.iter().position(|t| t.id == id))
                    {
                        self.active_tab = i;
                    }
                    self.settle_tabs();
                }
            }
            Action::SetGroup(t, group) => {
                if let Some(tab) = self.tabs.get_mut(t) {
                    tab.group = group;
                }
            }
            Action::RenameGroup(g) => {
                if let Some(group) = self.groups.iter().find(|x| x.id == g) {
                    self.group_rename = Some(GroupName {
                        group: Some(g),
                        tabs: Vec::new(),
                        name: group.name.clone(),
                    });
                }
            }
            Action::SendToGroup(g) => self.group_send = Some((g, String::new(), true)),
            Action::CloseGroup(g) => {
                let tabs = (0..self.tabs.len())
                    .filter(|&t| self.tabs[t].group == Some(g))
                    .collect();
                self.apply_inner(Action::RequestClose(tabs), ctx);
            }
            Action::Ungroup(g) => {
                for tab in &mut self.tabs {
                    if tab.group == Some(g) {
                        tab.group = None;
                    }
                }
            }
            Action::NewWindow(t, copy) => {
                let id = self.next_window;
                self.next_window += 1;
                let tab_id = if copy {
                    let source = &self.tabs[t];
                    let pane = if source.pane().origin.is_some() {
                        source.pane().clone_session(&env, waker)
                    } else {
                        Pane::launcher()
                    };
                    let mut tab = Tab::new(pane);
                    tab.window = id;
                    let tab_id = tab.id;
                    self.tabs.push(tab);
                    tab_id
                } else {
                    let tab = &mut self.tabs[t];
                    tab.window = id;
                    // A group stays in one window.
                    tab.group = None;
                    tab.id
                };
                self.windows.push(Win { id, active: tab_id });
            }
            Action::ToMainWindow(t) => {
                if let Some(tab) = self.tabs.get_mut(t) {
                    tab.window = 0;
                    tab.group = None;
                }
            }
            Action::LockTab(t) => {
                if let Some(tab) = self.tabs.get(t) {
                    self.lock_dialog = Some((tab.id, String::new(), String::new()));
                }
            }
            Action::RequestClose(mut tabs) => {
                tabs.sort_unstable();
                tabs.dedup();
                let connected: usize = tabs.iter().map(|&t| self.tabs[t].connected()).sum();
                let moving: usize = tabs
                    .iter()
                    .flat_map(|&t| &self.tabs[t].panes)
                    .map(|p| self.transfers_on(p.id))
                    .sum();
                // Transfers running ask whatever the setting: closing stops
                // them.
                if (connected > 0 && self.prefs.tabs.confirm_close) || moving > 0 {
                    self.confirm_close = Some(CloseRequest::Tabs(tabs));
                } else {
                    // Highest first, so the indices stay right.
                    for t in tabs.into_iter().rev() {
                        self.apply(Action::CloseTab(t), ctx);
                    }
                }
            }
            Action::RequestClosePane => {
                let pane = self.tab().pane();
                let moving = self.transfers_on(pane.id);
                if (pane.origin.is_some()
                    && !pane.transport.is_closed()
                    && self.prefs.tabs.confirm_close)
                    || moving > 0
                {
                    self.confirm_close = Some(CloseRequest::Pane);
                } else {
                    self.apply(Action::ClosePane, ctx);
                }
            }
            Action::RenameTab(t) => {
                let name = self.tabs[t].title();
                self.tab_rename = Some((t, self.tabs[t].name.clone().unwrap_or(name)));
            }
            Action::ReconnectTab(t) => {
                for pane in &mut self.tabs[t].panes {
                    if pane.transport.is_closed() {
                        let ctx2 = ctx.clone();
                        pane.reconnect(&env, Arc::new(move || ctx2.request_repaint()));
                    }
                }
            }
            Action::DisconnectTab(t) => {
                // Transfers running on it: asked first, they would stop.
                let moving: usize = self.tabs[t]
                    .panes
                    .iter()
                    .map(|p| self.transfers_on(p.id))
                    .sum();
                if moving > 0 {
                    self.confirm_close = Some(CloseRequest::Disconnect(t));
                } else {
                    self.disconnect_tab(t);
                }
            }
            Action::CloneTab(t) => {
                let pane = self.tabs[t].pane().clone_session(&env, waker);
                self.tabs.insert(t + 1, Tab::new(pane));
                self.active_tab = t + 1;
            }
            Action::SessionOptions(t) => {
                if let Some(session) = self.tabs[t].pane().origin.clone() {
                    self.editor = Some(if session.path.as_os_str().is_empty() {
                        Editor::save_quick(&session)
                    } else {
                        Editor::edit(&session)
                    });
                }
            }
            Action::FontTab(t) => {
                if let Some(tab) = self.tabs.get(t) {
                    self.font_dialog = Some(FontDialog {
                        tab: t,
                        before: tab.panes.iter().map(|p| p.view.look()).collect(),
                    });
                }
            }
            Action::ToggleBroadcast => {
                if self.broadcast {
                    self.broadcast = false;
                } else {
                    self.confirm_broadcast = true;
                }
            }
            Action::ToggleButtons => self.buttons.visible = !self.buttons.visible,
            Action::ToggleKeywords(t) => {
                let tab = &mut self.tabs[t];
                let off = !tab.panes.iter().any(|p| p.view.keywords_off);
                for pane in &mut tab.panes {
                    pane.view.keywords_off = off;
                }
            }
            Action::Macro(press) if press.script.is_some() => {
                let name = press.script.unwrap_or_default();
                let path = przmterm_session::script_path(self.config_dir.as_deref(), &name);
                let credentials = self.vault.credentials();
                self.tab_mut().pane_mut().run_script(
                    &path,
                    credentials.as_deref().map(Vec::as_slice),
                    waker,
                );
            }
            Action::RunScript(t) => {
                let mut picker = rfd::FileDialog::new()
                    .set_title("Run a script")
                    .add_filter("Rhai script", &[przmterm_script::EXTENSION]);
                if let Some(dir) = &self.config_dir {
                    let scripts = dir.join(przmterm_session::SCRIPTS_DIR);
                    let _ = std::fs::create_dir_all(&scripts);
                    picker = picker.set_directory(scripts);
                }
                if let Some(path) = picker.pick_file() {
                    let credentials = self.vault.credentials();
                    self.tabs[t].pane_mut().run_script(
                        &path,
                        credentials.as_deref().map(Vec::as_slice),
                        waker,
                    );
                }
            }
            Action::RunScriptFile(t, path) => {
                if let Some(tab) = self.tabs.get_mut(t) {
                    let credentials = self.vault.credentials();
                    tab.pane_mut().run_script(
                        &path,
                        credentials.as_deref().map(Vec::as_slice),
                        waker,
                    );
                }
            }
            Action::StopScript(t) => self.tabs[t].pane_mut().stop_script(),
            Action::OpenSftp(t) => {
                let pane = self.tabs[t].pane();
                let pane_id = pane.id;
                let name = pane
                    .origin
                    .as_ref()
                    .map_or_else(|| pane.title(), |s| s.name.clone());
                match pane.transport.sftp(waker) {
                    Some(client) => {
                        self.sftp_next += 1;
                        self.sftp_windows.push(
                            sftp::SftpBrowser::new(name, self.sftp_next, client, "SFTP")
                                .for_pane(pane_id),
                        );
                    }
                    None => {
                        self.notice =
                            Some("SFTP needs a connected SSH session (log in first).".into())
                    }
                }
            }
            Action::OpenScp(t) => {
                let pane = self.tabs[t].pane();
                let pane_id = pane.id;
                let name = pane
                    .origin
                    .as_ref()
                    .map_or_else(|| pane.title(), |s| s.name.clone());
                let shell = pane.origin.as_ref().and_then(|s| s.scp_shell.clone());
                match pane.transport.scp_browser(shell.clone(), waker) {
                    Some(client) => {
                        self.sftp_next += 1;
                        self.sftp_windows.push(
                            sftp::SftpBrowser::new(name, self.sftp_next, client, "SCP")
                                .with_shell(shell)
                                .for_pane(pane_id),
                        );
                    }
                    None => {
                        self.notice =
                            Some("SCP needs a connected SSH session (log in first).".into())
                    }
                }
            }
            Action::BrowseFor(session, scp) => {
                self.sftp_pending = Some((session.path.clone(), std::time::Instant::now(), scp));
                // Already connected: the browser right away; otherwise connect first.
                let live = self.tabs.iter().any(|t| {
                    t.panes.iter().any(|p| {
                        !p.transport.is_closed()
                            && p.origin.as_ref().is_some_and(|o| o.path == session.path)
                    })
                });
                if !live {
                    self.apply(Action::Open(session), ctx);
                }
            }
            Action::TransferDialog(t, sending) => {
                let pane = self.tabs[t].pane();
                if pane.transport.is_closed() {
                    self.notice = Some("The session is closed.".into());
                } else {
                    // Unix hosts get the lrzsz command typed for them.
                    let unix = matches!(
                        pane.transport.protocol(),
                        przmterm_core::Protocol::Ssh | przmterm_core::Protocol::Telnet
                    );
                    // SCP runs on a channel of the same SSH connection.
                    let ssh = pane.transport.protocol() == przmterm_core::Protocol::Ssh;
                    let shell = pane.origin.as_ref().and_then(|s| s.scp_shell.clone());
                    self.transfer_dialog =
                        Some(transfer::TransferDialog::new(t, sending, unix, ssh, shell));
                }
            }
            Action::CancelTransfer(t) => self.tabs[t].pane_mut().cancel_transfer(),
            Action::Quit => {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
            Action::ScriptGuide => {
                self.script_guide
                    .get_or_insert_with(scriptguide::ScriptGuide::new);
            }
            Action::Macro(press) => {
                // `{vault:…}` pieces take the vault's values (it was opened
                // first if it had to be).
                let chunks = if przmterm_session::buttons::vault_entries(&press.chunks).is_empty() {
                    Ok(press.chunks.clone())
                } else {
                    match self.vault.credentials() {
                        Some(entries) => {
                            przmterm_session::buttons::resolve_vault(&press.chunks, &entries)
                        }
                        None => Err("there is no password vault to type from".into()),
                    }
                };
                let pane = self.tab_mut().pane_mut();
                match chunks {
                    Err(e) => self.notice = Some(format!("Nothing sent: {e}.")),
                    Ok(_) if pane.transport.is_closed() => {
                        self.notice = Some("The session is closed.".into());
                    }
                    Ok(chunks) => pane.enqueue(&chunks),
                }
                self.run_queues(ctx);
            }
            Action::Copy => {
                let pane = self.tab().pane();
                if !pane.view.copy_selection(ctx, &pane.term) {
                    self.notice = Some("Nothing selected to copy.".into());
                }
            }
            Action::Paste => {
                let pause = self.paste_pause();
                let pane = self.tab_mut().pane_mut();
                let bytes = pane.view.paste_clipboard(&pane.term);
                if !bytes.is_empty() && !pane.transport.is_closed() {
                    pane.send_typed(&bytes, pause);
                }
            }
            Action::SelectAll => {
                let pane = self.tab_mut().pane_mut();
                pane.view.select_all(&pane.term);
            }
            Action::SendBreak => {
                let pane = self.tab_mut().pane_mut();
                if pane.view.offer_break && !pane.transport.is_closed() {
                    match pane.transport.send_break() {
                        Ok(()) => self.notice = Some("BREAK sent.".into()),
                        Err(e) => self.notice = Some(format!("Could not send BREAK: {e}")),
                    }
                }
            }
            Action::Clear(t, p, what) => {
                if let Some(pane) = self.tabs.get_mut(t).and_then(|tab| tab.panes.get_mut(p)) {
                    let done = match what {
                        view::Clear::Scrollback => {
                            pane.term.clear_scrollback();
                            true
                        }
                        view::Clear::Screen => pane.term.clear_screen(),
                        view::Clear::All => {
                            let screen = pane.term.clear_screen();
                            pane.term.clear_scrollback();
                            screen
                        }
                    };
                    if done || what == view::Clear::All {
                        pane.view.after_clear();
                        tracing::info!("{}: {}", pane.title(), what.label().to_lowercase());
                    }
                    if !done {
                        self.notice = Some(
                            "A full-screen program is drawing: the screen was left as it is."
                                .into(),
                        );
                    }
                }
            }
            Action::ResetTerminal(t, only) => {
                if let Some(tab) = self.tabs.get_mut(t) {
                    for (i, pane) in tab.panes.iter_mut().enumerate() {
                        if only.is_none_or(|p| p == i) {
                            pane.term.reset();
                            pane.view.after_reset();
                            tracing::info!("{}: terminal reset", pane.title());
                        }
                    }
                    self.notice = Some("Terminal reset.".into());
                }
            }
            Action::ToggleLog => {
                let pane = self.tab_mut().pane_mut();
                if pane.log.is_some() {
                    pane.stop_log();
                } else {
                    pane.start_log(&env);
                }
            }
            Action::LogTo | Action::SaveHistory => {
                let log = matches!(action, Action::LogTo);
                let pane = self.tab().pane();
                let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M");
                let name = format!(
                    "{}-{stamp}.{}",
                    file_safe(&pane_name(pane)),
                    if log { "log" } else { "txt" }
                );
                // Next to the last log, else in the logs folder.
                let dir = pane
                    .log_path
                    .as_ref()
                    .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
                    .or_else(|| {
                        self.config_dir
                            .as_ref()
                            .map(|d| d.join(przmterm_session::LOGS_DIR))
                    })
                    .filter(|d| d.is_dir());
                let mut dialog = rfd::FileDialog::new()
                    .set_title(if log {
                        "Log this session to"
                    } else {
                        "Save the history as"
                    })
                    .set_file_name(name);
                if let Some(dir) = dir {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.save_file() {
                    let shown = path.display().to_string();
                    let pane = self.tab_mut().pane_mut();
                    self.notice = Some(if log {
                        pane.log_to(path, &env);
                        if pane.log.is_some() {
                            format!("Logging this session to {shown} until it closes.")
                        } else {
                            format!("Could not log to {shown}.")
                        }
                    } else {
                        match std::fs::write(&path, pane.history_text()) {
                            Ok(()) => format!("History saved to {shown}."),
                            Err(e) => format!("Could not save the history: {e}"),
                        }
                    });
                }
            }
            Action::OpenLog | Action::RevealLog => {
                let open = matches!(action, Action::OpenLog);
                if let Some(path) = self.tab().pane().log_path.clone() {
                    let done = if open {
                        desktop::open_text(&path)
                    } else {
                        desktop::reveal(&path)
                    };
                    if let Err(e) = done {
                        self.notice = Some(format!("Could not open the log: {e}"));
                    }
                }
            }
            Action::LogSettings => {
                if let Some(session) = self.tab().pane().origin.clone()
                    && session.path.is_file()
                {
                    self.editor = Some(Editor::edit_log(&session));
                }
            }
            Action::Reconnect => self.tab_mut().pane_mut().reconnect(&env, waker),
        }
        let tab = self.tab_mut();
        tab.pane_mut().view.focus();
    }

    /// Sends macro text that is due, and wakes up for the next piece.
    /// Carries out what running scripts ask; their questions wait in line
    /// for the prompt dialog.
    fn run_scripts(&mut self) {
        for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            for event in pane.poll_script() {
                match event {
                    pane::ScriptEvent::Prompt {
                        script,
                        question,
                        secret,
                        reply,
                    } => self.script_prompts.push_back(ScriptPrompt {
                        script,
                        question,
                        secret,
                        reply,
                        answer: String::new(),
                        focused: false,
                    }),
                    pane::ScriptEvent::Ended(message) => self.notice = Some(message),
                }
            }
        }
    }

    /// Opens the file browser asked for from the session list once its
    /// session is logged in.
    fn run_sftp_pending(&mut self, ctx: &egui::Context) {
        let Some((path, since, scp)) = self.sftp_pending.clone() else {
            return;
        };
        if since.elapsed() > std::time::Duration::from_secs(120) {
            self.sftp_pending = None;
            return;
        }
        let found = self.tabs.iter().enumerate().find_map(|(t, tab)| {
            tab.panes.iter().find_map(|p| {
                (!p.transport.is_closed() && p.origin.as_ref().is_some_and(|o| o.path == path))
                    .then_some(t)
            })
        });
        let Some(t) = found else {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
            return;
        };
        let ctx2 = ctx.clone();
        let waker: Waker = Arc::new(move || ctx2.request_repaint());
        let pane = self.tabs[t]
            .panes
            .iter()
            .find(|p| !p.transport.is_closed() && p.origin.as_ref().is_some_and(|o| o.path == path))
            .expect("found above");
        let shell = pane
            .origin
            .as_ref()
            .and_then(|o| o.scp_shell.clone())
            .filter(|_| scp);
        let client = if scp {
            pane.transport.scp_browser(shell.clone(), waker)
        } else {
            pane.transport.sftp(waker)
        };
        if let Some(client) = client {
            let name = pane
                .origin
                .as_ref()
                .map(|o| o.name.clone())
                .unwrap_or_default();
            self.sftp_next += 1;
            let protocol = if scp { "SCP" } else { "SFTP" };
            self.sftp_windows.push(
                sftp::SftpBrowser::new(name, self.sftp_next, client, protocol).with_shell(shell),
            );
            self.sftp_pending = None;
        } else {
            // Not logged in yet.
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }

    /// Transfers' messages, and `rz` on the other side asking for files.
    fn run_transfers(&mut self, ctx: &egui::Context) {
        let mut running = false;
        for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            running |= pane.transfer().is_some();
            for event in pane.take_transfer_events() {
                match event {
                    pane::TransferEvent::Ended(message) => self.notice = Some(message),
                    pane::TransferEvent::DownloadWanted => {
                        use przmterm_session::preferences::ZmodemReceive;
                        let dir = match self.prefs.zmodem_receive {
                            ZmodemReceive::Downloads => Some(crate::transfer::downloads()),
                            ZmodemReceive::Refuse => None,
                            ZmodemReceive::Ask => rfd::FileDialog::new()
                                .set_title("Zmodem: the other side sends files. Save them in…")
                                .set_directory(crate::transfer::downloads())
                                .pick_folder(),
                        };
                        match dir {
                            Some(dir) => pane.accept_download(dir),
                            None => pane.refuse_download(),
                        }
                    }
                    pane::TransferEvent::UploadWanted => {
                        let files = rfd::FileDialog::new()
                            .set_title("Zmodem: files to send")
                            .pick_files();
                        match files {
                            Some(files) => pane.start_send(
                                przmterm_transport::modem::Kind::Zmodem,
                                files,
                                None,
                            ),
                            // Tell rz there is nothing.
                            None => pane.refuse_upload(),
                        }
                    }
                }
            }
        }
        // Xmodem and Ymodem wait for an answer after each block: run every
        // frame while a transfer is on.
        if running {
            ctx.request_repaint();
        }
    }

    fn run_queues(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        let next = self
            .tabs
            .iter_mut()
            .flat_map(|t| &mut t.panes)
            .flat_map(|p| {
                let next = [p.anti_idle(now), p.login_command(now), p.run_queue(now)];
                // Every pane's, shown or not: its tab shows it too.
                p.view.pasting = p.paste_progress(now);
                next
            })
            .flatten()
            .min();
        if let Some(at) = next {
            ctx.request_repaint_after(at.saturating_duration_since(now));
        }
    }

    /// Reconnects the panes whose automatic reconnect is due, and wakes up
    /// in time for the next one.
    fn run_retries(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        let env = self.env();
        let mut next: Option<std::time::Instant> = None;
        for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            let Some(retry) = pane.retry() else { continue };
            if retry.at <= now {
                let ctx2 = ctx.clone();
                pane.reconnect(&env, Arc::new(move || ctx2.request_repaint()));
                ctx.request_repaint();
            } else {
                next = Some(next.map_or(retry.at, |n| n.min(retry.at)));
            }
        }
        if let Some(at) = next {
            ctx.request_repaint_after(at - now);
        }
    }

    /// Window-level shortcuts (the keymap), taken before the terminal sees
    /// the keys.
    /// What the keyboard command `id` (see `keymap::COMMANDS`) does now,
    /// for its shortcut and the menus.
    fn command_action(&self, id: &str) -> Option<Action> {
        let t = self.active_tab;
        // Next and previous go round the tabs of this window.
        let mine = self.window_tabs();
        let at = mine.iter().position(|&i| i == t).unwrap_or(0);
        let step = |by: usize| mine[(at + by) % mine.len()];
        let n = mine.len().max(1);
        Some(match id {
            "new_tab" => Action::NewTab,
            "new_shell_tab" => Action::NewShellTab,
            "close_pane" => Action::RequestClosePane,
            "close_tab" => Action::RequestClose(vec![t]),
            "next_tab" if self.prefs.tabs.recent_first => Action::RecentTab(true),
            "previous_tab" if self.prefs.tabs.recent_first => Action::RecentTab(false),
            "next_tab" => Action::SelectTab(step(1)),
            "previous_tab" => Action::SelectTab(step(n - 1)),
            "split_grid" => Action::Split(Layout::Grid),
            "split_columns" => Action::Split(Layout::Columns),
            "split_rows" => Action::Split(Layout::Rows),
            "separate_panes" => Action::SeparateAll(t),
            "clone_session" => Action::CloneTab(t),
            "reconnect" => Action::ReconnectTab(t),
            "disconnect" => Action::DisconnectTab(t),
            "send_break" => Action::SendBreak,
            "reset_terminal" => Action::ResetTerminal(t, Some(self.tabs[t].active)),
            "clear_scrollback" => Action::Clear(t, self.tabs[t].active, view::Clear::Scrollback),
            "clear_screen" => Action::Clear(t, self.tabs[t].active, view::Clear::Screen),
            "clear_all" => Action::Clear(t, self.tabs[t].active, view::Clear::All),
            "toggle_sessions" => Action::ToggleSessions,
            "toggle_scripts" => Action::ToggleScripts,
            // Only while the page is on the panel (View).
            "open_sessions" if self.prefs.session_list.sessions_tab => {
                Action::OpenSide(SidePage::Sessions)
            }
            "open_scripts" if self.prefs.session_list.scripts_tab => {
                Action::OpenSide(SidePage::Scripts)
            }
            "open_sessions" | "open_scripts" => return None,
            "zoom_in" => Action::Zoom(1.0),
            "zoom_out" => Action::Zoom(-1.0),
            "zoom_reset" => Action::ZoomReset,
            "find" => Action::Find(String::new()),
            "highlights" => Action::Highlight(self.tabs[t].active, String::new()),
            "toggle_buttons" => Action::ToggleButtons,
            "toggle_keywords" => Action::ToggleKeywords(t),
            "toggle_log" => Action::ToggleLog,
            "run_script" => Action::RunScript(t),
            "stop_script" => Action::StopScript(t),
            "script_guide" => Action::ScriptGuide,
            "open_sftp" => Action::OpenSftp(t),
            "open_scp" => Action::OpenScp(t),
            "send_files" => Action::TransferDialog(t, true),
            "receive_files" => Action::TransferDialog(t, false),
            "lock_tab" if self.tabs[t].lock.is_none() => Action::LockTab(t),
            "lock_tab" => return None,
            "quit" => Action::Quit,
            _ => return None,
        })
    }

    /// Alt+1 to Alt+9 (⌘1 to ⌘9 on a Mac), when turned on: that tab of the
    /// window. The key is taken even with no such tab, so it never reaches
    /// the shell half-done.
    fn number_key(&self, ctx: &egui::Context) -> Option<Action> {
        if !self.prefs.tabs.number_keys {
            return None;
        }
        let held = if cfg!(target_os = "macos") {
            egui::Modifiers::COMMAND
        } else {
            egui::Modifiers::ALT
        };
        const KEYS: [egui::Key; 9] = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
            egui::Key::Num9,
        ];
        let n = KEYS
            .iter()
            .position(|&k| ctx.input_mut(|i| i.consume_key(held, k)))?;
        self.window_tabs().get(n).map(|&t| Action::SelectTab(t))
    }

    fn shortcuts(&mut self, ctx: &egui::Context) -> Option<Action> {
        // Recording a new shortcut, or typing in a dialog: keys are not
        // shortcuts then.
        if self.keymap_editor.is_some() {
            return None;
        }
        let Some(binding) = self.shortcuts.take(ctx) else {
            return self.number_key(ctx);
        };
        use przmterm_session::keymap::Does;
        let binding_guard = binding.only_when.trim().to_string();
        Some(match binding.does().ok()? {
            Does::Command(id) => self.command_action(id)?,
            Does::Send(text) => Action::Macro(buttonbar::Press {
                chunks: przmterm_session::buttons::parse_send(text),
                script: None,
                only_when: binding_guard,
            }),
            Does::Script(name) => Action::Macro(buttonbar::Press {
                chunks: Vec::new(),
                script: Some(name.to_string()),
                only_when: String::new(),
            }),
            Does::Button(id) => match self.buttons.press(id) {
                Some(press) => Action::Macro(press),
                None => {
                    self.notice = Some(format!("No button {id} (see the keyboard shortcuts)."));
                    return None;
                }
            },
        })
    }

    /// The status bar's log button. While logging it names the file, and a
    /// click (left or right) opens its menu: stopping takes Stop Logging in
    /// it, so that one click by mistake cannot split the log in two files.
    /// Not logging, a click starts it, and right-click opens the menu.
    fn log_button(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let pane = self.tab().pane();
        let name = pane
            .log_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let logging = pane.log.is_some();
        // Shaped like the other status bar buttons: the file on teal while
        // logging (the colour of the icon on the tab), a plain button saying
        // so while not, each with an icon that keeps the state readable
        // without colour (a file being written, or a plain one).
        let pal = theme::p();
        let response = if logging {
            icons::icon_text_button(
                ui,
                icons::Icon::Logging,
                pal.on_primary,
                &short_name(name.as_deref().unwrap_or("")),
                Some(pal.logging),
                Some(pal.on_primary),
            )
        } else {
            icons::icon_text_button(
                ui,
                icons::Icon::NotLogging,
                pal.warning,
                "Not logging",
                None,
                None,
            )
        }
        .on_hover_text(match (&name, logging) {
            (Some(name), true) => format!(
                "Logging to {name}{}.\nClick for the log's menu, with Stop Logging{}.",
                if pane.log_to.is_some() {
                    " (chosen for this session, until it closes)"
                } else {
                    ""
                },
                self.keys_hint("toggle_log")
            ),
            _ => format!(
                "Not logging.\nClick to start{}; right-click for more.",
                self.keys_hint("toggle_log")
            ),
        });
        if response.clicked() && !logging {
            actions.push(Action::ToggleLog);
        }
        // The menu: on right-click, and on left-click while logging.
        let open = if response.secondary_clicked() || (logging && response.clicked()) {
            Some(egui::SetOpenCommand::Bool(true))
        } else if response.clicked() {
            Some(egui::SetOpenCommand::Bool(false))
        } else {
            None
        };
        egui::Popup::menu(&response)
            .open_memory(open)
            .at_pointer_fixed()
            .show(|ui| {
                crate::theme::menu(ui);
                // Not justified as the menu's buttons are: a long file name
                // wraps, and justified wrapping spreads the first line's
                // letters across the menu.
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    match (&name, logging) {
                        (Some(name), true) => ui.label(format!("Logging to {name}")),
                        (Some(name), false) => ui.weak(format!("Last log: {name}")),
                        (None, _) => ui.weak("Not logging"),
                    };
                });
                ui.separator();
                let keys = self.shortcuts.label_for("toggle_log").unwrap_or_default();
                let toggle = if logging {
                    // A filled stop mark in red, as stopping is what takes care
                    // (the icon font's square is an outline).
                    egui::Button::new((stop_mark(), "Stop Logging"))
                } else {
                    egui::Button::new("Start Logging")
                };
                if ui.add(toggle.shortcut_text(keys)).clicked() {
                    actions.push(Action::ToggleLog);
                    ui.close();
                }
                if ui
                    .button("Log to File")
                    .on_hover_text(
                        "Log this session to a file you name, wherever you want. Only until \
                     it closes: the session's own log settings stay as they are.",
                    )
                    .clicked()
                {
                    actions.push(Action::LogTo);
                    ui.close();
                }
                if ui
                    .button("Save History As")
                    .on_hover_text("Write what the session's history and screen hold now to a file")
                    .clicked()
                {
                    actions.push(Action::SaveHistory);
                    ui.close();
                }
                ui.separator();
                let exists = pane.log_path.as_ref().is_some_and(|p| p.is_file());
                if ui
                    .add_enabled(exists, egui::Button::new("Open Log"))
                    .on_disabled_hover_text("No log file yet: start logging first")
                    .clicked()
                {
                    actions.push(Action::OpenLog);
                    ui.close();
                }
                if ui
                    .add_enabled(exists, egui::Button::new(desktop::file_manager()))
                    .on_disabled_hover_text("No log file yet: start logging first")
                    .clicked()
                {
                    actions.push(Action::RevealLog);
                    ui.close();
                }
                ui.separator();
                let saved = pane.origin.as_ref().is_some_and(|s| s.path.is_file());
                if ui
                    .add_enabled(saved, egui::Button::new("Log Settings"))
                    .on_hover_text("The log folder and file name, in the session's settings")
                    .on_disabled_hover_text("Only for saved sessions")
                    .clicked()
                {
                    actions.push(Action::LogSettings);
                    ui.close();
                }
            });
    }

    /// The status bar's Highlights and Find buttons, for the session in
    /// front.
    fn mark_buttons(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let tab = self.tab();
        let count = tab.pane().view.marks.highlights.count();
        let (fill, text) = if count > 0 {
            (
                Some(ui.visuals().selection.bg_fill),
                Some(ui.visuals().selection.stroke.color),
            )
        } else {
            (None, None)
        };
        let label = if count > 0 {
            format!("Highlights {count}")
        } else {
            "Highlights".to_string()
        };
        if icons::icon_text_button(
            ui,
            icons::Icon::Highlight,
            text.unwrap_or(ui.visuals().text_color()),
            &label,
            fill,
            text,
        )
        .on_hover_text(format!(
            "Mark text in this session in a colour, while it is open{}",
            self.keys_hint("highlights")
        ))
        .clicked()
        {
            actions.push(Action::Highlight(tab.active, String::new()));
        }
        if icons::button(ui, icons::Icon::Search, tab.find.open)
            .on_hover_text(format!("Find in this session{}", self.keys_hint("find")))
            .clicked()
        {
            actions.push(Action::Find(String::new()));
        }
    }

    /// While the keyword colours of the tab in front are hidden: says so,
    /// and shows them again when clicked.
    fn keywords_off_button(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let tab = self.tab();
        let hidden = tab
            .panes
            .iter()
            .any(|p| p.view.keywords_off && p.view.highlighter.is_some());
        if !hidden {
            return;
        }
        let warn = ui.visuals().warn_fg_color;
        if icons::icon_text_button(
            ui,
            icons::Icon::EyeOff,
            warn,
            "Keyword colors off",
            None,
            Some(warn),
        )
        .on_hover_text(format!(
            "The keyword colours of this tab are hidden until you show them or it \
             reconnects. Click to show them{}",
            self.keys_hint("toggle_keywords")
        ))
        .clicked()
        {
            actions.push(Action::ToggleKeywords(self.active_tab));
        }
    }

    /// The shortcut of an app command, for tooltips: ` (⌘⇧T)`.
    fn keys_hint(&self, id: &str) -> String {
        self.shortcuts
            .label_for(id)
            .map(|k| format!(" ({k})"))
            .unwrap_or_default()
    }
}

impl PrzmApp {
    /// Shows the active tab's paste with line breaks, to check (and edit)
    /// before it is sent to the pane it was pasted into. It belongs to that
    /// tab: another tab in front hides it, and the terminals stay usable
    /// (to copy something into it from another session, say).
    fn paste_dialog(&mut self, ctx: &egui::Context) {
        let broadcast = self.broadcast;
        let pause = self.paste_pause();
        let center = ctx.content_rect().center();
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let Some(pane) = tab.paste.as_ref().map(|c| c.pane) else {
            return;
        };
        // Its pane closed (or became another session): nothing goes.
        let Some(target) = tab.panes.iter().position(|p| p.id == pane) else {
            tab.paste = None;
            return;
        };
        // Where it goes, as the tab bar says it ("router (2)"), or the
        // pane's caption in a split tab.
        let into = if tab.panes.len() > 1 {
            tab.panes[target].title()
        } else {
            tab.title()
        };
        // Typing to all: the paste goes to every pane of the tab.
        let all = (broadcast && tab.panes.len() > 1).then_some(tab.panes.len());
        let Some(confirm) = &mut tab.paste else {
            return;
        };
        let text_id = egui::Id::unique(("paste-text", tab.id));
        let window_id = theme::reopen_id(ctx, egui::Id::unique(("paste", tab.id)));
        // Escape and ⌘Enter are its own while the keyboard is in it (its
        // text or its buttons), as the last frame ended (egui lets go of the
        // keyboard on Escape before anyone looks); in a terminal they are the
        // terminal's. Taken before the text box sees them (there Enter adds
        // a line).
        let keys_here = confirm.keys_here;
        let send_keys = keys_here
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        let escape = keys_here && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut done = None;
        let (min, max) =
            crate::shell::fitting(ctx, egui::vec2(480.0, 240.0), egui::vec2(16.0, 16.0));
        // Wide by default, as tall as the text up to 14 lines; resized by
        // its edges in theme::hand_resize, not by egui.
        let rows = confirm
            .big
            .as_ref()
            .map_or_else(|| confirm.text.split('\n').count(), |b| b.starts.len());
        let notes = paste_notes(all).len() + usize::from(confirm.big.is_some());
        let start = egui::vec2(760.0, paste_height(ctx, rows, notes));
        let size = theme::hand_size(ctx, window_id, start, min, max);
        let shown = egui::Window::new(format!("Paste into {into}"))
            .id(window_id)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(center)
            .collapsible(false)
            .resizable(false)
            .fixed_size(size)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                note_paste_chrome(ctx, size.y, ui.available_height());
                done = paste_body(ui, &mut confirm.text, confirm.big.as_ref(), text_id, all);
                if send_keys {
                    done = Some(true);
                } else if escape {
                    done = Some(false);
                }
            });
        theme::hand_resize(ctx, window_id, shown.as_ref(), size, min, max);
        let layer = egui::LayerId::new(egui::Order::Foreground, window_id);
        confirm.keys_here = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|r| r.layer_id == layer);
        let Some(send) = done else {
            return;
        };
        let Some(PasteConfirm { text, .. }) = tab.paste.take() else {
            return;
        };
        if send {
            // Each pane as its program asked for pastes (bracketed or not).
            for (i, p) in tab.panes.iter_mut().enumerate() {
                if (i == target || broadcast) && !p.transport.is_closed() {
                    let bracketed = p.term.screen().bracketed_paste();
                    let bytes = crate::input::encode_paste(&text, bracketed);
                    p.send_typed(&bytes, pause);
                }
            }
        }
        // The keys back to the pane it went to.
        tab.active = target;
        tab.panes[target].view.focus();
    }

    fn modal_open(&self) -> bool {
        self.editor.is_some()
            || self.name_dialog.is_some()
            || self.confirm_delete.is_some()
            || self.import_result.is_some()
            || self.import_wizard.is_some()
            || self.import_start.is_some()
            || self
                .others
                .as_ref()
                .is_some_and(|o| !(o.automatic && o.searching()))
            || self.buttons.modal()
            || self.confirm_broadcast
            || self.confirm_quit
            || self.confirm_close.is_some()
            || self.tab_rename.is_some()
            || self.font_dialog.is_some()
            || self.split_dialog.is_some()
            || !self.script_prompts.is_empty()
            || self.script_guide.is_some()
            || self.script_editor.is_some()
            || self.script_deletion.is_some()
            || self.keymap_editor.is_some()
            || self.transfer_dialog.is_some()
            || self.bundle_dialog.is_some()
            || self.backup_choice.is_some()
            || self.folder_dialog.is_some()
            || self.group_send.is_some()
            || self.group_rename.is_some()
            || self.lock_dialog.is_some()
            || self.highlights_dialog.is_some()
            || self.vault.modal()
            || self.settings_window.is_some()
            || self.diagnostics_window
            || self.setup.is_some()
            || self.update_window
            || self.about.is_some()
            || self.problems.open
            // An SFTP or SCP window's questions; the window itself leaves
            // the keys to the terminal, to type in it while files move.
            || self.sftp_windows.iter().any(sftp::SftpBrowser::asking)
    }

    /// Runs a command of the app menu (macOS) or the **+** menu.
    fn app_command(&mut self, ctx: &egui::Context, command: appmenu::AppCommand) {
        use appmenu::AppCommand;
        match command {
            AppCommand::About => {
                self.about.get_or_insert(None);
            }
            AppCommand::CheckUpdates => {
                self.recheck_updates(ctx);
                self.update_window = true;
                self.update_announced = true;
            }
            AppCommand::Appearance => self.open_settings(false),
            AppCommand::Diagnostics => {
                self.diagnostics_window = true;
            }
            AppCommand::Shortcuts => {
                self.keymap_editor = Some(keymap::KeymapEditor::new(&self.shortcuts));
            }
            AppCommand::Vault => self.vault.open_window(),
            AppCommand::SettingsFolder => {
                self.folder_dialog = Some(
                    self.config_dir
                        .as_deref()
                        .map(|d| d.display().to_string())
                        .unwrap_or_default(),
                );
            }
            AppCommand::ScriptGuide => {
                self.script_guide
                    .get_or_insert_with(scriptguide::ScriptGuide::new);
            }
            AppCommand::Website => ctx.open_url(egui::OpenUrl::new_tab(appmenu::WEBSITE)),
            AppCommand::SetupAssistant => self.open_setup(ctx, false),
            // As closing the window: asks first when sessions are open.
            AppCommand::Quit => {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
        }
    }

    /// Writes `preferences.toml`, saying so when it cannot.
    fn save_prefs(&mut self) {
        if let Some(dir) = &self.config_dir
            && let Err(e) = self.prefs.save(dir)
        {
            self.notice = Some(format!("Preferences not saved: {e}"));
        }
    }

    /// The Settings window: the interface's look and the mouse.
    /// Opens Settings on General, or on the session defaults.
    fn open_settings(&mut self, sessions: bool) {
        if let Some(dir) = &self.config_dir {
            self.settings_window = Some(settings::SettingsWindow::new(dir, &self.prefs, sessions));
        }
    }

    /// The Settings window, and what it asks for.
    fn settings_ui(&mut self, ctx: &egui::Context) {
        let (Some(window), Some(dir)) = (&mut self.settings_window, self.config_dir.clone()) else {
            return;
        };
        let editor = &mut window.editor;
        editor.vault_names = self.vault.names();
        if editor.font_families.is_none() {
            editor.font_families = self.fonts.families().cloned();
        }
        if editor.known_vault_names.is_none() {
            editor.known_vault_names = Some(przmterm_session::vault::names_in_use(&dir));
        }
        if editor.take_unlock_request() {
            self.vault
                .ask_unlock("Unlock the vault to list its entries.".into());
        }
        if editor.take_vault_request() {
            self.vault.open_window();
        }
        window.folder = Some(dir.clone());
        // A window it opened is in front: it has the keyboard.
        let in_front = !(self.vault.modal()
            || self.keymap_editor.is_some()
            || self.folder_dialog.is_some()
            || self.diagnostics_window
            || self.bundle_dialog.is_some()
            || self.import_result.is_some());
        let result = window.show(ctx, &dir, &self.sessions.root, in_front);
        let changes = window.editor.take_keyword_changes();
        let requests = window.take_requests();
        self.keyword_sets_changed(&changes);
        for request in requests {
            use settings::Request;
            match request {
                Request::Vault => self.vault.open_window(),
                Request::Shortcuts => self.app_command(ctx, appmenu::AppCommand::Shortcuts),
                Request::SettingsFolder => {
                    self.app_command(ctx, appmenu::AppCommand::SettingsFolder)
                }
                Request::Diagnostics => self.diagnostics_window = true,
                Request::BackUp => self.back_up(),
                Request::Restore => self.open_import(importstart::Source::PrzmTerm),
            }
        }
        match result {
            settings::SettingsResult::Open => {}
            settings::SettingsResult::Cancel => {
                self.settings_window = None;
                theme::set_look(ctx, self.prefs.look);
            }
            settings::SettingsResult::Saved {
                prefs,
                before,
                sessions,
            } => {
                self.settings_window = None;
                // What changed in the window; the rest may have changed
                // meanwhile (Diagnostics, Software Update).
                settings::apply_saved(&mut self.prefs, &prefs, &before);
                if prefs.debug_log != before.debug_log {
                    diagnostics::set_detailed(prefs.debug_log);
                }
                theme::set_look(ctx, self.prefs.look);
                tracing::info!(
                    "settings: look {:?}, mouse {:?}, tabs {:?}, updates {}, detailed log {}, \
                     zmodem {:?}, side panel opens {:?}",
                    self.prefs.look,
                    self.prefs.mouse,
                    self.prefs.tabs,
                    self.prefs.check_for_updates,
                    self.prefs.debug_log,
                    self.prefs.zmodem_receive,
                    self.prefs.session_list.open
                );
                self.save_prefs();
                self.notice = Some(match sessions {
                    None => "Settings saved.".to_string(),
                    Some(name) => {
                        tracing::info!("settings saved: {name}");
                        let reconnect = self.reload_sessions();
                        if reconnect.is_empty() {
                            format!("Saved {name}")
                        } else {
                            format!(
                                "Saved {name} Open sessions use the changes now; the \
                                 connection settings of {} take effect when it reconnects.",
                                reconnect.join(", ")
                            )
                        }
                    }
                });
            }
        }
    }

    /// The Diagnostics window: the system, the graphics in use and the log
    /// file, to copy and send when something looks wrong.
    fn diagnostics_ui(&mut self, ctx: &egui::Context) {
        if !self.diagnostics_window {
            return;
        }
        let mut open = true;
        let mut detailed = self.prefs.debug_log;
        let report = diagnostics::report(ctx, self.config_dir.as_deref(), detailed);
        egui::Window::new(crate::theme::window_title(ctx, "Diagnostics"))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                ui.set_max_width(crate::theme::dialog_width(ui, 520.0));
                ui.weak(
                    "Copy these details, and the log, when something goes wrong. \
                     The log has no passwords.",
                );
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(theme::p().bg_input)
                    .stroke(egui::Stroke::new(1.0, theme::p().border_subtle))
                    .corner_radius(4)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(&report).monospace());
                    });
                ui.add_space(6.0);
                theme::checkbox(ui, &mut detailed, "Detailed log")
                    .on_hover_text("Write PrzmTerm's steps in detail, until turned off");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Copy details").clicked() {
                        ui.ctx().copy_text(report.clone());
                    }
                    let log = diagnostics::log_path().cloned();
                    if ui
                        .add_enabled(log.is_some(), egui::Button::new("Open log"))
                        .clicked()
                        && let Some(path) = &log
                        && let Err(e) = desktop::open_text(path)
                    {
                        self.notice = Some(format!("Could not open the log: {e}"));
                    }
                    let previous = diagnostics::previous_log();
                    if ui
                        .add_enabled(previous.is_some(), egui::Button::new("Open last run's log"))
                        .on_hover_text("The log of the time PrzmTerm ran before this one")
                        .clicked()
                        && let Some(path) = &previous
                        && let Err(e) = desktop::open_text(path)
                    {
                        self.notice = Some(format!("Could not open the log: {e}"));
                    }
                    if ui
                        .add_enabled(log.is_some(), egui::Button::new("Show in folder"))
                        .clicked()
                        && let Some(path) = &log
                        && let Err(e) = desktop::reveal(path)
                    {
                        self.notice = Some(format!("Could not show the log: {e}"));
                    }
                });
            });
        if detailed != self.prefs.debug_log {
            self.prefs.debug_log = detailed;
            diagnostics::set_detailed(detailed);
            if let Some(dir) = &self.config_dir
                && let Err(e) = self.prefs.save(dir)
            {
                self.notice = Some(format!("Preferences not saved: {e}"));
            }
        }
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.diagnostics_window = false;
        }
    }

    /// Asks GitHub again for the newest release, keeping what the last
    /// check found shown meanwhile; not while an update is being
    /// downloaded or installed, or is ready (its window shows that).
    fn recheck_updates(&mut self, ctx: &egui::Context) {
        let busy = self.download.as_ref().is_some_and(|d| {
            matches!(
                d.stage(),
                update::Stage::Fetching { .. }
                    | update::Stage::Installing
                    | update::Stage::Installed(_)
            )
        });
        if busy || self.update_next.is_some() {
            return;
        }
        if self.update.is_none() {
            self.update = Some(update::Check::start(ctx));
        } else {
            self.update_next = Some(update::Check::start(ctx));
        }
    }

    /// The "Check for Updates" window.
    fn update_ui(&mut self, ctx: &egui::Context) {
        // A check asked for again answered: its answer is the one shown
        // from now, unless it failed where a newer release was known (no
        // network: what was found stays).
        if let Some(next) = self.update_next.as_ref().and_then(update::Check::outcome) {
            let check = self.update_next.take();
            let shown = self.update.as_ref().and_then(update::Check::outcome);
            if update::replaces(shown.as_ref(), &next) {
                self.update = check;
            }
        }
        let rechecking = self.update_next.is_some();
        let outcome = self.update.as_ref().and_then(update::Check::outcome);
        // A newer release found when PrzmTerm started opens this window,
        // once, unless it was skipped; not over the setup assistant or the
        // other first-start windows, which come first.
        if !self.update_announced
            && self.setup.is_none()
            && self.others.is_none()
            && self.folder_dialog.is_none()
            && let Some(update::Outcome::Newer(found)) = &outcome
        {
            self.update_announced = true;
            if !update::skipped(&found.version, self.prefs.skipped_version.as_deref()) {
                self.update_window = true;
            }
        }
        if !self.update_window {
            return;
        }
        // The download of the release shown, if one runs.
        let stage = self
            .download
            .as_ref()
            .filter(
                |d| matches!(&outcome, Some(update::Outcome::Newer(f)) if f.version == d.version),
            )
            .map(update::Download::stage);
        let view = match &outcome {
            None => UpdateView::Checking,
            Some(update::Outcome::UpToDate) => UpdateView::UpToDate,
            Some(update::Outcome::Failed(e)) => UpdateView::CheckFailed(e),
            Some(update::Outcome::Newer(found)) => UpdateView::Newer {
                found,
                stage: stage.as_ref(),
                installs: update::place().is_some(),
                skipped: update::skipped(&found.version, self.prefs.skipped_version.as_deref()),
            },
        };
        let mut open = true;
        let mut check_at_start = self.prefs.check_for_updates;
        let wanted = egui::Window::new(crate::theme::window_title(ctx, "Software Update"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show_fit(ctx, |ui| {
                update_body(ui, &view, rechecking, &mut check_at_start)
            })
            .and_then(|shown| shown.inner)
            .flatten();
        let save = |prefs: &przmterm_session::preferences::Preferences,
                    dir: &Option<std::path::PathBuf>| {
            dir.as_ref()
                .and_then(|dir| prefs.save(dir).err())
                .map(|e| format!("Preferences not saved: {e}"))
        };
        if check_at_start != self.prefs.check_for_updates {
            self.prefs.check_for_updates = check_at_start;
            if let Some(e) = save(&self.prefs, &self.config_dir) {
                self.notice = Some(e);
            }
        }
        match wanted {
            Some(UpdateDo::Install(found)) => {
                self.download = Some(update::Download::start(ctx, &found));
            }
            Some(UpdateDo::Cancel) => {
                if let Some(d) = &self.download {
                    d.cancel();
                }
                self.download = None;
            }
            Some(UpdateDo::Skip(version)) => {
                self.prefs.skipped_version = Some(version);
                if let Some(e) = save(&self.prefs, &self.config_dir) {
                    self.notice = Some(e);
                }
                open = false;
            }
            Some(UpdateDo::Restart(program)) => match update::start_after_exit(&program) {
                Ok(()) => {
                    self.quitting = true;
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
                Err(e) => self.notice = Some(format!("Could not start the new version: {e}")),
            },
            Some(UpdateDo::Recheck) => self.recheck_updates(ctx),
            Some(UpdateDo::Close) => open = false,
            None => {}
        }
        // A download in progress keeps going with the window closed.
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.update_window = false;
        }
    }

    /// The About window.
    fn about_ui(&mut self, ctx: &egui::Context) {
        let Some(icon) = &mut self.about else {
            return;
        };
        let icon = icon.get_or_insert_with(|| {
            let png =
                eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-256.png"))
                    .unwrap_or_default();
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [png.width as usize, png.height as usize],
                &png.rgba,
            );
            ctx.load_texture("przmterm-icon", image, egui::TextureOptions::LINEAR)
        });
        let mut open = true;
        egui::Window::new(crate::theme::window_title(ctx, "About PrzmTerm"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show_fit(ctx, |ui| appmenu::about(ui, Some(icon)));
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.about = None;
        }
    }

    /// The "Settings folder" dialog.
    fn folder_dialog_ui(&mut self, ctx: &egui::Context, center: egui::Pos2, escape: bool) {
        use przmterm_session::location::{self, Contents};
        let Some(typed) = &mut self.folder_dialog else {
            return;
        };
        let standard = location::standard_dir();
        let env = location::env_dir().is_some();
        let portable = !env && location::portable_dir().is_some();
        let forced = env || portable;
        let current = self.config_dir.clone();
        let wanted = przmterm_session::expand_tilde(typed.trim());
        // What choosing the typed folder would do, and whether it can.
        let (note, ok) = if env {
            (
                "PRZMTERM_HOME is set: it decides the folder while it is.",
                None,
            )
        } else if portable {
            (
                "This is a portable copy: it keeps its settings in PrzmTerm Data, beside it.",
                None,
            )
        } else if typed.trim().is_empty() {
            ("Type or browse to a folder.", None)
        } else if !wanted.is_absolute() {
            ("Give the whole path of the folder.", Some(false))
        } else if current
            .as_deref()
            .is_some_and(|c| location::same_dir(&wanted, c))
        {
            ("This is the folder in use.", None)
        } else if current
            .as_deref()
            .is_some_and(|c| location::is_inside(&wanted, c))
        {
            ("Choose a folder outside the one in use.", Some(false))
        } else {
            match location::contents(&wanted) {
                Contents::Empty => (
                    "The settings are copied there; the ones in use now stay as they are.",
                    Some(true),
                ),
                Contents::Settings => (
                    "That folder has PrzmTerm settings: they are used as they are, \
                     and nothing is copied.",
                    Some(true),
                ),
                Contents::Other => (
                    "That folder has other files: choose an empty folder or one with \
                     PrzmTerm settings.",
                    Some(false),
                ),
            }
        };
        // `None`: nothing to choose yet; `Some(false)`: the folder will not do.
        let problem = ok == Some(false);
        let ok = ok == Some(true);
        let mut answer = None; // Some(true) use it, Some(false) cancel
        let shown = egui::Window::new("Settings folder")
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(center)
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                ui.set_width(crate::theme::dialog_width(ui, 460.0));
                ui.label(
                    "Where PrzmTerm keeps sessions, defaults, buttons, keywords, scripts \
                     and the password vault. A synced folder (iCloud Drive, Dropbox, \
                     OneDrive) shares them between computers.",
                );
                ui.add_space(6.0);
                ui.add_enabled_ui(!forced, |ui| {
                    crate::widgets::settings_row_wide(ui, "Folder", "", |ui| {
                        let width = ui.available_width();
                        crate::widgets::path_field(
                            ui,
                            typed,
                            "",
                            width,
                            problem.then_some(note),
                            || {
                                rfd::FileDialog::new()
                                    .set_title("Folder for the PrzmTerm settings")
                                    .pick_folder()
                                    .map(|dir| dir.display().to_string())
                            },
                        );
                    });
                });
                if !problem {
                    ui.add_space(2.0);
                    ui.weak(note);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if let Some(standard) = &standard
                        && ui
                            .add_enabled(!forced, egui::Button::new("Default"))
                            .on_hover_text("The system's folder for application settings")
                            .clicked()
                    {
                        *typed = standard.display().to_string();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled_ui(ok, |ui| {
                                crate::widgets::primary_button(ui, "Use folder")
                            })
                            .inner
                            .clicked()
                        {
                            answer = Some(true);
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                            answer = Some(false);
                        }
                    });
                });
            });
        crate::widgets::keep_focus_in(ctx, shown.as_ref());
        match answer {
            Some(true) => {
                self.folder_dialog = None;
                let result = self.switch_config(&wanted);
                self.notice = Some(result.unwrap_or_else(|e| format!("Failed: {e}")));
            }
            Some(false) => self.folder_dialog = None,
            None => {}
        }
    }

    /// Makes `dir` the settings folder, copying the current settings there
    /// when it is empty, and loads what it holds.
    fn switch_config(&mut self, dir: &std::path::Path) -> Result<String, String> {
        use przmterm_session::location::{self, Contents};
        let standard = location::standard_dir().ok_or("no system settings folder")?;
        let copied = match (location::contents(dir), &self.config_dir) {
            (Contents::Other, _) => return Err("that folder has other files".into()),
            (Contents::Empty, Some(current)) => {
                location::copy_settings(current, dir).map_err(|e| e.to_string())?
            }
            (Contents::Empty, None) => {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                0
            }
            (Contents::Settings, _) => 0,
        };
        location::choose(&standard, Some(dir)).map_err(|e| e.to_string())?;
        self.config_dir = Some(dir.to_path_buf());
        self.reload_sessions();
        self.buttons = buttonbar::ButtonBarUi::load(Some(dir));
        self.shortcuts = keymap::Shortcuts::load(Some(dir));
        self.vault.lock();
        self.editor = None;
        self.prefs = przmterm_session::preferences::Preferences::load(dir);
        Ok(if copied > 0 {
            format!("Settings folder changed; {copied} file(s) copied.")
        } else {
            "Settings folder changed.".to_string()
        })
    }

    /// The tabs of the current window, with + at the end.
    /// The tab strip, then the outline that joins the active tab to the
    /// terminal under it.
    fn tab_strip(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        self.active_tab_place = None;
        let shown = egui::Panel::top("tabs")
            .frame(theme::tab_strip())
            .show_separator_line(false)
            .show(ui, |ui| self.tab_bar(ui, actions));
        let strip = shown.response.rect;
        let painter = ui
            .ctx()
            .layer_painter(shown.response.layer_id)
            .with_clip_rect(strip);
        outline_active_tab(&painter, strip, self.active_tab_place);
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        // The active tab is on screen: its output has been seen.
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            for pane in &mut tab.panes {
                pane.unseen = false;
                pane.alert = None;
            }
        }
        use przmterm_session::preferences::TabOverflow;
        match self.prefs.tabs.overflow {
            TabOverflow::Wrap => {
                // Every tab is on screen: the one row, if chosen later,
                // starts at the active one.
                self.tab_revealed = None;
                ui.horizontal_wrapped(|ui| {
                    let gap = 2.0;
                    // Rows take the whole width; + goes at the end of the
                    // last one (grid_width leaves it room there).
                    let room = ui.available_width();
                    self.tab_grid = self.grid_width(ui, room, gap);
                    let between_rows = if self.tab_grid.is_some() { 3.0 } else { 0.0 };
                    ui.spacing_mut().item_spacing = egui::vec2(gap, between_rows);
                    self.tab_items(ui, actions);
                    self.new_tab_button(ui, actions);
                });
            }
            TabOverflow::Scroll => {
                self.tab_grid = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
                    self.scrolled_tabs(ui, actions);
                    self.new_tab_button(ui, actions);
                });
            }
        }
    }

    /// Once the tabs and + no longer fit in one row (`room` wide): the width
    /// each tab takes, the same for all, so every row holds as many and
    /// fills it, with + at the end of the last row (when that row is full,
    /// the rows leave room for + at their end). `None` while they fit, each
    /// as wide as its title.
    fn grid_width(&self, ui: &egui::Ui, room: f32, gap: f32) -> Option<f32> {
        const LEAST: f32 = 240.0;
        let plus = icons::BUTTON.x;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let measure = |text: String| {
            ui.painter()
                .layout_no_wrap(text, font.clone(), egui::Color32::WHITE)
                .size()
                .x
        };
        let mut wide = 0.0;
        let mut last_group = None;
        // In order: the group labels' widths (Some) and the tabs (None).
        let mut items = Vec::new();
        for tab in self.tabs.iter().filter(|t| t.window == self.cur_window) {
            if tab.group != last_group
                && let Some(group) = tab
                    .group
                    .and_then(|g| self.groups.iter().find(|x| x.id == g))
            {
                let label = group_label_width(ui, &group.name);
                wide += label + gap;
                items.push(Some(label));
            }
            last_group = tab.group;
            let (title, flags, status) = tab_face(tab);
            wide += tab_base_width(flags, status) + measure(short_title(title)) + gap;
            items.push(None);
        }
        if wide + plus <= room {
            return None;
        }
        let width = |room: f32, n: f32| ((room - (n - 1.0) * gap) / n - 0.5).floor();
        let n = ((room + gap) / (LEAST + gap)).floor().max(1.0);
        let w = width(room, n);
        // The last row full: every row a little narrower, as many a row,
        // for + to fit at the end of the last.
        if last_row_used(&items, w, room, gap) + plus > room {
            return Some(width(room - plus - gap, n));
        }
        Some(w)
    }

    /// The tabs in one row that scrolls: the arrows and the list of every
    /// tab show once they do not all fit.
    fn scrolled_tabs(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let id = egui::Id::unique("tab-scroll-overflows");
        let overflows = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let gap = ui.spacing().item_spacing.x;
        let icon = icons::BUTTON.x + gap;
        // The arrows and the list, and + after them.
        let controls = if overflows { 3.0 * icon + 6.0 } else { 0.0 } + icon;
        let room = (ui.available_width() - controls).max(icon);
        let mut area = egui::ScrollArea::horizontal()
            .id_salt("tab-scroll")
            .max_width(room)
            .auto_shrink([true, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(x) = self.tab_scroll.take() {
            area = area.horizontal_scroll_offset(x);
        }
        let shown = area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
                self.tab_items(ui, actions);
            });
        });
        let inner = shown.inner_rect.width();
        let most = (shown.content_size.x - inner).max(0.0);
        let now = most > 0.5;
        if now != overflows {
            ui.data_mut(|d| d.insert_temp(id, now));
            // Some tabs just went out of sight: not the active one.
            self.tab_revealed = None;
            ui.ctx().request_repaint();
        }
        if !now {
            return;
        }
        let offset = shown.state.clamped_offset().x;
        let step = (inner * 0.7).max(80.0);
        ui.add_space(6.0);
        if ui
            .add_enabled_ui(offset > 0.5, |ui| {
                icons::button(ui, icons::Icon::ChevronLeft, false)
            })
            .inner
            .on_hover_text("Earlier tabs")
            .clicked()
        {
            self.tab_scroll = Some((offset - step).max(0.0));
        }
        if ui
            .add_enabled_ui(offset < most - 0.5, |ui| {
                icons::button(ui, icons::Icon::ChevronRight, false)
            })
            .inner
            .on_hover_text("Later tabs")
            .clicked()
        {
            self.tab_scroll = Some((offset + step).min(most));
        }
        let list = icons::button(ui, icons::Icon::ChevronDown, false).on_hover_text("Every tab");
        egui::Popup::menu(&list).show(|ui| {
            // As wide as the longest title.
            crate::theme::compact_menu(ui);
            for (i, tab) in self.tabs.iter().enumerate() {
                if tab.window != self.cur_window {
                    continue;
                }
                let mut title = tab.title();
                if title.chars().count() > 40 {
                    title = title.chars().take(39).collect::<String>() + "…";
                }
                // Its connection's icon in front, as on the tab.
                let mark = egui::IdSalt::new("tab-list-status");
                let shown = egui::Button::selectable(
                    i == self.active_tab,
                    (egui::Atom::custom(mark, egui::vec2(12.0, 12.0)), title),
                )
                .atom_ui(ui);
                if let (Some(rect), Some(status)) = (shown.rect(mark), Status::of_tab(tab)) {
                    status.draw(ui.painter(), rect);
                }
                if shown.clicked() {
                    actions.push(Action::SelectTab(i));
                    ui.close();
                }
            }
        });
    }

    /// + for a new PrzmTerm tab, and the free part of the bar.
    fn new_tab_button(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        if icons::button(ui, icons::Icon::Plus, false)
            .on_hover_text(format!(
                "New PrzmTerm tab{}\nAlso: double-click the empty bar",
                self.keys_hint("new_shell_tab")
            ))
            .clicked()
        {
            actions.push(Action::NewShellTab);
        }
        // A double click on the free part of the bar does the same.
        let free = ui.available_rect_before_wrap();
        if free.width() > 0.0
            && ui
                .interact(free, egui::Id::unique("tab-bar-free"), egui::Sense::click())
                .double_clicked()
        {
            actions.push(Action::NewShellTab);
        }
    }

    /// The current window's tabs, in the row (or rows) they are given; the
    /// active one is scrolled to when it changes.
    fn tab_items(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let reveal = self.tab_revealed != Some(self.active_tab);
        self.tab_revealed = Some(self.active_tab);
        let mut last_group = None;
        // Where each tab is, and the one being dragged or let go.
        let mut placed: Vec<(usize, egui::Rect)> = Vec::new();
        let mut dragged = None;
        let mut dropped = None;
        let mut hovered = None;
        let grid = self.tab_grid.map(|w| (w, self.tab_rows_bottom));
        let wrapping = self.prefs.tabs.overflow == przmterm_session::preferences::TabOverflow::Wrap;
        for (i, tab) in self.tabs.iter().enumerate() {
            if tab.window != self.cur_window {
                continue;
            }
            // A group starts with its label, kept on one row with the
            // group's first tab.
            if tab.group != last_group
                && let Some(group) = tab
                    .group
                    .and_then(|g| self.groups.iter().find(|x| x.id == g))
            {
                if wrapping {
                    let gap = ui.spacing().item_spacing.x;
                    let (title, flags, status) = tab_face(tab);
                    let first = match grid {
                        Some((width, _)) => width,
                        None => {
                            let font = egui::TextStyle::Button.resolve(ui.style());
                            let text = ui
                                .painter()
                                .layout_no_wrap(short_title(title), font, egui::Color32::WHITE)
                                .size()
                                .x;
                            tab_base_width(flags, status) + text
                        }
                    };
                    let needed = group_label_width(ui, &group.name) + gap + first;
                    let row_started = ui.cursor().min.x > ui.max_rect().left() + 0.5;
                    if row_started && ui.available_size_before_wrap().x < needed {
                        ui.end_row();
                    }
                }
                group_label(ui, group, actions);
            }
            last_group = tab.group;
            // A connection's tab: green while connected (busy, done),
            // red once ended.
            let (title, (_, _, weak), status) = tab_face(tab);
            // In rows of equal tabs the title is cut where its tab ends.
            let title = if grid.is_some() {
                title
            } else {
                short_title(title)
            };
            if status == Some(Status::Busy) {
                // To turn into Done when the output stops.
                ui.ctx().request_repaint_after(BUSY_FOR / 3);
            }
            // The session and where it is connected; a split tab
            // lists each of its sessions.
            let describe = |p: &Pane| match pane_target(p) {
                Some(target) => format!("{}\n{target}", pane_name(p)),
                None => pane_name(p),
            };
            let hover = if tab.panes.len() > 1 {
                let names: Vec<String> = tab
                    .panes
                    .iter()
                    .map(|p| format!("• {}", describe(p).replace('\n', "\n   ")))
                    .collect();
                format!("{}\nRight-click for more", names.join("\n"))
            } else {
                format!("{}\nRight-click for more", describe(tab.pane()))
            };
            let hover = match status {
                Some(s) => format!("{}\n{hover}", s.hint()),
                None => hover,
            };
            let color = tab
                .group
                .and_then(|g| self.groups.iter().find(|x| x.id == g))
                .map(|g| g.color);
            // Logged: the log icon on the tab, the file in its tooltip.
            let logs: Vec<String> = tab
                .panes
                .iter()
                .filter(|p| p.log.is_some())
                .filter_map(|p| p.log_path.as_ref())
                .map(|p| p.display().to_string())
                .collect();
            let hover = if logs.is_empty() {
                hover
            } else {
                format!("{hover}\nLogging to {}", logs.join(", "))
            };
            let own = theme::folder_color(self.prefs.tabs.active_color.as_deref());
            let (tab_button, close) = tab_widget(
                ui,
                &title,
                i == self.active_tab,
                (tab.lock.is_some(), !logs.is_empty(), weak),
                status,
                color,
                (tab.pane().view.ink(), own),
                grid,
            );
            placed.push((i, tab_button.rect));
            if tab_button.hovered() {
                hovered = Some(i);
            }
            if i == self.active_tab {
                let shown = tab_button.rect.intersect(ui.clip_rect());
                let fill = own.unwrap_or_else(|| view::rgb(tab.pane().view.ink().bg));
                let joined = !tab_boxed(tab_button.rect, grid);
                self.active_tab_place = Some((shown, fill, joined));
            }
            if reveal && i == self.active_tab {
                tab_button.scroll_to_me(None);
            }
            if tab_button.dragged() {
                dragged = Some(i);
            }
            if tab_button.drag_stopped() {
                dropped = Some(i);
            }
            let tab_button = if dragged.is_some() {
                tab_button
            } else {
                tab_button.on_hover_text(hover)
            };
            if tab_button.clicked() {
                actions.push(Action::SelectTab(i));
            }
            if tab_button.double_clicked() {
                use przmterm_session::preferences::TabDoubleClick as Do;
                match self.prefs.tabs.double_click {
                    Do::Nothing => {}
                    Do::Close => actions.push(Action::RequestClose(vec![i])),
                    Do::Clone => actions.push(Action::CloneTab(i)),
                    Do::CloneToWindow => actions.push(Action::NewWindow(i, true)),
                    Do::MoveToWindow => actions.push(Action::NewWindow(i, false)),
                    Do::Reconnect => actions.push(Action::ReconnectTab(i)),
                    Do::Rename => actions.push(Action::RenameTab(i)),
                }
            }
            if tab_button.middle_clicked() || close {
                actions.push(Action::RequestClose(vec![i]));
            }
            tab_button.context_menu(|ui| {
                crate::theme::menu(ui);
                tab_menu(
                    ui,
                    &self.tabs,
                    &self.groups,
                    i,
                    (self.active_tab, self.broadcast),
                    &|id| self.shortcuts.label_for(id).unwrap_or_default(),
                    actions,
                );
            });
        }
        // In rows of equal tabs, a thin line between two quiet tabs side by
        // side.
        if grid.is_some() {
            let line = egui::Stroke::new(1.0, theme::p().border_subtle);
            let quiet = |i: usize| i != self.active_tab && Some(i) != hovered;
            for pair in placed.windows(2) {
                let ((a, left), (b, right)) = (pair[0], pair[1]);
                let side_by_side =
                    (left.top() - right.top()).abs() < 1.0 && right.left() - left.right() < 4.0;
                if side_by_side && quiet(a) && quiet(b) {
                    let x = (left.right() + right.left()) / 2.0;
                    ui.painter()
                        .vline(x, (left.top() + 9.0)..=(left.bottom() - 9.0), line);
                }
            }
        }
        // Where the last row ends, to tell the tabs above it next frame.
        if let Some(bottom) = placed.iter().map(|(_, r)| r.bottom()).reduce(f32::max)
            && (bottom - self.tab_rows_bottom).abs() > 0.5
        {
            self.tab_rows_bottom = bottom;
            ui.ctx().request_repaint();
        }
        // A tab being dragged: a line where it would go; let go, it
        // moves there.
        if let (Some(from), Some(at)) = (dragged.or(dropped), ui.ctx().pointer_latest_pos()) {
            let slot = drop_slot(&placed, at);
            if dragged.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if let Some((_, x, rows)) = slot {
                    ui.painter().vline(
                        x,
                        rows,
                        egui::Stroke::new(3.0, ui.visuals().selection.bg_fill),
                    );
                }
            }
            if dropped.is_some()
                && let Some((to, _, _)) = slot
                && to != from
                && to != from + 1
            {
                actions.push(Action::MoveTab(from, to));
            }
        }
    }

    /// The current window's active tab: its panes, typing, pasting, and
    /// "send to all".
    /// How long each line of pasted text waits after its Enter
    /// (*Settings* › *Mouse*).
    fn paste_pause(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.prefs.mouse.paste_line_delay.into())
    }

    fn terminal_area(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let paste_pause = self.paste_pause();
        if self.tab().lock.is_some() {
            egui::CentralPanel::default().show(ui, |ui| self.locked_ui(ui));
            return;
        }
        // A file browser in use has the keys, as a dialog has.
        let modal = self.modal_open() || self.sftp_windows.iter().any(sftp::SftpBrowser::has_keys);
        // What was typed in the active pane, for "send to all".
        // Each pane draws in the font it asks for (loaded when first asked).
        for pane in &mut self.tabs[self.active_tab].panes {
            pane.view.family = self.fonts.family(&ctx, pane.view.font_name.as_deref());
            pane.view.mouse = self.prefs.mouse;
        }
        let mut typed: Option<Vec<u8>> = None;
        let mut pasted: Option<(usize, String)> = None;
        let broadcast = self.broadcast;
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let mark = broadcast_color();
            let tab = &mut self.tabs[self.active_tab];
            let area = ui.available_rect_before_wrap();
            let n = tab.panes.len();
            let gap = 4.0;
            // Under a window seen through there is nothing: the gaps between
            // panes are painted as the backgrounds are (in the colour drawn
            // under a solid window).
            let fill = theme::backdrop(egui::Color32::from_rgb(12, 12, 12));
            for strip in tab.layout.gaps(area, n, gap) {
                ui.painter().rect_filled(strip, 0.0, fill);
            }
            tab.find.prepare(&mut tab.panes, tab.active);
            // A pane dragged by its caption: (from, where the pointer is).
            let mut dragging: Option<(usize, egui::Pos2)> = None;
            let mut dropped: Option<usize> = None;
            for (i, pane) in tab.panes.iter_mut().enumerate() {
                let mut rect = tab.layout.rect(area, i, n, gap);
                let active = i == tab.active;
                // In a split tab each pane is captioned with its session.
                if n > 1 {
                    let caption =
                        egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), PANE_CAPTION));
                    let visuals = ui.visuals();
                    let (fill, text) = if active {
                        (theme::p().caption_active, theme::p().caption_active_text)
                    } else {
                        (visuals.faint_bg_color, visuals.weak_text_color())
                    };
                    ui.painter().rect_filled(caption, 0.0, fill);
                    // Its connection's status, as on tabs.
                    let mut left = caption.left() + 6.0;
                    if let Some(status) = Status::of(pane) {
                        let icon = egui::Rect::from_center_size(
                            egui::pos2(left + 6.0, caption.center().y),
                            egui::vec2(12.0, 12.0),
                        );
                        status.draw(&ui.painter().with_clip_rect(caption), icon);
                        left += 16.0;
                    }
                    ui.painter().with_clip_rect(caption).text(
                        egui::pos2(left, caption.center().y),
                        egui::Align2::LEFT_CENTER,
                        pane_name(pane),
                        egui::FontId::proportional(12.0),
                        text,
                    );
                    // Typing to all: every pane that gets the keys says so.
                    if broadcast && !pane.transport.is_closed() {
                        icons::paint_line(
                            &ui.painter().with_clip_rect(caption),
                            caption.right_center() - egui::vec2(6.0, 0.0),
                            egui::Align2::RIGHT_CENTER,
                            (icons::Icon::Broadcast, "typing to all"),
                            egui::FontId::proportional(11.0),
                            mark,
                        );
                    }
                    let grip = ui
                        .interact(
                            caption,
                            ui.make_persistent_id(("pane-caption", i)),
                            egui::Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text("Drag onto another pane to swap them");
                    if grip.clicked() && !active {
                        actions.push(Action::FocusPane(i));
                    }
                    if grip.dragged()
                        && let Some(at) = grip.interact_pointer_pos()
                    {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        dragging = Some((i, at));
                    }
                    if grip.drag_stopped() {
                        dropped = Some(i);
                    }
                    grip.context_menu(|ui| {
                        crate::theme::menu(ui);
                        let earlier = if tab.layout == Layout::Rows {
                            "Move Up"
                        } else {
                            "Move Left"
                        };
                        let later = if tab.layout == Layout::Rows {
                            "Move Down"
                        } else {
                            "Move Right"
                        };
                        if ui.add_enabled(i > 0, egui::Button::new(earlier)).clicked() {
                            actions.push(Action::SwapPanes(i, i - 1));
                            ui.close();
                        }
                        if ui
                            .add_enabled(i + 1 < n, egui::Button::new(later))
                            .clicked()
                        {
                            actions.push(Action::SwapPanes(i, i + 1));
                            ui.close();
                        }
                    });
                    rect.min.y += PANE_CAPTION;
                }
                let out = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        pane.view.show(ui, &mut pane.term, active && !modal)
                    })
                    .inner;
                // The pane with the keyboard is framed in blue; with "send to
                // all" every pane that gets the keys is.
                if n > 1 && (active || (broadcast && !pane.transport.is_closed())) {
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.0, mark),
                        egui::StrokeKind::Inside,
                    );
                }
                if out.clicked && !active {
                    actions.push(Action::FocusPane(i));
                }
                if let Some(text) = out.paste {
                    pasted = Some((i, text));
                }
                if let Some(text) = out.find {
                    if !active {
                        actions.push(Action::FocusPane(i));
                    }
                    actions.push(Action::Find(text));
                }
                if let Some(text) = out.highlight {
                    actions.push(Action::Highlight(i, text));
                }
                if out.send_break {
                    if !active {
                        actions.push(Action::FocusPane(i));
                    }
                    actions.push(Action::SendBreak);
                }
                if out.reset_terminal {
                    actions.push(Action::ResetTerminal(self.active_tab, Some(i)));
                }
                if let Some(what) = out.clear {
                    actions.push(Action::Clear(self.active_tab, i, what));
                }
                if out.resized.is_some() {
                    let size = pane.size();
                    tracing::debug!("{}: {}x{}", pane.title(), size.cols, size.rows);
                    match pane.transport.resize(pane.size()) {
                        Ok(()) | Err(TransportError::Closed) => {}
                        Err(e) => tracing::warn!("resize failed: {e}"),
                    }
                }
                if !out.input.is_empty() {
                    if pane.transport.is_closed() {
                        if active && out.input.contains(&b'\r') {
                            actions.push(Action::Reconnect);
                        } else if out.input.contains(&3) {
                            pane.cancel_retry();
                        }
                    } else {
                        pane.send_typed(&out.input, paste_pause);
                        if active {
                            typed = Some(out.input.clone());
                        }
                    }
                    ctx.request_repaint();
                }
            }
            // While a pane is dragged, the pane under the pointer lights up;
            // letting go there swaps the two.
            let target_at =
                |at: egui::Pos2| (0..n).find(|&j| tab.layout.rect(area, j, n, gap).contains(at));
            if let Some((from, at)) = dragging {
                if let Some(to) = target_at(at).filter(|&to| to != from) {
                    let target = tab.layout.rect(area, to, n, gap);
                    let blue = theme::p().primary_text;
                    ui.painter()
                        .rect_filled(target, 0.0, blue.gamma_multiply(0.18));
                    ui.painter().rect_stroke(
                        target,
                        0.0,
                        egui::Stroke::new(2.0, blue),
                        egui::StrokeKind::Inside,
                    );
                }
                let name = pane_name(&tab.panes[from]);
                icons::paint_line(
                    ui.painter(),
                    at + egui::vec2(14.0, 4.0),
                    egui::Align2::LEFT_TOP,
                    (icons::Icon::Swap, &name),
                    egui::FontId::proportional(13.0),
                    ui.visuals().strong_text_color(),
                );
            }
            if let Some(from) = dropped
                && let Some(at) = ctx.pointer_latest_pos()
                && let Some(to) = target_at(at)
                && to != from
            {
                actions.push(Action::SwapPanes(from, to));
            }
            let top = if n > 1 { PANE_CAPTION } else { 0.0 };
            match tab.find.ui(&ctx, area, top, &mut tab.panes, tab.active) {
                findbar::BarAction::None => {}
                findbar::BarAction::Closed => tab.panes[tab.active].view.focus(),
                findbar::BarAction::Highlight(panes) => {
                    actions.push(Action::HighlightSearch(panes));
                }
            }
        });

        if let Some((pane, text)) = pasted {
            let tab = &mut self.tabs[self.active_tab];
            tab.paste = Some(PasteConfirm {
                pane: tab.panes[pane].id,
                big: BigPaste::of(&text),
                text,
                keys_here: false,
            });
        }
        self.paste_dialog(&ctx);

        if self.broadcast
            && let Some(bytes) = typed
        {
            let tab = self.tab_mut();
            let source = tab.active;
            for (i, pane) in tab.panes.iter_mut().enumerate() {
                if i != source && !pane.transport.is_closed() {
                    pane.send(&bytes);
                }
            }
        }
    }

    /// Panes with a live connection to a session.
    /// How many file transfers run on `pane`'s connection (its SFTP and SCP
    /// windows').
    fn transfers_on(&self, pane: u64) -> usize {
        self.sftp_windows.iter().map(|w| w.running_on(pane)).sum()
    }

    /// Disconnects every pane of tab `t`.
    fn disconnect_tab(&mut self, t: usize) {
        for pane in &mut self.tabs[t].panes {
            pane.cancel_retry();
            let _ = pane.transport.close();
        }
    }

    fn open_sessions(&self) -> usize {
        self.tabs
            .iter()
            .flat_map(|t| &t.panes)
            .filter(|p| p.origin.is_some() && !p.transport.is_closed())
            .count()
    }

    /// Asks which parts of the configuration go in a backup.
    fn back_up(&mut self) {
        if self.config_dir.is_some() {
            self.backup_choice = Some(
                przmterm_session::bundle::Part::ALL
                    .into_iter()
                    .map(|p| (p, true))
                    .collect(),
            );
        }
    }

    /// Writes a backup of the chosen parts where the user chooses.
    fn write_backup(&mut self, parts: &[przmterm_session::bundle::Part]) {
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        let name = format!(
            "przmterm-backup-{}.{}",
            chrono::Local::now().format("%Y%m%d"),
            przmterm_session::bundle::EXTENSION
        );
        let Some(path) = rfd::FileDialog::new()
            .set_title("Back up PrzmTerm settings")
            .set_file_name(&name)
            .add_filter("PrzmTerm", &[przmterm_session::bundle::EXTENSION])
            .save_file()
        else {
            return;
        };
        self.notice = Some(
            match przmterm_session::bundle::backup_parts(&dir, parts)
                .and_then(|b| przmterm_session::bundle::write_bundle(&path, &b).map(|()| b))
            {
                Ok(b) => format!("Backed up {} file(s).", b.files.len()),
                Err(e) => format!("Backup failed: {e}"),
            },
        );
    }

    /// Reads the configuration again after a restore: what is in memory
    /// would otherwise be written back over what was restored.
    fn reload_config(&mut self, dir: &std::path::Path) {
        self.reload_sessions();
        self.reload_scripts();
        self.buttons = buttonbar::ButtonBarUi::load(Some(dir));
        self.shortcuts = keymap::Shortcuts::load(Some(dir));
        self.prefs = przmterm_session::preferences::Preferences::load(dir);
        self.sessions_hidden = !self.prefs.session_list.pinned;
        self.sessions_width = (self.prefs.session_list.width as f32).max(SESSIONS_NARROWEST);
        self.sessions_pinnings += 1;
        diagnostics::set_detailed(self.prefs.debug_log);
        // The vault file may have been replaced.
        self.vault.lock();
    }

    /// Which parts go in a backup, before choosing where it goes.
    fn backup_choice_ui(&mut self, ctx: &egui::Context, center: egui::Pos2, escape: bool) {
        let Some(choice) = &mut self.backup_choice else {
            return;
        };
        let mut answer = None;
        let shown = egui::Window::new("Back up")
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(center)
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                use przmterm_session::bundle::Part;
                let pal = theme::p();
                // The choice on a card: its heading, with All and None at
                // the right, then the parts in two columns by what they
                // are about.
                egui::Frame::new()
                    .fill(pal.bg_sidebar)
                    .stroke(egui::Stroke::new(1.0, pal.border_subtle))
                    .corner_radius(6)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Choose what goes in the backup:");
                            ui.add_space(24.0);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("None").clicked() {
                                        choice.iter_mut().for_each(|c| c.1 = false);
                                    }
                                    if ui.small_button("All").clicked() {
                                        choice.iter_mut().for_each(|c| c.1 = true);
                                    }
                                },
                            );
                        });
                        ui.add_space(8.0);
                        let sessions = [
                            Part::Sessions,
                            Part::Defaults,
                            Part::KnownHosts,
                            Part::Vault,
                        ];
                        let column =
                            |ui: &mut egui::Ui,
                             title: &str,
                             choice: &mut Vec<(Part, bool)>,
                             mine: &dyn Fn(Part) -> bool| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(title)
                                            .font(theme::caption_font())
                                            .color(pal.text_secondary),
                                    );
                                    ui.add_space(4.0);
                                    for (part, on) in choice.iter_mut().filter(|(p, _)| mine(*p)) {
                                        theme::checkbox(ui, on, part.label())
                                            .on_hover_text(part.about());
                                    }
                                });
                            };
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            column(ui, "SESSIONS", choice, &|p| sessions.contains(&p));
                            ui.add_space(28.0);
                            column(ui, "APP", choice, &|p| !sessions.contains(&p));
                        });
                    });
                ui.add_space(12.0);
                // What never goes in it, as a quiet note with a lock.
                ui.horizontal(|ui| {
                    crate::icons::label(ui, crate::icons::Icon::Lock, pal.text_secondary);
                    ui.weak("Passwords saved in the system keychain are never in it.");
                });
                ui.add_space(16.0);
                let any = choice.iter().any(|c| c.1);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled_ui(any, |ui| crate::widgets::primary_button(ui, "Back Up"))
                            .inner
                            .clicked()
                        {
                            answer = Some(true);
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                            answer = Some(false);
                        }
                    });
                });
            });
        crate::widgets::keep_focus_in(ctx, shown.as_ref());
        if let Some(go) = answer {
            let choice = self.backup_choice.take().unwrap_or_default();
            if go {
                let parts: Vec<_> = choice.iter().filter(|c| c.1).map(|c| c.0).collect();
                self.write_backup(&parts);
            }
        }
    }

    /// Exports a session or folder to a file to share.
    fn export(&mut self, path: &std::path::Path, name: &str) {
        let file_name = format!("{name}.{}", przmterm_session::bundle::EXTENSION);
        let Some(target) = rfd::FileDialog::new()
            .set_title("Export to a file")
            .set_file_name(&file_name)
            .add_filter("PrzmTerm", &[przmterm_session::bundle::EXTENSION])
            .save_file()
        else {
            return;
        };
        self.notice = Some(
            match przmterm_session::bundle::export(&[path.to_path_buf()])
                .and_then(|b| przmterm_session::bundle::write_bundle(&target, &b).map(|()| b))
            {
                Ok(b) => format!(
                    "Exported {} file(s). Passwords are not included.",
                    b.files.len()
                ),
                Err(e) => format!("Export failed: {e}"),
            },
        );
    }

    /// Shows the backup or export at `path` in *Restore backup* or *Import
    /// sessions*; nothing changes until the user says so there.
    fn open_bundle_file(&mut self, path: &std::path::Path) {
        match przmterm_session::bundle::read_bundle(path) {
            Ok(bundle) => {
                let folder = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Imported".into());
                let mut folder = format!("Imported {folder}");
                przmterm_session::strip_forbidden(&mut folder);
                let parts = bundle
                    .parts()
                    .into_iter()
                    .map(|(p, n)| (p, n, true))
                    .collect();
                self.bundle_dialog = Some((bundle, folder, parts));
            }
            Err(e) => self.notice = Some(format!("Cannot open the file: {e}")),
        }
    }

    /// *Next* in the Import window: reads the file and opens the step for
    /// its source; a file that cannot be read keeps the window open, saying
    /// why.
    fn import_next(&mut self, source: importstart::Source, path: &std::path::Path) {
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        let Some(mut start) = self.import_start.take() else {
            return;
        };
        // Another terminal's export or file, read as its program reads it.
        let parsed = source.program().map(|program| {
            przmterm_session::others::Found {
                program,
                version: None,
                location: przmterm_session::others::Location::Path(path.to_path_buf()),
                sessions: 0,
            }
            .read()
        });
        let error = match parsed {
            None => match przmterm_session::bundle::read_bundle(path) {
                Ok(_) => {
                    self.open_bundle_file(path);
                    None
                }
                Err(e) => Some(format!("Cannot open the file: {e}")),
            },
            Some(Ok(report)) if nothing_to_import(&report) => {
                Some("Nothing to import was found there.".to_string())
            }
            Some(Ok(report)) => {
                self.import_wizard = Some(importwizard::ImportWizard::new(
                    report,
                    &dir,
                    source.label(),
                ));
                None
            }
            Some(Err(e)) => Some(format!("Cannot import it: {e}")),
        };
        tracing::info!(
            "import from {}: {}",
            source.label(),
            error.as_deref().unwrap_or("read")
        );
        start.error = error;
        if start.error.is_some() {
            self.import_start = Some(start);
        } else {
            self.import_back = Some(start);
        }
    }

    /// *Import…* in a row of the other terminals' window: their sessions in
    /// the import wizard, or why not under the rows.
    fn import_other(&mut self, row: usize) {
        let (Some(dir), Some(others)) = (self.config_dir.clone(), self.others.as_mut()) else {
            return;
        };
        let Some(found) = others.found.get(row).cloned() else {
            return;
        };
        others.error = match found.read() {
            Ok(report) if nothing_to_import(&report) => {
                Some(format!("Nothing to import was found in {}.", found.title()))
            }
            Ok(report) => {
                self.import_wizard = Some(importwizard::ImportWizard::new(
                    report,
                    &dir,
                    found.program.name(),
                ));
                self.import_back = None;
                self.others_row = Some(row);
                None
            }
            Err(e) => Some(format!("Cannot read {}: {e}", found.title())),
        };
        tracing::info!(
            "import from {}: {}",
            found.title(),
            others.error.as_deref().unwrap_or("read")
        );
    }

    /// Back from the step after the Import window: the window again, as
    /// it was left.
    fn import_go_back(&mut self) {
        if let Some(start) = self.import_back.take() {
            self.import_start = Some(start);
        }
    }

    /// Writes what the import wizard chose and shows what happened.
    fn finish_import(
        &mut self,
        report: &przmterm_session::securecrt::Report,
        into: &str,
        existing: przmterm_session::securecrt::Existing,
    ) {
        use przmterm_session::securecrt;
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        let result = securecrt::write_with(&dir, into, report, existing).map(|w| {
            let place = if into.is_empty() {
                "at the top level".to_string()
            } else {
                format!("into the folder {into}")
            };
            let mut lines = Vec::new();
            if w.sessions > 0 {
                lines.push(format!("Imported {} session(s) {place}.", w.sessions));
            }
            if w.kept > 0 {
                lines.push(format!(
                    "{} session(s) were already here and were left as they were.",
                    w.kept
                ));
            }
            if w.keyword_sets > 0 {
                lines.push(format!(
                    "Imported {} keyword set(s). Sessions that use them \
                     highlight with them here too.",
                    w.keyword_sets
                ));
            }
            if w.buttons > 0 {
                lines.push(format!(
                    "Imported {} button(s) into {} button group(s).",
                    w.buttons,
                    report.button_groups.len()
                ));
            }
            if w.known_hosts > 0 {
                lines.push(format!(
                    "Added {} host key(s): those servers connect without asking.",
                    w.known_hosts
                ));
            }
            if lines.is_empty() {
                lines.push("Nothing new: everything chosen was already here.".into());
            }
            // A summary: how many, never which (the session list shows
            // those; the names go to the diagnostic log).
            let mut skipped = std::collections::BTreeMap::<&str, usize>::new();
            for (name, why) in &report.skipped {
                *skipped.entry(why.as_str()).or_default() += 1;
                tracing::info!("import: skipped {name}: {why}");
            }
            for (why, n) in skipped {
                lines.push(format!("{n} skipped: {why}."));
            }
            for line in &report.details {
                tracing::info!("import: {line}");
            }
            lines.extend(report.notes.iter().cloned());
            lines
        });
        let mut lines = result.unwrap_or_else(|e| vec![format!("Import failed: {e}")]);
        if !report.preferences.is_empty() {
            report.preferences.apply(&mut self.prefs);
            self.save_prefs();
            let set = report.preferences.lines();
            tracing::info!("import: options set: {}", set.join("; "));
            lines.push(format!("{} option(s) set, in Settings.", set.len()));
        }
        for line in &lines {
            tracing::info!("import: {line}");
        }
        self.import_result = Some(lines);
        self.reload_sessions();
        // Open sessions using an imported set highlight with it at once.
        let imported: Vec<String> = report
            .keyword_sets
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        self.reload_keyword_sets(&imported);
        // Imported button groups.
        let visible = self.buttons.visible;
        self.buttons = buttonbar::ButtonBarUi::load(Some(&dir));
        self.buttons.visible = visible;
    }

    /// The session editor and the delete confirmation.
    /// The Highlights window, while open.
    fn highlights_ui(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.highlights_dialog else {
            return;
        };
        let Some(pane) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == dialog.tab)
            .and_then(|t| t.panes.get_mut(dialog.pane))
        else {
            // Its session closed.
            self.highlights_dialog = None;
            return;
        };
        let sets = self
            .config_dir
            .as_deref()
            .map(przmterm_session::keyword_sets);
        let name = pane_name(pane);
        match dialog.show(ctx, &name, &mut pane.view.marks.highlights, sets.as_deref()) {
            highlights::Out::Open => {}
            highlights::Out::Close => {
                // Blank rows are left out.
                let rules: Vec<marks::Rule> = pane
                    .view
                    .marks
                    .highlights
                    .rules()
                    .iter()
                    .filter(|r| !r.text.is_empty())
                    .cloned()
                    .collect();
                pane.view.marks.highlights.set(rules);
                pane.view.focus();
                self.highlights_dialog = None;
            }
            highlights::Out::Save(set_name) => {
                let set = marks::to_keyword_set(pane.view.marks.highlights.rules());
                if let Some(dir) = &self.config_dir {
                    self.notice = Some(
                        match przmterm_session::write_keyword_set(dir, &set_name, &set) {
                            Ok(_) => format!(
                                "Saved as the keyword set {set_name}: choose it under \
                                 Keywords in a session's settings."
                            ),
                            Err(e) => format!("Could not save the keyword set: {e}"),
                        },
                    );
                }
            }
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let center = ctx.content_rect().center();
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
        self.group_dialogs(ctx, center, enter, escape);
        if let Some(request) = self.confirm_close.clone() {
            // The transfers that closing (or disconnecting) would stop.
            let panes: Vec<u64> = match &request {
                CloseRequest::Pane => vec![self.tab().pane().id],
                CloseRequest::Tabs(tabs) => tabs
                    .iter()
                    .filter_map(|&t| self.tabs.get(t))
                    .flat_map(|t| t.panes.iter().map(|p| p.id))
                    .collect(),
                CloseRequest::Disconnect(t) => self
                    .tabs
                    .get(*t)
                    .map(|t| t.panes.iter().map(|p| p.id).collect())
                    .unwrap_or_default(),
            };
            let moving: usize = panes.iter().map(|&p| self.transfers_on(p)).sum();
            let (title, text) = match &request {
                CloseRequest::Pane => (
                    "Close pane?".to_string(),
                    "This pane's session is connected. Closing the pane disconnects it."
                        .to_string(),
                ),
                CloseRequest::Disconnect(_) => (
                    "Disconnect?".to_string(),
                    "Disconnecting ends the tab's sessions.".to_string(),
                ),
                CloseRequest::Tabs(tabs) => {
                    let connected: usize = tabs
                        .iter()
                        .filter_map(|&t| self.tabs.get(t))
                        .map(Tab::connected)
                        .sum();
                    (
                        if tabs.len() == 1 {
                            "Close tab?".to_string()
                        } else {
                            format!("Close {} tabs?", tabs.len())
                        },
                        format!(
                            "{}. Closing disconnects {}.",
                            crate::widgets::connected_sessions(connected),
                            if connected == 1 { "it" } else { "them" }
                        ),
                    )
                }
            };
            let warn = (moving > 0).then(|| crate::widgets::transfers_stop(moving));
            let yes = if matches!(request, CloseRequest::Disconnect(_)) {
                "Disconnect"
            } else {
                "Close"
            };
            // Closing or disconnecting is what was just asked for (the ✕, a
            // menu, the shortcut): the keyboard starts on Close (Disconnect),
            // so Enter or Space confirms it.
            let mut answer = None;
            // Fixed in the middle, as the other questions: not moved.
            let shown = egui::Window::new(title)
                .pivot(egui::Align2::CENTER_CENTER)
                .title_frame(crate::theme::question_title(ctx))
                .order(egui::Order::Foreground)
                .fixed_pos(center)
                .movable(false)
                .collapsible(false)
                .resizable(false)
                .show_fit(ctx, |ui| {
                    // Sessions (and transfers) would end, not to be undone:
                    // red.
                    answer = crate::widgets::alert(
                        ui,
                        &text,
                        warn.as_deref(),
                        (yes, crate::widgets::Yes::Danger),
                        "Cancel",
                        false,
                        None,
                    )
                    .or(escape.then_some(false));
                });
            crate::widgets::keep_on_top(ctx, shown.as_ref());
            if let Some(yes) = answer {
                self.confirm_close = None;
                if yes {
                    match request {
                        CloseRequest::Pane => self.apply(Action::ClosePane, ctx),
                        CloseRequest::Disconnect(t) => {
                            if t < self.tabs.len() {
                                self.disconnect_tab(t);
                            }
                        }
                        CloseRequest::Tabs(tabs) => {
                            for t in tabs.into_iter().rev() {
                                if t < self.tabs.len() {
                                    self.apply(Action::CloseTab(t), ctx);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some((t, name)) = &mut self.tab_rename {
            let mut answer = None;
            egui::Window::new("Rename tab")
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(center)
                .collapsible(false)
                .resizable(false)
                .show_fit(ctx, |ui| {
                    ui.set_width(theme::DIALOG_WIDTH);
                    ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY))
                        .request_focus();
                    ui.weak(
                        "Only the tab changes; the session keeps its name. Left empty, the \
                         tab takes the session's name again.",
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::widgets::primary_button(ui, "OK").clicked() || enter {
                                answer = Some(true);
                            }
                            if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                                answer = Some(false);
                            }
                        });
                    });
                });
            if let Some(yes) = answer {
                let (t, name) = (*t, name.trim().to_string());
                if yes && let Some(tab) = self.tabs.get_mut(t) {
                    tab.name = (!name.is_empty()).then_some(name);
                }
                self.tab_rename = None;
            }
        }
        self.backup_choice_ui(ctx, center, escape);
        if let Some((bundle, folder, parts)) = &mut self.bundle_dialog {
            use przmterm_session::bundle::Kind;
            let summary = bundle.summary();
            let mut answer = None; // Some(true) go, Some(false) cancel
            let mut back = false;
            let can_go_back = self.import_back.is_some();
            egui::Window::new(match bundle.kind {
                Kind::Backup => "Restore backup",
                Kind::Export => "Import sessions",
            })
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(center)
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(format!(
                    "Made {} with PrzmTerm {}: {} session(s){}.",
                    bundle.created,
                    bundle.version,
                    summary.sessions,
                    if bundle.kind == Kind::Backup {
                        format!(
                            ", {} folder setting(s), {} keyword set(s), {} other file(s){}",
                            summary.folders,
                            summary.keyword_sets,
                            summary.other,
                            if summary.vault {
                                " and the password vault"
                            } else {
                                ""
                            }
                        )
                    } else {
                        String::new()
                    }
                ));
                match bundle.kind {
                    Kind::Backup => {
                        ui.add_space(6.0);
                        ui.label("Restore:");
                        for (part, n, on) in parts.iter_mut() {
                            let files = if *n == 1 {
                                "1 file".to_string()
                            } else {
                                format!("{n} files")
                            };
                            theme::checkbox(ui, on, format!("{} ({files})", part.label()))
                                .on_hover_text(part.about());
                        }
                        ui.add_space(4.0);
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "What is restored replaces the same files here. Your current \
                             settings, all of them, are saved first.",
                        );
                    }
                    Kind::Export => {
                        ui.horizontal(|ui| {
                            ui.label("Into the folder");
                            editor::name_field(ui, folder, "Imported", f32::INFINITY);
                        });
                        ui.weak("Nothing is replaced: a folder that exists gets a new (2).");
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let go = match bundle.kind {
                        Kind::Backup => "Restore",
                        Kind::Export => "Import",
                    };
                    let any = bundle.kind == Kind::Export || parts.iter().any(|p| p.2);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled_ui(any, |ui| crate::widgets::primary_button(ui, go))
                            .inner
                            .clicked()
                        {
                            answer = Some(true);
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                            answer = Some(false);
                        }
                        if can_go_back && crate::widgets::secondary_button(ui, "Back").clicked() {
                            back = true;
                        }
                    });
                });
            });
            if back {
                self.bundle_dialog = None;
                self.import_go_back();
            } else if let Some(go) = answer {
                self.import_back = None;
                let (bundle, folder, parts) = self.bundle_dialog.take().expect("dialog open");
                if go && let Some(dir) = self.config_dir.clone() {
                    let chosen: Vec<przmterm_session::bundle::Part> =
                        parts.iter().filter(|p| p.2).map(|p| p.0).collect();
                    let result = match bundle.kind {
                        Kind::Backup => przmterm_session::bundle::restore_parts(
                            &dir, &bundle, &chosen,
                        )
                        .map(|(n, _)| {
                            format!("Restored {n} file(s); the previous settings were kept.")
                        }),
                        Kind::Export => przmterm_session::bundle::import(&dir, &bundle, &folder)
                            .map(|(n, used)| {
                                format!("Imported {n} file(s) into the folder {used}.")
                            }),
                    };
                    self.notice = Some(result.unwrap_or_else(|e| format!("Failed: {e}")));
                    self.reload_config(&dir);
                }
            }
        }
        self.folder_dialog_ui(ctx, center, escape);
        self.about_ui(ctx);
        self.update_ui(ctx);
        self.settings_ui(ctx);
        self.diagnostics_ui(ctx);
        if let Some(dialog) = &mut self.split_dialog {
            let tabs = &self.tabs;
            dialog
                .others
                .retain(|&(t, p, _)| t < tabs.len() && p < tabs[t].panes.len());
            let mut answer = None; // Some(true) split, Some(false) cancel
            egui::Window::new(format!("Split: {}", dialog.layout.label().to_lowercase()))
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(center)
                .collapsible(false)
                .resizable(false)
                .show_fit(ctx, |ui| {
                    ui.label("Show next to this session:");
                    ui.add_space(4.0);
                    crate::theme::checkbox(ui, &mut dialog.shell, "A new PrzmTerm shell")
                        .on_hover_text("To connect to another host from there");
                    if !dialog.others.is_empty() {
                        ui.add_space(4.0);
                        ui.weak("Sessions open in other tabs:");
                    }
                    {
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for (t, p, picked) in &mut dialog.others {
                                    let pane = &self.tabs[*t].panes[*p];
                                    let state = if pane.transport.is_closed() {
                                        " (disconnected)"
                                    } else {
                                        ""
                                    };
                                    crate::theme::checkbox(
                                        ui,
                                        picked,
                                        format!("Tab {}: {}{state}", *t + 1, pane_name(pane)),
                                    );
                                }
                            });
                    }
                    ui.add_space(6.0);
                    let any = dialog.shell || dialog.others.iter().any(|o| o.2);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(any, egui::Button::new("Split"))
                                .on_disabled_hover_text("Choose what goes next to it")
                                .clicked()
                                || (enter && any)
                            {
                                answer = Some(true);
                            }
                            if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                                answer = Some(false);
                            }
                        });
                    });
                });
            if let Some(go) = answer {
                let dialog = self.split_dialog.take().expect("dialog open");
                if go {
                    self.apply(
                        Action::SplitWith {
                            layout: dialog.layout,
                            shell: dialog.shell,
                            others: dialog
                                .others
                                .iter()
                                .filter(|o| o.2)
                                .map(|&(t, p, _)| (t, p))
                                .collect(),
                        },
                        ctx,
                    );
                }
            }
        }
        if let (Some(editor), Some(dir)) = (&mut self.keymap_editor, self.config_dir.clone()) {
            let buttons = self.buttons.ids();
            let vault_names = self.vault.names();
            let result = editor.show(ctx, &dir, &buttons, vault_names.as_deref());
            if std::mem::take(&mut editor.unlock_request) {
                self.vault
                    .ask_unlock("Unlock the vault to list its entries.".into());
                self.master_for = Some(MasterFor::Keymap);
            }
            if std::mem::take(&mut editor.master_request) {
                if przmterm_session::vault::vault_path(&dir).is_file() {
                    self.vault.ask_master(
                        "This shortcut types from the vault: enter the master password to change it."
                            .into(),
                    );
                    self.master_for = Some(MasterFor::Keymap);
                } else {
                    editor.master_given();
                }
            }
            if let keymap::KeymapResult::Closed = result {
                self.keymap_editor = None;
                self.shortcuts = keymap::Shortcuts::load(Some(&dir));
            }
        }
        if let Some(dialog) = &mut self.transfer_dialog {
            match dialog.show(ctx) {
                transfer::Answer::Open => {}
                transfer::Answer::Cancel => self.transfer_dialog = None,
                transfer::Answer::Start(start) => {
                    let t = dialog.tab;
                    self.transfer_dialog = None;
                    let ctx2 = ctx.clone();
                    let waker: Waker = Arc::new(move || ctx2.request_repaint());
                    if let Some(tab) = self.tabs.get_mut(t) {
                        tab.pane_mut().begin(start, waker);
                    }
                }
            }
        }
        // Files dropped outside every SFTP window go to the newest one.
        let last = self.sftp_windows.len().saturating_sub(1);
        let mut i = 0;
        self.sftp_windows.retain_mut(|w| {
            let keep = w.show(ctx, i == last);
            i += 1;
            keep
        });
        if let Some(guide) = &mut self.script_guide {
            let answer = guide.show(ctx);
            if !answer.open {
                self.script_guide = None;
            }
            if let Some((name, source)) = answer.edit {
                let root = self.scripts.dir.clone();
                self.open_script_editor(Ok(scripteditor::ScriptEditor::new(&root, &name, &source)));
            }
        }
        self.script_windows(ctx);
        if let Some(prompt) = self.script_prompts.front_mut() {
            let mut answer = None; // Some(true) ok, Some(false) cancel
            egui::Window::new(format!("Script {}", prompt.script))
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(center)
                .collapsible(false)
                .resizable(false)
                .show_fit(ctx, |ui| {
                    ui.set_width(theme::DIALOG_WIDTH);
                    ui.label(&prompt.question);
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut prompt.answer)
                            .password(prompt.secret)
                            .desired_width(f32::INFINITY),
                    );
                    if !prompt.focused {
                        if field.has_focus() {
                            prompt.focused = true;
                        } else {
                            field.request_focus();
                        }
                    }
                    if field.lost_focus() && enter {
                        answer = Some(true);
                    }
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::widgets::primary_button(ui, "OK").clicked() {
                                answer = Some(true);
                            }
                            if ui
                                .button("Stop script")
                                .on_hover_text("Cancel the question and stop the script")
                                .clicked()
                                || escape
                            {
                                answer = Some(false);
                            }
                        });
                    });
                });
            if let Some(ok) = answer {
                let prompt = self.script_prompts.pop_front().expect("prompt open");
                let _ = prompt.reply.send(ok.then(|| prompt.answer.clone()));
            }
        }
        if let Some(FontDialog { tab: t, before }) = self.font_dialog.clone() {
            // Esc or Cancel puts the panes back as they were.
            let mut close = escape;
            let mut revert = escape;
            let mut save = false;
            let mut reload = false;
            let families = self.fonts.families().cloned();
            if let Some(tab) = self.tabs.get_mut(t) {
                let view = &tab.pane().view;
                let (mut size, mut name, mut cursor, mut blink, mut color) = (
                    view.font_size,
                    view.font_name.clone(),
                    view.cursor,
                    view.cursor_blink,
                    view.cursor_color,
                );
                let (mut background, mut foreground) = (view.background, view.foreground);
                let mut ink = view.ink();
                let saved_to = tab
                    .pane()
                    .origin
                    .as_ref()
                    .filter(|s| s.path.is_file())
                    .map(|s| s.name.clone());
                egui::Window::new("Font, colors and cursor")
                    .pivot(egui::Align2::CENTER_CENTER)
                    .default_pos(center)
                    .collapsible(false)
                    .resizable(false)
                    .show_fit(ctx, |ui| {
                        crate::widgets::section_header(ui, "Font", |_| {});
                        egui::Grid::new("font-dialog-font")
                            .num_columns(2)
                            .min_col_width(60.0)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Family");
                                font_picker(ui, "font-dialog-family", &mut name, families.as_ref());
                                ui.end_row();
                                ui.label("Size");
                                let mut points = size as u16;
                                ui.add(
                                    egui::Slider::new(&mut points, przmterm_session::FONT_SIZES)
                                        .suffix(" pt"),
                                );
                                size = f32::from(points);
                                ui.end_row();
                            });
                        crate::widgets::section_header(ui, "Colors", |_| {});
                        egui::Grid::new("font-dialog-colors")
                            .num_columns(2)
                            .min_col_width(60.0)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Background");
                                if crate::colorpick::button(ui, &mut ink.bg).changed() {
                                    background = Some(ink.bg);
                                }
                                ui.end_row();
                                ui.label("Text");
                                if crate::colorpick::button(ui, &mut ink.fg).changed() {
                                    foreground = Some(ink.fg);
                                }
                                ui.end_row();
                                ui.label("");
                                editor::color_sample(ui, ink.bg, ink.fg);
                                ui.end_row();
                            });
                        crate::widgets::section_header(ui, "Cursor", |_| {});
                        egui::Grid::new("font-dialog-cursor")
                            .num_columns(2)
                            .min_col_width(60.0)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Shape");
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    for shape in przmterm_session::CursorShape::ALL {
                                        if theme::radio(ui, cursor == shape, cursor_label(shape))
                                            .clicked()
                                        {
                                            cursor = shape;
                                        }
                                    }
                                });
                                ui.end_row();
                                ui.label("Color");
                                ui.horizontal(|ui| {
                                    let shown = tab.pane().view.cursor_color();
                                    let mut rgb = [shown.r(), shown.g(), shown.b()];
                                    if crate::colorpick::button(ui, &mut rgb).changed() {
                                        color = Some(rgb);
                                    }
                                });
                                ui.end_row();
                                ui.label("");
                                theme::checkbox(ui, &mut blink, "Blinking cursor");
                                ui.end_row();
                            });
                        ui.add_space(4.0);
                        ui.weak(match &saved_to {
                            Some(name) => format!(
                                "Changes show at once. Apply keeps them in this tab; \
                                 Save keeps them for {name} too."
                            ),
                            None => "Changes show at once. Apply keeps them in this tab.".into(),
                        });
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if saved_to.is_some()
                                        && ui
                                            .button("Save")
                                            .on_hover_text("Keep them in the session's settings")
                                            .clicked()
                                    {
                                        save = true;
                                        close = true;
                                    }
                                    if ui
                                        .button("Apply")
                                        .on_hover_text("Keep them in this tab, until it closes")
                                        .clicked()
                                    {
                                        close = true;
                                    }
                                    if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                                        close = true;
                                        revert = true;
                                    }
                                },
                            );
                        });
                    });
                if revert {
                    for (pane, look) in tab.panes.iter_mut().zip(&before) {
                        pane.view.set_look(look);
                    }
                } else {
                    for pane in &mut tab.panes {
                        pane.view.font_size = size;
                        pane.view.zoom_base = None;
                        pane.view.font_name = name.clone();
                        pane.view.cursor = cursor;
                        pane.view.cursor_blink = blink;
                        pane.view.cursor_color = color;
                        pane.view.background = background;
                        pane.view.foreground = foreground;
                    }
                }
                if save && let Some(session) = tab.pane_mut().origin.as_mut() {
                    let result = przmterm_session::update_session_file(&session.path, |s| {
                        s.terminal.font = Some(name.clone().unwrap_or_default());
                        s.terminal.font_size = Some(size as u16);
                        s.terminal.cursor = Some(cursor);
                        s.terminal.cursor_blink = Some(blink);
                        s.terminal.cursor_color =
                            Some(color.map(przmterm_session::color_text).unwrap_or_default());
                        s.terminal.background = background.map(przmterm_session::color_text);
                        s.terminal.foreground = foreground.map(przmterm_session::color_text);
                    });
                    match result {
                        Ok(()) => {
                            session.font = name.clone();
                            session.font_size = size as u16;
                            session.cursor = cursor;
                            session.cursor_blink = blink;
                            session.cursor_color = color;
                            session.background = background;
                            session.foreground = foreground;
                            self.notice = Some(format!(
                                "Font, colors and cursor saved for {}.",
                                session.name
                            ));
                            reload = true;
                        }
                        Err(e) => self.notice = Some(format!("Could not save: {e}")),
                    }
                }
            } else {
                close = true;
            }
            if close {
                self.font_dialog = None;
            }
            if reload {
                self.reload_sessions();
            }
        }
        if self.confirm_quit {
            let n = self.open_sessions();
            // File transfers still running: they stop too, said, and the
            // keyboard starts on Cancel.
            let moving: usize = self
                .sftp_windows
                .iter()
                .map(sftp::SftpBrowser::running_any)
                .sum();
            let mut answer = None;
            // Held in the middle, as About: it cannot be moved.
            let shown = egui::Window::new("Quit PrzmTerm?")
                .title_frame(crate::theme::question_title(ctx))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .movable(false)
                .collapsible(false)
                .resizable(false)
                .show_fit(ctx, |ui| {
                    let note = (moving > 0).then(|| crate::widgets::transfers_stop(moving));
                    answer = crate::widgets::alert(
                        ui,
                        &format!(
                            "{}. Quitting disconnects {}.",
                            crate::widgets::connected_sessions(n),
                            if n == 1 { "it" } else { "them" }
                        ),
                        note.as_deref(),
                        ("Quit", crate::widgets::Yes::Danger),
                        "Cancel",
                        false,
                        None,
                    )
                    .or(ctx
                        .input(|i| i.key_pressed(egui::Key::Escape))
                        .then_some(false));
                });
            crate::widgets::keep_on_top(ctx, shown.as_ref());
            match answer {
                Some(true) => {
                    self.confirm_quit = false;
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Some(false) => self.confirm_quit = false,
                None => {}
            }
        }
        if self.confirm_broadcast {
            let n = self.tab().panes.len();
            let mut answer = None;
            let shown = egui::Window::new("Send to all sessions in this tab?")
                .title_frame(crate::theme::question_title(ctx))
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::CENTER_CENTER)
                .fixed_pos(ctx.content_rect().center())
                .movable(false)
                .collapsible(false)
                .resizable(false)
                .show_fit(ctx, |ui| {
                    // Reversible (it is turned off as it was turned on): the
                    // accent, and the keyboard on it.
                    answer = crate::widgets::alert(
                        ui,
                        &format!(
                            "Everything you type goes to all {n} sessions in this tab until \
                             you turn it off."
                        ),
                        Some("Check that each pane is where the commands should run."),
                        ("Turn on", crate::widgets::Yes::Primary),
                        "Cancel",
                        false,
                        None,
                    )
                    .or(ctx
                        .input(|i| i.key_pressed(egui::Key::Escape))
                        .then_some(false));
                });
            crate::widgets::keep_on_top(ctx, shown.as_ref());
            if let Some(on) = answer {
                self.broadcast = on;
                self.confirm_broadcast = false;
            }
        }
        self.highlights_ui(ctx);
        // Keyword sets changed in the session settings.
        let changes = self
            .editor
            .as_mut()
            .map(|e| e.take_keyword_changes())
            .unwrap_or_default();
        self.keyword_sets_changed(&changes);
        if let Some(editor) = &mut self.editor {
            editor.vault_names = self.vault.names();
            if editor.font_families.is_none() {
                editor.font_families = self.fonts.families().cloned();
            }
            // While the vault is locked its names are hidden: offer the ones
            // the sessions use (read once per editor).
            if editor.known_vault_names.is_none() {
                editor.known_vault_names = Some(
                    self.config_dir
                        .as_deref()
                        .map(przmterm_session::vault::names_in_use)
                        .unwrap_or_default(),
                );
            }
            if editor.take_unlock_request() {
                self.vault
                    .ask_unlock("Unlock the vault to list its entries.".into());
            }
            if editor.take_vault_request() {
                self.vault.open_window();
            }
        }
        if let Some(wizard) = &mut self.import_wizard {
            match wizard.show(ctx) {
                importwizard::WizardResult::Open => {}
                importwizard::WizardResult::Cancel => {
                    self.import_wizard = None;
                    self.import_back = None;
                    self.others_row = None;
                }
                importwizard::WizardResult::Back => {
                    self.import_wizard = None;
                    self.others_row = None;
                    self.import_go_back();
                }
                importwizard::WizardResult::Import(report, into, existing) => {
                    self.import_wizard = None;
                    self.import_back = None;
                    if let (Some(row), Some(others)) = (self.others_row.take(), &mut self.others) {
                        others.imported[row] = true;
                    }
                    self.finish_import(&report, &into, existing);
                }
            }
        }
        if let Some(start) = &mut self.import_start {
            match start.show(ctx) {
                importstart::StartResult::Open => {}
                importstart::StartResult::Cancel => self.import_start = None,
                // A folder: what it holds of that program, found in the
                // background and listed (a backup or a synced copy).
                importstart::StartResult::Next(source, path)
                    if path.is_dir()
                        && let Some(program) = source.program() =>
                {
                    if let Some(start) = self.import_start.take() {
                        tracing::info!("import from {}: looking in a folder", source.label());
                        self.others = Some(othersfind::OthersWindow::search_in(
                            ctx, program, path, start,
                        ));
                    }
                }
                importstart::StartResult::Next(source, path) => self.import_next(source, &path),
                importstart::StartResult::Others => {
                    self.import_start = None;
                    self.others = Some(othersfind::OthersWindow::search(ctx, false));
                }
            }
        }
        let mut checked = false;
        let mut only_one = false;
        if let Some(others) = &mut self.others
            && others.poll().is_some()
        {
            if others.automatic {
                // Offered once: nothing found is an answer too.
                checked = true;
                if others.found.is_empty() {
                    self.others = None;
                }
            } else if others.folder.is_some() && others.found.len() == 1 {
                // One place in the folder: straight to its sessions.
                only_one = true;
            }
        }
        if only_one {
            self.import_other(0);
        }
        if checked {
            self.prefs.others_checked = true;
            self.save_prefs();
        }
        if self.import_wizard.is_none()
            && let Some(others) = &mut self.others
            && !others.embedded
            && !(others.automatic && others.searching())
        {
            match others.show(ctx) {
                othersfind::OthersResult::Open => {}
                othersfind::OthersResult::Close => self.others = None,
                othersfind::OthersResult::Import(row) => self.import_other(row),
                othersfind::OthersResult::Back => {
                    self.import_start = self.others.take().and_then(|o| o.back_to);
                }
            }
        }
        self.setup_ui(ctx);
        if let Some(lines) = &self.import_result {
            let mut close =
                ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape));
            egui::Window::new("Import")
                .id(theme::reopen_id(ctx, egui::Id::unique("import-result")))
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center())
                .collapsible(false)
                .resizable(false)
                .show_fit(ctx, |ui| {
                    // A fixed width: the lines wrap to it.
                    ui.set_width(theme::dialog_width(ui, 460.0));
                    for (i, line) in lines.iter().enumerate() {
                        if i == 0 {
                            ui.label(egui::RichText::new(line).strong());
                        } else {
                            ui.label(line);
                        }
                        ui.add_space(4.0);
                    }
                    ui.add_space(4.0);
                    close |= crate::widgets::primary_button(ui, "OK").clicked();
                });
            if close {
                self.import_result = None;
            }
        }
        if let (Some(editor), Some(dir)) = (&mut self.editor, self.config_dir.clone()) {
            let result = editor.show(ctx, &dir, &self.sessions.root, !self.vault.modal());
            // Sets saved with the settings, before the form goes.
            let changes = editor.take_keyword_changes();
            self.keyword_sets_changed(&changes);
            match result {
                EditorResult::Open => {}
                EditorResult::Cancel => self.editor = None,
                EditorResult::Saved(name) => {
                    tracing::info!("settings saved: {name}");
                    self.editor = None;
                    let reconnect = self.reload_sessions();
                    self.notice = Some(if reconnect.is_empty() {
                        format!("Saved {name}.")
                    } else {
                        format!(
                            "Saved {name}. Open sessions use the changes now; the connection \
                             settings of {} take effect when it reconnects.",
                            reconnect.join(", ")
                        )
                    });
                }
            }
        }

        if let Some(dialog) = &mut self.name_dialog {
            let mut close = false;
            let mut done: Option<String> = None;
            // A script folder renamed: from where to where.
            let mut renamed: Option<(PathBuf, PathBuf)> = None;
            let scripts_root = self.scripts.dir.clone();
            egui::Window::new(dialog.title)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center())
                .collapsible(false)
                .resizable(false)
                .show_fit(ctx, |ui| {
                    ui.set_width(360.0);
                    let edit =
                        editor::name_field(ui, &mut dialog.value, "Folder name", f32::INFINITY);
                    edit.request_focus();
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    if !dialog.rename {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Color");
                            if let Some(color) = theme::color_swatches(
                                ui,
                                &theme::LIST_COLORS,
                                dialog.color.as_deref(),
                            ) {
                                dialog.color = color;
                            }
                        });
                    }
                    if let Some(err) = &dialog.error {
                        ui.colored_label(ui.visuals().error_fg_color, err);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::widgets::primary_button(ui, "OK").clicked() || enter {
                                let result = if dialog.rename {
                                    przmterm_session::rename_folder(&dialog.dir, &dialog.value)
                                } else {
                                    let scripts_root = dialog.scripts.then_some(&scripts_root);
                                    przmterm_session::create_folder(&dialog.dir, &dialog.value)
                                        .and_then(|dir| {
                                            match (&dialog.color, scripts_root) {
                                                (Some(color), Some(root)) => {
                                                    przmterm_session::scripts::set_color(
                                                        root,
                                                        &dir,
                                                        Some(color),
                                                    )
                                                }
                                                (Some(color), None) => {
                                                    przmterm_session::set_folder_color(
                                                        &dir,
                                                        Some(color),
                                                    )
                                                }
                                                (None, _) => Ok(()),
                                            }
                                            .map(|()| dir)
                                        })
                                };
                                match result {
                                    Ok(dir) => {
                                        if dialog.rename && dialog.scripts && dir != dialog.dir {
                                            renamed = Some((dialog.dir.clone(), dir));
                                        }
                                        done = Some(dialog.value.trim().to_string());
                                    }
                                    Err(e) => dialog.error = Some(e.to_string()),
                                }
                            }
                            if crate::widgets::secondary_button(ui, "Cancel").clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape))
                            {
                                close = true;
                            }
                        });
                    });
                });
            if let Some(name) = done {
                self.notice = Some(format!("Folder {name} saved."));
                if self.name_dialog.as_ref().is_some_and(|d| d.scripts) {
                    if let Some((old, new)) = renamed {
                        self.script_moved(&old, &new);
                    }
                    self.reload_scripts();
                } else {
                    self.reload_sessions();
                }
                close = true;
            }
            if close {
                self.name_dialog = None;
            }
        }

        if let Some(deletion) = self.confirm_delete.clone() {
            let names: Vec<String> = match &deletion {
                Deletion::Many {
                    sessions, folders, ..
                } => folders
                    .iter()
                    .map(|(_, name, _)| format!("{name} (folder)"))
                    .chain(sessions.iter().map(|s| s.name.clone()))
                    .collect(),
                Deletion::Session(_) | Deletion::Folder { .. } => Vec::new(),
            };
            let many_title = format!("Delete {} items", names.len());
            let question = match &deletion {
                Deletion::Session(s) => crate::widgets::ConfirmDelete::new(
                    "Delete session",
                    "This session will be deleted:",
                    crate::widgets::Target::One {
                        name: &s.name,
                        mono: false,
                    },
                ),
                Deletion::Folder { name, .. } => crate::widgets::ConfirmDelete::new(
                    "Delete folder",
                    "This folder will be deleted:",
                    crate::widgets::Target::One { name, mono: false },
                ),
                Deletion::Many { .. } => crate::widgets::ConfirmDelete::new(
                    &many_title,
                    "These items will be deleted:",
                    crate::widgets::Target::Many {
                        names: &names,
                        mono: false,
                    },
                ),
            };
            // Where kept sessions go: the folder above, or the top level.
            let above = match &deletion {
                Deletion::Folder { dir, .. } => dir
                    .parent()
                    .filter(|p| {
                        self.config_dir
                            .as_ref()
                            .is_none_or(|c| *p != c.join(przmterm_session::SESSIONS_DIR))
                    })
                    .and_then(|p| p.file_name())
                    .map_or("the top level".to_string(), |n| {
                        format!("“{}”", n.to_string_lossy())
                    }),
                Deletion::Session(_) | Deletion::Many { .. } => String::new(),
            };
            let escape = ctx.input(|i| i.key_pressed(Key::Escape));
            let confirm = &mut self.confirm_delete;
            let answer = question.show(ctx, egui::Id::unique("delete-sessions"), escape, |ui| {
                // How many sessions go with a folder is beside its Keep box;
                // ticking it changes no words, so nothing moves.
                if let Some(Deletion::Folder { sessions, keep, .. }) = confirm
                    && *sessions > 0
                {
                    ui.add_space(8.0);
                    let what = if *sessions == 1 {
                        "Keep the session in it".to_string()
                    } else {
                        format!("Keep the {sessions} sessions in it")
                    };
                    ui.horizontal(|ui| {
                        theme::checkbox(ui, keep, what);
                        crate::widgets::help_icon(
                            ui,
                            &if *keep {
                                format!(
                                    "They move up to {above}, with the folder's settings, \
                                     and its subfolders with them."
                                )
                            } else {
                                "They are deleted with the folder.".to_string()
                            },
                        );
                    });
                }
                if let Some(Deletion::Many { folders, keep, .. }) = confirm {
                    let inside: usize = folders.iter().map(|(_, _, n)| n).sum();
                    if inside > 0 {
                        ui.add_space(8.0);
                        let what = if inside == 1 {
                            "Keep the session in the folders".to_string()
                        } else {
                            format!("Keep the {inside} sessions in the folders")
                        };
                        ui.horizontal(|ui| {
                            theme::checkbox(ui, keep, what);
                            crate::widgets::help_icon(
                                ui,
                                if *keep {
                                    "They move up a level, with their folder's settings, \
                                     and its subfolders with them."
                                } else {
                                    "They are deleted with the folders."
                                },
                            );
                        });
                    }
                }
            });
            if answer == Some(true) {
                let forget = self.passwords_to_forget(&deletion);
                let result = match &deletion {
                    Deletion::Session(s) => std::fs::remove_file(&s.path)
                        .map(|_| s.name.clone())
                        .map_err(|e| e.to_string()),
                    Deletion::Folder {
                        dir,
                        name,
                        keep,
                        sessions,
                    } if *keep && *sessions > 0 => przmterm_session::dissolve_folder(dir)
                        .map(|done| format!("{name}; its sessions moved up{}", done.renames()))
                        .map_err(|e| e.to_string()),
                    Deletion::Folder { dir, name, .. } => przmterm_session::delete_folder(dir)
                        .map(|_| name.clone())
                        .map_err(|e| e.to_string()),
                    Deletion::Many {
                        sessions,
                        folders,
                        keep,
                    } => delete_many(sessions, folders, *keep),
                };
                if result.is_ok() {
                    self.unnote_logins(&forget);
                    forget_passwords(forget);
                }
                self.notice = Some(match result {
                    Ok(name) => format!("Deleted {name}."),
                    Err(e) => format!("Cannot delete: {e}"),
                });
                self.reload_sessions();
            }
            if answer.is_some() {
                self.confirm_delete = None;
            }
        }
    }
}

/// Draws the session tree, collecting what the user picked.
/// The right-click menu of a tab.
/// A group's label before its tabs: click or right-click for what the
/// group can do.
/// How much of the last row the tabs take when each is `w` wide in rows
/// `room` wide, `items` being group labels' widths (Some) and tabs (None)
/// in order, laid out as the tab bar does (a label goes to the next row
/// with its first tab when they do not both fit).
fn last_row_used(items: &[Option<f32>], w: f32, room: f32, gap: f32) -> f32 {
    let mut x = 0.0;
    for (i, item) in items.iter().enumerate() {
        let size = item.unwrap_or(w);
        let needed = match item {
            Some(label) if items.get(i + 1).is_some_and(Option::is_none) => label + gap + w,
            _ => size,
        };
        if x > 0.0 && x + needed > room {
            x = 0.0;
        }
        x += size + gap;
    }
    x
}

/// How wide a group's label is.
fn group_label_width(ui: &egui::Ui, name: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text = ui
        .painter()
        .layout_no_wrap(name.to_string(), font, egui::Color32::WHITE)
        .size()
        .x;
    text + 2.0 * ui.spacing().button_padding.x
}

/// A group's label: a pill in its colour, as tall as a tab so it lines up
/// with the tabs wherever it falls in a row.
fn group_label(ui: &mut egui::Ui, group: &Group, actions: &mut Vec<Action>) {
    let width = group_label_width(ui, &group.name);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let pill = egui::Rect::from_center_size(rect.center(), egui::vec2(width, 20.0));
        let fill = if response.hovered() {
            group.color.gamma_multiply(1.15)
        } else {
            group.color
        };
        ui.painter().rect_filled(pill, 9, fill);
        let font = egui::TextStyle::Button.resolve(ui.style());
        ui.painter().text(
            pill.center(),
            egui::Align2::CENTER_CENTER,
            &group.name,
            font,
            theme::p().on_warning,
        );
    }
    let response = response.on_hover_text("Tab group: click for its commands");
    let mut menu = |ui: &mut egui::Ui| {
        let mut item = |ui: &mut egui::Ui, text: &str, action: Action| {
            if ui.button(text).clicked() {
                actions.push(action);
                ui.close();
            }
        };
        item(ui, "Send Command to Group", Action::SendToGroup(group.id));
        item(ui, "Rename Group", Action::RenameGroup(group.id));
        ui.separator();
        item(ui, "Ungroup", Action::Ungroup(group.id));
        item(ui, "Close Group", Action::CloseGroup(group.id));
    };
    egui::Popup::menu(&response).show(|ui| {
        crate::theme::compact_menu(ui);
        menu(ui)
    });
}

fn tab_menu(
    ui: &mut egui::Ui,
    tabs: &[Tab],
    groups: &[Group],
    i: usize,
    (active, broadcast): (usize, bool),
    keys: &dyn Fn(&str) -> String,
    actions: &mut Vec<Action>,
) {
    let tab = &tabs[i];
    let has_session = tab.panes.iter().any(|p| p.origin.is_some());
    let any_closed = tab
        .panes
        .iter()
        .any(|p| p.origin.is_some() && p.transport.is_closed());
    // An entry, with the keys of its keyboard command when it has one.
    let mut item = |ui: &mut egui::Ui, enabled: bool, text: &str, key: &str, action: Action| {
        let button = egui::Button::new(text).shortcut_text(if key.is_empty() {
            String::new()
        } else {
            keys(key)
        });
        if ui.add_enabled(enabled, button).clicked() {
            actions.push(action);
            ui.close();
        }
    };

    // The connection.
    item(
        ui,
        any_closed,
        "Reconnect",
        "reconnect",
        Action::ReconnectTab(i),
    );
    item(
        ui,
        tab.connected() > 0,
        "Disconnect",
        "disconnect",
        Action::DisconnectTab(i),
    );
    item(
        ui,
        has_session,
        "Clone Session",
        "clone_session",
        Action::CloneTab(i),
    );
    let quick = tab
        .pane()
        .origin
        .as_ref()
        .is_some_and(|s| s.path.as_os_str().is_empty());
    item(
        ui,
        has_session,
        if quick {
            "Save Session"
        } else {
            "Session Settings"
        },
        "",
        Action::SessionOptions(i),
    );
    ui.separator();

    // The tab itself.
    // Renamed to nothing, a tab takes its session's name again.
    item(ui, true, "Rename", "", Action::RenameTab(i));
    item(
        ui,
        tab.lock.is_none(),
        "Lock",
        "lock_tab",
        Action::LockTab(i),
    );
    item(ui, true, "Font, Colors and Cursor", "", Action::FontTab(i));
    // Also here: with the right button pasting, the terminal has no menu.
    item(
        ui,
        true,
        "Reset Terminal",
        "reset_terminal",
        Action::ResetTerminal(i, None),
    );
    ui.separator();

    // A script running, and the files. Run Script (Tools) and the Script
    // Guide (Help) are in the menu bar: this menu stays shorter than a
    // terminal.
    if let Some(name) = tab.pane().script_name() {
        item(
            ui,
            true,
            &format!("Stop Script {name}"),
            "stop_script",
            Action::StopScript(i),
        );
    }
    let ssh_live = tab
        .pane()
        .origin
        .as_ref()
        .is_some_and(|s| s.protocol == przmterm_core::Protocol::Ssh)
        && !tab.pane().transport.is_closed();
    let shell = tab
        .pane()
        .origin
        .as_ref()
        .and_then(|s| s.scp_shell.as_deref());
    match browser_menu(ui, ssh_live, shell) {
        Some(true) => actions.push(Action::OpenScp(i)),
        Some(false) => actions.push(Action::OpenSftp(i)),
        None => {}
    }
    ui.separator();

    // Panes, groups and windows. The other tabs are those of the same
    // window.
    let window = tab.window;
    let same: Vec<usize> = (0..tabs.len())
        .filter(|&n| tabs[n].window == window)
        .collect();
    let mut item = |ui: &mut egui::Ui, enabled: bool, text: &str, key: &str, action: Action| {
        let button = egui::Button::new(text).shortcut_text(if key.is_empty() {
            String::new()
        } else {
            keys(key)
        });
        if ui.add_enabled(enabled, button).clicked() {
            actions.push(action);
            ui.close();
        }
    };
    item(
        ui,
        tab.panes.len() > 1,
        "Separate Panes into Tabs",
        "separate_panes",
        Action::SeparateAll(i),
    );
    // Typing into every pane of this tab: only for split tabs.
    let mut send_to_tab = false;
    let split = tab.panes.len() > 1;
    let on = broadcast && i == active;
    if ui
        .add_enabled(
            split,
            egui::Button::selectable(on, "Send Commands to This Tab"),
        )
        .on_disabled_hover_text("Split the tab first (the split icons at the top right)")
        .clicked()
    {
        send_to_tab = true;
        ui.close();
    }
    crate::theme::menu_button(ui, "Group", |ui| {
        crate::theme::menu(ui);
        item(ui, true, "New Group", "", Action::NewGroup(vec![i]));
        for g in groups {
            let here = same.iter().any(|&n| tabs[n].group == Some(g.id));
            if here && tab.group != Some(g.id) {
                item(
                    ui,
                    true,
                    &format!("Add to {}", g.name),
                    "",
                    Action::SetGroup(i, Some(g.id)),
                );
            }
        }
        item(
            ui,
            tab.group.is_some(),
            "Remove from Group",
            "",
            Action::SetGroup(i, None),
        );
    });
    crate::theme::menu_button(ui, "Window", |ui| {
        crate::theme::menu(ui);
        item(
            ui,
            same.len() > 1 || window != 0,
            "Move to New Window",
            "",
            Action::NewWindow(i, false),
        );
        item(
            ui,
            true,
            "Clone to New Window",
            "",
            Action::NewWindow(i, true),
        );
        item(
            ui,
            window != 0,
            "Move to Main Window",
            "",
            Action::ToMainWindow(i),
        );
    });
    ui.separator();

    // Closing.
    let disconnected: Vec<usize> = same
        .iter()
        .copied()
        .filter(|&n| {
            let t = &tabs[n];
            t.panes.iter().any(|p| p.origin.is_some()) && t.connected() == 0
        })
        .collect();
    let others: Vec<usize> = same.iter().copied().filter(|&n| n != i).collect();
    let right: Vec<usize> = same.iter().copied().filter(|&n| n > i).collect();
    item(
        ui,
        true,
        "Close",
        "close_tab",
        Action::RequestClose(vec![i]),
    );
    item(
        ui,
        !others.is_empty(),
        "Close Other Tabs",
        "",
        Action::RequestClose(others),
    );
    item(
        ui,
        !right.is_empty(),
        "Close Tabs to the Right",
        "",
        Action::RequestClose(right),
    );
    item(
        ui,
        !disconnected.is_empty(),
        "Close Disconnected Tabs",
        "",
        Action::RequestClose(disconnected),
    );
    item(
        ui,
        true,
        "Close All Tabs",
        "",
        Action::RequestClose(same.clone()),
    );
    if send_to_tab {
        if i != active {
            actions.push(Action::SelectTab(i));
        }
        actions.push(Action::ToggleBroadcast);
    }
}

/// A file name cut to fit the status bar: the start and the end stay.
fn short_name(name: &str) -> String {
    const MAX: usize = 32;
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= MAX {
        return name.to_string();
    }
    let head: String = chars[..MAX / 2 - 1].iter().collect();
    let tail: String = chars[chars.len() - (MAX / 2 - 1)..].iter().collect();
    format!("{head}…{tail}")
}

/// The colour that frames the pane with the keyboard; with "send to all"
/// every pane that gets the keys is framed in it, and the status bar
/// button wears it too.
fn broadcast_color() -> egui::Color32 {
    theme::p().broadcast
}

/// The "File Browser" submenu of a tab or a session: `Some(true)` when SCP
/// was picked, `Some(false)` for SFTP.
fn browser_menu(ui: &mut egui::Ui, enabled: bool, shell: Option<&str>) -> Option<bool> {
    let mut picked = None;
    ui.add_enabled_ui(enabled, |ui| {
        crate::theme::menu_button(ui, "File Browser", |ui| {
            crate::theme::tiny_menu(ui);
            picked = browser_items(ui, shell);
        })
        .response
        .on_disabled_hover_text("Needs a connected SSH session");
    });
    picked
}

/// The file browser's two kinds, SFTP and SCP: `Some(true)` for SCP.
fn browser_items(ui: &mut egui::Ui, shell: Option<&str>) -> Option<bool> {
    let mut picked = None;
    if ui
        .button("SFTP")
        .on_hover_text("Browse and transfer files over SFTP")
        .clicked()
    {
        picked = Some(false);
        ui.close();
    }
    let scp = match shell {
        Some(shell) => format!("SCP  ({shell})"),
        None => "SCP".to_string(),
    };
    if ui
        .button(scp)
        .on_hover_text("Browse and transfer files over SCP")
        .clicked()
    {
        picked = Some(true);
        ui.close();
    }
    picked
}

/// True if the session's name, host or address, or its description,
/// contains `filter` (already lower-case).
fn session_matches(s: &Session, filter: &str) -> bool {
    filter.is_empty()
        || s.name.to_lowercase().contains(filter)
        || s.display_target().to_lowercase().contains(filter)
        || s.description
            .as_deref()
            .is_some_and(|d| d.to_lowercase().contains(filter))
}

/// One row of the session list: a grip while dragging is on, a folder icon
/// for folders, then the text. It reaches the list's right edge, so it is
/// easy to hit and to drop onto.
/// What a row of the session list is.
#[derive(Clone, Copy)]
enum RowKind {
    /// A folder, in its colour if it has one.
    Folder(Option<egui::Color32>),
    /// A session of this protocol, its icon in its colour if it has one;
    /// `open`: connected in a tab, a green plug before it, where a folder
    /// has its arrow.
    Session {
        protocol: przmterm_core::Protocol,
        open: bool,
        color: Option<egui::Color32>,
    },
    /// A script, its icon in its colour if it has one.
    Script(Option<egui::Color32>),
}

/// A row of the session list.
fn tree_row(
    ui: &mut egui::Ui,
    drag: bool,
    picked: bool,
    kind: RowKind,
    text: egui::WidgetText,
) -> egui::Response {
    let folder = matches!(kind, RowKind::Folder(_));
    let galley = text.into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    const ICON: f32 = 16.0;
    // A session has no open/close arrow: it gets the arrow's room instead
    // (egui gives the arrow the indent's width, with no gap after it), and
    // its icon where a folder has one, so its name lines up with the
    // folders' names beside it, one step in from its own folder's name.
    let arrow = if folder { 0.0 } else { ui.spacing().indent };
    let lead = arrow + if drag { ICON } else { 0.0 } + ICON + 2.0;
    let pad = ui.spacing().button_padding.x;
    let height = (galley.size().y + 4.0).max(ui.spacing().interact_size.y);
    let width =
        (pad * 2.0 + lead + galley.size().x).max(ui.clip_rect().right() - ui.cursor().left());
    let sense = if drag {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
    if ui.is_rect_visible(rect) {
        // Lit while the pointer is anywhere on the row, its buttons too (a
        // script's run, edit and delete): name and all, without flickering.
        // Its right-click menu open: lit too, to show whose menu it is.
        let lit = response.hovered()
            || response.dragged()
            || ui.rect_contains_pointer(rect)
            || response.context_menu_opened();
        let visuals = if lit {
            ui.visuals().widgets.hovered
        } else {
            ui.style().interact_selectable(&response, false)
        };
        let painter = ui.painter();
        if picked {
            painter.rect_filled(
                rect,
                visuals.corner_radius,
                ui.visuals().selection.bg_fill.gamma_multiply(0.75),
            );
            if lit {
                painter.rect_stroke(
                    rect,
                    visuals.corner_radius,
                    egui::Stroke::new(1.0, ui.visuals().selection.bg_fill),
                    egui::StrokeKind::Inside,
                );
            }
        } else if lit {
            painter.rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
        }
        let color = match kind {
            RowKind::Folder(Some(c)) => c,
            _ => visuals.text_color(),
        };
        let mut x = rect.left() + pad + arrow;
        let icon_rect =
            |x: f32| egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(ICON, height));
        if drag {
            icons::draw(
                painter,
                icons::Icon::Grip,
                icon_rect(x),
                ui.visuals().weak_text_color(),
            );
            x += ICON;
        }
        match kind {
            // A folder with no colour of its own: its icon yellow, its name
            // as any other.
            RowKind::Folder(None) => icons::draw(
                painter,
                icons::Icon::Folder,
                icon_rect(x),
                theme::p().folder,
            ),
            RowKind::Folder(Some(_)) => {
                icons::draw(painter, icons::Icon::Folder, icon_rect(x), color)
            }
            RowKind::Script(color) => icons::draw(
                painter,
                icons::Icon::Script,
                icon_rect(x),
                color.unwrap_or_else(|| ui.visuals().weak_text_color()),
            ),
            RowKind::Session {
                protocol,
                open,
                color,
            } => {
                let icon_color = color.unwrap_or_else(|| ui.visuals().weak_text_color());
                icons::draw(
                    painter,
                    icons::Icon::of_protocol(protocol),
                    icon_rect(x),
                    icon_color,
                );
                // Open in a tab: the tab's own plug, in the room a folder's
                // arrow takes, so the names stay lined up.
                if open {
                    let slot = egui::Rect::from_min_size(
                        egui::pos2(rect.left() + pad, rect.top()),
                        egui::vec2(arrow, height),
                    );
                    icons::draw(painter, icons::Icon::Connected, slot, status_color(true));
                }
            }
        }
        x += ICON + 2.0;
        let y = rect.center().y - galley.size().y / 2.0;
        painter.galley(egui::pos2(x, y), galley, color);
    }
    response
}

// Plain black and white: anything softer falls under 4.5 to 1 on some
// middle tones (a teal like #008060).
const BLACK_TEXT: egui::Color32 = egui::Color32::BLACK;
const WHITE_TEXT: egui::Color32 = egui::Color32::WHITE;

/// A colour's relative luminance (WCAG 2), from 0 (black) to 1 (white).
fn luminance(c: egui::Color32) -> f32 {
    let lin = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let [r, g, b, _] = c.to_array();
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// How far apart two colours read (WCAG 2): 1 (the same) to 21.
fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Black or white, whichever reads better on `bg`: at least 4.5
/// to 1 on any colour, so a tab's title always reads.
fn readable_on(bg: egui::Color32) -> egui::Color32 {
    if contrast(BLACK_TEXT, bg) >= contrast(WHITE_TEXT, bg) {
        BLACK_TEXT
    } else {
        WHITE_TEXT
    }
}

/// Draws a coloured icon (a status, a warning) on a tab of colour `fill`.
/// When the two are too close to tell apart, the icon keeps its hue but
/// is drawn darker or lighter, as far as it takes to show (3 to 1); at
/// worst it ends black or white, its shape still saying what it means.
fn guarded_icon(
    painter: &egui::Painter,
    icon: icons::Icon,
    rect: egui::Rect,
    color: egui::Color32,
    fill: egui::Color32,
) {
    icons::draw(painter, icon, rect, legible_on(color, fill));
}

/// `color`, darkened or lightened towards the text colour of `fill` until
/// it reads on it (3 to 1, enough for an icon).
fn legible_on(color: egui::Color32, fill: egui::Color32) -> egui::Color32 {
    const ENOUGH: f32 = 3.0;
    if contrast(color, fill) >= ENOUGH {
        return color;
    }
    let toward = readable_on(fill);
    (1..=10)
        .map(|step| color.lerp_to_gamma(toward, step as f32 / 10.0))
        .find(|c| contrast(*c, fill) >= ENOUGH)
        .unwrap_or(toward)
}

/// A line along the bottom of the tab strip that rises around the active
/// tab (`tab`: where it showed, and its fill): the tab and the terminal
/// under it read as one sheet, whatever the colours.
fn outline_active_tab(
    painter: &egui::Painter,
    strip: egui::Rect,
    tab: Option<(egui::Rect, egui::Color32, bool)>,
) {
    let stroke = egui::Stroke::new(1.0, theme::p().border_strong);
    let y = strip.bottom() - 0.5;
    let Some((tab, fill, joined)) = tab.filter(|(t, _, _)| t.width() > 1.0) else {
        painter.hline(strip.x_range(), y, stroke);
        return;
    };
    // Above the last row: a box of its own, outlined in the accent colour,
    // that crosses no other tab.
    if !joined {
        painter.hline(strip.x_range(), y, stroke);
        let accent = egui::Stroke::new(1.0, theme::p().primary);
        painter.rect_stroke(tab, 6, accent, egui::StrokeKind::Inside);
        return;
    }
    painter.hline(strip.left()..=tab.left(), y, stroke);
    painter.hline(tab.right()..=strip.right(), y, stroke);
    let sheet = egui::Rect::from_min_max(tab.min, egui::pos2(tab.right(), y + 0.5));
    let top = egui::CornerRadius {
        nw: 6,
        ne: 6,
        sw: 0,
        se: 0,
    };
    painter.rect_stroke(sheet, top, stroke, egui::StrokeKind::Inside);
    // Open at the bottom: the tab runs into the terminal.
    painter.hline(
        (tab.left() + 1.0)..=(tab.right() - 1.0),
        y,
        egui::Stroke::new(1.0, fill),
    );
}

/// Starts dragging `path` from `response`, with its name following the
/// pointer.
fn drag_item(ui: &egui::Ui, response: &egui::Response, path: &std::path::Path, name: &str) {
    if response.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), DragItem(path.to_path_buf()));
    }
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            egui::Area::new(egui::Id::unique("session-list-drag"))
                .order(egui::Order::Tooltip)
                .fixed_pos(pos + egui::vec2(14.0, 6.0))
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(name));
                });
        }
    }
}

/// The password accounts of `leaving` that no other session of `all` uses,
/// each once.
fn unused_accounts(
    leaving: &[&Session],
    all: &[&Session],
    logins: &std::collections::BTreeSet<String>,
) -> Vec<String> {
    let gone: std::collections::HashSet<&std::path::Path> =
        leaving.iter().map(|s| s.path.as_path()).collect();
    let in_use: std::collections::HashSet<String> = all
        .iter()
        .filter(|s| !gone.contains(s.path.as_path()))
        .flat_map(|s| s.password_accounts(logins))
        .collect();
    let mut accounts: Vec<String> = leaving
        .iter()
        .flat_map(|s| s.password_accounts(logins))
        .filter(|a| !in_use.contains(a))
        .collect();
    accounts.sort();
    accounts.dedup();
    accounts
}

/// A filled square in the danger colour, for Stop Logging: the text font's
/// U+25A0, as the icon font has only outlines.
fn stop_mark() -> egui::RichText {
    egui::RichText::new("\u{25A0}")
        .size(theme::TEXT_BODY)
        .color(theme::p().danger_text)
}

/// The space at the left of the paste's text, and above it.
const TEXT_LEFT: i8 = 12;
const TEXT_TOP: f32 = 6.0;
/// The space past its last line and column, clear of the scroll bars
/// lying over the text there (6 points wide under the pointer).
const TEXT_PAST_BARS: f32 = 16.0;

/// Keeps the paste text's cursor clear of the scroll bars lying over the
/// text: egui scrolls a moved cursor just into view, its line under the
/// bar at the bottom (or its column under the one at the right); here the
/// view goes on past it, as far as the room kept there. `anyway`: the
/// cursor is brought into view though it did not move.
fn keep_cursor_clear(
    ui: &egui::Ui,
    text_id: egui::Id,
    edit: &egui::text_edit::TextEditOutput,
    anyway: bool,
) {
    let Some(range) = edit.cursor_range else {
        return;
    };
    let key = text_id.with("cursor-seen");
    let before: Option<egui::text::CCursorRange> = ui.data(|d| d.get_temp(key));
    ui.data_mut(|d| d.insert_temp(key, range));
    let moved = anyway || edit.response.changed() || before != Some(range);
    if !moved || !edit.response.has_focus() {
        return;
    }
    let at = edit
        .galley
        .pos_from_cursor(range.primary)
        .translate(edit.galley_pos.to_vec2());
    let clear =
        egui::Rect::from_min_max(at.min, at.max + egui::vec2(TEXT_PAST_BARS, TEXT_PAST_BARS));
    ui.scroll_to_rect(clear, None);
}

/// Beyond these, a paste is shown as it is, not edited: egui lays out and
/// measures a whole text box every frame, which a text this long makes
/// take seconds.
const PASTE_EDIT_LINES: usize = 2_000;
const PASTE_EDIT_BYTES: usize = 200_000;

/// A paste too long to edit: where each of its lines starts, and how many
/// characters it has, counted once.
struct BigPaste {
    starts: Vec<usize>,
    chars: usize,
}

impl BigPaste {
    /// `text`'s lines and characters, if it is too long to edit.
    fn of(text: &str) -> Option<Self> {
        let lines = text.bytes().filter(|b| *b == b'\n').count() + 1;
        if lines <= PASTE_EDIT_LINES && text.len() <= PASTE_EDIT_BYTES {
            return None;
        }
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Some(Self {
            starts,
            chars: text.chars().count(),
        })
    }

    /// The text of line `i` (from 0), without its line break.
    fn line<'t>(&self, text: &'t str, i: usize) -> &'t str {
        let start = self.starts[i];
        let end = self.starts.get(i + 1).map_or(text.len(), |next| next - 1);
        &text[start..end]
    }
}

/// `n` with its thousands apart: 130,000.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn paste_chrome_key() -> egui::Id {
    egui::Id::unique("paste-window-chrome")
}

/// Notes how much of the paste window's `height` its title bar and margins
/// take, the rest being `content`, for [`paste_height`].
fn note_paste_chrome(ctx: &egui::Context, height: f32, content: f32) {
    ctx.data_mut(|d| d.insert_temp(paste_chrome_key(), height - content));
}

/// The paste window's height at first: its `rows` of text, 4 to 14, and
/// what is around them (the summary, the card's and the text's margins, the
/// notes, the line and the buttons, the title bar).
fn paste_height(ctx: &egui::Context, rows: usize, notes: usize) -> f32 {
    let style = ctx.global_style();
    let row = |font: &egui::FontId| ctx.fonts_mut(|f| f.row_height(font));
    let body = row(&egui::TextStyle::Body.resolve(&style));
    let rows = rows.clamp(4, 14) as f32;
    let notes = if notes == 0 {
        0.0
    } else {
        6.0 + notes as f32 * (body + 4.0)
    };
    let summary = 4.0 + body.max(style.spacing.interact_size.y) + 10.0;
    let card = 2.0 + 8.0 + TEXT_TOP + 8.0;
    let footer = 12.0 + 1.0 + 12.0 + style.spacing.interact_size.y;
    // The window's size takes its title bar and margins in too: as they
    // were measured, or a guess the first time.
    let margin = style.spacing.window_margin;
    let window = ctx
        .data(|d| d.get_temp::<f32>(paste_chrome_key()))
        .unwrap_or_else(|| {
            row(&egui::FontId::new(theme::TEXT_HEADING, theme::semibold()))
                + margin.sum().y
                + f32::from(margin.top)
        });
    rows * row(&egui::FontId::monospace(theme::TEXT_MONO))
        + summary
        + card
        + notes
        + footer
        + window
}

/// What the paste window says under its text: typing to all (`all`
/// panes). Nothing there changes as the text is edited, so the window keeps
/// its layout (the last line waiting at the prompt is said in the line
/// above the text).
fn paste_notes(all: Option<usize>) -> Vec<(icons::Icon, String, egui::Color32)> {
    let pal = theme::p();
    let mut notes = Vec::new();
    if let Some(n) = all {
        notes.push((
            icons::Icon::Broadcast,
            format!("Typing to all: it goes to all {n} sessions in this tab."),
            pal.warning,
        ));
    }
    notes
}

/// The paste window's contents: what runs, the text (on a card that stays
/// put while only the text scrolls inside it, long lines scrolling
/// sideways), what to mind, and the
/// buttons. The text is edited there, unless `big` says it is too long:
/// then only its rows in view are drawn. `all`: typing to all, the tab's
/// number of panes. The answer given this frame, if any.
fn paste_body(
    ui: &mut egui::Ui,
    text: &mut String,
    big: Option<&BigPaste>,
    text_id: egui::Id,
    all: Option<usize>,
) -> Option<bool> {
    let pal = theme::p();
    ui.spacing_mut().item_spacing.y = 0.0;
    // The rows (the empty one after a last line break too, where the
    // cursor can be), the lines that run, and the lines of text.
    let rows = big.map_or_else(|| text.split('\n').count(), |b| b.starts.len());
    let waits = !text.ends_with('\n') && !text.is_empty();
    let runs = rows - 1;
    let lines = runs + usize::from(waits);
    let chars = big.map_or_else(|| text.chars().count(), |b| b.chars);
    // What runs, and how much there is.
    ui.add_space(4.0);
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            icons::label(ui, icons::Icon::Enter, pal.text_secondary);
            // The same line whether the last line waits or not: only its
            // words change as a line break is typed.
            ui.label(match (runs, waits) {
                (0, _) => "No line break: the text is typed at the prompt, not run.".to_string(),
                (1, false) => {
                    "1 line runs as a command: its line break works as Enter.".to_string()
                }
                (1, true) => {
                    "1 line runs as a command, the last one waits at the prompt.".to_string()
                }
                (n, false) => format!(
                    "{} lines run as commands: each line break works as Enter.",
                    thousands(n)
                ),
                (n, true) => format!(
                    "{} lines run as commands, the last one waits at the prompt.",
                    thousands(n)
                ),
            });
        },
        |ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{} line{} · {} character{}",
                    thousands(lines),
                    if lines == 1 { "" } else { "s" },
                    thousands(chars),
                    if chars == 1 { "" } else { "s" },
                ))
                .font(theme::caption_font())
                .color(pal.text_secondary),
            );
        },
    );
    ui.add_space(10.0);
    // The notes under the card, so the card takes what is left.
    let mut notes = paste_notes(all);
    if big.is_some() {
        notes.insert(
            0,
            (
                icons::Icon::Eye,
                "Too long to edit here: it is shown as pasted.".into(),
                pal.text_secondary,
            ),
        );
    }
    let row = ui.text_style_height(&egui::TextStyle::Body);
    let footer = notes.len() as f32 * (row + 4.0)
        + if notes.is_empty() { 0.0 } else { 6.0 }
        + 12.0
        + 1.0
        + 12.0
        + ui.spacing().interact_size.y;
    let card = (ui.available_height() - footer).max(80.0);
    let mono = egui::FontId::monospace(theme::TEXT_MONO);
    let row_h = ui.fonts_mut(|f| f.row_height(&mono));
    // The card stays; inside it the text scrolls, its bars 4 points from
    // the card's edges, a line scrolled sideways cut short of its left edge.
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(egui::Stroke::new(1.0, pal.border_subtle))
        .corner_radius(6)
        .inner_margin(egui::Margin {
            left: TEXT_LEFT,
            right: 4,
            top: 4,
            bottom: 4,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let height = card - 8.0 - 2.0;
            ui.set_height(height);
            {
                let area = egui::ScrollArea::both()
                    .id_salt(text_id.with("scroll"))
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, false]);
                // More below: the text fades out at the card's bottom.
                let fade = Some((24.0, pal.bg_input));
                match big {
                    None => {
                        theme::quiet_scroll_area_with(ui, area, theme::thin_scroll(), fade, |ui| {
                            let mut layouter =
                                |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap: f32| {
                                    // Long lines scroll sideways, not wrapped.
                                    let job = egui::text::LayoutJob::simple(
                                        text.as_str().to_string(),
                                        mono.clone(),
                                        pal.text_primary,
                                        f32::INFINITY,
                                    );
                                    ui.fonts_mut(|f| f.layout_job(job))
                                };
                            // Up from the buttons: on at the end of the text,
                            // brought into view even if it was there already
                            // (the text scrolled away from it meanwhile).
                            let came_up = crate::widgets::came_up_to(ui.ctx(), text_id);
                            if came_up
                                && let Some(mut state) =
                                    egui::TextEdit::load_state(ui.ctx(), text_id)
                            {
                                let end = egui::text::CCursor::new(text.chars().count());
                                state
                                    .cursor
                                    .set_char_range(Some(egui::text::CCursorRange::one(end)));
                                state.store(ui.ctx(), text_id);
                            }
                            // Without a frame the text box keeps no margins:
                            // the room above the text is space of its own.
                            let view = ui.max_rect().size();
                            ui.add_space(TEXT_TOP);
                            let edit = egui::TextEdit::multiline(text)
                                .id(text_id)
                                .code_editor()
                                .frame(egui::Frame::NONE)
                                .margin(egui::Margin::ZERO)
                                .desired_width(f32::INFINITY)
                                .min_size(egui::vec2(0.0, height - TEXT_TOP))
                                .lock_focus(true)
                                .layouter(&mut layouter)
                                .show(ui);
                            // Room past the last line and column, clear of
                            // the bars, once the text goes past the view one
                            // way or the other (a bar shows then).
                            let size = edit.galley.rect.size() + egui::vec2(0.0, TEXT_TOP);
                            if size.x > view.x || size.y > view.y {
                                let past = edit.galley_pos + edit.galley.rect.size();
                                ui.allocate_rect(
                                    egui::Rect::from_min_size(
                                        past,
                                        egui::Vec2::splat(TEXT_PAST_BARS),
                                    ),
                                    egui::Sense::hover(),
                                );
                            }
                            keep_cursor_clear(ui, text_id, &edit, came_up);
                            crate::scripteditor::follow_selection(ui, text_id);
                        })
                    }
                    // Only the rows in view, as plain text.
                    // Room past the last line and column, as the text box
                    // keeps, so the bars lying over the text can be passed.
                    Some(big) => theme::quiet_scroll_rows_with(
                        ui,
                        area,
                        egui::style::ScrollStyle {
                            content_margin: egui::Margin {
                                right: TEXT_PAST_BARS as i8,
                                bottom: TEXT_PAST_BARS as i8,
                                ..egui::Margin::ZERO
                            },
                            ..theme::thin_scroll()
                        },
                        fade,
                        (row_h, big.starts.len()),
                        |ui, range| {
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.add_space(if range.start == 0 { TEXT_TOP } else { 0.0 });
                                for i in range {
                                    let line = big.line(text, i);
                                    let shown = ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(line)
                                                .font(mono.clone())
                                                .color(pal.text_primary),
                                        )
                                        .extend()
                                        .selectable(false),
                                    );
                                    // An empty line still takes its row.
                                    if line.is_empty() {
                                        ui.allocate_space(egui::vec2(
                                            0.0,
                                            row_h - shown.rect.height(),
                                        ));
                                    }
                                }
                            });
                        },
                    ),
                };
            }
        });
    if !notes.is_empty() {
        ui.add_space(6.0);
        for (icon, note, color) in &notes {
            ui.add_space(4.0);
            ui.label(icons::text_line(ui, *icon, note, *color));
        }
    }
    ui.add_space(12.0);
    let line = ui.available_rect_before_wrap();
    ui.painter().hline(
        line.left()..=line.right(),
        line.top(),
        egui::Stroke::new(1.0, pal.border_subtle),
    );
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        // The shortcut, as a key cap.
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, pal.border_strong))
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(5, 1))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(keys_label("Enter"))
                        .font(theme::caption_font())
                        .color(pal.text_secondary),
                );
            });
        ui.label(egui::RichText::new("to paste").color(pal.text_secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // ↑ from the buttons goes to the text, when it can be edited.
            crate::widgets::question_buttons_up(
                ui,
                ("Paste", crate::widgets::Yes::Primary),
                "Cancel",
                false,
                big.is_none().then_some(text_id),
            )
        })
        .inner
    })
    .inner
}

/// Removes saved passwords from the keychain, on a thread of its own: the
/// system may ask about each one (a build other than the one that saved
/// it), and the window keeps drawing meanwhile.
fn forget_passwords(accounts: Vec<String>) {
    if accounts.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for account in &accounts {
            Keychain.delete(account);
        }
        tracing::info!("forgot {} saved password(s)", accounts.len());
    });
}

/// Deletes several sessions and folders: what was deleted, or what could
/// not be.
fn delete_many(
    sessions: &[Session],
    folders: &[(PathBuf, String, usize)],
    keep: bool,
) -> Result<String, String> {
    let mut done = 0;
    let mut errors = Vec::new();
    let mut renames = String::new();
    for s in sessions {
        match std::fs::remove_file(&s.path) {
            Ok(()) => done += 1,
            Err(e) => errors.push(format!("{}: {e}", s.name)),
        }
    }
    for (dir, name, inside) in folders {
        let result = if keep && *inside > 0 {
            przmterm_session::dissolve_folder(dir).map(|d| renames.push_str(&d.renames()))
        } else {
            przmterm_session::delete_folder(dir)
        };
        match result {
            Ok(_) => done += 1,
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    tracing::info!("deleted {done} items from the session list");
    let what = if done == 1 {
        "1 item".to_string()
    } else {
        format!("{done} items")
    };
    if errors.is_empty() {
        Ok(format!("{what}{renames}"))
    } else {
        Err(format!(
            "deleted {what}{renames}; not {}",
            errors.join("; ")
        ))
    }
}

/// The folder at `dir`, anywhere in the tree.
fn find_folder<'a>(folder: &'a Folder, dir: &std::path::Path) -> Option<&'a Folder> {
    folder.folders.iter().find_map(|f| {
        if f.dir == dir {
            Some(f)
        } else {
            find_folder(f, dir)
        }
    })
}

/// What a dragged row shows by the pointer: its name, or how many go when
/// it is one of several picked.
fn drag_label(picks: &picks::Picks, path: &std::path::Path, name: &str) -> String {
    if picks.len() > 1 && picks.contains(path) {
        format!("{} items", picks.top().len())
    } else {
        name.to_string()
    }
}

/// The right-click menu of one of several picked rows.
fn picks_menu(ui: &mut egui::Ui, n: usize, picked: &mut Vec<TreeAction>) {
    if ui.button(format!("Delete {n} items…")).clicked() {
        picked.push(TreeAction::DeletePicks);
        ui.close();
    }
}

/// The menu of the session list's free space: what the list as a whole
/// can do.
fn list_menu(ui: &mut egui::Ui, picked: &mut Vec<TreeAction>) {
    crate::theme::compact_menu(ui);
    let mut item = |ui: &mut egui::Ui, text: &str, action: TreeAction| {
        if ui.button(text).clicked() {
            picked.push(action);
            ui.close();
        }
    };
    item(ui, "New session", TreeAction::NewSession(Vec::new()));
    item(ui, "New folder", TreeAction::NewFolder(PathBuf::new()));
    ui.separator();
    item(ui, "Expand all", TreeAction::ExpandAll(true));
    item(ui, "Collapse all", TreeAction::ExpandAll(false));
    item(ui, "Reload", TreeAction::Reload);
    ui.separator();
    item(ui, "Session defaults", TreeAction::GlobalSettings);
    item(ui, "Show settings folder", TreeAction::ShowSettingsFolder);
}

/// A folder's key in `closed_folders`: its path from the sessions folder.
fn folder_key(f: &Folder) -> String {
    f.trail.join("/")
}

/// Every folder's key, for *Collapse all*.
fn all_folder_keys(folder: &Folder, keys: &mut std::collections::BTreeSet<String>) {
    for f in &folder.folders {
        keys.insert(folder_key(f));
        all_folder_keys(f, keys);
    }
}

#[allow(clippy::too_many_arguments)]
fn folder_ui(
    ui: &mut egui::Ui,
    folder: &Folder,
    picked: &mut Vec<TreeAction>,
    drag: bool,
    filter: &str,
    open: &std::collections::HashSet<PathBuf>,
    expand: Option<bool>,
    closed: &std::collections::BTreeSet<String>,
    logins: &std::collections::BTreeSet<String>,
    nav: &mut treenav::TreeNav,
    picks: &picks::Picks,
) {
    // Several picked, this one among them: its menu is for all of them.
    let many = |path: &std::path::Path| drag && picks.len() > 1 && picks.contains(path);
    for f in &folder.folders {
        if !filter.is_empty() && !f.all_sessions().iter().any(|s| session_matches(s, filter)) {
            continue;
        }
        let id = ui.make_persistent_id(("folder", &f.dir));
        let key = folder_key(f);
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            id,
            !closed.contains(&key),
        );
        let was_open = state.is_open();
        let row = treenav::Row::Folder(f.dir.clone());
        if !filter.is_empty() {
            state.set_open(true); // show every match while searching
        } else if let Some(open) = expand {
            state.set_open(open); // Expand all, Collapse all
        } else if let Some(open) = nav.fold_for(&row, was_open) {
            state.set_open(open); // the arrows, Enter
        }
        let at = nav.place(row);
        let header = crate::theme::tree_node(
            state,
            ui,
            |ui| {
                let color = theme::folder_color(f.own.color.as_deref());
                tree_row(
                    ui,
                    drag,
                    picks.contains(&f.dir),
                    RowKind::Folder(color),
                    f.name.clone().into(),
                )
            },
            |ui| {
                folder_ui(
                    ui, f, picked, drag, filter, open, expand, closed, logins, nav, picks,
                );
            },
        );
        let r = header.inner;
        nav.drawn(ui, at, &r);
        // Unlocked, a click picks it too; Ctrl or Shift only pick.
        let how = picks::How::from(ui.input(|i| i.modifiers));
        if drag && r.clicked() {
            picked.push(TreeAction::Pick(f.dir.clone(), how));
        }
        // A click on the name opens or closes it, like the arrow.
        if r.clicked()
            && (!drag || how == picks::How::Only)
            && let Some(mut state) = egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
        {
            state.toggle(ui);
            state.store(ui.ctx());
        }
        // Opened or closed by hand (not by a search or Expand all): kept.
        let now_open = egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
            .is_some_and(|s| s.is_open());
        if filter.is_empty() && expand.is_none() && now_open != was_open {
            picked.push(TreeAction::FolderOpen(key, now_open));
        }
        if drag {
            drag_item(ui, &r, &f.dir, &drag_label(picks, &f.dir, &f.name));
            // Not onto itself (nor, as move_folder checks, inside itself).
            let dropped = |p: &DragItem| p.0 != f.dir;
            if r.dnd_hover_payload::<DragItem>()
                .is_some_and(|p| dropped(&p))
            {
                ui.painter().rect_stroke(
                    r.rect.expand(1.0),
                    egui::CornerRadius::same(3),
                    egui::Stroke::new(1.5, ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Outside,
                );
            }
            if let Some(payload) = r.dnd_release_payload::<DragItem>()
                && dropped(&payload)
            {
                picked.push(TreeAction::Move(payload.0.clone(), f.dir.clone()));
            }
        }
        r.on_hover_text(if drag {
            "Drag onto another folder to move it, or drop sessions and folders here".to_string()
        } else {
            let about = f
                .own
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(|d| format!("{d}\n\n"))
                .unwrap_or_default();
            format!("{about}Right-click to add sessions, rename or set folder defaults")
        })
        .context_menu(|ui| {
            crate::theme::compact_menu(ui);
            if many(&f.dir) {
                picks_menu(ui, picks.top().len(), picked);
                return;
            }
            if ui.button("New session here").clicked() {
                picked.push(TreeAction::NewSession(f.trail.clone()));
                ui.close();
            }
            if ui.button("New folder inside").clicked() {
                picked.push(TreeAction::NewFolder(f.dir.clone()));
                ui.close();
            }
            ui.separator();
            if ui.button("Rename").clicked() {
                picked.push(TreeAction::RenameFolder(f.dir.clone(), f.name.clone()));
                ui.close();
            }
            if ui
                .button("Folder settings")
                .on_hover_text("Values every session in this folder inherits")
                .clicked()
            {
                picked.push(TreeAction::FolderSettings(f.trail.clone()));
                ui.close();
            }
            crate::theme::menu_button(ui, "Color", |ui| {
                if let Some(color) =
                    theme::color_swatches(ui, &theme::LIST_COLORS, f.own.color.as_deref())
                {
                    picked.push(TreeAction::FolderColor(f.dir.clone(), color));
                    ui.close();
                }
            });
            if ui
                .button("Export folder")
                .on_hover_text("Save this folder and its sessions to a file to share")
                .clicked()
            {
                picked.push(TreeAction::Export(f.dir.clone(), f.name.clone()));
                ui.close();
            }
            ui.separator();
            if ui.button("Delete").clicked() {
                picked.push(TreeAction::DeleteFolder(
                    f.dir.clone(),
                    f.name.clone(),
                    f.session_count(),
                ));
                ui.close();
            }
        });
    }
    for s in &folder.sessions {
        if !session_matches(s, filter) {
            continue;
        }
        // Sessions connected in a tab get a green icon.
        let is_open = open.contains(&s.path);
        let kind = RowKind::Session {
            protocol: s.protocol,
            open: is_open,
            color: theme::folder_color(s.color.as_deref()),
        };
        let response = tree_row(
            ui,
            drag,
            picks.contains(&s.path),
            kind,
            s.name.clone().into(),
        );
        if drag && response.clicked() {
            let how = picks::How::from(ui.input(|i| i.modifiers));
            picked.push(TreeAction::Pick(s.path.clone(), how));
        }
        if nav.row(ui, treenav::Row::Item(s.path.clone()), &response) {
            picked.push(TreeAction::Connect(s.clone()));
        }
        if drag {
            drag_item(ui, &response, &s.path, &drag_label(picks, &s.path, &s.name));
        }
        let response = response.on_hover_text(if drag {
            "Drag onto a folder to move it".to_string()
        } else {
            format!(
                "[{}] {}{}{}\nDouble-click to connect, right-click for more",
                s.protocol,
                s.display_target(),
                s.description
                    .as_deref()
                    .map(|d| format!("\n\n{d}\n"))
                    .unwrap_or_default(),
                if is_open { "\nOpen in a tab" } else { "" }
            )
        });
        if response.double_clicked() {
            picked.push(TreeAction::Connect(s.clone()));
        }
        let many = many(&s.path);
        response.context_menu(|ui| session_menu(ui, s, many, logins, picks, picked));
    }
}

/// A session's menu in the session list (`many`: it is among several
/// picked, and the menu is for all of them).
fn session_menu(
    ui: &mut egui::Ui,
    s: &Session,
    many: bool,
    logins: &std::collections::BTreeSet<String>,
    picks: &picks::Picks,
    picked: &mut Vec<TreeAction>,
) {
    crate::theme::compact_menu(ui);
    if many {
        picks_menu(ui, picks.top().len(), picked);
        return;
    }
    if ui.button("Connect").clicked() {
        picked.push(TreeAction::Connect(s.clone()));
        ui.close();
    }
    if s.protocol == przmterm_core::Protocol::Ssh
        && let Some(scp) = browser_menu(ui, true, s.scp_shell.as_deref())
    {
        picked.push(TreeAction::Browse(s.clone(), scp));
    }
    if ui.button("Edit").clicked() {
        picked.push(TreeAction::Edit(s.clone()));
        ui.close();
    }
    if ui.button("Duplicate").clicked() {
        picked.push(TreeAction::Duplicate(s.clone()));
        ui.close();
    }
    crate::theme::menu_button(ui, "Color", |ui| {
        if let Some(color) = theme::color_swatches(ui, &theme::LIST_COLORS, s.color.as_deref()) {
            picked.push(TreeAction::SessionColor(s.path.clone(), color));
            ui.close();
        }
    });
    if !s.password_accounts(logins).is_empty() && ui.button("Forget saved password").clicked() {
        picked.push(TreeAction::ForgetPassword(s.clone()));
        ui.close();
    }
    if ui
        .button("Export session")
        .on_hover_text("Save this session to a file to share")
        .clicked()
    {
        picked.push(TreeAction::Export(s.path.clone(), s.name.clone()));
        ui.close();
    }
    ui.separator();
    if ui.button("Delete").clicked() {
        picked.push(TreeAction::Delete(s.clone()));
        ui.close();
    }
}

/// Whether the window is in front. Windows can give the window the keys
/// without telling it it is in front (opened by the installer, for one):
/// egui then hides the text cursor and acts as if typing went elsewhere
/// until the window is told, when it is switched away from and back. Keys
/// arriving prove it is in front, so it is taken as such until the system
/// says otherwise. Both are logged.
#[derive(Default)]
struct InFront {
    /// What the system last said.
    said: Option<bool>,
    /// Keys arrived while it said not.
    assumed: bool,
}

impl InFront {
    fn fix(&mut self, raw: &mut egui::RawInput) {
        let said = raw.focused;
        if self.said != Some(said) {
            if self.said.is_some() {
                tracing::info!(
                    "window {}",
                    if said {
                        "in front"
                    } else {
                        "no longer in front"
                    }
                );
            }
            self.said = Some(said);
            self.assumed = false;
        }
        let typed = raw
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
        if !said && typed && !self.assumed {
            tracing::info!(
                "keys arrived while the window was said not to be in front: taken as in front"
            );
            self.assumed = true;
        }
        if self.assumed {
            raw.focused = true;
        }
    }
}

impl eframe::App for PrzmApp {
    /// Keys arriving count as the window being in front (`InFront`).
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.in_front.fix(raw);
    }

    /// Under everything drawn: nothing at all in a window seen through,
    /// whose backgrounds let the desktop through themselves (each only
    /// once, or it would be more solid than chosen).
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.clear_window() {
            [0.0; 4]
        } else {
            egui::Color32::from_rgb(12, 12, 12).to_normalized_gamma_f32()
        }
    }

    /// What sessions do on their own: read, log, answer triggers, run
    /// scripts and transfers, send anti-idle, reconnect. eframe calls this
    /// before each frame, and also while the window is minimized or hidden,
    /// when it draws nothing and calls no `ui`.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let _slow = diagnostics::Slow::start("work for the sessions");
        self.window_watch.look(ctx);
        // A backup or export double-clicked while this copy runs.
        let opened: Vec<_> = self
            .open_requests
            .as_ref()
            .map(|r| r.try_iter().collect())
            .unwrap_or_default();
        for path in opened {
            self.open_bundle_file(&path);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // The scale (a window moved to another screen, a zoom): it changes
        // how everything is drawn.
        let ppp = ctx.pixels_per_point();
        if ppp != self.logged_ppp {
            tracing::info!("scale {ppp:.2}");
            self.logged_ppp = ppp;
        }
        // Every pane keeps reading, visible or not.
        let mut got = false;
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                got |= pane.pump();
            }
        }
        if got {
            ctx.request_repaint();
        }
        self.run_retries(ctx);
        self.run_queues(ctx);
        self.run_scripts();
        self.run_sftp_pending(ctx);
        self.run_transfers(ctx);
        self.tab_bookkeeping(ctx);
        self.note_logins();
        self.save_vault_update();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let _slow = diagnostics::Slow::start("frame");
        // A glyph atlas that filled up last frame starts over.
        grid::atlas().begin_frame();
        let ctx = ui.ctx().clone();
        if self.prefs.look != self.look_shown {
            self.look_shown = self.prefs.look;
            theme::set_look(&ctx, self.look_shown);
        }
        theme::sync(&ctx);
        theme::set_backdrop(self.transparency().alpha(ctx.input(|i| i.focused)));
        // macOS draws the window (its title bar too) see-through or solid as
        // told: as soon as the transparency goes on or off.
        let clear = self.clear_window();
        if cfg!(target_os = "macos") && self.window_clear != Some(clear) {
            self.window_clear = Some(clear);
            ctx.send_viewport_cmd(egui::ViewportCommand::Transparent(clear));
        }
        self.title_bar.follow(&ctx, frame);
        let mut actions: Vec<Action> = Vec::new();
        for id in appmenu::take() {
            self.menu_pick(&ctx, &id, &mut actions);
        }
        // The macOS menu bar follows what its entries would do now.
        if let Some(mut bar) = self.menu_bar.take() {
            bar.sync(|id, label| {
                (
                    self.menu_label(id, label),
                    self.menu_enabled(id),
                    self.menu_checked(id),
                )
            });
            self.menu_bar = Some(bar);
        }
        // Closing the window (or ⌘Q) with sessions open asks first.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && self.open_sessions() > 0
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_quit = true;
        }
        if let Some(notice) = self.notice.take() {
            self.status = Some((notice, std::time::Instant::now()));
        }
        if let Some((_, since)) = &self.status {
            match STATUS_TIME.checked_sub(since.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None => self.status = None,
            }
        }

        // The sessions' own work runs in `logic`, before this.
        actions.extend(self.launcher_requests());
        // "Send to all" is for split panes: off when the tab has one pane.
        if self.tab().panes.len() < 2 {
            self.broadcast = false;
        }

        let title = format!("{} — PrzmTerm", self.tab().pane().title());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        actions.extend(self.shortcuts(&ctx));
        notice_resize(&ctx);
        // On macOS the toolbar is the title bar: under the system's buttons,
        // as tall as its bar, Quick connect centred.
        let mut toolbar = egui::Frame::side_top_panel(ui.style());
        let mut toolbar_panel = egui::Panel::top("toolbar");
        if MAC_TITLE {
            toolbar.inner_margin.left = MAC_TITLE_INSET as i8;
            // The row (a field's height) in the middle of the bar.
            toolbar.inner_margin.top = 4;
            toolbar.inner_margin.bottom = 0;
            toolbar_panel = toolbar_panel.exact_size(MAC_TITLE_HEIGHT).resizable(false);
        }
        toolbar_panel.frame(toolbar).show(ui, |ui| {
            let background = MAC_TITLE.then(|| title_bar_clicks(ui));
            ui.horizontal(|ui| {
                // The menus, on the same row (macOS has them in its menu bar).
                if MENUS_IN_WINDOW {
                    self.menu_bar(ui, &mut actions);
                    ui.separator();
                }
                // No spacing after the icon (set before it: egui spaces after
                // each widget): the room around its glyph puts it as far from
                // the field as the (?) is on the other side.
                ui.spacing_mut().item_spacing.x = 0.0;
                let focus_quick_connect = !MAC_TITLE && quick_connect_icon(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = theme::SPACE_8;
                    let keys = |id: &str| self.shortcuts.label_for(id).unwrap_or_default();
                    // In a split tab: give the panes their tabs back.
                    if self.tabs[self.active_tab].panes.len() > 1
                        && ui
                            .button((icons::rich(icons::Icon::Separate), "Separate"))
                            .on_hover_text(format!(
                                "Give each pane its own tab again{}",
                                self.keys_hint("separate_panes")
                            ))
                            .clicked()
                    {
                        actions.push(Action::SeparateAll(self.active_tab));
                    }
                    let tab = &self.tabs[self.active_tab];
                    let split = tab.panes.len() > 1;
                    // Split icons as editors have them; the rest in a menu.
                    let more = icons::button(ui, icons::Icon::More, false)
                        .on_hover_text("More ways to split and arrange");
                    for (icon, layout, id, what) in [
                        (
                            icons::Icon::SplitRows,
                            Layout::Rows,
                            "split_rows",
                            "Split Down",
                        ),
                        (
                            icons::Icon::SplitColumns,
                            Layout::Columns,
                            "split_columns",
                            "Split Right",
                        ),
                    ] {
                        if icons::button(ui, icon, false)
                            .on_hover_text(format!("{what}{}", self.keys_hint(id)))
                            .clicked()
                        {
                            actions.push(Action::Split(layout));
                        }
                    }
                    // The file browser of the session shown, SFTP or SCP,
                    // apart from the splitting.
                    ui.separator();
                    let pane = tab.pane();
                    let ssh_live = pane
                        .origin
                        .as_ref()
                        .is_some_and(|s| s.protocol == przmterm_core::Protocol::Ssh)
                        && !pane.transport.is_closed();
                    let shell = pane.origin.as_ref().and_then(|s| s.scp_shell.as_deref());
                    let files = ui
                        .add_enabled_ui(ssh_live, |ui| {
                            icons::button(ui, icons::Icon::Folder, false)
                        })
                        .inner
                        .on_hover_text("File Browser: SFTP or SCP on this session")
                        .on_disabled_hover_text("File Browser: needs a connected SSH session");
                    egui::Popup::menu(&files).show(|ui| {
                        crate::theme::tiny_menu(ui);
                        match browser_items(ui, shell) {
                            Some(true) => actions.push(Action::OpenScp(self.active_tab)),
                            Some(false) => actions.push(Action::OpenSftp(self.active_tab)),
                            None => {}
                        }
                    });
                    egui::Popup::menu(&more).show(|ui| {
                        crate::theme::menu(ui);
                        ui.weak("A PrzmTerm shell or sessions of other tabs");
                        for (layout, id) in [
                            (Layout::Grid, "split_grid"),
                            (Layout::Columns, "split_columns"),
                            (Layout::Rows, "split_rows"),
                        ] {
                            if ui
                                .add(egui::Button::new(layout.label()).shortcut_text(keys(id)))
                                .clicked()
                            {
                                actions.push(Action::Split(layout));
                                ui.close();
                            }
                        }
                        if split {
                            ui.separator();
                            ui.weak("Arrange this tab");
                            for layout in Layout::ALL {
                                if ui
                                    .add(egui::Button::selectable(
                                        tab.layout == layout,
                                        layout.label(),
                                    ))
                                    .clicked()
                                {
                                    actions.push(Action::Arrange(layout));
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui
                                .button("Move This Pane to a New Tab")
                                .on_hover_text("The active pane gets a tab of its own")
                                .clicked()
                            {
                                actions.push(Action::SeparatePane);
                                ui.close();
                            }
                            if ui
                                .button("Separate All Panes")
                                .on_hover_text(
                                    "Every pane gets a tab of its own; nothing is closed",
                                )
                                .clicked()
                            {
                                actions.push(Action::SeparateAll(self.active_tab));
                                ui.close();
                            }
                        }
                    });
                    // Last, so the field takes what is left of the row; in
                    // macOS's title bar a part of it, centred.
                    ui.separator();
                    if MAC_TITLE {
                        let room = ui.available_width();
                        let width = room.min(MAC_QUICK_CONNECT_WIDTH);
                        ui.add_space(((room - width) / 2.0).max(0.0));
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, ui.available_height()),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                let focus = quick_connect_icon(ui);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = theme::SPACE_8;
                                        self.quick_connect_field(ui, focus, &mut actions);
                                    },
                                );
                            },
                        );
                    } else {
                        self.quick_connect_field(ui, focus_quick_connect, &mut actions);
                    }
                });
            });
            if let Some(background) = &background {
                title_bar_movable(ui, background);
            }
        });

        // A newer release found at startup: a link in the status bar.
        let newer = match self.update.as_ref().and_then(update::Check::outcome) {
            Some(update::Outcome::Newer(found))
                if !update::skipped(&found.version, self.prefs.skipped_version.as_deref()) =>
            {
                Some(found.version)
            }
            _ => None,
        };
        let mut open_update = false;
        let mut recheck = false;
        let mut reset_zoom = false;
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let pane = self.tab().pane();
                let s = pane.term.screen();
                // Where the pane is connected, first: its state, the target
                // in monospace, the protocol.
                if let Some(status) = Status::of(pane) {
                    let (icon, response) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    status.draw(ui.painter(), icon);
                    response.on_hover_text(status.hint());
                }
                let (protocol, target) = status_target(pane);
                ui.label(egui::RichText::new(short_name(&target)).monospace())
                    .on_hover_text(format!("{target}\n{}", pane.label));
                if let Some(protocol) = protocol {
                    ui.label(
                        egui::RichText::new(format!(" {protocol} "))
                            .small()
                            .color(theme::p().text_secondary)
                            .background_color(theme::p().bg_input),
                    );
                }
                if pane.transport.is_closed() && pane.origin.is_some() {
                    ui.weak("(closed)");
                }
                ui.separator();
                ui.label(format!("{}×{}", s.cols(), s.rows()))
                    .on_hover_text("Columns × rows");
                if let Some(base) = pane.view.zoom_base {
                    let keys = self
                        .shortcuts
                        .label_for("zoom_reset")
                        .map(|k| format!(" ({k})"))
                        .unwrap_or_default();
                    ui.separator();
                    ui.label(format!("Zoom {} pt", pane.view.font_size));
                    if icons::button(ui, icons::Icon::Reset, false)
                        .on_hover_text(format!("Reset the zoom: back to {base} pt{keys}"))
                        .clicked()
                    {
                        reset_zoom = true;
                    }
                }
                // An update on its way says how far it got.
                let progress = self.download.as_ref().and_then(|d| match d.stage() {
                    update::Stage::Fetching { done, total } => Some(format!(
                        "Downloading {} … {}%",
                        d.version,
                        done * 100 / total.max(1)
                    )),
                    update::Stage::Installing => Some(format!("Installing {}…", d.version)),
                    update::Stage::Installed(start) if update::is_setup(&start.program) => {
                        Some(format!("{} ready: restart to install", d.version))
                    }
                    update::Stage::Installed(_) => {
                        Some(format!("{} installed: restart", d.version))
                    }
                    _ => None,
                });
                if progress.is_some() || newer.is_some() {
                    ui.separator();
                }
                if let Some(text) = progress {
                    if ui
                        .link(text)
                        .on_hover_text("The update: open its window")
                        .clicked()
                    {
                        open_update = true;
                    }
                } else if newer.is_some()
                    && ui
                        .link("New version available")
                        .on_hover_text(
                            "Look for the newest PrzmTerm, see what is new and install it",
                        )
                        .clicked()
                {
                    open_update = true;
                    recheck = true;
                }
                let weak = pane.transport.weak_algorithms();
                if !weak.is_empty() {
                    ui.label(
                        egui::RichText::new(" legacy ")
                            .color(theme::p().on_warning)
                            .background_color(theme::p().warning),
                    )
                    .on_hover_text(format!(
                        "This connection uses old, weak algorithms: {}.\n\
                         The equipment offers nothing newer.",
                        weak.join(", ")
                    ));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.log_button(ui, &mut actions);
                    self.mark_buttons(ui, &mut actions);
                    self.keywords_off_button(ui, &mut actions);
                    let split = self.tabs[self.active_tab].panes.len() > 1;
                    let broadcast = split && {
                        let button = if self.broadcast {
                            // Outlined in the same colour as the panes it types into.
                            let mark = broadcast_color();
                            egui::Button::new(icons::text_line(
                                ui,
                                icons::Icon::Broadcast,
                                "Typing to all",
                                mark,
                            ))
                            .fill(mark.gamma_multiply(0.12))
                            .stroke(egui::Stroke::new(1.0, mark))
                        } else {
                            egui::Button::selectable(
                                false,
                                (icons::rich(icons::Icon::Broadcast), "Send to all"),
                            )
                        };
                        ui.add(button)
                            .on_hover_text(if self.broadcast {
                                "What you type goes to every session in this tab. Click to stop."
                            } else {
                                "When on, what you type goes to every session in this tab"
                            })
                            .clicked()
                    };
                    if broadcast {
                        actions.push(Action::ToggleBroadcast);
                    }
                    if pane.origin.is_some()
                        && !pane.transport.is_closed()
                        && pane.transfer().is_none()
                        && ui
                            .button((icons::rich(icons::Icon::Transfer), "Transfer"))
                            .on_hover_text("Send or receive files with Zmodem, Ymodem or Xmodem")
                            .clicked()
                    {
                        actions.push(Action::TransferDialog(self.active_tab, true));
                    }
                    let (fill, text) = if self.buttons.visible {
                        (
                            Some(ui.visuals().selection.bg_fill),
                            Some(ui.visuals().selection.stroke.color),
                        )
                    } else {
                        (None, None)
                    };
                    if icons::icon_text_button(
                        ui,
                        icons::Icon::ButtonBar,
                        text.unwrap_or(ui.visuals().text_color()),
                        "Buttons",
                        fill,
                        text,
                    )
                    .on_hover_text("Show or hide the button bar")
                    .clicked()
                    {
                        actions.push(Action::ToggleButtons);
                    }
                    if let Some((t, p)) = pane.transfer() {
                        if ui
                            .button("Cancel")
                            .on_hover_text("Stop the transfer (Ctrl+C in the terminal too)")
                            .clicked()
                        {
                            actions.push(Action::CancelTransfer(self.active_tab));
                        }
                        let size = |n: u64| sftp::size_text(n);
                        let amount = match p.total {
                            Some(total) if total > 0 => format!(
                                "{} of {} ({}%)",
                                size(p.done),
                                size(total),
                                p.done * 100 / total
                            ),
                            _ => size(p.done),
                        };
                        let arrow = if t.sending {
                            icons::Icon::Up
                        } else {
                            icons::Icon::Down
                        };
                        ui.label(icons::text_line(
                            ui,
                            arrow,
                            &format!("{} {} {amount}", t.label, p.file),
                            theme::p().primary_text,
                        ));
                    }
                    if let Some(name) = pane.script_name() {
                        if ui
                            .button((icons::rich(icons::Icon::Stop), "Stop"))
                            .on_hover_text("Stop the script")
                            .clicked()
                        {
                            actions.push(Action::StopScript(self.active_tab));
                        }
                        ui.label(icons::text_line(
                            ui,
                            icons::Icon::Run,
                            name,
                            theme::p().primary_text,
                        ));
                    }
                    if pane.view.offer_break
                        && ui
                            .add_enabled(
                                !pane.transport.is_closed(),
                                egui::Button::new("Break").small(),
                            )
                            .on_hover_text(format!("Send BREAK{}", self.keys_hint("send_break")))
                            .clicked()
                    {
                        actions.push(Action::SendBreak);
                    }
                    if let Some((text, _)) = &self.status {
                        ui.separator();
                        // Long messages (paths) are cut; the whole text shows
                        // on hover.
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(text).color(theme::p().primary_text),
                            )
                            .truncate(),
                        );
                    }
                });
            });
        });
        if recheck {
            self.recheck_updates(ui.ctx());
        }
        if open_update {
            self.update_window = true;
        }
        if reset_zoom {
            self.tab_mut().pane_mut().view.reset_zoom();
        }

        // With both tabs taken off in View, no panel at all.
        if self.prefs.session_list.shown().is_none() {
            self.sessions_peek = None;
        } else if self.sessions_hidden {
            let rail = self.side_rail(ui);
            self.side_peek(ui, &mut actions, rail);
        } else {
            self.side_rail(ui);
            self.sessions_peek = None;
            let shown = egui::Panel::left(("sessions", self.sessions_pinnings))
                .frame(theme::sidebar(ui.style()))
                .resizable(true)
                .min_size(SESSIONS_NARROWEST)
                .default_size(self.sessions_width)
                .show(ui, |ui| self.side_page_ui(ui, &mut actions, true));
            self.sessions_width = shown.response.rect.width();
            self.keep_sessions_width(&ctx);
        }

        // Added after the session list: the tabs and buttons span the
        // terminal only, and the session list reaches up to the toolbar.
        self.tab_strip(ui, &mut actions);

        if self.buttons.visible {
            egui::Panel::bottom("buttons").show(ui, |ui| {
                if let Some(press) = self.buttons.show(ui, self.config_dir.as_deref()) {
                    actions.push(Action::Macro(press));
                }
                if let Some(err) = &self.buttons.error {
                    ui.colored_label(ui.visuals().error_fg_color, format!("Buttons: {err}"));
                }
            });
        }
        let modal = self.modal_open();
        self.terminal_area(ui, &mut actions);

        self.dialogs(&ctx);
        let vault_names = self.vault.names();
        self.buttons
            .dialogs(&ctx, self.config_dir.as_deref(), vault_names.as_deref());
        if let Some(dir) = self.config_dir.clone()
            && let Some(fix) = self.problems.show(&ctx, &self.sessions.errors, &dir)
        {
            self.fix_problem(fix, &dir);
        }
        if std::mem::take(&mut self.buttons.unlock_request) {
            self.vault
                .ask_unlock("Unlock the vault to list its entries.".into());
            self.master_for = Some(MasterFor::Buttons);
        }
        if std::mem::take(&mut self.buttons.master_request) {
            let vault = self
                .config_dir
                .as_deref()
                .is_some_and(|d| przmterm_session::vault::vault_path(d).is_file());
            if vault {
                self.vault.ask_master(
                    "This button types from the vault: enter the master password to change it."
                        .into(),
                );
                self.master_for = Some(MasterFor::Buttons);
            } else {
                // No vault: nothing to protect.
                self.buttons.master_given(self.config_dir.as_deref());
            }
        }
        if let Some(dir) = self.config_dir.clone() {
            let event = self.vault.show(&ctx, &dir);
            let master_for = match event {
                vault::VaultEvent::None => None,
                _ => self.master_for.take(),
            };
            let given = event == vault::VaultEvent::Unlocked;
            match event {
                vault::VaultEvent::Unlocked => actions.extend(self.after_unlock.take()),
                vault::VaultEvent::Cancelled => {
                    self.after_unlock = None;
                    // The vault stayed locked: the new password is dropped.
                    if self.vault_update_asked
                        && let Some((name, _)) = self.vault_update.take()
                    {
                        self.notice = Some(format!("The vault entry {name} was not updated."));
                    }
                }
                vault::VaultEvent::None => {}
            }
            match (master_for, given) {
                (Some(MasterFor::Buttons), true) => self.buttons.master_given(Some(&dir)),
                (Some(MasterFor::Buttons), false) => self.buttons.master_refused(),
                (Some(MasterFor::Keymap), true) => {
                    if let Some(editor) = &mut self.keymap_editor {
                        editor.master_given();
                    }
                }
                (Some(MasterFor::Keymap), false) => {
                    if let Some(editor) = &mut self.keymap_editor {
                        editor.master_refused();
                    }
                }
                (None, _) => {}
            }
        }
        if let Some(notice) = self.vault.notice.take() {
            self.notice = Some(notice);
        }
        // Give the keyboard back to the terminal when the last dialog closes.
        if modal && !self.modal_open() {
            self.tab_mut().pane_mut().view.focus();
        }

        for action in actions {
            self.apply(action, &ctx);
        }
        self.show_windows(&ctx);
        // A dialog in front has the keyboard and the pointer to itself:
        // Tab goes round its own controls, not the main window's behind it
        // (egui takes this from the next frame on).
        if self.modal_open() {
            ctx.memory_mut(|m| {
                let top = m
                    .layer_ids()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .find(|l| {
                        l.order == egui::Order::Middle
                            && m.areas().is_visible(l)
                            // The session list shown over the terminal is
                            // not a dialog.
                            && l.id != egui::Id::unique("sessions-peek")
                    });
                if let Some(top) = top {
                    m.set_modal_layer(top);
                }
            });
        }
        // A message set this frame shows on the next one.
        if self.notice.is_some() {
            ctx.request_repaint();
        }
    }
}

/// The Software Update window's width.
const UPDATE_WIDTH: f32 = 480.0;

/// The tallest the release notes get before they scroll.
const NOTES_HEIGHT: f32 = 240.0;

/// What the Software Update window is at. A check goes `Checking` to
/// `UpToDate`, `CheckFailed` (Try Again checks again) or `Newer`. A newer
/// release's `stage` is its download: none yet (or cancelled), then
/// `Fetching`, `Installing`, and `Installed` (restart to run it, or on
/// Windows to install the package), `Saved` for copies only downloaded to,
/// or `Failed` (Try Again downloads again).
enum UpdateView<'a> {
    Checking,
    UpToDate,
    CheckFailed(&'a str),
    Newer {
        found: &'a update::Found,
        stage: Option<&'a update::Stage>,
        /// Whether this copy is replaced in place (a release build), or
        /// the release only downloaded.
        installs: bool,
        skipped: bool,
    },
}

/// What a button of the Software Update window asked for.
enum UpdateDo {
    Install(update::Found),
    Cancel,
    Skip(String),
    Restart(update::Ready),
    Recheck,
    Close,
}

/// The Software Update window's contents: what `view` says (a line, or a
/// release's notes and how far its download got), the setting, a thin line
/// and the buttons, the same in every state.
fn update_body(
    ui: &mut egui::Ui,
    view: &UpdateView,
    rechecking: bool,
    check_at_start: &mut bool,
) -> Option<UpdateDo> {
    let pal = theme::p();
    ui.set_width(crate::theme::dialog_width(ui, UPDATE_WIDTH));
    ui.spacing_mut().item_spacing.y = 0.0;
    // Looking again, what was found before shown meanwhile.
    if rechecking {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak("Looking for a newer release…");
        });
        ui.add_space(10.0);
    }
    match view {
        UpdateView::Checking => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Looking for a newer release…");
            });
        }
        UpdateView::UpToDate => {
            ui.label(format!(
                "PrzmTerm {} is the newest version.",
                przmterm_core::VERSION
            ));
        }
        UpdateView::CheckFailed(e) => {
            ui.label("Could not reach GitHub to check.");
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new(*e).color(pal.text_secondary)).wrap());
        }
        UpdateView::Newer {
            found,
            stage,
            skipped,
            ..
        } => {
            update_release(ui, found, *skipped);
            update_status(ui, found, *stage);
        }
    }
    ui.add_space(14.0);
    crate::theme::checkbox(ui, check_at_start, "Check when PrzmTerm starts");
    ui.add_space(12.0);
    let line = ui.available_rect_before_wrap();
    ui.painter().hline(
        line.left()..=line.right(),
        line.top(),
        egui::Stroke::new(1.0, pal.border_subtle),
    );
    ui.add_space(12.0);
    let mut wanted = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if let UpdateView::Newer {
            found,
            stage: None | Some(update::Stage::Cancelled),
            ..
        } = view
            && crate::widgets::secondary_button(ui, "Skip This Version")
                .on_hover_text(
                    "This window no longer opens for it when PrzmTerm starts; it opens \
                     again for a newer one",
                )
                .clicked()
        {
            wanted = Some(UpdateDo::Skip(found.version.clone()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(asked) = update_actions(ui, view) {
                wanted = Some(asked);
            }
        });
    });
    wanted
}

/// The release found: its version (and from which, on a pill), and what
/// is new in it on a card that scrolls.
fn update_release(ui: &mut egui::Ui, found: &update::Found, skipped: bool) {
    let pal = theme::p();
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("PrzmTerm {} is available", found.version))
                .size(16.0)
                .family(theme::semibold()),
        );
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(pal.bg_input)
            .stroke(egui::Stroke::new(1.0, pal.border_subtle))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("{} → {}", przmterm_core::VERSION, found.version))
                        .font(theme::caption_font())
                        .color(pal.text_secondary),
                );
            });
    });
    if skipped {
        ui.add_space(4.0);
        ui.weak("You chose to skip this version.");
    }
    ui.add_space(16.0);
    // What is new, the release page at the right of its heading.
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("What's new").font(theme::section_font()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let link = ui
                .link(crate::icons::text_line(
                    ui,
                    crate::icons::Icon::External,
                    "Release page on GitHub",
                    pal.primary_text,
                ))
                .on_hover_text(&found.url);
            if link.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&found.url));
            }
        });
    });
    ui.add_space(8.0);
    // The bar keeps 4 points from the card's edges, over the text; the
    // text, 12 at the left and 8 short of the bar.
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(egui::Stroke::new(1.0, pal.border_subtle))
        .corner_radius(6)
        .inner_margin(egui::Margin {
            left: 12,
            right: 4,
            top: 4,
            bottom: 4,
        })
        .show(ui, |ui| {
            let area = egui::ScrollArea::vertical()
                .max_height(NOTES_HEIGHT)
                .auto_shrink([false, true]);
            // The words wrap 8 points short of the bar, which lies over them.
            let bar = egui::style::ScrollStyle {
                content_margin: egui::Margin {
                    right: 12,
                    ..egui::Margin::ZERO
                },
                ..crate::theme::thin_scroll()
            };
            // More below: the notes fade out at the bottom, so a cut line
            // does not end dry.
            let fade = Some((28.0, pal.bg_input));
            crate::theme::quiet_scroll_area_with(ui, area, bar, fade, |ui| {
                ui.add_space(8.0);
                update_notes(ui, &found.notes);
                ui.add_space(10.0);
            });
        });
}

/// How far the release's download got, under its notes: nothing before it
/// starts.
fn update_status(ui: &mut egui::Ui, found: &update::Found, stage: Option<&update::Stage>) {
    let pal = theme::p();
    let gap = |ui: &mut egui::Ui| ui.add_space(14.0);
    match stage {
        None | Some(update::Stage::Cancelled) => {
            if found.asset.is_none() {
                gap(ui);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "There is no file for this system in the release: see the release \
                             page.",
                        )
                        .color(pal.text_secondary),
                    )
                    .wrap(),
                );
            }
        }
        Some(update::Stage::Fetching { done, total }) => {
            gap(ui);
            let mb = |b: u64| b as f64 / 1_048_576.0;
            theme::progress(
                ui,
                (*total > 0).then_some(*done as f32 / *total as f32),
                &format!("Downloading… {:.1} of {:.1} MB", mb(*done), mb(*total)),
                ui.available_width(),
            );
        }
        Some(update::Stage::Installing) => {
            gap(ui);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking the signature and installing…");
            });
        }
        Some(update::Stage::Installed(start)) => {
            gap(ui);
            let (done, then) = if update::is_setup(&start.program) {
                (
                    format!("PrzmTerm {} is ready to install.", found.version),
                    "Restarting closes the open sessions and installs it (for everyone, \
                     Windows asks for an administrator). Until then this version keeps \
                     running.",
                )
            } else {
                (
                    format!("PrzmTerm {} is installed.", found.version),
                    "Restarting closes the open sessions. Until then this version keeps \
                     running.",
                )
            };
            ui.label(egui::RichText::new(done).family(theme::semibold()));
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new(then).color(pal.text_secondary)).wrap());
        }
        Some(update::Stage::Saved { file, why }) => {
            gap(ui);
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui.label(
                egui::RichText::new(format!("Downloaded and checked: {name}"))
                    .family(theme::semibold()),
            );
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(if cfg!(target_os = "macos") {
                    "Drag PrzmTerm to Applications in the window that opened, then start it \
                     again."
                } else {
                    "Replace this copy with the files in it, then start PrzmTerm again."
                })
                .wrap(),
            );
            if let Some(why) = why {
                ui.add_space(4.0);
                ui.weak(format!("Not installed for you: {why}."));
            }
        }
        Some(update::Stage::Failed(e)) => {
            gap(ui);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("The update failed: {e}"))
                        .color(ui.visuals().error_fg_color),
                )
                .wrap(),
            );
        }
    }
}

/// The buttons at the right of the Software Update window, the main one
/// rightmost, for what `view` is at.
fn update_actions(ui: &mut egui::Ui, view: &UpdateView) -> Option<UpdateDo> {
    use crate::widgets::{primary_button, secondary_button};
    let mut wanted = None;
    let mut ask = |clicked: bool, what: UpdateDo| {
        if clicked {
            wanted = Some(what);
        }
    };
    match view {
        UpdateView::Checking => ask(secondary_button(ui, "Close").clicked(), UpdateDo::Close),
        UpdateView::UpToDate => ask(primary_button(ui, "OK").clicked(), UpdateDo::Close),
        UpdateView::CheckFailed(_) => {
            ask(primary_button(ui, "Try Again").clicked(), UpdateDo::Recheck);
            ask(secondary_button(ui, "Close").clicked(), UpdateDo::Close);
        }
        UpdateView::Newer {
            found,
            stage,
            installs,
            ..
        } => match stage {
            None | Some(update::Stage::Cancelled) => {
                let (label, tip) = if *installs {
                    (
                        "Install and Restart",
                        "Downloads it, checks it against the release's signed checksums and \
                         installs it in place of this copy; then asks to restart",
                    )
                } else {
                    (
                        "Download",
                        "Downloads it to Downloads, checked against the release's signed \
                         checksums, and opens it",
                    )
                };
                let install = ui
                    .add_enabled_ui(found.asset.is_some(), |ui| primary_button(ui, label))
                    .inner
                    .on_hover_text(tip);
                ask(install.clicked(), UpdateDo::Install((*found).clone()));
                ask(secondary_button(ui, "Later").clicked(), UpdateDo::Close);
            }
            Some(update::Stage::Fetching { .. }) => {
                ask(
                    secondary_button(ui, "Cancel")
                        .on_hover_text("Closing the window keeps the download going")
                        .clicked(),
                    UpdateDo::Cancel,
                );
            }
            Some(update::Stage::Installing) => {
                ui.add_enabled_ui(false, |ui| secondary_button(ui, "Cancel"));
            }
            Some(update::Stage::Installed(start)) => {
                ask(
                    primary_button(ui, "Restart Now").clicked(),
                    UpdateDo::Restart(start.clone()),
                );
                ask(secondary_button(ui, "Later").clicked(), UpdateDo::Close);
            }
            Some(update::Stage::Saved { .. }) => {
                ask(primary_button(ui, "OK").clicked(), UpdateDo::Close);
            }
            Some(update::Stage::Failed(_)) => {
                ask(
                    primary_button(ui, "Try Again").clicked(),
                    UpdateDo::Install((*found).clone()),
                );
                ask(secondary_button(ui, "Later").clicked(), UpdateDo::Close);
            }
        },
    }
    wanted
}

/// A part of a release's notes.
#[derive(Debug, PartialEq, Eq)]
enum NoteBlock {
    Heading(String),
    Bullet(String),
    Paragraph(String),
}

/// A release's notes (the changelog's Markdown) as headings, bullets (with
/// their continuation lines) and paragraphs; a heading with nothing under
/// it before the next one is left out.
fn note_blocks(notes: &str) -> Vec<NoteBlock> {
    let mut blocks: Vec<NoteBlock> = Vec::new();
    // A blank line ends a bullet or a paragraph.
    let mut open = false;
    for line in notes.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            open = false;
        } else if let Some(h) = trimmed.strip_prefix('#') {
            blocks.push(NoteBlock::Heading(
                h.trim_start_matches('#').trim().to_string(),
            ));
            open = false;
        } else if let Some(item) = trimmed.strip_prefix("- ") {
            blocks.push(NoteBlock::Bullet(item.to_string()));
            open = true;
        } else if let Some(NoteBlock::Bullet(text) | NoteBlock::Paragraph(text)) =
            blocks.last_mut().filter(|_| open)
        {
            text.push(' ');
            text.push_str(trimmed);
        } else {
            blocks.push(NoteBlock::Paragraph(trimmed.to_string()));
            open = true;
        }
    }
    let mut kept: Vec<NoteBlock> = Vec::with_capacity(blocks.len());
    for block in blocks {
        if matches!(block, NoteBlock::Heading(_))
            && matches!(kept.last(), Some(NoteBlock::Heading(_)))
        {
            kept.pop();
        }
        kept.push(block);
    }
    if matches!(kept.last(), Some(NoteBlock::Heading(_))) {
        kept.pop();
    }
    kept
}

/// A release's notes, compact: headings in small capitals, bullets 3 points
/// apart with their wrapped lines under the text, `code` in the terminal
/// font; other marks are dropped.
fn update_notes(ui: &mut egui::Ui, notes: &str) {
    let blocks = note_blocks(notes);
    if blocks.is_empty() {
        ui.weak("No notes for this release.");
        return;
    }
    let pal = theme::p();
    let body = egui::FontId::proportional(theme::TEXT_BODY);
    let mono = egui::FontId::monospace(theme::TEXT_BODY - 1.0);
    let line_height = Some(theme::TEXT_BODY + 4.0);
    let format = |font: egui::FontId, color: egui::Color32| egui::TextFormat {
        font_id: font,
        color,
        line_height,
        ..Default::default()
    };
    let rich = |text: &str| {
        let mut job = egui::text::LayoutJob::default();
        // [label](url) shows the label.
        let mut plain = String::new();
        let mut rest = text;
        while let Some(open) = rest.find('[') {
            match rest[open..].find("](").zip(rest[open..].find(')')) {
                Some((mid, close)) if mid < close => {
                    plain.push_str(&rest[..open]);
                    plain.push_str(&rest[open + 1..open + mid]);
                    rest = &rest[open + close + 1..];
                }
                _ => {
                    plain.push_str(&rest[..=open]);
                    rest = &rest[open + 1..];
                }
            }
        }
        plain.push_str(rest);
        for (i, part) in plain.split('`').enumerate() {
            if i % 2 == 1 {
                job.append(part, 0.0, format(mono.clone(), pal.text_primary));
            } else {
                job.append(
                    &part.replace('*', ""),
                    0.0,
                    format(body.clone(), pal.text_primary),
                );
            }
        }
        job
    };
    ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
    let mut first = true;
    for block in blocks {
        match block {
            NoteBlock::Heading(text) => {
                if !first {
                    ui.add_space(10.0);
                }
                let mut heading = format(
                    egui::FontId::new(theme::caption_font().size, theme::semibold()),
                    pal.text_secondary,
                );
                heading.extra_letter_spacing = 0.6;
                ui.label(egui::text::LayoutJob::single_section(
                    text.to_uppercase(),
                    heading,
                ));
                ui.add_space(3.0);
            }
            NoteBlock::Bullet(text) => {
                if !first {
                    ui.add_space(3.0);
                }
                ui.horizontal_top(|ui| {
                    ui.label(egui::text::LayoutJob::single_section(
                        "•".into(),
                        format(body.clone(), pal.text_secondary),
                    ));
                    ui.add(egui::Label::new(rich(&text)).wrap());
                });
            }
            NoteBlock::Paragraph(text) => {
                if !first {
                    ui.add_space(6.0);
                }
                ui.add(egui::Label::new(rich(&text)).wrap());
            }
        }
        first = false;
    }
}

/// Underlines the first letter of a menu bar title drawn in `response`:
/// the access letter that opens it with Alt.
fn menu_letter_line(ui: &egui::Ui, response: &egui::Response, title: &str, font: &egui::FontId) {
    let galley = ui.fonts_mut(|f| {
        f.layout_no_wrap(title.to_string(), font.clone(), egui::Color32::PLACEHOLDER)
    });
    let Some(row) = galley.rows.first() else {
        return;
    };
    let Some(glyph) = row.row.glyphs.first() else {
        return;
    };
    let text = egui::Align2::LEFT_CENTER.align_size_within_rect(
        galley.size(),
        response.rect.shrink2(ui.spacing().button_padding),
    );
    let left = text.left() + row.pos.x + glyph.pos.x + glyph.uv_rect.offset.x;
    let y = (text.top() + row.pos.y + glyph.pos.y + 2.0).round() + 0.5;
    let color = ui.style().interact(response).text_color();
    ui.painter().hline(
        left..=left + glyph.uv_rect.size.x,
        y,
        egui::Stroke::new(1.0, color),
    );
}

#[cfg(test)]
mod tests {
    use super::{
        BigPaste, InFront, NoteBlock, PASTE_EDIT_LINES, Session, note_blocks, paste_body,
        thousands, unused_accounts,
    };
    use eframe::egui;
    use std::path::PathBuf;

    /// A line break typed after the last line changes what the window
    /// says: the keyboard stays in the text, not taken back to Paste.
    #[test]
    fn a_line_break_typed_in_the_paste_keeps_the_keyboard_in_the_text() {
        let ctx = egui::Context::default();
        let text_id = egui::Id::unique("paste-text-test");
        let mut text = "show version\nshow clock".to_owned();
        let frame = |text: &mut String, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 700.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Window::new("Paste").show(ui.ctx(), |ui| {
                    paste_body(ui, text, None, text_id, None);
                });
            });
            out.textures_delta.clear();
            ctx.memory(|m| m.focused())
        };
        let start = frame(&mut text, vec![]);
        assert!(
            start.is_some_and(|id| id != text_id),
            "Paste has the keyboard"
        );
        ctx.memory_mut(|m| m.request_focus(text_id));
        frame(&mut text, vec![]);
        let mut state = egui::TextEdit::load_state(&ctx, text_id).expect("the text box");
        let end = egui::text::CCursor::new(text.chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(&ctx, text_id);
        let enter = |pressed| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut text, vec![enter(true), enter(false)]);
        assert_eq!(text, "show version\nshow clock\n");
        for _ in 0..3 {
            assert_eq!(frame(&mut text, vec![]), Some(text_id));
        }
    }

    /// The arrows on the paste window's buttons stay in it: ← and → go
    /// from one button to the other, ↑ to the end of the text, ↓ nowhere;
    /// never to the buttons of the window behind.
    #[test]
    fn the_arrows_on_the_paste_buttons_stay_in_the_window() {
        let ctx = egui::Context::default();
        let text_id = egui::Id::unique("paste-text-arrows");
        let mut text = "show version\nshow clock\n".to_owned();
        let key = |key| {
            [true, false].map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
        };
        let behind = std::cell::Cell::new(Vec::new());
        let frame = |text: &mut String, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 700.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                // Buttons all round the window, behind it.
                let mut ids = Vec::new();
                for y in [20.0, 650.0] {
                    for x in [20.0, 500.0, 940.0] {
                        let at =
                            egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(40.0, 20.0));
                        ids.push(ui.put(at, egui::Button::new("x")).id);
                    }
                }
                behind.set(ids);
                egui::Window::new("Paste")
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(ui.ctx(), |ui| {
                        paste_body(ui, text, None, text_id, None);
                    });
            });
            out.textures_delta.clear();
            ctx.memory(|m| m.focused())
        };
        let paste = frame(&mut text, vec![]).expect("Paste has the keyboard");
        frame(&mut text, vec![]);
        let mut seen = vec![];
        for k in [
            egui::Key::ArrowDown,
            egui::Key::ArrowRight,
            egui::Key::ArrowLeft,
        ] {
            frame(&mut text, key(k).into());
            seen.push(frame(&mut text, vec![]));
        }
        let cancel = seen[2].expect("on Cancel");
        assert_eq!(&seen[..2], &[Some(paste), Some(paste)]);
        assert_ne!(cancel, paste);
        frame(&mut text, key(egui::Key::ArrowDown).into());
        assert_eq!(frame(&mut text, vec![]), Some(cancel));
        frame(&mut text, key(egui::Key::ArrowUp).into());
        assert_eq!(frame(&mut text, vec![]), Some(text_id));
        // On at the end of the text, to go on typing.
        let state = egui::TextEdit::load_state(&ctx, text_id).expect("the text box");
        let end = egui::text::CCursor::new(text.chars().count());
        assert_eq!(state.cursor.char_range().map(|r| r.primary), Some(end));
        let behind = behind.take();
        assert!(!behind.contains(&cancel) && !behind.contains(&paste));
    }

    /// ↑ from the buttons brings the end of the text into view every
    /// time, also when the cursor was there already and the text was
    /// scrolled away from it.
    #[test]
    fn up_from_the_paste_buttons_shows_the_end_of_the_text_every_time() {
        let ctx = egui::Context::default();
        let text_id = egui::Id::unique("paste-text-up");
        let mut text: String = (1..=60).map(|i| format!("show interface {i}\n")).collect();
        text.push_str("show clock");
        let mut time = 0.0;
        let mut frame = |text: &mut String, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 700.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Window::new("Paste")
                    .fixed_size(egui::vec2(700.0, 400.0))
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(ui.ctx(), |ui| {
                        paste_body(ui, text, None, text_id, None);
                    });
            });
            out.textures_delta.clear();
            ctx.memory(|m| m.focused())
        };
        let up = || {
            [true, false].map(|pressed| egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
        };
        let paste = frame(&mut text, vec![]).expect("Paste has the keyboard");
        frame(&mut text, vec![]);
        let settle = |frame: &mut dyn FnMut(&mut String, Vec<egui::Event>) -> Option<egui::Id>,
                      text: &mut String| {
            for _ in 0..30 {
                frame(text, vec![]);
            }
            ctx.read_response(text_id)
                .expect("the text box")
                .rect
                .bottom()
        };
        frame(&mut text, up().into());
        let shown = settle(&mut frame, &mut text);
        // The text scrolled back up with the wheel, the keyboard back on
        // Paste, and up again: the end is shown again.
        let over = egui::pos2(500.0, 350.0);
        frame(
            &mut text,
            vec![
                egui::Event::PointerMoved(over),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 5000.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
        let scrolled = settle(&mut frame, &mut text);
        assert!(
            scrolled > shown + 100.0,
            "scrolled up: {scrolled} > {shown}"
        );
        ctx.memory_mut(|m| m.request_focus(paste));
        frame(&mut text, vec![]);
        frame(&mut text, up().into());
        assert_eq!(settle(&mut frame, &mut text), shown);
    }

    #[test]
    fn a_paste_too_long_to_edit_is_indexed_by_line() {
        assert!(BigPaste::of("show version\nshow clock\n").is_none());
        let text: String = (0..=PASTE_EDIT_LINES)
            .map(|i| format!("line {i}\n"))
            .collect();
        let big = BigPaste::of(&text).expect("too long to edit");
        // Every line, and the empty one after the last line break.
        assert_eq!(big.starts.len(), PASTE_EDIT_LINES + 2);
        assert_eq!(big.line(&text, 0), "line 0");
        assert_eq!(
            big.line(&text, PASTE_EDIT_LINES),
            format!("line {PASTE_EDIT_LINES}")
        );
        assert_eq!(big.line(&text, PASTE_EDIT_LINES + 1), "");
        assert_eq!(big.chars, text.chars().count());
        assert_eq!(thousands(7), "7");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(thousands(130_000), "130,000");
        assert_eq!(thousands(5_088_895), "5,088,895");
    }

    #[test]
    fn release_notes_leave_out_headings_with_nothing_under_them() {
        let blocks = note_blocks(
            "### Added\n\n- One\n  more.\n- Two\n\n### Changed\n\n### Fixed\n\n- Three\n\n### Removed\n",
        );
        assert_eq!(
            blocks,
            [
                NoteBlock::Heading("Added".into()),
                NoteBlock::Bullet("One more.".into()),
                NoteBlock::Bullet("Two".into()),
                NoteBlock::Heading("Fixed".into()),
                NoteBlock::Bullet("Three".into()),
            ]
        );
        assert!(note_blocks("### Changed\n").is_empty());
    }

    #[test]
    fn a_password_shared_with_a_session_that_stays_is_kept() {
        let at = |path: &str, address: &str| {
            let mut s = Session::quick_connect(address).unwrap();
            s.path = PathBuf::from(path);
            s
        };
        let root = at("10.0.0.1.toml", "ops@10.0.0.1");
        let copy = at("Old/10.0.0.1.toml", "ops@10.0.0.1");
        let alone = at("Old/r2.toml", "ops@10.0.0.2");
        let twice = at("Old/r2 (2).toml", "ops@10.0.0.2");
        let all = [&root, &copy, &alone, &twice];
        let none_noted = std::collections::BTreeSet::new();
        assert_eq!(
            unused_accounts(&[&copy, &alone, &twice], &all, &none_noted),
            ["ops@10.0.0.2:22"],
            "10.0.0.1's is still used at the top; 10.0.0.2's once"
        );
        assert_eq!(
            unused_accounts(&[&root, &copy], &all, &none_noted),
            ["ops@10.0.0.1:22"]
        );
        let none = Session::quick_connect("10.0.0.3").unwrap();
        assert!(
            unused_accounts(&[&none], &[&none], &none_noted).is_empty(),
            "no user, no password noted"
        );
    }

    #[test]
    fn a_password_saved_for_a_user_typed_at_login_goes_with_its_session() {
        let at = |path: &str, address: &str| {
            let mut s = Session::quick_connect(address).unwrap();
            s.path = PathBuf::from(path);
            s
        };
        let noted: std::collections::BTreeSet<String> =
            ["ops@10.0.0.3:22".to_string(), "ops@10.0.0.4:22".to_string()].into();
        let typed = at("r3.toml", "10.0.0.3");
        let other = at("r4.toml", "10.0.0.4");
        assert_eq!(typed.password_accounts(&noted), ["ops@10.0.0.3:22"]);
        assert_eq!(
            unused_accounts(&[&typed], &[&typed, &other], &noted),
            ["ops@10.0.0.3:22"]
        );
        // Another session without a user to the same place keeps it.
        let twin = at("Old/r3.toml", "10.0.0.3");
        assert!(unused_accounts(&[&typed], &[&typed, &twin], &noted).is_empty());
        // A session with its own user name has only its own account.
        let named = at("r3 admin.toml", "admin@10.0.0.3");
        assert_eq!(named.password_accounts(&noted), ["admin@10.0.0.3:22"]);
    }

    #[test]
    fn keys_arriving_count_as_the_window_in_front() {
        let mut in_front = InFront::default();
        let frame = |focused: bool, typed: bool| {
            let mut raw = egui::RawInput {
                focused,
                ..Default::default()
            };
            if typed {
                raw.events.push(egui::Event::Text("a".into()));
            }
            raw
        };
        // Said not in front, nothing typed: left as it is.
        let mut raw = frame(false, false);
        in_front.fix(&mut raw);
        assert!(!raw.focused);
        // Keys arrive: in front, and still on the frames after them.
        let mut raw = frame(false, true);
        in_front.fix(&mut raw);
        assert!(raw.focused);
        let mut raw = frame(false, false);
        in_front.fix(&mut raw);
        assert!(raw.focused);
        // The system speaks again: it is believed.
        let mut raw = frame(true, false);
        in_front.fix(&mut raw);
        assert!(raw.focused);
        let mut raw = frame(false, false);
        in_front.fix(&mut raw);
        assert!(!raw.focused);
    }

    use super::*;

    #[test]
    fn a_tab_icon_keeps_its_hue_and_shows() {
        let green = egui::Color32::from_rgb(0x22, 0xc5, 0x5e);
        // On the terminal's dark grey: unchanged.
        let dark = egui::Color32::from_rgb(0x18, 0x18, 0x1b);
        assert_eq!(legible_on(green, dark), green);
        // On a green or a yellow tab: a darker green that reads.
        for tab in [green, egui::Color32::from_rgb(0xe8, 0xc5, 0x3a)] {
            let c = legible_on(green, tab);
            assert!(contrast(c, tab) >= 3.0, "{tab:?}");
            let [r, g, b, _] = c.to_array();
            assert!(g > r && g > b, "still green: {c:?}");
        }
    }

    #[test]
    fn a_tab_title_reads_on_any_colour() {
        // Every 32nd step of red, green and blue: the title's colour reads
        // at 4.5 to 1 at least.
        for r in (0..=255).step_by(32) {
            for g in (0..=255).step_by(32) {
                for b in (0..=255).step_by(32) {
                    let bg = egui::Color32::from_rgb(r as u8, g as u8, b as u8);
                    assert!(contrast(readable_on(bg), bg) >= 4.5, "{bg:?}");
                }
            }
        }
        assert_eq!(
            readable_on(egui::Color32::from_rgb(0xe8, 0xc5, 0x3a)),
            BLACK_TEXT
        );
        assert_eq!(
            readable_on(egui::Color32::from_rgb(0x25, 0x63, 0xeb)),
            WHITE_TEXT
        );
        assert!((contrast(egui::Color32::BLACK, egui::Color32::WHITE) - 21.0).abs() < 0.01);
    }

    fn tab(labels: &[&str]) -> Tab {
        let mut panes = labels.iter().map(|l| {
            let mut p = Pane::launcher();
            p.label = l.to_string();
            p
        });
        let mut tab = Tab::new(panes.next().unwrap());
        tab.panes.extend(panes);
        tab
    }

    #[test]
    fn long_log_names_keep_both_ends() {
        assert_eq!(short_name("sw-20261102.log"), "sw-20261102.log");
        let long = "core-switch-datacenter-sao-paulo-20261102-221500.log";
        let short = short_name(long);
        assert_eq!(short.chars().count(), 31);
        assert!(short.starts_with("core-switch-dat") && short.ends_with("1102-221500.log"));
    }

    fn labels(tabs: &[Tab]) -> Vec<Vec<String>> {
        tabs.iter()
            .map(|t| t.panes.iter().map(|p| p.label.clone()).collect())
            .collect()
    }

    #[test]
    fn separating_gives_panes_their_own_tabs_and_closes_nothing() {
        let mut tabs = vec![tab(&["x"]), tab(&["a", "b", "c"]), tab(&["y"])];
        tabs[1].active = 1;
        let shown = separate_panes(&mut tabs, 1, Some(1));
        assert_eq!(
            labels(&tabs),
            [vec!["x"], vec!["a", "c"], vec!["b"], vec!["y"]]
        );
        assert_eq!(shown, 2, "the moved pane is shown");
        assert_eq!(tabs[1].active, 1);
        let shown = separate_panes(&mut tabs, 1, None);
        assert_eq!(
            labels(&tabs),
            [vec!["x"], vec!["a"], vec!["c"], vec!["b"], vec!["y"]]
        );
        assert_eq!(shown, 1);
        assert_eq!(separate_panes(&mut tabs, 0, None), 0, "a single pane stays");
        assert_eq!(tabs.len(), 5);
    }

    #[test]
    fn the_last_row_keeps_room_for_plus() {
        use super::last_row_used;
        // Rows 1000 wide, tabs 240, gap 2: four a row.
        let tabs = |n: usize| vec![None; n];
        assert_eq!(last_row_used(&tabs(4), 240.0, 1000.0, 2.0), 968.0);
        assert_eq!(last_row_used(&tabs(5), 240.0, 1000.0, 2.0), 242.0);
        assert_eq!(last_row_used(&tabs(8), 240.0, 1000.0, 2.0), 968.0);
        // A label that fits but whose first tab does not: both go down.
        let mut items = tabs(3);
        items.push(Some(60.0));
        items.push(None);
        assert_eq!(last_row_used(&items, 240.0, 1000.0, 2.0), 304.0);
    }

    #[test]
    fn tabs_of_one_session_keep_their_numbers() {
        let keys = |list: &[Option<&'static str>]| list.to_vec();
        let none = [None; 5];
        // Open once: no number; the shell (None): never.
        assert_eq!(
            copy_numbers(&keys(&[Some("a"), None, Some("b")]), &none, true),
            vec![None, None, None]
        );
        // Three tabs of a, one of b, numbered left to right at first.
        let first = copy_numbers(
            &keys(&[Some("a"), Some("b"), Some("a"), None, Some("a")]),
            &none,
            true,
        );
        assert_eq!(first, vec![Some(1), None, Some(2), None, Some(3)]);
        // a (3) moved next to a (1), as into its group: it stays 3.
        assert_eq!(
            copy_numbers(
                &keys(&[Some("a"), Some("a"), Some("b"), Some("a"), None]),
                &[Some(1), Some(3), None, Some(2), None],
                true
            ),
            vec![Some(1), Some(3), None, Some(2), None]
        );
        // a (1) closed: the others keep 2 and 3; a new one takes 1.
        assert_eq!(
            copy_numbers(
                &keys(&[Some("a"), Some("a"), Some("a")]),
                &[Some(3), Some(2), None],
                true
            ),
            vec![Some(3), Some(2), Some(1)]
        );
        // One left: no number; a second one: both numbered again.
        assert_eq!(
            copy_numbers(&keys(&[Some("a")]), &[Some(2)], true),
            vec![None]
        );
        assert_eq!(
            copy_numbers(&keys(&[Some("a"), Some("a")]), &[None, None], true),
            vec![Some(1), Some(2)]
        );
        // Turned off in Settings.
        assert_eq!(
            copy_numbers(&keys(&[Some("a"), Some("a")]), &[Some(1), Some(2)], false),
            vec![None, None]
        );
    }

    #[test]
    fn a_title_bar_double_click_does_as_the_system_says() {
        assert_eq!(TitleClick::from_setting(None), TitleClick::Zoom);
        assert_eq!(TitleClick::from_setting(Some("Maximize")), TitleClick::Zoom);
        assert_eq!(TitleClick::from_setting(Some("Fill")), TitleClick::Zoom);
        assert_eq!(
            TitleClick::from_setting(Some("Minimize")),
            TitleClick::Minimize
        );
        assert_eq!(TitleClick::from_setting(Some("None")), TitleClick::Nothing);
    }

    #[test]
    fn panes_and_their_gaps_cover_the_area_once() {
        // Every point of the area, in every layout of up to 7 panes: under
        // exactly one pane or gap, so a see-through background is painted
        // once everywhere.
        let area = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(803.0, 517.0));
        let gap = 4.0;
        for layout in Layout::ALL {
            for n in 1..=7 {
                let mut parts: Vec<egui::Rect> =
                    (0..n).map(|i| layout.rect(area, i, n, gap)).collect();
                parts.extend(layout.gaps(area, n, gap));
                let mut y = area.top() + 0.25;
                while y < area.bottom() {
                    let mut x = area.left() + 0.25;
                    while x < area.right() {
                        let p = egui::pos2(x, y);
                        let under = parts
                            .iter()
                            .filter(|r| {
                                r.min.x <= p.x && p.x < r.max.x && r.min.y <= p.y && p.y < r.max.y
                            })
                            .count();
                        assert_eq!(under, 1, "{} panes, {p:?}", n);
                        x += 1.5;
                    }
                    y += 1.5;
                }
            }
        }
    }

    #[test]
    fn the_grid_puts_two_per_row_and_a_last_odd_pane_across() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 90.0));
        let r = |i, n| Layout::Grid.rect(area, i, n, 0.0);
        assert_eq!(
            r(0, 2),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(50.0, 90.0))
        );
        assert_eq!(
            r(1, 3),
            egui::Rect::from_min_max(egui::pos2(50.0, 0.0), egui::pos2(100.0, 45.0))
        );
        assert_eq!(
            r(2, 3),
            egui::Rect::from_min_max(egui::pos2(0.0, 45.0), egui::pos2(100.0, 90.0))
        );
        assert_eq!(
            r(3, 4),
            egui::Rect::from_min_max(egui::pos2(50.0, 45.0), egui::pos2(100.0, 90.0))
        );
        assert_eq!(r(4, 5).min, egui::pos2(0.0, 60.0));
        assert_eq!(r(4, 5).width(), 100.0);
    }

    #[test]
    fn split_moves_panes_from_other_tabs_and_drops_empty_tabs() {
        let mut tabs = vec![tab(&["a"]), tab(&["b1", "b2"]), tab(&["c"]), tab(&["d"])];
        tabs[1].active = 1;
        // Into "c": all of tab 0, the first pane of tab 1.
        let into = merge_panes(&mut tabs, 2, &[(1, 0), (0, 0), (2, 0), (9, 9)]);
        assert_eq!(
            labels(&tabs),
            [vec!["b2"], vec!["c", "a", "b1"], vec!["d"]],
            "picks keep the tab order; its own pane and bad indices are ignored"
        );
        assert_eq!(into, 1);
        assert_eq!(tabs[1].active, 2, "the last pane moved in is active");
        assert_eq!(tabs[0].active, 0, "the tab that lost a pane stays valid");
    }
}
