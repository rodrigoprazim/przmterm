//! The keyword sets, on the *Keywords* page of the session settings: the
//! set to edit (from a list), its rules, and a preview of how sample text
//! comes out. Choosing a set to edit does not choose it for the session.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText};
use przmterm_core::keywords::{Keyword, KeywordSet, format_color, parse_color};
use przmterm_term::highlight::Highlighter;

use crate::icons::{self, Icon};

const SAMPLE: &str = "\
GigabitEthernet0/1   up      up      uplink to 10.0.0.1
GigabitEthernet0/2   down    down    admin-down
BGP peer 2001:db8::1 Established, uptime 12:34:56
Alarm: major LOS on port 3, mac 00:1a:2b:3c:4d:5e";

/// What waits for "unsaved changes will be lost?".
#[derive(Clone)]
enum Pending {
    Load(String),
    New,
}

/// What happened to the sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeywordChange {
    /// Saved (made, or its rules changed).
    Saved(String),
    /// Renamed: the files that chose it were pointed at the new name.
    Renamed(String, String),
    /// Deleted: the files that chose it no longer name it.
    Deleted(String),
}

pub struct KeywordEditor {
    config_dir: PathBuf,
    sets: Vec<String>,
    /// The set being edited, by its name on disk.
    current: Option<String>,
    /// A new set is being made (not saved yet). With no `current` either,
    /// there is nothing to edit: the page says how to start.
    creating: bool,
    name: String,
    set: KeywordSet,
    /// The set as last saved or loaded, to see unsaved changes.
    saved: KeywordSet,
    /// Who chose the set being edited (settings files), for "used by".
    users: Vec<PathBuf>,
    sample: String,
    /// Shows only rules containing this text.
    filter: String,
    /// A rule was just added: the list scrolls to it and its text takes
    /// the keyboard.
    show_new: bool,
    /// Then, the next frame, the page shows the box's foot too, so Add
    /// rule stays at hand.
    show_foot: bool,
    /// Compiled for the preview, with the set it was built from.
    compiled: Option<(KeywordSet, Highlighter, Vec<String>)>,
    /// The "delete this set?" popup is open.
    confirm_delete: bool,
    /// The rename popup is open, with the name being typed.
    renaming: Option<String>,
    changes: Vec<KeywordChange>,
    /// An action held back because of unsaved changes.
    pending: Option<Pending>,
    error: Option<String>,
}

impl KeywordEditor {
    /// The editor on the set `select`, else the first one. With no sets it
    /// says how to make one: no set is ever made unless asked for.
    pub fn new(config_dir: &Path, select: Option<&str>) -> Self {
        let mut editor = Self {
            config_dir: config_dir.to_path_buf(),
            sets: przmterm_session::keyword_sets(config_dir),
            current: None,
            creating: false,
            name: String::new(),
            set: KeywordSet::default(),
            saved: KeywordSet::default(),
            users: Vec::new(),
            sample: SAMPLE.to_string(),
            filter: String::new(),
            show_new: false,
            show_foot: false,
            compiled: None,
            confirm_delete: false,
            renaming: None,
            changes: Vec::new(),
            pending: None,
            error: None,
        };
        let first = select
            .map(str::to_string)
            .filter(|s| editor.sets.contains(s))
            .or_else(|| editor.sets.first().cloned());
        if let Some(name) = first {
            editor.load(&name);
        }
        editor
    }

    /// The sets saved, renamed or deleted since the last call.
    pub fn take_changes(&mut self) -> Vec<KeywordChange> {
        std::mem::take(&mut self.changes)
    }

    /// The delete or the rename popup is open (Esc is its own).
    pub fn modal_open(&self) -> bool {
        self.confirm_delete || self.renaming.is_some()
    }

    /// Saves the set being edited if it changed (with the session).
    pub fn save_if_dirty(&mut self) -> Result<(), String> {
        if self.dirty() {
            self.save()
                .map_err(|e| format!("Keyword set {}: {e}", self.name.trim()))
        } else {
            Ok(())
        }
    }

    /// The set being edited has changes not saved yet.
    pub fn dirty(&self) -> bool {
        if self.creating {
            // A new set matters once it has a rule.
            return self
                .set
                .rules
                .iter()
                .any(|k| !k.text.trim().is_empty() || !k.regex.trim().is_empty());
        }
        self.current.is_some()
            && (self.set != self.saved || self.current.as_deref() != Some(self.name.trim()))
    }

    fn load(&mut self, name: &str) {
        match przmterm_session::read_keyword_set(&self.config_dir, name) {
            Ok(set) => {
                self.current = Some(name.to_string());
                self.creating = false;
                self.name = name.to_string();
                self.saved = set.clone();
                self.set = set;
                self.error = None;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        self.users = przmterm_session::keyword_set_users(&self.config_dir, name);
        self.confirm_delete = false;
    }

    /// Nothing chosen: the first set, or the "make one" page.
    fn load_first(&mut self) {
        match self.sets.first().cloned() {
            Some(first) => self.load(&first),
            None => {
                self.current = None;
                self.creating = false;
                self.users.clear();
            }
        }
    }

    fn new_set(&mut self) {
        let mut name = "New set".to_string();
        let mut n = 2;
        while self.sets.contains(&name) {
            name = format!("New set {n}");
            n += 1;
        }
        self.current = None;
        self.creating = true;
        self.name = name;
        self.set = KeywordSet {
            match_case: false,
            rules: vec![Keyword {
                color: Some("#ffff00".into()),
                ..Keyword::default()
            }],
            ..KeywordSet::default()
        };
        self.saved = KeywordSet::default();
        self.users.clear();
        self.confirm_delete = false;
    }

    fn save(&mut self) -> Result<(), String> {
        let name = self.name.trim().to_string();
        przmterm_session::validate_name(&name)?;
        if self.current.as_deref() != Some(&name) && self.sets.contains(&name) {
            return Err(format!("a set called {name} already exists"));
        }
        let rules: Vec<Keyword> = self
            .set
            .rules
            .iter()
            .filter(|k| !k.text.trim().is_empty() || !k.regex.trim().is_empty())
            .cloned()
            .collect();
        let set = KeywordSet {
            match_case: self.set.match_case,
            rules,
            ..KeywordSet::default()
        };
        let (_, problems) = Highlighter::new(&set);
        if let Some(p) = problems.first() {
            return Err(p.clone());
        }
        przmterm_session::write_keyword_set(&self.config_dir, &name, &set)
            .map_err(|e| e.to_string())?;
        if let Some(old) = self.current.clone()
            && old != name
        {
            // The sessions that chose it follow the new name.
            przmterm_session::rename_keyword_references(&self.config_dir, &old, Some(&name))
                .map_err(|e| e.to_string())?;
            let _ = przmterm_session::delete_keyword_set(&self.config_dir, &old);
            self.changes.push(KeywordChange::Renamed(old, name.clone()));
        }
        self.changes.push(KeywordChange::Saved(name.clone()));
        self.sets = przmterm_session::keyword_sets(&self.config_dir);
        self.current = Some(name.clone());
        self.creating = false;
        self.name = name.clone();
        self.set = set.clone();
        self.saved = set;
        self.users = przmterm_session::keyword_set_users(&self.config_dir, &name);
        Ok(())
    }

    fn delete(&mut self) {
        let Some(name) = self.current.clone() else {
            return;
        };
        match przmterm_session::delete_keyword_set(&self.config_dir, &name) {
            Ok(()) => {
                self.changes.push(KeywordChange::Deleted(name));
                self.sets = przmterm_session::keyword_sets(&self.config_dir);
                self.load_first();
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        self.confirm_delete = false;
    }

    /// The editor, in the page.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.header(ui);
        self.delete_popup(ui.ctx());
        self.rename_popup(ui.ctx());
        ui.add_space(6.0);
        if self.current.is_none() && !self.creating {
            self.empty_ui(ui);
        } else {
            self.set_ui(ui);
        }
        if let Some(err) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
        if self.pending.is_some() {
            self.pending_ui(ui);
        }
    }

    /// The set being edited (a list to pick another), New, Delete, and who
    /// uses it.
    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Editing");
            let shown = match (&self.current, self.creating) {
                // Renamed: the new name until the settings are saved.
                (Some(name), _) if name.as_str() != self.name.trim() => {
                    RichText::new(format!("{} (renamed, not saved)", self.name.trim())).italics()
                }
                (Some(name), _) => RichText::new(name.as_str()),
                (None, true) => {
                    RichText::new(format!("{} (new, not saved)", self.name.trim())).italics()
                }
                (None, false) => RichText::new("no set").weak(),
            };
            crate::theme::sunken_combos(ui);
            let mut pick = None;
            ui.add_enabled_ui(!self.sets.is_empty(), |ui| {
                crate::theme::combo("keyword-set-pick")
                    .width(200.0)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for name in &self.sets {
                            if ui
                                .selectable_label(self.current.as_deref() == Some(name), name)
                                .clicked()
                            {
                                pick = Some(name.clone());
                            }
                        }
                    });
            });
            if let Some(name) = pick
                && self.current.as_deref() != Some(&name)
            {
                self.request(Pending::Load(name));
            }
            let text = ui.visuals().text_color();
            if icons::icon_text_button(ui, Icon::Plus, text, "New set", None, None).clicked() {
                self.request(Pending::New);
            }
            if (self.current.is_some() || self.creating)
                && icons::icon_text_button(ui, Icon::Edit, text, "Rename…", None, None).clicked()
            {
                // The field takes the keyboard when it is first drawn, the
                // name selected to type over.
                ui.data_mut(|d| d.insert_temp(rename_field().with("fresh"), true));
                self.renaming = Some(self.name.trim().to_string());
            }
            if self.current.is_some()
                && icons::icon_text_button(ui, Icon::Delete, text, "Delete…", None, None).clicked()
            {
                self.confirm_delete = true;
            }
        });
        // Choosing a set to edit does not apply it: say who uses it.
        let used = match (&self.current, self.users.len()) {
            (None, _) => String::new(),
            (Some(_), 0) => "No session uses this set yet: choose it above.".to_string(),
            (Some(_), _) => format!("Used by {}.", self.users_text()),
        };
        if !used.is_empty() {
            ui.weak(used);
        }
    }

    /// The set's new name, over everything. Like the other changes, it is
    /// saved with the settings.
    fn rename_popup(&mut self, ctx: &egui::Context) {
        let Some(name) = &mut self.renaming else {
            return;
        };
        let mut done = None;
        let field_id = rename_field();
        let modal = egui::Modal::new(egui::Id::unique("keyword-rename"))
            .frame(crate::widgets::ConfirmDelete::frame(&ctx.global_style()))
            .show(ctx, |ui| {
                crate::widgets::titled(
                    ui,
                    "Rename keyword set",
                    crate::widgets::DIALOG_WIDTH,
                    |ui| {
                        ui.label("New name:");
                        ui.add_space(6.0);
                        let field = ui.add(
                            egui::TextEdit::singleline(name)
                                .id(field_id)
                                .hint_text("Set name")
                                .desired_width(f32::INFINITY),
                        );
                        if ui
                            .data_mut(|d| d.remove_temp::<bool>(field_id.with("fresh")))
                            .unwrap_or(false)
                        {
                            field.request_focus();
                            let mut state =
                                egui::text_edit::TextEditState::load(ui.ctx(), field_id)
                                    .unwrap_or_default();
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(name.chars().count()),
                                )));
                            state.store(ui.ctx(), field_id);
                        }
                        let trimmed = name.trim();
                        let taken = self.current.as_deref() != Some(trimmed)
                            && self.sets.iter().any(|s| s == trimmed);
                        let problem = if taken {
                            Some(format!("A set called {trimmed} already exists."))
                        } else {
                            przmterm_session::validate_name(trimmed).err()
                        };
                        if let Some(p) = &problem {
                            ui.colored_label(crate::theme::p().danger_text, upper_first(p));
                        }
                        let enter =
                            field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.add_space(20.0);
                        // Plain buttons: the keyboard stays in the field (Enter renames,
                        // Esc cancels).
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let rename = ui
                                .add_enabled_ui(problem.is_none(), |ui| {
                                    crate::widgets::primary_button(ui, "Rename")
                                })
                                .inner;
                            if rename.clicked() {
                                done = Some(true);
                            }
                            if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                                done = Some(false);
                            }
                        });
                        if enter && problem.is_none() {
                            done = Some(true);
                        }
                    },
                );
            });
        match done {
            Some(true) => {
                self.name = name.trim().to_string();
                self.renaming = None;
            }
            Some(false) => self.renaming = None,
            None if modal.should_close() => self.renaming = None,
            None => {}
        }
    }

    /// "Delete the set X?", over everything.
    fn delete_popup(&mut self, ctx: &egui::Context) {
        if !self.confirm_delete {
            return;
        }
        let Some(name) = self.current.clone() else {
            self.confirm_delete = false;
            return;
        };
        let warning = (!self.users.is_empty()).then(|| {
            format!(
                "{} will have no keywords (or take the set of the folder above).",
                upper_first(&self.users_text())
            )
        });
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let answer = crate::widgets::ConfirmDelete {
            warning: warning.as_deref(),
            ..crate::widgets::ConfirmDelete::new(
                "Delete keyword set",
                "This keyword set will be deleted:",
                crate::widgets::Target::One {
                    name: &name,
                    mono: false,
                },
            )
        }
        .show(ctx, egui::Id::unique("keyword-delete"), escape, |_| {});
        match answer {
            Some(true) => self.delete(),
            Some(false) => self.confirm_delete = false,
            None => {}
        }
    }

    /// "the global settings and 3 sessions or folders".
    fn users_text(&self) -> String {
        let global = self.config_dir.join(przmterm_session::DEFAULTS_FILE);
        let others = self.users.iter().filter(|p| **p != global).count();
        let others = match others {
            0 => String::new(),
            1 => "1 session or folder".to_string(),
            n => format!("{n} sessions or folders"),
        };
        match (self.users.contains(&global), others.is_empty()) {
            (true, true) => "the global settings".to_string(),
            (true, false) => format!("the global settings and {others}"),
            (false, _) => others,
        }
    }

    /// No set to edit yet.
    fn empty_ui(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(crate::theme::p().bg_input)
            .stroke(egui::Stroke::new(1.0, crate::theme::p().border_subtle))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.strong("No keyword sets yet");
                    ui.add_space(4.0);
                    ui.weak(
                        "Make one to colour words like “down” or “error” in the \
                         output, then choose it above.",
                    );
                    ui.add_space(8.0);
                    let text = ui.visuals().text_color();
                    if icons::icon_text_button(ui, Icon::Plus, text, "New set", None, None)
                        .clicked()
                    {
                        self.request(Pending::New);
                    }
                });
            });
    }

    /// Does `action` now, or asks first if there are unsaved changes.
    fn request(&mut self, action: Pending) {
        if self.dirty() {
            self.pending = Some(action);
        } else {
            self.perform(action);
        }
    }

    fn perform(&mut self, action: Pending) {
        match action {
            Pending::Load(name) => self.load(&name),
            Pending::New => self.new_set(),
        }
    }

    /// Puts back the set as it was last saved (or drops a new one).
    fn discard(&mut self) {
        match self.current.clone() {
            Some(name) => self.load(&name),
            None => self.load_first(),
        }
        self.error = None;
    }

    /// The "unsaved changes" question.
    fn pending_ui(&mut self, ui: &mut egui::Ui) {
        let Some(action) = self.pending.clone() else {
            return;
        };
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "The changes to {} are not saved. They will be lost if you go on.",
                    self.name.trim()
                ),
            );
            ui.horizontal(|ui| {
                if ui.button("Back").clicked() {
                    self.pending = None;
                }
                if ui.button("Discard changes").clicked() {
                    self.pending = None;
                    self.discard();
                    self.perform(action.clone());
                }
                if crate::widgets::primary_button(ui, "Save and go on").clicked() {
                    self.pending = None;
                    match self.save() {
                        Ok(()) => self.perform(action.clone()),
                        Err(e) => self.error = Some(e),
                    }
                }
            });
        });
    }

    fn set_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        // One box: a title band (Rules, how many, help, Find), the column
        // titles and the rules, and a foot band (Add rule).
        let pal = crate::theme::p();
        let gap = ui.spacing().item_spacing.y;
        let count = self.set.rules.len();
        let mut remove = None;
        let mut swap = None;
        let mut add = false;
        let dirty = self.dirty() && self.pending.is_none();
        let mut discard = false;
        let show_foot = std::mem::take(&mut self.show_foot) && !self.show_new;
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, pal.border_subtle))
            .corner_radius(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                band(ui, true, |ui| {
                    ui.label(
                        RichText::new("Rules")
                            .font(crate::theme::section_font())
                            .color(pal.text_primary),
                    );
                    ui.label(RichText::new(count.to_string()).color(pal.text_secondary));
                    crate::widgets::help_icon(
                        ui,
                        "Where matches overlap, the longest wins. Words match whole: \
                         “up” colours “link-up”, not “backup”.",
                    );
                    ui.add_space(8.0);
                    crate::theme::checkbox(ui, &mut self.set.match_case, "Match case");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Wide enough to read what is typed: most of what the
                        // title leaves.
                        let width = (ui.available_width() * 0.42).clamp(150.0, 252.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .hint_text(crate::icons::hint(ui, "Find a rule"))
                                .desired_width(width),
                        );
                    });
                });
                band_line(ui, pal.border_subtle);
                egui::Frame::new()
                    .fill(pal.bg_input)
                    .inner_margin(egui::Margin::symmetric(8, 0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // A scroll bar that shows, beside the rows (not over them).
                        ui.style_mut().spacing.scroll = egui::style::ScrollStyle {
                            // The handle in the text's colour: the usual one is
                            // the box's own and would not show.
                            foreground_color: true,
                            ..egui::style::ScrollStyle::solid()
                        };
                        rule_header(ui);
                        band_line(ui, inner_line());
                        ui.spacing_mut().item_spacing.y = gap;
                        ui.add_space(gap);
                        // As tall as the rules, up to eight of them.
                        let row = ui.spacing().interact_size.y + gap;
                        let height = (row * count.max(1) as f32).min(row * 8.0);
                        egui::ScrollArea::vertical()
                            .id_salt("keyword-rules")
                            .min_scrolled_height(height)
                            .max_height(height)
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                            )
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                let filter = self.filter.trim().to_lowercase();
                                let mut first = true;
                                for (i, rule) in self.set.rules.iter_mut().enumerate() {
                                    if !filter.is_empty()
                                        && !rule.text.to_lowercase().contains(&filter)
                                        && !rule.regex.to_lowercase().contains(&filter)
                                    {
                                        continue;
                                    }
                                    // A faint line between rules, to follow one
                                    // across to its ×.
                                    if !first {
                                        let at = ui.cursor().top() - gap / 2.0;
                                        ui.painter().hline(
                                            ui.max_rect().x_range(),
                                            at,
                                            egui::Stroke::new(1.0, inner_line()),
                                        );
                                    }
                                    first = false;
                                    // Moving rules while filtered would be confusing.
                                    let movable = filter.is_empty();
                                    let field = rule_row(
                                        ui,
                                        i,
                                        count,
                                        movable,
                                        rule,
                                        &mut remove,
                                        &mut swap,
                                    );
                                    // The rule just added: in sight, ready to type.
                                    if self.show_new && i + 1 == count {
                                        field.request_focus();
                                        field.scroll_to_me(Some(egui::Align::Center));
                                        self.show_new = false;
                                        self.show_foot = true;
                                    }
                                }
                                if self.set.rules.is_empty() {
                                    ui.weak("No rules yet.");
                                }
                            });
                        ui.add_space(gap);
                    });
                band_line(ui, pal.border_subtle);
                // Add rule, and beside it whether there is something to save.
                band(ui, false, |ui| {
                    let text = ui.visuals().text_color();
                    let add_button =
                        icons::icon_text_button(ui, Icon::Plus, text, "Add rule", None, None);
                    add = add_button.clicked();
                    if show_foot {
                        add_button.scroll_to_me(Some(egui::Align::Max));
                    }
                    if dirty {
                        ui.add_space(8.0);
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "Unsaved changes: saved with the settings.",
                        );
                        discard = ui.small_button("Discard").clicked();
                    }
                });
            });
        if let Some(i) = remove {
            self.set.rules.remove(i);
        }
        if let Some((a, b)) = swap {
            self.set.rules.swap(a, b);
        }
        if add {
            self.set.rules.push(Keyword {
                color: Some("#ffff00".into()),
                ..Keyword::default()
            });
            // Shown next frame: no filter hides it.
            self.filter.clear();
            self.show_new = true;
        }
        if discard {
            self.discard();
        }

        ui.add_space(8.0);
        ui.strong("Preview");
        self.preview(ui);
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        if self
            .compiled
            .as_ref()
            .is_none_or(|(s, _, _)| *s != self.set)
        {
            let (h, problems) = Highlighter::new(&self.set);
            self.compiled = Some((self.set.clone(), h, problems));
        }
        let Some((_, highlighter, problems)) = &self.compiled else {
            return;
        };
        for p in problems {
            ui.colored_label(ui.visuals().warn_fg_color, p);
        }
        let font = egui::FontId::monospace(13.0);
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = egui::text::LayoutJob::default();
            for (n, line) in text.as_str().split('\n').enumerate() {
                if n > 0 {
                    job.append("\n", 0.0, plain(&font));
                }
                let chars: Vec<char> = line.chars().collect();
                let mut at = 0;
                for h in highlighter.spans(line) {
                    let before: String = chars[at..h.range.start].iter().collect();
                    job.append(&before, 0.0, plain(&font));
                    let word: String = chars[h.range.clone()].iter().collect();
                    let mut format = plain(&font);
                    if let Some([r, g, b]) = h.fg {
                        format.color = Color32::from_rgb(r, g, b);
                    }
                    if let Some([r, g, b]) = h.bg {
                        format.background = Color32::from_rgb(r, g, b);
                    }
                    job.append(&word, 0.0, format);
                    at = h.range.end;
                }
                let rest: String = chars[at..].iter().collect();
                job.append(&rest, 0.0, plain(&font));
            }
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        egui::Frame::new()
            .fill(Color32::from_rgb(20, 22, 26))
            .inner_margin(6.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.sample)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE)
                        .layouter(&mut layouter),
                );
            });
        ui.weak("Type any text above to try the rules.");
    }
}

fn plain(font: &egui::FontId) -> egui::TextFormat {
    egui::TextFormat {
        font_id: font.clone(),
        color: Color32::from_rgb(220, 220, 220),
        ..Default::default()
    }
}

/// The widths of a rule's columns, but the text's: it takes the rest.
const MOVE_W: f32 = 48.0;
const KIND_W: f32 = 76.0;
const COLOR_W: f32 = 60.0;
const BACK_W: f32 = 76.0;
const BOLD_W: f32 = 52.0;
const REMOVE_W: f32 = 24.0;

fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The width left for a rule's text in `ui`.
fn text_width(ui: &egui::Ui) -> f32 {
    let gaps = ui.spacing().item_spacing.x * 6.0;
    (ui.available_width() - MOVE_W - KIND_W - COLOR_W - BACK_W - BOLD_W - REMOVE_W - gaps).max(80.0)
}

/// A cell `width` wide in a row as tall as a field.
fn cell<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let height = ui.spacing().interact_size.y;
    cell_of(ui, width, height, add)
}

/// A cell `width` by `height`, its content centred up and down.
fn cell_of<R>(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.allocate_ui_with_layout(
        egui::vec2(width, height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            add(ui)
        },
    )
    .inner
}

/// The rename popup's name field.
fn rename_field() -> egui::Id {
    egui::Id::unique("keyword-rename-field")
}

/// A band across the rules box, its content in a row: the title band
/// (`top`, with the box's top corners) or the foot band.
fn band(ui: &mut egui::Ui, top: bool, add: impl FnOnce(&mut egui::Ui)) {
    let corners = if top {
        egui::CornerRadius {
            nw: 6,
            ne: 6,
            sw: 0,
            se: 0,
        }
    } else {
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 6,
            se: 6,
        }
    };
    // A shade off the rules' own background: a step darker in the light
    // look, a step lighter in the dark one.
    let fill = if ui.visuals().dark_mode {
        crate::theme::p().bg_hover
    } else {
        crate::theme::p().bg_sidebar
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(corners)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                add(ui);
            });
        });
}

/// A line across the rules box, between its parts.
fn band_line(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
}

/// The lines inside the rules (under the column titles, between rules):
/// the faint border would not show on the rules' background.
fn inner_line() -> Color32 {
    crate::theme::p().border_strong.gamma_multiply(0.6)
}

/// The column titles, lined up with [`rule_row`].
fn rule_header(ui: &mut egui::Ui) {
    // The rows below leave room for their scroll bar.
    let text = text_width(ui) - ui.spacing().scroll.allocated_width();
    // A thin row in small capitals, its words in the middle of its height:
    // titles of columns, not a row of fields nor the box's title.
    let font = egui::FontId::proportional(crate::theme::caption_font().size - 1.0);
    let h = 24.0;
    let title = |ui: &mut egui::Ui, text: &str| {
        ui.label(
            egui::RichText::new(text.to_uppercase())
                .font(font.clone())
                .color(crate::theme::p().text_secondary),
        )
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        cell_of(ui, MOVE_W, h, |_| ());
        cell_of(ui, KIND_W, h, |ui| title(ui, "Type"));
        cell_of(ui, text, h, |ui| title(ui, "Word or expression"));
        cell_of(ui, COLOR_W, h, |ui| title(ui, "Colour"));
        cell_of(ui, BACK_W, h, |ui| {
            title(ui, "Background").on_hover_text("Background colour")
        });
        cell_of(ui, BOLD_W, h, |_| ());
        cell_of(ui, REMOVE_W, h, |_| ());
    });
}

/// One rule: move buttons, word/regex, the text (as wide as there is room),
/// colours, bold, remove. Its text field.
fn rule_row(
    ui: &mut egui::Ui,
    i: usize,
    count: usize,
    movable: bool,
    rule: &mut Keyword,
    remove: &mut Option<usize>,
    swap: &mut Option<(usize, usize)>,
) -> egui::Response {
    let text = text_width(ui);
    ui.horizontal(|ui| {
        cell(ui, MOVE_W, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_enabled_ui(movable && i > 0, |ui| {
                if icons::button(ui, Icon::ChevronUp, false)
                    .on_hover_text("Move up")
                    .clicked()
                {
                    *swap = Some((i - 1, i));
                }
            });
            ui.add_enabled_ui(movable && i + 1 < count, |ui| {
                if icons::button(ui, Icon::ChevronDown, false)
                    .on_hover_text("Move down")
                    .clicked()
                {
                    *swap = Some((i, i + 1));
                }
            });
        });
        // A row with no text yet remembers which kind was picked.
        let kind_id = ui.make_persistent_id(("keyword-kind-empty", i));
        let is_regex = if !rule.regex.is_empty() {
            true
        } else if !rule.text.is_empty() {
            false
        } else {
            ui.data(|d| d.get_temp::<bool>(kind_id)).unwrap_or(false)
        };
        let mut kind = is_regex;
        cell(ui, KIND_W, |ui| {
            crate::theme::combo(("keyword-kind", i))
                .width(KIND_W - 4.0)
                .selected_text(if kind { "regex" } else { "word" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut kind, false, "word");
                    ui.selectable_value(&mut kind, true, "regex");
                });
        });
        if kind != is_regex {
            if kind {
                rule.regex = std::mem::take(&mut rule.text);
            } else {
                rule.text = std::mem::take(&mut rule.regex);
            }
            ui.data_mut(|d| d.insert_temp(kind_id, kind));
        }
        let field = if kind {
            &mut rule.regex
        } else {
            &mut rule.text
        };
        let field = ui.add_sized(
            [text, ui.spacing().interact_size.y],
            egui::TextEdit::singleline(field).font(egui::TextStyle::Monospace),
        );
        cell(ui, COLOR_W, |ui| {
            color_pick(ui, &mut rule.color, [255, 255, 0], "Text colour")
        });
        cell(ui, BACK_W, |ui| {
            color_pick(ui, &mut rule.background, [60, 60, 60], "Background")
        });
        cell(ui, BOLD_W, |ui| {
            crate::theme::checkbox(ui, &mut rule.bold, "bold")
        });
        cell(ui, REMOVE_W, |ui| {
            if icons::button(ui, Icon::Close, false)
                .on_hover_text("Remove the rule")
                .clicked()
            {
                *remove = Some(i);
            }
        });
        field
    })
    .inner
}

/// A colour that can be set or not: a checkbox and a picker.
fn color_pick(ui: &mut egui::Ui, value: &mut Option<String>, default: [u8; 3], hover: &str) {
    ui.horizontal(|ui| {
        let mut on = value.is_some();
        if crate::theme::checkbox(ui, &mut on, "")
            .on_hover_text(hover)
            .changed()
        {
            *value = on.then(|| format_color(default));
        }
        if let Some(text) = value {
            let mut rgb = parse_color(text).unwrap_or(default);
            if crate::colorpick::button(ui, &mut rgb).changed() {
                *text = format_color(rgb);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_renames_and_checks_sets() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = KeywordEditor::new(dir.path(), None);
        assert!(
            e.current.is_none() && !e.creating,
            "no set is made when there are none"
        );
        e.new_set();
        e.name = "Cisco".into();
        e.set.rules[0].text = "down".into();
        e.set.rules.push(Keyword::default()); // a blank row is dropped
        e.save().unwrap();
        assert_eq!(przmterm_session::keyword_sets(dir.path()), ["Cisco"]);
        assert_eq!(e.set.rules.len(), 1);
        assert!(!e.dirty());

        // A bad expression is refused with the reason.
        e.set.rules.push(Keyword {
            regex: "(open".into(),
            color: Some("#ff0000".into()),
            ..Keyword::default()
        });
        assert!(e.save().unwrap_err().contains("regular expression"));
        e.set.rules.pop();

        // Renaming moves the file and the sessions that chose it.
        let session = dir.path().join("sessions/r1.toml");
        std::fs::create_dir_all(session.parent().unwrap()).unwrap();
        std::fs::write(&session, "host = \"10.0.0.1\"\nkeywords = \"Cisco\"\n").unwrap();
        e.name = "Network".into();
        e.save().unwrap();
        assert_eq!(przmterm_session::keyword_sets(dir.path()), ["Network"]);
        assert!(
            std::fs::read_to_string(&session)
                .unwrap()
                .contains("\"Network\"")
        );
        assert_eq!(e.users, std::slice::from_ref(&session));
        assert!(
            e.changes
                .contains(&KeywordChange::Renamed("Cisco".into(), "Network".into()))
        );

        // Unsaved changes hold back switching sets until answered.
        e.set.match_case = true;
        e.request(Pending::New);
        assert!(e.pending.is_some() && e.current.as_deref() == Some("Network"));
        e.pending = None;
        e.discard();
        assert!(!e.dirty() && !e.set.match_case);

        // A second set cannot take an existing name.
        e.new_set();
        e.name = "Network".into();
        assert!(e.save().unwrap_err().contains("already exists"));
        e.discard();

        // Deleting the last set leaves nothing (no new set in its place),
        // and the session no longer names it.
        e.delete();
        assert!(e.current.is_none() && !e.creating);
        assert!(przmterm_session::keyword_sets(dir.path()).is_empty());
        assert!(
            !std::fs::read_to_string(&session)
                .unwrap()
                .contains("keywords")
        );
        assert!(
            e.changes
                .contains(&KeywordChange::Deleted("Network".into()))
        );
    }
}
