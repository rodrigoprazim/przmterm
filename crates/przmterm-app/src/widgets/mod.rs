//! The interface's shared controls: buttons, fields, choices and the rows
//! and sections settings pages are made of. Their colours and measures come
//! from [`crate::theme`]; each shows where the keyboard focus is.

mod buttons;
mod choice;
mod confirm;
mod fields;
mod layout;

pub use buttons::{
    Yes, came_up_to, colored_button, primary_button, question_buttons, question_buttons_up,
    readable_on, secondary_button,
};
pub use choice::{combo, segmented_control, segmented_index, toggle_switch};
pub use confirm::{
    BROWSER_ALERT_WIDTH, ConfirmDelete, Target, WIDTH as QUESTION_WIDTH, alert, connected_sessions,
    question_window, transfers_stop,
};
pub use fields::{
    Field, Pick, mono_field, path_field, path_field_labelled, path_or_folder_field, text_field,
};
pub use layout::{
    help_icon, section, section_header, settings_row, settings_row_help, settings_row_wide,
};

use eframe::egui;

use crate::theme::{RADIUS_CONTROL, p};

/// A ring around `response`'s widget while it has the keyboard focus, so
/// Tab shows where it is.
pub fn focus_ring(ui: &egui::Ui, response: &egui::Response) {
    focus_ring_with(ui, response, RADIUS_CONTROL);
}

/// [`focus_ring`] for a widget with corners of `radius`.
pub fn focus_ring_with(ui: &egui::Ui, response: &egui::Response, radius: u8) {
    if response.has_focus() {
        ring_painter(ui).rect_stroke(
            response.rect.expand(FOCUS_GAP),
            radius.saturating_add(FOCUS_GAP as u8),
            // A soft halo, not a hard blue line.
            egui::Stroke::new(FOCUS_WIDTH, p().primary_text.gamma_multiply(0.6)),
            egui::StrokeKind::Outside,
        );
    }
}

/// [`focus_ring`] for the button a question's Enter or Space presses:
/// sharper (2 points, the accent at full strength) and always shown, as
/// what pressing confirms must never be a guess.
pub fn strong_focus_ring(ui: &egui::Ui, response: &egui::Response) {
    if response.has_focus() {
        ring_painter(ui).rect_stroke(
            response.rect.expand(FOCUS_GAP),
            RADIUS_CONTROL.saturating_add(FOCUS_GAP as u8),
            egui::Stroke::new(2.0, p().primary_text),
            egui::StrokeKind::Outside,
        );
    }
}

/// Keeps the keyboard focus inside a dialog shown as a window: Tab goes
/// round its controls instead of the session list and tabs behind it, and
/// a click beside it (the terminal, the empty window) neither reaches what
/// is there nor takes the keyboard from it. Called after the window is
/// shown, with what it returned.
pub fn keep_focus_in<R>(ctx: &egui::Context, shown: Option<&egui::InnerResponse<R>>) {
    if let Some(shown) = shown {
        let layer = shown.response.layer_id;
        ctx.memory_mut(|m| m.set_modal_layer(layer));
        hold_focus(ctx, layer);
    }
}

/// The keyboard kept in the dialog on `layer`: egui lets go of it on a
/// click where nothing takes it (beside the dialog, behind which nothing
/// takes clicks while it is open); it goes back to the control of the
/// dialog that had it.
pub fn hold_focus(ctx: &egui::Context, layer: egui::LayerId) {
    let key = layer.id.with("held-focus");
    match ctx.memory(|m| m.focused()) {
        Some(id) => {
            if ctx.read_response(id).is_some_and(|r| r.layer_id == layer) {
                ctx.data_mut(|d| d.insert_temp(key, id));
            }
        }
        None => {
            if let Some(id) = ctx.data(|d| d.get_temp::<egui::Id>(key)) {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
    }
}

/// The dim over everything behind a question. It takes the clicks there
/// itself, and does nothing with them: egui's modal layer keeps the
/// keyboard from what is behind, not the pointer (a button behind still
/// took a click). Opened above the other windows; the question is then
/// raised above it (not the dim too: egui keeps the order among layers
/// raised in the same frame, and the dim, opened after the question,
/// stayed over it).
pub fn dim_behind(ctx: &egui::Context, id: egui::Id) {
    let screen = ctx.content_rect();
    egui::Area::new(id.with("backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.allocate_rect(screen, egui::Sense::click_and_drag());
            ui.painter()
                .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(100));
        });
}

/// [`keep_focus_in`] for a question (Close tab?, Quit PrzmTerm?), whose
/// window is in [`egui::Order::Foreground`]: it is also drawn above every
/// other window, the paste window and the file browsers included, while
/// it is open, over a dim of all of them ([`dim_behind`]). A question
/// holds no menus, which would open under it.
pub fn keep_on_top<R>(ctx: &egui::Context, shown: Option<&egui::InnerResponse<R>>) {
    if let Some(shown) = shown {
        dim_behind(ctx, shown.response.layer_id.id);
        ctx.move_to_top(shown.response.layer_id);
    }
    keep_focus_in(ctx, shown);
}

/// How far the focus ring stands off its widget, and how thick it is.
const FOCUS_GAP: f32 = 2.0;
const FOCUS_WIDTH: f32 = 1.5;

/// A painter for a focus ring: it may reach past the edge of what it is
/// drawn in (a window's content, a list) by the ring's own width, so a
/// control at that edge keeps its whole ring. Windows clip their content
/// at its edge, inside their margin.
pub fn ring_painter(ui: &egui::Ui) -> egui::Painter {
    // `with_clip_rect` would only narrow the clip: set it outright.
    let mut painter = ui.painter().clone();
    painter.set_clip_rect(ui.clip_rect().expand(FOCUS_GAP + FOCUS_WIDTH + 0.5));
    painter
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A click beside a question (on what is behind, or on nothing) does
    /// nothing there, and the keyboard stays on the question's button.
    #[test]
    fn a_click_beside_a_question_changes_nothing() {
        let ctx = egui::Context::default();
        let clicks = std::cell::Cell::new(0);
        let answer = std::cell::Cell::new(None);
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                // Behind: a control that takes clicks and the keyboard.
                let behind = ui.put(
                    egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(200.0, 60.0)),
                    egui::Button::new("behind"),
                );
                if behind.clicked() {
                    clicks.set(clicks.get() + 1);
                    behind.request_focus();
                }
                let shown = egui::Window::new("Quit PrzmTerm?")
                    .order(egui::Order::Foreground)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(ui.ctx(), |ui| {
                        question_buttons(ui, ("Quit", Yes::Danger), "Cancel", false)
                    });
                if let Some(given) = shown.as_ref().and_then(|s| s.inner).flatten() {
                    answer.set(Some(given));
                }
                keep_on_top(ui.ctx(), shown.as_ref());
            });
            out.textures_delta.clear();
            ctx.memory(|m| m.focused())
        };
        frame(vec![]);
        let quit = frame(vec![]).expect("Quit has the keyboard");
        for at in [egui::pos2(100.0, 50.0), egui::pos2(700.0, 550.0)] {
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(at), press(true)]);
            frame(vec![press(false)]);
            assert_eq!(
                frame(vec![]),
                Some(quit),
                "keyboard back on Quit after {at:?}"
            );
        }
        assert_eq!(clicks.get(), 0, "nothing behind was clicked");
        assert_eq!(answer.get(), None);
        // The question's own buttons still take the click, over the dim:
        // Cancel, left of Quit.
        let quit_rect = ctx.read_response(quit).expect("Quit").rect;
        let at = quit_rect.left_center() - egui::vec2(30.0, 0.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(at), press(true)]);
        frame(vec![press(false)]);
        assert_eq!(answer.get(), Some(false), "Cancel clicked at {at:?}");
    }

    /// Draws `ui` twice in a window-less context: once to find where the
    /// widget `ui` returns is, then with a click on its middle.
    fn click_on(mut ui: impl FnMut(&mut egui::Ui) -> egui::Rect) {
        let ctx = egui::Context::default();
        let mut rect = egui::Rect::NOTHING;
        let frame = |ctx: &egui::Context,
                     events: Vec<egui::Event>,
                     rect: &mut egui::Rect,
                     ui: &mut dyn FnMut(&mut egui::Ui) -> egui::Rect| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |inner| *rect = ui(inner));
            })
            .drop_without_applying_deltas();
        };
        frame(&ctx, Vec::new(), &mut rect, &mut ui);
        let at = rect.center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            vec![egui::Event::PointerMoved(at), press(true)],
            &mut rect,
            &mut ui,
        );
        frame(&ctx, vec![press(false)], &mut rect, &mut ui);
    }

    #[test]
    fn a_toggle_flips_when_clicked() {
        let mut on = false;
        let mut changed = false;
        click_on(|ui| {
            let r = toggle_switch(ui, &mut on, "Copy on select");
            changed |= r.changed();
            r.rect
        });
        assert!(on && changed);
    }

    #[test]
    fn a_segment_picks_its_value() {
        #[derive(Clone, Copy, PartialEq, Debug)]
        enum Look {
            Dark,
            Light,
        }
        let mut look = Look::Dark;
        let mut changed = false;
        // Only one segment, so its middle is the control's.
        click_on(|ui| {
            let r = segmented_control(ui, &mut look, &[(Look::Light, "Light")]);
            changed |= r.changed();
            r.rect
        });
        assert_eq!(look, Look::Light);
        assert!(changed);
    }
}
