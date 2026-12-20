//! The lyric share card: the line being sung over the track's cover, behind
//! a pane of glass with the fastify++ mark, rendered off the UI thread as a
//! PNG for saving or copying to the clipboard.

use std::ops::Range;
use std::sync::LazyLock;

use harfrust::{Direction, ShapeOptions, ShaperData, UnicodeBuffer};
use skrifa::MetadataProvider as _;
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use tiny_skia::{
    Color, FillRule, FilterQuality, IntSize, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint,
    Stroke, Transform,
};
use unicode_bidi::{Level, ParagraphBidiInfo};

use crate::lyrics::Lyrics;

/// The card is square, so it fits a chat bubble, a post or a story crop.
pub const SIDE: u32 = 1080;

const CARD_X: f32 = 56.0;
const CARD_Y: f32 = 56.0;
const CARD_SIDE: f32 = SIDE as f32 - 2.0 * 56.0;
const CARD_RADIUS: f32 = 44.0;
const INNER_LEFT: f32 = 112.0;
const INNER_RIGHT: f32 = SIDE as f32 - 112.0;
const CENTER_X: f32 = SIDE as f32 / 2.0;

const COVER_SIDE: f32 = 392.0;
const COVER_TOP: f32 = 190.0;
const COVER_RADIUS: f32 = 30.0;

const RULE_TOP: f32 = 616.0;
const LYRIC_CENTER_Y: f32 = 746.0;
const LYRIC_MAX_WIDTH: f32 = 856.0;
const LYRIC_MAX_LINES: usize = 3;
const LYRIC_WEIGHT: f32 = 650.0;
const LYRIC_SIZES: [f32; 6] = [54.0, 49.0, 44.0, 39.0, 34.0, 30.0];

const TITLE_BASELINE: f32 = 906.0;
const ARTIST_BASELINE: f32 = 956.0;

const LOGO_SIDE: f32 = 54.0;
const LOGO_TOP: f32 = 99.0;

/// The palette's dark accent, which fastify++ uses for highlights.
const ACCENT: (u8, u8, u8) = (167, 139, 250);

/// What the card says: the current lyric line and the track it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub line: String,
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// A finished card: the PNG handed to the save dialog, and the same picture
/// as straight RGBA pixels for the clipboard, which takes an image rather
/// than a file.
#[derive(Clone, Debug)]
pub struct Rendered {
    pub png: Vec<u8>,
    pub rgba: Vec<u8>,
}

/// What to do with a finished card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Clipboard,
    File,
}

/// The render in flight. A newer share replaces the one being waited for,
/// so an older answer that arrives late is ignored.
#[derive(Default, Debug)]
pub struct Jobs {
    next: u64,
    pending: Option<(u64, Pending)>,
}

impl Jobs {
    /// Records a card being rendered and returns the request it answers.
    /// `file_name` is only used when the card is for a file. A newer share
    /// replaces the one being waited for, so an older answer is ignored.
    pub fn start(&mut self, destination: Destination, file_name: impl Into<String>) -> u64 {
        self.next = self.next.wrapping_add(1);
        let request = self.next;
        self.pending = Some((
            request,
            Pending {
                destination,
                file_name: file_name.into(),
            },
        ));
        request
    }

    /// Takes what to do with `request`, when it is still the one wanted.
    pub fn take(&mut self, request: u64) -> Option<(Destination, String)> {
        match self.pending.take() {
            Some((pending, job)) if pending == request => Some((job.destination, job.file_name)),
            other => {
                self.pending = other;
                None
            }
        }
    }

    /// Whether a card is being rendered.
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }
}

#[derive(Debug)]
struct Pending {
    destination: Destination,
    file_name: String,
}

/// The line to put on the card at the playback position: the sung line, the
/// last line with words when an instrumental gap is showing, or the first
/// line before the singing starts. Lyrics with no words at all give none.
pub fn current_line(lyrics: &Lyrics, position_ms: u32) -> Option<String> {
    let active = lyrics.active_line(position_ms).unwrap_or(0);
    let words = |index: &usize| {
        lyrics
            .lines
            .get(*index)
            .map(|line| line.text.trim())
            .filter(|text| !text.is_empty())
    };
    (0..=active)
        .rev()
        .find_map(|index| words(&index))
        .or_else(|| (active + 1..lyrics.lines.len()).find_map(|index| words(&index)))
        .map(str::to_owned)
}

/// A filename for the save dialog that keeps the title readable and cannot
/// leave the chosen folder.
pub fn suggested_file_name(card: &Card) -> String {
    let title = card.title.trim();
    let raw = if title.is_empty() {
        "fastify++".to_string()
    } else {
        format!("{title} - fastify++")
    };
    let cleaned: String = raw
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                ' '
            } else {
                character
            }
        })
        .collect();
    let mut stem: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    stem = stem
        .trim_matches(|character: char| character == ' ' || character == '.')
        .chars()
        .take(80)
        .collect();
    if stem.is_empty() {
        stem.push_str("fastify++");
    }
    format!("{stem}.png")
}

/// The chosen save path with a PNG extension, so a name typed without one
/// still opens as a picture.
pub fn png_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut path = path.to_path_buf();
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    {
        path.set_extension("png");
    }
    path
}

/// Renders `card` at [`SIDE`] square. `art` is the track's cover art as it
/// was downloaded; when it is absent or cannot be read the card uses a dark
/// green-black gradient instead, so a share never fails over artwork.
pub fn render(card: &Card, art: Option<&[u8]>) -> Result<Rendered, String> {
    let art = art.and_then(|bytes| crate::images::decode(bytes).ok());
    let background = match &art {
        Some(image) => artwork_background(image),
        None => fallback_background(),
    };
    let size =
        IntSize::from_wh(SIDE, SIDE).ok_or_else(|| "Couldn't make the lyric card.".to_string())?;
    let mut pixmap = Pixmap::from_vec(background, size)
        .ok_or_else(|| "Couldn't make the lyric card.".to_string())?;

    paint_glass(&mut pixmap);
    if let Some(image) = &art {
        draw_cover(&mut pixmap, image);
    }
    paint_text(&mut pixmap, card);

    let png = pixmap
        .encode_png()
        .map_err(|error| format!("Couldn't make the lyric card: {error}"))?;
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    Ok(Rendered { png, rgba })
}

fn artwork_background(art: &image::DynamicImage) -> Vec<u8> {
    let small = art
        .resize_to_fill(270, 270, image::imageops::FilterType::Triangle)
        .blur(12.0);
    let scaled = small
        .resize_exact(SIDE, SIDE, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let dark = [9.0f32, 11.0, 12.0];
    let mut out = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for (index, pixel) in scaled.pixels().enumerate() {
        let x = index as u32 % SIDE;
        let y = index as u32 / SIDE;
        let nx = x as f32 / (SIDE - 1) as f32 * 2.0 - 1.0;
        let ny = y as f32 / (SIDE - 1) as f32 * 2.0 - 1.0;
        let vignette = 1.0 - 0.38 * ((nx * nx + ny * ny) / 2.0).min(1.0);
        let keep = 0.46 * vignette;
        let alpha = f32::from(pixel.0[3]) / 255.0;
        for (channel, tone) in dark.iter().copied().enumerate() {
            let source = f32::from(pixel.0[channel]) * alpha + tone * (1.0 - alpha);
            let value = source * keep + tone * (1.0 - keep);
            out.push(value.round().clamp(0.0, 255.0) as u8);
        }
        out.push(255);
    }
    out
}

fn fallback_background() -> Vec<u8> {
    let accent = [
        f32::from(ACCENT.0),
        f32::from(ACCENT.1),
        f32::from(ACCENT.2),
    ];
    let green = [29.0f32, 185.0, 84.0];
    let side = SIDE as f32;
    let mut out = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        let t = y as f32 / (side - 1.0);
        let base = [
            15.0 + (7.0 - 15.0) * t,
            18.0 + (9.0 - 18.0) * t,
            16.0 + (9.0 - 16.0) * t,
        ];
        for x in 0..SIDE {
            let dx = (x as f32 - 140.0) / 760.0;
            let dy = (y as f32 - 60.0) / 760.0;
            let glow = (1.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0).powf(2.2) * 0.34;
            let gx = (x as f32 - 985.0) / 620.0;
            let gy = (y as f32 - 1030.0) / 620.0;
            let emerald = (1.0 - (gx * gx + gy * gy).sqrt()).clamp(0.0, 1.0).powf(2.4) * 0.16;
            for (channel, value) in base.iter().enumerate() {
                let mut lit = *value + accent[channel] * glow + green[channel] * emerald;
                if channel == 2 {
                    lit += 10.0 * glow;
                }
                out.push(lit.round().clamp(0.0, 255.0) as u8);
            }
            out.push(255);
        }
    }
    out
}

fn paint_glass(pixmap: &mut Pixmap) {
    let panel = rounded_rect(CARD_X, CARD_Y, CARD_SIDE, CARD_SIDE, CARD_RADIUS);
    fill_path(pixmap, &panel, rgba(14, 16, 19, 152));
    stroke_path(pixmap, &panel, rgba(255, 255, 255, 38), 2.0);
    let inner = rounded_rect(
        CARD_X + 10.0,
        CARD_Y + 10.0,
        CARD_SIDE - 20.0,
        CARD_SIDE - 20.0,
        CARD_RADIUS - 8.0,
    );
    stroke_path(pixmap, &inner, rgba(255, 255, 255, 14), 1.0);
}

fn draw_cover(pixmap: &mut Pixmap, art: &image::DynamicImage) {
    let x = ((SIDE as f32 - COVER_SIDE) / 2.0).round();
    let y = COVER_TOP;
    let shadow = rounded_rect(
        x - 6.0,
        y + 12.0,
        COVER_SIDE + 12.0,
        COVER_SIDE,
        COVER_RADIUS + 6.0,
    );
    fill_path(pixmap, &shadow, rgba(0, 0, 0, 86));

    let cover = art
        .resize_to_fill(
            COVER_SIDE as u32,
            COVER_SIDE as u32,
            image::imageops::FilterType::Lanczos3,
        )
        .to_rgba8();
    let premultiplied = premultiply(cover);
    let Some(cover_pixmap) = Pixmap::from_vec(
        premultiplied,
        IntSize::from_wh(COVER_SIDE as u32, COVER_SIDE as u32).unwrap(),
    ) else {
        return;
    };
    let Some(mut mask) = Mask::new(SIDE, SIDE) else {
        return;
    };
    let clip = rounded_rect(x, y, COVER_SIDE, COVER_SIDE, COVER_RADIUS);
    mask.fill_path(&clip, FillRule::Winding, true, Transform::identity());
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    pixmap.draw_pixmap(
        x as i32,
        y as i32,
        cover_pixmap.as_ref(),
        &paint,
        Transform::identity(),
        Some(&mask),
    );
    stroke_path(pixmap, &clip, rgba(255, 255, 255, 44), 2.0);
}

fn premultiply(image: image::RgbaImage) -> Vec<u8> {
    let mut bytes = image.into_raw();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        pixel[0] = (u16::from(pixel[0]) * alpha / 255) as u8;
        pixel[1] = (u16::from(pixel[1]) * alpha / 255) as u8;
        pixel[2] = (u16::from(pixel[2]) * alpha / 255) as u8;
    }
    bytes
}

fn logo_image() -> Option<&'static image::RgbaImage> {
    static LOGO: LazyLock<Option<image::RgbaImage>> = LazyLock::new(|| {
        crate::images::decode(include_bytes!("../assets/logo.png"))
            .ok()
            .map(|image| {
                image
                    .resize_exact(
                        LOGO_SIDE as u32,
                        LOGO_SIDE as u32,
                        image::imageops::FilterType::Lanczos3,
                    )
                    .to_rgba8()
            })
    });
    LOGO.as_ref()
}

fn draw_logo(pixmap: &mut Pixmap) {
    let x = INNER_LEFT;
    let y = LOGO_TOP;
    if let Some(disc) = PathBuilder::from_circle(
        x + LOGO_SIDE / 2.0,
        y + LOGO_SIDE / 2.0,
        LOGO_SIDE / 2.0 + 2.0,
    ) {
        fill_path(pixmap, &disc, rgba(255, 255, 255, 236));
    }
    let Some(logo) = logo_image() else {
        return;
    };
    let premultiplied = premultiply(logo.clone());
    let Some(logo_pixmap) = Pixmap::from_vec(
        premultiplied,
        IntSize::from_wh(LOGO_SIDE as u32, LOGO_SIDE as u32).unwrap(),
    ) else {
        return;
    };
    pixmap.draw_pixmap(
        x as i32,
        y as i32,
        logo_pixmap.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

fn paint_text(pixmap: &mut Pixmap, card: &Card) {
    draw_logo(pixmap);
    let faces = faces();
    if faces.faces.is_empty() {
        return;
    }

    let wordmark_x = INNER_LEFT + LOGO_SIDE + 16.0;
    let wordmark = faces.shape_line("fastify++", 34.0, 700.0);
    faces.draw_line(
        pixmap,
        &wordmark,
        wordmark_x,
        140.0,
        TextStyle {
            size: 34.0,
            weight: 700.0,
            color: rgba(255, 255, 255, 246),
        },
    );

    let album = normalize(&card.album);
    if !album.is_empty() {
        let album = faces.ellipsize(&album, 22.0, 400.0, 460.0);
        let line = faces.shape_line(&album, 22.0, 400.0);
        faces.draw_line(
            pixmap,
            &line,
            INNER_RIGHT - line.width,
            137.0,
            TextStyle {
                size: 22.0,
                weight: 400.0,
                color: rgba(255, 255, 255, 142),
            },
        );
    }

    let rule = rounded_rect(CENTER_X - 32.0, RULE_TOP, 64.0, 5.0, 2.5);
    let (red, green, blue) = ACCENT;
    fill_path(pixmap, &rule, rgba(red, green, blue, 255));

    let lyric = normalize(&card.line);
    let (lyric_size, lyric_lines) = faces.fit_lyric(&lyric);
    let (ascent, descent) = faces.vertical_metrics(lyric_size, LYRIC_WEIGHT);
    let line_height = lyric_size * 1.26;
    let block_height = line_height * lyric_lines.len() as f32;
    let top = LYRIC_CENTER_Y - block_height / 2.0;
    let leading = (line_height - (ascent + descent)).max(0.0) * 0.5;
    for (index, text) in lyric_lines.iter().enumerate() {
        let baseline = top + leading + ascent + line_height * index as f32;
        faces.draw_centered(
            pixmap,
            text,
            CENTER_X,
            baseline,
            TextStyle {
                size: lyric_size,
                weight: LYRIC_WEIGHT,
                color: rgba(255, 255, 255, 255),
            },
        );
    }

    let title = normalize(&card.title);
    if !title.is_empty() {
        let title = faces.ellipsize(&title, 38.0, 700.0, LYRIC_MAX_WIDTH);
        faces.draw_centered(
            pixmap,
            &title,
            CENTER_X,
            TITLE_BASELINE,
            TextStyle {
                size: 38.0,
                weight: 700.0,
                color: rgba(255, 255, 255, 250),
            },
        );
    }
    let artist = normalize(&card.artist);
    if !artist.is_empty() {
        let artist = faces.ellipsize(&artist, 28.0, 400.0, LYRIC_MAX_WIDTH);
        faces.draw_centered(
            pixmap,
            &artist,
            CENTER_X,
            ARTIST_BASELINE,
            TextStyle {
                size: 28.0,
                weight: 400.0,
                color: rgba(255, 255, 255, 192),
            },
        );
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

fn rounded_rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Path {
    const KAPPA: f32 = 0.552_284_8;
    let radius = radius.min(width / 2.0).min(height / 2.0).max(0.0);
    let curve = radius * KAPPA;
    let mut builder = PathBuilder::new();
    builder.move_to(x + radius, y);
    builder.line_to(x + width - radius, y);
    builder.cubic_to(
        x + width - radius + curve,
        y,
        x + width,
        y + radius - curve,
        x + width,
        y + radius,
    );
    builder.line_to(x + width, y + height - radius);
    builder.cubic_to(
        x + width,
        y + height - radius + curve,
        x + width - radius + curve,
        y + height,
        x + width - radius,
        y + height,
    );
    builder.line_to(x + radius, y + height);
    builder.cubic_to(
        x + radius - curve,
        y + height,
        x,
        y + height - radius + curve,
        x,
        y + height - radius,
    );
    builder.line_to(x, y + radius);
    builder.cubic_to(x, y + radius - curve, x + radius - curve, y, x + radius, y);
    builder.close();
    builder
        .finish()
        .expect("a rounded rectangle with finite dimensions is a path")
}

fn fill_path(pixmap: &mut Pixmap, path: &Path, color: Color) {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    pixmap.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

fn stroke_path(pixmap: &mut Pixmap, path: &Path, color: Color, width: f32) {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    let stroke = Stroke {
        width,
        ..Stroke::default()
    };
    pixmap.stroke_path(path, &paint, &stroke, Transform::identity(), None);
}

/// Collects a glyph outline into a path at its place on the card, turned
/// the right way up from the font's y-up coordinates.
struct Pen {
    builder: PathBuilder,
    x: f32,
    baseline: f32,
}

impl Pen {
    fn new(x: f32, baseline: f32) -> Self {
        Self {
            builder: PathBuilder::new(),
            x,
            baseline,
        }
    }

    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x, self.baseline - y)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.builder.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.builder.line_to(x, y);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (cx0, cy0) = self.at(cx0, cy0);
        let (x, y) = self.at(x, y);
        self.builder.quad_to(cx0, cy0, x, y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (cx0, cy0) = self.at(cx0, cy0);
        let (cx1, cy1) = self.at(cx1, cy1);
        let (x, y) = self.at(x, y);
        self.builder.cubic_to(cx0, cy0, cx1, cy1, x, y);
    }

    fn close(&mut self) {
        self.builder.close();
    }
}

struct Face {
    font: skrifa::FontRef<'static>,
    shaper: ShaperData,
    upem: f32,
    /// How much larger or smaller than Inter the face draws, as the
    /// interface's own text fallbacks are sized.
    scale: f32,
    /// Whether the face has a `wght` axis to instance.
    variable: bool,
}

struct Glyph {
    face: usize,
    id: u32,
    x: f32,
    /// The shaper's upward offset from the baseline, in card pixels.
    y: f32,
}

struct ShapedLine {
    glyphs: Vec<Glyph>,
    width: f32,
}

/// Size, weight, and colour of one run of card text.
#[derive(Clone, Copy)]
struct TextStyle {
    size: f32,
    weight: f32,
    color: Color,
}

struct FaceSet {
    faces: Vec<Face>,
}

fn faces() -> &'static FaceSet {
    static FACES: LazyLock<FaceSet> = LazyLock::new(FaceSet::load);
    &FACES
}

fn inter_coords(font: &skrifa::FontRef<'static>, weight: f32) -> Vec<NormalizedCoord> {
    font.axes()
        .iter()
        .map(|axis| {
            let value = if axis.tag() == skrifa::Tag::new(b"wght") {
                weight
            } else {
                axis.default_value()
            };
            axis.normalize(value)
        })
        .collect()
}

impl FaceSet {
    fn load() -> Self {
        let mut faces = Vec::new();
        let mut push = |bytes: &'static [u8], index: u32, scale: f32| {
            let Ok(font) = skrifa::FontRef::from_index(bytes, index) else {
                return;
            };
            let upem = font
                .metrics(Size::unscaled(), LocationRef::default())
                .units_per_em
                .max(1) as f32;
            let shaper = ShaperData::new(&font);
            let variable = font
                .axes()
                .iter()
                .any(|axis| axis.tag() == skrifa::Tag::new(b"wght"));
            faces.push(Face {
                font,
                shaper,
                upem,
                scale,
                variable,
            });
        };
        push(fastframe_fonts::INTER, 0, 1.0);
        push(include_bytes!("../assets/fonts/NotoEmoji.ttf"), 0, 1.0);
        for fallback in fastframe_fonts::system::fallbacks() {
            push(fallback.bytes, fallback.index, fallback.scale);
        }
        Self { faces }
    }

    fn face_for(&self, character: char) -> (usize, char) {
        match self
            .faces
            .iter()
            .position(|face| face.font.charmap().map(character).is_some())
        {
            Some(index) => (index, character),
            None => (0, '?'),
        }
    }

    fn segments(&self, text: &str, rtl: bool) -> Vec<(usize, String)> {
        let mut segments: Vec<(usize, String)> = Vec::new();
        for character in text.chars() {
            let (index, drawn) = self.face_for(character);
            match segments.last_mut() {
                Some((face, run)) if *face == index => run.push(drawn),
                _ => segments.push((index, drawn.to_string())),
            }
        }
        if rtl {
            segments.reverse();
        }
        segments
    }

    fn shape_line(&self, text: &str, size: f32, weight: f32) -> ShapedLine {
        let mut glyphs = Vec::new();
        let mut pen = 0.0f32;
        if self.faces.is_empty() || text.is_empty() {
            return ShapedLine { glyphs, width: 0.0 };
        }
        for (rtl, run) in bidi_runs(text) {
            for (index, segment) in self.segments(&text[run], rtl) {
                let face = &self.faces[index];
                let face_size = size * face.scale;
                let unit_scale = face_size / face.upem;
                let instance = face.variable.then(|| {
                    harfrust::ShaperInstance::from_variations(&face.font, [("wght", weight)])
                });
                let mut buffer = UnicodeBuffer::new();
                buffer.push_str(&segment);
                buffer.guess_segment_properties();
                buffer.set_direction(if rtl {
                    Direction::RightToLeft
                } else {
                    Direction::LeftToRight
                });
                let shaper = face
                    .shaper
                    .shaper(&face.font)
                    .instance(instance.as_ref())
                    .build();
                let shaped = shaper.shape(buffer, ShapeOptions::new());
                for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                    glyphs.push(Glyph {
                        face: index,
                        id: info.glyph_id,
                        x: pen + position.x_offset as f32 * unit_scale,
                        y: position.y_offset as f32 * unit_scale,
                    });
                    pen += position.x_advance as f32 * unit_scale;
                }
            }
        }
        ShapedLine { glyphs, width: pen }
    }

    fn width(&self, text: &str, size: f32, weight: f32) -> f32 {
        self.shape_line(text, size, weight).width
    }

    fn draw_line(
        &self,
        pixmap: &mut Pixmap,
        line: &ShapedLine,
        left: f32,
        baseline: f32,
        style: TextStyle,
    ) {
        if self.faces.is_empty() {
            return;
        }
        let coords = inter_coords(&self.faces[0].font, style.weight);
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(style.color);
        for glyph in &line.glyphs {
            let face = &self.faces[glyph.face];
            let Some(outline) = face
                .font
                .outline_glyphs()
                .get(skrifa::GlyphId::new(glyph.id))
            else {
                continue;
            };
            let face_size = style.size * face.scale;
            let mut pen = Pen::new(left + glyph.x, baseline - glyph.y);
            let location = if glyph.face == 0 && face.variable {
                LocationRef::new(&coords)
            } else {
                LocationRef::default()
            };
            let _ = outline.draw(
                DrawSettings::unhinted(Size::new(face_size), location),
                &mut pen,
            );
            if let Some(path) = pen.builder.finish() {
                pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
    }

    fn draw_centered(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        center_x: f32,
        baseline: f32,
        style: TextStyle,
    ) {
        let line = self.shape_line(text, style.size, style.weight);
        self.draw_line(pixmap, &line, center_x - line.width / 2.0, baseline, style);
    }

    fn vertical_metrics(&self, size: f32, weight: f32) -> (f32, f32) {
        let Some(face) = self.faces.first() else {
            return (size * 0.8, size * 0.2);
        };
        let coords = inter_coords(&face.font, weight);
        let location = if face.variable {
            LocationRef::new(&coords)
        } else {
            LocationRef::default()
        };
        let metrics = face.font.metrics(Size::new(size), location);
        (metrics.ascent, -metrics.descent)
    }

    /// The lyric at the largest size whose wrapped lines fit the card's
    /// lyric area; a line too long for even the smallest size is cut with an
    /// ellipsis on the last line shown.
    fn fit_lyric(&self, text: &str) -> (f32, Vec<String>) {
        for size in LYRIC_SIZES {
            let lines = self.wrap(text, size, LYRIC_WEIGHT, LYRIC_MAX_WIDTH);
            if lines.len() <= LYRIC_MAX_LINES {
                return (size, lines);
            }
        }
        let size = *LYRIC_SIZES.last().unwrap_or(&30.0);
        let mut lines = self.wrap(text, size, LYRIC_WEIGHT, LYRIC_MAX_WIDTH);
        lines.truncate(LYRIC_MAX_LINES);
        if let Some(last) = lines.last_mut() {
            *last = self.cut_with_ellipsis(last, size, LYRIC_WEIGHT, LYRIC_MAX_WIDTH, true);
        }
        (size, lines)
    }

    fn wrap(&self, text: &str, size: f32, weight: f32, max_width: f32) -> Vec<String> {
        let normalized = normalize(text);
        if normalized.is_empty() {
            return Vec::new();
        }
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();
        for word in normalized.split(' ') {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if self.width(&candidate, size, weight) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if self.width(word, size, weight) <= max_width {
                current = word.to_string();
                continue;
            }
            // A word longer than a line, such as unspaced CJK or a long URL,
            // breaks between characters.
            let mut piece = String::new();
            for character in word.chars() {
                let mut trial = piece.clone();
                trial.push(character);
                if !piece.is_empty() && self.width(&trial, size, weight) > max_width {
                    lines.push(std::mem::take(&mut piece));
                }
                piece.push(character);
            }
            current = piece;
        }
        if !current.is_empty() {
            lines.push(current);
        }
        lines
    }

    fn ellipsize(&self, text: &str, size: f32, weight: f32, max_width: f32) -> String {
        self.cut_with_ellipsis(text, size, weight, max_width, false)
    }

    fn cut_with_ellipsis(
        &self,
        text: &str,
        size: f32,
        weight: f32,
        max_width: f32,
        always: bool,
    ) -> String {
        if !always && self.width(text, size, weight) <= max_width {
            return text.to_string();
        }
        let mut characters: Vec<char> = text.chars().collect();
        loop {
            let candidate = format!("{}\u{2026}", characters.iter().collect::<String>());
            if characters.is_empty() || self.width(&candidate, size, weight) <= max_width {
                return candidate;
            }
            characters.pop();
            while characters
                .last()
                .is_some_and(|character| character.is_whitespace())
            {
                characters.pop();
            }
        }
    }
}

/// A line's runs in the order they are drawn, each with whether it reads
/// right to left.
fn bidi_runs(text: &str) -> Vec<(bool, Range<usize>)> {
    if text.is_ascii() {
        return vec![(false, 0..text.len())];
    }
    let info = ParagraphBidiInfo::new(text, None);
    let (levels, runs) = info.visual_runs(0..text.len());
    runs.into_iter()
        .map(|run| {
            let level = levels.get(run.start).copied().unwrap_or(Level::ltr());
            (level.is_rtl(), run)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::Line;

    fn sample() -> Card {
        Card {
            line: "I'll be the one to hold you when the night is cold".into(),
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
        }
    }

    fn image_bytes(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb(color));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    fn count_light(rgba: &[u8], x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> usize {
        let mut count = 0;
        for py in y {
            for px in x.clone() {
                let index = ((py * SIDE + px) * 4) as usize;
                if rgba[index] > 190 && rgba[index + 1] > 190 && rgba[index + 2] > 190 {
                    count += 1;
                }
            }
        }
        count
    }

    #[test]
    fn a_card_is_a_square_png_with_text_on_glass() {
        let rendered = render(&sample(), None).expect("a card renders");
        assert_eq!(rendered.rgba.len(), (SIDE * SIDE * 4) as usize);
        assert!(
            rendered
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );

        let decoded = image::load_from_memory(&rendered.png).expect("a PNG");
        assert_eq!((decoded.width(), decoded.height()), (SIDE, SIDE));

        // The lyric, title and wordmark are drawn in white inside the glass.
        assert!(
            count_light(&rendered.rgba, 112..968, 650..840) > 400,
            "the lyric line is missing"
        );
        assert!(
            count_light(&rendered.rgba, 340..740, 870..970) > 200,
            "the track credit is missing"
        );
        // The glass card covers the middle of the artwork; the corners stay
        // outside the rounded pane.
        let at = |x: u32, y: u32| {
            let index = ((y * SIDE + x) * 4) as usize;
            [
                rendered.rgba[index],
                rendered.rgba[index + 1],
                rendered.rgba[index + 2],
            ]
        };
        assert_ne!(at(8, 8), at(540, 160), "the glass pane must show");
    }

    #[test]
    fn artwork_tints_the_card_and_fills_the_cover() {
        let art = image_bytes(64, 64, [230, 40, 40]);
        let rendered = render(&sample(), Some(&art)).expect("a card with art renders");
        let index = ((8 * SIDE + 8) * 4) as usize;
        let corner = &rendered.rgba[index..index + 4];
        assert!(
            corner[0] > corner[1] * 2 && corner[0] > corner[2] * 2,
            "the blurred red cover should tint the background: {corner:?}"
        );
        let cover_index = (((COVER_TOP as u32 + 200) * SIDE + 540) * 4) as usize;
        let cover = &rendered.rgba[cover_index..cover_index + 4];
        assert!(
            cover[0] > 200 && cover[1] < 60 && cover[2] < 60,
            "the cover should sit crisp on the card: {cover:?}"
        );
    }

    #[test]
    fn unreadable_artwork_falls_back_to_the_plain_card() {
        let rendered =
            render(&sample(), Some(b"not an image")).expect("the card still renders without art");
        assert!(count_light(&rendered.rgba, 112..968, 650..840) > 400);
        let image = image::load_from_memory(&rendered.png).expect("a PNG");
        assert_eq!(image.width(), SIDE);
    }

    #[test]
    fn a_long_line_shrinks_to_fit_and_an_endless_one_is_cut() {
        let faces = faces();
        let long = "word ".repeat(26);
        let (size, lines) = faces.fit_lyric(&long);
        assert!(lines.len() <= LYRIC_MAX_LINES);
        assert!(LYRIC_SIZES.contains(&size));
        for line in &lines {
            assert!(
                faces.width(line, size, LYRIC_WEIGHT) <= LYRIC_MAX_WIDTH + 0.5,
                "line {line:?} overflows at {size}"
            );
        }
        let endless = "forever ".repeat(220);
        let (size, lines) = faces.fit_lyric(&endless);
        assert_eq!(size, *LYRIC_SIZES.last().unwrap());
        assert_eq!(lines.len(), LYRIC_MAX_LINES);
        assert!(lines.last().is_some_and(|line| line.ends_with('\u{2026}')));
        for line in &lines {
            assert!(faces.width(line, size, LYRIC_WEIGHT) <= LYRIC_MAX_WIDTH + 0.5);
        }
    }

    #[test]
    fn text_in_any_script_and_direction_leaves_ink() {
        for line in [
            "\u{633}\u{644}\u{627}\u{645} \u{639}\u{644}\u{64a}\u{643}",
            "\u{591c}\u{306e}\u{98a8}\u{306b}\u{5439}\u{304b}\u{308c}\u{3066}",
            "\u{041f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}, \u{043c}\u{0438}\u{0440}",
        ] {
            let card = Card {
                line: line.into(),
                title: "T".into(),
                artist: "A".into(),
                album: String::new(),
            };
            let rendered = render(&card, None).expect("a card renders");
            assert!(
                count_light(&rendered.rgba, 112..968, 650..840) > 150,
                "no ink for {line:?}"
            );
        }
    }

    #[test]
    fn the_current_line_follows_the_sung_line_and_skips_gaps() {
        let lyrics = Lyrics {
            lines: vec![
                Line {
                    at_ms: Some(0),
                    text: "first".into(),
                },
                Line {
                    at_ms: Some(1000),
                    text: String::new(),
                },
                Line {
                    at_ms: Some(2000),
                    text: "second".into(),
                },
            ],
            synced: true,
            instrumental: false,
        };
        assert_eq!(current_line(&lyrics, 100).as_deref(), Some("first"));
        // Singing has not started yet: the opening line stands in.
        assert_eq!(current_line(&lyrics, 999).as_deref(), Some("first"));
        // In the instrumental gap the last sung line stays on the card.
        assert_eq!(current_line(&lyrics, 1500).as_deref(), Some("first"));
        assert_eq!(current_line(&lyrics, 2500).as_deref(), Some("second"));

        let unsynced = Lyrics {
            lines: vec![
                Line {
                    at_ms: None,
                    text: String::new(),
                },
                Line {
                    at_ms: None,
                    text: "  first line  ".into(),
                },
            ],
            synced: false,
            instrumental: false,
        };
        assert_eq!(current_line(&unsynced, 500).as_deref(), Some("first line"));

        let empty = Lyrics {
            lines: vec![Line {
                at_ms: Some(0),
                text: "   ".into(),
            }],
            synced: true,
            instrumental: false,
        };
        assert_eq!(current_line(&empty, 0), None);
    }

    #[test]
    fn a_file_name_keeps_the_title_and_drops_reserved_characters() {
        let card = Card {
            line: String::new(),
            title: "AC/DC: Back\\In?Black*<>|\"".into(),
            artist: String::new(),
            album: String::new(),
        };
        let name = suggested_file_name(&card);
        assert!(name.ends_with(" - fastify++.png"), "{name}");
        assert!(!name.contains(['/', '\\', ':', '?', '*', '<', '>', '|', '"']));
        let blank = Card {
            line: String::new(),
            title: " \t ".into(),
            artist: String::new(),
            album: String::new(),
        };
        assert_eq!(suggested_file_name(&blank), "fastify++.png");
        let long = Card {
            line: String::new(),
            title: "a".repeat(300),
            artist: String::new(),
            album: String::new(),
        };
        let name = suggested_file_name(&long);
        assert!(name.ends_with(".png"));
        assert!(name.len() <= 90, "{} chars", name.len());

        use std::path::Path;
        assert_eq!(png_path(Path::new("card")), Path::new("card.png"));
        assert_eq!(png_path(Path::new("card.jpg")), Path::new("card.png"));
        assert_eq!(png_path(Path::new("card.PNG")), Path::new("card.PNG"));
        assert_eq!(png_path(Path::new("card.png")), Path::new("card.png"));
    }

    #[test]
    fn only_the_latest_share_is_delivered() {
        let mut jobs = Jobs::default();
        let first = jobs.start(Destination::Clipboard, "");
        let second = jobs.start(Destination::File, "Midnight City - fastify++.png");
        assert!(jobs.is_pending());
        assert_eq!(jobs.take(first), None, "the replaced share is ignored");
        assert_eq!(
            jobs.take(second),
            Some((
                Destination::File,
                "Midnight City - fastify++.png".to_string()
            ))
        );
        assert!(!jobs.is_pending());
        assert_eq!(jobs.take(second), None, "a share is delivered once");
    }
}
