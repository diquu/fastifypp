//! The words of the playing track, in a side panel that follows the song.

use egui::{Align, Color32, Frame, Layout, Pos2, Rect, Sense, UiBuilder, Vec2, pos2, vec2};

use crate::app::App;
use crate::i18n::{gettext, pgettext};
use crate::model::{Action, Loadable};
use crate::theme::{self, Icon};

use super::widgets;

const LINE_SIZE: f32 = 19.0;
const LINE_GAP: f32 = 10.0;
/// The gap between lines in full screen, wider than the panel's.
const FULLSCREEN_LINE_GAP: f32 = 27.0;
/// Where the line being sung sits, as a fraction of the visible lyrics from
/// the top: high up, so the lines to come fill most of the view.
const SUNG_LINE_AT: f32 = 0.2;

/// How much bigger the line being sung is in full screen.
const SUNG_LINE_GROWTH: f32 = 1.15;

/// How far the top of a `line_height` row sits from the top of the view when
/// it is scrolled to where a sung line sits. A row too tall to rise that far
/// sits at the top instead.
fn above_sung_line(viewport: f32, line_height: f32) -> f32 {
    (viewport * SUNG_LINE_AT - line_height / 2.0).max(0.0)
}

/// Scrolls so the middle of `line` sits `SUNG_LINE_AT` of the way down the
/// visible lyrics.
fn show_sung_line(ui: &egui::Ui, line: Rect, animation: Option<egui::style::ScrollAnimation>) {
    let above = above_sung_line(ui.clip_rect().height(), line.height());
    let target = Rect::from_min_max(pos2(line.left(), line.top() - above), line.max);
    match animation {
        Some(animation) => ui.scroll_to_rect_animation(target, Some(Align::Min), animation),
        None => ui.scroll_to_rect(target, Some(Align::Min)),
    }
}

/// The empty room to leave past the last line so the line being sung can
/// rise to where a sung line sits. `content_below` runs from that line's
/// centre to the last line's bottom plus the gap after it: once it already
/// reaches that far, no room is needed, and none is needed when no line is
/// being sung. A row too tall to rise to that position uses the same clamped
/// target as `show_sung_line`.
fn room_after_sung_line(viewport: f32, line_height: f32, content_below: Option<f32>) -> f32 {
    content_below.map_or(0.0, |below| {
        (viewport - above_sung_line(viewport, line_height) - line_height / 2.0 - below).max(0.0)
    })
}

/// The room from the sung line's centre to the last line's bottom, plus the
/// gap the drawing loop leaves after the last line.
fn content_below_sung_line(
    sung_center: Option<f32>,
    last_bottom: f32,
    trailing_gap: f32,
) -> Option<f32> {
    sung_center.map(|center| (last_bottom - center).max(0.0) + trailing_gap)
}

/// The room to leave past the last lyric line. Timed words leave only what
/// the sung line still needs to rise; words without timing have no line to
/// raise, so they keep just this small floor.
const UNSYNCED_END_ROOM: f32 = 60.0;

fn end_room(viewport: f32, synced: bool, line_height: f32, content_below: Option<f32>) -> f32 {
    if synced {
        room_after_sung_line(viewport, line_height, content_below)
    } else {
        UNSYNCED_END_ROOM
    }
}

/// How long before its timestamp a line warms up, and how long the line
/// before it settles back once the next one starts. Both come from the song
/// clock, so the handoff stays in step after a seek or while paused.
const LINE_LEAD_MS: u32 = 180;
const LINE_SETTLE_MS: u32 = 160;
/// How early the following line is brought to the sung position, so it is
/// already in place when its first word lights.
const SCROLL_LEAD_MS: u32 = 420;
/// The karaoke fill and liquid effects redraw at 60 frames a second while
/// the song plays.
const LYRIC_FRAME_MS: u64 = 16;
/// How long a line's own words take to sing, per weight unit, with a little
/// slack for held notes and a floor for very short lines. Capping the fill at
/// this instead of the next line's timestamp keeps a line from crawling
/// through a long instrumental gap.
const SUNG_WEIGHT_SECONDS: f32 = 0.15;
const SUNG_LINE_SLACK: f32 = 1.35;
const SUNG_LINE_MIN_MS: u32 = 1_600;

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn blend(from: egui::Color32, to: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    egui::Color32::from(egui::Rgba::from(from) * (1.0 - t) + egui::Rgba::from(to) * t)
}

/// How far the line at `index` has been sung, from 0 at its start to 1 once
/// its own words are done, or at the end of the track for the last line.
/// `None` when the lyrics carry no timing.
fn line_progress(
    lyrics: &crate::lyrics::Lyrics,
    index: usize,
    position_ms: u32,
    duration_ms: u32,
) -> Option<f32> {
    if !lyrics.synced {
        return None;
    }
    let line = lyrics.lines.get(index)?;
    let start = line.at_ms?;
    let end = lyrics
        .lines
        .get(index + 1)
        .and_then(|next| next.at_ms)
        .filter(|end| *end > start)
        .or_else(|| (duration_ms > start).then_some(duration_ms))
        .unwrap_or_else(|| start.saturating_add(4_000));
    let sung_end = start.saturating_add(sung_line_ms(&line.text));
    let end = end.min(sung_end).max(start.saturating_add(1));
    let elapsed = position_ms.saturating_sub(start);
    Some((elapsed as f32 / (end - start) as f32).clamp(0.0, 1.0))
}

/// How long the words of `text` are likely to take to sing: its syllable
/// weight at a natural pace, with slack for held notes and a floor so a very
/// short line does not flash past.
fn sung_line_ms(text: &str) -> u32 {
    let weight = if words(text).is_empty() {
        1.0
    } else {
        line_weight(text)
    };
    ((weight * SUNG_WEIGHT_SECONDS * SUNG_LINE_SLACK * 1_000.0).round() as u32)
        .max(SUNG_LINE_MIN_MS)
}

/// How lit the line at `index` is at `position_ms`: it warms up over the
/// last `LINE_LEAD_MS` before its timestamp, is fully lit at the timestamp,
/// and settles back over `LINE_SETTLE_MS` after the next line starts. With
/// reduced motion the handoff is an instant cut at the timestamp.
fn line_lit(lyrics: &crate::lyrics::Lyrics, index: usize, position_ms: u32, reduced: bool) -> f32 {
    let Some(line) = lyrics.lines.get(index) else {
        return 0.0;
    };
    let Some(start) = line.at_ms else {
        return 0.0;
    };
    let incoming = if reduced {
        if position_ms >= start { 1.0 } else { 0.0 }
    } else if position_ms >= start {
        1.0
    } else {
        let begin = start.saturating_sub(LINE_LEAD_MS);
        if position_ms <= begin {
            0.0
        } else {
            smoothstep((position_ms - begin) as f32 / (start - begin).max(1) as f32)
        }
    };
    if incoming <= 0.0 {
        return 0.0;
    }
    let settle = match lyrics.lines.get(index + 1).and_then(|next| next.at_ms) {
        Some(next) if next > start && position_ms >= next => {
            if reduced {
                0.0
            } else {
                1.0 - smoothstep((position_ms - next) as f32 / LINE_SETTLE_MS.max(1) as f32)
            }
        }
        _ => 1.0,
    };
    incoming * settle
}

/// Which line the view should follow: the line being sung, or the next one
/// once it is within `SCROLL_LEAD_MS` so the scroll finishes as it starts.
fn scroll_target(
    lyrics: &crate::lyrics::Lyrics,
    active: Option<usize>,
    position_ms: u32,
) -> Option<usize> {
    if !lyrics.synced {
        return active;
    }
    let upcoming = lyrics
        .lines
        .partition_point(|line| line.at_ms.is_some_and(|at| at <= position_ms));
    if let Some(line) = lyrics.lines.get(upcoming)
        && let Some(at) = line.at_ms
        && at.saturating_sub(position_ms) <= SCROLL_LEAD_MS
    {
        return Some(upcoming);
    }
    active
}

/// What a line `grown` times its quiet size is drawn from: the size its
/// letters are laid out at, as a multiple of the quiet size, and how far
/// that picture is then scaled. Letters are only ever drawn at the quiet
/// and the sung size. The font atlas keeps every letter at every size it
/// was asked for until it is full, so a line growing through a size of its
/// own each frame fills it with letters used once, up to a gigabyte (#954).
fn drawn_from(grown: f32) -> (f32, f32) {
    if grown < (1.0 + SUNG_LINE_GROWTH) / 2.0 {
        (1.0, grown)
    } else {
        (SUNG_LINE_GROWTH, grown / SUNG_LINE_GROWTH)
    }
}

/// `galley` drawn `scale` times as large, from the letters it already has
/// in the font atlas.
fn scaled(galley: std::sync::Arc<egui::Galley>, scale: f32) -> std::sync::Arc<egui::Galley> {
    if scale == 1.0 {
        return galley;
    }
    let mut shape = egui::epaint::TextShape::new(pos2(0.0, 0.0), galley, Color32::TRANSPARENT);
    shape.transform(egui::emath::TSTransform::from_scaling(scale));
    // That scales the rows and their letters, and leaves each glyph where
    // and as large as it was laid out. The emoji plugin paints its pictures
    // from the glyphs, so they go along.
    for placed in &mut std::sync::Arc::make_mut(&mut shape.galley).rows {
        for glyph in &mut std::sync::Arc::make_mut(&mut placed.row).glyphs {
            glyph.pos *= scale;
            glyph.advance_width *= scale;
            glyph.line_height *= scale;
            glyph.font_ascent *= scale;
            glyph.font_height *= scale;
            glyph.font_face_ascent *= scale;
            glyph.font_face_height *= scale;
            glyph.uv_rect.offset *= scale;
            glyph.uv_rect.size *= scale;
        }
    }
    shape.galley
}

/// A word of a line: its box in a laid out galley (galley-local
/// coordinates), and the direction it reads in.
#[derive(Clone, Copy, Debug)]
struct WordBox {
    rect: Rect,
    rtl: bool,
}

/// Byte ranges of the non-space words of `text`.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (at, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(start) = start.take() {
                out.push((start, at));
            }
        } else if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(start) = start {
        out.push((start, text.len()));
    }
    out
}

/// Whether `ch` is a letter from a script that writes its vowels, where
/// vowel groups approximate syllables (Latin and Latin Extended).
fn latin_like(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&ch)
}

fn latin_vowel(ch: char) -> bool {
    let lower = ch.to_lowercase().next().unwrap_or(ch);
    matches!(
        lower,
        'a' | 'e'
            | 'i'
            | 'o'
            | 'u'
            | 'y'
            | 'á'
            | 'é'
            | 'í'
            | 'ó'
            | 'ú'
            | 'ü'
            | 'à'
            | 'è'
            | 'ì'
            | 'ò'
            | 'ù'
            | 'â'
            | 'ê'
            | 'î'
            | 'ô'
            | 'û'
            | 'ä'
            | 'ë'
            | 'ï'
            | 'ö'
            | 'å'
            | 'æ'
            | 'ø'
            | 'œ'
            | 'ý'
            | 'ÿ'
            | 'ã'
            | 'õ'
    )
}

/// How long `word` takes to sing: one beat per vowel group, a small part
/// per consonant, and one beat per letter in scripts that write syllables
/// or leave vowels unwritten (CJK, kana, Hangul, Thai, Hebrew, Arabic), so
/// those lines do not rush through at a consonant's weight.
fn word_weight(word: &str) -> f32 {
    let mut weight: f32 = 0.0;
    let mut in_vowel = false;
    for ch in word.chars() {
        if latin_like(ch) {
            if latin_vowel(ch) {
                if !in_vowel {
                    weight += 1.0;
                }
                in_vowel = true;
            } else {
                weight += 0.32;
                in_vowel = false;
            }
        } else if ch.is_alphanumeric() {
            weight += 0.85;
            in_vowel = false;
        } else if !ch.is_whitespace() {
            weight += 0.12;
            in_vowel = false;
        }
    }
    weight.max(0.5)
}

/// The pause between words: spaces give the voice a small rest, punctuation
/// in a gap a shorter one.
fn gap_weight(gap: &str) -> f32 {
    gap.chars()
        .map(|ch| if ch.is_whitespace() { 0.35 } else { 0.12 })
        .sum()
}

/// The total weight of `text`: its words plus the gaps between them.
fn line_weight(text: &str) -> f32 {
    let spans = words(text);
    let mut total = 0.0;
    for (index, &(start, end)) in spans.iter().enumerate() {
        total += word_weight(&text[start..end]);
        if let Some(&(next_start, _)) = spans.get(index + 1) {
            total += gap_weight(&text[end..next_start]);
        }
    }
    total
}

/// How far each word of `text` has been sung at `progress`, from 0 to 1
/// across the whole line. Words take time by their syllables and the gaps
/// between them hold the fill for a beat, so short words pass quickly, long
/// ones linger, and the next word waits for its own start.
fn word_progress(text: &str, progress: f32) -> Vec<f32> {
    let spans = words(text);
    if spans.is_empty() {
        return Vec::new();
    }
    let weights: Vec<f32> = spans
        .iter()
        .map(|&(start, end)| word_weight(&text[start..end]))
        .collect();
    let gaps: Vec<f32> = spans
        .windows(2)
        .map(|pair| gap_weight(&text[pair[0].1..pair[1].0]))
        .collect();
    let total: f32 = weights.iter().sum::<f32>() + gaps.iter().sum::<f32>();
    if total <= 0.0 {
        return vec![0.0; spans.len()];
    }
    let cursor = progress.clamp(0.0, 1.0) * total;
    let mut before = 0.0;
    let mut out = Vec::with_capacity(spans.len());
    for (index, &weight) in weights.iter().enumerate() {
        let filled = ((cursor - before) / weight).clamp(0.0, 1.0);
        out.push(filled);
        before += weight;
        if let Some(&gap) = gaps.get(index) {
            before += gap;
        }
    }
    out
}

/// Places each word of `text` inside `galley`, on whatever row wrapping put
/// it. Rows laid out right to left keep their words in visual order, so each
/// word's box is wherever its glyphs were drawn.
fn word_boxes(galley: &egui::Galley, text: &str) -> Vec<WordBox> {
    let spans = words(text);
    let mut boxes: Vec<WordBox> = spans
        .iter()
        .map(|&(start, end)| WordBox {
            rect: Rect::NOTHING,
            rtl: crate::bidi::is_rtl(&text[start..end]),
        })
        .collect();
    for placed in &galley.rows {
        let row = placed.rect();
        for glyph in &placed.row.glyphs {
            let at = glyph.cluster as usize;
            let found = spans.binary_search_by(|&(start, end)| {
                if end <= at {
                    std::cmp::Ordering::Less
                } else if start > at {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            });
            let Ok(index) = found else {
                continue;
            };
            let left = placed.pos.x + glyph.pos.x.min(glyph.max_x());
            let right = placed.pos.x + glyph.pos.x.max(glyph.max_x());
            let glyph_rect = Rect::from_min_max(pos2(left, row.top()), pos2(right, row.bottom()));
            boxes[index].rect = boxes[index].rect.union(glyph_rect);
        }
    }
    boxes
}

/// The part of `word`'s box already sung at `fraction`, in the direction
/// the word reads: from the left in a left-to-right word, from the right in
/// a right-to-left one.
fn sung_part_local(word: &WordBox, fraction: f32) -> Rect {
    let fraction = fraction.clamp(0.0, 1.0);
    let width = word.rect.width() * fraction;
    if word.rtl {
        Rect::from_min_max(
            pos2(word.rect.right() - width, word.rect.top()),
            word.rect.max,
        )
    } else {
        Rect::from_min_max(
            word.rect.min,
            pos2(word.rect.left() + width, word.rect.bottom()),
        )
    }
}

/// `color` with its alpha multiplied by `factor`, keeping its hue and
/// saturation so a fade dims instead of darkening.
fn with_alpha(color: Color32, factor: f32) -> Color32 {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(
        r,
        g,
        b,
        (f32::from(a) * factor.clamp(0.0, 1.0)).round() as u8,
    )
}

/// Animation time for the liquid effects, frozen when motion is reduced.
fn lyric_time(ctx: &egui::Context) -> f32 {
    if crate::motion::reduced(ctx) {
        0.0
    } else {
        ctx.input(|input| input.time) as f32
    }
}

/// How the sung words of a line are lit: the vertical gradient over the
/// letters, the glow behind them, the highlight that sweeps across, and how
/// much the word being sung lifts and grows.
struct LiquidStyle {
    top: Color32,
    bottom: Color32,
    glow: Color32,
    shimmer: Color32,
    bands: usize,
    pop_lift: f32,
    pop_scale: f32,
    glint: bool,
}

impl LiquidStyle {
    /// The liquid colours of an active line in `palette`, breathing with
    /// `time`; `fullscreen` lines are bigger and glow wider, and `reduced`
    /// motion keeps the karaoke fill while dropping the lively lifts.
    fn new(palette: &crate::theme::Palette, time: f32, fullscreen: bool, reduced: bool) -> Self {
        let flow = 0.5 + 0.5 * (time * 0.8).sin();
        let (top, bottom) = if palette.dark {
            (
                blend(Color32::WHITE, palette.accent_hover, 0.14 + 0.12 * flow),
                blend(palette.accent, palette.accent_hover, 0.25 + 0.45 * flow),
            )
        } else {
            (
                blend(palette.accent, Color32::WHITE, 0.08 + 0.10 * flow),
                palette.accent_hover,
            )
        };
        Self {
            top,
            bottom,
            glow: palette.accent,
            shimmer: Color32::WHITE,
            bands: if fullscreen { 8 } else { 5 },
            pop_lift: if reduced {
                0.0
            } else if fullscreen {
                2.5
            } else {
                1.0
            },
            pop_scale: if reduced {
                0.0
            } else if fullscreen {
                0.07
            } else {
                0.055
            },
            glint: !reduced,
        }
    }
}

/// Paints `galley` at `at`, clipped to `clip`, with a `top`-to-`bottom`
/// gradient taken over `band_rect`'s height. Letters are drawn in `bands`
/// horizontal slices whose colours drift in a slow vertical ripple with
/// `time`, which reads as one flowing liquid gradient.
#[allow(clippy::too_many_arguments)]
fn paint_gradient(
    painter: &egui::Painter,
    at: Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    clip: Rect,
    band_rect: Rect,
    top: Color32,
    bottom: Color32,
    bands: usize,
    intensity: f32,
    time: f32,
) {
    if clip.width() <= 0.0 || clip.height() <= 0.0 || intensity <= 0.0 {
        return;
    }
    let bands = bands.max(1);
    let height = band_rect.height().max(1.0);
    for band in 0..bands {
        let top_y = band_rect.top() + height * band as f32 / bands as f32;
        let bottom_y = band_rect.top() + height * (band + 1) as f32 / bands as f32;
        let slice = Rect::from_min_max(
            pos2(clip.left(), top_y.max(clip.top())),
            pos2(clip.right(), bottom_y.min(clip.bottom())),
        );
        if slice.height() <= 0.0 {
            continue;
        }
        let t = (band as f32 + 0.5) / bands as f32;
        let ripple = 0.5 + 0.5 * (t * std::f32::consts::TAU * 1.3 + time * 2.1).sin();
        let mix = (t * 0.72 + ripple * 0.28).clamp(0.0, 1.0);
        let color = with_alpha(blend(top, bottom, mix), intensity);
        painter
            .with_clip_rect(slice)
            .galley_with_override_text_color(at, galley.clone(), color);
    }
}

/// Paints the lit words of an active line over its unsung base: each word
/// fills in the direction it reads, the word being sung lifts with a soft
/// halo, and a highlight sweeps across the sung words every few seconds.
/// `intensity` fades the whole effect with the line's lighting animation.
#[allow(clippy::too_many_arguments)]
fn paint_liquid_line(
    ctx: &egui::Context,
    painter: &egui::Painter,
    origin: Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    boxes: &[WordBox],
    fractions: &[f32],
    style: &LiquidStyle,
    intensity: f32,
    time: f32,
) {
    let intensity = intensity.clamp(0.0, 1.0);
    if intensity <= 0.01 || boxes.is_empty() {
        return;
    }
    let offset = origin.to_vec2();
    // The word being sung: the first word not yet completely filled.
    let current = fractions.iter().position(|&fraction| fraction < 1.0);
    let pop = current
        .and_then(|index| {
            fractions
                .get(index)
                .map(|&fraction| (fraction * std::f32::consts::PI).sin())
        })
        .unwrap_or(0.0);
    let lift = vec2(0.0, -style.pop_lift * pop);

    // A soft light behind the word being sung, growing as it fills.
    if let Some(index) = current
        && pop > 0.01
        && let Some(word) = boxes.get(index)
    {
        let halo = Rect::from_center_size(
            origin + word.rect.center().to_vec2() + lift,
            word.rect.size() * vec2(2.0, 2.6) + vec2(24.0, 14.0),
        );
        super::glass::paint_bloom(ctx, painter, halo, style.glow, 0.34 * pop * intensity);
    }

    for (index, word) in boxes.iter().enumerate() {
        let fraction = fractions.get(index).copied().unwrap_or(0.0);
        if fraction <= 0.0 {
            continue;
        }
        let lit = sung_part_local(word, fraction).translate(offset);
        // Glow hugging the word being sung, before its sharp letters.
        if pop > 0.01 && current == Some(index) {
            let halo = with_alpha(style.glow, 0.20 * pop * intensity);
            for shift in [
                vec2(-1.6, 0.0),
                vec2(1.6, 0.0),
                vec2(0.0, -1.6),
                vec2(0.0, 1.6),
            ] {
                painter
                    .with_clip_rect(lit.translate(shift))
                    .galley_with_override_text_color(origin + shift, galley.clone(), halo);
            }
        }
        // The sharp lit letters in the liquid gradient.
        paint_gradient(
            painter,
            origin,
            galley,
            lit,
            lit,
            style.top,
            style.bottom,
            style.bands,
            intensity,
            time,
        );
    }

    // The word being sung lifts and grows a little, drawn from the same
    // letters scaled; the sharp layer stays underneath so its edges never
    // thin out as the copy moves. A liquid glint rides the exact karaoke
    // frontier, so the spark leads from letter to letter in time with the
    // fill instead of sweeping on a timer of its own.
    if let Some(index) = current
        && pop > 0.01
        && let (Some(word), Some(&fraction)) = (boxes.get(index), fractions.get(index))
    {
        let grow = 1.0 + style.pop_scale * pop;
        let lifted = scaled(galley.clone(), grow);
        let center = word.rect.center();
        let at = origin + center.to_vec2() * (1.0 - grow) + lift;
        let pop_point = |p: Pos2| origin + center.to_vec2() + lift + (p - center) * grow;
        let lit_local = sung_part_local(word, fraction);
        let lit = Rect::from_min_max(pop_point(lit_local.min), pop_point(lit_local.max));
        let band = Rect::from_min_max(pop_point(word.rect.min), pop_point(word.rect.max));
        // Halo around the lifted word.
        let halo = with_alpha(style.glow, 0.24 * pop * intensity);
        for shift in [
            vec2(-1.8, 0.0),
            vec2(1.8, 0.0),
            vec2(0.0, -1.8),
            vec2(0.0, 1.8),
        ] {
            painter
                .with_clip_rect(lit.translate(shift))
                .galley_with_override_text_color(at + shift, lifted.clone(), halo);
        }
        paint_gradient(
            painter,
            at,
            &lifted,
            lit,
            band,
            style.top,
            style.bottom,
            style.bands,
            intensity,
            time,
        );
        if style.glint && fraction < 1.0 {
            let frontier_x = if word.rtl { lit.left() } else { lit.right() };
            let width = (band.height() * 0.95).clamp(10.0, 30.0);
            let glint = Rect::from_min_max(
                pos2(frontier_x - width * 0.5, lit.top() - 2.0),
                pos2(frontier_x + width * 0.5, lit.bottom() + 2.0),
            );
            let clip = lit.intersect(glint);
            if clip.width() > 0.5 && clip.height() > 0.5 {
                let glow = with_alpha(style.shimmer, 0.80 * pop * intensity);
                painter
                    .with_clip_rect(clip)
                    .galley_with_override_text_color(at, lifted.clone(), glow);
            }
            let head = pos2(frontier_x, (lit.top() + lit.bottom()) * 0.5);
            super::glass::paint_bloom(
                ctx,
                painter,
                Rect::from_center_size(head, Vec2::splat(width * 1.5)),
                style.glow,
                0.20 * pop * intensity,
            );
        }
    }
}

/// The flowing karaoke underline: a faint track, the filled part in the
/// accent with a breathing head of light, filling in the direction the line
/// reads.
#[allow(clippy::too_many_arguments)]
fn paint_liquid_underline(
    ctx: &egui::Context,
    painter: &egui::Painter,
    track: Rect,
    progress: f32,
    rtl: bool,
    palette: &crate::theme::Palette,
    lit: f32,
    time: f32,
) {
    let lit = lit.clamp(0.0, 1.0);
    if lit <= 0.01 || track.width() <= 1.0 {
        return;
    }
    let radius = egui::CornerRadius::same((track.height() * 0.5).round().clamp(1.0, 4.0) as u8);
    painter.rect_filled(track, radius, with_alpha(palette.accent, 0.16 * lit));
    let progress = progress.clamp(0.0, 1.0);
    let filled = track.width() * progress;
    if filled <= 0.5 {
        return;
    }
    let fill = if rtl {
        Rect::from_min_max(pos2(track.right() - filled, track.top()), track.max)
    } else {
        Rect::from_min_size(track.min, vec2(filled, track.height()))
    };
    // Light spilling from the filled line onto the glass below it.
    super::glass::paint_bloom(
        ctx,
        painter,
        fill.expand2(vec2(18.0, track.height() * 3.2)),
        palette.accent,
        0.32 * lit,
    );
    let flow = 0.5 + 0.5 * (time * 0.9).sin();
    let fill_color = blend(palette.accent, palette.accent_hover, 0.35 + 0.45 * flow);
    painter.rect_filled(fill, radius, with_alpha(fill_color, 0.95 * lit));
    // A small bead of light rides the end of the fill, breathing slowly.
    let head_x = if rtl { fill.left() } else { fill.right() };
    let head = pos2(head_x, track.center().y);
    let pulse = 0.5 + 0.5 * (time * 2.4).sin();
    super::glass::paint_bloom(
        ctx,
        painter,
        Rect::from_center_size(head, Vec2::splat(track.height() * (7.0 + 1.6 * pulse))),
        palette.accent_hover,
        (0.48 + 0.12 * pulse) * lit,
    );
    painter.circle_filled(
        head,
        track.height() * 0.95,
        with_alpha(Color32::WHITE, 0.92 * lit),
    );
}

/// The floating violet glass card behind the line being sung.
fn paint_active_card(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: Rect,
    palette: &crate::theme::Palette,
    lit: f32,
    time: f32,
) {
    let lit = lit.clamp(0.0, 1.0);
    if lit <= 0.01 {
        return;
    }
    let breath = 0.86 + 0.14 * (time * 1.6).sin();
    super::glass::paint_bloom(
        ctx,
        painter,
        rect.expand2(vec2(20.0, 14.0)),
        palette.accent,
        0.18 * breath * lit,
    );
    let base = if palette.dark {
        Color32::from_rgba_unmultiplied(0x38, 0x2f, 0x66, 0xcc)
    } else {
        Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 0xee)
    };
    let tint = if palette.dark { 0.22 } else { 0.10 };
    let fill = with_alpha(super::glass::glass_tint(base, palette.accent, tint), lit);
    let mut faded = *palette;
    faded.shadow = with_alpha(palette.shadow, lit);
    faded.outline = with_alpha(
        palette.outline,
        lit * if palette.dark { 1.45 } else { 1.15 },
    );
    super::glass::paint_card(painter, rect, super::glass::CARD_RADIUS, fill, &faded);
}

/// How far one click moves the lyrics offset, matching the Settings step.
const OFFSET_STEP_MS: i32 = 250;

/// Formats a lyrics offset in milliseconds as `+0.25 s`, `-0.25 s` or
/// `0.00 s`.
fn format_offset(offset_ms: i32) -> String {
    if offset_ms == 0 {
        "0.00 s".to_string()
    } else {
        format!("{:+.2} s", f64::from(offset_ms) / 1000.0)
    }
}

/// The words of one version as a menu row: its kind, length and album.
fn version_label(locale: crate::i18n::Locale, version: &crate::lyrics::Version) -> String {
    let mut label = if version.lyrics.instrumental {
        gettext(locale, "Instrumental").into_owned()
    } else if version.lyrics.synced {
        gettext(locale, "Synced").into_owned()
    } else {
        gettext(locale, "Plain lyrics").into_owned()
    };
    if version.duration_secs > 0 {
        let minutes = version.duration_secs / 60;
        let seconds = version.duration_secs % 60;
        label.push_str(&format!(" · {minutes}:{seconds:02}"));
    }
    if !version.album.is_empty() {
        label.push_str(" · ");
        label.push_str(&version.album);
    }
    label
}

/// Offset, reload and version controls in the lyrics headers.
fn tools_row(app: &mut App, ui: &mut egui::Ui, palette: &crate::theme::Palette, fullscreen: bool) {
    let locale = app.locale;
    let offset = app.current_lyrics_offset();
    let track_offset = app.current_track_has_lyrics_offset();
    let color = palette.secondary;
    if theme::icon_button(
        ui,
        Icon::Minus,
        16.0,
        color,
        palette.text,
        &gettext(locale, "0.25 s earlier"),
    )
    .clicked()
    {
        app.actions.push(Action::StepLyricsOffset(-OFFSET_STEP_MS));
    }
    let label = gettext(locale, "Offset {offset}").replace("{offset}", &format_offset(offset));
    let response = theme::text(
        ui,
        label,
        theme::medium(12.0),
        if track_offset { palette.accent } else { color },
    );
    let tip = if track_offset {
        gettext(locale, "This song has its own offset.").into_owned()
    } else {
        gettext(locale, "Shared by every song unless changed for this one.").into_owned()
    };
    response.on_hover_text(tip);
    if theme::icon_button(
        ui,
        Icon::Plus,
        16.0,
        color,
        palette.text,
        &gettext(locale, "0.25 s later"),
    )
    .clicked()
    {
        app.actions.push(Action::StepLyricsOffset(OFFSET_STEP_MS));
    }
    if track_offset
        && theme::soft_button(ui, palette, None, &gettext(locale, "Reset offset"), false).clicked()
    {
        app.actions.push(Action::ResetLyricsOffset);
    }
    if theme::icon_button(
        ui,
        Icon::Refresh,
        16.0,
        color,
        palette.text,
        &gettext(locale, "Reload lyrics"),
    )
    .clicked()
    {
        app.actions.push(Action::ReloadLyrics);
    }
    if app.lyrics_source == crate::lyrics::Source::Lrclib
        && matches!(&app.lyrics, Loadable::Loaded(Some(_)))
    {
        versions_button(app, ui, palette, fullscreen);
    }
}

/// A button naming the version on screen; its menu lists every version
/// found for the track.
fn versions_button(
    app: &mut App,
    ui: &mut egui::Ui,
    palette: &crate::theme::Palette,
    fullscreen: bool,
) {
    let locale = app.locale;
    let total = app.lyrics_versions.len();
    if total <= 1 {
        return;
    }
    let current = app.lyrics_version.min(total - 1);
    let label = gettext(locale, "Version {number} of {total}")
        .replace("{number}", &(current + 1).to_string())
        .replace("{total}", &total.to_string());
    let button = theme::soft_button(ui, palette, Some(Icon::ListMusic), &label, false);
    let labels: Vec<String> = app
        .lyrics_versions
        .iter()
        .map(|version| version_label(locale, version))
        .collect();
    fastframe_ui::Menu::new()
        .id(ui.make_persistent_id(("lyrics-versions-menu", fullscreen)))
        .min_width(210.0)
        .max_width(340.0)
        .placement(fastframe_ui::PopoverPlacement::BottomEnd)
        .show(&button, |menu| {
            for (index, label) in labels.iter().enumerate() {
                let icon = (index == current).then_some(Icon::Check);
                if widgets::menu_item(menu, palette, icon, label) {
                    app.actions.push(Action::PickLyricsVersion(index));
                }
            }
        });
}

/// A share button with a menu that copies the current lyric card to the
/// clipboard or saves it as a PNG.
fn share_card_button(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let button = theme::icon_button(
        ui,
        Icon::Share,
        18.0,
        palette.secondary,
        palette.text,
        &gettext(app.locale, "Share lyric card"),
    );
    fastframe_ui::Menu::new()
        .id(ui.make_persistent_id("lyric-share-menu"))
        .min_width(190.0)
        .max_width(250.0)
        .placement(fastframe_ui::PopoverPlacement::BottomEnd)
        .show(&button, |menu| {
            if widgets::menu_item(
                menu,
                &palette,
                Some(Icon::Copy),
                &gettext(app.locale, "Copy image"),
            ) {
                app.actions.push(Action::CopyLyricCard);
            }
            if widgets::menu_item(
                menu,
                &palette,
                None,
                &gettext(app.locale, "Save as PNG\u{2026}"),
            ) {
                app.actions.push(Action::SaveLyricCard);
            }
        });
}

pub fn side_panel(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let fit = super::yielding_panel(
        ui,
        "lyrics-panel",
        theme::SIDE_PANEL_MIN_WIDTH..=640.0,
        app.settings.lyrics_width,
        ui.available_width() - super::topbar::least_width(ui.ctx()),
    );
    let panel = egui::Panel::right("lyrics-panel")
        .resizable(true)
        .default_size(app.settings.lyrics_width)
        .size_range(fit.range.clone())
        .show_separator_line(false)
        .frame(Frame::new());
    let response = panel.show(ui, |ui| {
        // A lavender-tinted glass card with a soft accent halo: the lyrics
        // panel reads as the liquid one even beside the Queue.
        let inset = super::glass::PANEL_INSET;
        let halo = ui
            .max_rect()
            .shrink2(vec2(inset, inset))
            .expand2(vec2(24.0, 18.0));
        super::glass::paint_bloom(ui.ctx(), ui.painter(), halo, palette.accent, 0.22);
        let fill = super::glass::glass_tint(palette.panel, palette.accent, 0.10);
        let card = super::glass::floating_panel(ui, &palette, fill, inset);
        ui.expand_to_include_rect(ui.max_rect());
        let content = Rect::from_min_max(
            pos2(card.left() + 8.0, card.top() + 8.0),
            pos2(card.right() - 8.0, card.bottom() - 8.0),
        );
        let mut child = super::glass::child_ui(ui, content);
        let ui = &mut child;
        let window_controls = super::window_controls_reservation(
            ui.ctx(),
            app.show_queue_panel,
            app.show_lyrics_panel,
            ui.available_width(),
        );
        ui.add_space(window_controls.lyrics_top);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            theme::text(
                ui,
                gettext(app.locale, "Lyrics"),
                theme::bold(18.0),
                palette.text,
            );
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(palette.accent.gamma_multiply(0.18))
                .stroke(egui::Stroke::new(1.0, palette.accent.gamma_multiply(0.35)))
                .corner_radius(egui::CornerRadius::same(255))
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Liquid")
                            .font(theme::semibold(10.5))
                            .color(palette.accent),
                    );
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(
                    ui,
                    Icon::X,
                    18.0,
                    palette.secondary,
                    palette.text,
                    &gettext(app.locale, "Close"),
                )
                .clicked()
                {
                    app.actions.push(Action::ToggleLyricsPanel);
                }
                if theme::icon_button(
                    ui,
                    Icon::Expand,
                    18.0,
                    palette.secondary,
                    palette.text,
                    &gettext(app.locale, "Full screen lyrics"),
                )
                .clicked()
                {
                    app.actions.push(Action::SetLyricsFullscreen(true));
                }
                share_card_button(app, ui);
                let loaded = matches!(&app.lyrics, Loadable::Loaded(Some(_)));
                if loaded
                    && !app.lyrics_following
                    && theme::pill_button(
                        ui,
                        &palette,
                        &pgettext(app.locale, "lyrics", "Follow"),
                        false,
                    )
                    .clicked()
                {
                    app.lyrics_following = true;
                    app.lyrics_line_shown = None;
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(4.0);
            tools_row(app, ui, &palette, false);
        });
        ui.add_space(6.0);
        contents(app, ui);
    });
    let current_width = response.response.rect.width();
    if (app.settings.lyrics_width - current_width).abs() > 1.0
        && super::panel_width_chosen(ui, "lyrics-panel", &fit)
    {
        app.settings.lyrics_width = current_width;
        app.actions.push(Action::SettingsChanged);
    }
}

fn contents(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let Some(now) = app.now_playing() else {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Mic,
            &gettext(app.locale, "Nothing playing"),
            &gettext(app.locale, "Play a song to see its lyrics."),
        );
        return;
    };
    let lyrics = match &app.lyrics {
        Loadable::NotLoaded | Loadable::Loading => {
            if !app.network_reachable {
                widgets::empty_state(
                    ui,
                    &palette,
                    Icon::WifiOff,
                    &gettext(app.locale, "You're offline"),
                    &gettext(
                        app.locale,
                        "fastify++ will reconnect automatically when your connection returns.",
                    ),
                );
            } else {
                widgets::loading_row(ui, &palette, app.locale);
            }
            return;
        }
        Loadable::Failed(error) => {
            if !app.network_reachable {
                widgets::empty_state(
                    ui,
                    &palette,
                    Icon::WifiOff,
                    &gettext(app.locale, "You're offline"),
                    &gettext(
                        app.locale,
                        "fastify++ will reconnect automatically when your connection returns.",
                    ),
                );
                return;
            }
            let message = gettext(
                app.locale,
                // Translators: Keep {error} unchanged. It is the original failure detail.
                "Couldn't fetch the lyrics: {error}",
            )
            .replace("{error}", error);
            ui.add_space(8.0);
            theme::text(ui, message, theme::regular(13.0), palette.secondary);
            ui.add_space(8.0);
            if theme::pill_button(ui, &palette, &gettext(app.locale, "Try again"), false).clicked()
            {
                app.actions.push(Action::RetryLyrics);
            }
            return;
        }
        Loadable::Loaded(None) => {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Mic,
                &gettext(app.locale, "No lyrics"),
                &gettext(app.locale, "No lyrics found for this track."),
            );
            return;
        }
        Loadable::Loaded(Some(lyrics)) if lyrics.instrumental => {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Music,
                &gettext(app.locale, "Instrumental"),
                &gettext(app.locale, "No timed lyrics for this track."),
            );
            return;
        }
        Loadable::Loaded(Some(lyrics)) => lyrics.clone(),
    };

    let offset_ms = app.current_lyrics_offset();
    let position_ms = crate::lyrics::shifted_position(now.position_ms, offset_ms);
    let hide_gaps = app.settings.lyrics_hide_instrumental_gaps;
    let text_scale = app.settings.lyrics_scale();
    let line_size = LINE_SIZE * text_scale;
    let line_gap = LINE_GAP * app.settings.lyrics_spacing();
    let active = lyrics.active_line(position_ms);
    // The line being sung is bold over the accent's liquid fill; every other
    // line is quiet, regular text, the same before and after it has been
    // sung. Its lighting comes from the song clock, so the next line warms
    // up before its timestamp and the last one settles after it, while the
    // following line is already scrolled into place.
    let quiet = palette.text.gamma_multiply(0.45);
    let progress =
        active.and_then(|index| line_progress(&lyrics, index, position_ms, now.duration_ms));
    let ctx = ui.ctx().clone();
    let reduced = crate::motion::reduced(&ctx);
    let time = lyric_time(&ctx);
    let style = LiquidStyle::new(&palette, time, false, reduced);
    let target = lyrics.visible_target(scroll_target(&lyrics, active, position_ms), hide_gaps);
    let anchor = lyrics.anchor_line(active, target, hide_gaps);
    let follow = app.lyrics_following && app.lyrics_line_shown != Some(target);
    let animation = crate::motion::scroll(&ctx, 0.45);
    let scroll = crate::autoscroll::show(
        ui,
        "lyrics-scroll",
        egui::ScrollArea::vertical().auto_shrink([false, false]),
        egui::Vec2b::new(false, true),
        |ui| {
            // Before the first line there is nothing to highlight, so the
            // panel sits at the top rather than wherever it was left.
            if follow && lyrics.synced && target.is_none() {
                let top = ui.cursor().min;
                ui.scroll_to_rect_animation(
                    egui::Rect::from_min_size(top, egui::vec2(1.0, 1.0)),
                    Some(Align::Min),
                    animation,
                );
            }
            ui.add_space(12.0);
            // Where the line being sung and the last line end, for the room
            // the last line needs below it.
            let mut sung_center = None;
            let mut sung_height = 0.0;
            let mut last_bottom = 0.0;
            for (index, line) in lyrics.lines.iter().enumerate() {
                if hide_gaps && lyrics.is_instrumental_gap(index) {
                    continue;
                }
                let is_active = active == Some(index);
                let lit = line_lit(&lyrics, index, position_ms, reduced);
                let font = if is_active || lit > 0.5 {
                    theme::bold(line_size)
                } else {
                    theme::regular(line_size)
                };
                // A timed line with no words is the band playing on.
                let text = if line.text.is_empty() && lyrics.synced {
                    "\u{266a}"
                } else {
                    line.text.as_str()
                };
                let sense = if lyrics.synced {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                // The sung line sits in a violet glass pill with a liquid
                // karaoke fill over its words and a flowing underline; quiet
                // lines keep the same margins so nothing shifts as the
                // highlight moves.
                let pad_x = 10.0 * text_scale;
                let pad_top = 7.0 * text_scale;
                let pad_bottom = 11.0 * text_scale;
                let row_width = ui.available_width().max(40.0);
                let text_width = (row_width - pad_x * 2.0).max(1.0);
                let galley = crate::bidi::layout(
                    ui.painter(),
                    text,
                    font,
                    Color32::PLACEHOLDER,
                    text_width,
                    usize::MAX,
                    None,
                );
                let row_height = galley.size().y + pad_top + pad_bottom;
                let (rect, response) = ui.allocate_exact_size(vec2(row_width, row_height), sense);
                let hover = crate::motion::hover(
                    &ctx,
                    response.id.with("line-hover"),
                    lyrics.synced && response.hovered() && !is_active,
                );
                let painter = ui.painter();
                if lyrics.synced && hover > 0.001 && !is_active && lit < 0.05 {
                    painter.rect_filled(
                        rect,
                        egui::CornerRadius::same(super::glass::CARD_RADIUS),
                        with_alpha(palette.surface, 0.55 * hover),
                    );
                }
                if lit > 0.01 {
                    paint_active_card(&ctx, painter, rect, &palette, lit, time);
                }
                let content = Rect::from_min_max(
                    pos2(rect.left() + pad_x, rect.top() + pad_top),
                    pos2(rect.right() - pad_x, rect.bottom() - pad_bottom),
                );
                let origin = match galley.job.halign {
                    Align::RIGHT => pos2(content.right(), content.top()),
                    Align::Center => pos2(content.center().x, content.top()),
                    _ => content.left_top(),
                };
                if is_active && let Some(progress) = progress {
                    let base = blend(quiet, palette.accent, lit * 0.22);
                    painter.galley_with_override_text_color(origin, galley.clone(), base);
                    let fractions = word_progress(text, progress);
                    let boxes = word_boxes(&galley, text);
                    paint_liquid_line(
                        &ctx, painter, origin, &galley, &boxes, &fractions, &style, lit, time,
                    );
                    let rtl = crate::bidi::is_rtl(text);
                    let underline = Rect::from_min_size(
                        pos2(rect.left() + 12.0, rect.bottom() - 6.5),
                        vec2((rect.width() - 24.0).max(1.0), 2.5),
                    );
                    paint_liquid_underline(
                        &ctx, painter, underline, progress, rtl, &palette, lit, time,
                    );
                } else {
                    painter.galley_with_override_text_color(
                        origin,
                        galley.clone(),
                        blend(quiet, palette.accent, lit),
                    );
                }
                crate::autoscroll::row(ui, &response);
                if Some(index) == anchor {
                    sung_center = Some(rect.center().y);
                    sung_height = rect.height();
                }
                last_bottom = rect.bottom();
                if lyrics.synced
                    && response.clicked()
                    && let Some(at_ms) = line.at_ms
                {
                    app.actions
                        .push(Action::Seek(crate::lyrics::seek_position(at_ms, offset_ms)));
                    app.lyrics_following = true;
                }
                if follow && Some(index) == target {
                    show_sung_line(ui, rect, Some(animation));
                }
                ui.add_space(line_gap);
            }
            // Words without timing can only be followed by the clock: sit
            // at the part of the text the song is probably at.
            if app.lyrics_following && !lyrics.synced && now.duration_ms > 0 {
                let fraction =
                    (f64::from(now.position_ms) / f64::from(now.duration_ms)).clamp(0.0, 1.0);
                let content = ui.min_rect();
                let y = content.top() + content.height() * fraction as f32;
                ui.scroll_to_rect(
                    egui::Rect::from_min_max(
                        egui::pos2(content.left(), y),
                        egui::pos2(content.right(), y + 1.0),
                    ),
                    Some(Align::Center),
                );
            }
            // Room for the last line to rise to where a sung line sits, only
            // as far as the line being sung still has to rise.
            ui.add_space(end_room(
                ui.clip_rect().height(),
                lyrics.synced,
                sung_height,
                content_below_sung_line(sung_center, last_bottom, line_gap),
            ));
        },
    );
    crate::autoscroll::lyrics(ui, scroll.id);
    // Scrolling by hand means the reader wants to look elsewhere; the
    // Follow button in the header picks the song back up.
    if ui.rect_contains_pointer(scroll.inner_rect)
        && ui.input(|input| input.smooth_scroll_delta.y != 0.0)
    {
        app.lyrics_following = false;
    }
    if now.playing && lyrics.synced {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(LYRIC_FRAME_MS));
    }
    app.lyrics_line_shown = Some(target);
}

pub fn fullscreen(app: &mut App, ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(Frame::new())
        .show(ui, |ui| {
            let rect = ui.max_rect();
            background(app, ui, rect);
            let top = theme::titlebar_inset(ui.ctx()) + 24.0;
            if app.now_playing().is_some() && rect.width() >= COVER_BESIDE_MIN_WIDTH {
                with_cover(app, ui, rect, top);
                return;
            }
            let width = fullscreen_content_width(rect.width());
            let region = Rect::from_min_max(
                pos2(rect.center().x - width / 2.0, rect.top() + top),
                pos2(rect.center().x + width / 2.0, rect.bottom()),
            );
            let mut content = ui.new_child(UiBuilder::new().max_rect(region));
            paint_header(app, &mut content);
            content.add_space(20.0);
            track_heading(app, &mut content);
            content.add_space(16.0);
            fullscreen_contents(app, &mut content);
        });
}

/// The widest the lyrics get beside the cover, so lines stay easy to read.
const LYRICS_BESIDE_WIDTH: f32 = 640.0;

/// The narrowest window that shows the cover beside the lyrics; narrower
/// ones keep a single column with a small cover in the heading.
const COVER_BESIDE_MIN_WIDTH: f32 = 900.0;

/// Full screen with the cover large: beside the lyrics when there are
/// words to follow, and alone in the middle when there are none, a calm
/// view of what is playing.
fn with_cover(app: &mut App, ui: &mut egui::Ui, rect: Rect, top: f32) {
    let outer = Rect::from_min_max(
        pos2(rect.left() + 48.0, rect.top() + top),
        pos2(rect.right() - 48.0, rect.bottom() - 40.0),
    );
    let mut header = ui.new_child(UiBuilder::new().max_rect(outer));
    paint_header(app, &mut header);
    let below = Rect::from_min_max(
        pos2(outer.left(), header.min_rect().bottom() + 24.0),
        outer.max,
    );
    // The cover moves aside only for words to read. While they load it
    // stays in the middle, so a song that turns out to have none never
    // moves at all.
    let words = matches!(&app.lyrics, Loadable::Loaded(Some(lyrics)) if !lyrics.instrumental);
    // The queue docks right while its flag is on, in both arrangements.
    // Without it the room below is untouched, preserving the stock layout.
    let gap = 64.0;
    let queue_width = if app.show_queue_panel {
        // Shared with the side panel's persisted width; the column's drag
        // strip below writes the same field.
        app.settings.queue_width.clamp(
            super::queue::FULLSCREEN_COLUMN_MIN,
            super::queue::FULLSCREEN_COLUMN_MAX,
        )
    } else {
        0.0
    };
    let queue_gap = if app.show_queue_panel { gap } else { 0.0 };
    let lyrics_end = below.right() - queue_width - queue_gap;
    if app.show_queue_panel {
        let queue_rect = Rect::from_min_max(
            pos2(below.right() - queue_width, below.top()),
            pos2(below.right(), below.bottom()),
        );
        let mut queue_ui = ui.new_child(UiBuilder::new().max_rect(queue_rect));
        super::queue::fullscreen_column(app, &mut queue_ui);
    }
    if words {
        if app.show_queue_panel {
            // The cover docks left; the lyrics take the middle that remains.
            let room = lyrics_end - below.left();
            let side = (room * 0.42).min(below.height() - 90.0).clamp(160.0, 520.0);
            let column = Rect::from_min_size(
                pos2(below.left(), below.center().y - (side + 90.0) / 2.0),
                vec2(side, side + 90.0),
            );
            big_cover(app, ui, column, Align::Min);
            let lyrics_avail = lyrics_end - column.right() - gap;
            let lyrics_width = lyrics_avail.clamp(80.0, LYRICS_BESIDE_WIDTH);
            // Centre the block between the cover and the queue when there is
            // room to spare; it hugs the cover on narrow windows.
            let lyrics_x = column.right() + gap + (lyrics_avail - lyrics_width).max(0.0) / 2.0;
            let lyrics = Rect::from_min_max(
                pos2(lyrics_x, below.top()),
                pos2(lyrics_x + lyrics_width, below.bottom()),
            );
            let mut content = ui.new_child(UiBuilder::new().max_rect(lyrics));
            fullscreen_contents(app, &mut content);
        } else {
            // The cover and the lyrics are one group, centred in the window.
            let side = (below.width() * 0.38)
                .min(below.height() - 90.0)
                .clamp(200.0, 520.0);
            let lyrics_width = (below.width() - side - gap).min(LYRICS_BESIDE_WIDTH);
            let left = below.center().x - (side + gap + lyrics_width) / 2.0;
            let column = Rect::from_min_size(
                pos2(left, below.center().y - (side + 90.0) / 2.0),
                vec2(side, side + 90.0),
            );
            big_cover(app, ui, column, Align::Min);
            let lyrics = Rect::from_min_max(
                pos2(column.right() + gap, below.top()),
                pos2(column.right() + gap + lyrics_width, below.bottom()),
            );
            let mut content = ui.new_child(UiBuilder::new().max_rect(lyrics));
            fullscreen_contents(app, &mut content);
        }
    } else {
        let span = Rect::from_min_max(
            pos2(below.left(), below.top()),
            pos2(lyrics_end, below.bottom()),
        );
        // Without the queue the span is the whole room, matching the stock
        // centred cover exactly.
        let min_side = if app.show_queue_panel { 160.0 } else { 200.0 };
        let side = (span.height() - 140.0)
            .min(span.width() * 0.5)
            .clamp(min_side, 560.0);
        let column = Rect::from_center_size(span.center(), vec2(side, side + 90.0));
        big_cover(app, ui, column, Align::Center);
        // Why there are no words, quietly, under the song, or that they
        // are still being fetched.
        let (heading, detail) = match &app.lyrics {
            Loadable::Loaded(Some(_)) => (
                gettext(app.locale, "Instrumental"),
                gettext(app.locale, "No timed lyrics for this track."),
            ),
            Loadable::Loaded(None) => (
                gettext(app.locale, "No lyrics"),
                gettext(app.locale, "No lyrics found for this track."),
            ),
            Loadable::Failed(error) => (
                gettext(
                    app.locale,
                    // Translators: Keep {error} unchanged. It is the original failure detail.
                    "Couldn't fetch the lyrics: {error}",
                )
                .replace("{error}", error)
                .into(),
                Default::default(),
            ),
            Loadable::NotLoaded | Loadable::Loading => {
                (gettext(app.locale, "Loading…"), Default::default())
            }
        };
        let heading = ui.painter().text(
            pos2(column.center().x, column.bottom() + 8.0),
            egui::Align2::CENTER_TOP,
            heading,
            theme::semibold(13.0),
            Color32::from_gray(200),
        );
        if matches!(app.lyrics, Loadable::Failed(_)) {
            let retry = Rect::from_center_size(
                pos2(column.center().x, heading.bottom() + 24.0),
                vec2(column.width(), 32.0),
            );
            let mut retry_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(retry)
                    .layout(Layout::top_down(Align::Center)),
            );
            let label = gettext(app.locale, "Try again");
            if theme::pill_button(&mut retry_ui, &theme::Palette::dark(), &label, false).clicked() {
                app.actions.push(Action::RetryLyrics);
            }
            return;
        }
        ui.painter().text(
            pos2(column.center().x, heading.bottom() + 4.0),
            egui::Align2::CENTER_TOP,
            detail,
            theme::regular(13.0),
            Color32::from_gray(170),
        );
    }
}

/// The playing song's cover and words sitting together on a floating glass
/// card at the top of `column`, aligned to its left edge or centred.
fn big_cover(app: &mut App, ui: &mut egui::Ui, column: Rect, align: Align) {
    let Some(now) = app.now_playing() else {
        return;
    };
    let palette = theme::Palette::dark();
    let side = column.width();
    // A smoked pane of glass holds the art and its caption, like the print
    // and label behind the glass of a record sleeve.
    super::glass::paint_card(
        ui.painter(),
        column,
        super::glass::PANEL_RADIUS,
        palette.panel,
        &palette,
    );
    let pad = 12.0;
    let cover_side = (side - pad * 2.0).max(1.0);
    let cover = Rect::from_min_size(column.min + vec2(pad, pad), Vec2::splat(cover_side));
    super::widgets::paint_shadow(ui, &palette, cover, 12.0);
    widgets::playing_cover(
        ui,
        &palette,
        app.backend.art(),
        "fullscreen-lyrics",
        now.art_url.as_deref().or(now.art_small.as_deref()),
        cover,
        12.0,
    );
    let cover_rim = egui::CornerRadius::same(12);
    super::glass::paint_rim(ui.painter(), cover, cover_rim, &palette);
    let words = Rect::from_min_max(
        pos2(column.left() + pad + 4.0, cover.bottom() + 12.0),
        pos2(column.right() - pad - 4.0, column.bottom() - 8.0),
    );
    let mut text = ui.new_child(
        UiBuilder::new()
            .max_rect(words)
            .layout(Layout::top_down(align)),
    );
    text.spacing_mut().item_spacing.y = 3.0;
    text.add(
        egui::Label::new(
            egui::RichText::new(&now.title)
                .font(theme::semibold(21.0))
                .color(Color32::WHITE),
        )
        .truncate(),
    );
    text.add(
        egui::Label::new(
            egui::RichText::new(&now.subtitle)
                .font(theme::regular(14.0))
                .color(palette.secondary),
        )
        .truncate(),
    );
}

fn fullscreen_content_width(viewport_width: f32) -> f32 {
    let available = (viewport_width - 48.0).max(0.0);
    (viewport_width * 0.72).clamp(400.0, 960.0).min(available)
}

/// Paints the full-screen lyric backdrop: the playing art blurred and slowly
/// breathing behind drifting colour lights, under a dark reading veil.
fn background(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    theme::apply_local(ui, &theme::Palette::dark());
    super::glass::paint_lyrics_backdrop(app, ui, rect);
}

/// How long the full-screen header stays in view after the pointer, keys or
/// scrolling were last used, before it fades away.
const CHROME_HOLD_SECONDS: f64 = 2.8;

/// The full-screen header fades out after a few quiet seconds so the words
/// and the art are left on their own, and fades back in as soon as anything
/// is moved or pressed.
fn paint_header(app: &mut App, ui: &mut egui::Ui) {
    let opacity = chrome_opacity(ui.ctx());
    ui.scope(|ui| {
        ui.multiply_opacity(opacity);
        fullscreen_header(app, ui);
    });
}

/// How visible the full-screen header is right now, from 0 to 1: fully
/// shown while there has been input in the last [`CHROME_HOLD_SECONDS`],
/// then animated down to nothing.
fn chrome_opacity(ctx: &egui::Context) -> f32 {
    let now = ctx.input(|input| input.time);
    let active = ctx.input(|input| {
        input.pointer.is_moving()
            || input.pointer.any_down()
            || input.smooth_scroll_delta != Vec2::ZERO
            || input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { pressed: true, .. } | egui::Event::Text(_)
                )
            })
    });
    let last = ctx.data_mut(|data| {
        let last =
            data.get_temp_mut_or_insert_with(egui::Id::unique("lyrics-chrome-active"), || now);
        if active || now - *last > 60.0 {
            *last = now;
        }
        *last
    });
    let quiet = (now - last).max(0.0);
    if quiet < CHROME_HOLD_SECONDS {
        // Wake up again when the hold runs out, so the fade starts on time
        // even if nothing else asks for another frame.
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(
            CHROME_HOLD_SECONDS - quiet,
        ));
    }
    let shown = quiet < CHROME_HOLD_SECONDS;
    ctx.animate_bool_with_time(
        egui::Id::unique("lyrics-chrome-shown"),
        shown,
        crate::motion::seconds(ctx, 0.55),
    )
}

fn fullscreen_header(app: &mut App, ui: &mut egui::Ui) {
    let palette = theme::Palette::dark();
    ui.horizontal(|ui| {
        theme::text(
            ui,
            gettext(app.locale, "Lyrics"),
            theme::bold(18.0),
            palette.text,
        );
        ui.add_space(14.0);
        tools_row(app, ui, &palette, true);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::icon_button(
                ui,
                Icon::Shrink,
                18.0,
                palette.text,
                palette.text,
                &gettext(app.locale, "Leave full screen (Esc)"),
            )
            .clicked()
            {
                app.actions.push(Action::SetLyricsFullscreen(false));
            }
            share_card_button(app, ui);
            let loaded = matches!(&app.lyrics, Loadable::Loaded(Some(_)));
            if loaded
                && !app.lyrics_following
                && theme::pill_button(
                    ui,
                    &palette,
                    &pgettext(app.locale, "lyrics", "Follow"),
                    false,
                )
                .clicked()
            {
                app.actions.push(Action::FollowLyrics);
            }
        });
    });
}

fn track_heading(app: &mut App, ui: &mut egui::Ui) {
    if let Some(now) = app.now_playing() {
        ui.horizontal(|ui| {
            let size = 52.0;
            let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
            widgets::playing_cover(
                ui,
                &theme::Palette::dark(),
                app.backend.art(),
                "lyrics-heading",
                app.small_art(&now, size),
                rect,
                4.0,
            );
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&now.title)
                            .font(theme::semibold(22.0))
                            .color(Color32::WHITE),
                    )
                    .truncate(),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&now.subtitle)
                            .font(theme::regular(13.0))
                            .color(Color32::from_gray(235)),
                    )
                    .truncate(),
                );
            });
        });
    }
}

fn fullscreen_contents(app: &mut App, ui: &mut egui::Ui) {
    let palette = theme::Palette::dark();
    let Some(now) = app.now_playing() else {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Mic,
            &gettext(app.locale, "Nothing playing"),
            &gettext(app.locale, "Play a song to see its lyrics."),
        );
        return;
    };
    let lyrics = match &app.lyrics {
        Loadable::NotLoaded | Loadable::Loading => {
            widgets::loading_row(ui, &palette, app.locale);
            return;
        }
        Loadable::Failed(error) => {
            let message = gettext(
                app.locale,
                // Translators: Keep {error} unchanged. It is the original failure detail.
                "Couldn't fetch the lyrics: {error}",
            )
            .replace("{error}", error);
            ui.add_space(8.0);
            theme::text(ui, message, theme::regular(13.0), palette.text);
            ui.add_space(8.0);
            if theme::pill_button(ui, &palette, &gettext(app.locale, "Try again"), false).clicked()
            {
                app.actions.push(Action::RetryLyrics);
            }
            return;
        }
        Loadable::Loaded(None) => {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Mic,
                &gettext(app.locale, "No lyrics"),
                &gettext(app.locale, "No lyrics found for this track."),
            );
            return;
        }
        Loadable::Loaded(Some(lyrics)) if lyrics.instrumental => {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Music,
                &gettext(app.locale, "Instrumental"),
                &gettext(app.locale, "No timed lyrics for this track."),
            );
            return;
        }
        Loadable::Loaded(Some(lyrics)) => lyrics.clone(),
    };

    // Full screen is always over a dark backdrop, but the accent follows the
    // chosen theme, lifted toward white so it glows on the dark glass.
    let accent_palette = {
        let mut themed = palette;
        themed.accent = app.palette.accent;
        themed.accent_hover = blend(themed.accent, Color32::WHITE, 0.30);
        themed
    };
    let offset_ms = app.current_lyrics_offset();
    let position_ms = crate::lyrics::shifted_position(now.position_ms, offset_ms);
    let hide_gaps = app.settings.lyrics_hide_instrumental_gaps;
    let text_scale = app.settings.lyrics_scale();
    let line_gap = FULLSCREEN_LINE_GAP * app.settings.lyrics_spacing();
    let active = lyrics.active_line(position_ms);
    let reduced = crate::motion::reduced(ui.ctx());
    let target = lyrics.visible_target(scroll_target(&lyrics, active, position_ms), hide_gaps);
    let anchor = lyrics.anchor_line(active, target, hide_gaps);
    // A Follow click resets the remembered line after drawing. Other frames
    // record the shown line before any line-click action restores following.
    if !app
        .actions
        .iter()
        .any(|action| matches!(action, Action::FollowLyrics))
    {
        app.actions.push(Action::LyricsLineShown(target));
    }
    let viewport = ui.available_rect_before_wrap();
    let manual_scroll = ui.rect_contains_pointer(viewport)
        && ui.input(|input| {
            input.smooth_scroll_delta.y != 0.0
                || (input.pointer.primary_down() && input.pointer.delta().y != 0.0)
        });
    let following = app.lyrics_following && !manual_scroll;
    let follow = following && app.lyrics_line_shown != Some(target);
    let animation = crate::motion::scroll(ui.ctx(), 0.45);
    let size = (ui.available_width() * 0.046).clamp(28.0, 42.0) * text_scale;
    // The line being sung takes the theme's accent, though the view is
    // always dark, and grows; each line wraps
    // for its full size all along, so growing can't rewrap its words.
    // Its lighting comes from the song clock, warming up before its
    // timestamp and settling after the next line starts.
    // A moving picture asks more of the quiet lines than a still one.
    let quiet = palette.text.gamma_multiply(0.42);
    ui.spacing_mut().scroll.fade.strength = 0.0;
    egui::ScrollArea::vertical()
        .id_salt(("fullscreen-lyrics-scroll", &now.uri))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Before the first line there is nothing to highlight, so the
            // panel sits at the top rather than wherever it was left.
            if follow && lyrics.synced && target.is_none() {
                let top = ui.cursor().min;
                ui.scroll_to_rect_animation(
                    egui::Rect::from_min_size(top, egui::vec2(1.0, 1.0)),
                    Some(Align::Min),
                    animation,
                );
            }
            // Room for the first line to sit where a sung line sits.
            let padding = if lyrics.synced {
                (viewport.height() * SUNG_LINE_AT - size).max(12.0)
            } else {
                12.0
            };
            ui.add_space(padding);
            // Where the line being sung and the last line end, for the room
            // the last line needs below it.
            let mut sung_center = None;
            let mut sung_height = 0.0;
            let mut last_bottom = 0.0;
            let time = lyric_time(ui.ctx());
            for (index, line) in lyrics.lines.iter().enumerate() {
                if hide_gaps && lyrics.is_instrumental_gap(index) {
                    continue;
                }
                let is_active = active == Some(index);
                let lit = line_lit(&lyrics, index, position_ms, reduced);
                let color = if lyrics.synced {
                    blend(quiet, accent_palette.accent, lit)
                } else {
                    palette.text
                };
                let grown = if lyrics.synced {
                    1.0 + (SUNG_LINE_GROWTH - 1.0) * lit
                } else {
                    1.0
                };
                // On its way between quiet and sung, a line is the nearer
                // size's letters scaled, never a size of its own.
                let (drawn, scale) = drawn_from(grown);
                let wrap = ui.available_width() / SUNG_LINE_GROWTH * drawn;
                let font = theme::bold(size * drawn);
                // A timed line with no words is the band playing on.
                let text = if line.text.is_empty() && lyrics.synced {
                    "\u{266a}"
                } else {
                    line.text.as_str()
                };
                let galley = crate::bidi::layout(
                    ui.painter(),
                    text,
                    font,
                    Color32::PLACEHOLDER,
                    wrap,
                    usize::MAX,
                    None,
                );
                let galley = scaled(galley, scale);
                // Untimed words have nowhere to jump to, but a click on them
                // is still on a line, so it must not reach the backdrop.
                let sense = Sense::click();
                let (rect, response) = ui.allocate_exact_size(galley.size(), sense);
                // A line fades out as it nears or leaves the view, so a row
                // half cut by the viewport edge never shows a hard slice.
                let room = (rect.top() - viewport.top()).min(viewport.bottom() - rect.bottom());
                let edge = (room / (size * 1.6)).clamp(0.0, 1.0);
                let fade = edge * edge * (3.0 - 2.0 * edge);
                let origin = match galley.job.halign {
                    Align::RIGHT => rect.right_top(),
                    Align::Center => rect.center_top(),
                    _ => rect.left_top(),
                };
                let mut painter = ui.painter().clone();
                painter.multiply_opacity(fade);
                if is_active && lyrics.synced && lit > 0.0 {
                    // A wide violet haze and a flowing karaoke fill: the
                    // sung words glow in a white-to-violet gradient, the
                    // word being sung lifts, and a bead of light rides the
                    // underline.
                    let breath = 0.86 + 0.14 * (time * 1.6).sin();
                    super::glass::paint_bloom(
                        ui.ctx(),
                        &painter,
                        rect.expand2(vec2(70.0, 30.0)),
                        accent_palette.accent,
                        0.26 * breath * lit,
                    );
                    painter.galley_with_override_text_color(
                        origin,
                        galley.clone(),
                        blend(quiet, accent_palette.accent, lit * 0.20),
                    );
                    let style = LiquidStyle::new(&accent_palette, time, true, reduced);
                    let progress = line_progress(&lyrics, index, position_ms, now.duration_ms);
                    let fractions = match progress {
                        Some(progress) => word_progress(text, progress),
                        None => vec![1.0; words(text).len()],
                    };
                    let boxes = word_boxes(&galley, text);
                    paint_liquid_line(
                        ui.ctx(),
                        &painter,
                        origin,
                        &galley,
                        &boxes,
                        &fractions,
                        &style,
                        lit,
                        time,
                    );
                    if let Some(progress) = progress {
                        let rtl = crate::bidi::is_rtl(text);
                        let thickness = (size * 0.075).clamp(2.5, 4.0);
                        let track = Rect::from_min_size(
                            pos2(rect.left(), rect.bottom() + thickness * 2.4),
                            vec2(rect.width().max(56.0), thickness),
                        );
                        paint_liquid_underline(
                            ui.ctx(),
                            &painter,
                            track,
                            progress,
                            rtl,
                            &accent_palette,
                            lit,
                            time,
                        );
                    }
                } else {
                    painter.galley_with_override_text_color(origin, galley.clone(), color);
                }
                if Some(index) == anchor {
                    sung_center = Some(rect.center().y);
                    sung_height = rect.height();
                }
                last_bottom = rect.bottom();
                if lyrics.synced
                    && response.clicked()
                    && let Some(at_ms) = line.at_ms
                {
                    app.actions
                        .push(Action::Seek(crate::lyrics::seek_position(at_ms, offset_ms)));
                    app.actions.push(Action::FollowLyrics);
                }
                if follow && Some(index) == target {
                    show_sung_line(ui, rect, Some(animation));
                }
                ui.add_space(line_gap);
            }
            // Words without timing can only be followed by the clock: sit
            // at the part of the text the song is probably at.
            if following && !lyrics.synced && now.duration_ms > 0 {
                let fraction =
                    (f64::from(now.position_ms) / f64::from(now.duration_ms)).clamp(0.0, 1.0);
                let content = ui.min_rect();
                let y = content.top() + content.height() * fraction as f32;
                ui.scroll_to_rect_animation(
                    egui::Rect::from_min_max(
                        egui::pos2(content.left(), y),
                        egui::pos2(content.right(), y + 1.0),
                    ),
                    Some(Align::Center),
                    animation,
                );
            }
            // Room for the last line to rise to where a sung line sits, only
            // as far as the line being sung still has to rise.
            ui.add_space(end_room(
                viewport.height(),
                lyrics.synced,
                sung_height,
                content_below_sung_line(sung_center, last_bottom, line_gap),
            ));
        });
    // Scrolling by hand means the reader wants to look elsewhere; the
    // Follow button in the header picks the song back up.
    if manual_scroll && app.lyrics_following {
        app.actions.push(Action::PauseLyricsFollow);
    }
    if now.playing && lyrics.synced {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(LYRIC_FRAME_MS));
    }
    if now.playing
        && lyrics.synced
        && let Some(next) = lyrics
            .lines
            .iter()
            .filter_map(|line| line.at_ms)
            .find(|at| *at > position_ms)
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(u64::from(
                next - position_ms,
            )));
    }
}

#[cfg(test)]
mod tests {
    use super::{fullscreen_content_width, line_progress};
    use crate::lyrics::{Line, Lyrics};

    fn lyric(at_ms: Option<u32>, text: &str) -> Line {
        Line {
            at_ms,
            text: text.to_owned(),
        }
    }

    /// The underline under the sung line fills at the words' own sung pace:
    /// a short line still gets its floor, a long gap holds a finished line
    /// instead of crawling to the next timestamp, and the last line fills
    /// the same way.
    #[test]
    fn the_sung_line_fills_towards_the_next_one() {
        let lyrics = Lyrics {
            synced: true,
            instrumental: false,
            lines: vec![
                lyric(Some(1_000), "a"),
                lyric(Some(3_000), "b"),
                lyric(Some(10_000), "Somewhere past the county line"),
            ],
        };
        assert_eq!(line_progress(&lyrics, 0, 1_000, 20_000), Some(0.0));
        assert_eq!(line_progress(&lyrics, 0, 1_800, 20_000), Some(0.5));
        assert_eq!(line_progress(&lyrics, 0, 2_600, 20_000), Some(1.0));
        // The second line finishes long before the third starts.
        assert_eq!(line_progress(&lyrics, 1, 3_000, 20_000), Some(0.0));
        assert_eq!(line_progress(&lyrics, 1, 3_800, 20_000), Some(0.5));
        assert_eq!(line_progress(&lyrics, 1, 4_600, 20_000), Some(1.0));
        // A full line takes its words' time, well before the track ends.
        let middle = line_progress(&lyrics, 2, 12_000, 20_000).unwrap();
        assert!(middle > 0.0 && middle < 1.0, "{middle}");
        assert_eq!(line_progress(&lyrics, 2, 15_000, 20_000), Some(1.0));
        // Without a track length the last line still fills at its own pace.
        let paced = line_progress(&lyrics, 2, 11_000, 0).unwrap();
        assert!(paced > 0.0 && paced < 1.0, "{paced}");
        assert_eq!(line_progress(&lyrics, 2, 16_000, 0), Some(1.0));
        assert_eq!(line_progress(&lyrics, 9, 12_000, 20_000), None);
        let plain = Lyrics {
            synced: false,
            instrumental: false,
            lines: vec![lyric(None, "a")],
        };
        assert_eq!(line_progress(&plain, 0, 1_000, 20_000), None);
    }

    /// A line warms up in the lead before its timestamp, is full at the
    /// timestamp, and settles after the next line starts; reduced motion cuts
    /// at the timestamp. The view follows the following line early so its
    /// scroll finishes as the words begin.
    #[test]
    fn line_lighting_and_scroll_hand_over_with_the_clock() {
        let lyrics = Lyrics {
            synced: true,
            instrumental: false,
            lines: vec![lyric(Some(1_000), "a"), lyric(Some(3_000), "b")],
        };
        assert_eq!(super::line_lit(&lyrics, 0, 700, false), 0.0);
        assert_eq!(super::line_lit(&lyrics, 0, 2_500, false), 1.0);
        assert_eq!(super::line_lit(&lyrics, 1, 2_500, false), 0.0);
        let warming = super::line_lit(&lyrics, 1, 2_910, false);
        assert!(warming > 0.0 && warming < 1.0, "{warming}");
        assert_eq!(super::line_lit(&lyrics, 0, 2_910, false), 1.0);
        assert_eq!(super::line_lit(&lyrics, 1, 3_000, false), 1.0);
        let settling = super::line_lit(&lyrics, 0, 3_080, false);
        assert!(settling > 0.0 && settling < 1.0, "{settling}");
        assert_eq!(super::line_lit(&lyrics, 0, 3_160, false), 0.0);
        assert_eq!(super::line_lit(&lyrics, 1, 2_910, true), 0.0);
        assert_eq!(super::line_lit(&lyrics, 1, 3_000, true), 1.0);
        assert_eq!(super::line_lit(&lyrics, 0, 3_000, true), 0.0);
        assert_eq!(super::scroll_target(&lyrics, Some(0), 2_500), Some(0));
        assert_eq!(super::scroll_target(&lyrics, Some(0), 2_600), Some(1));
        assert_eq!(super::scroll_target(&lyrics, Some(0), 2_999), Some(1));
    }

    /// The room past the last line is only what the centre of the line being
    /// sung still needs to reach its place: none when the lines below already
    /// fill the view, and more as they run out.
    #[test]
    fn room_after_the_sung_line_is_only_what_it_still_needs() {
        let h = 1000.0;
        assert_eq!(super::room_after_sung_line(h, 100.0, None), 0.0);
        assert_eq!(super::room_after_sung_line(h, 100.0, Some(5000.0)), 0.0);
        // From a centre 400 to a last bottom 900, plus the 27 gap, the
        // room left under a 100-tall row is 273.
        let below = super::content_below_sung_line(Some(400.0), 900.0, 27.0);
        assert_eq!(below, Some(527.0));
        assert_eq!(super::room_after_sung_line(h, 100.0, below), 273.0);
    }

    /// A row too tall for the follow position to let it rise is clamped to
    /// the top, so its room is measured from there rather than 20% down.
    #[test]
    fn a_tall_sung_row_does_not_need_room_above_its_clamped_follow() {
        let h = 1000.0;
        // A 600-tall final row: above clamps to zero, so only the 300 below
        // its centre and the 27 gap need room.
        let below = super::content_below_sung_line(Some(300.0), 600.0, 27.0);
        assert_eq!(super::above_sung_line(h, 600.0), 0.0);
        assert_eq!(below, Some(327.0));
        assert_eq!(super::room_after_sung_line(h, 600.0, below), 373.0);
        // A short row still rises to SUNG_LINE_AT.
        assert_eq!(super::above_sung_line(h, 100.0), 150.0);
    }

    /// Words without timing have no sung line to raise, so both views keep a
    /// small floor at the end instead of 80% of the view.
    #[test]
    fn untimed_lyrics_leave_only_the_small_end_floor() {
        let h = 1000.0;
        assert_eq!(super::end_room(h, false, 0.0, None), 60.0);
        assert_eq!(super::end_room(h, false, 0.0, Some(900.0)), 60.0);
        assert_ne!(
            super::end_room(h, false, 0.0, None),
            h * (1.0 - super::SUNG_LINE_AT)
        );
        // The timed path still returns what the sung line needs.
        assert_eq!(super::end_room(h, true, 100.0, Some(527.0)), 273.0);
    }

    /// A line growing into the sung line is laid out at one of two sizes all
    /// the way, and scaled to the rest, so the font atlas is asked for two
    /// sizes however long the songs go on.
    #[test]
    fn a_growing_line_is_drawn_from_the_quiet_or_the_sung_letters() {
        let sung = super::SUNG_LINE_GROWTH;
        for step in 0..=300 {
            let grown = 1.0 + (sung - 1.0) * step as f32 / 300.0;
            let (drawn, scale) = super::drawn_from(grown);
            assert!(drawn == 1.0 || drawn == sung, "step {step}");
            assert!((drawn * scale - grown).abs() < 1e-6, "step {step}");
        }
        // At rest a line is its letters as they were drawn.
        assert_eq!(super::drawn_from(1.0), (1.0, 1.0));
        assert_eq!(super::drawn_from(sung), (sung, 1.0));
    }

    /// A lyric line laid out at `size` points.
    fn line(ui: &egui::Ui, size: f32) -> std::sync::Arc<egui::Galley> {
        line_of(ui, "Words of a song", size)
    }

    /// `text` as a lyric line laid out at `size` points.
    fn line_of(ui: &egui::Ui, text: &str, size: f32) -> std::sync::Arc<egui::Galley> {
        crate::bidi::layout(
            ui.painter(),
            text,
            crate::theme::bold(size),
            egui::Color32::WHITE,
            f32::INFINITY,
            usize::MAX,
            None,
        )
    }

    /// What the font atlas holds after a pass that draws `pass`.
    fn atlas_after(ctx: &egui::Context, pass: impl Fn(&egui::Ui)) -> egui::ColorImage {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| pass(ui));
        output.textures_delta.clear();
        ctx.fonts(|fonts| fonts.image())
    }

    /// A scaled line takes the room of its size and is made of the letters
    /// already in the font atlas, where a line laid out at a size of its own
    /// adds its letters to it.
    #[test]
    fn a_scaled_line_adds_no_letters_to_the_font_atlas() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        // Fonts set on a context take effect from its next pass.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let before = atlas_after(&ctx, |ui| {
            let _galley = line(ui, 30.0);
        });
        let after = atlas_after(&ctx, |ui| {
            let size = line(ui, 30.0).size();
            for step in 1..=20 {
                let scale = 1.0 + 0.15 * step as f32 / 20.0;
                let grown = super::scaled(line(ui, 30.0), scale).size();
                assert!((grown.x - size.x * scale).abs() < 0.01, "step {step}");
                assert!((grown.y - size.y * scale).abs() < 0.01, "step {step}");
            }
        });
        assert!(before == after, "a scaled line added letters");
        let resized = atlas_after(&ctx, |ui| {
            let _galley = line(ui, 31.5);
        });
        assert!(after != resized, "a size of its own adds its letters");
    }

    /// Whether every letter `galley` draws has its middle inside the span
    /// its glyph says it takes.
    fn letters_in_place(galley: &egui::Galley) -> bool {
        galley.rows.iter().all(|placed| {
            let row = &placed.row;
            row.glyphs.iter().all(|glyph| {
                if glyph.uv_rect.is_nothing() {
                    return true;
                }
                let first = glyph.first_vertex as usize;
                let quad = &row.visuals.mesh.vertices[first..first + 4];
                let middle = quad.iter().map(|vertex| vertex.pos.x).sum::<f32>() / 4.0;
                (glyph.pos.x..=glyph.max_x()).contains(&middle)
            })
        })
    }

    /// A scaled line's glyphs say where its letters now are. An emoji's
    /// picture is painted from its glyph, so on a growing line it would
    /// otherwise stay where the emoji was laid out, off its place by more
    /// the further along the line it is.
    #[test]
    fn a_scaled_line_keeps_each_glyph_under_its_letter() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        // Fonts set on a context take effect from its next pass.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let text = "Words of a song that goes on \u{1F600} and on";
            let laid_out = line_of(ui, text, 30.0);
            assert!(letters_in_place(&laid_out), "as laid out");
            for scale in [0.935, 1.05, 1.075] {
                let scaled = super::scaled(laid_out.clone(), scale);
                assert!(letters_in_place(&scaled), "scaled by {scale}");
            }
        });
        output.textures_delta.clear();
    }

    /// Karaoke timing is shared across the words by their sung syllables:
    /// short words pass quickly, long ones linger, gaps hold the fill before
    /// the next word starts, and scripts that leave vowels unwritten keep a
    /// beat per letter instead of collapsing to a consonant's weight.
    #[test]
    fn word_timing_follows_each_words_syllables() {
        assert_eq!(
            super::words("one two  three"),
            vec![(0, 3), (4, 7), (9, 14)]
        );
        assert_eq!(super::words("   "), Vec::<(usize, usize)>::new());
        assert_eq!(super::words("single"), vec![(0, 6)]);
        assert_eq!(
            super::word_progress("one two three", 0.0),
            vec![0.0, 0.0, 0.0]
        );
        let (one, two, three) = (
            super::word_weight("one"),
            super::word_weight("two"),
            super::word_weight("three"),
        );
        let gap = super::gap_weight(" ");
        assert!(one > super::word_weight("I"), "a syllable outweighs I");
        assert!(three > two, "a consonant cluster takes longer");
        assert!(
            super::word_weight("שלום") >= 3.0,
            "each Hebrew letter counts"
        );
        assert!(super::word_weight("ありがとう") >= 4.0, "each kana counts");
        let total = one + two + three + 2.0 * gap;
        let in_gap = super::word_progress("one two three", (one + gap * 0.5) / total);
        assert!((in_gap[0] - 1.0).abs() < 1e-5, "{in_gap:?}");
        assert!(
            in_gap[1].abs() < 1e-5 && in_gap[2].abs() < 1e-5,
            "{in_gap:?}"
        );
        let middle = super::word_progress("one two three", (one + gap + two * 0.5) / total);
        assert!((middle[0] - 1.0).abs() < 1e-5, "{middle:?}");
        assert!((middle[1] - 0.5).abs() < 1e-5, "{middle:?}");
        assert!(middle[2].abs() < 1e-5, "{middle:?}");
        assert_eq!(
            super::word_progress("one two three", 1.0),
            vec![1.0, 1.0, 1.0]
        );
        // Beyond the line the fill stays full.
        assert_eq!(super::word_progress("one two", 1.5), vec![1.0, 1.0]);
        assert!(super::word_progress("", 0.5).is_empty());
    }

    /// Every word gets a box over its glyphs: in reading order on a left to
    /// right line, wrapped onto a second row when the column is narrow, and
    /// with the first word on the right for Arabic. A right-to-left word
    /// fills from its right edge.
    #[test]
    fn word_boxes_wrap_and_mirror_right_to_left_lines() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            let font = crate::theme::bold(24.0);
            let text = "one two three";
            let galley = crate::bidi::layout(
                &painter,
                text,
                font.clone(),
                egui::Color32::WHITE,
                500.0,
                usize::MAX,
                None,
            );
            let boxes = super::word_boxes(&galley, text);
            assert_eq!(boxes.len(), 3);
            for pair in boxes.windows(2) {
                assert!(pair[0].rect.right() <= pair[1].rect.left(), "{pair:?}");
            }
            for word in &boxes {
                assert!(
                    word.rect.width() > 0.0 && word.rect.height() > 0.0,
                    "{word:?}"
                );
                assert!(!word.rtl, "{word:?}");
            }
            // A narrow column wraps the last word onto a later row.
            let wrapped = crate::bidi::layout(
                &painter,
                text,
                font.clone(),
                egui::Color32::WHITE,
                120.0,
                usize::MAX,
                None,
            );
            let wrapped_boxes = super::word_boxes(&wrapped, text);
            assert!(wrapped.rows.len() >= 2);
            assert!(
                wrapped_boxes[2].rect.top() >= wrapped_boxes[0].rect.bottom(),
                "{wrapped_boxes:?}"
            );
            // Arabic words keep their byte order but are drawn right to
            // left, so boxes descend in x and fill from the right.
            let rtl_text = "واحد اثنان";
            let rtl = crate::bidi::layout(
                &painter,
                rtl_text,
                font,
                egui::Color32::WHITE,
                500.0,
                usize::MAX,
                None,
            );
            let rtl_boxes = super::word_boxes(&rtl, rtl_text);
            assert_eq!(rtl_boxes.len(), 2);
            assert!(rtl_boxes.iter().all(|word| word.rtl), "{rtl_boxes:?}");
            assert!(
                rtl_boxes[0].rect.left() >= rtl_boxes[1].rect.right(),
                "{rtl_boxes:?}"
            );
            let part = super::sung_part_local(&rtl_boxes[0], 0.5);
            assert!((part.right() - rtl_boxes[0].rect.right()).abs() < 0.01);
            assert!((part.width() - rtl_boxes[0].rect.width() * 0.5).abs() < 0.01);
            // A left-to-right word fills from its left edge.
            let ltr_part = super::sung_part_local(&boxes[0], 0.5);
            assert!((ltr_part.left() - boxes[0].rect.left()).abs() < 0.01);
        });
        output.textures_delta.clear();
    }

    /// Fading a colour keeps its hue and saturation and scales only its
    /// alpha, clamped to stay opaque at most.
    #[test]
    fn fading_a_colour_only_touches_its_alpha() {
        let color = egui::Color32::from_rgb(200, 120, 60);
        assert_eq!(super::with_alpha(color, 1.0), color);
        let half = super::with_alpha(color, 0.5);
        let [r, g, b, a] = half.to_srgba_unmultiplied();
        assert_eq!(a, 128);
        assert!(
            (i32::from(r) - 200).abs() <= 1
                && (i32::from(g) - 120).abs() <= 1
                && (i32::from(b) - 60).abs() <= 1,
            "{half:?}"
        );
        let clamped = super::with_alpha(half, 2.0);
        assert_eq!(clamped.a(), 128);
    }

    /// The full-screen header is fully shown while there is input, fades
    /// away after a quiet spell, and comes back when a key is pressed.
    #[test]
    fn the_fullscreen_header_fades_after_a_quiet_spell_and_wakes_on_input() {
        let ctx = egui::Context::default();
        let step = |time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut opacity = 0.0;
            ctx.run_ui(input, |ui| {
                opacity = super::chrome_opacity(ui.ctx());
            })
            .textures_delta
            .clear();
            opacity
        };
        let hold = super::CHROME_HOLD_SECONDS;
        assert_eq!(step(0.0, Vec::new()), 1.0);
        let mut time = 0.0;
        let mut fading = false;
        let mut hidden = None;
        // Step in frames like the app at 30 fps: nothing changes inside the
        // hold, the fade passes through partial values, and it ends at zero.
        while time < 10.0 {
            time += 1.0 / 30.0;
            let opacity = step(time, Vec::new());
            if time < hold {
                assert_eq!(opacity, 1.0, "still fully shown at {time:.2}s");
            } else if opacity > 0.05 && opacity < 0.95 {
                fading = true;
            } else if opacity == 0.0 {
                hidden = Some(time);
                break;
            }
        }
        assert!(fading, "the header fades smoothly rather than snapping");
        let hidden = hidden.expect("the header hides once the spell is quiet");
        // A key press wakes it: the header fades back in, stays while input
        // keeps coming, then fades out again after the next quiet spell.
        let key = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let wake = hidden + 0.1;
        let first = step(wake, vec![key]);
        assert!(first < 1.0, "wakes from hidden, not snapped: {first}");
        time = wake;
        let mut back_shown = None;
        while time < wake + 4.0 {
            time += 1.0 / 30.0;
            let back = step(time, Vec::new());
            if time < wake + hold - 0.1 {
                assert!(back > 0.0, "visible again at {time:.2}s");
            }
            if back == 1.0 {
                back_shown = Some(time);
                break;
            }
        }
        assert!(back_shown.is_some(), "fades back to full after a key press");
        let mut fading_again = false;
        let mut hidden_again = false;
        while time < wake + hold + 4.0 {
            time += 1.0 / 30.0;
            let opacity = step(time, Vec::new());
            if time < wake + hold - 0.05 {
                assert_eq!(opacity, 1.0, "stays shown at {time:.2}s");
            } else if opacity > 0.05 && opacity < 0.95 {
                fading_again = true;
            } else if opacity == 0.0 {
                hidden_again = true;
                break;
            }
        }
        assert!(fading_again, "fades out again smoothly after going quiet");
        assert!(hidden_again, "hides again after the second quiet spell");
    }

    #[test]
    fn fullscreen_content_width_never_inverts_a_narrow_viewport() {
        for viewport_width in [0.0, 24.0, 47.0, 48.0, 64.0, 760.0, 2_000.0] {
            let width = fullscreen_content_width(viewport_width);
            assert!(width >= 0.0);
            assert!(width <= (viewport_width - 48.0).max(0.0));
        }
        assert_eq!(fullscreen_content_width(47.0), 0.0);
        assert_eq!(fullscreen_content_width(2_000.0), 960.0);
    }

    #[test]
    fn the_share_button_opens_a_menu_that_asks_for_a_card() {
        use crate::app::{App, AppOptions};
        use crate::backend::Waker;
        use crate::model::Action;
        use crate::paths::AppDirs;
        use crate::settings::Settings;
        use egui::accesskit::{Action as AccessibleAction, ActionRequest, TreeId, TreeUpdate};

        let root =
            std::env::temp_dir().join(format!("fastifypp-share-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut app = App::new(
            &Waker::default(),
            AppDirs {
                config: root.join("config"),
                state: root.join("state"),
                cache: root.join("cache"),
            },
            Settings::default(),
            AppOptions {
                media_controls: false,
                restore_sign_in: false,
                tray: false,
                autostart: false,
            },
        );
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        let draw = |app: &mut App, events: Vec<egui::Event>| -> TreeUpdate {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| super::side_panel(app, ui),
            );
            output.textures_delta.clear();
            output
                .platform_output
                .accesskit_update
                .expect("an accesskit tree")
        };
        let button_id = |tree: &TreeUpdate, label: &str| {
            tree.nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .unwrap_or_else(|| {
                    panic!(
                        "no {label:?} control; labels: {:?}",
                        tree.nodes
                            .iter()
                            .filter_map(|(_, node)| node.label())
                            .collect::<Vec<_>>()
                    )
                })
                .0
        };
        let click = |id| {
            vec![egui::Event::AccessKitActionRequest(ActionRequest {
                target_tree: TreeId::ROOT,
                target_node: id,
                action: AccessibleAction::Click,
                data: None,
            })]
        };

        draw(&mut app, Vec::new());
        app.actions.clear();
        let tree = draw(&mut app, Vec::new());
        let share = button_id(&tree, "Share lyric card");
        draw(&mut app, click(share));
        let tree = draw(&mut app, Vec::new());
        // Both choices are offered; the safe one is followed here.
        button_id(&tree, "Save as PNG…");
        let copy = button_id(&tree, "Copy image");
        assert!(
            app.actions.is_empty(),
            "opening the menu chooses nothing: {:?}",
            app.actions
        );
        draw(&mut app, click(copy));
        assert!(
            matches!(app.actions.as_slice(), [Action::CopyLyricCard]),
            "{:?}",
            app.actions
        );

        // The full screen header carries the same menu, with its own popup.
        app.actions.clear();
        let draw_header = |app: &mut App, events: Vec<egui::Event>| -> TreeUpdate {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| super::fullscreen_header(app, ui),
            );
            output.textures_delta.clear();
            output
                .platform_output
                .accesskit_update
                .expect("an accesskit tree")
        };
        let tree = draw_header(&mut app, Vec::new());
        let share = button_id(&tree, "Share lyric card");
        draw_header(&mut app, click(share));
        let tree = draw_header(&mut app, Vec::new());
        let copy = button_id(&tree, "Copy image");
        button_id(&tree, "Save as PNG…");
        draw_header(&mut app, click(copy));
        assert!(
            matches!(app.actions.as_slice(), [Action::CopyLyricCard]),
            "{:?}",
            app.actions
        );
        app.backend.shutdown();
    }
}
