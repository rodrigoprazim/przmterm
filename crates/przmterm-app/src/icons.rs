//! The interface's icons: [Lucide](https://lucide.dev) (ISC licence, in
//! `assets/fonts/Lucide-LICENSE.txt`), from a font cut down to the icons
//! used here (`scripts/lucide-icons.py`). Being a font, an icon takes any
//! colour and looks the same on every system.

use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Sense, Vec2};

/// The font family of the icons.
const FAMILY: &str = "lucide-icons";

/// Adds the icon font to `fonts`, as a family of its own.
pub fn add_font(fonts: &mut egui::FontDefinitions) {
    fonts.font_data.insert(
        FAMILY.into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/lucide-icons.ttf"
        ))),
    );
    fonts
        .families
        .insert(FontFamily::Name(FAMILY.into()), vec![FAMILY.into()]);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Reload,
    Lock,
    Unlock,
    Gear,
    Plus,
    Close,
    /// Back to the inherited value (an arrow turning back).
    Reset,
    /// The parent folder.
    Up,
    /// Opens a list.
    ChevronDown,
    /// Something that can be dragged.
    Grip,
    /// A folder of sessions.
    Folder,
    /// An SSH session: a terminal.
    Session,
    /// A Telnet session: a screen.
    Telnet,
    /// A serial session: a cable.
    Serial,
    /// A local shell: a laptop.
    Local,
    /// Split side by side.
    SplitColumns,
    /// Split one above the other.
    SplitRows,
    /// More actions: three dots.
    More,
    /// A connection that is up.
    Connected,
    /// A connection that has ended.
    Disconnected,
    /// Output coming in now (a tab not looked at).
    Busy,
    /// Output came in and stopped (a tab not looked at): a command ended.
    Done,
    /// Logging: a file being written.
    Logging,
    /// Not logging: a file.
    NotLogging,
    /// The button bar.
    ButtonBar,
    /// A problem.
    Warning,
    Edit,
    /// Shows a file in its folder.
    ShowFile,
    Delete,
    /// Takes away what is not needed.
    Erase,
    /// Opens a file as text.
    TextFile,
    /// Session highlights: a marker pen.
    Highlight,
    /// Find in the session.
    Search,
    /// The previous match.
    ChevronUp,
    /// Match case.
    MatchCase,
    /// A regular expression.
    Regex,
    /// Every pane of a split tab.
    AllPanes,
    /// Quick connect.
    QuickConnect,
    /// Keeps the session list open (lit) or lets it hide.
    Pin,
    /// Show what is hidden (a password).
    Eye,
    /// Hide it again.
    EyeOff,
    /// A vault entry.
    Key,
    /// Scrolls back (the tab bar).
    ChevronLeft,
    /// Scrolls on; more of something (the button bar).
    ChevronRight,
    /// A script.
    Script,
    /// Runs something (a script).
    Run,
    /// Ticked; no errors.
    Check,
    /// The Enter key.
    Enter,
    /// Stops something (a script).
    Stop,
    /// Down; received.
    Down,
    /// To; leads to.
    Right,
    /// A link to somewhere else.
    Link,
    /// Sending and receiving files.
    Transfer,
    /// Changes places with another.
    Swap,
    /// No colour.
    NoColor,
    /// Help: a question mark in a circle.
    Help,
    /// An error.
    Error,
    /// A dot: something to note (unsaved changes).
    Dot,
    /// Takes things apart (a split tab's panes).
    Separate,
    /// Typing to every session at once.
    Broadcast,
    /// A file.
    File,
    /// A count: a hash sign.
    Count,
    /// A link that opens outside PrzmTerm (a web page).
    External,
}

impl Icon {
    /// The icon's character in the Lucide font.
    fn glyph(self) -> char {
        let code = match self {
            Icon::ChevronDown => 0xE06D,
            Icon::Reload => 0xE149,
            Icon::Reset => 0xE148,
            Icon::Lock => 0xE10B,
            Icon::Unlock => 0xE10C,
            Icon::Gear => 0xE154,
            Icon::Plus => 0xE13D,
            Icon::Close => 0xE1B2,
            Icon::Up => 0xE04A,
            Icon::Grip => 0xE0EB,
            Icon::Folder => 0xE0D7,
            Icon::Session => 0xE20A,
            Icon::Telnet => 0xE11D,
            Icon::Serial => 0xE4E3,
            Icon::Local => 0xE1CD,
            Icon::SplitColumns => 0xE098,
            Icon::SplitRows => 0xE439,
            Icon::More => 0xE0B6,
            Icon::Connected => 0xE37F,
            Icon::Disconnected => 0xE45D,
            Icon::Busy => 0xE038,
            Icon::Done => 0xE42B,
            Icon::Logging => 0xE320,
            Icon::NotLogging => 0xE0C0,
            Icon::ButtonBar => 0xE42C,
            Icon::Warning => 0xE193,
            Icon::Edit => 0xE1F9,
            Icon::ShowFile => 0xE247,
            Icon::Delete => 0xE18E,
            Icon::Erase => 0xE28F,
            Icon::TextFile => 0xE0CC,
            Icon::Highlight => 0xE0F4,
            Icon::Search => 0xE151,
            Icon::ChevronUp => 0xE070,
            Icon::MatchCase => 0xE3D9,
            Icon::Regex => 0xE1FC,
            Icon::AllPanes => 0xE0FF,
            Icon::QuickConnect => 0xE1B4,
            Icon::Pin => 0xE259,
            Icon::Eye => 0xE0BA,
            Icon::EyeOff => 0xE0BB,
            Icon::Key => 0xE4A3,
            Icon::ChevronLeft => 0xE06E,
            Icon::ChevronRight => 0xE06F,
            Icon::Script => 0xE0C3,
            Icon::Run => 0xE13C,
            Icon::Check => 0xE06C,
            Icon::Enter => 0xE0A1,
            Icon::Stop => 0xE167,
            Icon::Down => 0xE042,
            Icon::Right => 0xE049,
            Icon::Link => 0xE04D,
            Icon::Transfer => 0xE37D,
            Icon::Swap => 0xE24A,
            Icon::NoColor => 0xE051,
            Icon::Help => 0xE082,
            Icon::Error => 0xE077,
            Icon::Dot => 0xE44F,
            Icon::Separate => 0xE467,
            Icon::Broadcast => 0xE404,
            Icon::File => 0xE0C0,
            Icon::Count => 0xE0EF,
            Icon::External => 0xE0B9,
        };
        char::from_u32(code).unwrap_or('?')
    }

    /// The icon of a session of `protocol`.
    pub fn of_protocol(protocol: przmterm_core::Protocol) -> Icon {
        match protocol {
            przmterm_core::Protocol::Ssh => Icon::Session,
            przmterm_core::Protocol::Telnet => Icon::Telnet,
            przmterm_core::Protocol::Serial => Icon::Serial,
            przmterm_core::Protocol::Local => Icon::Local,
        }
    }

    #[cfg(test)]
    const ALL: [Icon; 63] = [
        Icon::Reload,
        Icon::Lock,
        Icon::Unlock,
        Icon::Gear,
        Icon::Plus,
        Icon::Close,
        Icon::Reset,
        Icon::Up,
        Icon::ChevronDown,
        Icon::Grip,
        Icon::Folder,
        Icon::Session,
        Icon::Telnet,
        Icon::Serial,
        Icon::Local,
        Icon::SplitColumns,
        Icon::SplitRows,
        Icon::More,
        Icon::Connected,
        Icon::Disconnected,
        Icon::Busy,
        Icon::Done,
        Icon::Logging,
        Icon::NotLogging,
        Icon::ButtonBar,
        Icon::Warning,
        Icon::Edit,
        Icon::ShowFile,
        Icon::Delete,
        Icon::Erase,
        Icon::TextFile,
        Icon::Highlight,
        Icon::Search,
        Icon::ChevronUp,
        Icon::MatchCase,
        Icon::Regex,
        Icon::AllPanes,
        Icon::QuickConnect,
        Icon::Pin,
        Icon::Eye,
        Icon::EyeOff,
        Icon::Key,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::Script,
        Icon::Run,
        Icon::Check,
        Icon::Enter,
        Icon::Stop,
        Icon::Down,
        Icon::Right,
        Icon::Link,
        Icon::Transfer,
        Icon::Swap,
        Icon::NoColor,
        Icon::Help,
        Icon::Error,
        Icon::Dot,
        Icon::Separate,
        Icon::Broadcast,
        Icon::File,
        Icon::Count,
        Icon::External,
    ];
}

/// Size of an icon button: all of them match.
pub const BUTTON: Vec2 = Vec2::new(24.0, 20.0);

/// A button showing `icon`, flat until the pointer is on it; `selected`
/// draws it pressed. As tall as a text button, so rows of both line up.
pub fn button(ui: &mut egui::Ui, icon: Icon, selected: bool) -> egui::Response {
    let size = Vec2::new(BUTTON.x, BUTTON.y.max(ui.spacing().interact_size.y));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        let lit = selected || response.hovered() || response.is_pointer_button_down_on();
        if lit {
            ui.painter()
                .rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
        }
        let color = if lit {
            visuals.fg_stroke.color
        } else {
            ui.visuals().text_color()
        };
        draw(ui.painter(), icon, rect, color);
    }
    response
}

/// A button showing `icon` in `color` (an edit pencil in the accent, a
/// delete bin in red), on a light wash of it under the pointer; it shows
/// where the keyboard focus is.
pub fn tinted_button(ui: &mut egui::Ui, icon: Icon, color: Color32) -> egui::Response {
    let size = Vec2::new(BUTTON.x, BUTTON.y.max(ui.spacing().interact_size.y));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        if response.hovered() || response.is_pointer_button_down_on() {
            let wash = if response.is_pointer_button_down_on() {
                0.28
            } else {
                0.16
            };
            ui.painter()
                .rect_filled(rect, crate::theme::RADIUS_MARK, color.gamma_multiply(wash));
        }
        draw(ui.painter(), icon, rect, color);
    }
    crate::widgets::focus_ring_with(ui, &response, crate::theme::RADIUS_MARK);
    response
}

/// `icon` as text of `size` points, to put in a label or a line of text.
pub fn text(icon: Icon, size: f32) -> (String, FontId) {
    (
        icon.glyph().to_string(),
        FontId::new(size, FontFamily::Name(FAMILY.into())),
    )
}

/// `icon` as rich text, about 12 points big, in the text's colour: to put
/// in a button beside its words (a menu's chevron).
pub fn rich(icon: Icon) -> egui::RichText {
    let (glyph, font) = text(icon, 12.0);
    egui::RichText::new(glyph).font(font)
}

/// `icon`, then `text`, in `font` and `color`: a line of text led by an
/// icon, for a label or a painter.
pub fn line(icon: Icon, text: &str, font: FontId, color: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let glyph = FontId::new(font.size, FontFamily::Name(FAMILY.into()));
    job.append(
        &icon.glyph().to_string(),
        0.0,
        egui::TextFormat::simple(glyph, color),
    );
    if !text.is_empty() {
        job.append(
            text,
            font.size * 0.35,
            egui::TextFormat::simple(font, color),
        );
    }
    job
}

/// [`line`] in the body's font: an icon before a label's text.
pub fn text_line(ui: &egui::Ui, icon: Icon, text: &str, color: Color32) -> egui::text::LayoutJob {
    line(icon, text, egui::TextStyle::Body.resolve(ui.style()), color)
}

/// A search field's hint: the magnifier, then `text`, greyed.
pub fn hint(ui: &egui::Ui, text: &str) -> egui::text::LayoutJob {
    text_line(ui, Icon::Search, text, ui.visuals().weak_text_color())
}

/// `icon` alone as a label, in `color`.
pub fn label(ui: &mut egui::Ui, icon: Icon, color: Color32) -> egui::Response {
    ui.label(text_line(ui, icon, "", color))
}

/// Paints [`line`] at `pos`, placed by `align`; returns where it went.
pub fn paint_line(
    painter: &egui::Painter,
    pos: Pos2,
    align: egui::Align2,
    (icon, text): (Icon, &str),
    font: FontId,
    color: Color32,
) -> Rect {
    let galley = painter.layout_job(line(icon, text, font, color));
    let rect = align.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// The open and close arrow of a folder or a collapsing section: Lucide's
/// chevron, right when closed and down when open.
pub fn toggle_arrow(ui: &mut egui::Ui, openness: f32, response: &egui::Response) {
    let color = ui.style().interact(response).fg_stroke.color;
    let icon = if openness < 0.5 {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    draw_scaled(ui.painter(), icon, response.rect, color, 0.9);
}

/// A drop-down list's arrow: Lucide's chevron.
pub fn combo_arrow(ui: &egui::Ui, rect: Rect, visuals: &egui::style::WidgetVisuals, _open: bool) {
    draw_scaled(
        ui.painter(),
        Icon::ChevronDown,
        rect,
        visuals.fg_stroke.color,
        0.9,
    );
}

/// Draws `icon` centred in `rect` in `color`, about 12 points big
/// whatever the size of `rect`.
pub fn draw(painter: &egui::Painter, icon: Icon, rect: Rect, color: Color32) {
    draw_scaled(painter, icon, rect, color, 1.0);
}

/// [`draw`], `scale` times as big.
pub fn draw_scaled(painter: &egui::Painter, icon: Icon, rect: Rect, color: Color32, scale: f32) {
    // The glyph fills about 20 of the font's 24 units, centred.
    let font = FontId::new(14.0 * scale, FontFamily::Name(FAMILY.into()));
    let galley = painter.layout_no_wrap(icon.glyph().to_string(), font, color);
    let size = galley.size();
    // Across, the ink is centred: the glyph is drawn from where its ink
    // starts, so a centred box left each icon off by its side bearing (the
    // narrower ones, `#` and `×`, the most). Up and down the line stays,
    // so icons sit on the text beside them.
    let ink_x = galley
        .rows
        .first()
        .and_then(|row| {
            let g = row.glyphs.first()?;
            Some(row.pos.x + g.pos.x + g.uv_rect.offset.x + g.uv_rect.size.x / 2.0)
        })
        .unwrap_or(size.x / 2.0);
    let pos = Pos2::new(rect.center().x - ink_x, rect.center().y - size.y / 2.0);
    painter.galley(pos, galley, color);
}

/// A button the size of egui's own, with `icon` in `icon_color` before
/// `text` and an optional `fill` (else the usual button colours).
pub fn icon_text_button(
    ui: &mut egui::Ui,
    icon: Icon,
    icon_color: Color32,
    text: &str,
    fill: Option<Color32>,
    text_color: Option<Color32>,
) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        font,
        text_color.unwrap_or(ui.visuals().text_color()),
    );
    let pad = ui.spacing().button_padding;
    let dot_w = 18.0;
    let size = Vec2::new(
        pad.x * 2.0 + dot_w + galley.size().x,
        (galley.size().y + pad.y * 2.0).max(ui.spacing().interact_size.y),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let bg = match fill {
            Some(f) if response.hovered() => f.gamma_multiply(1.15),
            Some(f) => f,
            None => visuals.weak_bg_fill,
        };
        ui.painter().rect(
            rect,
            visuals.corner_radius,
            bg,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + pad.x + 6.0, rect.center().y),
            Vec2::splat(14.0),
        );
        draw(ui.painter(), icon, icon_rect, icon_color);
        let text_pos = Pos2::new(
            rect.left() + pad.x + dot_w,
            rect.center().y - galley.size().y / 2.0,
        );
        let color = text_color.unwrap_or(visuals.text_color());
        ui.painter().galley(text_pos, galley, color);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use skrifa::MetadataProvider as _;

    #[test]
    fn the_font_has_every_icon() {
        let font =
            skrifa::FontRef::new(include_bytes!("../../../assets/fonts/lucide-icons.ttf")).unwrap();
        let charmap = font.charmap();
        for icon in Icon::ALL {
            assert!(charmap.map(icon.glyph()).is_some(), "{icon:?}");
        }
    }
}
