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

/// A question asked before deleting, in a [`question_window`]: a line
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

/// How wide a question's contents are.
pub const WIDTH: f32 = 380.0;
/// How many names a list shows before "and N more".
pub const SHOWN: usize = 10;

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
        let title = self.title;
        let (answer, beside) = question_window(ctx, id, title, |ui| self.contents(ui, extra));
        answer.flatten().or((escape || beside).then_some(false))
    }

    /// The question's contents, in `ui`.
    pub fn contents(self, ui: &mut egui::Ui, extra: impl FnOnce(&mut egui::Ui)) -> Option<bool> {
        let pal = p();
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
    }
}

/// A question in a window of its own, with the title bar of the other
/// windows: fixed in the middle (not moved, resized or folded, no ✕), the
/// rest dimmed and out of reach while it is open. `body` fills it, [`WIDTH`]
/// wide. What `body` gave (None the frame it is not shown), and whether the
/// pointer clicked beside the window (Cancel, for the caller) — not counting
/// the click that opened it.
pub fn question_window<R>(
    ctx: &egui::Context,
    id: egui::Id,
    title: &str,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> (Option<R>, bool) {
    let screen = ctx.content_rect();
    // Shown the frame before too: a click now is not the one that opened it.
    let pass = ctx.cumulative_pass_nr();
    let key = id.with("shown-at");
    let last: Option<u64> = ctx.data(|d| d.get_temp(key));
    ctx.data_mut(|d| d.insert_temp(key, pass));
    let was_open = last.is_some_and(|l| l + 1 >= pass);
    // The dim over everything else, under the window.
    egui::Area::new(id.with("backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(100));
        });
    let shown = egui::Window::new(title)
        .id(id)
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(screen.center())
        .collapsible(false)
        .resizable(false)
        .movable(false)
        .show(ctx, |ui| {
            ui.set_width(theme::dialog_width(ui, WIDTH));
            body(ui)
        });
    let Some(shown) = shown else {
        return (None, false);
    };
    let layer = shown.response.layer_id;
    // Above the dim, and the only thing that takes the pointer and keys.
    ctx.move_to_top(layer);
    ctx.memory_mut(|m| m.set_modal_layer(layer));
    let rect = shown.response.rect;
    let beside = was_open
        && ctx.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
        });
    (shown.inner, beside)
}

/// How wide every alert's contents are: the same for all, whatever the
/// length of their words.
pub const ALERT_WIDTH: f32 = 400.0;

/// An alert (Close tab?, Quit PrzmTerm?…), all of it but the window: on
/// one left edge, a warning mark centred on the first line with the text
/// beside it; under them, across the whole width, a note of what else it
/// stops (a tinted strip with a bar at its left); then a thin line and the
/// buttons at the right. `careful`: the keyboard starts on Cancel (an
/// action that cannot be undone), so Enter does not do it. The answer
/// given this frame, if any (Esc is the caller's, as with every question).
pub fn alert(
    ui: &mut egui::Ui,
    text: &str,
    note: Option<&str>,
    yes: (&str, super::Yes),
    no: &str,
    careful: bool,
) -> Option<bool> {
    let pal = p();
    ui.set_width(theme::dialog_width(ui, ALERT_WIDTH));
    // The gaps are the ones below, not egui's.
    ui.spacing_mut().item_spacing.y = 0.0;
    let line = ui.text_style_height(&egui::TextStyle::Body);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let size = 18.0;
        let (slot, _) =
            ui.allocate_exact_size(egui::vec2(size, line.max(size)), egui::Sense::hover());
        let mark = egui::Rect::from_center_size(
            egui::pos2(slot.center().x, slot.top() + line / 2.0),
            egui::vec2(size, size),
        );
        crate::icons::draw(ui.painter(), crate::icons::Icon::Warning, mark, pal.warning);
        ui.add(egui::Label::new(text).wrap());
    });
    if let Some(note) = note {
        ui.add_space(12.0);
        let shown = egui::Frame::new()
            .fill(pal.warning.gamma_multiply(0.07))
            .corner_radius(4)
            .inner_margin(egui::Margin {
                left: 13,
                right: 10,
                top: 6,
                bottom: 6,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(note).color(pal.text_primary)).wrap());
            });
        let r = shown.response.rect;
        ui.painter().rect_filled(
            egui::Rect::from_min_max(r.min, egui::pos2(r.left() + 3.0, r.bottom())),
            egui::CornerRadius {
                nw: 4,
                sw: 4,
                ne: 0,
                se: 0,
            },
            pal.warning,
        );
    }
    ui.add_space(16.0);
    let y = ui.cursor().top();
    ui.painter().hline(
        ui.max_rect().x_range(),
        y,
        egui::Stroke::new(1.0, pal.border_subtle),
    );
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        super::buttons::question_buttons_with(
            ui,
            yes,
            no,
            careful,
            super::buttons::Look {
                ring_at_first: false,
            },
        )
    })
    .inner
}

/// "1 connected session" or "3 connected sessions".
pub fn connected_sessions(n: usize) -> String {
    if n == 1 {
        "1 connected session".to_string()
    } else {
        format!("{n} connected sessions")
    }
}

/// The note of an alert when file transfers would stop.
pub fn transfers_stop(n: usize) -> String {
    if n == 1 {
        "1 file transfer is running and will stop.".to_string()
    } else {
        format!("{n} file transfers are running and will stop.")
    }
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
