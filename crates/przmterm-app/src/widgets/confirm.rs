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
/// Cancel / Delete at the bottom right, the warning mark before the title
/// ([`warning_title`]). Always [`WIDTH`] wide; a long name
/// wraps, and a long list shows its first [`SHOWN`] names. The keyboard
/// starts on Cancel, ringed from the start, so Enter or Space cancels.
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
        let title = warning_title(self.title);
        let (answer, beside) = question_window(ctx, id, title, |ui| self.contents(ui, extra));
        answer.flatten().or((escape || beside).then_some(false))
    }

    /// The question's contents, in `ui`.
    pub fn contents(self, ui: &mut egui::Ui, extra: impl FnOnce(&mut egui::Ui)) -> Option<bool> {
        let pal = p();
        ui.set_width(theme::dialog_width(ui, WIDTH));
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
            super::buttons::question_buttons(
                ui,
                (self.confirm_label, super::Yes::Danger),
                "Cancel",
                true,
            )
        })
        .inner
    }
}

/// A deletion's title: the warning mark the alerts have, then `title`, in
/// the title bar's font. The question's body stays as it is.
pub fn warning_title(title: &str) -> egui::text::LayoutJob {
    let pal = p();
    let mut job = egui::text::LayoutJob::default();
    let (glyph, mark) = crate::icons::text(crate::icons::Icon::Warning, theme::TEXT_HEADING + 1.0);
    job.append(&glyph, 0.0, egui::TextFormat::simple(mark, pal.warning));
    job.append(
        title,
        6.0,
        egui::TextFormat::simple(
            egui::FontId::new(theme::TEXT_HEADING, theme::semibold()),
            pal.text_primary,
        ),
    );
    job
}

/// A question in a window of its own, with the title bar of the other
/// windows: fixed in the middle (not moved, resized or folded, no ✕), the
/// rest dimmed and out of reach while it is open. `body` fills it, [`WIDTH`]
/// wide. What `body` gave (None the frame it is not shown), and whether the
/// pointer clicked beside the window (Cancel, for the caller) — not counting
/// the click that opened it.
pub fn question_window<'a, R>(
    ctx: &egui::Context,
    id: egui::Id,
    title: impl egui::IntoAtoms<'a>,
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
        .title_frame(theme::question_title(ctx))
        .show(ctx, body);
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

/// The widest an alert gets: longer text wraps.
pub const ALERT_WIDTH: f32 = 400.0;
/// The narrowest an alert gets.
const ALERT_MIN: f32 = 280.0;
/// How wide the file browser's question is (its block centred).
pub const BROWSER_ALERT_WIDTH: f32 = 360.0;
/// Added above an alert's text, to the window's own margin under the title
/// bar (9), so that the text is as far from the title bar as from the line
/// above the buttons (16); and under the buttons, so that they are as far
/// from the window's bottom (8 + 4) as from that line (12).
const ABOVE_TEXT: f32 = 7.0;
const BELOW_BUTTONS: f32 = 4.0;
/// The warning mark's size, and the gap between it and the text.
const MARK: f32 = 18.0;
const MARK_GAP: f32 = 10.0;
/// The note's margins inside its strip (the bar included at the left).
const NOTE_MARGIN: egui::Margin = egui::Margin {
    left: 13,
    right: 10,
    top: 6,
    bottom: 6,
};

/// An alert (Close tab?, Quit PrzmTerm?…), all of it but the window: a
/// warning mark centred on the first line with the text beside it, and
/// under them a note of what else it stops (a tinted strip with a bar at
/// its left), as one block on one left edge; then a thin line and the
/// buttons at the right, the one the keyboard is on ringed from the start
/// (Enter or Space presses it). As wide as its words need (up to
/// [`ALERT_WIDTH`]), or `width`, the block centred in it. `careful`: the keyboard starts on Cancel (an
/// action that cannot be undone), so Enter does not do it. The answer
/// given this frame, if any (Esc is the caller's, as with every question).
pub fn alert(
    ui: &mut egui::Ui,
    text: &str,
    note: Option<&str>,
    yes: (&str, super::Yes),
    no: &str,
    careful: bool,
    width: Option<f32>,
) -> Option<bool> {
    let pal = p();
    // The mark, the text and the note are one block, on one left edge. Each
    // is measured as it will be laid out, wrapped where it has to be: the
    // width of its longest line, so that a text in two lines does not leave
    // the room its first line could not use at the right.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let laid_out = |t: &str, room: f32| {
        ui.painter()
            .layout(t.to_string(), font.clone(), pal.text_primary, room)
            .size()
            .x
    };
    let one_line = |t: &str| laid_out(t, f32::INFINITY);
    let widest = theme::dialog_width(ui, width.unwrap_or(ALERT_WIDTH));
    let text_width = MARK + MARK_GAP + laid_out(text, widest - MARK - MARK_GAP - 1.0);
    let note_width = note.map_or(0.0, |n| {
        let margins = NOTE_MARGIN.sum().x;
        margins + laid_out(n, widest - margins - 1.0)
    });
    let buttons_width = one_line(yes.0) + one_line(no) + 4.0 * ui.spacing().button_padding.x + 8.0;
    // Without a width given, the window is as wide as the block and the
    // buttons need (up to [`ALERT_WIDTH`], then the words wrap); with one,
    // the block is centred in it, so that short words leave no gap at one
    // side only. A point over, so rounding does not wrap the last word.
    let needed = text_width.max(note_width).ceil() + 1.0;
    let width = theme::dialog_width(
        ui,
        width.unwrap_or_else(|| needed.max(buttons_width).clamp(ALERT_MIN, ALERT_WIDTH)),
    );
    ui.set_width(width);
    let block = needed.min(width);
    let inset = ((width - block) / 2.0).floor();
    // The gaps are the ones below, not egui's.
    ui.spacing_mut().item_spacing.y = 0.0;
    // As far from the title bar as from the line above the buttons.
    ui.add_space(ABOVE_TEXT);
    let line = ui.text_style_height(&egui::TextStyle::Body);
    ui.horizontal_top(|ui| {
        ui.add_space(inset);
        ui.spacing_mut().item_spacing.x = MARK_GAP;
        let (slot, _) =
            ui.allocate_exact_size(egui::vec2(MARK, line.max(MARK)), egui::Sense::hover());
        let mark = egui::Rect::from_center_size(
            egui::pos2(slot.center().x, slot.top() + line / 2.0),
            egui::vec2(MARK, MARK),
        );
        crate::icons::draw(ui.painter(), crate::icons::Icon::Warning, mark, pal.warning);
        ui.add(egui::Label::new(text).wrap());
    });
    if let Some(note) = note {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(inset);
            let shown = egui::Frame::new()
                .fill(pal.warning.gamma_multiply(0.07))
                .corner_radius(4)
                .inner_margin(NOTE_MARGIN)
                .show(ui, |ui| {
                    ui.set_width(block - NOTE_MARGIN.sum().x);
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
        });
    }
    ui.add_space(16.0);
    let y = ui.cursor().top();
    ui.painter().hline(
        ui.max_rect().x_range(),
        y,
        egui::Stroke::new(1.0, pal.border_subtle),
    );
    ui.add_space(12.0);
    let answer = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            super::buttons::question_buttons(ui, yes, no, careful)
        })
        .inner;
    ui.add_space(BELOW_BUTTONS);
    answer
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
