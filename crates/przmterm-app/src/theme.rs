//! PrzmTerm's look: the colours, sizes and fonts of the interface, in the
//! spirit of today's editors (flat surfaces, thin borders, one blue
//! accent), dark or light. Every colour and measure of the interface comes
//! from here; the terminal's own colours belong to the sessions.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, IntoAtoms as _, Margin, Rect, Sense, Shadow,
    Stroke, pos2, vec2,
};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The interface's colours (its design tokens), one set for the dark look
/// and one for the light. Text colours keep a contrast of at least 4.5:1
/// on every background here, except `text_disabled`.
pub struct Palette {
    /// The window itself: the bars at the top and the bottom.
    pub bg_app: Color32,
    /// The session list and the tab strip.
    pub bg_sidebar: Color32,
    /// Dialogs, cards and the pop-ups of combo boxes and menus.
    pub bg_surface: Color32,
    /// Text fields, combo boxes, segmented controls and buttons.
    pub bg_input: Color32,
    /// A control or row under the pointer.
    pub bg_hover: Color32,
    /// A control being pressed.
    pub bg_pressed: Color32,
    /// A tab under the pointer, a shade off the tab strip.
    pub tab_hover: Color32,
    /// A selected row, item or text.
    pub selected: Color32,
    /// Lines between areas, and the borders of controls.
    pub border_subtle: Color32,
    /// The border of a control under the pointer.
    pub border_strong: Color32,
    pub text_primary: Color32,
    /// Descriptions and secondary labels.
    pub text_secondary: Color32,
    /// Placeholders and what cannot be used.
    pub text_disabled: Color32,
    /// The main button, selection and focus.
    pub primary: Color32,
    pub primary_hover: Color32,
    pub primary_active: Color32,
    /// The accent as text (links, what is running): lighter than
    /// `primary` in the dark look, so it reads.
    pub primary_text: Color32,
    /// Text and marks on `primary` and `danger_fill`.
    pub on_primary: Color32,
    /// Errors and destructive actions.
    pub danger: Color32,
    /// An error as text.
    pub danger_text: Color32,
    /// Connected, done.
    pub success: Color32,
    /// Warnings, reconnecting.
    pub warning: Color32,
    /// Text on `warning` and on the group colours.
    pub on_warning: Color32,
    /// `danger` deep enough to carry `on_primary` text (destructive
    /// buttons).
    pub danger_fill: Color32,
    /// `danger_fill` under the pointer and pressed (destructive buttons).
    pub danger_hover: Color32,
    pub danger_active: Color32,
    /// A folder in the session list with no colour of its own: the yellow
    /// of a file manager's folders, deeper in the light look to read on it.
    pub folder: Color32,
    /// A session being logged: the status bar's log button (with
    /// `on_primary` text) and the icon on its tab. Teal, not red: logging
    /// is a normal state, not an alarm. Readable (3:1 and more) on black,
    /// white and the tab strip of both looks.
    pub logging: Color32,
    /// What typing to every pane of a tab is marked with.
    pub broadcast: Color32,
    /// The pane in front's caption in a split tab, and its text.
    pub caption_active: Color32,
    pub caption_active_text: Color32,
    /// How dark the shadows under windows and menus are.
    pub shadow: u8,
    /// How dark the window gets behind a settings window.
    pub backdrop: u8,
}

pub const DARK: Palette = Palette {
    bg_app: rgb(0x12, 0x12, 0x14),
    bg_sidebar: rgb(0x18, 0x18, 0x1b),
    bg_surface: rgb(0x1f, 0x1f, 0x23),
    bg_input: rgb(0x27, 0x27, 0x2a),
    bg_hover: rgb(0x2e, 0x2e, 0x33),
    bg_pressed: rgb(0x36, 0x36, 0x3c),
    tab_hover: rgb(0x23, 0x23, 0x27),
    selected: rgb(0x1b, 0x2b, 0x4f),
    border_subtle: rgb(0x2a, 0x2a, 0x30),
    border_strong: rgb(0x3f, 0x3f, 0x46),
    text_primary: rgb(0xed, 0xed, 0xef),
    text_secondary: rgb(0xa1, 0xa1, 0xaa),
    text_disabled: rgb(0x71, 0x71, 0x7a),
    primary: rgb(0x25, 0x63, 0xeb),
    primary_hover: rgb(0x1d, 0x4e, 0xd8),
    primary_active: rgb(0x1e, 0x40, 0xaf),
    primary_text: rgb(0x60, 0xa5, 0xfa),
    on_primary: rgb(0xff, 0xff, 0xff),
    danger: rgb(0xef, 0x44, 0x44),
    danger_text: rgb(0xf8, 0x71, 0x71),
    success: rgb(0x22, 0xc5, 0x5e),
    warning: rgb(0xf5, 0x9e, 0x0b),
    on_warning: rgb(0x18, 0x18, 0x1b),
    danger_fill: rgb(0xb9, 0x1c, 0x1c),
    danger_hover: rgb(0x99, 0x1b, 0x1b),
    danger_active: rgb(0x7f, 0x1d, 0x1d),
    folder: rgb(0xe8, 0xa3, 0x3d),
    logging: rgb(0x0f, 0x76, 0x6e),
    broadcast: rgb(0x6e, 0xc8, 0xff),
    caption_active: rgb(0x1e, 0x3a, 0x8a),
    caption_active_text: rgb(0xdb, 0xea, 0xfe),
    shadow: 140,
    backdrop: 150,
};

/// The same tokens for the light look (the specification gives only the
/// dark ones): zinc greys, the same blue.
pub const LIGHT: Palette = Palette {
    bg_app: rgb(0xf4, 0xf4, 0xf5),
    bg_sidebar: rgb(0xfa, 0xfa, 0xfa),
    bg_surface: rgb(0xff, 0xff, 0xff),
    bg_input: rgb(0xff, 0xff, 0xff),
    bg_hover: rgb(0xe9, 0xe9, 0xec),
    bg_pressed: rgb(0xdc, 0xdc, 0xe0),
    tab_hover: rgb(0xef, 0xef, 0xf1),
    selected: rgb(0xd6, 0xe2, 0xfb),
    border_subtle: rgb(0xd4, 0xd4, 0xd8),
    border_strong: rgb(0xa1, 0xa1, 0xaa),
    text_primary: rgb(0x18, 0x18, 0x1b),
    text_secondary: rgb(0x52, 0x52, 0x5b),
    text_disabled: rgb(0xa1, 0xa1, 0xaa),
    primary: rgb(0x25, 0x63, 0xeb),
    primary_hover: rgb(0x1d, 0x4e, 0xd8),
    primary_active: rgb(0x1e, 0x40, 0xaf),
    primary_text: rgb(0x1d, 0x4e, 0xd8),
    on_primary: rgb(0xff, 0xff, 0xff),
    danger: rgb(0xdc, 0x26, 0x26),
    danger_text: rgb(0xb9, 0x1c, 0x1c),
    success: rgb(0x15, 0x80, 0x3d),
    warning: rgb(0xd9, 0x77, 0x06),
    on_warning: rgb(0x18, 0x18, 0x1b),
    danger_fill: rgb(0xb9, 0x1c, 0x1c),
    danger_hover: rgb(0x99, 0x1b, 0x1b),
    danger_active: rgb(0x7f, 0x1d, 0x1d),
    folder: rgb(0xb7, 0x79, 0x1f),
    logging: rgb(0x0f, 0x76, 0x6e),
    broadcast: rgb(0x00, 0x69, 0xaf),
    caption_active: rgb(0xd6, 0xe2, 0xfb),
    caption_active_text: rgb(0x1e, 0x3a, 0x8a),
    shadow: 45,
    backdrop: 90,
};

/// The colours tab groups take in turn, readable under `on_warning` text.
pub const GROUP_COLORS: [Color32; 6] = [
    rgb(90, 160, 240),
    rgb(110, 190, 110),
    rgb(230, 160, 60),
    rgb(200, 110, 200),
    rgb(90, 190, 190),
    rgb(220, 100, 100),
];

/// Spacing, on a scale of 4 points.
pub const SPACE_4: f32 = 4.0;
pub const SPACE_8: f32 = 8.0;
pub const SPACE_12: f32 = 12.0;
pub const SPACE_16: f32 = 16.0;
pub const SPACE_24: f32 = 24.0;

/// The height of a field, button, combo box or segmented control (kept as
/// it was: the interface is not made larger).
pub const CONTROL_HEIGHT: f32 = 24.0;
/// The corners of controls.
pub const RADIUS_CONTROL: u8 = 6;
/// The corners of a check box's square.
pub const RADIUS_MARK: u8 = 4;
/// The corners of windows, menus and pop-ups.
pub const RADIUS_WINDOW: u8 = 10;

/// Text sizes, in points (kept as they were).
pub const TEXT_TITLE: f32 = 17.0;
pub const TEXT_SECTION: f32 = 14.5;
pub const TEXT_HEADING: f32 = 13.5;
pub const TEXT_BODY: f32 = 13.0;
pub const TEXT_CAPTION: f32 = 11.5;
pub const TEXT_SMALL: f32 = 11.0;
pub const TEXT_MONO: f32 = 12.5;

/// A page's title (the settings pages).
pub fn title_font() -> FontId {
    FontId::new(TEXT_TITLE, semibold())
}

/// A section's title inside a page.
pub fn section_font() -> FontId {
    FontId::new(TEXT_SECTION, semibold())
}

/// Small print: progress, hints under a control.
pub fn caption_font() -> FontId {
    FontId::proportional(TEXT_CAPTION)
}

/// Whether the light look is the one shown (kept by [`sync`]).
static LIGHT_SHOWN: AtomicBool = AtomicBool::new(false);

/// The window was made to be seen through (Settings › Appearance), when
/// PrzmTerm started.
static SEE_THROUGH: AtomicBool = AtomicBool::new(false);
/// The background's alpha in the window drawn now (255: solid).
static BACKDROP: AtomicU8 = AtomicU8::new(u8::MAX);

/// Whether the window was made to be seen through: set once, before it is.
pub fn set_see_through(on: bool) {
    SEE_THROUGH.store(on, Ordering::Relaxed);
}

pub fn see_through() -> bool {
    SEE_THROUGH.load(Ordering::Relaxed)
}

/// The background's alpha for the window about to be drawn; solid unless
/// the window was made to be seen through.
pub fn set_backdrop(alpha: u8) {
    let alpha = if see_through() { alpha } else { u8::MAX };
    BACKDROP.store(alpha, Ordering::Relaxed);
}

/// `color` as a background the desktop shows through: the terminal's, the
/// tab strip's and the session list's. Text, menus and dialogs stay solid.
pub fn backdrop(color: Color32) -> Color32 {
    with_alpha(color, BACKDROP.load(Ordering::Relaxed))
}

/// `color` at `alpha`, multiplied by it as egui keeps colours and as every
/// compositor reads them (macOS's Core Animation too, though wgpu names
/// Metal's mode "post-multiplied").
fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    if alpha == u8::MAX {
        return color;
    }
    let [r, g, b, _] = color.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// The colours of the look shown now.
pub fn p() -> &'static Palette {
    if LIGHT_SHOWN.load(Ordering::Relaxed) {
        &LIGHT
    } else {
        &DARK
    }
}

/// Notes which look egui shows (it follows the system when asked to);
/// called every frame before drawing.
pub fn sync(ctx: &egui::Context) {
    LIGHT_SHOWN.store(ctx.theme() == egui::Theme::Light, Ordering::Relaxed);
}

/// Dark, light or as the system is.
pub fn set_look(ctx: &egui::Context, look: przmterm_session::preferences::Look) {
    use przmterm_session::preferences::Look;
    ctx.set_theme(match look {
        Look::Dark => egui::ThemePreference::Dark,
        Look::Light => egui::ThemePreference::Light,
        Look::System => egui::ThemePreference::System,
    });
    sync(ctx);
}

/// The family of the semibold interface font (titles).
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// The family of the medium interface font (buttons).
pub fn medium() -> FontFamily {
    FontFamily::Name("medium".into())
}

/// Puts Inter first for the interface text (egui's own fonts stay as
/// fallbacks for symbols), with its medium and semibold as families of
/// their own: egui makes no bold of its own.
pub fn add_fonts(fonts: &mut egui::FontDefinitions) {
    let faces: [(&str, &'static [u8]); 3] = [
        (
            "Inter",
            include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
        ),
        (
            "Inter-Medium",
            include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
        ),
        (
            "Inter-SemiBold",
            include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
        ),
    ];
    for (name, bytes) in faces {
        fonts
            .font_data
            .insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "Inter".into());
    let fallbacks: Vec<String> = proportional[1..].to_vec();
    for (family, face) in [(medium(), "Inter-Medium"), (semibold(), "Inter-SemiBold")] {
        let mut chain = vec![face.to_string()];
        chain.extend(fallbacks.iter().cloned());
        fonts.families.insert(family, chain);
    }
}

/// The strip the session tabs sit on: the tabs reach its bottom edge, so
/// the active one joins the terminal below.
pub fn tab_strip() -> egui::Frame {
    egui::Frame::new()
        .fill(backdrop(p().bg_sidebar))
        .inner_margin(Margin {
            left: 6,
            right: 6,
            top: 4,
            bottom: 0,
        })
}

/// The session list's panel.
pub fn sidebar(style: &egui::Style) -> egui::Frame {
    egui::Frame::side_top_panel(style).fill(backdrop(p().bg_sidebar))
}

/// The session list opened over the terminal (unpinned): never seen
/// through, or the terminal's text would show behind its own.
pub fn sidebar_solid(style: &egui::Style) -> egui::Frame {
    egui::Frame::side_top_panel(style).fill(p().bg_sidebar)
}

/// The width of a text field or list in a form, so their right edges line
/// up.
pub const FIELD_WIDTH: f32 = 280.0;

/// The column the controls of settings rows sit in: a field and the ↺ that
/// goes back to the inherited value.
pub const CONTROL_COLUMN: f32 = FIELD_WIDTH + 36.0;

/// The width of a combo box matching a field of [`FIELD_WIDTH`] (both
/// widths include the padding).
pub fn combo_width(_ui: &egui::Ui) -> f32 {
    FIELD_WIDTH
}

/// Combo boxes added to `ui` from now on look like text fields (sunken),
/// not like buttons; call it in the row that holds the combo box.
pub fn sunken_combos(ui: &mut egui::Ui) {
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.weak_bg_fill = p().bg_input;
    w.open.weak_bg_fill = p().bg_input;
}

/// A question window's title bar: always in the shade egui gives the
/// window in front, so that every question looks the same, whichever
/// window was in front before it opened.
pub fn question_title(ctx: &egui::Context) -> egui::Frame {
    let style = ctx.global_style();
    egui::Frame::window(&style).fill(style.visuals.widgets.open.weak_bg_fill)
}

/// A window title that sits in the middle of the title bar: egui centres
/// it between the left edge and the close button, so a blank as wide as
/// the button goes first. For windows with a close button.
pub fn window_title(ctx: &egui::Context, text: impl Into<String>) -> egui::Atoms<'static> {
    let side = ctx.fonts_mut(|f| f.row_height(&FontId::new(TEXT_HEADING, semibold())));
    (
        egui::Atom::custom(
            egui::IdSalt::new("przm-title-balance"),
            egui::vec2(side, side),
        ),
        text.into(),
    )
        .into_atoms()
}

/// A progress bar: `text` on the left and the percentage on the right in
/// small type, over a thin bar with square-ish ends (not egui's pill).
/// Without a `fraction` (size unknown) a short piece of bar slides along.
pub fn progress(
    ui: &mut egui::Ui,
    fraction: Option<f32>,
    text: &str,
    width: f32,
) -> egui::Response {
    const BAR: f32 = 4.0;
    const GAP: f32 = 3.0;
    let font = caption_font();
    let row = ui.fonts_mut(|f| f.row_height(&font));
    let (rect, response) = ui.allocate_exact_size(vec2(width, row + GAP + BAR), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let pal = p();
    let painter = ui.painter_at(rect.expand(1.0));
    let text_rect = Rect::from_min_size(rect.min, vec2(width, row));
    let percent = fraction.map(|f| format!("{:.0}%", (f.clamp(0.0, 1.0) * 100.0).floor()));
    let percent_width = percent.as_ref().map_or(0.0, |t| {
        let galley = painter.layout_no_wrap(t.clone(), font.clone(), pal.text_primary);
        let w = galley.size().x;
        painter.galley(
            pos2(
                text_rect.right() - w,
                text_rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            pal.text_primary,
        );
        w + 8.0
    });
    let label = painter.layout(
        text.to_owned(),
        font,
        pal.text_secondary,
        (width - percent_width).max(0.0),
    );
    painter.galley(
        pos2(
            text_rect.left(),
            text_rect.center().y - label.size().y / 2.0,
        ),
        label,
        pal.text_secondary,
    );

    let track = Rect::from_min_size(pos2(rect.left(), rect.bottom() - BAR), vec2(width, BAR));
    let radius = CornerRadius::same(1);
    painter.rect_filled(track, radius, pal.border_subtle);
    match fraction {
        Some(f) => {
            let filled = track.width() * f.clamp(0.0, 1.0);
            if filled > 0.0 {
                let bar = Rect::from_min_size(track.min, vec2(filled.max(2.0), BAR));
                painter.rect_filled(bar, radius, pal.primary);
            }
        }
        None => {
            // Size unknown: a quarter of the track sliding across.
            let t = ui.input(|i| i.time) as f32;
            let piece = track.width() / 4.0;
            let x = (t * 0.8).fract() * (track.width() + piece) - piece;
            let bar = Rect::from_min_max(
                pos2((track.left() + x).max(track.left()), track.top()),
                pos2(
                    (track.left() + x + piece).min(track.right()),
                    track.bottom(),
                ),
            );
            painter.rect_filled(bar, radius, pal.primary);
            ui.ctx().request_repaint();
        }
    }
    response
}

/// A menu's button: in a menu, a submenu with Lucide's chevron after its
/// text; elsewhere, a button that opens the menu.
pub fn menu_button<'a, R>(
    ui: &mut egui::Ui,
    atoms: impl egui::IntoAtoms<'a>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    if egui::containers::menu::is_in_menu(ui) {
        let button = egui::Button::new(atoms)
            .right_text(crate::icons::rich(crate::icons::Icon::ChevronRight));
        let (response, inner) =
            egui::containers::menu::SubMenuButton::from_button(button).ui(ui, add_contents);
        egui::InnerResponse::new(inner.map(|r| r.inner), response)
    } else {
        ui.menu_button(atoms, add_contents)
    }
}

/// A drop-down list with Lucide's chevron for its arrow.
pub fn combo<'a>(id_salt: impl egui::AsIdSalt) -> egui::ComboBox<'a> {
    egui::ComboBox::from_id_salt(id_salt).icon(crate::icons::combo_arrow)
}

/// A folder or section that opens and closes, with Lucide's chevron:
/// `header` beside the arrow, `body` under it, indented, while open.
/// Returns the header's inner and its row's response, and whether the body
/// was shown.
pub fn tree_node<H>(
    mut state: egui::collapsing_header::CollapsingState,
    ui: &mut egui::Ui,
    header: impl FnOnce(&mut egui::Ui) -> H,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::InnerResponse<H> {
    let row = ui.horizontal(|ui| {
        let gap = ui.spacing().item_spacing;
        // The arrow takes the indent's width, as egui's own does.
        ui.spacing_mut().item_spacing.x = 0.0;
        state.show_toggle_button(ui, crate::icons::toggle_arrow);
        ui.spacing_mut().item_spacing = gap;
        header(ui)
    });
    state.show_body_indented(&row.response, ui, body);
    row
}

/// Menus: rows close together and wide enough for their longest entries.
/// Called first thing in every menu and submenu.
pub fn menu(ui: &mut egui::Ui) {
    ui.set_min_width(MENU_WIDTH);
    ui.spacing_mut().item_spacing.y = 1.0;
}

/// The narrowest a menu gets.
pub const MENU_WIDTH: f32 = 230.0;

/// A short menu of short entries (a session's or a button's right-click
/// menu): half as wide, still growing for a longer entry.
pub fn compact_menu(ui: &mut egui::Ui) {
    ui.set_min_width(MENU_WIDTH / 2.0);
    ui.spacing_mut().item_spacing.y = 1.0;
}

/// A submenu of a word or two per entry (*SFTP*, *SCP*): half as wide as
/// a compact menu, still growing for a longer entry.
pub fn tiny_menu(ui: &mut egui::Ui) {
    ui.set_min_width(MENU_WIDTH / 4.0);
    ui.spacing_mut().item_spacing.y = 1.0;
}

/// A check box: a rounded square, filled with the accent and a white tick
/// when checked. Toggles `checked` when clicked.
pub fn checkbox(
    ui: &mut egui::Ui,
    checked: &mut bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    checkbox_some(ui, checked, false, text)
}

/// A box for several things at once (a folder's sessions): ticked when all
/// are, a dash when only `some` are; a click on the dash ticks them all.
pub fn checkbox_some(
    ui: &mut egui::Ui,
    checked: &mut bool,
    some: bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    let mixed = some && !*checked;
    let response = mark_and_text(
        ui,
        text,
        |painter, rect, on, hovered| {
            let square = egui::Rect::from_center_size(rect.center(), egui::vec2(15.0, 15.0));
            if on {
                painter.rect_filled(square, RADIUS_MARK, p().primary);
                crate::icons::draw_scaled(
                    painter,
                    crate::icons::Icon::Check,
                    square,
                    p().on_primary,
                    0.85,
                );
            } else if mixed {
                painter.rect_filled(square, RADIUS_MARK, p().primary);
                let c = square.center();
                painter.line_segment(
                    [c - egui::vec2(4.0, 0.0), c + egui::vec2(4.0, 0.0)],
                    Stroke::new(2.0, p().on_primary),
                );
            } else {
                painter.rect_filled(square, RADIUS_MARK, p().bg_input);
                let border = if hovered {
                    p().text_secondary
                } else {
                    p().text_disabled
                };
                painter.rect_stroke(
                    square,
                    RADIUS_MARK,
                    Stroke::new(1.0, border),
                    egui::StrokeKind::Inside,
                );
            }
        },
        *checked,
    );
    let mut response = response;
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    response
}

/// A radio button: a circle, filled with the accent and a white dot when
/// chosen. Returns its response (clicked: choose it).
pub fn radio(ui: &mut egui::Ui, chosen: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    mark_and_text(
        ui,
        text,
        |painter, rect, on, hovered| {
            let c = rect.center();
            if on {
                painter.circle_filled(c, 7.5, p().primary);
                painter.circle_filled(c, 3.0, p().on_primary);
            } else {
                painter.circle_filled(c, 7.5, p().bg_input);
                let border = if hovered {
                    p().text_secondary
                } else {
                    p().text_disabled
                };
                painter.circle_stroke(c, 7.0, Stroke::new(1.0, border));
            }
        },
        chosen,
    )
}

/// A mark (box or circle, drawn by `paint` in a 16-point square) followed
/// by `text`, clickable as a whole.
fn mark_and_text(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    paint: impl FnOnce(&egui::Painter, egui::Rect, bool, bool),
    on: bool,
) -> egui::Response {
    let text: egui::WidgetText = text.into();
    let full = text.text().to_string();
    let mark = 16.0;
    // In a `Truncate` style (lists of names a long one must not widen):
    // cut to the room there is ("…", the whole text on hover). Otherwise
    // whole, as a grid measures its columns by it.
    let (mode, room) = if ui.style().wrap_mode == Some(egui::TextWrapMode::Truncate) {
        (
            egui::TextWrapMode::Truncate,
            (ui.available_width() - mark - 7.0).max(24.0),
        )
    } else {
        (egui::TextWrapMode::Extend, f32::INFINITY)
    };
    let galley = text.into_galley(ui, Some(mode), room, egui::TextStyle::Body);
    let gap = if galley.size().x > 0.0 { 7.0 } else { 0.0 };
    let cut = galley.elided;
    let size = egui::vec2(mark + gap + galley.size().x, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let mark_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.center().y - mark / 2.0),
            egui::vec2(mark, mark),
        );
        paint(ui.painter(), mark_rect, on, response.hovered());
        if response.has_focus() {
            crate::widgets::ring_painter(ui).rect_stroke(
                mark_rect.expand(2.0),
                RADIUS_MARK + 2,
                Stroke::new(1.5, p().primary_text),
                egui::StrokeKind::Outside,
            );
        }
        let color = p().text_primary;
        ui.painter().galley(
            egui::pos2(
                mark_rect.right() + gap,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if cut {
        response.on_hover_text(full)
    } else {
        response
    }
}

/// Sets the interface's colours, sizes and spacing, for both looks, and
/// shows `look`.
pub fn apply(ctx: &egui::Context, look: przmterm_session::preferences::Look) {
    ctx.style_mut_of(egui::Theme::Dark, |style| style_with(style, &DARK, true));
    ctx.style_mut_of(egui::Theme::Light, |style| style_with(style, &LIGHT, false));
    set_look(ctx, look);
}

fn style_with(style: &mut egui::Style, pal: &Palette, dark: bool) {
    {
        use egui::TextStyle;
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(TEXT_SMALL)),
            (TextStyle::Body, FontId::proportional(TEXT_BODY)),
            (TextStyle::Button, FontId::new(TEXT_BODY, medium())),
            (TextStyle::Monospace, FontId::monospace(TEXT_MONO)),
            (TextStyle::Heading, FontId::new(TEXT_HEADING, semibold())),
        ]
        .into();

        let spacing = &mut style.spacing;
        spacing.item_spacing = egui::vec2(SPACE_8, 6.0);
        spacing.button_padding = egui::vec2(10.0, SPACE_4);
        spacing.interact_size = egui::vec2(36.0, CONTROL_HEIGHT);
        // The title bar takes the top and bottom: kept low. Inter's capitals
        // sit above the middle of its line, so the top gets a little more.
        spacing.window_margin = Margin {
            left: 14,
            right: 14,
            top: 9,
            bottom: 8,
        };
        spacing.menu_margin = Margin::same(5);
        spacing.indent = SPACE_16;
        spacing.icon_width = 14.0;
        spacing.icon_width_inner = 8.0;

        let v = &mut style.visuals;
        v.dark_mode = dark;
        v.override_text_color = None;
        // Hints in fields show inherited values: secondary text, which
        // reads, rather than the disabled colour.
        v.weak_text_color = Some(pal.text_secondary);
        v.error_fg_color = pal.danger_text;
        v.warn_fg_color = pal.warning;
        v.panel_fill = pal.bg_app;
        v.window_fill = pal.bg_surface;
        v.window_stroke = Stroke::new(1.0, pal.border_subtle);
        v.window_corner_radius = CornerRadius::same(RADIUS_WINDOW);
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(pal.shadow),
        };
        v.popup_shadow = Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(pal.shadow.saturating_sub(20)),
        };
        v.menu_corner_radius = CornerRadius::same(RADIUS_WINDOW);
        v.extreme_bg_color = pal.bg_input;
        v.text_edit_bg_color = Some(pal.bg_input);
        v.faint_bg_color = pal.bg_surface;
        v.code.bg_color = pal.bg_input;
        v.hyperlink_color = pal.primary_text;
        v.selection.bg_fill = pal.selected;
        v.selection.stroke = Stroke::new(1.0, pal.primary_text);
        v.grid.striped = false;
        v.table.striped = false;
        v.indent_has_left_vline = false;
        v.collapsing_header_frame = false;

        let radius = CornerRadius::same(RADIUS_CONTROL);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = pal.bg_app;
        w.noninteractive.weak_bg_fill = pal.bg_app;
        w.noninteractive.bg_stroke = Stroke::new(1.0, pal.border_subtle);
        w.noninteractive.fg_stroke = Stroke::new(1.0, pal.text_primary);
        w.noninteractive.corner_radius = radius;

        w.inactive.bg_fill = pal.bg_input;
        w.inactive.weak_bg_fill = pal.bg_input;
        w.inactive.bg_stroke = Stroke::new(1.0, pal.border_subtle);
        w.inactive.fg_stroke = Stroke::new(1.0, pal.text_primary);
        w.inactive.corner_radius = radius;
        w.inactive.expansion = 0.0;

        w.hovered.bg_fill = pal.bg_hover;
        w.hovered.weak_bg_fill = pal.bg_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, pal.border_strong);
        w.hovered.fg_stroke = Stroke::new(1.5, pal.text_primary);
        w.hovered.corner_radius = radius;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = pal.bg_pressed;
        w.active.weak_bg_fill = pal.bg_pressed;
        w.active.bg_stroke = Stroke::new(1.0, pal.primary);
        w.active.fg_stroke = Stroke::new(1.5, pal.text_primary);
        w.active.corner_radius = radius;
        w.active.expansion = 0.0;

        w.open.bg_fill = pal.bg_hover;
        w.open.weak_bg_fill = pal.bg_hover;
        w.open.bg_stroke = Stroke::new(1.0, pal.border_subtle);
        w.open.fg_stroke = Stroke::new(1.0, pal.text_primary);
        w.open.corner_radius = radius;
    }
}

/// The frame of a question over a window (discard the changes?).
pub fn question_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::window(&ctx.global_style())
        .inner_margin(Margin::same(SPACE_16 as i8))
        .corner_radius(RADIUS_WINDOW)
}

/// The width of a small dialog's content (a name, a password): its text
/// fields reach the dialog's edge and longer messages wrap inside it.
pub const DIALOG_WIDTH: f32 = 360.0;

/// The colours of folders, sessions and scripts in the side panel: the
/// buttons' own. An open session shows it with a plug after its name, not
/// with its icon's colour, so green is free to be a colour.
pub const LIST_COLORS: [(&str, &str); 8] = BUTTON_COLORS;

/// The colours of the button bar's buttons, by name: a button's fill says
/// nothing about a session's state, so green and red are among them.
pub const BUTTON_COLORS: [(&str, &str); 8] = [
    ("Red", "#e5534b"),
    ("Orange", "#e0823d"),
    ("Yellow", "#c9a227"),
    ("Green", "#46a758"),
    ("Teal", "#2ea5a0"),
    ("Blue", "#4a8fe0"),
    ("Purple", "#9b6ee6"),
    ("Pink", "#d6609f"),
];

/// A folder's colour from its `#rrggbb`.
pub fn folder_color(hex: Option<&str>) -> Option<Color32> {
    let [r, g, b] = przmterm_session::parse_color(hex?)?;
    Some(Color32::from_rgb(r, g, b))
}

/// A row of colour swatches of `palette`, "none" first; returns the one
/// clicked: `Some(None)` for none, `Some(Some(hex))` for a colour.
pub fn color_swatches(
    ui: &mut egui::Ui,
    palette: &[(&str, &str)],
    current: Option<&str>,
) -> Option<Option<String>> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let none = std::iter::once(("None", None));
        let colors = palette.iter().map(|(name, hex)| (*name, Some(*hex)));
        for (name, hex) in none.chain(colors) {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
            let selected = current.map(str::to_ascii_lowercase) == hex.map(str::to_string);
            let painter = ui.painter();
            let center = rect.center();
            match hex.and_then(|h| folder_color(Some(h))) {
                Some(color) => {
                    painter.circle_filled(center, 7.0, color);
                }
                None => {
                    // No colour.
                    crate::icons::draw(
                        painter,
                        crate::icons::Icon::NoColor,
                        rect,
                        p().text_secondary,
                    );
                }
            }
            if selected || response.hovered() {
                let ring = if selected {
                    p().text_primary
                } else {
                    p().text_secondary
                };
                painter.circle_stroke(center, 9.5, Stroke::new(1.5, ring));
            }
            if response.on_hover_text(name).clicked() {
                picked = Some(hex.map(str::to_string));
            }
        }
    });
    picked
}

/// A scroll bar that is seen before it is touched, quietly: beside the
/// content (not over it), thin, its handle a grey that shows at rest
/// without standing out, so a list with more below says so. A solid bar
/// takes the controls' colours: [`quiet_scroll_area`] gives it its greys.
pub fn quiet_scroll() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        foreground_color: false,
        bar_width: 6.0,
        handle_min_length: 24.0,
        bar_inner_margin: 4.0,
        bar_outer_margin: 2.0,
        ..egui::style::ScrollStyle::solid()
    }
}

/// [`quiet_scroll`], thinner and over the contents, for a card whose own
/// margins hold the bar (a release's notes, the paste window): no strip
/// is kept for it, the text runs on under it to the card's edge. Always
/// shown, it widens a little under the pointer.
pub fn thin_scroll() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        floating: true,
        floating_allocated_width: 0.0,
        floating_width: 4.0,
        bar_width: 6.0,
        bar_inner_margin: 0.0,
        bar_outer_margin: 0.0,
        // Long enough to read as a handle over a very long text.
        handle_min_length: 40.0,
        dormant_handle_opacity: 1.0,
        active_handle_opacity: 1.0,
        interact_handle_opacity: 1.0,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.0,
        ..quiet_scroll()
    }
}

/// `area` with the [`quiet_scroll`] bar: its handle in greys, the contents
/// keeping the usual colours of their controls. Text selected with the
/// mouse in it follows the pointer past its edges
/// ([`follow_text_selection`]).
pub fn quiet_scroll_area<R>(
    ui: &mut egui::Ui,
    area: egui::ScrollArea,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    quiet_scroll_area_with(ui, area, quiet_scroll(), None, contents)
}

/// [`quiet_scroll_area`] with the bar sized by `style`. With `fade`
/// (a height and the colour behind), the contents fade out at the bottom
/// while there is more below, under the bars (which may lie over them).
pub fn quiet_scroll_area_with<R>(
    ui: &mut egui::Ui,
    area: egui::ScrollArea,
    style: egui::style::ScrollStyle,
    fade: Option<(f32, egui::Color32)>,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    ui.scope(|ui| {
        let visuals = quiet_bars(ui, style);
        area.show(ui, |ui| {
            *ui.visuals_mut() = visuals;
            let view = ui.clip_rect();
            let inner = follow_text_selection(ui, contents);
            fade_more_below(ui, view, fade);
            inner
        })
    })
    .inner
}

/// Fades the bottom of `view` (a scroll area's clip, seen from its
/// contents) when the contents go on below it, ending in a solid strip
/// where a bar lying over them is drawn. Painted with them, so the scroll
/// bars stay above the fade.
fn fade_more_below(ui: &egui::Ui, view: egui::Rect, fade: Option<(f32, egui::Color32)>) {
    let Some((height, bg)) = fade else {
        return;
    };
    if ui.min_rect().bottom() <= view.bottom() + 1.0 {
        return;
    }
    // A scroll area clips only the ways it scrolls: across a vertical one,
    // the clip is its parent's, wider than the area.
    let mut view = view;
    view.set_left(view.left().max(ui.max_rect().left()));
    view.set_right(view.right().min(ui.max_rect().right()));
    let painter = ui.painter().with_clip_rect(view);
    let strip = 6.0;
    let mut faded = view;
    faded.set_bottom(view.bottom() - strip);
    fade_bottom(&painter, faded, height - strip, bg);
    // A point past the bottom too: a text box draws its text a little
    // past the clip it is given.
    let mut solid = view;
    solid.set_top(faded.bottom());
    solid.set_bottom(view.bottom() + 1.0);
    ui.painter()
        .with_clip_rect(solid)
        .rect_filled(solid, 0.0, bg);
}

/// Fades the bottom `height` points of `rect` into `bg`: what is cut there
/// goes out softly, saying there is more below.
pub fn fade_bottom(painter: &egui::Painter, rect: egui::Rect, height: f32, bg: egui::Color32) {
    let top = (rect.bottom() - height).max(rect.top());
    let mut mesh = egui::Mesh::default();
    let clear = egui::Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 0);
    mesh.colored_vertex(egui::pos2(rect.left(), top), clear);
    mesh.colored_vertex(egui::pos2(rect.right(), top), clear);
    mesh.colored_vertex(egui::pos2(rect.right(), rect.bottom()), bg);
    mesh.colored_vertex(egui::pos2(rect.left(), rect.bottom()), bg);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// Sets `ui`'s scroll bars as [`quiet_scroll_area`] has them, `style` wide:
/// the handle in greys and no track under it (the field behind the bar
/// stays the colour of what it lies on). Gives the visuals before, for
/// the contents.
fn quiet_bars(ui: &mut egui::Ui, style: egui::style::ScrollStyle) -> egui::Visuals {
    let pal = p();
    let visuals = ui.visuals().clone();
    ui.spacing_mut().scroll = style;
    let v = ui.visuals_mut();
    // egui fills a solid bar's whole length with this colour.
    v.extreme_bg_color = egui::Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = pal.border_strong;
    v.widgets.hovered.bg_fill = pal.text_disabled;
    v.widgets.active.bg_fill = pal.text_secondary;
    visuals
}

/// [`quiet_scroll_area_with`] drawing only the rows in view: `rows` is
/// the rows' height and their number, `contents` gets the range in view.
pub fn quiet_scroll_rows_with<R>(
    ui: &mut egui::Ui,
    area: egui::ScrollArea,
    style: egui::style::ScrollStyle,
    fade: Option<(f32, egui::Color32)>,
    (row_height, total): (f32, usize),
    contents: impl FnOnce(&mut egui::Ui, std::ops::Range<usize>) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    ui.scope(|ui| {
        let visuals = quiet_bars(ui, style);
        area.show_rows(ui, row_height, total, |ui, range| {
            *ui.visuals_mut() = visuals;
            let view = ui.clip_rect();
            let inner = contents(ui, range);
            fade_more_below(ui, view, fade);
            inner
        })
    })
    .inner
}

/// Text selected with the mouse in a scroll area, `contents` being what
/// goes in it, follows the pointer past the top or the bottom: the area
/// scrolls that way, faster the further past, and the selection runs on
/// with it.
///
/// egui only selects in texts in view, and lets a selection go when its
/// start scrolls out; while a selection made here lasts (until a press
/// somewhere else), every text of the area counts as in view (painted,
/// still, only inside it).
pub fn follow_text_selection<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let view = ui.clip_rect();
    let mine = ui.scope_id().with("follow-text-selection");
    let (down, pressed, here) = ui.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.any_pressed(),
            i.pointer.press_origin().is_some_and(|at| view.contains(at)),
        )
    });
    let selection = ui
        .ctx()
        .with_plugin(|s: &mut egui::text_selection::LabelSelectionState| s.has_selection())
        .unwrap_or(false);
    let was = ui.data(|d| d.get_temp::<bool>(mine).unwrap_or(false));
    let selecting = selection && ((down && here) || (was && !(pressed && !here)));
    if selecting != was {
        ui.data_mut(|d| d.insert_temp(mine, selecting));
    }
    if !selecting {
        return contents(ui);
    }
    let layer = ui.layer_id();
    let first = ui
        .ctx()
        .graphics_mut(|g| g.get(layer).map(|list| list.next_idx().0))
        .unwrap_or(0);
    ui.set_clip_rect(egui::Rect::from_x_y_ranges(
        view.x_range(),
        egui::Rangef::EVERYTHING,
    ));
    let inner = contents(ui);
    ui.set_clip_rect(view);
    ui.ctx().graphics_mut(|g| {
        if let Some(list) = g.get_mut(layer) {
            for i in first..list.next_idx().0 {
                list.mutate_shape(egui::layers::ShapeIdx(i), |shape| {
                    shape.clip_rect = shape.clip_rect.intersect(view);
                });
            }
        }
    });
    if down
        && here
        && let Some(pointer) = ui.input(|i| i.pointer.latest_pos())
    {
        let step = crate::scripteditor::edge_scroll(pointer, view, ui.input(|i| i.stable_dt)).y;
        if step != 0.0 {
            ui.scroll_with_delta_animation(
                egui::vec2(0.0, -step),
                egui::style::ScrollAnimation::none(),
            );
            ui.ctx().request_repaint();
        }
    }
    inner
}

/// `want` points, or less when PrzmTerm's window is too narrow for it: the
/// width a dialog's content sets itself to.
pub fn dialog_width(ui: &egui::Ui, want: f32) -> f32 {
    want.min(ui.ctx().content_rect().width() - 48.0).max(120.0)
}

/// Keeps a dialog inside PrzmTerm's window however small it gets: never
/// larger than it (less a margin); text wraps to its width, and what is too
/// tall scrolls, so the title bar and the buttons stay in reach.
pub trait FitScreen {
    /// `show`, inside PrzmTerm's window.
    fn show_fit<R>(
        self,
        ctx: &egui::Context,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> Option<egui::InnerResponse<Option<R>>>;
}

impl FitScreen for egui::Window<'_> {
    fn show_fit<R>(
        self,
        ctx: &egui::Context,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> Option<egui::InnerResponse<Option<R>>> {
        let room = ctx.content_rect().size() - egui::vec2(16.0, 16.0);
        // The title bar and the window's margins take this much.
        const CHROME: f32 = 56.0;
        let shown = self.max_width(room.x).max_height(room.y).show(ctx, |ui| {
            // As tall as what it holds (egui's own window scrolling
            // never shrinks back), up to what PrzmTerm's window leaves.
            // When what it holds is taller than the window offers (a window
            // shrunk with PrzmTerm's, then made larger), it asks for that
            // room, so the window grows back.
            let tallest = (room.y - CHROME).max(60.0);
            egui::ScrollArea::vertical()
                .id_salt("fit-screen")
                .max_height(tallest)
                .min_scrolled_height(tallest)
                .auto_shrink([true, true])
                .show(ui, |ui| follow_text_selection(ui, add))
                .inner
        });
        keep_placed(ctx, shown.as_ref());
        shown
    }
}

/// The id a resizable window is shown under: a new one each time it opens,
/// so a window reopened after being moved or resized comes back in the
/// middle at its default size, as the first time. Called on each pass the
/// window is shown, before showing it.
pub fn reopen_id(ctx: &egui::Context, base: egui::Id) -> egui::Id {
    let frame = ctx.cumulative_frame_nr();
    let key = base.with("przm-opened");
    let opening = ctx.data_mut(|d| {
        // (the last frame it was shown, how many times it opened)
        let (last, opened) = d.get_temp::<(u64, u64)>(key).unwrap_or((frame, 0));
        let opened = if last.saturating_add(1) < frame {
            opened + 1
        } else {
            opened
        };
        d.insert_temp(key, (frame, opened));
        opened
    });
    base.with(("opened", opening))
}

/// Whether PrzmTerm's window changed size since `key` last looked (not on
/// the first look).
fn app_resized(ctx: &egui::Context, key: egui::Id) -> bool {
    let now = ctx.content_rect().size();
    ctx.data_mut(|d| {
        let before = d.get_temp::<egui::Vec2>(key);
        d.insert_temp(key, now);
        before.is_some_and(|b| b != now)
    })
}

/// The size a window resized by its edges has now: its `default` until it
/// is resized, and again whenever PrzmTerm's window changes size, kept
/// within `min`..`max`. The window is shown with
/// `.resizable(false).fixed_size(size)` and [`hand_resize`] after it.
pub fn hand_size(
    ctx: &egui::Context,
    id: egui::Id,
    default: egui::Vec2,
    min: egui::Vec2,
    max: egui::Vec2,
) -> egui::Vec2 {
    let app = ctx.content_rect().size();
    let key = id.with("przm-hand-size");
    // Made for another size of PrzmTerm's window: forgotten for good, so
    // the window does not take it back when PrzmTerm returns to that size.
    let size = ctx.data_mut(|d| match d.get_temp::<(egui::Vec2, egui::Vec2)>(key) {
        Some((size, for_app)) if for_app == app => Some(size),
        Some(_) => {
            d.remove::<(egui::Vec2, egui::Vec2)>(key);
            None
        }
        None => None,
    });
    size.unwrap_or(default).max(min).min(max)
}

/// Resizing a window by its edges and corners, done here and not by egui:
/// egui works the size out again from the drawn window on every drag and
/// loses a few points each time (a click that moves a little shrinks the
/// window), and pulling the left or top edge past the smallest size moves
/// the window instead. Here the size comes from where the drag started,
/// within `min`..`max`, and the opposite edge stays where it is. `size` is
/// what [`hand_size`] gave for this pass; called after the window is shown
/// (it also keeps the window placed, as [`keep_placed`]).
pub fn hand_resize<R>(
    ctx: &egui::Context,
    id: egui::Id,
    shown: Option<&egui::InnerResponse<Option<R>>>,
    size: egui::Vec2,
    min: egui::Vec2,
    max: egui::Vec2,
) {
    use egui::{CursorIcon, Rect, Sense, pos2, vec2};
    keep_placed(ctx, shown);
    // Folded to its title bar, it has no size to change.
    let Some(shown) = shown.filter(|s| s.inner.is_some()) else {
        return;
    };
    let rect = shown.response.rect;
    let layer = shown.response.layer_id;
    let style = ctx.global_style();
    let side = style.interaction.resize_grab_radius_side;
    let corner = style.interaction.resize_grab_radius_corner;
    // The edges light up only where they are straight: past the rounded
    // corners a straight line would look laid over the window.
    let round = f32::from(style.visuals.window_corner_radius.nw);
    let ui = egui::Ui::new(
        ctx.clone(),
        id.with("przm-edges"),
        egui::UiBuilder::new()
            .layer_id(layer)
            .max_rect(rect.expand(side)),
    );
    // Which way each grip moves the edges: -1 the left or top, 1 the right
    // or bottom, 0 neither.
    let (l, r, t, b) = (rect.left(), rect.right(), rect.top(), rect.bottom());
    let at = |x: f32, y: f32| Rect::from_center_size(pos2(x, y), egui::Vec2::splat(corner));
    let grips = [
        (
            -1,
            0,
            Rect::from_min_max(pos2(l - side, t + corner), pos2(l + side, b - corner)),
            CursorIcon::ResizeHorizontal,
        ),
        (
            1,
            0,
            Rect::from_min_max(pos2(r - side, t + corner), pos2(r + side, b - corner)),
            CursorIcon::ResizeHorizontal,
        ),
        (
            0,
            -1,
            Rect::from_min_max(pos2(l + corner, t - side), pos2(r - corner, t + side)),
            CursorIcon::ResizeVertical,
        ),
        (
            0,
            1,
            Rect::from_min_max(pos2(l + corner, b - side), pos2(r - corner, b + side)),
            CursorIcon::ResizeVertical,
        ),
        (-1, -1, at(l, t), CursorIcon::ResizeNwSe),
        (1, 1, at(r, b), CursorIcon::ResizeNwSe),
        (1, -1, at(r, t), CursorIcon::ResizeNeSw),
        (-1, 1, at(l, b), CursorIcon::ResizeNeSw),
    ];
    let start_key = id.with("przm-hand-start");
    for (sx, sy, zone, cursor) in grips {
        let grip = ui.interact(zone, id.with(("przm-grip", sx, sy)), Sense::drag());
        if !(grip.hovered() || grip.dragged()) {
            continue;
        }
        ctx.set_cursor_icon(cursor);
        let stroke = if grip.dragged() {
            ui.visuals().widgets.active.bg_stroke
        } else {
            ui.visuals().widgets.hovered.bg_stroke
        };
        // A side lights up along its straight part; a corner, a short
        // stretch of both sides next to the rounding.
        let reach = if sx != 0 && sy != 0 {
            round + 16.0
        } else {
            f32::INFINITY
        };
        let painter = ui.painter();
        if sx != 0 {
            let x = if sx < 0 { l } else { r };
            let (top, bottom) = (t + round, b - round);
            let ys = match sy {
                -1 => top..=(top + reach - round).min(bottom),
                1 => (bottom - reach + round).max(top)..=bottom,
                _ => top..=bottom,
            };
            painter.vline(x, ys, stroke);
        }
        if sy != 0 {
            let y = if sy < 0 { t } else { b };
            let (left, right) = (l + round, r - round);
            let xs = match sx {
                -1 => left..=(left + reach - round).min(right),
                1 => (right - reach + round).max(left)..=right,
                _ => left..=right,
            };
            painter.hline(xs, y, stroke);
        }
        if grip.drag_started() {
            // The drawn window can be a little larger than the size asked
            // for (its frame); that difference is kept as it is.
            let start = (size, rect.center(), rect.size() - size);
            ctx.data_mut(|d| d.insert_temp(start_key, start));
        }
        if !grip.dragged() {
            continue;
        }
        let start = ctx.data(|d| d.get_temp::<(egui::Vec2, egui::Pos2, egui::Vec2)>(start_key));
        let delta = ctx.input(|i| i.pointer.total_drag_delta());
        let (Some((size0, center0, frame)), Some(delta)) = (start, delta) else {
            continue;
        };
        let want = vec2(size0.x + sx as f32 * delta.x, size0.y + sy as f32 * delta.y);
        // The edge pulled stops at PrzmTerm's window: past it egui would
        // push the window back in, and the opposite edge would stretch.
        let drawn0 = Rect::from_center_size(center0, size0 + frame);
        let room = ctx.content_rect();
        let reach = vec2(
            match sx {
                -1 => drawn0.right() - room.left(),
                1 => room.right() - drawn0.left(),
                _ => f32::INFINITY,
            },
            match sy {
                -1 => drawn0.bottom() - room.top(),
                1 => room.bottom() - drawn0.top(),
                _ => f32::INFINITY,
            },
        ) - frame;
        let new_size = want.min(reach).max(min).min(max);
        let change = new_size - size0;
        // The opposite edge stays: the middle moves half the change.
        let center = center0 + vec2(sx as f32 * change.x, sy as f32 * change.y) * 0.5;
        let app = ctx.content_rect().size();
        ctx.data_mut(|d| d.insert_temp(id.with("przm-hand-size"), (new_size, app)));
        if let Some(mut state) = egui::AreaState::load(ctx, layer.id) {
            let drawn = new_size + frame;
            state.size = Some(drawn);
            state.set_left_top_pos(center - drawn * 0.5);
            ctx.memory_mut(|m| m.areas_mut().set_state(layer, state));
        }
        ctx.request_repaint();
    }
}

/// Escape was pressed to close a window: not to close a list or menu open
/// in it, which Escape closes first. Ask before the window is drawn.
pub fn escape_closes(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !egui::Popup::is_any_open(ctx)
}

/// Keeps a window where it starts (in the middle): when it reopens after
/// being moved, and while PrzmTerm's window changes size, it forgets the
/// place it had and the pass is drawn again from its default position.
/// The pass drawn again is never shown, so nothing blinks, and nothing is
/// laid out afresh (egui's first, unseen frame of a new window). Called
/// after the window is shown, with what it returned.
pub fn keep_placed<R>(ctx: &egui::Context, shown: Option<&egui::InnerResponse<R>>) {
    let Some(shown) = shown else {
        return;
    };
    let layer = shown.response.layer_id;
    let reopened = !ctx.memory(|m| m.areas().visible_last_frame(&layer));
    let resized = app_resized(ctx, layer.id.with("przm-placed-for"));
    if !(reopened || resized) {
        return;
    }
    // Once a frame: the pass drawn again sees it as just opened too.
    let frame = ctx.cumulative_frame_nr();
    let key = layer.id.with("przm-placed");
    let done = ctx.data_mut(|d| {
        let last = d.get_temp::<u64>(key);
        d.insert_temp(key, frame);
        last == Some(frame)
    });
    if done {
        return;
    }
    let Some(mut state) = egui::AreaState::load(ctx, layer.id) else {
        return;
    };
    if state.pivot_pos.is_none() {
        return;
    }
    state.pivot_pos = None;
    ctx.memory_mut(|m| m.areas_mut().set_state(layer, state));
    ctx.request_discard("a window placed again in the middle");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Selects text with the mouse from the top of a scroll area 100
    /// points tall down to 60 points under it, held there for half a
    /// second, then copies it: whether text was still selected on letting
    /// go, and what was copied.
    fn select_past_the_bottom(follow: bool) -> (bool, String) {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::base_definitions());
        let mut time = 0.0;
        let mut copied = String::new();
        let mut run = |events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 400.0),
                )),
                time: Some(time),
                predicted_dt: 1.0 / 60.0,
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(100.0)
                    .show(ui, |ui| {
                        let lines = |ui: &mut egui::Ui| {
                            for i in 0..40 {
                                ui.label(format!("line {i}"));
                            }
                        };
                        if follow {
                            follow_text_selection(ui, lines);
                        } else {
                            lines(ui);
                        }
                    });
            });
            out.textures_delta.clear();
            for command in out.platform_output.commands {
                if let egui::OutputCommand::CopyText(text) = command {
                    copied = text;
                }
            }
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let start = egui::pos2(12.0, 8.0);
        let below = egui::pos2(30.0, 160.0);
        run(vec![]);
        run(vec![egui::Event::PointerMoved(start)]);
        run(vec![button(start, true)]);
        for _ in 0..30 {
            run(vec![egui::Event::PointerMoved(below)]);
        }
        run(vec![button(below, false)]);
        let selected = ctx
            .with_plugin(|s: &mut egui::text_selection::LabelSelectionState| s.has_selection())
            .unwrap_or(false);
        run(vec![egui::Event::Copy]);
        (selected, copied)
    }

    #[test]
    fn selecting_text_past_a_scroll_areas_edge_scrolls_and_keeps_the_selection() {
        let (selected, copied) = select_past_the_bottom(true);
        assert!(selected, "the selection was let go");
        // Lines 0 to 5 are in view at first: the rest came in by scrolling,
        // the start still selected.
        assert!(copied.contains("e 0\nline 1\n"), "{copied:?}");
        assert!(copied.contains("line 20"), "{copied:?}");
        // egui alone stops at the edge.
        let (_, alone) = select_past_the_bottom(false);
        assert!(!alone.contains("line 8"), "{alone:?}");
    }

    #[test]
    fn a_backdrop_lets_the_desktop_through_as_the_compositor_reads_it() {
        let c = Color32::from_rgb(200, 100, 40);
        assert_eq!(with_alpha(c, 255), c);
        let seen = with_alpha(c, 128);
        assert_eq!(seen.a(), 128);
        assert!(seen.r() < 200 && seen.g() < 100 && seen.b() < 40);
        // The same colour once divided again, but for rounding.
        let back = seen.to_srgba_unmultiplied();
        for (got, want) in back.iter().zip([200u8, 100, 40]) {
            assert!(got.abs_diff(want) <= 1, "{back:?}");
        }
    }
}
