//! Buttons: the main action of a window, the others, and the ones that
//! destroy something.

use eframe::egui::{self, Color32, Key, Stroke};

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

/// [`secondary_button`] with no focus ring. `quiet`:
/// having the keyboard does not change how it looks (egui draws a focused
/// button as pressed).
fn secondary_plain(ui: &mut egui::Ui, text: &str, quiet: bool) -> egui::Response {
    ui.scope(|ui| {
        if quiet && !ui.input(|i| i.pointer.any_down()) {
            let w = &mut ui.visuals_mut().widgets;
            w.active = w.inactive;
        }
        ui.button(text)
    })
    .inner
}

/// How a question's buttons look.
#[derive(Clone, Copy)]
pub struct Look {
    /// The focus ring shows as the question opens; when not, only once
    /// Tab or an arrow is pressed, or when the question was opened from
    /// the keyboard (the keyboard is on its button either way).
    pub ring_at_first: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            ring_at_first: true,
        }
    }
}

/// How a question's main button looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Yes {
    /// The accent: what the dialog is for (Close, Quit, Paste…).
    Primary,
    /// Red: it deletes or discards for good.
    Danger,
}

/// A question's buttons, at the right of its last row: `no` (Cancel…) and
/// `yes`, the main one, last. The keyboard starts on `yes`, so Enter or
/// Space answers it, and Tab goes to `no`; when `careful` (the answer
/// deletes something) it starts on `no` instead. Enter with the keyboard on
/// nothing (after a click on the dialog's text) presses the button it
/// started on. (Esc is the caller's: it knows whether the Esc that opened
/// the question is still being read.) The answer given this frame, if any.
pub fn question_buttons(
    ui: &mut egui::Ui,
    yes: (&str, Yes),
    no: &str,
    careful: bool,
) -> Option<bool> {
    question_buttons_with(ui, yes, no, careful, Look::default())
}

/// [`question_buttons`], looking as `look` says.
pub fn question_buttons_with(
    ui: &mut egui::Ui,
    yes: (&str, Yes),
    no: &str,
    careful: bool,
    look: Look,
) -> Option<bool> {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let pal = p();
        let fills = match yes.1 {
            Yes::Primary => [pal.primary, pal.primary_hover, pal.primary_active],
            Yes::Danger => [pal.danger_fill, pal.danger_hover, pal.danger_active],
        };
        // Whether the keyboard shows: from the start, or once a key that
        // moves it is pressed. Kept under the question's own id, known
        // before its buttons are.
        let ring_key = ui.scope_id().with("question-ring");
        // Opened by a key (Delete…), not a click: the keyboard is what is
        // in use, so where it is shows from the start.
        let by_keys = ui.input(|i| i.pointer.time_since_last_click() > 0.3);
        let at_first = look.ring_at_first || by_keys;
        let ring = ui.data(|d| d.get_temp(ring_key)).unwrap_or(at_first);
        // egui draws a button with the keyboard as pressed, with a blue
        // edge: never here, the halo alone says where the keyboard is
        // (one ring, not two).
        let mut yes_fills = fills;
        if !ui.input(|i| i.pointer.any_down()) {
            yes_fills[2] = fills[0];
        }
        let yes_button = filled_plain(ui, yes.0, yes_fills, pal.on_primary);
        let no_button = secondary_plain(ui, no, true);
        let opened = focus_when_shown(ui, if careful { &no_button } else { &yes_button });
        let mut ring = ring;
        if opened {
            ring = at_first;
        }
        if ui.input(|i| {
            [
                Key::Tab,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
            ]
            .iter()
            .any(|k| i.key_pressed(*k))
        }) {
            ring = true;
        }
        ui.data_mut(|d| d.insert_temp(ring_key, ring));
        if ring {
            super::focus_ring(ui, &yes_button);
            super::focus_ring(ui, &no_button);
        }
        tab_between(ui, &yes_button, &no_button);
        let nowhere = ui.ctx().memory(|m| m.focused().is_none());
        let enter = nowhere && ui.input(|i| i.key_pressed(Key::Enter));
        if no_button.clicked() || (enter && careful) {
            Some(false)
        } else if yes_button.clicked() || (enter && !careful) {
            Some(true)
        } else {
            None
        }
    })
    .inner
}

/// Tab (or Shift+Tab) on one of a question's two buttons goes straight to
/// the other, not through the window's own parts first. egui moves the
/// keyboard for Tab as the frame ends, so the move is made on the next one.
fn tab_between(ui: &egui::Ui, yes: &egui::Response, no: &egui::Response) {
    let had_key = yes.id.with("had-keyboard");
    let next_key = yes.id.with("keyboard-next");
    if let Some(to_yes) = ui.data_mut(|d| d.remove_temp::<bool>(next_key)) {
        if to_yes { yes } else { no }.request_focus();
        ui.data_mut(|d| d.insert_temp(had_key, Some(to_yes)));
        ui.ctx().request_repaint();
        return;
    }
    let had: Option<bool> = ui.data(|d| d.get_temp(had_key)).flatten();
    if let Some(on_yes) = had
        && ui.input(|i| i.key_pressed(Key::Tab))
    {
        ui.data_mut(|d| d.insert_temp(next_key, !on_yes));
        ui.ctx().request_repaint();
    }
    let now = if yes.has_focus() {
        Some(true)
    } else if no.has_focus() {
        Some(false)
    } else {
        None
    };
    ui.data_mut(|d| d.insert_temp(had_key, now));
}

/// Gives `response`'s widget the keyboard on the first frame it is shown
/// (again), as a dialog opens; after that the keyboard goes where the user
/// takes it.
/// Whether this is that first frame.
pub fn focus_when_shown(ui: &egui::Ui, response: &egui::Response) -> bool {
    let key = response.id.with("shown-at");
    let pass = ui.ctx().cumulative_pass_nr();
    let last: Option<u64> = ui.data(|d| d.get_temp(key));
    ui.data_mut(|d| d.insert_temp(key, pass));
    let first = last.is_none_or(|l| l + 1 < pass);
    if first {
        response.request_focus();
    }
    first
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
    let response = filled_plain(ui, text, fills, ink);
    super::focus_ring(ui, &response);
    response
}

/// [`filled`] with no focus ring.
fn filled_plain(
    ui: &mut egui::Ui,
    text: &str,
    fills: [Color32; 3],
    ink: Color32,
) -> egui::Response {
    ui.scope(|ui| {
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
    .inner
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
