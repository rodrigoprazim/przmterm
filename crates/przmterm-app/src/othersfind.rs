//! The window that offers to import the sessions of other terminals found
//! on this computer (PuTTY, SecureCRT, Xshell). It opens by itself once, at
//! PrzmTerm's first start, when there is something to offer, and from the
//! Import window (*Find on This Computer…*) at any time.

use std::sync::mpsc;

use eframe::egui;
use przmterm_session::others::Found;

use crate::theme::FitScreen as _;

/// What the window asks for.
pub enum OthersResult {
    Open,
    Close,
    /// Import the sessions found in this row.
    Import(usize),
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
        }
    }

    /// The search's result, once: `Some` when it has just finished.
    pub fn poll(&mut self) -> Option<&[Found]> {
        let found = self.search.as_ref()?.try_recv().ok()?;
        self.search = None;
        tracing::info!(
            "other terminals: {}",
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
        egui::Window::new(crate::theme::window_title(
            ctx,
            "Sessions in Other Terminals",
        ))
        .id(egui::Id::unique("others-find"))
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
        .resizable(false)
        .show_fit(ctx, |ui| {
            let width = crate::theme::dialog_width(ui, 500.0);
            ui.set_width(width);
            if self.searching() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Looking for the sessions of PuTTY, SecureCRT and Xshell…");
                });
            } else if self.found.is_empty() {
                ui.label("No sessions of PuTTY, SecureCRT or Xshell were found on this computer.");
                ui.add_space(4.0);
                ui.weak("To import them from somewhere else, choose the program in Import.");
            } else {
                ui.label(
                    "These terminals have sessions on this computer. Import them into \
                         PrzmTerm? Nothing changes in the other program, and passwords stay \
                         behind.",
                );
                ui.add_space(8.0);
                egui::Grid::new("others-find-grid")
                    .num_columns(3)
                    .spacing([12.0, 10.0])
                    .show(ui, |ui| {
                        for (i, found) in self.found.iter().enumerate() {
                            ui.vertical(|ui| {
                                ui.strong(found.title());
                                ui.add(
                                    egui::Label::new(egui::RichText::new(found.place()).weak())
                                        .truncate(),
                                )
                                .on_hover_text(found.place());
                            });
                            ui.label(match found.sessions {
                                1 => "1 session".to_string(),
                                n => format!("{n} sessions"),
                            });
                            if self.imported[i] {
                                ui.add_enabled(false, egui::Button::new("Imported"));
                            } else if crate::widgets::secondary_button(ui, "Import…").clicked() {
                                result = OthersResult::Import(i);
                            }
                            ui.end_row();
                        }
                    });
            }
            if let Some(error) = &self.error {
                ui.add_space(6.0);
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::widgets::primary_button(ui, "Close").clicked() {
                    result = OthersResult::Close;
                }
            });
        });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            result = OthersResult::Close;
        }
        result
    }
}
