//! The question asked before something is deleted for good: one layout for
//! every list it can be deleted from (sessions, files, scripts…).

use eframe::egui::{self, RichText};

use crate::theme::{self, p};

/// What is deleted, as the question shows it.
pub enum Target<'a> {
    /// One thing, by name. `mono` for file names, where every character
    /// counts.
    One { name: &'a str, mono: bool },
    /// Several, listed; the first few are shown and the rest counted.
    Many { names: &'a [String], mono: bool },
}

/// A question asked before deleting: a title on a band of its own, a line
/// saying what goes, the name (or names) set apart, any warning, and
/// Cancel / Delete at the bottom right. Always [`WIDTH`] wide; a long name
/// wraps, and a long list shows its first [`SHOWN`] names. The keyboard
/// starts on Cancel, so Enter does not delete; its ring shows when the
/// question was opened from the keyboard, or once Tab or an arrow is
/// pressed.
pub struct ConfirmDelete<'a> {
    pub title: &'a str,
    pub intro: &'a str,
    pub target: Target<'a>,
    /// Something only this deletion has (who used it…), in the warning
    /// colour.
    pub warning: Option<&'a str>,
    /// The quieter last line.
    pub description: Option<&'a str>,
    pub confirm_label: &'a str,
}

/// How wide every delete question's contents are.
pub const WIDTH: f32 = 380.0;
/// How many names a list shows before "and N more".
pub const SHOWN: usize = 10;
/// The space round the contents, and round the title on its band.
const MARGIN: f32 = 20.0;
const BAND_MARGIN_Y: f32 = 12.0;

impl<'a> ConfirmDelete<'a> {
    pub fn new(title: &'a str, intro: &'a str, target: Target<'a>) -> Self {
        Self {
            title,
            intro,
            target,
            warning: None,
            description: Some("This can't be undone."),
            confirm_label: "Delete",
        }
    }

    /// The frame the question is drawn in: a window's, its band and
    /// contents bringing their own margins.
    pub fn frame(style: &egui::Style) -> egui::Frame {
        egui::Frame::window(style).inner_margin(0.0)
    }

    /// Shows the question over everything, the rest dimmed. `extra` adds
    /// controls of the caller's under the name (a Keep box). The answer
    /// given this frame, if any: Esc (`escape`, the caller's, as with every
    /// question) or a click beside it is Cancel.
    pub fn show(
        self,
        ctx: &egui::Context,
        id: egui::Id,
        escape: bool,
        extra: impl FnOnce(&mut egui::Ui),
    ) -> Option<bool> {
        let modal = egui::Modal::new(id)
            .frame(Self::frame(&ctx.global_style()))
            .show(ctx, |ui| self.contents(ui, extra));
        modal
            .inner
            .or((escape || modal.backdrop_response.clicked()).then_some(false))
    }

    /// The question's band and contents, in `ui`.
    pub fn contents(self, ui: &mut egui::Ui, extra: impl FnOnce(&mut egui::Ui)) -> Option<bool> {
        let pal = p();
        titled(ui, self.title, WIDTH, |ui| {
            ui.label(self.intro);
            ui.add_space(6.0);
            name_box(ui, &self.target);
            extra(ui);
            if let Some(w) = self.warning {
                ui.add_space(8.0);
                ui.colored_label(pal.warning, w);
            }
            if let Some(d) = self.description {
                ui.add_space(8.0);
                ui.label(RichText::new(d).color(pal.text_secondary));
            }
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                super::buttons::question_buttons_with(
                    ui,
                    (self.confirm_label, super::Yes::Danger),
                    "Cancel",
                    true,
                    super::buttons::Look {
                        ring_at_first: false,
                    },
                )
            })
            .inner
        })
    }
}

/// A dialog's title on a band of its own across the top (as a window's
/// title bar, but to the left), then `body` under it with a margin all
/// round, `width` wide. Drawn in [`ConfirmDelete::frame`].
pub fn titled<R>(
    ui: &mut egui::Ui,
    title: &str,
    width: f32,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let pal = p();
    let width = theme::dialog_width(ui, width);
    let gap = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    let round = theme::RADIUS_WINDOW;
    let band = egui::Frame::new()
        .fill(pal.bg_sidebar)
        .corner_radius(egui::CornerRadius {
            nw: round,
            ne: round,
            sw: 0,
            se: 0,
        })
        .inner_margin(egui::Margin::symmetric(MARGIN as i8, BAND_MARGIN_Y as i8))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.label(
                RichText::new(title)
                    .font(egui::FontId::new(theme::TEXT_HEADING, theme::semibold()))
                    .color(pal.text_primary),
            );
        });
    let line = band.response.rect;
    ui.painter().hline(
        line.x_range(),
        line.bottom(),
        egui::Stroke::new(1.0, pal.border_subtle),
    );
    egui::Frame::new()
        .inner_margin(MARGIN)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = gap;
            ui.set_width(width);
            body(ui)
        })
        .inner
}

/// The name (or names), on a slightly different ground: one name wraps
/// when long, each of a list is cut short with … (the whole of it on
/// hover).
fn name_box(ui: &mut egui::Ui, target: &Target) {
    let pal = p();
    let text = |name: &str, mono: bool| {
        let t = RichText::new(name).color(pal.text_primary);
        if mono {
            t.monospace()
        } else {
            t.font(egui::FontId::new(theme::TEXT_BODY, theme::semibold()))
        }
    };
    // Lighter than the window when it is dark, greyer when it is light:
    // on white, the input fields' white with a border would look editable.
    let fill = if ui.visuals().dark_mode {
        pal.bg_input
    } else {
        pal.bg_app
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, pal.border_subtle))
        .corner_radius(theme::RADIUS_CONTROL)
        .inner_margin(egui::vec2(10.0, 7.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            match target {
                Target::One { name, mono } => {
                    ui.add(egui::Label::new(text(name, *mono)).wrap());
                }
                Target::Many { names, mono } => {
                    for name in names.iter().take(SHOWN) {
                        ui.add(egui::Label::new(text(name, *mono)).truncate());
                    }
                    if names.len() > SHOWN {
                        ui.label(
                            RichText::new(format!("and {} more", names.len() - SHOWN))
                                .color(pal.text_secondary),
                        );
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delete_question_says_it_cannot_be_undone() {
        let q = ConfirmDelete::new(
            "Delete file",
            "This file will be deleted from the server:",
            Target::One {
                name: "notes.txt",
                mono: true,
            },
        );
        assert_eq!(q.confirm_label, "Delete");
        assert_eq!(q.description, Some("This can't be undone."));
        assert!(q.warning.is_none());
    }
}
