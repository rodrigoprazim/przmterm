//! The window that offers to import the sessions of other terminals found
//! on this computer (PuTTY, SecureCRT, Xshell, MobaXterm, ZOC). It opens by
//! itself once, at PrzmTerm's first start, when there is something to
//! offer, and from the Import window (*Find on This Computer…*) at any
//! time. It also lists what one program's sessions a folder chosen in the
//! Import window holds (a backup, a synced copy), with *Back* to it.

use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui;
use przmterm_session::others::{Found, Program};

use crate::theme::FitScreen as _;

/// What the window asks for.
pub enum OthersResult {
    Open,
    Close,
    /// Import the sessions found in this row.
    Import(usize),
    /// Back to the Import window it was opened from.
    Back,
}

pub struct OthersWindow {
    /// The search, while it runs.
    search: Option<mpsc::Receiver<Vec<Found>>>,
    pub found: Vec<Found>,
    /// Rows already imported while the window is open.
    pub imported: Vec<bool>,
    /// Why the last import could not start.
    pub error: Option<String>,
    /// Opened by itself at the first start: shown only if something is found.
    pub automatic: bool,
    /// Looking in a folder chosen in the Import window, for one program.
    pub folder: Option<(Program, PathBuf)>,
    /// The Import window it was opened from, for *Back*.
    pub back_to: Option<crate::importstart::ImportStart>,
    /// Shown inside the setup assistant: its own window never opens.
    pub embedded: bool,
}

impl OthersWindow {
    /// Starts looking, in the background (other programs' folders can be
    /// on slow or network drives).
    pub fn search(ctx: &egui::Context, automatic: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("find-other-terminals".into())
            .spawn(move || {
                let found = przmterm_session::others::detect();
                let _ = tx.send(found);
                ctx.request_repaint();
            });
        Self {
            search: Some(rx),
            found: Vec::new(),
            imported: Vec::new(),
            error: None,
            automatic,
            folder: None,
            back_to: None,
            embedded: false,
        }
    }

    /// Starts looking for `program`'s sessions in `dir` and the folders
    /// under it, in the background (it can be a network or synced drive).
    pub fn search_in(
        ctx: &egui::Context,
        program: Program,
        dir: PathBuf,
        back_to: crate::importstart::ImportStart,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let look = dir.clone();
        let _ = std::thread::Builder::new()
            .name("find-in-folder".into())
            .spawn(move || {
                let found = przmterm_session::others::find_in(program, &look);
                let _ = tx.send(found);
                ctx.request_repaint();
            });
        Self {
            search: Some(rx),
            found: Vec::new(),
            imported: Vec::new(),
            error: None,
            automatic: false,
            folder: Some((program, dir)),
            back_to: Some(back_to),
            embedded: false,
        }
    }

    /// The search's result, once: `Some` when it has just finished.
    pub fn poll(&mut self) -> Option<&[Found]> {
        let found = self.search.as_ref()?.try_recv().ok()?;
        self.search = None;
        tracing::info!(
            "{}: {}",
            match &self.folder {
                Some((program, _)) => format!("{} in a folder", program.name()),
                None => "other terminals".to_string(),
            },
            if found.is_empty() {
                "none found".to_string()
            } else {
                found
                    .iter()
                    .map(|f| format!("{} ({})", f.title(), f.sessions))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        );
        self.imported = vec![false; found.len()];
        self.found = found;
        Some(&self.found)
    }

    /// A window listing `found`, as if a search had found them.
    #[cfg(test)]
    pub fn with_found(found: Vec<Found>) -> Self {
        Self {
            search: None,
            imported: vec![false; found.len()],
            found,
            error: None,
            automatic: false,
            folder: None,
            back_to: None,
            embedded: true,
        }
    }

    pub fn searching(&self) -> bool {
        self.search.is_some()
    }

    pub fn show(&mut self, ctx: &egui::Context) -> OthersResult {
        let mut result = OthersResult::Open;
        let mut open = true;
        let title = match &self.folder {
            Some((program, _)) => format!("{} Sessions in the Folder", program.name()),
            None => "Sessions in Other Terminals".to_string(),
        };
        egui::Window::new(crate::theme::window_title(ctx, &title))
            .id(crate::theme::reopen_id(
                ctx,
                egui::Id::unique("others-find"),
            ))
            .open(&mut open)
            // Fixed in the middle: it cannot be dragged.
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                let width = crate::theme::dialog_width(ui, 520.0);
                ui.set_width(width);
                self.body(ui, &mut result);
                ui.add_space(14.0);
                // In a row: a layout of its own would take the window's
                // whole height.
                ui.horizontal(|ui| {
                    if self.back_to.is_some()
                        && crate::widgets::secondary_button(ui, "Back").clicked()
                    {
                        result = OthersResult::Back;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::widgets::secondary_button(ui, "Close").clicked() {
                            result = OthersResult::Close;
                        }
                    });
                });
            });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            result = OthersResult::Close;
        }
        result
    }

    /// What was found, a card each; or what is being looked for, or that
    /// nothing was found.
    pub fn body(&mut self, ui: &mut egui::Ui, result: &mut OthersResult) {
        let pal = crate::theme::p();
        let place = self
            .folder
            .as_ref()
            .map(|(_, dir)| dir.display().to_string())
            .unwrap_or_default();
        if self.searching() {
            crate::importui::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let text = match &self.folder {
                        Some((program, _)) => {
                            format!("Looking for {}'s sessions in {place}", program.name())
                        }
                        None => {
                            format!("Looking for the sessions of {}", Program::all_names("and"))
                        }
                    };
                    ui.add(egui::Label::new(text).truncate());
                });
            });
            return;
        }
        if self.found.is_empty() {
            crate::importui::card(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::icons::label(ui, crate::icons::Icon::Search, pal.text_secondary);
                    ui.vertical(|ui| match &self.folder {
                        Some((program, _)) => {
                            ui.label(format!(
                                "No sessions of {} in this folder or the folders in it.",
                                program.name()
                            ));
                            ui.add(
                                egui::Label::new(egui::RichText::new(&place).weak().small())
                                    .truncate(),
                            )
                            .on_hover_text(&place);
                        }
                        None => {
                            ui.label(format!(
                                "No sessions of {} on this computer.",
                                Program::all_names("or")
                            ));
                            ui.weak(
                                "To import them from somewhere else, choose the program in Import.",
                            );
                        }
                    });
                });
            });
            return;
        }
        // In the setup assistant, its step says it already.
        if !self.embedded {
            ui.label(
                egui::RichText::new(if self.folder.is_some() {
                    "Found in the folder chosen and the folders in it. Nothing in them changes, \
                     and passwords stay behind."
                } else {
                    "These terminals have sessions on this computer. Nothing changes in them, \
                     and passwords stay behind."
                })
                .color(pal.text_secondary),
            );
            ui.add_space(10.0);
        }
        for (i, found) in self.found.iter().enumerate() {
            if i > 0 {
                ui.add_space(8.0);
            }
            crate::importui::card(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::importui::badge(ui, found.program.name(), 38.0);
                    ui.add_space(6.0);
                    // The button on the right, the rest takes what is left:
                    // the name never wraps, the place is cut short (whole on
                    // hover).
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.imported[i] {
                            ui.label(egui::RichText::new("Imported").color(pal.success).font(
                                egui::FontId::new(crate::theme::TEXT_BODY, crate::theme::medium()),
                            ));
                            crate::icons::label(ui, crate::icons::Icon::Check, pal.success);
                        } else if crate::widgets::primary_button(ui, "Import").clicked() {
                            *result = OthersResult::Import(i);
                        }
                        ui.add_space(10.0);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(found.title())
                                            .font(egui::FontId::new(
                                                crate::theme::TEXT_SECTION,
                                                crate::theme::semibold(),
                                            ))
                                            .color(pal.text_primary),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                );
                                crate::importui::pill(
                                    ui,
                                    &match found.sessions {
                                        1 => "1 session".to_string(),
                                        n => format!("{n} sessions"),
                                    },
                                    crate::importui::program_text_color(ui, found.program.name()),
                                );
                            });
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(found.place())
                                        .font(egui::FontId::monospace(crate::theme::TEXT_SMALL))
                                        .color(pal.text_disabled),
                                )
                                .truncate(),
                            )
                            .on_hover_text(found.place());
                        });
                    });
                });
            });
        }
        if let Some(error) = &self.error {
            ui.add_space(8.0);
            ui.colored_label(pal.danger_text, error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use przmterm_session::others::{Location, Program};

    /// The window's size on a screen of `width` × 800 points; `folder`:
    /// listing what a folder chosen in Import holds.
    fn size(width: f32, folder: bool) -> egui::Vec2 {
        let ctx = egui::Context::default();
        let mut window = OthersWindow {
            search: None,
            found: [
                (Program::PuTTY, None, 1),
                (Program::SecureCrt, None, 5),
                (Program::Xshell, Some("8"), 143),
                (Program::Xshell, Some("7"), 169),
                (Program::MobaXterm, None, 60),
                (Program::Zoc, None, 346),
            ]
            .into_iter()
            .map(|(program, version, sessions)| Found {
                program,
                version: version.map(str::to_string),
                location: Location::Path(
                    r"C:\Users\someone\Documents\NetSarang Computer\8\Xshell\Sessions".into(),
                ),
                sessions,
            })
            .collect(),
            imported: vec![false; 6],
            error: None,
            automatic: false,
            folder: folder.then(|| {
                (
                    Program::Xshell,
                    std::path::PathBuf::from(r"C:\Users\someone\OneDrive\Backup"),
                )
            }),
            back_to: folder
                .then(|| crate::importstart::ImportStart::new(crate::importstart::Source::Xshell)),
            embedded: false,
        };
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 800.0),
            )),
            ..Default::default()
        };
        for _ in 0..3 {
            let mut out = ctx.run_ui(input(), |ui| {
                window.show(ui.ctx());
            });
            out.textures_delta.clear();
        }
        ctx.memory(|m| m.area_rect(egui::Id::unique("others-find").with(("opened", 0_u64))))
            .expect("the window was shown")
            .size()
    }

    #[test]
    fn the_window_fits_its_rows() {
        for (width, folder) in [
            (1200.0, false),
            (420.0, false),
            (1200.0, true),
            (420.0, true),
        ] {
            let size = size(width, folder);
            // Six cards and the words above them.
            assert!(size.y < 620.0, "{width}: as tall as {size:?}");
            assert!(size.x > 300.0, "{width}: as narrow as {size:?}");
            assert!(size.x < 700.0, "{width}: as wide as {size:?}");
        }
    }
}

#[cfg(test)]
mod snapshots {
    use super::*;
    use przmterm_session::others::{Location, Program};

    #[test]
    #[ignore = "writes a picture to look at"]
    fn snapshot_others() {
        let mut window = OthersWindow {
            search: None,
            found: [
                (
                    Program::PuTTY,
                    None,
                    1,
                    r"Registry: HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions",
                ),
                (
                    Program::SecureCrt,
                    None,
                    5,
                    r"C:\Users\someone\AppData\Roaming\VanDyke\Config",
                ),
                (
                    Program::Xshell,
                    Some("8"),
                    143,
                    r"C:\Users\someone\Documents\NetSarang Computer\8\Xshell\Sessions",
                ),
                (
                    Program::MobaXterm,
                    None,
                    60,
                    r"C:\Users\someone\AppData\Roaming\MobaXterm\MobaXterm.ini",
                ),
                (
                    Program::Zoc,
                    None,
                    346,
                    r"C:\Users\someone\Documents\ZOC8 Files\Options\HostDirectory.zhd",
                ),
            ]
            .into_iter()
            .map(|(program, version, sessions, place)| Found {
                program,
                version: version.map(str::to_string),
                location: Location::Path(place.into()),
                sessions,
            })
            .collect(),
            imported: vec![false, true, false, false, false],
            error: None,
            automatic: false,
            folder: None,
            back_to: None,
            embedded: false,
        };
        let path = crate::snapshot::snapshot("others", egui::vec2(900.0, 620.0), |ctx| {
            window.show(ctx);
        });
        eprintln!("{}", path.display());
        let path = crate::snapshot::snapshot_in(
            "others-light",
            egui::vec2(900.0, 620.0),
            przmterm_session::preferences::Look::Light,
            |ctx| {
                window.show(ctx);
            },
        );
        eprintln!("{}", path.display());
        let mut empty = OthersWindow {
            search: None,
            found: Vec::new(),
            imported: Vec::new(),
            error: None,
            automatic: false,
            folder: Some((Program::Zoc, r"C:\Users\someone\OneDrive\Backup".into())),
            back_to: Some(crate::importstart::ImportStart::new(
                crate::importstart::Source::Zoc,
            )),
            embedded: false,
        };
        let path = crate::snapshot::snapshot("others-empty", egui::vec2(900.0, 400.0), |ctx| {
            empty.show(ctx);
        });
        eprintln!("{}", path.display());
    }
}
