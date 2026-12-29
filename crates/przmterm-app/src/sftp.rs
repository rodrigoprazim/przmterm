//! The SFTP browser (also for SCP sessions): a window per session to move around the remote
//! folders, upload (also by dropping files on it) and download files or
//! folders, create folders, rename and delete.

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
    /// Closing (Esc or ✕) with transfers still running: they would stop.
    Close,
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
    /// Dragging a selection box: where it started (in the list's content,
    /// so it stays on its row as the list scrolls), and what was selected
    /// before (kept with Ctrl/⌘).
    drag_from: Option<(egui::Pos2, BTreeSet<String>)>,
    /// How far to scroll the list this frame, the box being dragged past
    /// its top or bottom.
    autoscroll: f32,
    /// The list takes the keys on the next frame, unless something of the
    /// window has them: the window has just opened, a question it asked
    /// (Rename, Delete…) has closed, or the window was clicked.
    refocus: bool,
    /// The ids of what takes the keys in the window: the list and the
    /// path field.
    keys_ids: [Option<egui::Id>; 2],
    /// The window has the keys, as any other window in front: from when it
    /// opens or is clicked until something outside it is (the terminal).
    active: bool,
    /// Esc with nothing selected: the window closes.
    close: bool,
    /// The pane it was opened from (see [`Self::for_pane`]).
    pane: Option<u64>,
    /// Closing was confirmed (transfers were running): the window goes.
    quit: bool,
    /// The list had the keyboard last frame.
    list_had_keys: bool,
    /// Whether the list scrolled last frame: its bar then has a strip.
    list_overflows: bool,
    /// Where a Shift range starts: the last row clicked or moved to
    /// without Shift.
    anchor: Option<String>,
    /// The row the keyboard is on: the anchor, or where Shift+click or
    /// Shift+arrows took it.
    cursor: Option<String>,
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
            autoscroll: 0.0,
            // Opened, the window has the keys (not the terminal behind).
            refocus: true,
            keys_ids: [None, None],
            active: true,
            close: false,
            pane: None,
            quit: false,
            list_had_keys: false,
            list_overflows: false,
            anchor: None,
            cursor: None,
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

    /// The pane whose connection it uses: closing or disconnecting that
    /// pane stops its transfers, so that asks first.
    pub fn for_pane(mut self, pane: u64) -> Self {
        self.pane = Some(pane);
        self
    }

    /// How many transfers run on `pane`'s connection.
    pub fn running_on(&self, pane: u64) -> usize {
        if self.pane == Some(pane) {
            self.running()
        } else {
            0
        }
    }

    /// How many transfers are running, whatever the pane.
    pub fn running_any(&self) -> usize {
        self.running()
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
        .collapsible(false)
        .show(ctx, |ui| self.body(ui));
        crate::theme::hand_resize(ctx, window_id, response.as_ref(), size, min, max);
        // A press on the window brings the keys to it (to the list, unless
        // what was pressed takes them: the path field); one on the
        // terminal or another window takes them away. Presses on its own
        // questions, menus and tooltips (in front of everything) change
        // nothing.
        if let Some(r) = &response
            && self.ask.is_none()
            && let Some(at) = ctx.input(|i| {
                i.pointer
                    .any_pressed()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            })
        {
            if r.response.rect.contains(at) {
                self.active = true;
                self.refocus = true;
            } else if ctx
                .layer_id_at(at)
                .is_none_or(|l| l.order <= egui::Order::Middle && l != r.response.layer_id)
            {
                self.active = false;
            }
        }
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
        if self.quit {
            return false;
        }
        // Closed (✕ or Esc): at once, unless transfers are running, which
        // closing stops; then it asks first.
        if !open || std::mem::take(&mut self.close) {
            if self.running() == 0 {
                return false;
            }
            self.ask.get_or_insert(Ask::Close);
        }
        true
    }

    /// How many transfers are still running.
    fn running(&self) -> usize {
        self.transfers
            .iter()
            .filter(|t| matches!(t.state, State::Running))
            .count()
    }

    /// "Close the file browser?", while transfers are running: the
    /// keyboard on Keep open.
    fn close_question(&mut self, ctx: &egui::Context) {
        let n = self.running();
        let what = if n == 1 {
            "A transfer is still running. Closing the window stops it.".to_string()
        } else {
            format!("{n} transfers are still running. Closing the window stops them.")
        };
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let (answer, beside) = crate::widgets::question_window(
            ctx,
            egui::Id::unique(("sftp-close", self.id)),
            "Close the file browser?",
            |ui| {
                ui.add(egui::Label::new(what).wrap());
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    crate::widgets::question_buttons_with(
                        ui,
                        ("Stop and close", crate::widgets::Yes::Danger),
                        "Keep open",
                        true,
                        crate::widgets::Look {
                            ring_at_first: false,
                        },
                    )
                })
                .inner
            },
        );
        match answer.flatten().or((escape || beside).then_some(false)) {
            Some(true) => {
                for t in &self.transfers {
                    if matches!(t.state, State::Running) {
                        self.client.cancel(t.id);
                    }
                }
                self.ask = None;
                self.quit = true;
            }
            Some(false) => {
                self.ask = None;
                self.refocus = true;
            }
            None => {}
        }
    }

    /// Whether the window has the keys (the terminal then has not).
    pub fn has_keys(&self) -> bool {
        self.active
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
                // A folder mark inside the field, before the path.
                let path = ui.add(
                    egui::TextEdit::singleline(&mut self.path_edit)
                        .desired_width((ui.available_width() - 130.0).max(120.0))
                        .font(egui::TextStyle::Monospace)
                        // Tab stays in the field, not off to the terminal.
                        .lock_focus(true)
                        .margin(egui::Margin {
                            left: 28,
                            right: 6,
                            top: 4,
                            bottom: 4,
                        }),
                );
                crate::icons::draw(
                    ui.painter(),
                    crate::icons::Icon::Folder,
                    egui::Rect::from_min_size(
                        egui::pos2(path.rect.left() + 8.0, path.rect.top()),
                        egui::vec2(16.0, path.rect.height()),
                    ),
                    crate::theme::p().text_secondary,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    crate::theme::checkbox(ui, &mut self.hidden, "Hidden files")
                        .on_hover_text("Show names that start with a dot");
                });
                self.keys_ids[1] = Some(path.id);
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
                // Two groups: transfers, then changes.
                ui.spacing_mut().item_spacing.x = 6.0;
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
                ui.add_space(10.0);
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
                // Reddish when it would delete something: a tinted ground,
                // a red edge and red text.
                let pal = crate::theme::p();
                let delete = if selected.is_empty() {
                    egui::Button::new("Delete")
                } else {
                    egui::Button::new(egui::RichText::new("Delete").color(pal.danger_text))
                        .fill(pal.danger.gamma_multiply(0.15))
                        .stroke(egui::Stroke::new(1.0, pal.danger.gamma_multiply(0.4)))
                };
                if ui.add_enabled(!selected.is_empty(), delete).clicked() {
                    self.ask = Some(Ask::Delete(selected.clone()));
                }
            });
        });
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        // The folder's contents, on a panel of their own: a shade darker
        // than the window, a thin edge, rounded.
        ui.add_space(4.0);
        let pal = crate::theme::p();
        let panel = list_panel().show(ui, |ui| {
            let header_h = ui.spacing().interact_size.y;
            let row_h = ROW_HEIGHT;
            let width = ui.available_width();
            let gap = ui.spacing().item_spacing.x;
            // A point of slack: the rows never ask for more than the window
            // has, or it would grow by that every frame (and could not be made
            // smaller again).
            // A scroll bar seen at rest, beside the rows rather than over them.
            // When the list scrolls, it has that strip at the right: the
            // columns (headers and rows alike) end before it, so the lines
            // between columns stay in line with the headers.
            ui.spacing_mut().scroll = quiet_scroll();
            let strip = if self.list_overflows {
                scroll_bar_width(&ui.spacing().scroll)
            } else {
                0.0
            };
            let usable = (width - 3.0 * gap - 1.0 - strip).max(0.0);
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
                    .allocate_ui_with_layout(egui::vec2(w, header_h), layout, |ui| {
                        ui.set_min_width(w);
                        ui.add_space(CELL_PAD);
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
            self.keys_ids[0] = Some(keys);
            let ours = ui.memory(|m| {
                m.focused()
                    .is_some_and(|f| self.keys_ids.contains(&Some(f)))
            });
            // While the window is in use, the keys stay in it: back to the
            // list whenever nothing of it has them.
            let refocus = std::mem::take(&mut self.refocus) || self.active;
            if refocus && !ours && self.ask.is_none() {
                ui.memory_mut(|m| m.request_focus(keys));
            }
            if behind.clicked() {
                ui.memory_mut(|m| m.request_focus(keys));
            }
            let mut jump_to = None;
            // The list's keys only once it had the keyboard the frame before:
            // the key that just moved the keyboard to it (Esc in the path
            // field) is not one of them.
            let had = std::mem::replace(&mut self.list_had_keys, ui.memory(|m| m.has_focus(keys)));
            if had && ui.memory(|m| m.has_focus(keys)) {
                // The arrows, Tab and Esc are the list's: egui would
                // otherwise move the keyboard to another control (of this
                // window or not) or let go of it, and the terminal behind
                // would take it.
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        keys,
                        egui::EventFilter {
                            tab: true,
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            escape: true,
                        },
                    );
                });
                let names: Vec<(String, bool)> = self
                    .entries
                    .iter()
                    .filter(|e| self.hidden || !e.name.starts_with('.'))
                    .map(|e| (e.name.clone(), e.is_dir))
                    .collect();
                // The list's own keys (select all, rename, delete, refresh, up,
                // clear), taken before anything else reads them.
                let found: Vec<ListKey> = if self.ask.is_none() {
                    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
                    let any = !self.selected.is_empty();
                    ui.input_mut(|i| {
                        let mut found = Vec::new();
                        i.events.retain(|e| match e {
                            egui::Event::Key {
                                key,
                                pressed: true,
                                modifiers,
                                ..
                            } => match list_key(*key, *modifiers, mac, any) {
                                Some(k) => {
                                    found.push(k);
                                    false
                                }
                                None => true,
                            },
                            _ => true,
                        });
                        found
                    })
                } else {
                    Vec::new()
                };
                for k in found {
                    match k {
                        ListKey::SelectAll => {
                            self.selected = names.iter().map(|(n, _)| n.clone()).collect();
                        }
                        ListKey::Clear => {
                            self.selected.clear();
                            self.anchor = None;
                            self.cursor = None;
                        }
                        // Esc with nothing selected: the keys back to the
                        // terminal.
                        ListKey::Close => self.close = true,
                        ListKey::Rename if live && selected.len() == 1 => {
                            let name = selected[0].0.clone();
                            self.ask = Some(Ask::Rename {
                                from: name.clone(),
                                to: name,
                            });
                        }
                        ListKey::Delete if live && !selected.is_empty() => {
                            self.ask = Some(Ask::Delete(selected.clone()));
                        }
                        ListKey::Refresh if live => {
                            let d = self.dir.clone();
                            self.go(&d);
                        }
                        ListKey::Up if live => {
                            let up = parent(&self.dir);
                            self.go(&up);
                        }
                        _ => {}
                    }
                }
                let (typed, step, enter, now) = ui.input_mut(|i| {
                    let mut typed = String::new();
                    i.events.retain(|e| match e {
                        egui::Event::Text(t) if !i.modifiers.command => {
                            typed.push_str(t);
                            false
                        }
                        _ => true,
                    });
                    // The arrows, Home and End; with Shift they stretch the
                    // selection from the anchor (as in Windows).
                    let mut step = (0, false);
                    for (key, by) in [
                        (egui::Key::ArrowDown, 1),
                        (egui::Key::ArrowUp, -1),
                        (egui::Key::Home, isize::MIN),
                        (egui::Key::End, isize::MAX),
                    ] {
                        // Shift first: a plain key matches with Shift held too.
                        if i.consume_key(egui::Modifiers::SHIFT, key) {
                            step = (by, true);
                        } else if i.consume_key(egui::Modifiers::NONE, key) {
                            step = (by, false);
                        }
                    }
                    let enter = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
                    (typed, step, enter, i.time)
                });
                let (step, stretch) = step;
                let current = names
                    .iter()
                    .position(|(n, _)| self.cursor.as_ref().or(self.anchor.as_ref()) == Some(n));
                let target = if !typed.is_empty() {
                    if now - self.typed_at > TYPE_PAUSE {
                        self.typed.clear();
                    }
                    self.typed.push_str(&typed);
                    self.typed_at = now;
                    find_typed(&names, &self.typed)
                } else if step != 0 {
                    moved(current, step, names.len())
                } else {
                    None
                };
                let from = names
                    .iter()
                    .position(|(n, _)| self.anchor.as_ref() == Some(n));
                if let Some(at) = target {
                    let name = names[at].0.clone();
                    if stretch && let Some(from) = from {
                        // Shift: everything from the anchor to here.
                        let (lo, hi) = (from.min(at), from.max(at));
                        self.selected = names[lo..=hi].iter().map(|(n, _)| n.clone()).collect();
                    } else {
                        self.selected = BTreeSet::from([name.clone()]);
                        self.anchor = Some(name.clone());
                    }
                    self.cursor = Some(name.clone());
                    jump_to = Some(name);
                }
                if enter
                    && live
                    && self.selected.len() == 1
                    && let Some((name, is_dir)) =
                        names.iter().find(|(n, _)| self.selected.contains(n))
                {
                    if *is_dir {
                        open_dir = Some(join(&self.dir, name));
                    } else {
                        download = Some(name.clone());
                    }
                }
            }
            let area = egui::ScrollArea::vertical()
                .id_salt(("sftp-list", self.id))
                .max_height(list_h)
                .auto_shrink([false, false]);
            let autoscroll = self.autoscroll;
            let list = quiet_scroll_area(ui, area, |ui| {
                // The selection box dragged past the edge scrolls the list.
                if autoscroll != 0.0 {
                    ui.scroll_with_delta(egui::vec2(0.0, autoscroll));
                }
                let hidden_count = self
                    .entries
                    .iter()
                    .filter(|e| e.name.starts_with('.'))
                    .count();
                if let Some(text) = empty_text(self.entries.len(), hidden_count, self.hidden) {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.weak(text);
                    });
                }
                // The cells' texts take no clicks: the row has them all. The
                // rows touch; a selection leaves a hair between them.
                ui.style_mut().interaction.selectable_labels = false;
                ui.spacing_mut().item_spacing.y = 0.0;
                let row_w = name_w + size_w + date_w + perm_w + 3.0 * gap;
                for e in self
                    .entries
                    .iter()
                    .filter(|e| self.hidden || !e.name.starts_with('.'))
                {
                    let on = self.selected.contains(&e.name);
                    // The whole row clicks, opens and has the menu, made
                    // before its cells so it is under them; its hover or
                    // selection fills it end to end.
                    let row_rect =
                        egui::Rect::from_min_size(ui.cursor().min, egui::vec2(row_w, row_h));
                    let row = ui.interact(
                        row_rect,
                        ui.scope_id().with(("sftp-row", &e.name)),
                        egui::Sense::click(),
                    );
                    // Selected: the accent, see-through; under the pointer:
                    // the hover grey. The row the keyboard is on, among
                    // several selected, has a thin edge too.
                    let fill = if on {
                        Some(pal.primary.gamma_multiply(0.22))
                    } else if row.hovered() {
                        Some(pal.bg_hover)
                    } else {
                        None
                    };
                    let color = pal.text_primary;
                    let dim = pal.text_secondary;
                    if let Some(fill) = fill
                        && ui.is_rect_visible(row_rect)
                    {
                        let r = row_rect.shrink2(egui::vec2(0.0, 1.0));
                        ui.painter().rect_filled(r, 5.0, fill);
                        if on && self.selected.len() > 1 && self.cursor.as_ref() == Some(&e.name) {
                            ui.painter().rect_stroke(
                                r,
                                5.0,
                                egui::Stroke::new(1.0, pal.primary_text.gamma_multiply(0.5)),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                    let line = ui.horizontal(|ui| {
                        // The name fills its column, cut short with … when
                        // it is longer: the column, not the name, sets the
                        // width.
                        let cut = Self::name_cell(ui, egui::vec2(name_w, row_h), color, e);
                        ui.allocate_ui_with_layout(
                            egui::vec2(size_w, row_h),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(size_w);
                                ui.add_space(CELL_PAD);
                                if !e.is_dir {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(size_text(e.size))
                                                .monospace()
                                                .color(dim),
                                        )
                                        .truncate(),
                                    );
                                }
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(date_w, row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(date_w);
                                ui.add_space(CELL_PAD);
                                let modified = e.modified.map_or(String::new(), |t| {
                                    chrono::DateTime::from_timestamp(t as i64, 0)
                                        .map(|d| {
                                            d.with_timezone(&chrono::Local)
                                                .format("%Y-%m-%d %H:%M")
                                                .to_string()
                                        })
                                        .unwrap_or_default()
                                });
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(modified).monospace().color(dim),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(perm_w, row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(perm_w);
                                ui.add_space(CELL_PAD);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(
                                            e.permissions
                                                .map(|m| mode_text(m, e.is_dir))
                                                .unwrap_or_default(),
                                        )
                                        .monospace()
                                        .color(dim),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        cut
                    });
                    rows.push((e.name.clone(), row_rect));
                    if jump_to.as_ref() == Some(&e.name) {
                        line.response.scroll_to_me(None);
                    }
                    // A name cut short: the whole of it on hover.
                    let row = if line.inner {
                        row.on_hover_text(&e.name)
                    } else {
                        row
                    };
                    // Right-click on a row outside the selection selects it;
                    // its menu is for the selection.
                    if row.secondary_clicked() && !on {
                        self.selected = BTreeSet::from([e.name.clone()]);
                        self.anchor = Some(e.name.clone());
                        self.cursor = Some(e.name.clone());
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
                        self.cursor = Some(e.name.clone());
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
            // A line under the headers and short marks between them; a mark is
            // dragged to resize its column (double-clicked, the columns go
            // back to their first widths), and while it is, a line runs down
            // the list to show where the column ends.
            let line = egui::Stroke::new(1.0, pal.border_subtle);
            let (top, bottom) = (headers[0].top(), list.inner_rect.bottom());
            for (i, cell) in headers[..3].iter().enumerate() {
                let x = cell.right() + gap / 2.0;
                let edge =
                    egui::Rect::from_x_y_ranges(x - 4.0..=x + 4.0, cell.top()..=cell.bottom());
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
                if handle.hovered() || handle.dragged() {
                    ui.painter()
                        .vline(x, top..=bottom, egui::Stroke::new(2.0, pal.primary));
                } else {
                    ui.painter()
                        .vline(x, cell.top() + 6.0..=cell.bottom() - 6.0, line);
                }
            }
            ui.painter().hline(
                headers[0].left()..=list.inner_rect.right(),
                headers[0].bottom(),
                line,
            );
            let overflows = list.content_size.y > list.inner_rect.height();
            if overflows != self.list_overflows {
                self.list_overflows = overflows;
                ui.ctx().request_repaint();
            }
            let area = box_area(list.inner_rect, overflows, &ui.spacing().scroll);
            self.box_select(ui, area, list.state.clamped_offset().y, &rows, multi);
            if let Some(d) = open_dir {
                self.go(&d);
            }
            if let Some(c) = chosen {
                self.menu_chosen(ui.ctx(), c);
            }
            if let Some(name) = download {
                self.start_downloads(vec![name]);
            }
        });
        let footer_top = panel.response.rect.bottom();
        // The status line: how many items (or what is selected) at the
        // left, a hint at the right while nothing is.
        let hidden_count = self
            .entries
            .iter()
            .filter(|e| e.name.starts_with('.'))
            .count();
        let visible = if self.hidden {
            self.entries.len()
        } else {
            self.entries.len() - hidden_count
        };
        let picked: Vec<(bool, u64)> = self
            .entries
            .iter()
            .filter(|e| self.selected.contains(&e.name))
            .map(|e| (e.is_dir, e.size))
            .collect();
        // With transfers, their heading and Clear finished at the right of
        // the same line (in place of the hint), the panel of them under it.
        let active = self
            .transfers
            .iter()
            .filter(|t| matches!(t.state, State::Running))
            .count();
        let finished = active < self.transfers.len();
        let mut clear = false;
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.weak(status_text(visible, hidden_count, self.hidden, &picked));
            if !self.transfers.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if finished {
                        clear = ui.button("Clear finished").clicked();
                    }
                    let title = if active > 0 {
                        format!("Transfers ({active} active)")
                    } else {
                        "Transfers".to_string()
                    };
                    ui.label(egui::RichText::new(title).strong());
                });
            } else if picked.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new("Drop files here to upload").weak())
                            .truncate(),
                    )
                    .on_hover_text(
                        "Double-click a folder to open it and a file to download it. Drag \
                         or Shift+click to select several; Ctrl/⌘ adds to the selection. \
                         Right-click for more. Keys: Ctrl/⌘+A selects all, F2 renames, \
                         Delete deletes, F5 refreshes, Backspace goes up.",
                    );
                });
            }
        });

        if clear {
            self.transfers.retain(|t| matches!(t.state, State::Running));
        }
        self.transfers_ui(ui);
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
    /// The transfers, under the status line (which has their heading): a
    /// panel like the list's, the running ones first (the newest of each
    /// first), four rows tall before it scrolls.
    fn transfers_ui(&mut self, ui: &mut egui::Ui) {
        if self.transfers.is_empty() {
            return;
        }
        let pal = crate::theme::p();
        let mut order: Vec<usize> = (0..self.transfers.len()).rev().collect();
        order.sort_by_key(|&i| !matches!(self.transfers[i].state, State::Running));
        let mut cancel = None;
        list_panel().show(ui, |ui| {
            let area = egui::ScrollArea::vertical()
                .id_salt(("sftp-transfers", self.id))
                .max_height(4.0 * ROW_HEIGHT)
                // Asked for whole, so the list above makes room for it
                // (what is under the list is measured to size the list).
                .min_scrolled_height(self.transfers.len().min(4) as f32 * ROW_HEIGHT)
                // The whole width of the panel, not just what the rows ask.
                .auto_shrink([false, true]);
            quiet_scroll_area(ui, area, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // The name takes about two fifths, the bar the rest.
                let width = ui.available_width();
                let name_w = (width * 0.4).clamp(160.0, 480.0);
                let end_w = 84.0;
                let gap = ui.spacing().item_spacing.x;
                let bar_w = (width - name_w - end_w - 2.0 * gap).max(120.0);
                for &i in &order {
                    let t = &self.transfers[i];
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, ROW_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_size(egui::vec2(width, ROW_HEIGHT));
                            ui.allocate_ui_with_layout(
                                egui::vec2(name_w, ROW_HEIGHT),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(name_w);
                                    ui.add_space(CELL_PAD);
                                    let arrow = if t.up {
                                        crate::icons::Icon::Up
                                    } else {
                                        crate::icons::Icon::Down
                                    };
                                    ui.add(
                                        egui::Label::new(crate::icons::text_line(
                                            ui,
                                            arrow,
                                            &t.label,
                                            pal.text_primary,
                                        ))
                                        .truncate(),
                                    );
                                },
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add_space(CELL_PAD);
                                    match &t.state {
                                        State::Running => {
                                            if crate::widgets::secondary_button(ui, "Cancel")
                                                .clicked()
                                            {
                                                cancel = Some(t.id);
                                            }
                                            let fraction = (t.total > 0)
                                                .then_some(t.done as f32 / t.total as f32);
                                            crate::theme::progress(
                                                ui,
                                                fraction,
                                                &format!(
                                                    "{} of {}",
                                                    size_text(t.done),
                                                    size_text(t.total)
                                                ),
                                                bar_w,
                                            );
                                        }
                                        // Finished: a tick or a warning at the
                                        // end of the row, the size or why
                                        // before it.
                                        State::Done => {
                                            crate::icons::label(
                                                ui,
                                                crate::icons::Icon::Check,
                                                pal.success,
                                            )
                                            .on_hover_text("Done");
                                            ui.label(
                                                egui::RichText::new(size_text(t.total))
                                                    .monospace()
                                                    .color(pal.text_secondary),
                                            );
                                        }
                                        State::Failed(e) => {
                                            crate::icons::label(
                                                ui,
                                                crate::icons::Icon::Error,
                                                pal.danger_text,
                                            )
                                            .on_hover_text(format!("Failed: {e}"));
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(e.as_str())
                                                        .color(pal.danger_text),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(e.as_str());
                                        }
                                    }
                                },
                            );
                        },
                    );
                }
            });
        });
        if let Some(id) = cancel {
            self.client.cancel(id);
        }
    }

    /// A row's name cell, exactly `size` big: the folder or file icon, the
    /// name in `color` (ending in … when it does not fit) and a link mark at
    /// the right end for a symbolic link. The row behind takes the clicks
    /// and draws the hover or selection. Whether the name was cut short.
    fn name_cell(ui: &mut egui::Ui, size: egui::Vec2, color: egui::Color32, e: &Entry) -> bool {
        use crate::icons::{self, Icon};
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let painter = ui.painter_at(rect);
        let pad = CELL_PAD;
        let icon_w = 16.0;
        let at = |x: f32| {
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(icon_w, rect.height()))
        };
        // Folders in their own colour, as in the session list (selected,
        // the selection's).
        // Folders amber, files and the link mark quieter than the name.
        let pal = crate::theme::p();
        let (icon, icon_color) = if e.is_dir {
            (Icon::Folder, pal.folder)
        } else {
            (Icon::File, pal.text_secondary)
        };
        icons::draw(&painter, icon, at(rect.left() + pad), icon_color);
        let mut end = rect.right() - pad;
        if e.is_link {
            end -= icon_w;
            icons::draw(&painter, Icon::Link, at(end), pal.text_secondary);
            end -= 2.0;
        }
        let left = rect.left() + pad + icon_w + 4.0;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let mut job = egui::text::LayoutJob::simple_singleline(e.name.clone(), font.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((end - left).max(0.0));
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let y = rect.center().y - galley.size().y / 2.0;
        painter.galley(egui::pos2(left, y), galley, color);
        ui.fonts_mut(|f| f.layout_no_wrap(e.name.clone(), font, color).size().x) > end - left
    }

    /// Pressing in the list and dragging draws a box; the rows it touches
    /// are selected (added to the selection with Ctrl/⌘).
    fn box_select(
        &mut self,
        ui: &egui::Ui,
        area: egui::Rect,
        offset: f32,
        rows: &[(String, egui::Rect)],
        keep: bool,
    ) {
        self.autoscroll = 0.0;
        let (pressed, down, pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
            )
        });
        let Some(pos) = pos else { return };
        // Not under a question, and not while something else is dragged
        // (the scroll bar, a column's edge): the rows only click, so
        // anything dragged is not the list. egui counts a press anywhere in
        // the window as a drag of the window itself (it moves only by its
        // title bar): that one is the list's.
        let window = egui::Id::unique(("sftp", self.id)).with("move");
        let other = ui.ctx().dragged_id().is_some_and(|d| d != window);
        if self.ask.is_some() || other {
            self.drag_from = None;
            return;
        }
        if pressed && area.contains(pos) && ui.ui_contains_pointer() {
            let base = if keep {
                self.selected.clone()
            } else {
                BTreeSet::new()
            };
            let at = egui::pos2(pos.x, pos.y - area.top() + offset);
            self.drag_from = Some((at, base));
            return;
        }
        if !down {
            self.drag_from = None;
            return;
        }
        let Some((at, base)) = &self.drag_from else {
            return;
        };
        // Where it started, on screen now (the list may have scrolled).
        let from = egui::pos2(at.x, at.y + area.top() - offset);
        // A small move is still a click.
        if from.distance(pos) < 6.0 {
            return;
        }
        // Near or past the top or bottom, the list scrolls that way, the
        // faster the further out the pointer is.
        let edge = 16.0;
        let past = if pos.y > area.bottom() - edge {
            pos.y - (area.bottom() - edge)
        } else if pos.y < area.top() + edge {
            pos.y - (area.top() + edge)
        } else {
            0.0
        };
        if past != 0.0 {
            self.autoscroll = -(past * 0.5).clamp(-24.0, 24.0);
            ui.ctx().request_repaint();
        }
        let pos = pos.clamp(area.min, area.max);
        let band = egui::Rect::from_two_pos(from, pos);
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
            self.refocus = true;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if matches!(self.ask, Some(Ask::Close)) {
            self.close_question(ctx);
            return;
        }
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
            Ask::Delete(_) | Ask::Close => return,
        };
        let (_, beside) = crate::widgets::question_window(
            ctx,
            egui::Id::unique(("sftp-ask", self.id)),
            title,
            |ui| {
                match ask {
                    Ask::Password { why, text } => {
                        ui.add(egui::Label::new(why.as_str()).wrap());
                        ui.add_space(6.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut **text)
                                .password(true)
                                .desired_width(f32::INFINITY),
                        )
                        .request_focus();
                    }
                    Ask::NewFolder(name) => {
                        ui.label("Name:");
                        ui.add_space(6.0);
                        ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY))
                            .request_focus();
                    }
                    Ask::Rename { to, .. } => {
                        ui.label("New name:");
                        ui.add_space(6.0);
                        ui.add(egui::TextEdit::singleline(to).desired_width(f32::INFINITY))
                            .request_focus();
                    }
                    Ask::Delete(_) | Ask::Close => {}
                }
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let ok = match ask {
                            Ask::Password { .. } => "OK",
                            Ask::Delete(_) | Ask::Close => "Delete",
                            Ask::Rename { .. } => "Rename",
                            Ask::NewFolder(_) => "Create",
                        };
                        if crate::widgets::primary_button(ui, ok).clicked() || enter {
                            done = Some(true);
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                            done = Some(false);
                        }
                    });
                });
            },
        );
        if done.is_none() && beside {
            done = Some(false);
        }
        // Its own questions closed, the list has the keys again (the
        // shell's password is asked while typing in the terminal).
        if done.is_some() && !matches!(self.ask, Some(Ask::Password { .. })) {
            self.refocus = true;
        }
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

/// Where the keyboard goes in a list `len` long from `current` (none yet:
/// the first row), `step` rows on; `isize::MIN` / `MAX` for Home / End.
fn moved(current: Option<usize>, step: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len as isize - 1;
    Some(match (current, step) {
        (_, isize::MIN) => 0,
        (_, isize::MAX) => last as usize,
        (Some(at), _) => (at as isize).saturating_add(step).clamp(0, last) as usize,
        (None, _) => 0,
    })
}

/// What a key does in the list, when it has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListKey {
    SelectAll,
    Rename,
    Delete,
    Refresh,
    Up,
    Clear,
    Close,
}

/// The list's key for `key` with `m` held, if it is one. Ctrl on Windows
/// and Linux is ⌘ on a Mac (`command`). On a Mac the key marked delete is
/// Backspace: alone it goes up a folder, with ⌘ it deletes (as in Finder),
/// and ⌘↑ goes up too. Esc clears the selection; with none, it closes the
/// window, as Esc closes the others.
fn list_key(key: egui::Key, m: egui::Modifiers, mac: bool, any_selected: bool) -> Option<ListKey> {
    use egui::Key;
    let plain = m.is_none();
    let command = m.command && !m.shift && !m.alt;
    Some(match key {
        Key::A if command => ListKey::SelectAll,
        Key::F2 if plain => ListKey::Rename,
        Key::Delete if plain => ListKey::Delete,
        Key::Backspace if mac && command => ListKey::Delete,
        Key::Backspace if plain => ListKey::Up,
        Key::F5 if plain => ListKey::Refresh,
        Key::R if command => ListKey::Refresh,
        Key::ArrowUp if m.alt && !m.command && !m.shift => ListKey::Up,
        Key::ArrowUp if mac && command => ListKey::Up,
        Key::Escape if plain && any_selected => ListKey::Clear,
        Key::Escape if plain => ListKey::Close,
        _ => return None,
    })
}

/// How tall a row of the list is (the headers are as tall as a control).
const ROW_HEIGHT: f32 = 28.0;
/// The space at the start of each cell (at the end, for sizes).
const CELL_PAD: f32 = 8.0;

/// The panel the list and the transfers are on: a shade darker than the
/// window, a thin edge, rounded.
fn list_panel() -> egui::Frame {
    let pal = crate::theme::p();
    egui::Frame::new()
        .fill(pal.bg_sidebar)
        .stroke(egui::Stroke::new(1.0, pal.border_subtle))
        .corner_radius(8)
        .inner_margin(4)
}

/// `area` with the quiet scroll bar: its handle in greys (a solid bar takes
/// the controls' colours), the contents keeping the usual ones.
fn quiet_scroll_area<R>(
    ui: &mut egui::Ui,
    area: egui::ScrollArea,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let pal = crate::theme::p();
    ui.scope(|ui| {
        let widgets = ui.visuals().widgets.clone();
        ui.spacing_mut().scroll = quiet_scroll();
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = pal.border_strong;
        w.hovered.bg_fill = pal.text_disabled;
        w.active.bg_fill = pal.text_secondary;
        area.show(ui, |ui| {
            ui.visuals_mut().widgets = widgets;
            contents(ui)
        })
    })
    .inner
}

/// The list's scroll bar: beside the rows, not over them; thin, and a grey
/// that shows at rest without standing out on the dark.
fn quiet_scroll() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        foreground_color: false,
        bar_width: 6.0,
        bar_inner_margin: 4.0,
        bar_outer_margin: 2.0,
        ..crate::theme::visible_scroll()
    }
}

/// The status line's left part: how many items there are (and how many
/// are hidden), or how many are selected and what their files weigh (a
/// folder's size is not known).
fn status_text(
    visible: usize,
    hidden: usize,
    show_hidden: bool,
    selected: &[(bool, u64)],
) -> String {
    if !selected.is_empty() {
        let n = selected.len();
        let files = selected.iter().any(|(dir, _)| !dir);
        let bytes: u64 = selected
            .iter()
            .filter(|(dir, _)| !dir)
            .map(|(_, b)| b)
            .sum();
        return if files {
            format!("{n} selected · {}", size_text(bytes))
        } else {
            format!("{n} selected")
        };
    }
    let items = if visible == 1 {
        "1 item".to_string()
    } else {
        format!("{visible} items")
    };
    if !show_hidden && hidden > 0 {
        format!("{items} ({hidden} hidden)")
    } else {
        items
    }
}

/// What an empty list says: nothing there, or only names that start with
/// a dot while those are not shown.
fn empty_text(total: usize, hidden: usize, show_hidden: bool) -> Option<String> {
    if total == 0 {
        Some("This folder is empty.".to_string())
    } else if !show_hidden && hidden == total {
        Some(format!("No visible files ({hidden} hidden)."))
    } else {
        None
    }
}

/// Where a press starts a selection box: the list, less its scroll bar
/// when it has one, so dragging the bar scrolls and selects nothing. A
/// floating bar is over the list and widens under the pointer: its full
/// width is left out, not the thin line it draws at rest. A solid one is
/// beside the list already.
fn box_area(list: egui::Rect, overflows: bool, scroll: &egui::style::ScrollStyle) -> egui::Rect {
    let mut area = list;
    if overflows && scroll.floating {
        area.max.x = (area.max.x - scroll_bar_width(scroll)).max(area.min.x);
    }
    area
}

/// The whole width a vertical scroll bar can take: it is floating and
/// widens under the pointer.
fn scroll_bar_width(scroll: &egui::style::ScrollStyle) -> f32 {
    scroll.bar_inner_margin + scroll.bar_width + scroll.bar_outer_margin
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
        // A solid bar is outside the list's rectangle: nothing to leave out.
        let solid = crate::theme::visible_scroll();
        assert_eq!(super::box_area(list, true, &solid), list);
    }

    #[test]
    fn the_list_keys() {
        use super::{ListKey, list_key};
        use egui::{Key, Modifiers};
        let none = Modifiers::NONE;
        let command = Modifiers::COMMAND;
        for mac in [false, true] {
            assert_eq!(
                list_key(Key::A, command, mac, false),
                Some(ListKey::SelectAll)
            );
            assert_eq!(
                list_key(Key::A, none, mac, false),
                None,
                "typing a finds a name"
            );
            assert_eq!(list_key(Key::F2, none, mac, true), Some(ListKey::Rename));
            assert_eq!(
                list_key(Key::Delete, none, mac, true),
                Some(ListKey::Delete)
            );
            assert_eq!(list_key(Key::F5, none, mac, false), Some(ListKey::Refresh));
            assert_eq!(
                list_key(Key::R, command, mac, false),
                Some(ListKey::Refresh)
            );
            assert_eq!(
                list_key(Key::Backspace, none, mac, false),
                Some(ListKey::Up)
            );
            assert_eq!(
                list_key(Key::ArrowUp, Modifiers::ALT, mac, false),
                Some(ListKey::Up)
            );
            assert_eq!(
                list_key(Key::ArrowUp, none, mac, false),
                None,
                "moves the selection"
            );
            assert_eq!(list_key(Key::Escape, none, mac, true), Some(ListKey::Clear));
            assert_eq!(
                list_key(Key::Escape, none, mac, false),
                Some(ListKey::Close)
            );
        }
        // ⌘⌫ deletes and ⌘↑ goes up on a Mac, as in Finder.
        assert_eq!(
            list_key(Key::Backspace, command, true, true),
            Some(ListKey::Delete)
        );
        assert_eq!(list_key(Key::Backspace, command, false, true), None);
        assert_eq!(
            list_key(Key::ArrowUp, command, true, false),
            Some(ListKey::Up)
        );
    }

    #[test]
    fn the_keyboard_moves_within_the_list() {
        use super::moved;
        assert_eq!(moved(None, 1, 5), Some(0));
        assert_eq!(moved(Some(2), 1, 5), Some(3));
        assert_eq!(moved(Some(4), 1, 5), Some(4), "stays on the last");
        assert_eq!(moved(Some(0), -1, 5), Some(0), "stays on the first");
        assert_eq!(moved(Some(3), isize::MIN, 5), Some(0));
        assert_eq!(moved(None, isize::MAX, 5), Some(4));
        assert_eq!(moved(Some(1), 1, 0), None);
    }

    #[test]
    fn the_status_line() {
        use super::status_text;
        assert_eq!(status_text(12, 0, false, &[]), "12 items");
        assert_eq!(status_text(1, 0, false, &[]), "1 item");
        assert_eq!(status_text(9, 3, false, &[]), "9 items (3 hidden)");
        assert_eq!(
            status_text(12, 3, true, &[]),
            "12 items",
            "hidden ones are shown"
        );
        let picked = [(false, 1_048_576), (true, 4096), (false, 1_048_576)];
        assert_eq!(status_text(12, 0, false, &picked), "3 selected · 2.0 MB");
        assert_eq!(
            status_text(12, 0, false, &[(true, 4096)]),
            "1 selected",
            "a folder's size is not known"
        );
    }

    #[test]
    fn what_an_empty_list_says() {
        use super::empty_text;
        assert_eq!(
            empty_text(0, 0, false).as_deref(),
            Some("This folder is empty.")
        );
        assert_eq!(
            empty_text(2, 2, false).as_deref(),
            Some("No visible files (2 hidden).")
        );
        assert_eq!(empty_text(2, 2, true), None);
        assert_eq!(empty_text(5, 2, false), None);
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
