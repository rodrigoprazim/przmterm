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
                let width = crate::theme::dialog_width(ui, 500.0);
                ui.set_width(width);
                let place = self
                    .folder
                    .as_ref()
                    .map(|(_, dir)| dir.display().to_string())
                    .unwrap_or_default();
                if self.searching() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        match &self.folder {
                            Some((program, _)) => ui.add(
                                egui::Label::new(format!(
                                    "Looking for {}'s sessions in {place}…",
                                    program.name()
                                ))
                                .truncate(),
                            ),
                            None => ui.label(format!(
                                "Looking for the sessions of {}…",
                                Program::all_names("and")
                            )),
                        };
                    });
                } else if self.found.is_empty() {
                    match &self.folder {
                        Some((program, _)) => {
                            ui.label(format!(
                                "No sessions of {} were found in this folder or the folders in it.",
                                program.name()
                            ));
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(egui::RichText::new(&place).weak()).truncate())
                                .on_hover_text(&place);
                        }
                        None => {
                            ui.label(format!(
                                "No sessions of {} were found on this computer.",
                                Program::all_names("or")
                            ));
                            ui.add_space(4.0);
                            ui.weak(
                                "To import them from somewhere else, choose the program in Import.",
                            );
                        }
                    }
                } else {
                    ui.label(if self.folder.is_some() {
                        "These are in the folder chosen and the folders in it. Import which? \
                     Nothing in them changes, and passwords stay behind."
                    } else {
                        "These terminals have sessions on this computer. Import them into \
                     PrzmTerm? Nothing changes in the other program, and passwords stay \
                     behind."
                    });
                    ui.add_space(8.0);
                    for (i, found) in self.found.iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        // The button on the right, the rest takes what is left:
                        // the program's name never wraps, the place is cut short
                        // (whole on hover).
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if self.imported[i] {
                                        ui.add_enabled(false, egui::Button::new("Imported"));
                                    } else if crate::widgets::secondary_button(ui, "Import…")
                                        .clicked()
                                    {
                                        result = OthersResult::Import(i);
                                    }
                                    ui.add_space(8.0);
                                    ui.with_layout(
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(found.title()).strong(),
                                                    )
                                                    .wrap_mode(egui::TextWrapMode::Extend),
                                                );
                                                ui.weak(match found.sessions {
                                                    1 => "1 session".to_string(),
                                                    n => format!("{n} sessions"),
                                                });
                                            });
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(found.place()).weak(),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(found.place());
                                        },
                                    );
                                },
                            );
                        });
                    }
                }
                if let Some(error) = &self.error {
                    ui.add_space(6.0);
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.add_space(10.0);
                // In a row: a layout of its own would take the window's whole
                // height.
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::widgets::primary_button(ui, "Close").clicked() {
                            result = OthersResult::Close;
                        }
                        if self.back_to.is_some()
                            && crate::widgets::secondary_button(ui, "Back").clicked()
                        {
                            result = OthersResult::Back;
                        }
                    });
                });
            });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            result = OthersResult::Close;
        }
        result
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
            assert!(size.y < 480.0, "{width}: as tall as {size:?}");
            assert!(size.x > 300.0, "{width}: as narrow as {size:?}");
            assert!(size.x < 700.0, "{width}: as wide as {size:?}");
        }
    }
}
