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
use crate::widgets::{segmented_control, settings_row, toggle_switch};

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

/// The log choices, for the session defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogChoice {
    pub enabled: bool,
    /// `None`: the default folder, `<settings>/logs`.
    pub dir: Option<String>,
    pub timestamp: bool,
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
const BODY_HEIGHT: f32 = 340.0;
const WIDTH: f32 = 560.0;

pub struct SetupWizard {
    step: usize,
    look: Look,
    copy_on_select: bool,
    paste: Option<PasteButton>,
    log: LogChoice,
    /// What the log folder field holds.
    log_dir: String,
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
                    ..self.log.clone()
                })
            }
            _ => SetupResult::Open,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: Context) -> SetupResult {
        let mut result = SetupResult::Open;
        let mut open = true;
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
                ui.add_space(14.0);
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
            settings_row(ui, "Theme", "System follows the computer's mode", |ui| {
                segmented_control(ui, look, &Look::ALL.map(|l| (l, l.label())))
            });
            divider(ui);
            settings_row(
                ui,
                "Terminal colors",
                "Unless a session sets its own",
                |ui| {
                    ui.horizontal(|ui| {
                        crate::colorpick::button(ui, &mut term.background);
                        ui.label("Background");
                        ui.add_space(12.0);
                        crate::colorpick::button(ui, &mut term.foreground);
                        ui.label("Text");
                    });
                },
            );
            divider(ui);
            settings_row(ui, "Cursor", "", |ui| {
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
            settings_row(ui, "Cursor color", "", |ui| {
                ui.horizontal(|ui| {
                    crate::colorpick::button(ui, &mut term.cursor_color);
                    ui.add_space(12.0);
                    toggle_switch(ui, &mut term.cursor_blink, "Blinking");
                });
            });
            divider(ui);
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
            settings_row(
                ui,
                "Copy on select",
                "What you select is copied at once, without a key",
                |ui| toggle_switch(ui, &mut self.copy_on_select, ""),
            );
            divider(ui);
            settings_row(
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
            settings_row(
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
                crate::widgets::settings_row_wide(ui, "Folder", "", |ui| {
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
                settings_row(
                    ui,
                    "Time on each line",
                    "Each line starts with the time it arrived",
                    |ui| toggle_switch(ui, &mut self.log.timestamp, ""),
                );
            });
        });
        SetupResult::Open
    }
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
    ui.add_space(4.0);
    crate::importui::card(ui, add);
    ui.add_space(12.0);
}

/// A thin line across a card, between two options.
fn divider(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    let rect = ui.available_rect_before_wrap();
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        egui::Stroke::new(1.0, crate::theme::p().border_subtle),
    );
    ui.add_space(5.0);
}

/// The terminal as the choices make it: a prompt in its colours, and the
/// cursor after it in its shape and colour.
fn preview(ui: &mut egui::Ui, term: &TermChoice) {
    let pal = crate::theme::p();
    let font = egui::FontId::monospace(crate::theme::TEXT_BODY);
    let prompt = "user@host:~$ ";
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::hover());
    let cell = ui.fonts_mut(|f| f.glyph_width(&font, 'M'));
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(6),
        crate::view::rgb(term.background),
        egui::Stroke::new(1.0, pal.border_subtle),
        egui::StrokeKind::Inside,
    );
    let text = painter.text(
        egui::pos2(rect.left() + 12.0, rect.center().y),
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
    painter.rect_filled(cursor, 0.0, crate::view::rgb(term.cursor_color));
}

fn folder_step(ui: &mut egui::Ui, app: &Context) -> SetupResult {
    let pal = crate::theme::p();
    let mut result = SetupResult::Open;
    let place = app
        .folder
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    crate::importui::card(ui, |ui| {
        ui.horizontal(|ui| {
            crate::icons::label(ui, Icon::Folder, pal.folder);
            ui.add_space(4.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if app.folder_fixed.is_none()
                    && crate::widgets::secondary_button(ui, "Change").clicked()
                {
                    result = SetupResult::ChooseFolder;
                }
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.label(
                        egui::RichText::new("In use")
                            .small()
                            .color(pal.text_secondary),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&place)
                                .font(egui::FontId::monospace(crate::theme::TEXT_SMALL))
                                .color(pal.text_primary),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&place);
                });
            });
        });
    });
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(app.folder_fixed.unwrap_or(
            "Choose another folder now, before sessions come in, or keep this one: \
             it can be changed later in Settings › General.",
        ))
        .color(pal.text_secondary),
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
        }
        _ => {
            crate::importui::card(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::icons::label(ui, Icon::Search, pal.text_secondary);
                    ui.label(
                        "No sessions of other terminals were found on this computer. \
                         An export or a backup can be imported from a file.",
                    );
                });
            });
        }
    }
    ui.add_space(8.0);
    if ui.link("Import from a file").clicked() {
        result = SetupResult::ImportFile;
    }
    result
}

fn vault_step(ui: &mut egui::Ui, app: &Context) -> SetupResult {
    let pal = crate::theme::p();
    let mut result = SetupResult::Open;
    crate::importui::card(ui, |ui| {
        ui.horizontal(|ui| {
            if app.vault_made {
                crate::icons::label(ui, Icon::Check, pal.success);
                ui.label("The vault is ready. Sessions can keep their passwords in it.");
            } else {
                crate::icons::label(ui, Icon::Lock, pal.text_secondary);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::widgets::primary_button(ui, "Create the Vault").clicked() {
                        result = SetupResult::CreateVault;
                    }
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.label("No vault yet.");
                        ui.label(
                            egui::RichText::new("It can also be made later, from Tools.")
                                .small()
                                .color(pal.text_secondary),
                        );
                    });
                });
            }
        });
    });
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(
            "Keep the master password somewhere safe: without it, what the vault holds \
             cannot be read, not even by PrzmTerm.",
        )
        .color(pal.text_secondary),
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
    for (i, (icon, title, text)) in tips.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(6.0);
        }
        crate::importui::card(ui, |ui| {
            ui.horizontal(|ui| {
                crate::icons::label(ui, icon, pal.primary);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .font(egui::FontId::new(
                                crate::theme::TEXT_BODY,
                                crate::theme::semibold(),
                            ))
                            .color(pal.text_primary),
                    );
                    ui.label(egui::RichText::new(text).small().color(pal.text_secondary));
                });
            });
        });
    }
    SetupResult::Open
}

#[cfg(test)]
mod tests {
    use super::*;
    use przmterm_session::others::{Found, Location, Program};

    /// Every step drawn, to look at
    /// (`cargo test -p przmterm-app snapshot -- --ignored`).
    #[test]
    #[ignore]
    fn snapshot_setup() {
        let prefs = Preferences::default();
        let log = LogChoice {
            enabled: true,
            dir: None,
            timestamp: false,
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
            let path = crate::snapshot::snapshot(&name, egui::vec2(900.0, 640.0), |ctx| {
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
    }
}
