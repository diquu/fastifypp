//! Liquid glass: a full-window blurred album-art backdrop with slow drifting
//! colour light, and the translucent rounded cards the interface floats on it.

use egui::{
    Color32, ColorImage, Context, CornerRadius, Mesh, Painter, Rect, Stroke, StrokeKind,
    TextureHandle, TextureId, TextureOptions, Vec2, pos2, vec2,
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
    let time = if reduced {
        0.0
    } else {
        ctx.input(|input| input.time) as f32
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
        Backdrop::Window,
    );
    if !reduced && app.now_playing().is_some_and(|now| now.playing) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// Paints the richer full-window backdrop full-screen lyrics sit on.
pub fn paint_lyrics_backdrop(app: &mut App, ui: &egui::Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    let palette = Palette::dark();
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
    let time = if reduced {
        0.0
    } else {
        ctx.input(|input| input.time) as f32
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
        Backdrop::Lyrics,
    );
    if !reduced && app.now_playing().is_some_and(|now| now.playing) {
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

    paint_blobs(ctx, painter, rect, palette, raw_palette, accent, time, mode);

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

/// Paints the slow drifting colour lights over the blurred art.
#[allow(clippy::too_many_arguments)]
pub fn paint_blobs(
    ctx: &Context,
    painter: &Painter,
    rect: Rect,
    palette: &Palette,
    raw_palette: &[[u8; 3]],
    accent: Option<Color32>,
    time: f32,
    mode: Backdrop,
) {
    let blob = blob_texture(ctx);
    let colors = blob_colors(palette, raw_palette, accent);
    let dark = palette.dark || mode == Backdrop::Lyrics;
    let alpha = match (mode, dark) {
        (Backdrop::Lyrics, _) => 80.0,
        (Backdrop::Window, true) => 56.0,
        (Backdrop::Window, false) => 44.0,
    };
    let span = rect.width().hypot(rect.height()) * 0.5;
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    for spec in &BLOBS {
        let x = spec.x + 0.075 * (time * spec.speed_x + spec.phase).sin();
        let y = spec.y + 0.065 * (time * spec.speed_y + spec.phase * 1.3).cos();
        let center = pos2(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        );
        let radius = spec.radius * span * (1.0 + 0.06 * (time * 0.11 + spec.phase).sin());
        let color = colors[spec.slot % colors.len()];
        let tint = Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            (alpha * color.a() as f32 / 255.0).round() as u8,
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

/// Paints a floating rounded glass card: a soft shadow, a translucent fill,
/// a lighter top and denser base, a gloss across the top and crisp bright rims.
pub fn paint_card(painter: &Painter, rect: Rect, radius: u8, fill: Color32, palette: &Palette) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let corner = CornerRadius::same(radius);
    painter.add(
        egui::epaint::Shadow {
            offset: [0, if palette.dark { 14 } else { 9 }],
            blur: if palette.dark { 42 } else { 30 },
            spread: 0,
            color: palette.shadow,
        }
        .as_shape(rect, corner),
    );
    painter.rect_filled(rect, corner, fill);
    paint_glass_finish(painter, rect, radius, palette);
}

/// The glossy top light, depth veil, bright rim light and faint lower edge
/// that turn a flat translucent fill into frosted liquid glass. Safe to call
/// on any rounded rectangle: panels, cards, pills and tiles.
pub fn paint_glass_finish(painter: &Painter, rect: Rect, radius: u8, palette: &Palette) {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let corner = CornerRadius::same(radius);
    let radius_f = f32::from(radius)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    // A pane catches light at the top and thickens toward its base, so the
    // fill reads as a solid sheet instead of a flat wash.
    let (top_veil, bottom_veil) = if palette.dark {
        (Color32::from_white_alpha(18), Color32::from_black_alpha(38))
    } else {
        (Color32::from_white_alpha(66), Color32::from_white_alpha(8))
    };
    paint_rounded_veil(painter, rect, radius_f, top_veil, bottom_veil);

    // Soft light pooling along the top, like a bright room reflected in
    // the glass. Kept inside the rounded shoulder so no light spills past
    // the card's corners.
    let blob = blob_texture(painter.ctx());
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let inset = (radius_f * 0.35).min(rect.width() * 0.2);
    let band = (rect.height() * 0.52)
        .clamp(10.0, 120.0)
        .min(rect.height() - 1.0);
    let gloss = Rect::from_min_max(
        pos2(rect.left() + inset, rect.top() + 0.5),
        pos2(rect.right() - inset, rect.top() + band),
    );
    let gloss_alpha: f32 = if palette.dark { 0.20 } else { 0.48 };
    painter.image(
        blob.id(),
        gloss,
        uv,
        Color32::from_white_alpha((gloss_alpha * 255.0).round() as u8),
    );
    paint_rim(painter, rect, corner, palette);
}

/// The hairline rim and specular edge light that outline a pane of glass.
/// The light follows the rounded outline: brightest along the top shoulder,
/// cooler down the sides and faintly accent-tinted along the base.
pub fn paint_rim(painter: &Painter, rect: Rect, corner: CornerRadius, palette: &Palette) {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(1.0, palette.outline),
        StrokeKind::Inside,
    );
    let radius = f32::from(corner.nw)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let thickness = 1.5_f32.min(rect.width() * 0.25).min(rect.height() * 0.25);
    let outer = rounded_perimeter(rect, radius, 6);
    let inner = rounded_perimeter(rect.shrink(thickness), (radius - thickness).max(0.0), 6);
    let mut mesh = Mesh::default();
    for index in 0..outer.len() {
        let next = (index + 1) % outer.len();
        let (o0, o1) = (outer[index], outer[next]);
        let (i0, i1) = (inner[index], inner[next]);
        let base = mesh.vertices.len() as u32;
        for (point, color) in [
            (o0, rim_light(o0, rect, palette)),
            (o1, rim_light(o1, rect, palette)),
            (i1, rim_light(i1, rect, palette)),
            (i0, rim_light(i0, rect, palette)),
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

/// The rim light at one point of the rounded outline: white along the top,
/// fading toward the base, with a faint accent bounce along the lower edge.
fn rim_light(point: egui::Pos2, rect: Rect, palette: &Palette) -> Color32 {
    let top = 1.0 - ((point.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    let across = ((point.x - rect.center().x) / (rect.width() * 0.5).max(1.0)).clamp(-1.0, 1.0);
    let shoulder = 1.0 - 0.32 * across * across;
    let highlight = top.powf(2.1) * shoulder;
    let [ar, ag, ab, _] = palette.accent.to_srgba_unmultiplied();
    let bounce = (1.0 - top).powf(2.6) * 0.62;
    let channel = |white: f32, accent: u8| {
        (white * (1.0 - bounce) + f32::from(accent) * bounce)
            .clamp(0.0, 255.0)
            .round() as u8
    };
    let alpha = if palette.dark {
        10.0 + 132.0 * highlight
    } else {
        28.0 + 208.0 * highlight
    };
    Color32::from_rgba_unmultiplied(
        channel(255.0, ar),
        channel(255.0, ag),
        channel(255.0, ab),
        alpha.clamp(0.0, 255.0).round() as u8,
    )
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
    let sheen = if palette.dark { 20.0 } else { 72.0 };
    paint_rounded_veil(
        painter,
        rect,
        radius_f,
        Color32::from_white_alpha((sheen * strength).round() as u8),
        Color32::TRANSPARENT,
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
