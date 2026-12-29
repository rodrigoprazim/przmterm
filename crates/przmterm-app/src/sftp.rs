//! The SFTP browser (also for SCP sessions): a window per session to move around the remote
//! folders, upload (also by dropping files on it) and download files or
//! folders, create folders, rename and delete.

use crate::theme::FitScreen as _;
use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui;
use przmterm_transport::sftp::{Entry, SftpClient, SftpEvent, join, parent};

/// The column the list is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Name,
    Size,
    Modified,
    Permissions,
}

/// Sorts a listing by `by`, folders always first; equal values by name.
fn sort_entries(entries: &mut [Entry], by: SortBy, ascending: bool) {
    let name = |e: &Entry| e.name.to_lowercase();
    entries.sort_by(|a, b| {
        let order = match by {
            SortBy::Name => std::cmp::Ordering::Equal,
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Modified => a.modified.cmp(&b.modified),
            SortBy::Permissions => a.permissions.cmp(&b.permissions),
        }
        .then_with(|| name(a).cmp(&name(b)));
        let order = if ascending { order } else { order.reverse() };
        b.is_dir.cmp(&a.is_dir).then(order)
    });
}

enum State {
    Running,
    Done,
    Failed(String),
}

struct Transfer {
    id: u64,
    /// An upload (else a download).
    up: bool,
    label: String,
    done: u64,
    total: u64,
    state: State,
}

/// What a dialog of the browser is asking.
enum Ask {
    /// The SCP shell (`sudo su -`…) asks for a password; the text says why.
    Password {
        why: String,
        text: zeroize::Zeroizing<String>,
    },
    NewFolder(String),
    Rename {
        from: String,
        to: String,
    },
    Delete(Vec<(String, bool)>),
}

pub struct SftpBrowser {
    /// The session's name, for the title.
    pub name: String,
    /// `SFTP` or `SCP`, for the title.
    protocol: &'static str,
    id: u64,
    client: SftpClient,
    ready: bool,
    dir: String,
    path_edit: String,
    entries: Vec<Entry>,
    selected: BTreeSet<String>,
    transfers: Vec<Transfer>,
    next_id: u64,
    ask: Option<Ask>,
    error: Option<String>,
    closed: Option<String>,
    /// Where the last download went, to start there next time.
    last_download: Option<PathBuf>,
    /// Show names starting with a dot.
    hidden: bool,
    /// Dragging a selection box: where it started, and what was selected
    /// before (kept with Ctrl/⌘).
    drag_from: Option<(egui::Pos2, BTreeSet<String>)>,
    /// The last row clicked, for Shift+click ranges.
    anchor: Option<String>,
    /// What was typed to find a name (the list has the keys), and when the
    /// last key came: a pause starts a new search.
    typed: String,
    typed_at: f64,
    /// The column the list is sorted by, and whether ascending.
    sort: (SortBy, bool),
    /// The widths of Name, Size and Modified, as parts of the list's
    /// width (Permissions takes the rest). Dragging a header's edge
    /// changes them.
    columns: [f32; 3],
    /// The SCP shell the session runs its commands in, if one is set.
    shell: Option<String>,
    /// It could not start and the user went on without it.
    without_shell: bool,
    /// The height of what is under the list (hint, transfers), as drawn
    /// last time: the list takes the rest of the window, no more, so the
    /// window keeps the size it is given.
    footer_h: f32,
}

/// What a right-click menu of the list asks for.
enum MenuChoice {
    /// Open this folder.
    Open(String),
    Download(Vec<String>),
    Rename(String),
    Delete(Vec<(String, bool)>),
    /// Copy these names' full paths.
    CopyPath(Vec<String>),
    CopyName(Vec<String>),
    /// Copy the folder shown's path.
    CopyFolderPath,
    NewFolder,
    UploadFiles,
    UploadFolder,
    Refresh,
}

/// The menu of files and folders right-clicked (`targets`: name, folder).
fn item_menu(ui: &mut egui::Ui, targets: &[(String, bool)]) -> Option<MenuChoice> {
    let mut chosen = None;
    let names: Vec<String> = targets.iter().map(|(n, _)| n.clone()).collect();
    let one = targets.len() == 1;
    if targets.len() > 1 {
        ui.weak(format!("{} selected", targets.len()));
        ui.separator();
    }
    if let [(name, true)] = targets
        && ui.button("Open").clicked()
    {
        chosen = Some(MenuChoice::Open(name.clone()));
    }
    if ui.button("Download").clicked() {
        chosen = Some(MenuChoice::Download(names.clone()));
    }
    ui.separator();
    if ui.add_enabled(one, egui::Button::new("Rename")).clicked() {
        chosen = Some(MenuChoice::Rename(names[0].clone()));
    }
    if ui.button("Delete").clicked() {
        chosen = Some(MenuChoice::Delete(targets.to_vec()));
    }
    ui.separator();
    let path = if one { "Copy Path" } else { "Copy Paths" };
    if ui.button(path).clicked() {
        chosen = Some(MenuChoice::CopyPath(names.clone()));
    }
    let name = if one { "Copy Name" } else { "Copy Names" };
    if ui.button(name).clicked() {
        chosen = Some(MenuChoice::CopyName(names));
    }
    ui.separator();
    if let Some(c) = folder_items(ui) {
        chosen = Some(c);
    }
    if chosen.is_some() {
        ui.close();
    }
    chosen
}

/// The menu of the folder shown (right-click on the list's empty part).
fn folder_menu(ui: &mut egui::Ui) -> Option<MenuChoice> {
    let mut chosen = folder_items(ui);
    ui.separator();
    if ui.button("Copy Folder Path").clicked() {
        chosen = Some(MenuChoice::CopyFolderPath);
    }
    if chosen.is_some() {
        ui.close();
    }
    chosen
}

/// What can be done in the folder shown.
fn folder_items(ui: &mut egui::Ui) -> Option<MenuChoice> {
    let mut chosen = None;
    if ui.button("New Folder").clicked() {
        chosen = Some(MenuChoice::NewFolder);
    }
    if ui.button("Upload Files").clicked() {
        chosen = Some(MenuChoice::UploadFiles);
    }
    if ui.button("Upload Folder").clicked() {
        chosen = Some(MenuChoice::UploadFolder);
    }
    if ui.button("Refresh").clicked() {
        chosen = Some(MenuChoice::Refresh);
    }
    chosen
}

/// The window's size when it opens.
const SIZE: egui::Vec2 = egui::vec2(760.0, 520.0);
/// The columns' widths to start with, and after a double-click on an edge.
const COLUMNS: [f32; 3] = [0.46, 0.14, 0.2];
/// The narrowest a column gets.
const MIN_COLUMN: f32 = 60.0;

/// `1.2 MB`.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// `drwxr-xr-x` from Unix mode bits.
pub fn mode_text(mode: u32, is_dir: bool) -> String {
    let mut s = String::with_capacity(10);
    s.push(if is_dir { 'd' } else { '-' });
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 7;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    s
}

impl SftpBrowser {
    /// A question is open: a password, a new folder's or a new name, or
    /// a deletion to confirm.
    pub fn asking(&self) -> bool {
        self.ask.is_some()
    }

    pub fn new(name: String, id: u64, client: SftpClient, protocol: &'static str) -> Self {
        Self {
            name,
            protocol,
            id,
            client,
            ready: false,
            dir: String::new(),
            path_edit: String::new(),
            entries: Vec::new(),
            selected: BTreeSet::new(),
            transfers: Vec::new(),
            next_id: 1,
            ask: None,
            error: None,
            closed: None,
            last_download: dirs::download_dir(),
            hidden: false,
            drag_from: None,
            anchor: None,
            typed: String::new(),
            typed_at: 0.0,
            sort: (SortBy::Name, true),
            columns: COLUMNS,
            footer_h: 40.0,
            shell: None,
            without_shell: false,
        }
    }

    /// The SCP shell (`sudo su -`…) the session uses, to offer going on
    /// without it if it cannot start.
    pub fn with_shell(mut self, shell: Option<String>) -> Self {
        self.shell = shell.filter(|s| !s.trim().is_empty());
        self
    }

    fn go(&mut self, dir: &str) {
        self.client.list(dir);
    }

    fn start_upload(&mut self, local: PathBuf) {
        let id = self.next_id;
        self.next_id += 1;
        let label = local
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.client.upload(id, local, &self.dir);
        self.transfers.push(Transfer {
            id,
            up: true,
            label,
            done: 0,
            total: 0,
            state: State::Running,
        });
    }

    fn start_downloads(&mut self, names: Vec<String>) {
        if names.is_empty() {
            return;
        }
        let mut picker = rfd::FileDialog::new().set_title("Download to this folder");
        if let Some(dir) = &self.last_download {
            picker = picker.set_directory(dir);
        }
        let Some(folder) = picker.pick_folder() else {
            return;
        };
        for name in names {
            // The listing's name becomes a file here: a server could send
            // one that leaves the folder (`../x`, `/Users/…`).
            if let Err(e) = przmterm_transport::names::check_name(&name) {
                self.error = Some(format!("Download refused: {e}"));
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;
            // Never overwrite: "name (2)" if it is there already.
            let mut target = folder.join(&name);
            let mut n = 2;
            while target.exists() {
                let path = std::path::Path::new(&name);
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                target = folder.join(match path.extension() {
                    Some(ext) => format!("{stem} ({n}).{}", ext.to_string_lossy()),
                    None => format!("{stem} ({n})"),
                });
                n += 1;
            }
            self.client.download(id, &join(&self.dir, &name), target);
            self.transfers.push(Transfer {
                id,
                up: false,
                label: name.clone(),
                done: 0,
                total: 0,
                state: State::Running,
            });
        }
        self.last_download = Some(folder);
    }

    fn handle(&mut self, event: SftpEvent) {
        match event {
            SftpEvent::Ready { home } => {
                self.ready = true;
                self.go(&home);
            }
            SftpEvent::Listing { dir, entries } => {
                if dir != self.dir {
                    self.selected.clear();
                }
                self.selected
                    .retain(|s| entries.iter().any(|e| &e.name == s));
                self.path_edit = dir.clone();
                self.dir = dir;
                self.entries = entries;
                sort_entries(&mut self.entries, self.sort.0, self.sort.1);
                self.error = None;
            }
            SftpEvent::Progress { id, done, total } => {
                if let Some(t) = self.transfers.iter_mut().find(|t| t.id == id) {
                    t.done = done;
                    t.total = total;
                }
            }
            SftpEvent::TransferDone { id, result } => {
                if let Some(t) = self.transfers.iter_mut().find(|t| t.id == id) {
                    t.state = match result {
                        Ok(()) => State::Done,
                        Err(e) => State::Failed(e),
                    };
                }
            }
            SftpEvent::Changed { dir } => {
                if dir == self.dir || self.dir.is_empty() {
                    let d = self.dir.clone();
                    self.go(&d);
                }
            }
            SftpEvent::Failed { what, error } => self.error = Some(format!("{what}: {error}")),
            SftpEvent::Closed(why) => self.closed = Some(why),
            SftpEvent::PasswordNeeded(why) => {
                self.ask = Some(Ask::Password {
                    why,
                    text: zeroize::Zeroizing::new(String::new()),
                });
            }
        }
    }

    /// Draws the window; returns false once it is closed. Files dropped on
    /// it are uploaded; with `drops` it also takes files dropped elsewhere.
    pub fn show(&mut self, ctx: &egui::Context, drops: bool) -> bool {
        for event in self.client.poll() {
            self.handle(event);
        }
        let mut open = true;
        let (min, max) =
            crate::shell::fitting(ctx, egui::vec2(480.0, 320.0), egui::vec2(16.0, 16.0));
        // Resized by its edges in theme::hand_resize, not by egui; never
        // past the screen, so its edges stay in reach.
        let window_id = egui::Id::unique(("sftp", self.id));
        let size = crate::theme::hand_size(ctx, window_id, SIZE, min, max);
        let response = egui::Window::new(crate::theme::window_title(
            ctx,
            format!("{}: {}", self.protocol, self.name),
        ))
        .id(window_id)
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .resizable(false)
        .fixed_size(size)
        .collapsible(true)
        .show(ctx, |ui| self.body(ui));
        crate::theme::hand_resize(ctx, window_id, response.as_ref(), size, min, max);
        // Files dropped on the window are uploaded to the current folder.
        if let Some(r) = response
            && self.ready
            && self.closed.is_none()
        {
            let dropped: Vec<PathBuf> = ctx.input(|i| {
                let over = i
                    .pointer
                    .hover_pos()
                    .is_some_and(|p| r.response.rect.contains(p));
                if over || drops {
                    i.raw
                        .dropped_files
                        .iter()
                        .map(|f| f.path().to_path_buf())
                        .filter(|p| !p.as_os_str().is_empty())
                        .collect()
                } else {
                    Vec::new()
                }
            });
            for path in dropped {
                self.start_upload(path);
            }
        }
        self.dialogs(ctx);
        open
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        if let Some(why) = &self.closed {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("The {} session ended: {why}", self.protocol),
            );
        }
        if !self.ready && self.closed.is_none() {
            // It did not start: why, not a spinner that never ends.
            if let Some(e) = &self.error {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("Could not open {}.", self.protocol),
                );
                ui.label(e);
                if let Some(shell) = self.shell.clone() {
                    ui.add_space(6.0);
                    ui.label(format!(
                        "It can open without the SCP shell ({shell}), as the user you \
                         logged in with: files are then read and written with that user's \
                         permissions, not those {shell} gives. To not go on, close this \
                         window."
                    ));
                    ui.weak(
                        "To fix the shell for next time: session settings › SSH › SCP shell \
                         (a command this server has: sudo su -, sudo -i, su -…).",
                    );
                    ui.add_space(4.0);
                    if crate::widgets::primary_button(ui, "Open without the SCP shell").clicked() {
                        self.error = None;
                        self.without_shell = true;
                        self.client.without_shell();
                    }
                }
                return;
            }
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Opening {}…", self.protocol));
            });
            return;
        }
        if self.without_shell
            && let Some(shell) = &self.shell
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "Without the SCP shell ({shell}): browsing as the user logged in, with \
                     that user's permissions."
                ),
            );
        }
        let selected: Vec<(String, bool)> = self
            .entries
            .iter()
            .filter(|e| self.selected.contains(&e.name))
            .map(|e| (e.name.clone(), e.is_dir))
            .collect();
        let live = self.closed.is_none();
        ui.horizontal(|ui| {
            ui.add_enabled_ui(live, |ui| {
                if crate::icons::button(ui, crate::icons::Icon::Up, false)
                    .on_hover_text("Parent folder")
                    .clicked()
                {
                    let up = parent(&self.dir);
                    self.go(&up);
                }
                if crate::icons::button(ui, crate::icons::Icon::Reload, false)
                    .on_hover_text("Refresh")
                    .clicked()
                {
                    let d = self.dir.clone();
                    self.go(&d);
                }
                // The path takes the row, less room for Hidden files at its
                // end (here, not among the buttons, where it could land on
                // one when the window is narrow).
                let path = ui.add(
                    egui::TextEdit::singleline(&mut self.path_edit)
                        .desired_width((ui.available_width() - 130.0).max(120.0))
                        .font(egui::TextStyle::Monospace),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    crate::theme::checkbox(ui, &mut self.hidden, "Hidden files")
                        .on_hover_text("Show names that start with a dot");
                });
                if path.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    let target = self.path_edit.trim().to_string();
                    let target = if target.starts_with('/') || target.starts_with('~') {
                        target
                    } else {
                        join(&self.dir, &target)
                    };
                    self.go(&target);
                }
            });
        });
        // Wraps when the window is narrow.
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(live, |ui| {
                if ui.button("Upload files").clicked()
                    && let Some(files) = rfd::FileDialog::new()
                        .set_title("Upload files")
                        .pick_files()
                {
                    for f in files {
                        self.start_upload(f);
                    }
                }
                if ui.button("Upload folder").clicked()
                    && let Some(folder) = rfd::FileDialog::new()
                        .set_title("Upload a folder")
                        .pick_folder()
                {
                    self.start_upload(folder);
                }
                if ui
                    .add_enabled(!selected.is_empty(), egui::Button::new("Download"))
                    .on_disabled_hover_text("Select files or folders first")
                    .clicked()
                {
                    self.start_downloads(selected.iter().map(|(n, _)| n.clone()).collect());
                }
                ui.separator();
                if ui.button("New folder").clicked() {
                    self.ask = Some(Ask::NewFolder(String::new()));
                }
                if ui
                    .add_enabled(selected.len() == 1, egui::Button::new("Rename"))
                    .clicked()
                {
                    let name = selected[0].0.clone();
                    self.ask = Some(Ask::Rename {
                        from: name.clone(),
                        to: name,
                    });
                }
                if ui
                    .add_enabled(!selected.is_empty(), egui::Button::new("Delete"))
                    .clicked()
                {
                    self.ask = Some(Ask::Delete(selected.clone()));
                }
            });
        });
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.separator();

        // The folder's contents.
        let row_h = ui.spacing().interact_size.y;
        let width = ui.available_width();
        let gap = ui.spacing().item_spacing.x;
        // A point of slack: the rows never ask for more than the window
        // has, or it would grow by that every frame (and could not be made
        // smaller again).
        let usable = (width - 3.0 * gap - 1.0).max(0.0);
        let [name_w, size_w, date_w, perm_w] = column_widths(self.columns, usable);
        // The headers: a click sorts by the column, again reverses it.
        let sort = self.sort;
        let mut sort_by = None;
        let mut header = |ui: &mut egui::Ui, w: f32, text: &str, by: SortBy| {
            let arrow = match sort {
                (s, true) if s == by => Some(crate::icons::Icon::ChevronUp),
                (s, false) if s == by => Some(crate::icons::Icon::ChevronDown),
                _ => None,
            };
            // Under the text: the highlight, once hovering is known.
            let highlight = ui.painter().add(egui::Shape::Noop);
            // Sizes are right-aligned: so is their header.
            let layout = if by == SortBy::Size {
                egui::Layout::right_to_left(egui::Align::Center)
            } else {
                egui::Layout::left_to_right(egui::Align::Center)
            };
            let cell = ui
                .allocate_ui_with_layout(egui::vec2(w, row_h), layout, |ui| {
                    ui.set_min_width(w);
                    ui.add_space(if by == SortBy::Size { 12.0 } else { 4.0 });
                    ui.add(egui::Label::new(egui::RichText::new(text).strong()).truncate());
                    if let Some(arrow) = arrow {
                        let color = ui.visuals().strong_text_color();
                        crate::icons::label(ui, arrow, color);
                    }
                })
                .response;
            let click = ui
                .interact(
                    cell.rect,
                    ui.scope_id().with(("sort", text)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Sort by {}", text.to_lowercase()));
            if click.hovered() {
                ui.painter().set(
                    highlight,
                    egui::epaint::RectShape::filled(
                        cell.rect,
                        2.0,
                        ui.visuals().widgets.hovered.weak_bg_fill,
                    ),
                );
            }
            if click.clicked() {
                sort_by = Some(by);
            }
            cell.rect
        };
        let headers = ui
            .horizontal(|ui| {
                [
                    header(ui, name_w, "Name", SortBy::Name),
                    header(ui, size_w, "Size", SortBy::Size),
                    header(ui, date_w, "Modified", SortBy::Modified),
                    header(ui, perm_w, "Permissions", SortBy::Permissions),
                ]
            })
            .inner;
        if let Some(by) = sort_by {
            self.sort = match self.sort {
                (s, ascending) if s == by => (by, !ascending),
                _ => (by, true),
            };
            sort_entries(&mut self.entries, self.sort.0, self.sort.1);
        }
        let mut open_dir = None;
        let mut download = None;
        // What was chosen in a right-click menu.
        let mut chosen: Option<MenuChoice> = None;
        let (multi, range) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
        // Each row's place on screen, for selecting with a box.
        let mut rows: Vec<(String, egui::Rect)> = Vec::new();
        // The list fills what the window has left under the headers, less
        // what goes under it: no more, or the window would grow.
        let list_h = (ui.available_height() - self.footer_h).max(120.0);
        // Right-click on the list's empty part: the folder's menu (made
        // before the rows, which take their own clicks over it).
        let behind = ui.interact(
            egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, list_h)),
            ui.scope_id().with(("sftp-list-menu", self.id)),
            egui::Sense::click(),
        );
        if live {
            behind.context_menu(|ui| {
                if let Some(c) = folder_menu(ui) {
                    chosen = Some(c);
                }
            });
        }
        // A click on the list gives it the keys (not the terminal behind):
        // typing finds a name, the arrows move, Enter opens.
        let keys = behind.id;
        if behind.clicked() {
            ui.memory_mut(|m| m.request_focus(keys));
        }
        let mut jump_to = None;
        if ui.memory(|m| m.has_focus(keys)) {
            let names: Vec<(String, bool)> = self
                .entries
                .iter()
                .filter(|e| self.hidden || !e.name.starts_with('.'))
                .map(|e| (e.name.clone(), e.is_dir))
                .collect();
            let (typed, step, enter, now) = ui.input_mut(|i| {
                let mut typed = String::new();
                i.events.retain(|e| match e {
                    egui::Event::Text(t) if !i.modifiers.command => {
                        typed.push_str(t);
                        false
                    }
                    _ => true,
                });
                let step = if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    1
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    -1
                } else {
                    0
                };
                let enter = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
                (typed, step, enter, i.time)
            });
            let current = names
                .iter()
                .position(|(n, _)| self.anchor.as_ref() == Some(n));
            let target = if !typed.is_empty() {
                if now - self.typed_at > TYPE_PAUSE {
                    self.typed.clear();
                }
                self.typed.push_str(&typed);
                self.typed_at = now;
                find_typed(&names, &self.typed)
            } else if step != 0 && !names.is_empty() {
                Some(match current {
                    Some(at) => (at as isize + step).clamp(0, names.len() as isize - 1) as usize,
                    None => 0,
                })
            } else {
                None
            };
            if let Some(at) = target {
                let name = names[at].0.clone();
                self.selected = BTreeSet::from([name.clone()]);
                self.anchor = Some(name.clone());
                jump_to = Some(name);
            }
            if enter
                && live
                && self.selected.len() == 1
                && let Some((name, is_dir)) = names.iter().find(|(n, _)| self.selected.contains(n))
            {
                if *is_dir {
                    open_dir = Some(join(&self.dir, name));
                } else {
                    download = Some(name.clone());
                }
            }
        }
        let list = egui::ScrollArea::vertical()
            .id_salt(("sftp-list", self.id))
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.entries.is_empty() {
                    ui.weak("This folder is empty.");
                }
                for e in self
                    .entries
                    .iter()
                    .filter(|e| self.hidden || !e.name.starts_with('.'))
                {
                    let on = self.selected.contains(&e.name);
                    let line = ui.horizontal(|ui| {
                        // The name fills its column, cut short with … when
                        // it is longer: the column, not the name, sets the
                        // width.
                        let r = Self::name_cell(ui, egui::vec2(name_w, row_h), on, e);
                        ui.allocate_ui_with_layout(
                            egui::vec2(size_w, row_h),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(size_w);
                                ui.add_space(12.0);
                                if !e.is_dir {
                                    ui.add(egui::Label::new(size_text(e.size)).truncate());
                                }
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(date_w, row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(date_w);
                                ui.add_space(4.0);
                                let modified = e.modified.map_or(String::new(), |t| {
                                    chrono::DateTime::from_timestamp(t as i64, 0)
                                        .map(|d| {
                                            d.with_timezone(&chrono::Local)
                                                .format("%Y-%m-%d %H:%M")
                                                .to_string()
                                        })
                                        .unwrap_or_default()
                                });
                                ui.add(egui::Label::new(modified).truncate());
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(perm_w, row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(perm_w);
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(
                                            e.permissions
                                                .map(|m| mode_text(m, e.is_dir))
                                                .unwrap_or_default(),
                                        )
                                        .monospace(),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        r
                    });
                    rows.push((e.name.clone(), line.response.rect));
                    if jump_to.as_ref() == Some(&e.name) {
                        line.response.scroll_to_me(None);
                    }
                    let row = line.inner;
                    // Right-click on a row outside the selection selects it;
                    // its menu is for the selection.
                    if row.secondary_clicked() && !on {
                        self.selected = BTreeSet::from([e.name.clone()]);
                        self.anchor = Some(e.name.clone());
                    }
                    if live {
                        row.context_menu(|ui| {
                            let targets: Vec<(String, bool)> = if self.selected.contains(&e.name) {
                                self.entries
                                    .iter()
                                    .filter(|x| self.selected.contains(&x.name))
                                    .map(|x| (x.name.clone(), x.is_dir))
                                    .collect()
                            } else {
                                vec![(e.name.clone(), e.is_dir)]
                            };
                            if let Some(c) = item_menu(ui, &targets) {
                                chosen = Some(c);
                            }
                        });
                    }
                    if row.clicked() || row.secondary_clicked() {
                        // The list has the keys from now on.
                        ui.memory_mut(|m| m.request_focus(keys));
                    }
                    if row.clicked() {
                        if range && let Some(anchor) = &self.anchor {
                            // Shift+click: everything between the two rows.
                            let names: Vec<&String> = self
                                .entries
                                .iter()
                                .filter(|x| self.hidden || !x.name.starts_with('.'))
                                .map(|x| &x.name)
                                .collect();
                            let a = names.iter().position(|n| *n == anchor);
                            let b = names.iter().position(|n| **n == e.name);
                            if let (Some(a), Some(b)) = (a, b) {
                                let (lo, hi) = (a.min(b), a.max(b));
                                if !multi {
                                    self.selected.clear();
                                }
                                self.selected
                                    .extend(names[lo..=hi].iter().map(|n| (*n).clone()));
                            }
                        } else if multi {
                            if !self.selected.remove(&e.name) {
                                self.selected.insert(e.name.clone());
                            }
                            self.anchor = Some(e.name.clone());
                        } else {
                            self.selected = BTreeSet::from([e.name.clone()]);
                            self.anchor = Some(e.name.clone());
                        }
                    }
                    if row.double_clicked() {
                        if e.is_dir {
                            open_dir = Some(join(&self.dir, &e.name));
                        } else {
                            download = Some(e.name.clone());
                        }
                    }
                }
            });
        // Lines between the columns, and under the headers. A header's
        // edge is dragged to resize its column; double-clicked, the
        // columns go back to their first widths.
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        let (top, bottom) = (headers[0].top(), list.inner_rect.bottom());
        for (i, cell) in headers[..3].iter().enumerate() {
            let x = cell.right() + gap / 2.0;
            let edge = egui::Rect::from_x_y_ranges(x - 4.0..=x + 4.0, top..=cell.bottom());
            let handle = ui
                .interact(
                    edge,
                    ui.scope_id().with(("sftp-column", self.id, i)),
                    egui::Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeColumn)
                .on_hover_text("Drag to resize the column; double-click for the first widths");
            if handle.dragged() {
                // The edge goes where the pointer is, not by how far it
                // moved: past a column's limit the edge stays put, and
                // coming back it waits until the pointer is on it again.
                if let Some(pointer) = handle.interact_pointer_pos() {
                    self.columns = resize_columns(self.columns, i, pointer.x - x, usable);
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
            }
            if handle.double_clicked() {
                self.columns = COLUMNS;
            }
            let stroke = if handle.hovered() || handle.dragged() {
                egui::Stroke::new(2.0, ui.visuals().selection.bg_fill)
            } else {
                line
            };
            ui.painter().vline(x, top..=bottom, stroke);
        }
        let footer_top = list.inner_rect.bottom();
        ui.painter().hline(
            headers[0].left()..=list.inner_rect.right(),
            headers[0].bottom() + ui.spacing().item_spacing.y / 2.0,
            line,
        );
        let overflows = list.content_size.y > list.inner_rect.height();
        let area = box_area(list.inner_rect, overflows, &ui.spacing().scroll);
        self.box_select(ui, area, &rows, multi);
        if let Some(d) = open_dir {
            self.go(&d);
        }
        if let Some(c) = chosen {
            self.menu_chosen(ui.ctx(), c);
        }
        if let Some(name) = download {
            self.start_downloads(vec![name]);
        }
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "Drag or Shift+click to select several; drop files here to upload.",
                )
                .weak(),
            )
            .truncate(),
        )
        .on_hover_text(
            "Double-click a folder to open it and a file to download it. \
                 Ctrl/⌘ adds to the selection. Right-click for more.",
        );

        self.transfers_ui(ui, row_h);
        // What is under the list, for the next frame's list height (not
        // from the squeezed pass egui makes when a resize starts).
        let footer_h = ui.min_rect().bottom() - footer_top;
        if !ui.is_sizing_pass() && (footer_h - self.footer_h).abs() > 0.5 {
            self.footer_h = footer_h;
            ui.ctx().request_repaint();
        }
    }

    /// Does what was chosen in a right-click menu.
    fn menu_chosen(&mut self, ctx: &egui::Context, choice: MenuChoice) {
        let paths = |names: &[String]| -> String {
            names
                .iter()
                .map(|n| join(&self.dir, n))
                .collect::<Vec<_>>()
                .join("\n")
        };
        match choice {
            MenuChoice::Open(name) => self.go(&join(&self.dir, &name)),
            MenuChoice::Download(names) => self.start_downloads(names),
            MenuChoice::Rename(name) => {
                self.ask = Some(Ask::Rename {
                    from: name.clone(),
                    to: name,
                });
            }
            MenuChoice::Delete(items) => self.ask = Some(Ask::Delete(items)),
            MenuChoice::CopyPath(names) => ctx.copy_text(paths(&names)),
            MenuChoice::CopyName(names) => ctx.copy_text(names.join("\n")),
            MenuChoice::CopyFolderPath => ctx.copy_text(self.dir.clone()),
            MenuChoice::NewFolder => self.ask = Some(Ask::NewFolder(String::new())),
            MenuChoice::UploadFiles => {
                if let Some(files) = rfd::FileDialog::new()
                    .set_title("Upload files")
                    .pick_files()
                {
                    for f in files {
                        self.start_upload(f);
                    }
                }
            }
            MenuChoice::UploadFolder => {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("Upload a folder")
                    .pick_folder()
                {
                    self.start_upload(folder);
                }
            }
            MenuChoice::Refresh => {
                let dir = self.dir.clone();
                self.go(&dir);
            }
        }
    }

    /// The transfers under the list, with their progress.
    fn transfers_ui(&mut self, ui: &mut egui::Ui, row_h: f32) {
        if !self.transfers.is_empty() {
            ui.separator();
            let mut cancel = None;
            egui::ScrollArea::vertical()
                .id_salt(("sftp-transfers", self.id))
                .max_height(4.0 * 26.0)
                // The whole width of the browser, not just what the rows ask.
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    // The name takes about two fifths, the bar the rest.
                    let width = ui.available_width();
                    let name_w = (width * 0.4).clamp(160.0, 480.0);
                    let cancel_w = 72.0;
                    let gap = ui.spacing().item_spacing.x;
                    let bar_w = (width - name_w - cancel_w - 3.0 * gap).max(120.0);
                    for t in self.transfers.iter().rev() {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(name_w, row_h),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(name_w);
                                    let arrow = if t.up {
                                        crate::icons::Icon::Up
                                    } else {
                                        crate::icons::Icon::Down
                                    };
                                    let color = ui.visuals().text_color();
                                    ui.add(
                                        egui::Label::new(crate::icons::text_line(
                                            ui, arrow, &t.label, color,
                                        ))
                                        .truncate(),
                                    );
                                },
                            );
                            match &t.state {
                                State::Running => {
                                    let fraction =
                                        (t.total > 0).then_some(t.done as f32 / t.total as f32);
                                    crate::theme::progress(
                                        ui,
                                        fraction,
                                        &format!("{} of {}", size_text(t.done), size_text(t.total)),
                                        bar_w,
                                    );
                                    if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                                        cancel = Some(t.id);
                                    }
                                }
                                // Finished: the size, then a tick or a
                                // warning, at the right end of the row.
                                State::Done => {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let ok = crate::theme::p().success;
                                            crate::icons::label(ui, crate::icons::Icon::Check, ok)
                                                .on_hover_text("Done");
                                            ui.label(size_text(t.total));
                                        },
                                    );
                                }
                                State::Failed(e) => {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let red = ui.visuals().error_fg_color;
                                            crate::icons::label(ui, crate::icons::Icon::Error, red)
                                                .on_hover_text(format!("Failed: {e}"));
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(e.as_str()).color(red),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(e.as_str());
                                        },
                                    );
                                }
                            }
                        });
                    }
                });
            if let Some(id) = cancel {
                self.client.cancel(id);
            }
            if self
                .transfers
                .iter()
                .any(|t| !matches!(t.state, State::Running))
                && ui.button("Clear finished").clicked()
            {
                self.transfers.retain(|t| matches!(t.state, State::Running));
            }
        }
    }

    /// A row's name cell, exactly `size` big: the selection or hover behind,
    /// the folder or file icon, the name (ending in … when it does not fit) and
    /// a link mark at the right end for a symbolic link. Its response is the
    /// row's: clicks select, double clicks open.
    fn name_cell(ui: &mut egui::Ui, size: egui::Vec2, on: bool, e: &Entry) -> egui::Response {
        use crate::icons::{self, Icon};
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let visuals = ui.visuals();
        let (fill, color) = if on {
            (
                Some(visuals.selection.bg_fill),
                visuals.selection.stroke.color,
            )
        } else if response.hovered() {
            (
                Some(visuals.widgets.hovered.weak_bg_fill),
                visuals.widgets.hovered.text_color(),
            )
        } else {
            (None, visuals.widgets.inactive.text_color())
        };
        let painter = ui.painter_at(rect);
        if let Some(fill) = fill {
            painter.rect_filled(rect, 3.0, fill);
        }
        let pad = 4.0;
        let icon_w = 16.0;
        let at = |x: f32| {
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(icon_w, rect.height()))
        };
        let icon = if e.is_dir { Icon::Folder } else { Icon::File };
        icons::draw(&painter, icon, at(rect.left() + pad), color);
        let mut end = rect.right() - pad;
        if e.is_link {
            end -= icon_w;
            icons::draw(&painter, Icon::Link, at(end), color);
            end -= 2.0;
        }
        let left = rect.left() + pad + icon_w + 4.0;
        let mut job = egui::text::LayoutJob::simple_singleline(
            e.name.clone(),
            egui::TextStyle::Button.resolve(ui.style()),
            color,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((end - left).max(0.0));
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let y = rect.center().y - galley.size().y / 2.0;
        painter.galley(egui::pos2(left, y), galley, color);
        if response.hovered()
            && ui.fonts_mut(|f| {
                f.layout_no_wrap(
                    e.name.clone(),
                    egui::TextStyle::Button.resolve(ui.style()),
                    color,
                )
                .size()
                .x
            }) > end - left
        {
            // Cut short: the whole name on hover.
            return response.on_hover_text(&e.name);
        }
        response
    }

    /// Pressing in the list and dragging draws a box; the rows it touches
    /// are selected (added to the selection with Ctrl/⌘).
    fn box_select(
        &mut self,
        ui: &egui::Ui,
        area: egui::Rect,
        rows: &[(String, egui::Rect)],
        keep: bool,
    ) {
        let (pressed, down, pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
            )
        });
        let Some(pos) = pos else { return };
        if pressed && area.contains(pos) && ui.ui_contains_pointer() {
            let base = if keep {
                self.selected.clone()
            } else {
                BTreeSet::new()
            };
            self.drag_from = Some((pos, base));
            return;
        }
        if !down {
            self.drag_from = None;
            return;
        }
        let Some((from, base)) = &self.drag_from else {
            return;
        };
        // A small move is still a click.
        if from.distance(pos) < 6.0 {
            return;
        }
        let pos = pos.clamp(area.min, area.max);
        let band = egui::Rect::from_two_pos(*from, pos);
        let mut selected = base.clone();
        selected.extend(
            rows.iter()
                .filter(|(_, r)| r.intersects(band))
                .map(|(n, _)| n.clone()),
        );
        self.selected = selected;
        let color = ui.visuals().selection.bg_fill;
        let painter = ui.painter_at(area);
        painter.rect_filled(band, 2.0, color.gamma_multiply(0.25));
        painter.rect_stroke(
            band,
            2.0,
            egui::Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
        ui.ctx().request_repaint();
    }

    /// "Delete these files?", over everything, the keyboard on Cancel.
    fn delete_question(&mut self, ctx: &egui::Context, items: Vec<(String, bool)>) {
        let names: Vec<String> = items.iter().map(|(n, _)| n.clone()).collect();
        let folders = items.iter().filter(|(_, d)| *d).count();
        let many_title = format!("Delete {} items", items.len());
        let question = match items.as_slice() {
            [(name, is_dir)] => crate::widgets::ConfirmDelete {
                warning: is_dir.then_some("Everything in it is deleted with it."),
                ..crate::widgets::ConfirmDelete::new(
                    if *is_dir {
                        "Delete folder"
                    } else {
                        "Delete file"
                    },
                    if *is_dir {
                        "This folder will be deleted from the server:"
                    } else {
                        "This file will be deleted from the server:"
                    },
                    crate::widgets::Target::One { name, mono: true },
                )
            },
            _ => crate::widgets::ConfirmDelete {
                warning: (folders > 0).then_some("Folders are deleted with everything in them."),
                ..crate::widgets::ConfirmDelete::new(
                    &many_title,
                    "These items will be deleted from the server:",
                    crate::widgets::Target::Many {
                        names: &names,
                        mono: true,
                    },
                )
            },
        };
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let answer = question.show(
            ctx,
            egui::Id::unique(("sftp-delete", self.id)),
            escape,
            |_| {},
        );
        if answer == Some(true) {
            for (name, is_dir) in items {
                self.client.remove(&join(&self.dir, &name), is_dir);
            }
            self.selected.clear();
        }
        if answer.is_some() {
            self.ask = None;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(Ask::Delete(items)) = &self.ask {
            self.delete_question(ctx, items.clone());
            return;
        }
        let Some(ask) = &mut self.ask else { return };
        let (enter, escape) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        let mut done = None;
        let title = match ask {
            Ask::Password { .. } => "Password",
            Ask::NewFolder(_) => "New folder",
            Ask::Rename { .. } => "Rename",
            Ask::Delete(_) => return,
        };
        egui::Window::new(title)
            .id(egui::Id::unique(("sftp-ask", self.id)))
            // Above the browser, which keeps coming to the front.
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                ui.set_width(crate::theme::DIALOG_WIDTH);
                match ask {
                    Ask::Password { why, text } => {
                        ui.label(why.as_str());
                        ui.add(
                            egui::TextEdit::singleline(&mut **text)
                                .password(true)
                                .desired_width(f32::INFINITY),
                        )
                        .request_focus();
                    }
                    Ask::NewFolder(name) | Ask::Rename { to: name, .. } => {
                        ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY))
                            .request_focus();
                    }
                    Ask::Delete(_) => {}
                }
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ok = match ask {
                            Ask::Password { .. } => "OK",
                            Ask::Delete(_) => "Delete",
                            Ask::Rename { .. } => "Rename",
                            Ask::NewFolder(_) => "Create",
                        };
                        if ui.button(ok).clicked() || enter {
                            done = Some(true);
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                            done = Some(false);
                        }
                    });
                });
            });
        match done {
            Some(true) => match self.ask.take() {
                Some(Ask::Password { text, .. }) => {
                    self.client.set_password(&text);
                    // Once connected, what failed was a listing or a change.
                    if self.ready {
                        let dir = self.dir.clone();
                        self.go(&dir);
                    }
                }
                Some(Ask::NewFolder(name)) if !name.trim().is_empty() => {
                    self.client.mkdir(&join(&self.dir, name.trim()));
                }
                Some(Ask::Rename { from, to }) if !to.trim().is_empty() && to != from => {
                    self.client
                        .rename(&join(&self.dir, &from), &join(&self.dir, to.trim()));
                }
                _ => {}
            },
            Some(false) => {
                let password = matches!(self.ask.take(), Some(Ask::Password { .. }));
                if password && !self.ready {
                    self.error = Some("Not connected: the shell needs its password.".into());
                }
            }
            None => {}
        }
    }
}

/// The columns after the edge right of column `edge` moved by `dx` points
/// in a list `usable` points wide: the column and the next one share the
/// move, neither narrower than [`MIN_COLUMN`].
/// The four columns' widths in `usable` points: their shares, in whole
/// points, never adding up to more than `usable`. A column below its
/// narrowest (a window made smaller after a column was widened) takes the
/// difference from the widest one; when even that cannot give, they all
/// shrink alike.
fn column_widths(columns: [f32; 3], usable: f32) -> [f32; 4] {
    let [a, b, c] = columns;
    let mut w = [a, b, c, (1.0 - a - b - c).max(0.0)].map(|f| (f * usable).floor());
    let least = MIN_COLUMN.min((usable / 4.0).floor());
    for i in 0..4 {
        // From the widest column, again while it is short and one can give.
        while w[i] < least {
            let widest = (0..4).max_by(|x, y| w[*x].total_cmp(&w[*y])).unwrap_or(0);
            let take = (least - w[i]).min((w[widest] - least).max(0.0));
            if take <= 0.0 {
                break;
            }
            w[widest] -= take;
            w[i] += take;
        }
    }
    let total: f32 = w.iter().sum();
    if total > usable {
        let scale = usable / total;
        w = w.map(|x| (x * scale).floor());
    }
    w
}

fn resize_columns(columns: [f32; 3], edge: usize, dx: f32, usable: f32) -> [f32; 3] {
    let [a, b, c] = columns;
    let mut parts = [a, b, c, 1.0 - a - b - c];
    let min = MIN_COLUMN / usable;
    let delta = (dx / usable).clamp(min - parts[edge], parts[edge + 1] - min);
    if delta.is_finite() && min * 4.0 <= 1.0 {
        parts[edge] += delta;
        parts[edge + 1] -= delta;
    }
    [parts[0], parts[1], parts[2]]
}

/// A pause longer than this (seconds) between keys starts a new search of
/// the names, as in a file manager.
const TYPE_PAUSE: f64 = 1.0;

/// The first of `names` (in the list's order) starting with `typed`,
/// letter case aside.
fn find_typed(names: &[(String, bool)], typed: &str) -> Option<usize> {
    let typed = typed.to_lowercase();
    names
        .iter()
        .position(|(n, _)| n.to_lowercase().starts_with(&typed))
}

/// Where a press starts a selection box: the list, less its scroll bar
/// when it has one, so dragging the bar scrolls and selects nothing. The
/// bar is floating and widens under the pointer: its full width is left
/// out, not the thin line it draws at rest.
fn box_area(list: egui::Rect, overflows: bool, scroll: &egui::style::ScrollStyle) -> egui::Rect {
    let mut area = list;
    if overflows {
        let bar = scroll.bar_inner_margin + scroll.bar_width + scroll.bar_outer_margin;
        area.max.x = (area.max.x - bar).max(area.min.x);
    }
    area
}

#[cfg(test)]
mod tests {
    #[test]
    fn dragging_the_scroll_bar_draws_no_box() {
        let scroll = egui::style::ScrollStyle::default();
        let list = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(400.0, 300.0));
        let bar = scroll.bar_inner_margin + scroll.bar_width + scroll.bar_outer_margin;
        // Everything fits: no bar, the whole list starts a box.
        assert_eq!(super::box_area(list, false, &scroll), list);
        // A bar: a press on it is not in the area, one left of it is.
        let area = super::box_area(list, true, &scroll);
        assert!(!area.contains(egui::pos2(list.right() - bar / 2.0, 100.0)));
        assert!(!area.contains(egui::pos2(list.right() - 1.0, 100.0)));
        assert!(area.contains(egui::pos2(list.right() - bar - 1.0, 100.0)));
    }

    #[test]
    fn typing_finds_a_name_from_its_start() {
        let names: Vec<(String, bool)> = ["Backups", "tl1.txt", "tmp", "TLS.log"]
            .iter()
            .map(|n| (n.to_string(), false))
            .collect();
        assert_eq!(find_typed(&names, "t"), Some(1));
        assert_eq!(find_typed(&names, "tm"), Some(2));
        // Letter case aside.
        assert_eq!(find_typed(&names, "tls"), Some(3));
        assert_eq!(find_typed(&names, "b"), Some(0));
        assert_eq!(find_typed(&names, "zz"), None);
    }

    #[test]
    fn the_columns_never_ask_for_more_than_there_is() {
        // Every share a drag can leave, at every width a window can have
        // (fractions of a point too): the columns fit, whole points each.
        let mut shares = vec![super::COLUMNS];
        for edge in 0..3 {
            for dx in [-2000.0, -300.0, 300.0, 2000.0] {
                shares.push(super::resize_columns(super::COLUMNS, edge, dx, 700.0));
            }
        }
        let mut usable = 0.0;
        while usable < 2600.0 {
            for s in &shares {
                let w = super::column_widths(*s, usable);
                let total: f32 = w.iter().sum();
                assert!(total <= usable, "{s:?} at {usable}: {w:?}");
                assert!(w.iter().all(|x| x.fract() == 0.0 && *x >= 0.0), "{w:?}");
                // Room for four narrowest columns, and a point each to round.
                if usable >= 4.0 * (super::MIN_COLUMN + 1.0) {
                    assert!(
                        w.iter().all(|x| *x >= super::MIN_COLUMN),
                        "{s:?} at {usable}: {w:?}"
                    );
                }
            }
            usable += 7.3;
        }
    }

    #[test]
    fn columns_resize_within_limits() {
        let usable = 1000.0;
        let c = super::resize_columns(super::COLUMNS, 0, 50.0, usable);
        assert!(
            (c[0] - 0.51).abs() < 1e-5 && (c[1] - 0.09).abs() < 1e-5,
            "{c:?}"
        );
        // Size cannot go below its minimum: Name stops growing.
        let c = super::resize_columns(super::COLUMNS, 0, 500.0, usable);
        assert!((c[1] - 0.06).abs() < 1e-5, "{c:?}");
        assert!((c[0] - 0.54).abs() < 1e-5, "{c:?}");
        // The last edge trades with Permissions (the rest).
        let c = super::resize_columns(super::COLUMNS, 2, -50.0, usable);
        assert!((c[2] - 0.15).abs() < 1e-5);
        assert_eq!(c[..2], super::COLUMNS[..2]);
    }

    use super::*;

    #[test]
    fn sorts_by_column_folders_first() {
        let e = |name: &str, dir: bool, size: u64, modified: u64| Entry {
            name: name.into(),
            is_dir: dir,
            is_link: false,
            size,
            modified: Some(modified),
            permissions: Some(if dir { 0o755 } else { 0o644 }),
        };
        let mut list = vec![
            e("b.log", false, 10, 3),
            e("etc", true, 0, 1),
            e("A.txt", false, 300, 1),
            e("bin", true, 0, 2),
            e("c.conf", false, 10, 2),
        ];
        let names = |l: &[Entry]| l.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        sort_entries(&mut list, SortBy::Name, true);
        assert_eq!(names(&list), ["bin", "etc", "A.txt", "b.log", "c.conf"]);
        sort_entries(&mut list, SortBy::Name, false);
        assert_eq!(names(&list), ["etc", "bin", "c.conf", "b.log", "A.txt"]);
        // Equal sizes by name; folders stay on top.
        sort_entries(&mut list, SortBy::Size, false);
        assert_eq!(names(&list), ["etc", "bin", "A.txt", "c.conf", "b.log"]);
        sort_entries(&mut list, SortBy::Modified, true);
        assert_eq!(names(&list), ["etc", "bin", "A.txt", "c.conf", "b.log"]);
    }

    #[test]
    fn sizes_and_modes() {
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(1536), "1.5 KB");
        assert_eq!(size_text(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(mode_text(0o755, true), "drwxr-xr-x");
        assert_eq!(mode_text(0o640, false), "-rw-r-----");
    }
}
