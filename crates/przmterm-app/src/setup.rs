//! The setup assistant: a few steps that open by themselves the first
//! time PrzmTerm starts with no settings (a new install, a new portable
//! copy), and from *Help › Setup Assistant* at any time. Each step is
//! optional and what it sets is in Settings too: the look, where the
//! settings live, copying and pasting with the mouse, session logs, the
//! sessions of other terminals and the password vault. The terminal's
//! colours and cursor, on the first step, are the session defaults.
//!
//! What a step sets is applied when it is left with *Next* (the look at
//! once, to be seen); *Skip setup* leaves the rest as it is.

use eframe::egui;
use przmterm_session::CursorShape;
use przmterm_session::preferences::{Look, PasteButton, Preferences};

use crate::icons::Icon;
use crate::othersfind::{OthersResult, OthersWindow};
use crate::widgets::{segmented_control, toggle_switch};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Look,
    Folder,
    Mouse,
    Logging,
    Import,
    Vault,
    Done,
}

impl Step {
    const ALL: [Step; 7] = [
        Step::Look,
        Step::Folder,
        Step::Mouse,
        Step::Logging,
        Step::Import,
        Step::Vault,
        Step::Done,
    ];

    fn title(self) -> &'static str {
        match self {
            Step::Look => "Welcome to PrzmTerm",
            Step::Folder => "Where your settings live",
            Step::Mouse => "Copy and paste",
            Step::Logging => "Session logs",
            Step::Import => "Bring your sessions",
            Step::Vault => "Password vault",
            Step::Done => "All set",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Step::Look => {
                "A few choices to make it yours. Each one can be changed later in \
                 Settings, and any step can be skipped."
            }
            Step::Folder => {
                "Sessions, defaults, buttons, scripts and the password vault are kept \
                 in one folder. A synced folder (iCloud Drive, OneDrive, Dropbox) shares \
                 them between your computers."
            }
            Step::Mouse => "What the mouse does with text in the terminal.",
            Step::Logging => {
                "What the sessions show can be kept in files, one per connection, named \
                 after the session and the time."
            }
            Step::Import => {
                "Sessions of other terminals on this computer, ready to come along with \
                 their folders. Nothing changes in those programs."
            }
            Step::Vault => {
                "Passwords are never written in the settings files. The vault keeps them \
                 encrypted under one master password, and sessions take theirs from it."
            }
            Step::Done => "PrzmTerm is ready. A few things worth knowing:",
        }
    }
}

/// What the assistant asks the app to do.
#[derive(Debug, PartialEq)]
pub enum SetupResult {
    Open,
    /// Show and keep this look.
    Look(Look),
    /// Keep these mouse choices.
    Mouse {
        copy_on_select: bool,
        paste: Option<PasteButton>,
    },
    /// Keep these log choices in the session defaults.
    Logging(LogChoice),
    /// Keep these terminal colours and cursor in the session defaults.
    Terminal(TermChoice),
    /// Open the Settings folder window.
    ChooseFolder,
    /// Import the other terminal's sessions in this row.
    Import(usize),
    /// Open the Import window, to import from a file.
    ImportFile,
    /// Open the password vault, to make one.
    CreateVault,
    /// Done or skipped: close the assistant.
    Close,
}

/// What is kept of the sessions (logs, history), for the session defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogChoice {
    pub enabled: bool,
    /// `None`: the default folder, `<settings>/logs`.
    pub dir: Option<String>,
    pub timestamp: bool,
    /// Lines of history each session keeps.
    pub scrollback: usize,
}

/// Width of the history field: a number of up to six digits.
const HISTORY_WIDTH: f32 = 96.0;

/// The lines of history typed in the assistant: empty (or not a number) is
/// the default; more than the most is the most.
fn history(text: &str) -> usize {
    text.trim()
        .parse::<usize>()
        .ok()
        .unwrap_or(przmterm_session::DEFAULT_SCROLLBACK)
        .min(przmterm_session::MAX_SCROLLBACK)
}

/// The terminal's colours and cursor, for the session defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermChoice {
    pub background: [u8; 3],
    pub foreground: [u8; 3],
    pub cursor: CursorShape,
    pub cursor_color: [u8; 3],
    pub cursor_blink: bool,
}

/// What the assistant shows of the app.
pub struct Context<'a> {
    /// The settings folder in use.
    pub folder: Option<&'a std::path::Path>,
    /// Why the folder cannot be changed here (a portable copy,
    /// `$PRZMTERM_HOME`), if it cannot.
    pub folder_fixed: Option<&'static str>,
    /// The other terminals' sessions found (or being looked for).
    pub others: Option<&'a mut OthersWindow>,
    pub vault_made: bool,
}

/// The height of a step's title and words, and of its content: every step
/// is as tall, so the window keeps its size from one to the next.
const HEAD_HEIGHT: f32 = 66.0;
const BODY_HEIGHT: f32 = 400.0;
const WIDTH: f32 = 580.0;

// The layout's measures, in one place to tune them.
/// Inside a card, around its options.
const CARD_PADDING: i8 = 18;
/// The height of an option with a line about it, and of one without.
const ROW_HEIGHT: f32 = 54.0;
const ROW_HEIGHT_SINGLE: f32 = 44.0;
/// Between an option and the line under it, above and below.
const DIVIDER_GAP: f32 = 6.0;
/// How strong a line between options is (0 to 1).
const DIVIDER_ALPHA: f32 = 0.85;
/// The least room between an option's words and its control.
const LABEL_GAP: f32 = 24.0;
/// Between two controls of one option, and a swatch and its name.
const CONTROL_GAP: f32 = 20.0;
const SWATCH_LABEL_GAP: f32 = 8.0;
/// Between a group's name and its card, and after the card.
const GROUP_TITLE_GAP: f32 = 6.0;
const GROUP_GAP: f32 = 16.0;
/// The terminal preview: room above it, inside it, and its height.
const PREVIEW_GAP: f32 = 16.0;
const PREVIEW_PADDING: f32 = 14.0;
const PREVIEW_HEIGHT: f32 = 48.0;
/// Between the content and the footer's line, and the line and buttons.
const FOOTER_GAP: f32 = 12.0;
/// Between an option's icon and its name.
const ICON_GAP: f32 = 12.0;
/// Between a card and the words under it.
const NOTE_GAP: f32 = 2.0;

pub struct SetupWizard {
    step: usize,
    look: Look,
    copy_on_select: bool,
    paste: Option<PasteButton>,
    log: LogChoice,
    /// What the log folder field holds.
    log_dir: String,
    /// The history field as typed: empty is the default.
    scrollback: String,
    term: TermChoice,
}

impl SetupWizard {
    /// Starts at the first step, with what is set now.
    pub fn new(prefs: &Preferences, log: LogChoice, term: TermChoice) -> Self {
        Self {
            step: 0,
            look: prefs.look,
            copy_on_select: prefs.mouse.copy_on_select,
            paste: prefs.mouse.paste.then_some(prefs.mouse.paste_button),
            log_dir: log.dir.clone().unwrap_or_default(),
            scrollback: if log.scrollback == przmterm_session::DEFAULT_SCROLLBACK {
                String::new()
            } else {
                log.scrollback.to_string()
            },
            log,
            term,
        }
    }

    fn current(&self) -> Step {
        Step::ALL[self.step.min(Step::ALL.len() - 1)]
    }

    /// What leaving the current step with *Next* keeps.
    fn leaving(&self) -> SetupResult {
        match self.current() {
            Step::Look => SetupResult::Terminal(self.term),
            Step::Mouse => SetupResult::Mouse {
                copy_on_select: self.copy_on_select,
                paste: self.paste,
            },
            Step::Logging => {
                let dir = self.log_dir.trim();
                SetupResult::Logging(LogChoice {
                    dir: (!dir.is_empty()).then(|| dir.to_string()),
                    scrollback: history(&self.scrollback),
                    ..self.log.clone()
                })
            }
            _ => SetupResult::Open,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: Context) -> SetupResult {
        let mut result = SetupResult::Open;
        let mut open = !crate::theme::escape_closes(ctx);
        let step = self.current();
        let last = self.step + 1 == Step::ALL.len();
        let mut app = app;
        egui::Window::new(crate::theme::window_title(ctx, "Setup Assistant"))
            .id(egui::Id::unique("setup-assistant"))
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_width(crate::theme::dialog_width(ui, WIDTH));
                ui.add_space(6.0);
                self.progress(ui);
                ui.add_space(14.0);
                self.heading(ui, step);
                ui.add_space(14.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), BODY_HEIGHT),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_height(BODY_HEIGHT);
                        ui.set_max_height(BODY_HEIGHT);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                        // What does not fit (many programs found, larger
                        // text) scrolls, with a bar that shows it.
                        ui.spacing_mut().scroll = crate::theme::visible_scroll();
                        egui::ScrollArea::vertical()
                            .id_salt(("setup-step", self.step))
                            .max_height(BODY_HEIGHT)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let picked = match step {
                                    Step::Look => self.look_step(ui),
                                    Step::Folder => folder_step(ui, &app),
                                    Step::Mouse => self.mouse_step(ui),
                                    Step::Logging => self.logging_step(ui, &app),
                                    Step::Import => import_step(ui, &mut app),
                                    Step::Vault => vault_step(ui, &app),
                                    Step::Done => done_step(ui),
                                };
                                if picked != SetupResult::Open {
                                    result = picked;
                                }
                            });
                    },
                );
                ui.add_space(FOOTER_GAP);
                divider_line(ui);
                ui.add_space(FOOTER_GAP);
                ui.horizontal(|ui| {
                    if !last && ui.link("Skip setup").clicked() {
                        result = SetupResult::Close;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let next = if last { "Finish" } else { "Next" };
                        if crate::widgets::primary_button(ui, next).clicked() {
                            if last {
                                result = SetupResult::Close;
                            } else {
                                let keep = self.leaving();
                                if keep != SetupResult::Open {
                                    result = keep;
                                }
                                self.step += 1;
                            }
                        }
                        if self.step > 0 && crate::widgets::secondary_button(ui, "Back").clicked() {
                            self.step -= 1;
                        }
                    });
                });
            });
        if !open {
            result = SetupResult::Close;
        }
        result
    }

    /// Where the steps are: a bar across the window, a part per step, the
    /// done ones and the current one lit; "Step n of 7" centred under it.
    fn progress(&self, ui: &mut egui::Ui) {
        let pal = crate::theme::p();
        let steps = Step::ALL.len();
        let gap = 4.0;
        let width = ui.available_width();
        let part = (width - gap * (steps - 1) as f32) / steps as f32;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 4.0), egui::Sense::hover());
        for i in 0..steps {
            let left = rect.left() + i as f32 * (part + gap);
            let bar =
                egui::Rect::from_min_size(egui::pos2(left, rect.top()), egui::vec2(part, 4.0));
            let color = if i <= self.step {
                pal.primary
            } else {
                pal.border_strong
            };
            ui.painter()
                .rect_filled(bar, egui::CornerRadius::same(2), color);
        }
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(format!("Step {} of {steps}", self.step + 1))
                    .small()
                    .color(pal.text_secondary),
            );
        });
    }

    fn heading(&self, ui: &mut egui::Ui, step: Step) {
        let pal = crate::theme::p();
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), HEAD_HEIGHT),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(HEAD_HEIGHT);
                Self::heading_text(ui, step, pal);
            },
        );
    }

    fn heading_text(ui: &mut egui::Ui, step: Step, pal: &crate::theme::Palette) {
        ui.label(
            egui::RichText::new(step.title())
                .font(crate::theme::title_font())
                .color(pal.text_primary),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new(step.about()).color(pal.text_secondary));
    }

    fn look_step(&mut self, ui: &mut egui::Ui) -> SetupResult {
        let before = self.look;
        let look = &mut self.look;
        let term = &mut self.term;
        group(ui, "Appearance", |ui| {
            option_row(ui, "Theme", "System follows the computer's mode", |ui| {
                segmented_control(ui, look, &Look::ALL.map(|l| (l, l.label())))
            });
            divider(ui);
            option_row(
                ui,
                "Terminal colors",
                "Unless a session sets its own",
                |ui| {
                    ui.spacing_mut().item_spacing.x = SWATCH_LABEL_GAP;
                    crate::colorpick::button(ui, &mut term.background);
                    ui.label("Background");
                    ui.add_space(CONTROL_GAP);
                    crate::colorpick::button(ui, &mut term.foreground);
                    ui.label("Text");
                },
            );
            divider(ui);
            option_row(ui, "Cursor", "", |ui| {
                segmented_control(
                    ui,
                    &mut term.cursor,
                    &[
                        (CursorShape::Block, "Block"),
                        (CursorShape::Underline, "Underline"),
                        (CursorShape::Bar, "Bar"),
                    ],
                )
            });
            divider(ui);
            option_row(ui, "Cursor color", "", |ui| {
                crate::colorpick::button(ui, &mut term.cursor_color);
                ui.add_space(CONTROL_GAP);
                toggle_switch(ui, &mut term.cursor_blink, "Blinking");
            });
            ui.add_space(PREVIEW_GAP);
            preview(ui, term);
        });
        if self.look != before {
            SetupResult::Look(self.look)
        } else {
            SetupResult::Open
        }
    }

    fn mouse_step(&mut self, ui: &mut egui::Ui) -> SetupResult {
        group(ui, "Mouse", |ui| {
            option_row(
                ui,
                "Copy on select",
                "What you select is copied at once, without a key",
                |ui| toggle_switch(ui, &mut self.copy_on_select, ""),
            );
            divider(ui);
            option_row(
                ui,
                "Paste with",
                if self.paste == Some(PasteButton::Right) {
                    "A right click pastes: the terminal then has no right-click menu"
                } else {
                    "A mouse button that pastes what was copied"
                },
                |ui| {
                    segmented_control(
                        ui,
                        &mut self.paste,
                        &[
                            (None, "Off"),
                            (Some(PasteButton::Middle), "Middle"),
                            (Some(PasteButton::Right), "Right"),
                        ],
                    )
                },
            );
        });
        SetupResult::Open
    }

    fn logging_step(&mut self, ui: &mut egui::Ui, app: &Context) -> SetupResult {
        group(ui, "Logs", |ui| {
            option_row(
                ui,
                "Log every session",
                "A session can still turn it off or on in its own settings",
                |ui| toggle_switch(ui, &mut self.log.enabled, ""),
            );
            ui.add_enabled_ui(self.log.enabled, |ui| {
                divider(ui);
                let default = app
                    .folder
                    .map(|d| d.join(przmterm_session::LOGS_DIR).display().to_string())
                    .unwrap_or_default();
                wide_row(ui, "Folder", "Where the log files go", |ui| {
                    let width = ui.available_width();
                    crate::widgets::path_field_labelled(
                        ui,
                        &mut self.log_dir,
                        &default,
                        width,
                        None,
                        "Browse",
                        || {
                            rfd::FileDialog::new()
                                .set_title("Folder for the session logs")
                                .pick_folder()
                                .map(|dir| dir.display().to_string())
                        },
                    );
                });
                divider(ui);
                option_row(
                    ui,
                    "Time on each line",
                    "Each line starts with the time it arrived",
                    |ui| toggle_switch(ui, &mut self.log.timestamp, ""),
                );
            });
        });
        ui.add_space(GROUP_GAP);
        group(ui, "History", |ui| {
            let most = przmterm_session::MAX_SCROLLBACK;
            option_row(
                ui,
                "Lines kept",
                &format!("What each session keeps to scroll back to, up to {most}"),
                |ui| {
                    let field = crate::widgets::Field::new(&mut self.scrollback)
                        .hint(&przmterm_session::DEFAULT_SCROLLBACK.to_string())
                        .mono()
                        .width(HISTORY_WIDTH)
                        .show(ui);
                    // More than the most becomes the most, once the field
                    // is left.
                    if !field.has_focus()
                        && self
                            .scrollback
                            .trim()
                            .parse::<usize>()
                            .is_ok_and(|n| n > most)
                    {
                        self.scrollback = most.to_string();
                    }
                },
            );
        });
        SetupResult::Open
    }
}

/// An option across the card: its name (and a line about it, smaller and
/// grey) on the left, its control against the card's right edge, the two
/// centred on each other in a row of at least [`ROW_HEIGHT`] (or
/// [`ROW_HEIGHT_SINGLE`]). The sizes of the last frame, kept in memory,
/// place the control at the right and in the middle; the row settles in
/// the first frames.
fn option_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    about: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    option_row_with(ui, None, label, about, add)
}

/// [`option_row`] with an icon before the name; the control may be
/// nothing, and the words then take the whole width.
fn option_row_with<R>(
    ui: &mut egui::Ui,
    icon: Option<(Icon, egui::Color32)>,
    label: &str,
    about: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let pal = crate::theme::p();
    let id = ui.scope_id().with(("setup-option", label));
    let interact = ui.spacing().interact_size.y;
    // Words' height, control's height and width, as last drawn (the width
    // below 0 before the first time).
    let (left_h, right_h, right_w) = ui
        .data(|d| d.get_temp::<(f32, f32, f32)>(id))
        .unwrap_or((interact, interact, -1.0));
    let width = ui.available_width();
    let least = if about.is_empty() {
        ROW_HEIGHT_SINGLE
    } else {
        ROW_HEIGHT
    };
    let row_h = left_h.max(right_h).max(least);
    let top = ui.cursor().min;
    // The words take what the control leaves (half, before the control's
    // width is known: nothing may stick out of the window even once, as a
    // window does not shrink back).
    let right_w = right_w.min(width - 140.0 - LABEL_GAP);
    let left_w = if right_w > 0.0 {
        width - right_w - LABEL_GAP
    } else if right_w == 0.0 {
        width
    } else {
        width / 2.0 - LABEL_GAP
    };
    let left_rect = egui::Rect::from_min_size(
        egui::pos2(top.x, top.y + (row_h - left_h) / 2.0),
        egui::vec2(left_w, left_h.max(1.0)),
    );
    let left = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_width(left_w);
                let words = |ui: &mut egui::Ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(
                        egui::RichText::new(label)
                            .font(egui::FontId::new(
                                crate::theme::TEXT_BODY,
                                crate::theme::medium(),
                            ))
                            .color(pal.text_primary),
                    );
                    if !about.is_empty() {
                        ui.label(
                            egui::RichText::new(about)
                                .font(crate::theme::caption_font())
                                .color(pal.text_secondary),
                        );
                    }
                };
                match icon {
                    Some((icon, color)) => {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = ICON_GAP;
                            crate::icons::label(ui, icon, color);
                            ui.vertical(words);
                        });
                    }
                    None => words(ui),
                }
            },
        )
        .response
        .rect;
    // The control: left to right inside, against the right edge.
    let right_left = if right_w >= 0.0 {
        top.x + width - right_w
    } else {
        top.x + left_w + LABEL_GAP
    };
    // Only as tall as the control, in the row's middle: a centred layout
    // fills the height it is given, which would be measured as the
    // control's and keep the row as tall as it ever was.
    let right_rect = egui::Rect::from_min_max(
        egui::pos2(right_left, top.y + (row_h - right_h) / 2.0),
        egui::pos2(top.x + width, top.y + (row_h + right_h) / 2.0),
    );
    let right = ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            // A control's words keep to one line.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            add(ui)
        },
    );
    let drawn = right.response.rect;
    let sizes = (left.height(), drawn.height(), drawn.width());
    let moved = (sizes.0 - left_h).abs() > 0.5
        || (sizes.1 - right_h).abs() > 0.5
        || (sizes.2 - right_w).abs() > 0.5;
    if moved {
        ui.data_mut(|d| d.insert_temp(id, sizes));
        ui.ctx().request_repaint();
    }
    let height = sizes.0.max(sizes.1).max(least);
    ui.allocate_rect(
        egui::Rect::from_min_size(top, egui::vec2(width, height)),
        egui::Sense::hover(),
    );
    right.inner
}

/// An option whose control takes the card's width (a path): its name and
/// line above, the control under them, with the room above and below of
/// an [`option_row`].
fn wide_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    about: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let pal = crate::theme::p();
    let pad = (ROW_HEIGHT_SINGLE - ui.spacing().interact_size.y) / 2.0;
    ui.add_space(pad);
    ui.label(
        egui::RichText::new(label)
            .font(egui::FontId::new(
                crate::theme::TEXT_BODY,
                crate::theme::medium(),
            ))
            .color(pal.text_primary),
    );
    if !about.is_empty() {
        ui.add_space(3.0);
        ui.label(
            egui::RichText::new(about)
                .font(crate::theme::caption_font())
                .color(pal.text_secondary),
        );
    }
    ui.add_space(8.0);
    let inner = add(ui);
    ui.add_space(pad);
    inner
}

/// A group of options: its name in small capitals, then a card holding
/// them (with [`divider`]s between), and room after it.
fn group(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let pal = crate::theme::p();
    ui.label(
        egui::RichText::new(title.to_uppercase())
            .small()
            .strong()
            .color(pal.text_secondary),
    );
    ui.add_space(GROUP_TITLE_GAP);
    egui::Frame::new()
        .fill(crate::importui::mix(pal.bg_surface, pal.bg_input, 0.55))
        .stroke(egui::Stroke::new(1.0, pal.border_subtle))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(CARD_PADDING, CARD_PADDING - 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui);
        });
    // No room after it: what follows (a group, a note) makes its own, so
    // the last of a page does not make it scroll for nothing.
}

/// The line between two options in a card, with room above and below.
fn divider(ui: &mut egui::Ui) {
    ui.add_space(DIVIDER_GAP);
    divider_line(ui);
    ui.add_space(DIVIDER_GAP);
}

/// A thin, soft line across.
fn divider_line(ui: &mut egui::Ui) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        egui::Stroke::new(
            1.0,
            crate::theme::p()
                .border_subtle
                .gamma_multiply(DIVIDER_ALPHA),
        ),
    );
    ui.add_space(1.0);
}

/// The terminal as the choices make it: a prompt in its colours, and the
/// cursor after it in its shape and colour.
fn preview(ui: &mut egui::Ui, term: &TermChoice) {
    let pal = crate::theme::p();
    ui.label(
        egui::RichText::new("Preview")
            .font(crate::theme::caption_font())
            .color(pal.text_secondary),
    );
    ui.add_space(6.0);
    let font = egui::FontId::monospace(crate::theme::TEXT_BODY);
    let prompt = "user@host:~$ ";
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), PREVIEW_HEIGHT),
        egui::Sense::hover(),
    );
    let cell = ui.fonts_mut(|f| f.glyph_width(&font, 'M'));
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(8),
        crate::view::rgb(term.background),
        egui::Stroke::new(1.0, pal.border_strong),
        egui::StrokeKind::Inside,
    );
    let text = painter.text(
        egui::pos2(rect.left() + PREVIEW_PADDING, rect.center().y),
        egui::Align2::LEFT_CENTER,
        prompt,
        font.clone(),
        crate::view::rgb(term.foreground),
    );
    let height = text.height();
    let cursor = match term.cursor {
        CursorShape::Block => egui::Rect::from_min_size(
            egui::pos2(text.right(), text.top()),
            egui::vec2(cell, height),
        ),
        CursorShape::Underline => egui::Rect::from_min_size(
            egui::pos2(text.right(), text.bottom() - 2.0),
            egui::vec2(cell, 2.0),
        ),
        CursorShape::Bar => egui::Rect::from_min_size(
            egui::pos2(text.right(), text.top()),
            egui::vec2(2.0, height),
        ),
    };
    // Blinking as the terminal's: on for 530 ms, off for 530 ms.
    let shown = if term.cursor_blink {
        let ms = (ui.input(|i| i.time) * 1000.0) as u64;
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(530 - ms % 530));
        (ms / 530).is_multiple_of(2)
    } else {
        true
    };
    if shown {
        painter.rect_filled(cursor, 0.0, crate::view::rgb(term.cursor_color));
    }
}

fn folder_step(ui: &mut egui::Ui, app: &Context) -> SetupResult {
    let pal = crate::theme::p();
    let mut result = SetupResult::Open;
    let place = app
        .folder
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    group(ui, "Settings folder", |ui| {
        option_row_with(
            ui,
            Some((Icon::Folder, pal.folder)),
            "In use",
            &place,
            |ui| {
                if app.folder_fixed.is_none()
                    && crate::widgets::secondary_button(ui, "Change").clicked()
                {
                    result = SetupResult::ChooseFolder;
                }
            },
        );
    });
    note(
        ui,
        app.folder_fixed.unwrap_or(
            "Choose another folder now, before sessions come in, or keep this one: \
             it can be changed later in Settings › General.",
        ),
    );
    result
}

fn import_step(ui: &mut egui::Ui, app: &mut Context) -> SetupResult {
    let pal = crate::theme::p();
    let mut result = SetupResult::Open;
    match app.others.as_deref_mut() {
        Some(others) if others.searching() || !others.found.is_empty() => {
            let mut asked = OthersResult::Open;
            others.body(ui, &mut asked);
            if let OthersResult::Import(row) = asked {
                result = SetupResult::Import(row);
            }
            ui.add_space(8.0);
            if ui.link("Import from a file").clicked() {
                result = SetupResult::ImportFile;
            }
        }
        _ => {
            group(ui, "Other terminals", |ui| {
                option_row_with(
                    ui,
                    Some((Icon::Search, pal.text_secondary)),
                    "Nothing found",
                    "No sessions of other terminals are on this computer. An export or \
                     a backup can be imported from a file.",
                    |ui| {
                        if crate::widgets::secondary_button(ui, "Import from a File").clicked() {
                            result = SetupResult::ImportFile;
                        }
                    },
                );
            });
        }
    }
    result
}

fn vault_step(ui: &mut egui::Ui, app: &Context) -> SetupResult {
    let pal = crate::theme::p();
    let mut result = SetupResult::Open;
    group(ui, "Vault", |ui| {
        if app.vault_made {
            option_row_with(
                ui,
                Some((Icon::Check, pal.success)),
                "The vault is ready",
                "Sessions can keep their passwords in it",
                |_| {},
            );
        } else {
            option_row_with(
                ui,
                Some((Icon::Lock, pal.text_secondary)),
                "No vault yet",
                "It can also be made later, from Tools",
                |ui| {
                    if crate::widgets::primary_button(ui, "Create the Vault").clicked() {
                        result = SetupResult::CreateVault;
                    }
                },
            );
        }
    });
    note(
        ui,
        "Keep the master password somewhere safe: without it, what the vault holds \
         cannot be read, not even by PrzmTerm.",
    );
    result
}

fn done_step(ui: &mut egui::Ui) -> SetupResult {
    let pal = crate::theme::p();
    let tips = [
        (
            Icon::QuickConnect,
            "Quick Connect",
            "At the top: type user@host:port (or telnet://, serial://) and press Enter.",
        ),
        (
            Icon::Session,
            "Sessions",
            "The list on the left: folders pass their settings to the sessions in them.",
        ),
        (
            Icon::Gear,
            "Settings",
            "Everything set here, and the defaults of every session.",
        ),
        (
            Icon::Help,
            "This assistant",
            "Opens again from Help › Setup Assistant.",
        ),
    ];
    group(ui, "Good to know", |ui| {
        for (i, (icon, title, text)) in tips.into_iter().enumerate() {
            if i > 0 {
                divider(ui);
            }
            option_row_with(ui, Some((icon, pal.primary)), title, text, |_| {});
        }
    });
    SetupResult::Open
}

/// Words under a card, in the secondary colour.
fn note(ui: &mut egui::Ui, text: &str) {
    ui.add_space(GROUP_GAP);
    ui.add_space(NOTE_GAP);
    ui.label(egui::RichText::new(text).color(crate::theme::p().text_secondary));
}

#[cfg(test)]
mod tests {
    use super::*;
    use przmterm_session::others::{Found, Location, Program};

    /// Every step drawn, to look at
    /// (`cargo test -p przmterm-app snapshot -- --ignored`).
    #[test]
    fn the_history_typed_is_the_default_when_empty_and_never_above_the_most() {
        assert_eq!(history(""), przmterm_session::DEFAULT_SCROLLBACK);
        assert_eq!(history("lots"), przmterm_session::DEFAULT_SCROLLBACK);
        assert_eq!(history(" 50000 "), 50_000);
        assert_eq!(history("999999999"), przmterm_session::MAX_SCROLLBACK);
    }

    #[test]
    #[ignore]
    fn snapshot_setup() {
        let prefs = Preferences::default();
        let log = LogChoice {
            enabled: true,
            dir: None,
            timestamp: false,
            scrollback: przmterm_session::DEFAULT_SCROLLBACK,
        };
        let term = TermChoice {
            background: przmterm_session::DEFAULT_BACKGROUND,
            foreground: przmterm_session::DEFAULT_FOREGROUND,
            cursor: CursorShape::Block,
            cursor_color: [110, 200, 255],
            cursor_blink: false,
        };
        let folder =
            std::path::PathBuf::from("/Users/someone/Library/Application Support/PrzmTerm");
        let found = [
            (Program::SecureCrt, 58),
            (Program::Xshell, 143),
            (Program::PuTTY, 12),
            (Program::MobaXterm, 31),
            (Program::Zoc, 357),
        ]
        .into_iter()
        .map(|(program, sessions)| Found {
            program,
            version: None,
            location: Location::Path(
                "/Users/someone/Library/Application Support/VanDyke/SecureCRT/Config".into(),
            ),
            sessions,
        })
        .collect();
        let mut others = OthersWindow::with_found(found);
        for step in 0..Step::ALL.len() {
            let mut wizard = SetupWizard::new(&prefs, log.clone(), term);
            wizard.step = step;
            let name = format!("setup-{}", step + 1);
            let path = crate::snapshot::snapshot(&name, egui::vec2(900.0, 780.0), |ctx| {
                wizard.show(
                    ctx,
                    Context {
                        folder: Some(&folder),
                        folder_fixed: None,
                        others: Some(&mut others),
                        vault_made: false,
                    },
                );
            });
            eprintln!("{}", path.display());
        }
        // Nothing found, and a vault already made.
        for (name, step, vault_made) in [("setup-5-empty", 4, false), ("setup-6-ready", 5, true)] {
            let mut wizard = SetupWizard::new(&prefs, log.clone(), term);
            wizard.step = step;
            crate::snapshot::snapshot(name, egui::vec2(900.0, 780.0), |ctx| {
                wizard.show(
                    ctx,
                    Context {
                        folder: Some(&folder),
                        folder_fixed: None,
                        others: None,
                        vault_made,
                    },
                );
            });
        }
    }
}
