//! Choices: a drop-down list, one of a few side by side, and on or off.

use eframe::egui::{self, Sense, Stroke, vec2};

use crate::theme::{CONTROL_HEIGHT, FIELD_WIDTH, RADIUS_CONTROL, p};

/// A drop-down list as wide as a field, showing `selected`; `add` fills
/// the list (with `selectable_value`s and the like). A choice too long for
/// it ends in …: it never widens the row (and the window) it is in.
pub fn combo<R>(
    ui: &mut egui::Ui,
    id_salt: impl egui::AsIdSalt,
    selected: impl Into<egui::WidgetText>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    // egui cuts the text at the room left in the row, not at the list's
    // width: the room is made the list's width.
    let shown = ui
        .scope(|ui| {
            ui.set_max_width(FIELD_WIDTH);
            crate::theme::combo(id_salt)
                .width(FIELD_WIDTH)
                .truncate()
                .selected_text(selected)
                .show_ui(ui, add)
        })
        .inner;
    super::focus_ring(ui, &shown.response);
    shown
}

/// One of `options`, as joined segments in one rounded box: the chosen one
/// filled with the accent. Changes `value` on a click (or Space on the
/// focused segment); the response covers the whole control.
pub fn segmented_control<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    options: &[(T, &str)],
) -> egui::Response {
    let labels: Vec<&str> = options.iter().map(|o| o.1).collect();
    let chosen = options.iter().position(|o| o.0 == *value);
    let (picked, mut response) = segments(ui, chosen, &labels);
    if let Some(i) = picked
        && options[i].0 != *value
    {
        *value = options[i].0;
        response.mark_changed();
    }
    response
}

/// [`segmented_control`] by position: `selected` may be none of them (a
/// value the options lack). Returns the index clicked, if any.
pub fn segmented_index(
    ui: &mut egui::Ui,
    selected: Option<usize>,
    options: &[&str],
) -> Option<usize> {
    segments(ui, selected, options).0
}

fn segments(
    ui: &mut egui::Ui,
    selected: Option<usize>,
    options: &[&str],
) -> (Option<usize>, egui::Response) {
    let pal = p();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let pad = ui.spacing().button_padding.x + 2.0;
    let galleys: Vec<_> = options
        .iter()
        .map(|text| {
            ui.painter()
                .layout_no_wrap(text.to_string(), font.clone(), egui::Color32::PLACEHOLDER)
        })
        .collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 2.0 * pad).collect();
    let (rect, whole) =
        ui.allocate_exact_size(vec2(widths.iter().sum(), CONTROL_HEIGHT), Sense::hover());
    let mut clicked = None;
    let painter = ui.painter().clone();
    painter.rect_filled(rect, RADIUS_CONTROL, pal.bg_input);
    let inner = RADIUS_CONTROL - 2;
    let mut x = rect.left();
    for (i, (galley, w)) in galleys.into_iter().zip(&widths).enumerate() {
        let cell = egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(*w, CONTROL_HEIGHT));
        let response = ui
            .interact(cell, whole.id.with(i), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let chosen = selected == Some(i);
        if chosen {
            painter.rect_filled(cell.shrink(2.0), inner, pal.primary);
        } else if response.hovered() {
            painter.rect_filled(cell.shrink(2.0), inner, pal.bg_hover);
        }
        let color = if chosen {
            pal.on_primary
        } else {
            pal.text_primary
        };
        painter.galley(cell.center() - galley.size() / 2.0, galley, color);
        if response.has_focus() {
            painter.rect_stroke(
                cell.shrink(1.0),
                inner,
                Stroke::new(1.5, pal.primary_text),
                egui::StrokeKind::Inside,
            );
        }
        if response.clicked() {
            clicked = Some(i);
        }
        x += w;
    }
    painter.rect_stroke(
        rect,
        RADIUS_CONTROL,
        Stroke::new(1.0, pal.border_subtle),
        egui::StrokeKind::Inside,
    );
    (clicked, whole)
}

/// An on/off switch followed by `label`, clickable as a whole (and with
/// Space when focused). Flips `on` and marks the response changed.
pub fn toggle_switch(
    ui: &mut egui::Ui,
    on: &mut bool,
    label: impl Into<egui::WidgetText>,
) -> egui::Response {
    let pal = p();
    let galley = label.into().into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let track = vec2(TRACK_WIDTH, TRACK_HEIGHT);
    let gap = if galley.size().x > 0.0 {
        ui.spacing().item_spacing.x
    } else {
        0.0
    };
    let size = vec2(track.x + gap + galley.size().x, CONTROL_HEIGHT);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let track_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.center().y - track.y / 2.0),
            track,
        );
        let t = ui.ctx().animate_bool(response.id, *on);
        let radius = (track.y / 2.0) as u8;
        if *on {
            painter.rect_filled(track_rect, radius, pal.primary);
        } else {
            painter.rect_filled(track_rect, radius, pal.bg_input);
            let edge = if response.hovered() {
                pal.text_secondary
            } else {
                pal.text_disabled
            };
            painter.rect_stroke(
                track_rect,
                radius,
                Stroke::new(1.0, edge),
                egui::StrokeKind::Inside,
            );
        }
        let knob_r = track.y / 2.0 - 3.0;
        let left = track_rect.left() + track.y / 2.0;
        let right = track_rect.right() - track.y / 2.0;
        let knob = egui::pos2(egui::lerp(left..=right, t), track_rect.center().y);
        let knob_color = if *on {
            pal.on_primary
        } else {
            pal.text_secondary
        };
        painter.circle_filled(knob, knob_r, knob_color);
        if response.has_focus() {
            super::ring_painter(ui).rect_stroke(
                track_rect.expand(2.0),
                radius + 2,
                Stroke::new(1.5, pal.primary_text),
                egui::StrokeKind::Outside,
            );
        }
        painter.galley(
            egui::pos2(
                track_rect.right() + gap,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            pal.text_primary,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The switch's track.
const TRACK_WIDTH: f32 = 30.0;
const TRACK_HEIGHT: f32 = 16.0;
