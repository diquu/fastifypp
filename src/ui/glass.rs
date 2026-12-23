//! Liquid glass: a full-window blurred album-art backdrop with slow drifting
//! colour light, and the translucent rounded cards the interface floats on it.

use egui::{
    Color32, ColorImage, Context, CornerRadius, Id, Mesh, Painter, Rect, Stroke, StrokeKind,
    TextureFilter, TextureHandle, TextureId, TextureOptions, TextureWrapMode, Vec2, pos2, vec2,
};

use crate::app::App;
use crate::theme::Palette;

/// Corner radius of a floating glass panel or bar.
pub const PANEL_RADIUS: u8 = 20;
/// Corner radius of a card inside a panel.
pub const CARD_RADIUS: u8 = 14;
/// How far a panel's glass card sits in from the window edge.
pub const PANEL_INSET: f32 = 8.0;

/// What a backdrop sits behind: the ordinary window, or full-screen lyrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    Window,
    Lyrics,
}

/// Paints the full-window blurred album-art wallpaper behind every panel.
pub fn paint_wallpaper(app: &mut App, ui: &egui::Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    let palette = app.palette;
    let art = app
        .now_playing()
        .and_then(|now| now.art_url.or(now.art_small));
    let image = {
        let texture = app
            .lyrics_backdrop
            .texture(&ctx, app.backend.art(), art.as_deref());
        texture.map(|texture| (texture.id(), texture.resolution_vec2()))
    };
    let colors = app
        .now_playing_palette()
        .map(<[[u8; 3]]>::to_vec)
        .unwrap_or_default();
    let accent = app.now_playing_tint();
    let reduced = crate::motion::reduced(&ctx);
    let animated = !reduced && !app.animation_paused_by_battery();
    let time = if animated {
        ctx.input(|input| input.time) as f32
    } else {
        0.0
    };
    let pulse = if animated && app.settings.ambient_light {
        app.ambient_pulse
    } else {
        0.0
    };
    let painter = ui.painter().with_clip_rect(rect);
    paint_backdrop(
        &ctx,
        &painter,
        rect,
        &palette,
        image,
        &colors,
        accent,
        time,
        pulse,
        Backdrop::Window,
    );
    if animated && app.now_playing().is_some_and(|now| now.playing) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// Paints the richer full-window backdrop full-screen lyrics sit on.
pub fn paint_lyrics_backdrop(app: &mut App, ui: &egui::Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    let palette = Palette::dark();
    let art = if app.settings.lyrics_hide_cover {
        None
    } else {
        app.now_playing()
            .and_then(|now| now.art_url.or(now.art_small))
    };
    let image = {
        let texture = app
            .lyrics_backdrop
            .texture(&ctx, app.backend.art(), art.as_deref());
        texture.map(|texture| (texture.id(), texture.resolution_vec2()))
    };
    let colors = app
        .now_playing_palette()
        .map(<[[u8; 3]]>::to_vec)
        .unwrap_or_default();
    let accent = app.now_playing_tint();
    let reduced = crate::motion::reduced(&ctx);
    let animated = !reduced && !app.animation_paused_by_battery();
    let time = if animated {
        ctx.input(|input| input.time) as f32
    } else {
        0.0
    };
    let pulse = if animated && app.settings.ambient_light {
        app.ambient_pulse
    } else {
        0.0
    };
    let painter = ui.painter().with_clip_rect(rect);
    paint_backdrop(
        &ctx,
        &painter,
        rect,
        &palette,
        image,
        &colors,
        accent,
        time,
        pulse,
        Backdrop::Lyrics,
    );
    if animated && app.now_playing().is_some_and(|now| now.playing) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// The whole liquid backdrop, from the blurred art to the drifting colour
/// light and the reading scrim over it.
#[allow(clippy::too_many_arguments)]
fn paint_backdrop(
    ctx: &Context,
    painter: &Painter,
    rect: Rect,
    palette: &Palette,
    art: Option<(TextureId, Vec2)>,
    raw_palette: &[[u8; 3]],
    accent: Option<Color32>,
    time: f32,
    pulse: f32,
    mode: Backdrop,
) {
    let dark = palette.dark || mode == Backdrop::Lyrics;
    // Deep tinted base so the window never flashes bare while art loads.
    let base = if dark {
        Color32::from_rgb(0x0a, 0x08, 0x12)
    } else {
        Color32::from_rgb(0xf6, 0xf3, 0xfc)
    };
    painter.rect_filled(rect, 0.0, base);

    if let Some((texture, size)) = art {
        let uv = if mode == Backdrop::Lyrics {
            // A slow breathing zoom on the blurred art keeps the room alive.
            let zoom = 1.09 + 0.03 * (time * 0.07).sin();
            cover_uv_zoomed(rect.size(), size, zoom, vec2(0.0, 0.0))
        } else {
            fill_uv(rect.size(), size)
        };
        let (top, bottom) = match (mode, dark) {
            // The art stays vivid and recognizable, merely veiled enough for
            // glass panels and letters to read cleanly on top of it.
            (Backdrop::Lyrics, _) => (Color32::from_gray(242), Color32::from_gray(184)),
            (_, true) => (Color32::from_gray(238), Color32::from_gray(188)),
            // A light window washes the art a little toward white behind ink.
            (_, false) => (
                Color32::from_rgba_unmultiplied(255, 255, 255, 74),
                Color32::from_rgba_unmultiplied(255, 255, 255, 46),
            ),
        };
        painter.add(shaded_image(texture, rect, uv, [top, bottom]));
    }

    paint_blobs(
        ctx,
        painter,
        rect,
        palette,
        raw_palette,
        accent,
        time,
        pulse,
        mode,
    );

    let (scrim_top, scrim_bottom) = match (mode, dark) {
        (Backdrop::Lyrics, _) => (16, 122),
        (Backdrop::Window, true) => (14, 86),
        (Backdrop::Window, false) => (16, 68),
    };
    if dark {
        painter.add(vertical_gradient(
            rect,
            Color32::from_black_alpha(scrim_top),
            Color32::from_black_alpha(scrim_bottom),
        ));
    } else {
        painter.add(vertical_gradient(
            rect,
            Color32::from_white_alpha(scrim_top),
            Color32::from_white_alpha(scrim_bottom),
        ));
    }

    // A gentle floor darkening behind the floating player bar.
    let floor = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 140.0), rect.max);
    if dark {
        painter.add(vertical_gradient(
            floor,
            Color32::TRANSPARENT,
            Color32::from_black_alpha(if mode == Backdrop::Lyrics { 104 } else { 62 }),
        ));
    }
}

/// One drifting colour light: where it starts, how big it is relative to the
/// window, how it wanders and which palette slot colours it.
struct BlobSpec {
    x: f32,
    y: f32,
    radius: f32,
    speed_x: f32,
    speed_y: f32,
    phase: f32,
    slot: usize,
}

const BLOBS: [BlobSpec; 5] = [
    BlobSpec {
        x: 0.15,
        y: 0.08,
        radius: 0.50,
        speed_x: 0.07,
        speed_y: 0.05,
        phase: 0.0,
        slot: 0,
    },
    BlobSpec {
        x: 0.86,
        y: 0.16,
        radius: 0.44,
        speed_x: 0.06,
        speed_y: 0.08,
        phase: 1.7,
        slot: 1,
    },
    BlobSpec {
        x: 0.74,
        y: 0.88,
        radius: 0.54,
        speed_x: 0.05,
        speed_y: 0.06,
        phase: 3.1,
        slot: 2,
    },
    BlobSpec {
        x: 0.16,
        y: 0.84,
        radius: 0.46,
        speed_x: 0.08,
        speed_y: 0.04,
        phase: 4.4,
        slot: 3,
    },
    BlobSpec {
        x: 0.50,
        y: 0.46,
        radius: 0.38,
        speed_x: 0.04,
        speed_y: 0.07,
        phase: 5.6,
        slot: 4,
    },
];

/// Paints the slow drifting colour lights over the blurred art, swelling
/// with `pulse` (the low-frequency energy of the playing song, 0..=1).
#[allow(clippy::too_many_arguments)]
pub fn paint_blobs(
    ctx: &Context,
    painter: &Painter,
    rect: Rect,
    palette: &Palette,
    raw_palette: &[[u8; 3]],
    accent: Option<Color32>,
    time: f32,
    pulse: f32,
    mode: Backdrop,
) {
    let blob = blob_texture(ctx);
    let colors = blob_colors(palette, raw_palette, accent);
    let dark = palette.dark || mode == Backdrop::Lyrics;
    let pulse = pulse.clamp(0.0, 1.0);
    let alpha = match (mode, dark) {
        (Backdrop::Lyrics, _) => 80.0,
        (Backdrop::Window, true) => 56.0,
        (Backdrop::Window, false) => 44.0,
    } * (1.0 + 0.55 * pulse);
    let span = rect.width().hypot(rect.height()) * 0.5;
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    for spec in &BLOBS {
        let x = spec.x + 0.075 * (time * spec.speed_x + spec.phase).sin();
        let y = spec.y + 0.065 * (time * spec.speed_y + spec.phase * 1.3).cos();
        let center = pos2(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        );
        let radius =
            spec.radius * span * (1.0 + 0.06 * (time * 0.11 + spec.phase).sin() + 0.16 * pulse);
        let color = colors[spec.slot % colors.len()];
        let tint = Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            (alpha * color.a() as f32 / 255.0).clamp(0.0, 255.0).round() as u8,
        );
        painter.image(
            blob.id(),
            Rect::from_center_size(center, Vec2::splat(radius * 2.0)),
            uv,
            tint,
        );
    }
}

/// Five vivid light colours: the playing art's own palette first, then the
/// theme's accent and a couple of companion lights so there is always colour.
fn blob_colors(
    palette: &Palette,
    raw_palette: &[[u8; 3]],
    accent: Option<Color32>,
) -> [Color32; 5] {
    let mut colors: Vec<Color32> = Vec::with_capacity(7);
    if let Some(accent) = accent {
        colors.push(brighten(accent, 1.25));
    }
    for rgb in raw_palette {
        colors.push(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
    let fallbacks = if palette.dark {
        [
            palette.accent,
            palette.accent_hover,
            Color32::from_rgb(0xf4, 0x72, 0xb6),
            Color32::from_rgb(0x38, 0xbd, 0xf8),
            Color32::from_rgb(0xfb, 0x92, 0x3c),
        ]
    } else {
        [
            palette.accent,
            Color32::from_rgb(0xc0, 0x84, 0xfc),
            Color32::from_rgb(0xf4, 0x72, 0xb6),
            Color32::from_rgb(0x60, 0xa5, 0xfa),
            Color32::from_rgb(0xfb, 0x92, 0x3c),
        ]
    };
    for color in fallbacks {
        if colors.len() >= 5 {
            break;
        }
        colors.push(color);
    }
    let mut out = [palette.accent; 5];
    for (index, slot) in out.iter_mut().enumerate() {
        *slot = colors[index % colors.len()];
    }
    out
}

fn brighten(color: Color32, factor: f32) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let channel = |value: u8| ((f32::from(value) * factor).min(255.0)).round() as u8;
    Color32::from_rgb(channel(r), channel(g), channel(b))
}

/// A soft white radial blob texture, cached on the context and tinted as it
/// is painted.
fn blob_texture(ctx: &Context) -> TextureHandle {
    let id = egui::Id::unique("glass-blob-texture");
    if let Some(handle) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return handle;
    }
    const SIDE: usize = 96;
    let mut rgba = Vec::with_capacity(SIDE * SIDE * 4);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let dx = (x as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
            let dy = (y as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
            let distance = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
            let falloff = (1.0 - distance).clamp(0.0, 1.0);
            // Smooth central falloff with a wide, invisible edge.
            let alpha = falloff * falloff * (3.0 - 2.0 * falloff);
            rgba.extend_from_slice(&[255, 255, 255, (alpha * 255.0).round() as u8]);
        }
    }
    let image = ColorImage::from_rgba_unmultiplied([SIDE, SIDE], &rgba);
    let handle = ctx.load_texture("glass-blob", image, TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(id, handle.clone()));
    handle
}

/// The blurred texture cropped to fill `view` completely.
pub fn fill_uv(view: Vec2, image: Vec2) -> Rect {
    let ratio = (view.x / view.y.max(1.0)) / (image.x / image.y.max(1.0));
    let size = if ratio > 1.0 {
        vec2(1.0, 1.0 / ratio)
    } else {
        vec2(ratio, 1.0)
    };
    Rect::from_center_size(pos2(0.5, 0.5), size)
}

fn cover_uv_zoomed(view: Vec2, image: Vec2, zoom: f32, offset: Vec2) -> Rect {
    let mut uv = fill_uv(view, image);
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let size = uv.size() / zoom.max(1.0);
    uv = Rect::from_center_size(uv.center() + offset * size, size);
    uv = uv.intersect(full);
    uv
}

/// `texture` stretched over `rect`, cut to `uv`, tinted from `top` to `bottom`.
pub fn shaded_image(
    texture: TextureId,
    rect: Rect,
    uv: Rect,
    [top, bottom]: [Color32; 2],
) -> egui::Shape {
    let mut mesh = Mesh::with_texture(texture);
    for (pos, uv, color) in [
        (rect.left_top(), uv.left_top(), top),
        (rect.right_top(), uv.right_top(), top),
        (rect.right_bottom(), uv.right_bottom(), bottom),
        (rect.left_bottom(), uv.left_bottom(), bottom),
    ] {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    egui::Shape::mesh(mesh)
}

/// A vertical two-colour gradient shape.
pub fn vertical_gradient(rect: Rect, top: Color32, bottom: Color32) -> egui::Shape {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    egui::Shape::mesh(mesh)
}

/// Paints a floating rounded glass card: layered shadows, a tinted body that
/// catches light at the top and deepens at the base, then the liquid finish
/// of frosted grain, inner refraction bands and a crisp specular edge.
pub fn paint_card(painter: &Painter, rect: Rect, radius: u8, fill: Color32, palette: &Palette) {
    paint_card_pulse(painter, rect, radius, fill, palette, 0.0);
}

/// [`paint_card`] with `pulse` (0..=1, the playing song's low-frequency
/// energy) brightening the caustic light along the bottom edge.
pub fn paint_card_pulse(
    painter: &Painter,
    rect: Rect,
    radius: u8,
    fill: Color32,
    palette: &Palette,
    pulse: f32,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let corner = CornerRadius::same(radius);
    paint_card_shadow(painter, rect, corner, palette);
    let radius_f = f32::from(radius)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let [r, g, b, a] = fill.to_srgba_unmultiplied();
    let mix = |from: u8, to: f32, t: f32| -> u8 {
        (f32::from(from) + (to - f32::from(from)) * t)
            .clamp(0.0, 255.0)
            .round() as u8
    };
    let (top, bottom) = if palette.dark {
        let lift = 0.14;
        (
            Color32::from_rgba_unmultiplied(
                mix(r, 255.0, lift),
                mix(g, 255.0, lift),
                mix(b, 255.0, lift),
                a.saturating_add(4),
            ),
            Color32::from_rgba_unmultiplied(
                mix(r, 0.0, 0.16),
                mix(g, 0.0, 0.16),
                mix(b, 0.0, 0.14),
                a.saturating_add(14),
            ),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, a.saturating_add(16)),
            Color32::from_rgba_unmultiplied(r, g, b, a.saturating_sub(6)),
        )
    };
    paint_rounded_veil(painter, rect, radius_f, top, bottom);
    paint_liquid_finish(painter, rect, radius, palette, 1.0, pulse);
}

/// Two shadows under a glass pane: a wide ambient one in the palette's
/// shadow colour and a tight contact one that seats the pane on the surface.
fn paint_card_shadow(painter: &Painter, rect: Rect, corner: CornerRadius, palette: &Palette) {
    let [sr, sg, sb, sa] = palette.shadow.to_srgba_unmultiplied();
    let alpha =
        |fraction: f32| -> u8 { (f32::from(sa) * fraction).round().clamp(0.0, 255.0) as u8 };
    painter.add(
        egui::epaint::Shadow {
            offset: [0, if palette.dark { 12 } else { 8 }],
            blur: if palette.dark { 44 } else { 30 },
            spread: if palette.dark { 2 } else { 0 },
            color: Color32::from_rgba_unmultiplied(sr, sg, sb, alpha(0.76)),
        }
        .as_shape(rect, corner),
    );
    painter.add(
        egui::epaint::Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(sr, sg, sb, alpha(0.58)),
        }
        .as_shape(rect, corner),
    );
}

/// The frosted-glass finish laid over a rounded pane's fill: grain, a soft
/// top shade, a drifting specular pool, edge refraction and the rim line.
pub fn paint_glass_finish(painter: &Painter, rect: Rect, radius: u8, palette: &Palette) {
    paint_liquid_finish(painter, rect, radius, palette, 0.82, 0.0);
}

/// The whole liquid finish at `strength` (0..=1), with `pulse` feeding the
/// bottom caustic. Shared by cards, tiles, pills and the sidebar.
fn paint_liquid_finish(
    painter: &Painter,
    rect: Rect,
    radius: u8,
    palette: &Palette,
    strength: f32,
    pulse: f32,
) {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let corner = CornerRadius::same(radius);
    let dark = palette.dark;
    let strength = strength.clamp(0.0, 1.0);
    let pulse = pulse.clamp(0.0, 1.0);
    let radius_f = f32::from(radius)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let inset = 1.0_f32.min(rect.width() * 0.25).min(rect.height() * 0.25);

    paint_grain(
        painter,
        rect,
        radius_f,
        (if dark { 34.0 } else { 26.0 }) * strength,
    );

    // Light entering the top edge falls off into the pane: a soft inner
    // shade just under the rim gives the sheet visible thickness.
    let top_depth = (rect.height() * 0.15)
        .clamp(3.0, 18.0)
        .min(rect.height() * 0.5 - inset - 0.5)
        .max(0.5);
    let shade = if dark {
        Color32::from_black_alpha((40.0 * strength).round() as u8)
    } else {
        Color32::from_white_alpha((44.0 * strength).round() as u8)
    };
    paint_ring(
        painter,
        rect.shrink(inset),
        (radius_f - inset).max(0.0),
        rect.shrink(inset + top_depth),
        (radius_f - inset - top_depth).max(0.0),
        &|point| shade.gamma_multiply(top_edge_weight(point, rect)),
        &|_| Color32::TRANSPARENT,
    );

    // A wide, low specular pool that slides with the pointer across the
    // window, as if every pane reflected the same room light.
    let light_x = glass_light_x(painter.ctx(), rect);
    let band_h = (rect.height() * 0.30)
        .clamp(10.0, 46.0)
        .min(rect.height() - 2.0);
    let band_w = (rect.width() * 0.72).clamp(16.0, rect.width() - 2.0);
    let cx = rect.left() + band_w * 0.5 + (rect.width() - band_w) * light_x;
    let pool = Rect::from_min_size(
        pos2(cx - band_w * 0.5, rect.top() + inset + 1.0),
        vec2(band_w, band_h),
    );
    let sheen_alpha = (if dark { 26.0 } else { 54.0 } * strength).round() as u8;
    paint_soft_glow(painter, pool, Color32::from_white_alpha(sheen_alpha));

    paint_edge_lines(painter, rect, corner, palette, strength, pulse);
}

/// How strongly the top-edge light reaches a point: full at the top,
/// fading out over the upper part of the pane.
fn top_edge_weight(point: egui::Pos2, rect: Rect) -> f32 {
    let t = ((point.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    (1.0 - (t / 0.48).clamp(0.0, 1.0)).powf(1.5)
}

/// Smoothly animates the specular light's horizontal position in this pane
/// from the pointer's place in the window (or the pane itself when hovered).
fn glass_light_x(ctx: &Context, rect: Rect) -> f32 {
    let target = ctx.input(|input| {
        let screen = input.content_rect();
        match input.pointer.hover_pos() {
            Some(pos) if rect.contains(pos) => {
                ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0)
            }
            Some(pos) => ((pos.x - screen.left()) / screen.width().max(1.0)).clamp(0.0, 1.0),
            None => 0.34,
        }
    });
    let id = Id::unique((
        "glass-light-x",
        (rect.left() * 0.25).round() as i32,
        (rect.top() * 0.25).round() as i32,
    ));
    let settled = ctx
        .data(|data| data.get_temp::<f32>(id))
        .map(|previous| {
            let dt = ctx.input(|input| input.stable_dt).clamp(0.0, 0.1);
            let ease = 1.0 - (-dt / 0.10).exp();
            previous + (target - previous) * ease
        })
        .unwrap_or(target);
    let settled = if (settled - target).abs() < 0.002 {
        target
    } else {
        ctx.request_repaint();
        settled
    };
    ctx.data_mut(|data| data.insert_temp(id, settled));
    settled
}

/// A capsule-shaped pool of `color`, full in the middle and fading to
/// nothing at its rounded edge.
fn paint_soft_glow(painter: &Painter, rect: Rect, color: Color32) {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let radius = rect.height().min(rect.width()) * 0.5;
    let points = rounded_perimeter(rect, radius, 8);
    let mut mesh = Mesh::default();
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.center(),
        uv: egui::epaint::WHITE_UV,
        color: Color32::from_rgba_unmultiplied(r, g, b, a),
    });
    let edge = Color32::from_rgba_unmultiplied(r, g, b, 0);
    for point in &points {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *point,
            uv: egui::epaint::WHITE_UV,
            color: edge,
        });
    }
    for index in 0..points.len() {
        let next = (index + 1) % points.len();
        mesh.add_triangle(0, index as u32 + 1, next as u32 + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The rim lines of a glass pane: a hairline outline, a crisp inner
/// highlight along the top shoulder, and a faint accent-tinted caustic
/// reflected along the bottom edge.
pub fn paint_rim(painter: &Painter, rect: Rect, corner: CornerRadius, palette: &Palette) {
    paint_edge_lines(painter, rect, corner, palette, 1.0, 0.0);
}

fn paint_edge_lines(
    painter: &Painter,
    rect: Rect,
    corner: CornerRadius,
    palette: &Palette,
    strength: f32,
    pulse: f32,
) {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let dark = palette.dark;
    let strength = strength.clamp(0.0, 1.0);
    let pulse = pulse.clamp(0.0, 1.0);
    let radius_f = f32::from(corner.nw)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let inset = 1.0_f32.min(rect.width() * 0.25).min(rect.height() * 0.25);

    // Bottom caustic: accent light bouncing up into the lower glass.
    let caustic_depth = (rect.height() * 0.09)
        .clamp(2.0, 10.0)
        .min(rect.height() * 0.5 - inset - 0.5)
        .max(0.5);
    let [ar, ag, ab, _] = palette.accent_hover.to_srgba_unmultiplied();
    let caustic_peak =
        (if dark { 48.0 } else { 30.0 } * strength * (1.0 + 0.7 * pulse)).clamp(0.0, 120.0);
    let caustic_color = |point: egui::Pos2| {
        let t = ((point.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        let hx = ((point.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let across = 1.0 - ((hx - 0.5) * 1.7).abs().min(1.0);
        let weight = ((t - 0.56) / 0.44).clamp(0.0, 1.0).powf(1.8) * (0.35 + 0.65 * across);
        let alpha = (caustic_peak * weight).round().clamp(0.0, 255.0) as u8;
        let lift = |accent: u8| -> u8 { (f32::from(accent) * 0.55 + 255.0 * 0.45).round() as u8 };
        Color32::from_rgba_unmultiplied(lift(ar), lift(ag), lift(ab), alpha)
    };
    paint_ring(
        painter,
        rect.shrink(inset),
        (radius_f - inset).max(0.0),
        rect.shrink(inset + caustic_depth),
        (radius_f - inset - caustic_depth).max(0.0),
        &caustic_color,
        &|_| Color32::TRANSPARENT,
    );

    // Crisp inner top highlight, biased toward the upper-left light source.
    let line = 1.1_f32;
    let peak = if dark { 208.0 } else { 238.0 };
    let highlight_weight = |point: egui::Pos2| -> f32 {
        let t = ((point.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        let hx = ((point.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let top = (1.0 - (t / 0.58).clamp(0.0, 1.0)).powf(1.6);
        let bias = 0.60 + 0.40 * (1.0 - ((hx - 0.30) / 0.70).abs().min(1.0));
        top * bias * strength
    };
    let white = |point: egui::Pos2, factor: f32| {
        let alpha = (peak * highlight_weight(point) * factor)
            .round()
            .clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
    };
    paint_ring(
        painter,
        rect.shrink(inset),
        (radius_f - inset).max(0.0),
        rect.shrink(inset + line),
        (radius_f - inset - line).max(0.0),
        &|point| white(point, 1.0),
        &|point| white(point, 0.38),
    );

    // Outer hairline: keeps the glass pane bounded on both light and dark.
    let [or, og, ob, oa] = palette.outline.to_srgba_unmultiplied();
    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(
                or,
                og,
                ob,
                ((f32::from(oa) * 0.88) * (0.55 + 0.45 * strength))
                    .round()
                    .clamp(0.0, 255.0) as u8,
            ),
        ),
        StrokeKind::Inside,
    );
}

/// A ring between two rounded rectangles, each corner of the outer outline
/// joined to its counterpart on the inner one. Colours are sampled at every
/// point so a single band can carry a directional gradient.
fn paint_ring(
    painter: &Painter,
    outer: Rect,
    outer_radius: f32,
    inner: Rect,
    inner_radius: f32,
    outer_color: &dyn Fn(egui::Pos2) -> Color32,
    inner_color: &dyn Fn(egui::Pos2) -> Color32,
) {
    if outer.width() <= 1.0
        || outer.height() <= 1.0
        || inner.width() <= 1.0
        || inner.height() <= 1.0
    {
        return;
    }
    let outer_points = rounded_perimeter(outer, outer_radius, 8);
    let inner_points = rounded_perimeter(inner, inner_radius, 8);
    if outer_points.len() != inner_points.len() {
        return;
    }
    let mut mesh = Mesh::default();
    for index in 0..outer_points.len() {
        let next = (index + 1) % outer_points.len();
        let base = mesh.vertices.len() as u32;
        for (point, color) in [
            (outer_points[index], outer_color(outer_points[index])),
            (outer_points[next], outer_color(outer_points[next])),
            (inner_points[next], inner_color(inner_points[next])),
            (inner_points[index], inner_color(inner_points[index])),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: point,
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Frosted-glass grain: a tiny repeating texture of faint light and dark
/// specks, fanned inside the rounded outline so nothing spills at corners.
fn paint_grain(painter: &Painter, rect: Rect, radius_f: f32, alpha: f32) {
    let alpha = alpha.round().clamp(0.0, 255.0) as u8;
    if alpha == 0 {
        return;
    }
    let ctx = painter.ctx();
    let grain = grain_texture(ctx);
    const TILE: f32 = 64.0;
    let uv = |point: egui::Pos2| {
        pos2(
            (point.x - rect.left()) / TILE,
            (point.y - rect.top()) / TILE,
        )
    };
    let tint = Color32::from_white_alpha(alpha);
    let points = rounded_perimeter(rect, radius_f, 8);
    let mut mesh = Mesh::with_texture(grain.id());
    let center = rect.center();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: uv(center),
        color: tint,
    });
    for point in &points {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *point,
            uv: uv(*point),
            color: tint,
        });
    }
    for index in 0..points.len() {
        let next = (index + 1) % points.len();
        mesh.add_triangle(0, index as u32 + 1, next as u32 + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn grain_texture(ctx: &Context) -> TextureHandle {
    let id = Id::unique("glass-grain-texture");
    if let Some(handle) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return handle;
    }
    const SIDE: usize = 96;
    let mut rgba = Vec::with_capacity(SIDE * SIDE * 4);
    let mut state: u32 = 0x9e37_79b9;
    for _ in 0..SIDE * SIDE {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let bits = state >> 15;
        let level = (bits & 0xff) as f32 / 255.0;
        let speck = ((level - 0.32).max(0.0) / 0.68 * 120.0).round() as u8;
        if bits & 0x100 != 0 {
            rgba.extend_from_slice(&[255, 255, 255, speck]);
        } else {
            rgba.extend_from_slice(&[0, 0, 0, speck]);
        }
    }
    let image = ColorImage::from_rgba_unmultiplied([SIDE, SIDE], &rgba);
    let handle = ctx.load_texture(
        "glass-grain",
        image,
        TextureOptions {
            magnification: TextureFilter::Linear,
            minification: TextureFilter::Linear,
            wrap_mode: TextureWrapMode::Repeat,
            mipmap_mode: None,
        },
    );
    ctx.data_mut(|data| data.insert_temp(id, handle.clone()));
    handle
}

/// Fills a rounded control inside glass with a faint top-to-bottom sheen
/// and a hairline edge, for selected rows and softly raised pills.
pub fn paint_soft_pill(
    painter: &Painter,
    rect: Rect,
    radius: u8,
    fill: Color32,
    palette: &Palette,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let corner = CornerRadius::same(radius);
    let radius_f = f32::from(radius)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let strength = f32::from(fill.a()) / 255.0;
    painter.rect_filled(rect, corner, fill);
    // A thin top light inside the selected sliver, like the rim of a lens.
    let top_light = if palette.dark { 38.0 } else { 64.0 } * strength;
    let inset = 0.8_f32.min(rect.width() * 0.25).min(rect.height() * 0.25);
    paint_ring(
        painter,
        rect.shrink(inset),
        (radius_f - inset).max(0.0),
        rect.shrink(inset + 1.2),
        (radius_f - inset - 1.2).max(0.0),
        &|point| {
            let alpha = (top_light * top_edge_weight(point, rect)).round() as u8;
            Color32::from_white_alpha(alpha)
        },
        &|_| Color32::TRANSPARENT,
    );
    let [r, g, b, a] = palette.outline.to_srgba_unmultiplied();
    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(r, g, b, (f32::from(a) * strength).round() as u8),
        ),
        StrokeKind::Inside,
    );
}

/// A rounded-rectangle fan at the corners that fades `top` into `bottom`
/// vertically across `rect`.
fn paint_rounded_veil(painter: &Painter, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let points = rounded_perimeter(rect, radius, 6);
    let mut mesh = Mesh::default();
    let center = rect.center();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: vertical_mix(top, bottom, 0.5),
    });
    for point in &points {
        let t = ((point.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *point,
            uv: egui::epaint::WHITE_UV,
            color: vertical_mix(top, bottom, t),
        });
    }
    for index in 0..points.len() {
        let next = (index + 1) % points.len();
        mesh.add_triangle(0, index as u32 + 1, next as u32 + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn vertical_mix(top: Color32, bottom: Color32, t: f32) -> Color32 {
    let [tr, tg, tb, ta] = top.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = bottom.to_srgba_unmultiplied();
    let mix = |a: u8, b: u8| {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
            .clamp(0.0, 255.0)
            .round() as u8
    };
    Color32::from_rgba_unmultiplied(mix(tr, br), mix(tg, bg), mix(tb, bb), mix(ta, ba))
}

/// Points around a rounded rectangle clockwise, starting on the left edge
/// just below the top-left corner, with `steps` segments per corner.
fn rounded_perimeter(rect: Rect, radius: f32, steps: usize) -> Vec<egui::Pos2> {
    use std::f32::consts::PI;
    let r = radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(0.0);
    let steps = steps.max(1);
    if r < 0.5 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    let corners = [
        (pos2(rect.left() + r, rect.top() + r), PI, 1.5 * PI),
        (pos2(rect.right() - r, rect.top() + r), 1.5 * PI, 2.0 * PI),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, 0.5 * PI),
        (pos2(rect.left() + r, rect.bottom() - r), 0.5 * PI, PI),
    ];
    let mut points = Vec::with_capacity(corners.len() * (steps + 1));
    for (center, start, end) in corners {
        for step in 0..=steps {
            let angle = start + (end - start) * (step as f32 / steps as f32);
            points.push(pos2(center.x + r * angle.cos(), center.y + r * angle.sin()));
        }
    }
    points
}

/// Paints the floating glass card of a side panel, inset from the window
/// edge, and returns its rect.
pub fn floating_panel(ui: &egui::Ui, palette: &Palette, fill: Color32, inset: f32) -> Rect {
    let rect = ui.max_rect().shrink2(vec2(inset, inset));
    paint_card(ui.painter(), rect, PANEL_RADIUS, fill, palette);
    rect
}

/// The same colour, nearly opaque, for masking scrolled content behind art
/// without the wallpaper bleeding through the mask.
pub fn dense(color: Color32) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, 0xf2)
}

/// A scoped child ui laid out top-down inside `rect`.
pub fn child_ui(ui: &mut egui::Ui, rect: Rect) -> egui::Ui {
    ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    )
}

/// A soft accent bloom painted behind a row, from the blob texture.
pub fn paint_bloom(ctx: &Context, painter: &Painter, rect: Rect, color: Color32, alpha: f32) {
    if alpha <= 0.002 {
        return;
    }
    let blob = blob_texture(ctx);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let tint = Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    );
    painter.image(blob.id(), rect, uv, tint);
}
