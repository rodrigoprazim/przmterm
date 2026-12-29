//! The script editor: a script's name, folder and text, checked as it is
//! typed, and a test run beside it that sends nothing anywhere: it asks the
//! script's questions and shows what the script would type at the prompt.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use eframe::egui;
use egui::Key;
use przmterm_script::{Outcome, Problem, Request, Script, SessionInfo};
use przmterm_session::scripts::ScriptFolder;

use crate::theme::{SPACE_4, SPACE_8, SPACE_12, p};

/// What the editor asks of the app.
pub enum EditorResult {
    /// Still open, nothing to do.
    Open,
    /// Closed (saved or not).
    Closed,
    /// Saved: `old` is where the script was before (renamed or moved when it
    /// differs from `new`).
    /// `close`: the editor closes too (*Save and Close*).
    Saved {
        old: Option<PathBuf>,
        new: PathBuf,
        close: bool,
    },
    /// Delete the script (the app asks first).
    Delete(PathBuf),
    /// Show the Script Guide.
    Guide,
}

/// A line of the test's result.
enum Line {
    /// Text the script typed, up to an Enter (`true`) or not yet.
    Typed(String, bool),
    /// What it would have waited for, read or paused.
    Note(String),
    /// A `log` line.
    Log(String),
    /// How it ended, when not normally.
    End(String, bool),
}

/// A question asked by the test, answered or waiting.
struct Asked {
    question: String,
    secret: bool,
    answer: String,
    /// Still waiting: where the answer goes.
    reply: Option<Sender<Option<String>>>,
}

/// A test run of the editor's script.
struct TestRun {
    script: Script,
    lines: Vec<Line>,
    asked: Vec<Asked>,
    done: bool,
}

pub struct ScriptEditor {
    id: egui::Id,
    /// The file, once saved.
    path: Option<PathBuf>,
    name: String,
    /// The folder it goes in.
    folder: PathBuf,
    source: String,
    /// As last saved (or opened), to know what changed.
    saved: (String, PathBuf, String),
    problem: Option<Problem>,
    problem_of: String,
    error: Option<String>,
    test: Option<TestRun>,
    confirm_discard: bool,
    /// Another script chosen in the list over unsaved changes (none: a new
    /// one): opened once the changes are discarded.
    switch_to: Option<Option<PathBuf>>,
}

/// The name, host and user name a test plays.
fn test_info() -> SessionInfo {
    SessionInfo {
        name: "test".into(),
        host: "192.0.2.1".into(),
        username: "user".into(),
    }
}

impl ScriptEditor {
    /// A new script in `folder`, maybe from an example.
    pub fn new(folder: &Path, name: &str, source: &str) -> Self {
        let mut editor = Self::open(None, name, folder, source.to_string());
        // Not saved yet: even an example is a change.
        editor.saved = (String::new(), folder.to_path_buf(), String::new());
        editor
    }

    /// The script at `path`.
    pub fn edit(path: &Path) -> Result<Self, String> {
        let source = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
        Ok(Self::open(Some(path.to_path_buf()), &name, &folder, source))
    }

    /// A copy of the script at `path`, not saved yet.
    pub fn duplicate(path: &Path) -> Result<Self, String> {
        let mut editor = Self::edit(path)?;
        editor.path = None;
        editor.name = format!("{} copy", editor.name);
        editor.saved.0 = String::new();
        Ok(editor)
    }

    fn open(path: Option<PathBuf>, name: &str, folder: &Path, source: String) -> Self {
        Self {
            id: egui::Id::unique(("script-editor", path.clone())),
            path,
            name: name.to_string(),
            folder: folder.to_path_buf(),
            saved: (name.to_string(), folder.to_path_buf(), source.clone()),
            source,
            problem: None,
            problem_of: String::new(),
            error: None,
            test: None,
            confirm_discard: false,
            switch_to: None,
        }
    }

    /// Opens another script (none: a new one in `root`) in this window,
    /// which keeps its place.
    fn switch(&mut self, to: Option<PathBuf>, root: &Path) {
        let next = match &to {
            Some(path) => Self::edit(path),
            None => Ok(Self::new(root, "", "")),
        };
        match next {
            Ok(mut next) => {
                next.id = self.id;
                *self = next;
            }
            Err(e) => self.error = Some(format!("Cannot open the script: {e}")),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn has_changes(&self) -> bool {
        self.dirty()
    }

    fn dirty(&self) -> bool {
        (self.name.trim(), &self.folder, &self.source)
            != (self.saved.0.as_str(), &self.saved.1, &self.saved.2)
    }

    fn save(&mut self) -> Option<EditorResult> {
        let old = self.path.clone();
        match przmterm_session::scripts::write_script(
            &self.folder,
            &self.name,
            &self.source,
            old.as_deref(),
        ) {
            Ok(new) => {
                self.path = Some(new.clone());
                self.name = self.name.trim().trim_end_matches(".rhai").to_string();
                self.saved = (self.name.clone(), self.folder.clone(), self.source.clone());
                self.error = None;
                Some(EditorResult::Saved {
                    old,
                    new,
                    close: false,
                })
            }
            Err(e) => {
                self.error = Some(e.to_string());
                None
            }
        }
    }

    fn start_test(&mut self, ctx: &egui::Context) {
        let info = test_info();
        let ctx = ctx.clone();
        let script = Script::rehearse(
            self.name.clone(),
            self.source.clone(),
            info,
            Arc::new(move || ctx.request_repaint()),
        );
        self.test = Some(TestRun {
            script,
            lines: Vec::new(),
            asked: Vec::new(),
            done: false,
        });
    }

    /// Takes in what the test run asked since the last frame.
    fn follow_test(&mut self, ctx: &egui::Context) {
        let Some(test) = &mut self.test else {
            return;
        };
        for request in test.script.poll() {
            match request {
                Request::Send(text) => typed(&mut test.lines, &text),
                Request::Note(text) => test.lines.push(Line::Note(text)),
                Request::Log(text) => test.lines.push(Line::Log(text)),
                Request::Prompt {
                    question,
                    secret,
                    reply,
                } => test.asked.push(Asked {
                    question,
                    secret,
                    answer: String::new(),
                    reply: Some(reply),
                }),
                Request::Done(outcome) => {
                    test.done = true;
                    match outcome {
                        Outcome::Finished => {}
                        Outcome::Cancelled => test.lines.push(Line::End("Stopped.".into(), false)),
                        Outcome::Failed(e) => test.lines.push(Line::End(e, true)),
                    }
                }
            }
        }
        if !test.done {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// Draws the editor. `folders`: the scripts' folders, to pick from.
    pub fn show(&mut self, ctx: &egui::Context, folders: &ScriptFolder) -> EditorResult {
        self.follow_test(ctx);
        if self.problem_of != self.source {
            self.problem = przmterm_script::problem(&self.source);
            self.problem_of = self.source.clone();
        }
        let asking = self.confirm_discard;
        let mut result = EditorResult::Open;
        let mut open = true;
        let mut close = false;
        let save_keys = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S));
        let escape = !self.confirm_discard && ctx.input(|i| i.key_pressed(Key::Escape));
        let title = match &self.path {
            Some(_) => format!("Script: {}", self.saved.0),
            None => "New Script".to_string(),
        };
        // Starts at 900 × 560 or what fits; then as the user makes it
        // (resized by its edges in theme::hand_resize, not by egui).
        let screen = ctx.content_rect().size();
        let start = egui::vec2(
            (screen.x - 64.0).clamp(560.0, 900.0),
            (screen.y - 120.0).clamp(340.0, 560.0),
        );
        let (min, max) =
            crate::shell::fitting(ctx, egui::vec2(560.0, 340.0), egui::vec2(16.0, 40.0));
        let window_id = crate::theme::reopen_id(ctx, self.id);
        let size = crate::theme::hand_size(ctx, window_id, start, min, max);
        let shown = egui::Window::new(crate::theme::window_title(ctx, title))
            .id(window_id)
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .resizable(false)
            .fixed_size(size)
            .collapsible(false)
            .show(ctx, |ui| {
                // When a resize starts (even a click on an edge with no
                // drag), egui lays the window out once at its smallest, in
                // a frame it never shows, to learn how small it can go. The
                // panels would keep the widths of that frame (the test side
                // squeezed): they are left out of it, and the smallest is
                // the window's own.
                if ui.is_sizing_pass() {
                    ui.allocate_space(egui::vec2(min.x, 0.0));
                    return;
                }
                // Panels share the window exactly: nothing in them can make
                // it bigger than the user leaves it.
                egui::Panel::bottom(("script-editor-foot", self.id))
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                        top: 8,
                        ..Default::default()
                    }))
                    .resizable(false)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| self.footer(ui, &mut result, &mut close, save_keys));
                    });
                let width = ui.available_width();
                // In a narrow window the test side gives the script more room.
                let (least, start) = if width < 640.0 {
                    (160.0, width * 0.4)
                } else {
                    (240.0, width * 0.45)
                };
                egui::Panel::right(("script-editor-test", self.id))
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                        left: 12,
                        ..Default::default()
                    }))
                    .resizable(true)
                    .default_size(start)
                    .size_range(least..=(width - 280.0).max(least))
                    .show(ui, |ui| self.test_side(ui));
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    ui.add_space(0.0);
                    egui::Frame::NONE
                        .inner_margin(egui::Margin {
                            right: 12,
                            ..Default::default()
                        })
                        .show(ui, |ui| self.script_side(ui, folders));
                });
            });
        // Not modal: the Script Guide and the lists stay usable beside it.
        crate::theme::hand_resize(ctx, window_id, shown.as_ref(), size, min, max);
        if !open || close || escape {
            if self.dirty() {
                self.confirm_discard = true;
            } else {
                return EditorResult::Closed;
            }
        }
        // Asked from the next frame: the Esc that asks does not answer too.
        if asking && self.confirm_discard && self.discard_question(ctx) {
            // Discarded to open another script, or to close.
            if let Some(to) = self.switch_to.take() {
                self.switch(to, &folders.dir);
                return EditorResult::Open;
            }
            return EditorResult::Closed;
        }
        if !self.confirm_discard {
            self.switch_to = None;
        }
        if self.confirm_discard && !asking {
            ctx.request_repaint();
        }
        result
    }

    /// Delete and Script Guide on the left; Cancel, Apply (saves and stays
    /// open), and Save and Close on the right.
    fn footer(
        &mut self,
        ui: &mut egui::Ui,
        result: &mut EditorResult,
        close: &mut bool,
        save_keys: bool,
    ) {
        if let Some(path) = &self.path
            && crate::icons::icon_text_button(
                ui,
                crate::icons::Icon::Delete,
                p().danger_text,
                "Delete",
                None,
                Some(p().danger_text),
            )
            .clicked()
        {
            *result = EditorResult::Delete(path.clone());
        }
        if crate::widgets::secondary_button(ui, "Script Guide")
            .on_hover_text("How to write scripts, with examples")
            .clicked()
        {
            *result = EditorResult::Guide;
        }
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let keys = if cfg!(target_os = "macos") {
                "⌘S"
            } else {
                "Ctrl+S"
            };
            let save_close = crate::widgets::primary_button(ui, "Save and Close").clicked();
            let save = crate::widgets::secondary_button(ui, "Apply")
                .on_hover_text(keys)
                .clicked()
                || save_keys;
            if (save || save_close)
                && let Some(mut saved) = self.save()
            {
                if let EditorResult::Saved { close, .. } = &mut saved {
                    *close = save_close;
                }
                *result = saved;
            }
            if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                *close = true;
            }
        });
    }

    /// "Discard the changes?"; true when they are.
    fn discard_question(&mut self, ctx: &egui::Context) -> bool {
        let mut discard = false;
        let mut keep = ctx.input(|i| i.key_pressed(Key::Escape));
        egui::Modal::new(self.id.with("discard"))
            .frame(crate::theme::question_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(crate::theme::DIALOG_WIDTH);
                ui.label(
                    egui::RichText::new("Discard the changes?")
                        .font(crate::theme::section_font())
                        .color(p().text_primary),
                );
                ui.add_space(SPACE_4);
                ui.label("What was changed in this script is not saved.");
                ui.add_space(SPACE_12);
                match crate::widgets::question_buttons(
                    ui,
                    ("Discard", crate::widgets::Yes::Danger),
                    "Keep editing",
                    true,
                ) {
                    Some(true) => discard = true,
                    Some(false) => keep = true,
                    None => {}
                }
            });
        if keep {
            self.confirm_discard = false;
        }
        discard
    }

    /// Name, folder and the script, with its check.
    fn script_side(&mut self, ui: &mut egui::Ui, folders: &ScriptFolder) {
        // Every script, to open another here.
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Script").color(p().text_secondary));
            let shown = match &self.path {
                Some(path) => scripts_reference(folders, path),
                None => "New script".to_string(),
            };
            let mut picked: Option<Option<PathBuf>> = None;
            crate::theme::combo(self.id.with("pick"))
                .selected_text(shown)
                .width(ui.available_width())
                .height(360.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.path.is_none(), "New script")
                        .clicked()
                    {
                        picked = Some(None);
                    }
                    ui.separator();
                    for script in folders.all_scripts() {
                        let on = self.path.as_deref() == Some(script.path.as_path());
                        if ui.selectable_label(on, &script.reference).clicked() && !on {
                            picked = Some(Some(script.path.clone()));
                        }
                    }
                })
                .response
                .on_hover_text("Open another script here");
            if let Some(to) = picked {
                if self.dirty() {
                    self.switch_to = Some(to);
                    self.confirm_discard = true;
                } else {
                    self.switch(to, &folders.dir);
                }
            }
        });
        ui.add_space(SPACE_4);
        // Name and folder side by side, or one over the other when narrow.
        let stacked = ui.available_width() < 400.0;
        let layout = if stacked {
            egui::Layout::top_down(egui::Align::Min)
        } else {
            egui::Layout::left_to_right(egui::Align::Min)
        };
        ui.with_layout(layout, |ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("Name").color(p().text_secondary));
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text("e.g. ont-status")
                        .desired_width(if stacked { ui.available_width() } else { 220.0 }),
                );
            });
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("Folder").color(p().text_secondary));
                let shown = folder_label(folders, &self.folder);
                let wide = ui.available_width();
                crate::theme::combo(self.id.with("folder"))
                    .selected_text(shown)
                    .width(if stacked { wide } else { wide.max(160.0) })
                    .show_ui(ui, |ui| {
                        folder_choices(ui, folders, &mut self.folder, 0);
                    });
            });
        });
        ui.add_space(SPACE_8);
        // Room for the check's line below, with a little to spare.
        let check_room = 30.0;
        let height = (ui.available_height() - check_room).max(60.0);
        let error_line = self.problem.as_ref().and_then(|p| p.line);
        code_editor(
            ui,
            self.id.with("code"),
            &mut self.source,
            height,
            error_line,
        );
        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_4;
            match &self.problem {
                None => {
                    icon_label(ui, crate::icons::Icon::Check, p().success);
                    ui.colored_label(p().success, "No errors");
                }
                Some(problem) => {
                    let at = problem
                        .line
                        .map(|l| format!("Line {l}: "))
                        .unwrap_or_default();
                    let red = ui.visuals().error_fg_color;
                    icon_label(ui, crate::icons::Icon::Warning, red);
                    ui.colored_label(red, format!("{at}{}", problem.message));
                }
            }
        });
    }

    /// The test: its questions and its result.
    fn test_side(&mut self, ui: &mut egui::Ui) {
        // The title wraps only when the side is narrow (a wrapping row takes
        // the whole width, which would widen the side).
        let narrow = ui.available_width() < 280.0;
        let row = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(narrow);
        let line = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(line, row, |ui| {
            ui.label(
                egui::RichText::new("Test")
                    .font(crate::theme::section_font())
                    .color(p().text_primary),
            );
            ui.label(egui::RichText::new("nothing is sent to a device").color(p().text_secondary));
        });
        ui.add_space(SPACE_4);
        let running = self.test.as_ref().is_some_and(|t| !t.done);
        ui.horizontal(|ui| {
            let label = if running { "Stop" } else { "Test" };
            let clicked = if running {
                crate::widgets::secondary_button(ui, label).clicked()
            } else {
                ui.add_enabled_ui(self.problem.is_none(), |ui| {
                    crate::widgets::primary_button(ui, label)
                })
                .inner
                .on_disabled_hover_text("Fix the error first")
                .clicked()
            };
            if clicked {
                if running {
                    if let Some(t) = &self.test {
                        t.script.cancel();
                    }
                } else {
                    let ctx = ui.ctx().clone();
                    self.start_test(&ctx);
                }
            }
        });
        ui.add_space(SPACE_8);
        let Some(test) = &mut self.test else {
            ui.label(
                egui::RichText::new(
                    "Test runs the script here: it asks its questions, and Result shows \
                     what it would type at the prompt. What it waits for is taken as seen \
                     at once, and what it reads is empty.",
                )
                .color(p().text_secondary),
            );
            return;
        };
        // The questions, answered and waiting.
        let mut answered = None;
        for (i, asked) in test.asked.iter_mut().enumerate() {
            if asked.reply.is_none() {
                egui::Frame::new()
                    .stroke(egui::Stroke::new(1.0, p().border_subtle))
                    .corner_radius(crate::theme::RADIUS_CONTROL)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(&asked.question).color(p().text_secondary));
                        let answer = if asked.secret {
                            "•".repeat(asked.answer.chars().count())
                        } else {
                            asked.answer.clone()
                        };
                        ui.label(answer);
                    });
                ui.add_space(SPACE_4);
                continue;
            }
            egui::Frame::new()
                .stroke(egui::Stroke::new(1.0, p().primary))
                .fill(p().primary.gamma_multiply(0.12))
                .corner_radius(crate::theme::RADIUS_CONTROL)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(&asked.question).strong());
                    ui.horizontal(|ui| {
                        let id = egui::Id::unique(("script-test-answer", i));
                        // Enter in the field answers (seen before the field
                        // lets the focus go on it).
                        let enter = ui.memory(|m| m.has_focus(id))
                            && ui.input(|i| i.key_pressed(Key::Enter));
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut asked.answer)
                                .id(id)
                                .password(asked.secret)
                                .desired_width(ui.available_width() - 150.0),
                        );
                        if !field.has_focus() && !ui.ctx().memory(|m| m.focused().is_some()) {
                            field.request_focus();
                        }
                        if crate::widgets::primary_button(ui, "Answer").clicked() || enter {
                            answered = Some((i, true));
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                            answered = Some((i, false));
                        }
                    });
                });
            ui.add_space(SPACE_4);
        }
        if let Some((i, ok)) = answered
            && let Some(reply) = test.asked[i].reply.take()
        {
            let _ = reply.send(ok.then(|| test.asked[i].answer.clone()));
        }
        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            // Just the title: a note beside it ran under Copy on a narrow
            // side; it shows when the pointer rests on the title.
            ui.label(
                egui::RichText::new("Result")
                    .font(crate::theme::section_font())
                    .color(p().text_primary),
            )
            .on_hover_text("What the script types at the prompt");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("Copy").frame(false))
                    .on_hover_text("Copy what it types")
                    .clicked()
                {
                    ui.ctx().copy_text(typed_text(&test.lines));
                }
            });
        });
        // Room for the frame and the legend below, with a little to spare.
        let height = (ui.available_height() - 30.0).max(60.0);
        egui::Frame::new()
            .fill(crate::theme::p().bg_app)
            .stroke(egui::Stroke::new(1.0, p().border_strong))
            .corner_radius(crate::theme::RADIUS_CONTROL)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .id_salt(self.id.with("result"))
                    .max_height(height - 16.0)
                    .min_scrolled_height(height - 16.0)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        result_lines(ui, &test.lines, test.done, &test.asked);
                    });
            });
        ui.horizontal(|ui| {
            let small = |text: &str, color: egui::Color32| {
                egui::RichText::new(text)
                    .font(crate::theme::caption_font())
                    .color(color)
            };
            icon_label(ui, crate::icons::Icon::Enter, p().primary_text);
            ui.label(small("Enter", p().primary_text));
            ui.label(small("· italic: waits and reads", p().text_secondary).italics());
            ui.label(small("· log lines", log_color(ui)));
        });
    }
}

/// Text typed by the script, added to the result: lines end at its Enters.
fn typed(lines: &mut Vec<Line>, text: &str) {
    for c in text.chars() {
        let open = matches!(lines.last(), Some(Line::Typed(_, false)));
        if !open {
            lines.push(Line::Typed(String::new(), false));
        }
        let Some(Line::Typed(line, ended)) = lines.last_mut() else {
            continue;
        };
        match c {
            '\r' => *ended = true,
            // \r\n is one Enter.
            '\n' => {
                if line.is_empty() {
                    lines.pop();
                    if let Some(Line::Typed(_, ended)) = lines.last_mut() {
                        *ended = true;
                    }
                } else {
                    *ended = true;
                }
            }
            '\t' => line.push('⇥'),
            c if (c as u32) < 0x20 => {
                line.push('^');
                line.push((b'@' + c as u8) as char);
            }
            c => line.push(c),
        }
    }
}

/// What the script types, as text to copy.
fn typed_text(lines: &[Line]) -> String {
    lines
        .iter()
        .filter_map(|l| match l {
            Line::Typed(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A Lucide icon as a label, in `color`.
fn icon_label(ui: &mut egui::Ui, icon: crate::icons::Icon, color: egui::Color32) {
    let (glyph, font) = crate::icons::text(icon, 13.0);
    ui.label(egui::RichText::new(glyph).font(font).color(color));
}

fn log_color(ui: &egui::Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        egui::Color32::from_rgb(0x67, 0xe8, 0xf9)
    } else {
        egui::Color32::from_rgb(0x0e, 0x74, 0x90)
    }
}

fn result_lines(ui: &mut egui::Ui, lines: &[Line], done: bool, asked: &[Asked]) {
    let mono = egui::FontId::monospace(crate::theme::TEXT_MONO);
    for line in lines {
        match line {
            Line::Typed(text, ended) => {
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    text,
                    0.0,
                    egui::TextFormat::simple(mono.clone(), p().text_primary),
                );
                if *ended {
                    let (glyph, font) = crate::icons::text(crate::icons::Icon::Enter, 12.0);
                    job.append(
                        &glyph,
                        6.0,
                        egui::TextFormat::simple(font, p().primary_text),
                    );
                }
                ui.label(job);
            }
            Line::Note(text) => {
                ui.label(
                    egui::RichText::new(format!("  {text}"))
                        .font(mono.clone())
                        .italics()
                        .color(p().text_secondary),
                );
            }
            Line::Log(text) => {
                ui.label(
                    egui::RichText::new(text)
                        .font(mono.clone())
                        .color(log_color(ui)),
                );
            }
            Line::End(text, failed) => {
                let color = if *failed {
                    ui.visuals().error_fg_color
                } else {
                    p().text_secondary
                };
                ui.label(egui::RichText::new(text).font(mono.clone()).color(color));
            }
        }
    }
    let waiting = asked.iter().any(|a| a.reply.is_some());
    let end = if waiting {
        "… waiting for your answer"
    } else if done {
        "— end of the script —"
    } else {
        "…"
    };
    ui.label(
        egui::RichText::new(end)
            .font(mono)
            .italics()
            .color(p().text_secondary),
    );
}

/// How a script is named in the list of scripts: its path under the
/// scripts folder.
fn scripts_reference(root: &ScriptFolder, path: &Path) -> String {
    przmterm_session::scripts::reference_of(&root.dir, path)
}

/// How a folder is shown in the folder list: "Scripts" for the top, else
/// its trail.
fn folder_label(root: &ScriptFolder, dir: &Path) -> String {
    match root.find_dir(dir) {
        Some(f) if f.trail.is_empty() => "Scripts (top level)".into(),
        Some(f) => f.trail.join(" › "),
        None => dir.display().to_string(),
    }
}

fn folder_choices(ui: &mut egui::Ui, folder: &ScriptFolder, chosen: &mut PathBuf, depth: usize) {
    let label = if folder.trail.is_empty() {
        "Scripts (top level)".to_string()
    } else {
        format!("{}{}", "    ".repeat(depth - 1), folder.name)
    };
    ui.selectable_value(chosen, folder.dir.clone(), label);
    for f in &folder.folders {
        folder_choices(ui, f, chosen, depth + 1);
    }
}

/// The script's text, with line numbers (the one with an error in red) and
/// Rhai's words in colour.
fn code_editor(
    ui: &mut egui::Ui,
    id: egui::Id,
    source: &mut String,
    height: f32,
    error_line: Option<usize>,
) {
    let mono = egui::FontId::monospace(crate::theme::TEXT_MONO);
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(p().bg_app)
        .stroke(egui::Stroke::new(1.0, p().border_strong))
        .corner_radius(crate::theme::RADIUS_CONTROL)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::both()
                .id_salt(id.with("scroll"))
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let lines = source.split('\n').count().max(1);
                        let mut numbers = egui::text::LayoutJob::default();
                        for n in 1..=lines {
                            let color = if Some(n) == error_line {
                                ui.visuals().error_fg_color
                            } else {
                                p().text_disabled
                            };
                            numbers.append(
                                &format!("{n:>3}\n"),
                                0.0,
                                egui::TextFormat::simple(mono.clone(), color),
                            );
                        }
                        ui.add_space(SPACE_4);
                        ui.add(egui::Label::new(numbers).selectable(false));
                        let mut layouter =
                            |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                                // Long lines scroll sideways: one line, one number.
                                let _ = wrap;
                                let job = highlight(text.as_str(), &mono, dark);
                                ui.fonts_mut(|f| f.layout_job(job))
                            };
                        ui.add(
                            egui::TextEdit::multiline(source)
                                .id(id)
                                .code_editor()
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .desired_rows(((height - 12.0) / 18.0).max(3.0) as usize)
                                .lock_focus(true)
                                .layouter(&mut layouter),
                        );
                    });
                    follow_selection(ui, id);
                });
        });
}

/// While text is selected with the mouse past an edge of the view, the
/// view moves that way (the further past, the faster), so what is being
/// selected stays in sight; the selection follows the pointer as it does.
pub(crate) fn follow_selection(ui: &egui::Ui, id: egui::Id) {
    if !ui.ctx().is_being_dragged(id) {
        return;
    }
    let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    let step = edge_scroll(pointer, ui.clip_rect(), ui.input(|i| i.stable_dt));
    if step != egui::Vec2::ZERO {
        ui.scroll_with_delta_animation(-step, egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
}

/// How far the view moves this frame (`dt` seconds) with the pointer at
/// `pointer` and the view at `view`: nothing inside it, more the further
/// past an edge.
pub(crate) fn edge_scroll(pointer: egui::Pos2, view: egui::Rect, dt: f32) -> egui::Vec2 {
    let past = |at: f32, low: f32, high: f32| {
        if at < low {
            at - low
        } else if at > high {
            at - high
        } else {
            0.0
        }
    };
    let by = egui::vec2(
        past(pointer.x, view.left(), view.right()),
        past(pointer.y, view.top(), view.bottom()),
    );
    // 10 points a second for each point past, at least 120 a second.
    let speed = |d: f32| {
        if d == 0.0 {
            0.0
        } else {
            d.signum() * (d.abs() * 10.0).max(120.0)
        }
    };
    egui::vec2(speed(by.x), speed(by.y)) * dt.min(0.1)
}

const KEYWORDS: [&str; 22] = [
    "let", "const", "if", "else", "while", "loop", "for", "in", "fn", "return", "break",
    "continue", "true", "false", "throw", "try", "catch", "switch", "do", "until", "private",
    "this",
];

/// Rhai in colour: comments, strings, numbers, keywords and called names.
pub(crate) fn highlight(text: &str, font: &egui::FontId, dark: bool) -> egui::text::LayoutJob {
    let rgb = |d: (u8, u8, u8), l: (u8, u8, u8)| {
        let (r, g, b) = if dark { d } else { l };
        egui::Color32::from_rgb(r, g, b)
    };
    let plain = p().text_primary;
    let comment = p().text_secondary;
    let keyword = rgb((0xc0, 0x84, 0xfc), (0x7c, 0x3a, 0xed));
    let string = rgb((0x86, 0xef, 0xac), (0x15, 0x80, 0x3d));
    let number = rgb((0xfd, 0xba, 0x74), (0xc2, 0x41, 0x0c));
    let call = rgb((0x7d, 0xd3, 0xfc), (0x03, 0x69, 0xa1));
    let mut job = egui::text::LayoutJob::default();
    let mut put = |s: &str, color: egui::Color32| {
        job.append(s, 0.0, egui::TextFormat::simple(font.clone(), color));
    };
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = |i: usize| chars.get(i).map_or(text.len(), |c| c.0);
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        let next = chars.get(i + 1).map(|c| c.1);
        if c == '/' && next == Some('/') {
            let mut j = i;
            while j < chars.len() && chars[j].1 != '\n' {
                j += 1;
            }
            put(&text[start..at(j)], comment);
            i = j;
        } else if c == '"' || c == '\'' || c == '`' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].1 != c && chars[j].1 != '\n' {
                if chars[j].1 == '\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = (j + 1).min(chars.len());
            put(&text[start..at(end)], string);
            i = end;
        } else if c.is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && (chars[j].1.is_ascii_alphanumeric() || chars[j].1 == '.') {
                j += 1;
            }
            put(&text[start..at(j)], number);
            i = j;
        } else if c.is_alphabetic() || c == '_' {
            let mut j = i;
            while j < chars.len() && (chars[j].1.is_alphanumeric() || chars[j].1 == '_') {
                j += 1;
            }
            let word = &text[start..at(j)];
            let color = if KEYWORDS.contains(&word) {
                keyword
            } else if chars.get(j).map(|c| c.1) == Some('(') {
                call
            } else {
                plain
            };
            put(word, color);
            i = j;
        } else {
            let mut j = i + 1;
            while j < chars.len() {
                let d = chars[j].1;
                if d.is_alphanumeric() || d == '_' || d == '"' || d == '\'' || d == '`' || d == '/'
                {
                    break;
                }
                j += 1;
            }
            put(&text[start..at(j)], plain);
            i = j;
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selecting_past_an_edge_moves_the_view_that_way() {
        let view = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 300.0));
        let at = |x, y| edge_scroll(egui::pos2(x, y), view, 0.1);
        assert_eq!(at(200.0, 150.0), egui::Vec2::ZERO);
        // Past the right edge: right only, at least 12 points this frame.
        let right = at(405.0, 150.0);
        assert!(right.x >= 12.0 && right.y == 0.0, "{right:?}");
        // Further past is faster; left and up go back.
        assert!(at(500.0, 150.0).x > right.x);
        assert!(at(-50.0, -20.0).x < 0.0 && at(-50.0, -20.0).y < 0.0);
    }

    fn shown(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| match l {
                Line::Typed(t, e) => format!("{t}{}", if *e { "⏎" } else { "" }),
                Line::Note(t) => format!("note {t}"),
                Line::Log(t) => format!("log {t}"),
                Line::End(t, _) => format!("end {t}"),
            })
            .collect()
    }

    #[test]
    fn typing_is_split_at_its_enters() {
        let mut lines = Vec::new();
        typed(&mut lines, "terminal length 0\r");
        typed(&mut lines, "show ");
        typed(&mut lines, "ver\r\nexit\x03\tq\r\n");
        lines.push(Line::Note("waits".into()));
        typed(&mut lines, "y");
        assert_eq!(
            shown(&lines),
            [
                "terminal length 0⏎",
                "show ver⏎",
                "exit^C⇥q⏎",
                "note waits",
                "y"
            ]
        );
        assert_eq!(
            typed_text(&lines),
            "terminal length 0\nshow ver\nexit^C⇥q\ny"
        );
    }

    #[test]
    fn highlighting_keeps_every_character() {
        let text = "let a = prompt(\"x \\\" y\"); // c\nif a == 'b' { log(12.5); }";
        let job = highlight(text, &egui::FontId::monospace(12.0), true);
        assert_eq!(job.text, text);
    }
}
