//! The Scripts page of the side panel: the scripts folder as a tree, like
//! the sessions (folders to open and close, drag to move, right-click for
//! more), and what it opens: the script editor, and the questions before
//! deleting.

use crate::theme::FitScreen as _;
use std::path::{Path, PathBuf};

use eframe::egui;
use przmterm_session::scripts::{self, ScriptFile, ScriptFolder};

use crate::scripteditor::{EditorResult, ScriptEditor, TestSession};
use crate::{Action, DragItem, NameDialog, PrzmApp, RowKind, drag_item, icons, tree_row};

/// What a row of the list asked for.
pub(crate) enum ScriptAction {
    Run(PathBuf),
    Edit(PathBuf),
    Duplicate(PathBuf),
    /// A new script, in this folder.
    New(PathBuf),
    Delete(PathBuf),
    NewFolder(PathBuf),
    RenameFolder(PathBuf, String),
    DeleteFolder(PathBuf, String, usize),
    /// Move the script or folder into the folder.
    Move(PathBuf, PathBuf),
    FolderOpen(String, bool),
    /// A script's or folder's colour, or none.
    Color(PathBuf, Option<String>),
    ExpandAll(bool),
    Reload,
    Reveal,
}

/// A script or folder waiting for the delete question's answer.
#[derive(Clone)]
pub(crate) enum ScriptDeletion {
    Script(PathBuf),
    Folder {
        dir: PathBuf,
        name: String,
        scripts: usize,
    },
}

fn matches(script: &ScriptFile, filter: &str) -> bool {
    filter.is_empty() || script.reference.to_lowercase().contains(filter)
}

fn folder_key(f: &ScriptFolder) -> String {
    f.trail.join("/")
}

fn all_folder_keys(folder: &ScriptFolder, keys: &mut std::collections::BTreeSet<String>) {
    for f in &folder.folders {
        keys.insert(folder_key(f));
        all_folder_keys(f, keys);
    }
}

impl PrzmApp {
    /// Reads the scripts folder again.
    pub(crate) fn reload_scripts(&mut self) {
        if let Some(dir) = &self.config_dir {
            self.scripts = scripts::script_tree(dir);
        }
    }

    /// The Scripts page: a header, a search and the tree.
    pub(crate) fn scripts_ui(
        &mut self,
        ui: &mut egui::Ui,
        actions: &mut Vec<Action>,
        pinned: bool,
    ) {
        let mut picked = Vec::new();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            self.pin_button(ui, actions, pinned);
            ui.add_space(2.0);
            ui.strong("Scripts");
            ui.add_space(2.0);
            if icons::button(ui, icons::Icon::Reload, false)
                .on_hover_text("Reload")
                .clicked()
            {
                picked.push(ScriptAction::Reload);
            }
            self.drag_lock_button(ui, "scripts");
            if icons::button(ui, icons::Icon::ShowFile, false)
                .on_hover_text("Show the scripts folder")
                .clicked()
            {
                picked.push(ScriptAction::Reveal);
            }
            if self.config_dir.is_some() {
                let plus = icons::button(ui, icons::Icon::Plus, false)
                    .on_hover_text("New script or folder");
                egui::Popup::menu(&plus).show(|ui| {
                    crate::theme::compact_menu(ui);
                    if ui.button("New script").clicked() {
                        picked.push(ScriptAction::New(self.scripts.dir.clone()));
                        ui.close();
                    }
                    if ui.button("New folder").clicked() {
                        picked.push(ScriptAction::NewFolder(self.scripts.dir.clone()));
                        ui.close();
                    }
                });
            }
        });
        // While the search has the keys, the arrows move through the list
        // and Enter runs what is marked (the first match, to begin with).
        let search_id = egui::Id::unique("script-search");
        let searching = ui.memory(|m| m.has_focus(search_id));
        let filter_now = self.script_filter.trim().to_lowercase();
        self.script_nav.keys(ui, searching, &filter_now);
        let search = ui.add(
            egui::TextEdit::singleline(&mut self.script_filter)
                .id(search_id)
                .hint_text(crate::icons::hint(ui, "Find a script"))
                .desired_width(f32::INFINITY),
        );
        // Opened by its shortcut: ready to type.
        if std::mem::take(&mut self.side_search_focus) {
            search.request_focus();
        }
        if (search.has_focus() || search.lost_focus())
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.script_filter.clear();
        }
        ui.separator();
        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
        egui::ScrollArea::both()
            .id_salt("script-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().interact_size.y = 22.0;
                let filter = self.script_filter.trim().to_lowercase();
                if self.scripts.all_scripts().is_empty() && self.scripts.folders.is_empty() {
                    ui.weak(match &self.config_dir {
                        Some(_) => {
                            "No scripts yet.\n+ › New script writes one; the Script Guide \
                             (Help) has examples."
                        }
                        None => "No configuration directory.",
                    });
                } else {
                    let drag = self.drag_unlocked;
                    if drag {
                        let (_, dropped) = ui.dnd_drop_zone::<DragItem, _>(
                            egui::Frame::default().inner_margin(4.0),
                            |ui| {
                                ui.weak("Drop here for the top level");
                            },
                        );
                        if let Some(payload) = dropped {
                            picked.push(ScriptAction::Move(
                                payload.0.clone(),
                                self.scripts.dir.clone(),
                            ));
                        }
                    }
                    if !filter.is_empty()
                        && !self
                            .scripts
                            .all_scripts()
                            .iter()
                            .any(|s| matches(s, &filter))
                    {
                        ui.weak("No script matches.");
                    }
                    script_folder_ui(
                        ui,
                        &self.scripts,
                        &mut picked,
                        drag,
                        &filter,
                        self.script_tree_expand.take(),
                        &self.prefs.closed_script_folders,
                        &mut self.script_nav,
                    );
                }
                self.script_nav.end();
                if self.config_dir.is_some() {
                    let room = ui.available_size().max(egui::vec2(0.0, 40.0));
                    let (_, rest) = ui.allocate_exact_size(room, egui::Sense::click());
                    let root = self.scripts.dir.clone();
                    rest.context_menu(|ui| {
                        crate::theme::compact_menu(ui);
                        let mut item = |ui: &mut egui::Ui, text: &str, action: ScriptAction| {
                            if ui.button(text).clicked() {
                                picked.push(action);
                                ui.close();
                            }
                        };
                        item(ui, "New script", ScriptAction::New(root.clone()));
                        item(ui, "New folder", ScriptAction::NewFolder(root.clone()));
                        ui.separator();
                        item(ui, "Expand all", ScriptAction::ExpandAll(true));
                        item(ui, "Collapse all", ScriptAction::ExpandAll(false));
                        ui.separator();
                        item(ui, "Show the scripts folder", ScriptAction::Reveal);
                    });
                }
            });
        for p in picked {
            self.script_action(p, actions);
        }
    }

    fn script_action(&mut self, action: ScriptAction, actions: &mut Vec<Action>) {
        match action {
            ScriptAction::Run(path) => actions.push(Action::RunScriptFile(self.active_tab, path)),
            ScriptAction::Edit(path) => self.open_script_editor(ScriptEditor::edit(&path)),
            ScriptAction::Duplicate(path) => {
                self.open_script_editor(ScriptEditor::duplicate(&path))
            }
            ScriptAction::New(dir) => self.open_script_editor(Ok(ScriptEditor::new(&dir, "", ""))),
            ScriptAction::Delete(path) => {
                self.script_deletion = Some(ScriptDeletion::Script(path));
            }
            ScriptAction::NewFolder(dir) => {
                self.name_dialog = Some(NameDialog {
                    title: "New folder",
                    dir,
                    rename: false,
                    value: String::new(),
                    error: None,
                    color: None,
                    scripts: true,
                });
            }
            ScriptAction::RenameFolder(dir, name) => {
                self.name_dialog = Some(NameDialog {
                    title: "Rename folder",
                    dir,
                    rename: true,
                    value: name,
                    error: None,
                    color: None,
                    scripts: true,
                });
            }
            ScriptAction::DeleteFolder(dir, name, scripts) => {
                self.script_deletion = Some(ScriptDeletion::Folder { dir, name, scripts });
            }
            ScriptAction::Move(path, dir) => {
                // Only within the scripts folder.
                if !path.starts_with(&self.scripts.dir) {
                    return;
                }
                let moved = if path.is_dir() {
                    przmterm_session::move_folder(&path, &dir)
                } else {
                    scripts::move_script(&path, &dir)
                };
                match moved {
                    Ok(new) if new == path => self.notice = Some("Already there.".into()),
                    Ok(new) => {
                        self.notice = Some(format!(
                            "Moved {}.",
                            path.file_stem().unwrap_or_default().to_string_lossy()
                        ));
                        self.script_moved(&path, &new);
                    }
                    Err(e) => self.notice = Some(format!("Cannot move: {e}")),
                }
                self.reload_scripts();
            }
            ScriptAction::Color(path, color) => {
                if let Err(e) = scripts::set_color(&self.scripts.dir, &path, color.as_deref()) {
                    self.notice = Some(format!("Cannot set the colour: {e}"));
                }
                self.reload_scripts();
            }
            ScriptAction::FolderOpen(key, open) => {
                if open {
                    self.prefs.closed_script_folders.remove(&key);
                } else {
                    self.prefs.closed_script_folders.insert(key);
                }
                self.save_prefs();
            }
            ScriptAction::ExpandAll(open) => {
                self.script_tree_expand = Some(open);
                let mut closed = std::collections::BTreeSet::new();
                if !open {
                    all_folder_keys(&self.scripts, &mut closed);
                }
                self.prefs.closed_script_folders = closed;
                self.save_prefs();
            }
            ScriptAction::Reload => {
                self.reload_scripts();
                self.notice = Some("Read the scripts again.".into());
            }
            ScriptAction::Reveal => {
                if let Some(dir) = &self.config_dir {
                    let dir = scripts::scripts_dir(dir);
                    let _ = std::fs::create_dir_all(&dir);
                    if let Err(e) = crate::desktop::reveal(&dir) {
                        self.notice = Some(format!("Cannot show it: {e}"));
                    }
                }
            }
        }
    }

    /// Opens a script in the editor, unless one with changes is open.
    pub(crate) fn open_script_editor(&mut self, editor: Result<ScriptEditor, String>) {
        let editor = match editor {
            Ok(e) => e,
            Err(e) => {
                self.notice = Some(format!("Cannot open the script: {e}"));
                return;
            }
        };
        match &self.script_editor {
            Some(open) if open.has_changes() => {
                self.notice = Some("Save or close the script being edited first.".into());
            }
            _ => self.script_editor = Some(editor),
        }
    }

    /// The script editor and the delete question, each frame.
    pub(crate) fn script_windows(&mut self, ctx: &egui::Context) {
        if let Some(mut editor) = self.script_editor.take() {
            // The sessions open in tabs, each once, in the tabs' order.
            let credentials = self.vault.credentials();
            let mut sessions: Vec<TestSession> = Vec::new();
            for tab in &self.tabs {
                for pane in &tab.panes {
                    let Some(origin) = &pane.origin else {
                        continue;
                    };
                    let mut shown = origin.folder.clone();
                    shown.push(origin.name.clone());
                    let name = shown.join(" › ");
                    if sessions.iter().any(|s| s.name == name) {
                        continue;
                    }
                    sessions.push(TestSession {
                        name,
                        info: pane.script_info(credentials.as_deref().map(Vec::as_slice)),
                    });
                }
            }
            let result = editor.show(ctx, &self.scripts, &sessions);
            let mut keep = true;
            match result {
                EditorResult::Open => {}
                EditorResult::Closed => keep = false,
                EditorResult::Saved { old, new } => {
                    self.notice = Some(format!(
                        "Saved the script {}.",
                        new.file_stem().unwrap_or_default().to_string_lossy()
                    ));
                    if let Some(old) = old
                        && old != new
                    {
                        self.script_moved(&old, &new);
                    }
                    self.reload_scripts();
                }
                EditorResult::Delete(path) => {
                    self.script_deletion = Some(ScriptDeletion::Script(path));
                }
                EditorResult::Guide => {
                    self.script_guide
                        .get_or_insert_with(crate::scriptguide::ScriptGuide::new);
                }
            }
            if keep {
                self.script_editor = Some(editor);
            }
        }
        if let Some(deletion) = self.script_deletion.clone() {
            self.script_delete_question(ctx, &deletion);
        }
    }

    fn script_delete_question(&mut self, ctx: &egui::Context, deletion: &ScriptDeletion) {
        let (title, question, warning) = match deletion {
            ScriptDeletion::Script(path) => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let users = self.script_users(path, false);
                (
                    "Delete script",
                    format!("Delete the script “{name}”?"),
                    users.map(|u| format!("{u} will not find it any more.")),
                )
            }
            ScriptDeletion::Folder { dir, name, scripts } => (
                "Delete folder",
                match scripts {
                    0 => format!("Delete the folder “{name}”?"),
                    1 => format!("Delete the folder “{name}” and the script in it?"),
                    n => format!("Delete the folder “{name}” and the {n} scripts in it?"),
                },
                self.script_users(dir, true)
                    .map(|u| format!("{u} will not find their scripts any more.")),
            ),
        };
        let mut keep_open = true;
        let shown = egui::Window::new(title)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                ui.label(question);
                if let Some(w) = warning {
                    ui.add_space(4.0);
                    ui.colored_label(ui.visuals().warn_fg_color, w);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let answer = crate::widgets::question_buttons(
                        ui,
                        ("Delete", crate::widgets::Yes::Danger),
                        "Cancel",
                        true,
                    );
                    if answer == Some(false) || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        keep_open = false;
                    }
                    if answer == Some(true) {
                        let root = self.scripts.dir.clone();
                        let result = match deletion {
                            ScriptDeletion::Script(path) => scripts::delete_script(path)
                                .and_then(|()| scripts::colors_deleted(&root, path, false)),
                            ScriptDeletion::Folder { dir, .. } => {
                                przmterm_session::delete_folder(dir)
                                    .and_then(|()| scripts::colors_deleted(&root, dir, true))
                            }
                        };
                        let gone = match deletion {
                            ScriptDeletion::Script(path) => path.clone(),
                            ScriptDeletion::Folder { dir, .. } => dir.clone(),
                        };
                        self.notice = Some(match result {
                            Ok(()) => format!(
                                "Deleted {}.",
                                gone.file_stem().unwrap_or_default().to_string_lossy()
                            ),
                            Err(e) => format!("Cannot delete: {e}"),
                        });
                        // The editor of what was deleted closes.
                        if self
                            .script_editor
                            .as_ref()
                            .and_then(|e| e.path())
                            .is_some_and(|p| p.starts_with(&gone))
                        {
                            self.script_editor = None;
                        }
                        keep_open = false;
                        self.reload_scripts();
                    }
                });
            });
        crate::widgets::keep_focus_in(ctx, shown.as_ref());
        if !keep_open {
            self.script_deletion = None;
        }
    }

    /// Who runs the script (or, for a folder, its scripts): "2 buttons and
    /// the session olt-1", or nothing.
    fn script_users(&self, path: &Path, folder: bool) -> Option<String> {
        let reference = scripts::reference_of(&self.scripts.dir, path);
        let uses = |r: &str| {
            if folder {
                r.trim()
                    .replace('\\', "/")
                    .starts_with(&format!("{reference}/"))
            } else {
                scripts::same_script(r, &reference)
            }
        };
        let buttons = self.buttons.scripts_used(&uses);
        let sessions: Vec<String> = self
            .sessions
            .root
            .all_sessions()
            .into_iter()
            .filter(|s| s.logon_script.as_deref().is_some_and(uses))
            .map(|s| s.name.clone())
            .collect();
        let mut parts = Vec::new();
        match buttons {
            0 => {}
            1 => parts.push("1 button".to_string()),
            n => parts.push(format!("{n} buttons")),
        }
        match sessions.as_slice() {
            [] => {}
            [one] => parts.push(format!("the session {one} (logon script)")),
            many => parts.push(format!("{} sessions (logon script)", many.len())),
        }
        (!parts.is_empty()).then(|| parts.join(" and "))
    }

    /// A script or folder of scripts moved or was renamed from `old` to
    /// `new`: buttons that ran it follow; sessions that run it at logon are
    /// named, to be changed by hand.
    pub(crate) fn script_moved(&mut self, old: &Path, new: &Path) {
        let root = self.scripts.dir.clone();
        if let Err(e) = scripts::colors_moved(&root, old, new) {
            tracing::warn!("script colours not moved: {e}");
        }
        let old_ref = scripts::reference_of(&root, old);
        let new_ref = scripts::reference_of(&root, new);
        let folder = new.is_dir();
        let follow = |r: &str| -> Option<String> {
            let plain = r.trim().replace('\\', "/");
            if folder {
                plain
                    .strip_prefix(&format!("{old_ref}/"))
                    .map(|rest| format!("{new_ref}/{rest}"))
            } else {
                scripts::same_script(&plain, &old_ref).then(|| new_ref.clone())
            }
        };
        let buttons = self
            .buttons
            .follow_scripts(self.config_dir.as_deref(), &follow);
        let sessions: Vec<String> = self
            .sessions
            .root
            .all_sessions()
            .into_iter()
            .filter(|s| {
                s.logon_script
                    .as_deref()
                    .is_some_and(|r| follow(r).is_some())
            })
            .map(|s| s.name.clone())
            .collect();
        let mut said = Vec::new();
        if buttons > 0 {
            said.push(format!(
                "{buttons} button{} updated",
                if buttons == 1 { "" } else { "s" }
            ));
        }
        if !sessions.is_empty() {
            said.push(format!(
                "change the logon script of {} in its settings",
                sessions.join(", ")
            ));
        }
        if !said.is_empty() {
            let before = self.notice.take().unwrap_or_default();
            self.notice = Some(format!("{before} {}.", said.join("; ")).trim().to_string());
        }
    }
}

/// The folders and scripts of `folder`, as the session list draws its own.
#[allow(clippy::too_many_arguments)] // as folder_ui in main.rs
fn script_folder_ui(
    ui: &mut egui::Ui,
    folder: &ScriptFolder,
    picked: &mut Vec<ScriptAction>,
    drag: bool,
    filter: &str,
    expand: Option<bool>,
    closed: &std::collections::BTreeSet<String>,
    nav: &mut crate::treenav::TreeNav,
) {
    for f in &folder.folders {
        if !filter.is_empty() && !f.all_scripts().iter().any(|s| matches(s, filter)) {
            continue;
        }
        let id = ui.make_persistent_id(("script-folder", &f.dir));
        let key = folder_key(f);
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            id,
            !closed.contains(&key),
        );
        let was_open = state.is_open();
        let row = crate::treenav::Row::Folder(f.dir.clone());
        if !filter.is_empty() {
            state.set_open(true);
        } else if let Some(open) = expand {
            state.set_open(open);
        } else if let Some(open) = nav.fold_for(&row, was_open) {
            state.set_open(open); // the arrows, Enter
        }
        let at = nav.place(row);
        let header = crate::theme::tree_node(
            state,
            ui,
            |ui| {
                let color = crate::theme::folder_color(f.color.as_deref());
                tree_row(ui, drag, RowKind::Folder(color), f.name.clone().into())
            },
            |ui| {
                script_folder_ui(ui, f, picked, drag, filter, expand, closed, nav);
            },
        );
        let r = header.inner;
        nav.drawn(ui, at, &r);
        if r.clicked()
            && let Some(mut state) = egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
        {
            state.toggle(ui);
            state.store(ui.ctx());
        }
        let now_open = egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
            .is_some_and(|s| s.is_open());
        if filter.is_empty() && expand.is_none() && now_open != was_open {
            picked.push(ScriptAction::FolderOpen(key, now_open));
        }
        if drag {
            drag_item(ui, &r, &f.dir, &f.name);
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
                picked.push(ScriptAction::Move(payload.0.clone(), f.dir.clone()));
            }
        }
        r.on_hover_text(if drag {
            "Drag onto another folder to move it, or drop scripts and folders here"
        } else {
            "Right-click to add scripts, rename or delete"
        })
        .context_menu(|ui| {
            crate::theme::compact_menu(ui);
            menu_item(
                ui,
                picked,
                "New script here",
                ScriptAction::New(f.dir.clone()),
            );
            menu_item(
                ui,
                picked,
                "New folder inside",
                ScriptAction::NewFolder(f.dir.clone()),
            );
            ui.separator();
            menu_item(
                ui,
                picked,
                "Rename",
                ScriptAction::RenameFolder(f.dir.clone(), f.name.clone()),
            );
            crate::theme::menu_button(ui, "Color", |ui| {
                if let Some(color) =
                    crate::theme::color_swatches(ui, &crate::theme::LIST_COLORS, f.color.as_deref())
                {
                    picked.push(ScriptAction::Color(f.dir.clone(), color));
                    ui.close();
                }
            });
            ui.separator();
            menu_item(
                ui,
                picked,
                "Delete",
                ScriptAction::DeleteFolder(f.dir.clone(), f.name.clone(), f.all_scripts().len()),
            );
        });
    }
    for s in &folder.scripts {
        if !matches(s, filter) {
            continue;
        }
        let color = crate::theme::folder_color(s.color.as_deref());
        let response = tree_row(ui, drag, RowKind::Script(color), s.name.clone().into());
        if nav.row(ui, crate::treenav::Row::Item(s.path.clone()), &response) {
            picked.push(ScriptAction::Run(s.path.clone()));
        }
        if drag {
            drag_item(ui, &response, &s.path, &s.name);
        }
        // Under the pointer: run, edit and delete at the row's end, drawn
        // over the row (taking no room of their own, so nothing moves) and
        // centred on it.
        if !drag && ui.rect_contains_pointer(response.rect) {
            let row = response.rect;
            let size = egui::vec2(icons::BUTTON.x, row.height());
            let right = ui.clip_rect().right() - 2.0;
            let at = |n: f32| {
                egui::Rect::from_min_size(egui::pos2(right - n * (size.x + 2.0), row.top()), size)
            };
            let pal = crate::theme::p();
            // Over the end of a long name: on the row's own colour.
            ui.painter().rect_filled(
                at(3.0).union(at(1.0)).expand2(egui::vec2(4.0, 0.0)),
                egui::CornerRadius::same(3),
                ui.visuals().widgets.hovered.weak_bg_fill,
            );
            let buttons = [
                (
                    3.0,
                    icons::Icon::Run,
                    pal.success,
                    "Run in the tab in front",
                ),
                (2.0, icons::Icon::Edit, pal.primary_text, "Edit and test"),
                (1.0, icons::Icon::Delete, pal.danger_text, "Delete"),
            ];
            for (n, icon, color, hint) in buttons {
                let rect = at(n);
                let hit = ui
                    .interact(
                        rect,
                        egui::Id::unique(("script-row-button", &s.path, n as u8)),
                        egui::Sense::click(),
                    )
                    .on_hover_text(hint);
                if hit.hovered() {
                    let wash = if hit.is_pointer_button_down_on() {
                        0.28
                    } else {
                        0.16
                    };
                    ui.painter().rect_filled(
                        rect.shrink2(egui::vec2(0.0, 1.0)),
                        crate::theme::RADIUS_MARK,
                        color.gamma_multiply(wash),
                    );
                }
                icons::draw(ui.painter(), icon, rect, color);
                if hit.clicked() {
                    picked.push(match icon {
                        icons::Icon::Run => ScriptAction::Run(s.path.clone()),
                        icons::Icon::Edit => ScriptAction::Edit(s.path.clone()),
                        _ => ScriptAction::Delete(s.path.clone()),
                    });
                }
            }
        }
        let response = response.on_hover_text(if drag {
            "Drag onto a folder to move it".to_string()
        } else {
            format!(
                "{}\nDouble-click to run it in the tab in front, right-click for more",
                s.reference
            )
        });
        if response.double_clicked() {
            picked.push(ScriptAction::Run(s.path.clone()));
        }
        response.context_menu(|ui| {
            crate::theme::compact_menu(ui);
            menu_item(ui, picked, "Run", ScriptAction::Run(s.path.clone()));
            menu_item(
                ui,
                picked,
                "Edit and test",
                ScriptAction::Edit(s.path.clone()),
            );
            menu_item(
                ui,
                picked,
                "Duplicate",
                ScriptAction::Duplicate(s.path.clone()),
            );
            crate::theme::menu_button(ui, "Color", |ui| {
                if let Some(color) =
                    crate::theme::color_swatches(ui, &crate::theme::LIST_COLORS, s.color.as_deref())
                {
                    picked.push(ScriptAction::Color(s.path.clone(), color));
                    ui.close();
                }
            })
            .response
            .on_hover_text("The colour of its icon");
            ui.separator();
            menu_item(ui, picked, "Delete", ScriptAction::Delete(s.path.clone()));
        });
    }
}

/// An entry of a right-click menu that picks `action`.
fn menu_item(ui: &mut egui::Ui, picked: &mut Vec<ScriptAction>, text: &str, action: ScriptAction) {
    if ui.button(text).clicked() {
        picked.push(action);
        ui.close();
    }
}
