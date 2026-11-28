//! The pieces of a settings page: sections, rows with a label and a
//! control, and the (?) that explains a technical option.

use eframe::egui::{self, Sense, Stroke, vec2};

use crate::theme::{CONTROL_COLUMN, SPACE_4, SPACE_8, SPACE_16, caption_font, p, section_font};

/// A section of a page: its title (and `after` on the same row, such as a
/// button), then a thin line across the page.
pub fn section_header(ui: &mut egui::Ui, title: &str, after: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(SPACE_16);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .font(section_font())
                .color(p().text_primary),
        );
        after(ui);
    });
    // The line goes under the whole row, from the page's left edge to its
    // right edge, whatever the row holds.
    let rect = ui.available_rect_before_wrap();
    ui.painter().hline(
        rect.left()..=rect.right(),
        rect.top() + 1.0,
        Stroke::new(1.0, p().border_subtle),
    );
    ui.add_space(SPACE_8);
}

/// A section: title, an optional line about it in secondary text, then
/// what `add` puts in it.
pub fn section<R>(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    section_header(ui, title, |_| {});
    if !subtitle.is_empty() {
        description(ui, subtitle);
        ui.add_space(SPACE_4);
    }
    add(ui)
}

/// A row of a settings page: `label` and an optional `description` on the
/// left, the control `add` draws in a column of [`CONTROL_COLUMN`] on the
/// right, so the controls of consecutive rows line up.
pub fn settings_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    description_text: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    row(ui, label, description_text, None, add)
}

/// [`settings_row`] with a (?) after the label explaining a technical
/// option.
pub fn settings_row_help<R>(
    ui: &mut egui::Ui,
    label: &str,
    description_text: &str,
    help: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    row(ui, label, description_text, Some(help), add)
}

fn row<R>(
    ui: &mut egui::Ui,
    label: &str,
    description_text: &str,
    help: Option<&str>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let inner = ui
        .horizontal_top(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let left = (ui.available_width() - CONTROL_COLUMN - gap).max(LABEL_MIN);
            ui.allocate_ui_with_layout(
                vec2(left, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(left);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    // The label sits on the control's middle line.
                    ui.add_space(
                        (ui.spacing().interact_size.y
                            - ui.text_style_height(&egui::TextStyle::Body))
                            / 2.0,
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = SPACE_4;
                        ui.label(label);
                        if let Some(help) = help {
                            help_icon(ui, help);
                        }
                    });
                    if !description_text.is_empty() {
                        description(ui, description_text);
                    }
                },
            );
            ui.vertical(|ui| {
                ui.set_width(CONTROL_COLUMN);
                add(ui)
            })
            .inner
        })
        .inner;
    ui.add_space(SPACE_4);
    inner
}

/// A row for a wide control (a host, a path, a list): the label and
/// description, then the control under them across the page.
pub fn settings_row_wide<R>(
    ui: &mut egui::Ui,
    label: &str,
    description_text: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(label);
        if !description_text.is_empty() {
            description(ui, description_text);
        }
        ui.add_space(SPACE_4);
        add(ui)
    })
    .inner
}

/// The narrowest the label column of a row gets.
const LABEL_MIN: f32 = 140.0;

/// A line explaining something, in small secondary text.
fn description(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .font(caption_font())
            .color(p().text_secondary),
    );
}

/// A small (?) that explains a technical option when the pointer rests on
/// it (or the keyboard focus is on it).
pub fn help_icon(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let side = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    if ui.is_rect_visible(rect) {
        let pal = p();
        let lit = response.hovered() || response.has_focus();
        let color = if lit {
            pal.text_primary
        } else {
            pal.text_secondary
        };
        let painter = ui.painter();
        painter.circle_stroke(rect.center(), side / 2.0 - 1.5, Stroke::new(1.2, color));
        let mark = painter.layout_no_wrap("?".to_owned(), caption_font(), color);
        painter.galley(rect.center() - mark.size() / 2.0, mark, color);
    }
    if response.has_focus() {
        response.clone().show_tooltip_text(text);
    }
    response.on_hover_text(text)
}
