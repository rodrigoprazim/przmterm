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

/// A button filled with a colour of the user's (the button bar's): its
/// text black or white, whichever reads on it; a shade lighter under the
/// pointer, darker pressed.
pub fn colored_button(ui: &mut egui::Ui, text: &str, fill: Color32) -> egui::Response {
    let ink = readable_on(fill);
    let hover = fill.lerp_to_gamma(Color32::WHITE, 0.15);
    let pressed = fill.lerp_to_gamma(Color32::BLACK, 0.2);
    filled(ui, text, [fill, hover, pressed], ink)
}

/// Black or white, whichever text reads better in on `fill`.
pub fn readable_on(fill: Color32) -> Color32 {
    if contrast_with_black(fill) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// Black text reads better on `fill` than white (by relative luminance).
fn contrast_with_black(fill: Color32) -> bool {
    let channel = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let l = 0.2126 * channel(fill.r()) + 0.7152 * channel(fill.g()) + 0.0722 * channel(fill.b());
    // Where black and white give the same contrast.
    l > 0.179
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_on_a_coloured_button_reads() {
        assert!(
            contrast_with_black(Color32::from_rgb(0xf5, 0x9e, 0x0b)),
            "amber"
        );
        assert!(contrast_with_black(Color32::WHITE));
        assert!(
            !contrast_with_black(Color32::from_rgb(0x25, 0x63, 0xeb)),
            "blue"
        );
        assert!(
            !contrast_with_black(Color32::from_rgb(0xb9, 0x1c, 0x1c)),
            "red"
        );
    }
}
