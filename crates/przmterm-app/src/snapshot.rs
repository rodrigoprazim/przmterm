//! Pictures of windows drawn without a screen: egui's shapes tessellated
//! and filled in here, pixel by pixel, into a PNG. For looking at a window
//! while working on it (`cargo test -p przmterm-app snapshot -- --ignored`
//! writes them to the temporary folder); nothing in the program uses it.

use std::collections::HashMap;

use eframe::egui;

/// Draws what `show` shows on a screen of `size` points (twice as many
/// pixels), in the program's fonts and dark look, and writes it to
/// `<temp>/przmterm-<name>.png`. Returns the file.
pub fn snapshot(
    name: &str,
    size: egui::Vec2,
    show: impl FnMut(&egui::Context),
) -> std::path::PathBuf {
    snapshot_in(name, size, przmterm_session::preferences::Look::Dark, show)
}

/// As [`snapshot`], in the look given.
pub fn snapshot_in(
    name: &str,
    size: egui::Vec2,
    look: przmterm_session::preferences::Look,
    mut show: impl FnMut(&egui::Context),
) -> std::path::PathBuf {
    let ctx = egui::Context::default();
    ctx.set_fonts(crate::fonts::base_definitions());
    crate::theme::apply(&ctx, look);
    let ppp = 2.0;
    ctx.set_pixels_per_point(ppp);
    let mut textures: HashMap<egui::TextureId, (usize, Vec<egui::Color32>)> = HashMap::new();
    let mut last = None;
    // A second between frames, so windows have faded in by the last.
    for i in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(f64::from(i)),
            predicted_dt: 1.0,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| show(ui.ctx()));
        for (id, deltas) in out.textures_delta.set.drain() {
            for delta in deltas {
                let egui::ImageData::Color(image) = &delta.image;
                let [w, h] = image.resolution();
                let source = image.pixels();
                match delta.pos {
                    None => {
                        textures.insert(id, (w, source.to_vec()));
                    }
                    Some([x0, y0]) => {
                        if let Some((tw, pixels)) = textures.get_mut(&id) {
                            for y in 0..h {
                                for x in 0..w {
                                    pixels[(y0 + y) * *tw + x0 + x] = source[y * w + x];
                                }
                            }
                        }
                    }
                }
            }
        }
        last = Some(out);
    }
    let out = last.expect("drawn");
    let primitives = ctx.tessellate(out.shapes, ppp);
    let (pw, ph) = ((size.x * ppp) as usize, (size.y * ppp) as usize);
    let back = ctx.style_of(egui::Theme::Dark).visuals.panel_fill;
    let mut pixels = vec![back; pw * ph];
    for clipped in primitives {
        let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive else {
            continue;
        };
        let clip = clipped.clip_rect;
        let texture = textures.get(&mesh.texture_id);
        for tri in mesh.indices.chunks(3) {
            let v = [
                &mesh.vertices[tri[0] as usize],
                &mesh.vertices[tri[1] as usize],
                &mesh.vertices[tri[2] as usize],
            ];
            fill(&mut pixels, pw, ph, ppp, clip, v, texture);
        }
    }
    let path = std::env::temp_dir().join(format!("przmterm-{name}.png"));
    let file = std::io::BufWriter::new(std::fs::File::create(&path).expect("file"));
    let mut encoder = png::Encoder::new(file, pw as u32, ph as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("header");
    let bytes: Vec<u8> = pixels.iter().flat_map(|c| c.to_array()).collect();
    writer.write_image_data(&bytes).expect("pixels");
    path
}

/// One triangle: colours and texture interpolated across it, blended over
/// what is there (premultiplied alpha).
fn fill(
    pixels: &mut [egui::Color32],
    pw: usize,
    ph: usize,
    ppp: f32,
    clip: egui::Rect,
    v: [&egui::epaint::Vertex; 3],
    texture: Option<&(usize, Vec<egui::Color32>)>,
) {
    let p = v.map(|v| v.pos * ppp);
    let area = (p[1].x - p[0].x) * (p[2].y - p[0].y) - (p[2].x - p[0].x) * (p[1].y - p[0].y);
    if area.abs() < 1e-6 {
        return;
    }
    let min_x = (p
        .iter()
        .map(|q| q.x)
        .fold(f32::MAX, f32::min)
        .max(clip.min.x * ppp))
    .floor()
    .max(0.0) as usize;
    let max_x = (p
        .iter()
        .map(|q| q.x)
        .fold(f32::MIN, f32::max)
        .min(clip.max.x * ppp))
    .ceil()
    .min(pw as f32) as usize;
    let min_y = (p
        .iter()
        .map(|q| q.y)
        .fold(f32::MAX, f32::min)
        .max(clip.min.y * ppp))
    .floor()
    .max(0.0) as usize;
    let max_y = (p
        .iter()
        .map(|q| q.y)
        .fold(f32::MIN, f32::max)
        .min(clip.max.y * ppp))
    .ceil()
    .min(ph as f32) as usize;
    for y in min_y..max_y {
        for x in min_x..max_x {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = ((p[1].x - px) * (p[2].y - py) - (p[2].x - px) * (p[1].y - py)) / area;
            let w1 = ((p[2].x - px) * (p[0].y - py) - (p[0].x - px) * (p[2].y - py)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                continue;
            }
            let mix = |f: &dyn Fn(&egui::epaint::Vertex) -> f32| {
                w0 * f(v[0]) + w1 * f(v[1]) + w2 * f(v[2])
            };
            let mut colour = [0.0f32; 4];
            for (i, c) in colour.iter_mut().enumerate() {
                *c = mix(&|vx| f32::from(vx.color.to_array()[i]));
            }
            if let Some((tw, texels)) = texture {
                let th = texels.len() / tw;
                let u = mix(&|vx| vx.uv.x).clamp(0.0, 1.0);
                let t = mix(&|vx| vx.uv.y).clamp(0.0, 1.0);
                let tx = ((u * *tw as f32) as usize).min(tw - 1);
                let ty = ((t * th as f32) as usize).min(th - 1);
                let texel = texels[ty * tw + tx].to_array();
                for (i, c) in colour.iter_mut().enumerate() {
                    *c *= f32::from(texel[i]) / 255.0;
                }
            }
            let dst = pixels[y * pw + x].to_array();
            let a = colour[3] / 255.0;
            let out: [u8; 4] = std::array::from_fn(|i| {
                (colour[i] + f32::from(dst[i]) * (1.0 - a))
                    .round()
                    .clamp(0.0, 255.0) as u8
            });
            pixels[y * pw + x] =
                egui::Color32::from_rgba_premultiplied(out[0], out[1], out[2], out[3]);
        }
    }
}
