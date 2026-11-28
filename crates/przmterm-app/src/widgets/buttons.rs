//! Buttons: the main action of a window, the others, and the ones that
//! destroy something.

use eframe::egui::{self, Color32, Stroke};

use crate::theme::p;

/// The button of a window's main action (Save, OK…), filled with the
/// accent.
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let pal = p();
    filled(
        ui,
        text,
        [pal.primary, pal.primary_hover, pal.primary_active],
        pal.on_primary,
    )
}

/// Any other button (Cancel, Browse…): the controls' own fill.
pub fn secondary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let response = ui.button(text);
    super::focus_ring(ui, &response);
    response
}

/// A button that deletes or discards for good, in red.
pub fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let pal = p();
    filled(
        ui,
        text,
        [pal.danger_fill, pal.danger_hover, pal.danger_active],
        pal.on_primary,
    )
}

/// A button filled with `[normal, hovered, pressed]` and `ink` text, no
/// border. Disabled (in an `add_enabled_ui`), egui fades it.
fn filled(ui: &mut egui::Ui, text: &str, fills: [Color32; 3], ink: Color32) -> egui::Response {
    let response = ui
        .scope(|ui| {
            let w = &mut ui.visuals_mut().widgets;
            for (state, fill) in [&mut w.inactive, &mut w.hovered, &mut w.active]
                .into_iter()
                .zip(fills)
            {
                state.weak_bg_fill = fill;
                state.bg_fill = fill;
                state.bg_stroke = Stroke::NONE;
                state.fg_stroke = Stroke::new(1.0, ink);
            }
            ui.button(text)
        })
        .inner;
    super::focus_ring(ui, &response);
    response
}
