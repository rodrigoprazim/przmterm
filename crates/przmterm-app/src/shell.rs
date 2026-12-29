//! The frame of the settings windows (PrzmTerm's Settings, and a session's
//! or folder's): a dimmed window behind, a side menu of pages, the page
//! (scrolling), and a footer that stays put with Save and Cancel. Changes
//! are a draft until Save; closing with changes asks first.

use eframe::egui::{self, Sense, Stroke, vec2};

use crate::theme::{
    CONTROL_HEIGHT, RADIUS_CONTROL, SPACE_4, SPACE_8, SPACE_12, SPACE_16, SPACE_24, caption_font,
    p, title_font,
};

/// The side menu's width; narrower in a narrow window.
pub const NAV_WIDTH: f32 = 200.0;
const NAV_WIDTH_NARROW: f32 = 150.0;
/// Under this width the side menu is the narrow one.
const NARROW: f32 = 640.0;
/// The window's size when it opens, and the smallest it gets.
const DEFAULT_SIZE: [f32; 2] = [880.0, 600.0];
const MIN_SIZE: [f32; 2] = [760.0, 520.0];

/// The size limits of a resizable window: at least `min`, but never more
/// than fits in the app's window less `margin`. A smallest size larger than
/// the largest would draw the title bar at one width and the content at
/// another; this keeps them the same however small the app's window gets.
pub fn fitting(
    ctx: &egui::Context,
    min: egui::Vec2,
    margin: egui::Vec2,
) -> (egui::Vec2, egui::Vec2) {
    let max = (ctx.content_rect().size() - margin).max(vec2(200.0, 150.0));
    (min.min(max), max)
}

/// What the footer shows.
pub struct Footer {
    /// Something differs from what is saved.
    pub dirty: bool,
    /// Fields whose value cannot be saved.
    pub errors: usize,
    /// The page shown has values *Restore defaults* can clear.
    pub can_restore: bool,
    /// Enter saves (not while a multi-line field or a pop-up has it).
    pub enter_saves: bool,
}

/// What was asked for this frame.
#[derive(Default)]
pub struct Asked {
    pub save: bool,
    /// Closed: with no changes, or after the changes were let go.
    pub cancel: bool,
    pub restore: bool,
}

/// A settings window's frame. Keeps whether the "discard?" question is up.
pub struct Shell {
    id: egui::Id,
    title: String,
    confirm_discard: bool,
    /// It was in front last frame too: a key that closed the window in
    /// front (Esc) is not taken again here.
    was_in_front: bool,
}

impl Shell {
    pub fn new(id: egui::Id, title: impl Into<String>) -> Self {
        Self {
            id: id.with("przm-shell"),
            title: title.into(),
            confirm_discard: false,
            was_in_front: true,
        }
    }

    /// Draws the window: `nav` fills the side menu, `page` the page.
    /// `in_front` is false while another dialog this one opened (the vault,
    /// a folder picker) is in front: then this one leaves the keyboard and
    /// the focus to it.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        footer: Footer,
        in_front: bool,
        nav: impl FnOnce(&mut egui::Ui),
        page: impl FnOnce(&mut egui::Ui),
    ) -> Asked {
        let mut asked = Asked::default();
        // Read before the fields draw: a text field with the keyboard eats
        // Esc and Enter.
        let popup = egui::Popup::is_any_open(ctx);
        let keys = in_front && self.was_in_front;
        self.was_in_front = in_front;
        let (enter, escape) = if keys && !popup {
            ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            })
        } else {
            (false, false)
        };
        let screen = ctx.content_rect();
        backdrop(ctx, self.id, screen);
        let mut open = true;
        let (min, max) = fitting(ctx, MIN_SIZE.into(), vec2(SPACE_24, SPACE_24));
        let window_id = crate::theme::reopen_id(ctx, self.id);
        // Resized by its edges in theme::hand_resize, not by egui.
        let size = crate::theme::hand_size(ctx, window_id, DEFAULT_SIZE.into(), min, max);
        let shown = egui::Window::new(crate::theme::window_title(ctx, self.title.clone()))
            .id(window_id)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size(size)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(screen.center())
            // While a window it opened is in front, a click here does not
            // bring this one over it.
            .interactable(in_front)
            .show(ctx, |ui| {
                let footer_height = CONTROL_HEIGHT + 2.0 * SPACE_12;
                let whole = ui.available_size();
                // What the footer leaves; the menu and the page scroll in it.
                let body = (whole.y - footer_height).max(60.0);
                let nav_width = if whole.x < NARROW {
                    NAV_WIDTH_NARROW
                } else {
                    NAV_WIDTH
                };
                ui.allocate_ui_with_layout(
                    vec2(whole.x, body),
                    egui::Layout::left_to_right(egui::Align::Min),
                    |ui| {
                        ui.set_min_size(vec2(whole.x, body));
                        // The side menu, on its own background.
                        let (nav_rect, _) =
                            ui.allocate_exact_size(vec2(nav_width, body), Sense::hover());
                        ui.painter()
                            .rect_filled(nav_rect, RADIUS_CONTROL, p().bg_sidebar);
                        let mut nav_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(nav_rect.shrink(SPACE_8))
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        nav_ui.style_mut().spacing.scroll = scroll_style();
                        egui::ScrollArea::vertical()
                            .id_salt(self.id.with("nav"))
                            .auto_shrink([false, false])
                            .show(&mut nav_ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                nav(ui);
                            });
                        ui.add_space(SPACE_16);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), body),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.style_mut().spacing.scroll = scroll_style();
                                // Sideways too, for fields wider than a
                                // narrow window.
                                egui::ScrollArea::both()
                                    .id_salt(self.id.with("page"))
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        crate::theme::follow_text_selection(ui, |ui| {
                                            ui.set_max_width(ui.available_width() - SPACE_8);
                                            page(ui);
                                            ui.add_space(SPACE_16);
                                        })
                                    });
                            },
                        );
                    },
                );
                // The footer, under a line, never scrolled away.
                let line = ui.available_rect_before_wrap();
                ui.painter().hline(
                    line.left()..=line.right(),
                    line.top(),
                    Stroke::new(1.0, p().border_subtle),
                );
                ui.add_space(SPACE_12);
                ui.horizontal(|ui| {
                    if footer.dirty {
                        ui.label(crate::icons::line(
                            crate::icons::Icon::Dot,
                            "Unsaved changes",
                            caption_font(),
                            p().text_secondary,
                        ));
                    }
                    if footer.errors > 0 {
                        let text = if footer.errors == 1 {
                            "1 field to fix".to_string()
                        } else {
                            format!("{} fields to fix", footer.errors)
                        };
                        ui.label(
                            egui::RichText::new(text)
                                .font(caption_font())
                                .color(p().danger_text),
                        );
                    }
                    if footer.can_restore
                        && ui
                            .link(egui::RichText::new("Restore defaults").font(caption_font()))
                            .on_hover_text(
                                "Clear this page's values: they come from above again \
                                 (folder, global settings or PrzmTerm's own)",
                            )
                            .clicked()
                    {
                        asked.restore = true;
                    }
                    // Right to left: Save is added first, so it ends up last.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_save = footer.dirty && footer.errors == 0;
                        let save = ui
                            .add_enabled_ui(can_save, |ui| {
                                crate::widgets::primary_button(ui, "Save")
                            })
                            .inner
                            .on_disabled_hover_text(if footer.errors > 0 {
                                "Fix the fields marked in red first"
                            } else {
                                "Nothing changed"
                            });
                        asked.save |= save.clicked();
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                            if footer.dirty {
                                self.confirm_discard = true;
                                ui.ctx().request_repaint();
                            } else {
                                asked.cancel = true;
                            }
                        }
                    });
                });
            });
        if in_front {
            crate::theme::hand_resize(ctx, window_id, shown.as_ref(), size, min, max);
        }
        if in_front && !self.confirm_discard {
            crate::widgets::keep_focus_in(ctx, shown.as_ref());
        }

        if self.confirm_discard {
            self.discard_question(ctx, escape, &mut asked);
        } else {
            if (escape || !open) && footer.dirty {
                self.confirm_discard = true;
                ctx.request_repaint();
            } else if escape || !open {
                asked.cancel = true;
            }
            if enter && footer.enter_saves && footer.dirty && footer.errors == 0 {
                asked.save = true;
            }
        }
        asked
    }

    /// "Discard the changes?", over the window.
    fn discard_question(&mut self, ctx: &egui::Context, escape: bool, asked: &mut Asked) {
        let mut keep = escape;
        egui::Modal::new(self.id.with("discard"))
            .frame(crate::theme::question_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(crate::theme::DIALOG_WIDTH);
                ui.label(
                    egui::RichText::new("Discard the changes?")
                        .font(crate::theme::section_font())
                        .color(p().text_primary),
                );
                ui.add_space(SPACE_4);
                ui.label("What was changed in this window is not saved.");
                ui.add_space(SPACE_12);
                // It throws the changes away: the keyboard starts on Keep
                // editing.
                match crate::widgets::question_buttons(
                    ui,
                    ("Discard", crate::widgets::Yes::Danger),
                    "Keep editing",
                    true,
                ) {
                    Some(true) => {
                        asked.cancel = true;
                        self.confirm_discard = false;
                    }
                    Some(false) => keep = true,
                    None => {}
                }
            });
        if keep {
            self.confirm_discard = false;
        }
    }
}

/// The window behind, dimmed; clicks there do nothing.
fn backdrop(ctx: &egui::Context, id: egui::Id, screen: egui::Rect) {
    egui::Area::new(id.with("backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        // Never raised by a click (it would cover the window); the window's
        // modal layer keeps the clicks from what is behind.
        .interactable(false)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
            ui.painter()
                .rect_filled(rect, 0, egui::Color32::from_black_alpha(p().backdrop));
        });
}

/// A heading in the side menu over a group of pages.
pub fn nav_group(ui: &mut egui::Ui, title: &str) {
    ui.add_space(SPACE_8);
    ui.label(
        egui::RichText::new(title.to_uppercase())
            .font(caption_font())
            .color(p().text_secondary),
    );
    ui.add_space(2.0);
}

/// A page in the side menu: chosen (a tint of the accent with a bar on its
/// left), under the pointer, or neither. `error`: a field on it needs
/// fixing (a red dot).
pub fn nav_item(ui: &mut egui::Ui, selected: bool, label: &str, error: bool) -> egui::Response {
    let pal = p();
    let height = CONTROL_HEIGHT + SPACE_4;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            // Like a CSS border-left: the tint square on the left, where a
            // bar the item's full height marks it.
            let [r, g, b, _] = pal.primary.to_array();
            let right = egui::CornerRadius {
                nw: 0,
                sw: 0,
                ne: RADIUS_CONTROL,
                se: RADIUS_CONTROL,
            };
            painter.rect_filled(
                rect,
                right,
                egui::Color32::from_rgba_unmultiplied(r, g, b, SELECTED_TINT),
            );
            let bar = egui::Rect::from_min_size(rect.left_top(), vec2(SELECTED_BAR, rect.height()));
            painter.rect_filled(bar, 0, pal.primary);
        } else if response.hovered() {
            painter.rect_filled(rect, RADIUS_CONTROL, pal.bg_hover);
        }
        let color = if selected || response.hovered() {
            pal.text_primary
        } else {
            pal.text_secondary
        };
        let galley = painter.layout_no_wrap(
            label.to_owned(),
            egui::TextStyle::Body.resolve(ui.style()),
            color,
        );
        painter.galley(
            egui::pos2(
                rect.left() + SPACE_12,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
        if error {
            let at = egui::Rect::from_center_size(
                egui::pos2(rect.right() - SPACE_12, rect.center().y),
                egui::vec2(12.0, 12.0),
            );
            crate::icons::draw_scaled(painter, crate::icons::Icon::Error, at, pal.danger, 0.85);
        }
    }
    crate::widgets::focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// How much of the accent tints the chosen page (about 12%), and the
/// width of the bar on its left.
const SELECTED_TINT: u8 = 31;
pub const SELECTED_BAR: f32 = 3.0;

/// Scroll bars that show while resting (a page can be longer than the
/// window), in the text's colour so they read on any background.
pub fn scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        foreground_color: true,
        dormant_handle_opacity: 0.3,
        active_handle_opacity: 0.5,
        interact_handle_opacity: 0.7,
        ..egui::style::ScrollStyle::solid()
    }
}

/// A page's title and the line about what it controls.
pub fn page_title(ui: &mut egui::Ui, title: &str, about: &str) {
    ui.label(
        egui::RichText::new(title)
            .font(title_font())
            .color(p().text_primary),
    );
    if !about.is_empty() {
        ui.label(egui::RichText::new(about).color(p().text_secondary));
    }
    ui.add_space(SPACE_4);
}
