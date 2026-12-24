//! What the import windows share in looks: cards, a program's badge,
//! small pills with a count, and rows that light up under the pointer.

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Stroke};

use crate::theme::p;

/// A card: a rounded box a shade lighter than the window, the width of
/// the window.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let pal = p();
    egui::Frame::new()
        .fill(mix(pal.bg_surface, pal.bg_input, 0.55))
        .stroke(Stroke::new(1.0, pal.border_subtle))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A well: a rounded box a shade darker than the window, for a list.
pub fn well<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let pal = p();
    egui::Frame::new()
        .fill(mix(pal.bg_surface, pal.bg_app, 0.45))
        .stroke(Stroke::new(1.0, pal.border_subtle))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(6, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// `a` and `b` mixed, `t` of the way to `b`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// A program's short mark: `Xs` for Xshell, `ZOC`…
pub fn monogram(program: &str) -> String {
    match program {
        "PuTTY" => "Pu".into(),
        "SecureCRT" => "CRT".into(),
        "Xshell" => "Xs".into(),
        "MobaXterm" => "Mx".into(),
        "ZOC" => "ZOC".into(),
        other => other.chars().take(2).collect(),
    }
}

/// A program's colour: the colour its own icon is mostly drawn in, so
/// its badge is told apart at a glance. Others get one of the group
/// colours, the same each time.
pub fn program_color(program: &str) -> Color32 {
    match program {
        "PuTTY" => Color32::from_rgb(0x10, 0x22, 0xE0),
        "SecureCRT" => Color32::from_rgb(0x78, 0xA8, 0xF0),
        "Xshell" => Color32::from_rgb(0xE0, 0x3C, 0x24),
        "MobaXterm" => Color32::from_rgb(0xB4, 0xE6, 0x00),
        "ZOC" => Color32::from_rgb(0x0C, 0x26, 0x44),
        other => {
            let i = other.bytes().map(usize::from).sum::<usize>();
            crate::theme::GROUP_COLORS[i % crate::theme::GROUP_COLORS.len()]
        }
    }
}

/// How light a colour looks, 0 (black) to 1 (white).
fn lightness(c: Color32) -> f32 {
    (0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b())) / 255.0
}

/// A program's colour made readable as text on the window: brighter on
/// a dark window (PuTTY's blue, ZOC's navy), darker on a light one when
/// it is pale (MobaXterm's green).
pub fn program_text_color(ui: &egui::Ui, program: &str) -> Color32 {
    let c = program_color(program);
    if ui.visuals().dark_mode {
        // Brighter first, keeping the hue and how strong it is (ZOC's
        // navy turns a bright blue, not grey), then towards white.
        let top = c.r().max(c.g()).max(c.b()).max(1);
        let up = |x: u8| (u32::from(x) * 255 / u32::from(top)) as u8;
        let c = Color32::from_rgb(up(c.r()), up(c.g()), up(c.b()));
        let l = lightness(c);
        if l < 0.45 {
            return mix(c, Color32::WHITE, (0.45 - l) / (1.0 - l) + 0.15);
        }
        return c;
    } else {
        let l = lightness(c);
        if l > 0.5 {
            return mix(c, Color32::BLACK, (l - 0.5) / l + 0.1);
        }
    }
    c
}

/// A program's logo, as a PNG (`assets/logos`, see the NOTICE there).
fn logo_png(program: &str) -> Option<&'static [u8]> {
    Some(match program {
        "PuTTY" => include_bytes!("../../../assets/logos/putty.png"),
        "SecureCRT" => include_bytes!("../../../assets/logos/securecrt.png"),
        "Xshell" => include_bytes!("../../../assets/logos/xshell.png"),
        "MobaXterm" => include_bytes!("../../../assets/logos/mobaxterm.png"),
        "ZOC" => include_bytes!("../../../assets/logos/zoc.png"),
        _ => return None,
    })
}

/// An 8-bit RGBA PNG as an image; `None` for anything else.
fn decode_png(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let size = [info.width as usize, info.height as usize];
    pixels.truncate(size[0] * size[1] * 4);
    Some(egui::ColorImage::from_rgba_unmultiplied(size, &pixels))
}

/// A program's logo, made into a texture the first time it is asked for.
fn logo(ctx: &egui::Context, program: &str) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("program-logo").with(program);
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(texture);
    }
    let image = decode_png(logo_png(program)?)?;
    let texture = ctx.load_texture(
        format!("logo-{program}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// A program's badge: a see-through square of its colour with a brighter
/// edge, so it glows, and its logo inside (its short mark, for a program
/// without one).
pub fn badge(ui: &mut egui::Ui, program: &str, size: f32) -> egui::Response {
    let color = program_text_color(ui, program);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same((size / 4.0) as u8),
        color.gamma_multiply(0.18),
        Stroke::new(1.0, color.gamma_multiply(0.45)),
        egui::StrokeKind::Inside,
    );
    if let Some(texture) = logo(ui.ctx(), program) {
        painter.image(
            texture.id(),
            rect.shrink(size * 0.16),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        return response;
    }
    let mark = monogram(program);
    let font = FontId::new(
        if mark.chars().count() > 2 {
            size * 0.3
        } else {
            size * 0.38
        },
        crate::theme::semibold(),
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        mark,
        font,
        color,
    );
    response
}

/// A small rounded label: a count, "already here".
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let font = FontId::new(crate::theme::TEXT_SMALL, crate::theme::medium());
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = galley.size() + egui::vec2(12.0, 4.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(255), color.gamma_multiply(0.14));
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
    response
}

/// A section's title inside a list: small capitals, the count after it,
/// and links (All, None) at its right. Returns the link clicked.
pub fn list_heading(ui: &mut egui::Ui, title: &str, count: &str, links: &[&str]) -> Option<usize> {
    let pal = p();
    let mut clicked = None;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(title.to_uppercase())
                .font(FontId::new(
                    crate::theme::TEXT_SMALL,
                    crate::theme::semibold(),
                ))
                .color(pal.text_secondary),
        );
        ui.label(
            egui::RichText::new(count)
                .font(FontId::proportional(crate::theme::TEXT_SMALL))
                .color(pal.text_disabled),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(4.0);
            for (i, link) in links.iter().enumerate().rev() {
                let text = egui::RichText::new(*link)
                    .font(FontId::proportional(crate::theme::TEXT_SMALL))
                    .color(pal.primary_text);
                if ui
                    .add(egui::Button::new(text).frame(false))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// A row of a list, lit under the pointer: `add` lays it out left to
/// right.
pub fn row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let background = ui.painter().add(egui::Shape::Noop);
    let inner = ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        add(ui)
    });
    let rect = inner.response.rect.expand2(egui::vec2(2.0, 1.0));
    if ui.rect_contains_pointer(rect) {
        ui.painter().set(
            background,
            egui::Shape::rect_filled(
                rect,
                CornerRadius::same(5),
                p().bg_hover.gamma_multiply(0.7),
            ),
        );
    }
    inner.inner
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_logo_decodes() {
        for program in ["PuTTY", "SecureCRT", "Xshell", "MobaXterm", "ZOC"] {
            let image = super::decode_png(super::logo_png(program).unwrap()).unwrap();
            assert_eq!(image.resolution(), [128, 128], "{program}");
        }
        assert!(super::logo_png("Other").is_none());
    }
}
