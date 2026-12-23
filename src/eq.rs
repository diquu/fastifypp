//! Ten-band equalizer for local playback.
//!
//! Each Winamp band uses a second-order peaking filter. Bands and preamp range
//! from -12 to +12 dB. The UI writes settings behind a mutex; the player reads
//! them once per packet and rebuilds filters only after changes.
//!
//! This stage does not clip boosted samples. `vis::Tapped` limits the signal
//! later, after accounting for output volume.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use librespot_playback::{NUM_CHANNELS, SAMPLE_RATE};

use crate::i18n::{Locale, gettext};

/// The centre frequencies, Winamp's, in hertz.
pub const BANDS: [f32; 10] = [
    60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0,
];
/// How far a band goes either way, in decibels.
pub const RANGE_DB: f32 = 12.0;
/// Bands closer to flat than this are skipped rather than run for nothing.
const FLAT: f32 = 0.05;
/// How far the solved gains may go past the sliders while making the
/// combined response meet them; a guard, not a target.
const SOLVED_LIMIT: f64 = 36.0;

/// Equalizer, preamp, balance, and mono settings.
///
/// Balance and mono apply even when the equalizer is off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqSettings {
    pub on: bool,
    /// Twelve decibels either way, like the bands.
    pub preamp_db: f32,
    pub bands_db: [f32; 10],
    /// -1 is all left, 1 all right.
    pub balance: f32,
    pub mono: bool,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            on: false,
            preamp_db: 0.0,
            bands_db: [0.0; 10],
            balance: 0.0,
            mono: false,
        }
    }
}

impl EqSettings {
    /// The same settings kept within what the equalizer can do.
    pub fn clamped(mut self) -> Self {
        self.preamp_db = self.preamp_db.clamp(-RANGE_DB, RANGE_DB);
        for band in &mut self.bands_db {
            *band = band.clamp(-RANGE_DB, RANGE_DB);
        }
        self.balance = self.balance.clamp(-1.0, 1.0);
        self
    }

    /// Per-channel balance gains. The quieter side is attenuated.
    pub fn channel_gains(&self) -> [f64; 2] {
        let balance = f64::from(self.balance);
        [(1.0 - balance).min(1.0), (1.0 + balance).min(1.0)]
    }

    /// Filter response used for playback and the curve display.
    pub fn curve(&self) -> Curve {
        Curve {
            preamp_db: self.preamp_db,
            filters: chain(&self.bands_db),
        }
    }

    /// The response at one frequency, in decibels, with the switch on.
    pub fn response_db(&self, hz: f32) -> f32 {
        self.curve().db_at(hz)
    }
}

/// Equalizer response by frequency.
pub struct Curve {
    preamp_db: f32,
    filters: Vec<Biquad>,
}

impl Curve {
    pub fn db_at(&self, hz: f32) -> f32 {
        let mut db = f64::from(self.preamp_db);
        for filter in &self.filters {
            db += filter.gain_db_at(f64::from(hz));
        }
        db as f32
    }
}

/// Band widths in octaves, based on the midpoint between adjacent bands.
///
/// The bands are unevenly spaced. A shared width makes the high bands overlap
/// and overboost presets such as Full Treble. The outer bands extend three
/// octaves below 60 Hz and one octave above 16 kHz, matching Winamp.
fn band_widths() -> [f64; 10] {
    let octaves: Vec<f64> = BANDS.iter().map(|hz| f64::from(*hz).log2()).collect();
    let mut widths = [0.0; 10];
    for (index, width) in widths.iter_mut().enumerate() {
        let below = index
            .checked_sub(1)
            .map_or(octaves[index] - 3.0, |i| octaves[i]);
        let above = octaves
            .get(index + 1)
            .copied()
            .unwrap_or(octaves[index] + 1.0);
        *width = (octaves[index] - below) / 2.0 + (above - octaves[index]) / 2.0;
    }
    widths
}

/// Builds filters whose combined response matches each slider at its centre.
/// Adjacent filters overlap, so their individual gains are solved together.
fn chain(bands_db: &[f32; 10]) -> Vec<Biquad> {
    chain_at_rate(bands_db, f64::from(SAMPLE_RATE))
}

fn chain_at_rate(bands_db: &[f32; 10], sample_rate: f64) -> Vec<Biquad> {
    let widths = band_widths();
    let target: [f64; 10] = bands_db.map(f64::from);
    if target.iter().all(|gain| gain.abs() <= f64::from(FLAT)) {
        return Vec::new();
    }
    // How much each band moves every centre, per decibel it is given.
    let mut unit = [[0.0; 10]; 10];
    for (j, (hz, width)) in BANDS.iter().zip(widths).enumerate() {
        let filter = Biquad::peaking(f64::from(*hz), width, 1.0, sample_rate);
        for (i, centre) in BANDS.iter().enumerate() {
            unit[i][j] = filter.gain_db_at(f64::from(*centre));
        }
    }
    let mut gains = target;
    for _ in 0..6 {
        let filters: Vec<(usize, Biquad)> = filters_for(&gains, &widths, sample_rate);
        let mut residual = [0.0; 10];
        for (i, centre) in BANDS.iter().enumerate() {
            let played: f64 = filters
                .iter()
                .map(|(_, filter)| filter.gain_db_at(f64::from(*centre)))
                .sum();
            residual[i] = played - target[i];
        }
        if residual.iter().all(|r| r.abs() < 0.01) {
            break;
        }
        let correction = solve(unit, residual);
        for (gain, step) in gains.iter_mut().zip(correction) {
            *gain = (*gain - step).clamp(-SOLVED_LIMIT, SOLVED_LIMIT);
        }
    }
    filters_for(&gains, &widths, sample_rate)
        .into_iter()
        .map(|(_, filter)| filter)
        .collect()
}

/// The bands worth running, with the filter for each.
fn filters_for(gains: &[f64; 10], widths: &[f64; 10], sample_rate: f64) -> Vec<(usize, Biquad)> {
    BANDS
        .iter()
        .zip(widths)
        .zip(gains)
        .enumerate()
        .filter(|(_, (_, gain))| gain.abs() > f64::from(FLAT))
        .map(|(index, ((hz, width), gain))| {
            (
                index,
                Biquad::peaking(f64::from(*hz), *width, *gain, sample_rate),
            )
        })
        .collect()
}

/// Gaussian elimination with partial pivoting, for the ten-by-ten
/// interaction of the bands.
fn solve(mut matrix: [[f64; 10]; 10], mut rhs: [f64; 10]) -> [f64; 10] {
    let n = 10;
    for column in 0..n {
        let pivot = (column..n)
            .max_by(|a, b| {
                matrix[*a][column]
                    .abs()
                    .total_cmp(&matrix[*b][column].abs())
            })
            .unwrap_or(column);
        matrix.swap(column, pivot);
        rhs.swap(column, pivot);
        let lead = matrix[column][column];
        if lead.abs() < 1e-12 {
            continue;
        }
        let pivot_row = matrix[column];
        let pivot_rhs = rhs[column];
        for row in column + 1..n {
            let factor = matrix[row][column] / lead;
            if factor == 0.0 {
                continue;
            }
            for (cell, above) in matrix[row][column..].iter_mut().zip(&pivot_row[column..]) {
                *cell -= factor * above;
            }
            rhs[row] -= factor * pivot_rhs;
        }
    }
    let mut solution = [0.0; 10];
    for row in (0..n).rev() {
        let mut sum = rhs[row];
        for k in row + 1..n {
            sum -= matrix[row][k] * solution[k];
        }
        let lead = matrix[row][row];
        solution[row] = if lead.abs() < 1e-12 { 0.0 } else { sum / lead };
    }
    solution
}

/// A named set of band gains, as Winamp shipped them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    pub bands_db: [f32; 10],
}

/// How many of `PRESETS` are the classic Winamp-shaped presets, in their order.
pub const CLASSIC_PRESET_COUNT: usize = 18;

/// A named run of `PRESETS`, so Settings can show the large list in sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresetGroup {
    pub name: &'static str,
    pub start: usize,
    pub end: usize,
}

/// Every built-in preset appears in exactly one group, in list order.
pub const PRESET_GROUPS: &[PresetGroup] = &[
    PresetGroup {
        name: "Classic",
        start: 0,
        end: 18,
    },
    PresetGroup {
        name: "Tone and boost",
        start: 18,
        end: 26,
    },
    PresetGroup {
        name: "Genres",
        start: 26,
        end: 46,
    },
    PresetGroup {
        name: "Tone shaping and voice",
        start: 46,
        end: 53,
    },
    PresetGroup {
        name: "Home and cinema",
        start: 53,
        end: 61,
    },
    PresetGroup {
        name: "Devices, moods and eras",
        start: 61,
        end: 72,
    },
    PresetGroup {
        name: "Instruments and live",
        start: 72,
        end: 83,
    },
];

/// Built-in sound modes, in the order `PRESET_GROUPS` divides them.
pub const PRESETS: &[Preset] = &[
    Preset {
        name: "Flat",
        bands_db: [0.0; 10],
    },
    Preset {
        name: "Classical",
        bands_db: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -7.2, -7.2, -7.2, -9.6],
    },
    Preset {
        name: "Club",
        bands_db: [0.0, 0.0, 8.0, 5.6, 5.6, 5.6, 3.2, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Dance",
        bands_db: [9.6, 7.2, 2.4, 0.0, 0.0, -5.6, -7.2, -7.2, 0.0, 0.0],
    },
    Preset {
        name: "Full Bass",
        bands_db: [-8.0, 9.6, 9.6, 5.6, 1.6, -4.0, -8.0, -10.4, -11.2, -11.2],
    },
    Preset {
        name: "Full Bass & Treble",
        bands_db: [7.2, 5.6, 0.0, -7.2, -4.8, 1.6, 8.0, 11.2, 12.0, 12.0],
    },
    Preset {
        name: "Full Treble",
        bands_db: [-9.6, -9.6, -9.6, -4.0, 2.4, 11.2, 12.0, 12.0, 12.0, 12.0],
    },
    Preset {
        name: "Laptop Speakers / Headphones",
        bands_db: [4.8, 11.2, 5.6, -3.2, -2.4, 1.6, 4.8, 9.6, 12.0, 12.0],
    },
    Preset {
        name: "Large Hall",
        bands_db: [10.4, 10.4, 5.6, 5.6, 0.0, -4.8, -4.8, -4.8, 0.0, 0.0],
    },
    Preset {
        name: "Live",
        bands_db: [-4.8, 0.0, 4.0, 5.6, 5.6, 5.6, 4.0, 2.4, 2.4, 2.4],
    },
    Preset {
        name: "Party",
        bands_db: [7.2, 7.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 7.2, 7.2],
    },
    Preset {
        name: "Pop",
        bands_db: [-1.6, 4.8, 7.2, 8.0, 5.6, 0.0, -2.4, -2.4, -1.6, -1.6],
    },
    Preset {
        name: "Reggae",
        bands_db: [0.0, 0.0, 0.0, -5.6, 0.0, 6.4, 6.4, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Rock",
        bands_db: [8.0, 4.8, -5.6, -8.0, -3.2, 4.0, 8.8, 11.2, 11.2, 11.2],
    },
    Preset {
        name: "Ska",
        bands_db: [-2.4, -4.8, -4.0, 0.0, 4.0, 5.6, 8.8, 9.6, 11.2, 9.6],
    },
    Preset {
        name: "Soft",
        bands_db: [4.8, 1.6, 0.0, -2.4, 0.0, 4.0, 8.0, 9.6, 11.2, 12.0],
    },
    Preset {
        name: "Soft Rock",
        bands_db: [4.0, 4.0, 2.4, 0.0, -4.0, -5.6, -3.2, 0.0, 2.4, 8.8],
    },
    Preset {
        name: "Techno",
        bands_db: [8.0, 5.6, 0.0, -5.6, -4.8, 0.0, 8.0, 9.6, 9.6, 8.8],
    },
    Preset {
        name: "Bass Booster",
        bands_db: [8.8, 7.2, 5.6, 3.2, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Bass Reducer",
        bands_db: [-8.8, -7.2, -5.6, -3.2, -0.8, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Treble Booster",
        bands_db: [0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 3.2, 5.6, 7.2, 8.8],
    },
    Preset {
        name: "Vocal Booster",
        bands_db: [-2.4, -4.8, -4.8, 1.6, 5.6, 5.6, 4.0, 1.6, 0.0, -2.4],
    },
    Preset {
        name: "Small Speakers",
        bands_db: [-8.0, -6.4, -4.0, -1.6, 1.6, 3.2, 4.8, 5.6, 5.6, 5.6],
    },
    Preset {
        name: "Spoken Word",
        bands_db: [-3.2, -0.8, 0.0, 0.8, 4.0, 5.6, 4.8, 2.4, 0.8, 0.0],
    },
    Preset {
        name: "Loudness",
        bands_db: [9.6, 6.4, 0.0, 0.0, -2.4, 0.0, -1.6, 0.0, 8.0, 1.6],
    },
    Preset {
        name: "Night Listening",
        bands_db: [-4.8, -3.2, -1.6, 0.8, 2.4, 3.2, 2.4, 0.8, -1.6, -3.2],
    },
    Preset {
        name: "Jazz",
        bands_db: [4.8, 3.2, 1.6, 2.4, -1.6, -1.6, 0.0, 2.4, 4.0, 5.6],
    },
    Preset {
        name: "Blues",
        bands_db: [5.6, 4.0, 2.4, 0.0, 1.6, 3.2, 4.0, 3.2, 2.4, 1.6],
    },
    Preset {
        name: "Country",
        bands_db: [3.2, 2.4, 0.0, 0.0, 1.6, 3.2, 4.8, 4.8, 3.2, 2.4],
    },
    Preset {
        name: "Folk",
        bands_db: [3.2, 2.4, 0.8, 0.0, 0.0, 1.6, 3.2, 4.0, 3.2, 1.6],
    },
    Preset {
        name: "Acoustic",
        bands_db: [2.4, 2.0, 1.0, 0.0, 0.8, 2.0, 3.0, 3.6, 3.0, 2.0],
    },
    Preset {
        name: "Metal",
        bands_db: [7.2, 5.6, -1.6, -4.8, -2.4, 3.2, 7.2, 8.8, 9.6, 8.0],
    },
    Preset {
        name: "Punk",
        bands_db: [6.4, 4.8, -0.8, -2.4, 0.0, 4.0, 6.4, 7.2, 7.2, 6.4],
    },
    Preset {
        name: "Indie",
        bands_db: [3.2, 2.4, 0.8, -0.8, 0.8, 2.4, 3.2, 4.0, 3.2, 2.4],
    },
    Preset {
        name: "Electronic",
        bands_db: [6.4, 4.8, 1.6, 0.0, 1.6, 3.2, 5.6, 6.4, 6.4, 5.6],
    },
    Preset {
        name: "House",
        bands_db: [7.2, 5.6, 2.4, 0.8, 1.6, 3.2, 4.8, 5.6, 5.6, 5.6],
    },
    Preset {
        name: "Trance",
        bands_db: [6.4, 4.8, 1.6, 0.0, 2.4, 4.0, 6.4, 7.2, 6.4, 4.8],
    },
    Preset {
        name: "Drum & Bass",
        bands_db: [8.0, 6.4, 2.4, -1.6, -0.8, 1.6, 4.0, 5.6, 6.4, 5.6],
    },
    Preset {
        name: "Dubstep",
        bands_db: [8.8, 7.2, 3.2, -2.4, -3.2, -1.6, 2.4, 4.8, 5.6, 4.0],
    },
    Preset {
        name: "Hip-Hop",
        bands_db: [8.0, 6.4, 4.0, 2.4, 0.8, 0.0, 1.6, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "R&B",
        bands_db: [5.6, 4.8, 3.2, 1.6, 0.0, -0.8, 1.6, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Soul",
        bands_db: [4.8, 4.0, 2.4, 1.6, 0.8, 0.8, 2.4, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Funk",
        bands_db: [6.4, 4.8, 2.4, 0.0, 1.6, 3.2, 4.8, 5.6, 4.8, 3.2],
    },
    Preset {
        name: "Disco",
        bands_db: [6.4, 4.8, 3.2, 1.6, 1.6, 3.2, 4.8, 5.6, 5.6, 4.8],
    },
    Preset {
        name: "Ambient",
        bands_db: [3.2, 2.4, 1.6, 0.8, 0.8, 0.8, 1.6, 2.4, 2.4, 1.6],
    },
    Preset {
        name: "Lo-Fi",
        bands_db: [4.0, 3.2, 2.4, 1.6, 0.0, -1.6, -2.4, -3.2, -4.0, -4.8],
    },
    Preset {
        name: "Warm",
        bands_db: [3.2, 3.2, 2.4, 1.6, 0.8, 0.0, -0.8, -1.6, -2.4, -3.2],
    },
    Preset {
        name: "Bright",
        bands_db: [-1.6, -0.8, 0.0, 0.8, 1.6, 2.4, 3.2, 4.0, 4.8, 5.6],
    },
    Preset {
        name: "V-Shape",
        bands_db: [6.4, 4.8, 1.6, 0.0, -2.4, -2.4, 0.0, 2.4, 4.8, 6.4],
    },
    Preset {
        name: "Mid Boost",
        bands_db: [-2.4, -1.6, 0.0, 2.4, 4.0, 4.0, 2.4, 0.0, -1.6, -2.4],
    },
    Preset {
        name: "Vocal Clarity",
        bands_db: [-3.2, -2.4, -1.6, 0.8, 3.2, 4.0, 3.2, 1.6, 0.0, -1.6],
    },
    Preset {
        name: "Podcast",
        bands_db: [-4.0, -3.2, -1.6, 0.8, 3.2, 4.0, 3.2, 1.6, 0.0, -1.6],
    },
    Preset {
        name: "Audiobook",
        bands_db: [-4.8, -3.6, -2.0, 0.4, 2.8, 3.6, 2.8, 1.2, -0.4, -1.6],
    },
    Preset {
        name: "Gaming",
        bands_db: [5.6, 4.0, 1.6, 0.0, -1.6, 1.6, 3.2, 4.8, 4.8, 3.2],
    },
    Preset {
        name: "Cinema",
        bands_db: [6.4, 5.6, 2.4, 0.0, 0.8, 1.6, 2.4, 3.2, 4.0, 3.2],
    },
    Preset {
        name: "Concert",
        bands_db: [4.8, 3.2, 1.6, 0.8, 0.0, 1.6, 3.2, 4.0, 4.0, 3.2],
    },
    Preset {
        name: "Stadium",
        bands_db: [5.6, 4.0, 2.4, -0.8, -1.6, 0.0, 2.4, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Studio",
        bands_db: [1.6, 1.2, 0.8, 0.4, 0.0, 0.4, 0.8, 1.2, 1.6, 1.6],
    },
    Preset {
        name: "Earbuds",
        bands_db: [3.2, 2.4, 1.6, 0.8, 0.8, 1.6, 2.4, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Car Audio",
        bands_db: [5.6, 4.8, 3.2, 1.6, 0.0, -1.6, -0.8, 1.6, 3.2, 2.4],
    },
    Preset {
        name: "TV",
        bands_db: [-2.4, -1.6, -0.8, 0.8, 2.4, 3.2, 2.4, 1.6, 0.8, 0.0],
    },
    Preset {
        name: "Bass Heavy",
        bands_db: [9.6, 8.0, 4.0, 1.6, 0.0, -0.8, -1.6, -2.4, -2.4, -2.4],
    },
    Preset {
        name: "Subwoofer",
        bands_db: [10.4, 8.8, 3.2, 0.0, -1.6, -2.4, -3.2, -4.0, -4.0, -4.0],
    },
    Preset {
        name: "Sleep",
        bands_db: [-4.0, -3.2, -2.4, -1.6, -0.8, -1.6, -2.4, -3.2, -4.0, -5.6],
    },
    Preset {
        name: "Meditation",
        bands_db: [-2.4, -1.6, -0.8, 0.0, 0.8, 0.8, 0.0, -0.8, -1.6, -2.4],
    },
    Preset {
        name: "Focus",
        bands_db: [-1.6, -0.8, 0.0, 0.8, 1.6, 1.6, 0.8, 0.0, -0.8, -1.6],
    },
    Preset {
        name: "Workout",
        bands_db: [7.2, 6.4, 3.2, 1.6, 1.6, 2.4, 3.2, 4.0, 4.0, 3.2],
    },
    Preset {
        name: "Running",
        bands_db: [6.4, 5.6, 2.4, 0.8, 1.6, 2.4, 3.2, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Karaoke",
        bands_db: [-2.4, -1.6, -0.8, 0.8, 3.2, 3.2, 2.4, 1.6, 0.8, 0.0],
    },
    Preset {
        name: "Vinyl",
        bands_db: [2.4, 2.0, 1.6, 0.8, 0.0, -0.8, -1.6, -2.4, -3.2, -4.0],
    },
    Preset {
        name: "Radio",
        bands_db: [-4.0, -2.4, 0.0, 1.6, 2.4, 2.4, 1.6, 0.8, 0.0, -0.8],
    },
    Preset {
        name: "80s",
        bands_db: [5.6, 4.8, 2.4, 0.0, 1.6, 3.2, 4.8, 5.6, 5.6, 4.8],
    },
    Preset {
        name: "90s",
        bands_db: [5.6, 4.0, 1.6, 0.0, 0.8, 2.4, 3.2, 4.0, 4.0, 3.2],
    },
    Preset {
        name: "Classical Chamber",
        bands_db: [2.4, 1.6, 0.8, 0.0, 0.8, 1.6, 2.4, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Orchestral",
        bands_db: [5.6, 4.0, 1.6, 0.0, -0.8, 0.8, 2.4, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Opera",
        bands_db: [-1.6, -0.8, 0.0, 1.6, 3.2, 4.0, 3.2, 2.4, 1.6, 0.8],
    },
    Preset {
        name: "Piano",
        bands_db: [2.4, 2.0, 1.2, 0.4, 0.8, 1.6, 2.4, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Guitar",
        bands_db: [3.2, 2.4, 1.6, 0.8, 1.6, 2.4, 3.2, 4.0, 3.2, 2.4],
    },
    Preset {
        name: "Bass Guitar",
        bands_db: [7.2, 6.4, 4.0, 1.6, 0.0, -1.6, -2.4, -3.2, -3.2, -2.4],
    },
    Preset {
        name: "Drums",
        bands_db: [6.4, 4.8, 2.4, 0.0, 0.0, 2.4, 4.0, 5.6, 5.6, 4.8],
    },
    Preset {
        name: "Small Club",
        bands_db: [4.8, 4.0, 2.4, 0.8, 0.8, 1.6, 2.4, 3.2, 3.2, 2.4],
    },
    Preset {
        name: "Outdoor",
        bands_db: [3.2, 2.4, 1.6, 0.0, -0.8, 0.0, 1.6, 2.4, 2.4, 1.6],
    },
    Preset {
        name: "Late Night",
        bands_db: [-3.2, -2.4, -1.6, 0.0, 1.6, 2.4, 1.6, 0.0, -1.6, -2.4],
    },
];

/// The interface name of a built-in preset group in `locale`.
pub fn group_name(locale: Locale, name: &str) -> Cow<'static, str> {
    match name {
        "Classic" => gettext(locale, "Classic"),
        "Tone and boost" => gettext(locale, "Tone and boost"),
        "Genres" => gettext(locale, "Genres"),
        "Tone shaping and voice" => gettext(locale, "Tone shaping and voice"),
        "Home and cinema" => gettext(locale, "Home and cinema"),
        "Devices, moods and eras" => gettext(locale, "Devices, moods and eras"),
        "Instruments and live" => gettext(locale, "Instruments and live"),
        _ => Cow::Owned(name.to_owned()),
    }
}

/// The interface name of a built-in equalizer preset in `locale`.
pub fn preset_name(locale: Locale, name: &str) -> Cow<'static, str> {
    match name {
        "Flat" => gettext(locale, "Flat"),
        "Classical" => gettext(locale, "Classical"),
        "Club" => gettext(locale, "Club"),
        "Dance" => gettext(locale, "Dance"),
        "Full Bass" => gettext(locale, "Full Bass"),
        "Full Bass & Treble" => gettext(locale, "Full Bass & Treble"),
        "Full Treble" => gettext(locale, "Full Treble"),
        "Laptop Speakers / Headphones" => gettext(locale, "Laptop Speakers / Headphones"),
        "Large Hall" => gettext(locale, "Large Hall"),
        "Live" => gettext(locale, "Live"),
        "Party" => gettext(locale, "Party"),
        "Pop" => gettext(locale, "Pop"),
        "Reggae" => gettext(locale, "Reggae"),
        "Rock" => gettext(locale, "Rock"),
        "Ska" => gettext(locale, "Ska"),
        "Soft" => gettext(locale, "Soft"),
        "Soft Rock" => gettext(locale, "Soft Rock"),
        "Techno" => gettext(locale, "Techno"),
        "Bass Booster" => gettext(locale, "Bass Booster"),
        "Bass Reducer" => gettext(locale, "Bass Reducer"),
        "Treble Booster" => gettext(locale, "Treble Booster"),
        "Vocal Booster" => gettext(locale, "Vocal Booster"),
        "Small Speakers" => gettext(locale, "Small Speakers"),
        "Spoken Word" => gettext(locale, "Spoken Word"),
        "Loudness" => gettext(locale, "Loudness"),
        "Night Listening" => gettext(locale, "Night Listening"),
        "Jazz" => gettext(locale, "Jazz"),
        "Blues" => gettext(locale, "Blues"),
        "Country" => gettext(locale, "Country"),
        "Folk" => gettext(locale, "Folk"),
        "Acoustic" => gettext(locale, "Acoustic"),
        "Metal" => gettext(locale, "Metal"),
        "Punk" => gettext(locale, "Punk"),
        "Indie" => gettext(locale, "Indie"),
        "Electronic" => gettext(locale, "Electronic"),
        "House" => gettext(locale, "House"),
        "Trance" => gettext(locale, "Trance"),
        "Drum & Bass" => gettext(locale, "Drum & Bass"),
        "Dubstep" => gettext(locale, "Dubstep"),
        "Hip-Hop" => gettext(locale, "Hip-Hop"),
        "R&B" => gettext(locale, "R&B"),
        "Soul" => gettext(locale, "Soul"),
        "Funk" => gettext(locale, "Funk"),
        "Disco" => gettext(locale, "Disco"),
        "Ambient" => gettext(locale, "Ambient"),
        "Lo-Fi" => gettext(locale, "Lo-Fi"),
        "Warm" => gettext(locale, "Warm"),
        "Bright" => gettext(locale, "Bright"),
        "V-Shape" => gettext(locale, "V-Shape"),
        "Mid Boost" => gettext(locale, "Mid Boost"),
        "Vocal Clarity" => gettext(locale, "Vocal Clarity"),
        "Podcast" => gettext(locale, "Podcast"),
        "Audiobook" => gettext(locale, "Audiobook"),
        "Gaming" => gettext(locale, "Gaming"),
        "Cinema" => gettext(locale, "Cinema"),
        "Concert" => gettext(locale, "Concert"),
        "Stadium" => gettext(locale, "Stadium"),
        "Studio" => gettext(locale, "Studio"),
        "Earbuds" => gettext(locale, "Earbuds"),
        "Car Audio" => gettext(locale, "Car Audio"),
        "TV" => gettext(locale, "TV"),
        "Bass Heavy" => gettext(locale, "Bass Heavy"),
        "Subwoofer" => gettext(locale, "Subwoofer"),
        "Sleep" => gettext(locale, "Sleep"),
        "Meditation" => gettext(locale, "Meditation"),
        "Focus" => gettext(locale, "Focus"),
        "Workout" => gettext(locale, "Workout"),
        "Running" => gettext(locale, "Running"),
        "Karaoke" => gettext(locale, "Karaoke"),
        "Vinyl" => gettext(locale, "Vinyl"),
        "Radio" => gettext(locale, "Radio"),
        "80s" => gettext(locale, "80s"),
        "90s" => gettext(locale, "90s"),
        "Classical Chamber" => gettext(locale, "Classical Chamber"),
        "Orchestral" => gettext(locale, "Orchestral"),
        "Opera" => gettext(locale, "Opera"),
        "Piano" => gettext(locale, "Piano"),
        "Guitar" => gettext(locale, "Guitar"),
        "Bass Guitar" => gettext(locale, "Bass Guitar"),
        "Drums" => gettext(locale, "Drums"),
        "Small Club" => gettext(locale, "Small Club"),
        "Outdoor" => gettext(locale, "Outdoor"),
        "Late Night" => gettext(locale, "Late Night"),
        _ => Cow::Owned(name.to_owned()),
    }
}

/// The settings as the window and the player's thread share them.
pub type SharedEq = Arc<Mutex<EqSettings>>;

pub fn shared() -> SharedEq {
    Arc::new(Mutex::new(EqSettings::default()))
}

/// A second-order section in direct form I, one per band and channel.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    sample_rate: f64,
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    /// A peaking filter after the Audio EQ Cookbook, `width` octaves wide
    /// between its half-gain points and normalised by `a0`. The width is
    /// taken the cookbook's digital way, with its `w0 / sin(w0)` term: near
    /// the top of the band the plain analog Q would have come out three
    /// times too narrow, which is what rippled the treble.
    fn peaking(hz: f64, width: f64, gain_db: f64, sample_rate: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = std::f64::consts::TAU * hz / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin * ((std::f64::consts::LN_2 / 2.0) * width * w0 / sin).sinh();
        let a0 = 1.0 + alpha / a;
        Self {
            sample_rate,
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
            ..Self::default()
        }
    }

    /// The filter's gain at a frequency, in decibels, from its transfer
    /// function on the unit circle: what is played, including the bend
    /// the bilinear transform puts near the top of the band.
    fn gain_db_at(&self, hz: f64) -> f64 {
        let w = std::f64::consts::TAU * hz / self.sample_rate;
        let (sin1, cos1) = w.sin_cos();
        let (sin2, cos2) = (2.0 * w).sin_cos();
        let numerator = (self.b0 + self.b1 * cos1 + self.b2 * cos2).powi(2)
            + (self.b1 * sin1 + self.b2 * sin2).powi(2);
        let denominator = (1.0 + self.a1 * cos1 + self.a2 * cos2).powi(2)
            + (self.a1 * sin1 + self.a2 * sin2).powi(2);
        10.0 * (numerator / denominator).log10()
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// The filters on the player's thread, rebuilt when the settings change.
pub struct Processor {
    sample_rate: f64,
    shared: SharedEq,
    applied: EqSettings,
    /// One chain per channel; a band at flat is left out of the chain.
    chains: Vec<Vec<Biquad>>,
    gain: f64,
}

impl Processor {
    pub fn new(shared: SharedEq) -> Self {
        Self::at_rate(shared, SAMPLE_RATE)
    }

    /// Process native-rate audio without resampling it for the equalizer.
    pub fn at_rate(shared: SharedEq, sample_rate: u32) -> Self {
        let mut processor = Self {
            sample_rate: f64::from(sample_rate.max(1)),
            shared,
            applied: EqSettings::default(),
            chains: vec![Vec::new(); NUM_CHANNELS as usize],
            gain: 1.0,
        };
        processor.rebuild();
        processor
    }

    fn rebuild(&mut self) {
        let settings = self.applied;
        self.gain = 10f64.powf(f64::from(settings.preamp_db) / 20.0);
        self.chains =
            vec![chain_at_rate(&settings.bands_db, self.sample_rate); NUM_CHANNELS as usize];
    }

    /// Discards the previous signal without changing the filter settings.
    pub fn reset(&mut self) {
        for filter in self.chains.iter_mut().flatten() {
            filter.x1 = 0.0;
            filter.x2 = 0.0;
            filter.y1 = 0.0;
            filter.y2 = 0.0;
        }
    }

    /// Runs interleaved stereo samples through the equalizer, in place.
    pub fn process(&mut self, samples: &mut [f64]) {
        self.sync();
        self.apply(samples);
    }

    /// Takes up the shared settings. Locks and may allocate, so a realtime
    /// thread leaves this to another one: see `prepared`.
    fn sync(&mut self) {
        let wanted = self
            .shared
            .lock()
            .map(|settings| settings.clamped())
            .unwrap_or(self.applied);
        if wanted != self.applied {
            self.applied = wanted;
            self.rebuild();
        }
    }

    /// A processor with the shared settings already applied, for handing to
    /// a realtime thread that calls `apply` and never looks at them.
    #[cfg(target_os = "linux")]
    pub fn prepared(shared: SharedEq, sample_rate: u32) -> Self {
        let mut processor = Self::at_rate(shared, sample_rate);
        processor.sync();
        processor
    }

    /// `process` with the settings as they stand. No lock, no allocation.
    pub fn apply(&mut self, samples: &mut [f64]) {
        let shaping = self.applied.on && !(self.chains[0].is_empty() && self.gain == 1.0);
        let gains = self.applied.channel_gains();
        let placing = self.applied.mono || gains != [1.0, 1.0];
        if !shaping && !placing {
            return;
        }
        let channels = self.chains.len();
        for frame in samples.chunks_exact_mut(channels) {
            if shaping {
                for (sample, chain) in frame.iter_mut().zip(self.chains.iter_mut()) {
                    let mut y = *sample * self.gain;
                    for filter in chain.iter_mut() {
                        y = filter.run(y);
                    }
                    *sample = y;
                }
            }
            if self.applied.mono && frame.len() == 2 {
                let middle = (frame[0] + frame[1]) / 2.0;
                frame[0] = middle;
                frame[1] = middle;
            }
            for (sample, gain) in frame.iter_mut().zip(gains) {
                // No ceiling here. These are floats with room to spare, and
                // the one ceiling in the chain sits at the end, past the
                // volume: a boost that would clip at full volume is fine
                // three notches down, and holding it back here would take
                // that away for good. See `vis::Tapped`.
                *sample *= gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, frames: usize) -> Vec<f64> {
        (0..frames)
            .flat_map(|i| {
                let t = i as f64 / f64::from(SAMPLE_RATE);
                let sample = 0.25 * (std::f64::consts::TAU * f64::from(hz) * t).sin();
                [sample, sample]
            })
            .collect()
    }

    fn rms(samples: &[f64]) -> f64 {
        (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).sqrt()
    }

    #[test]
    fn a_boosted_band_makes_its_tone_louder_and_leaves_others_alone() {
        let shared = shared();
        shared.lock().unwrap().on = true;
        shared.lock().unwrap().bands_db[4] = 12.0; // 1 kHz
        let mut processor = Processor::new(shared);
        let mut at_band = tone(1000.0, 8192);
        let before = rms(&at_band[4096..]);
        processor.process(&mut at_band);
        let after = rms(&at_band[4096..]);
        let gain_db = 20.0 * (after / before).log10();
        assert!((gain_db - 12.0).abs() < 1.0, "1 kHz gained {gain_db:.1} dB");

        let mut far = tone(60.0, 8192);
        let before = rms(&far[4096..]);
        processor.process(&mut far);
        let after = rms(&far[4096..]);
        let gain_db = 20.0 * (after / before).log10();
        assert!(gain_db.abs() < 1.0, "60 Hz moved {gain_db:.1} dB");
    }

    #[test]
    fn off_or_flat_changes_nothing_and_the_preamp_scales() {
        let shared = shared();
        let mut processor = Processor::new(shared.clone());
        let original = tone(440.0, 1024);
        let mut samples = original.clone();
        processor.process(&mut samples);
        assert_eq!(samples, original);

        shared.lock().unwrap().on = true;
        let mut samples = original.clone();
        processor.process(&mut samples);
        assert_eq!(samples, original);

        shared.lock().unwrap().preamp_db = 6.0;
        let mut samples = original.clone();
        processor.process(&mut samples);
        let ratio = rms(&samples) / rms(&original);
        assert!((20.0 * ratio.log10() - 6.0).abs() < 0.1);

        shared.lock().unwrap().preamp_db = -6.0;
        let mut samples = original.clone();
        processor.process(&mut samples);
        let ratio = rms(&samples) / rms(&original);
        assert!((20.0 * ratio.log10() + 6.0).abs() < 0.1);
    }

    #[test]
    fn the_drawn_response_peaks_at_the_band_and_adds_the_preamp() {
        let mut settings = EqSettings::default();
        settings.bands_db[7] = 6.0; // 12 kHz
        settings.preamp_db = -3.0;
        assert!((settings.response_db(12_000.0) - 3.0).abs() < 0.1);
        assert!((settings.response_db(100.0) + 3.0).abs() < 0.2);
        let clamped = EqSettings {
            preamp_db: 20.0,
            bands_db: [20.0; 10],
            ..settings
        }
        .clamped();
        assert_eq!(clamped.preamp_db, RANGE_DB);
        assert!(clamped.bands_db.iter().all(|band| *band == RANGE_DB));
    }

    #[test]
    fn balance_turns_one_side_down_and_mono_makes_the_sides_the_same() {
        let shared = shared();
        let mut processor = Processor::new(shared.clone());
        let mut samples = vec![0.5, -0.25, 0.5, -0.25];
        shared.lock().unwrap().balance = 0.5;
        processor.process(&mut samples);
        assert_eq!(samples, vec![0.25, -0.25, 0.25, -0.25]);

        shared.lock().unwrap().balance = 0.0;
        shared.lock().unwrap().mono = true;
        let mut samples = vec![0.5, -0.25];
        processor.process(&mut samples);
        assert_eq!(samples, vec![0.125, 0.125]);
        assert_eq!(
            EqSettings {
                balance: 3.0,
                ..EqSettings::default()
            }
            .clamped()
            .balance,
            1.0
        );
    }

    /// Every preset, played, meets its sliders at every band's centre,
    /// which the top three bands, a fifth of an octave apart, did not.
    #[test]
    fn what_is_played_meets_the_sliders_at_every_band() {
        for preset in PRESETS {
            let settings = EqSettings {
                on: true,
                bands_db: preset.bands_db,
                ..EqSettings::default()
            };
            let curve = settings.curve();
            for (hz, wanted) in BANDS.iter().zip(preset.bands_db) {
                let got = curve.db_at(*hz);
                assert!(
                    (got - wanted).abs() < 0.3,
                    "{} at {hz} Hz plays {got:.1} dB for {wanted:.1}",
                    preset.name
                );
            }
        }
    }

    /// One slider moves its own band and leaves the neighbours' centres
    /// alone, even at the top where they sit close together.
    #[test]
    fn a_slider_leaves_its_neighbours_centres_alone() {
        let mut settings = EqSettings::default();
        settings.bands_db[8] = 12.0; // 14 kHz
        let curve = settings.curve();
        assert!((curve.db_at(14_000.0) - 12.0).abs() < 0.3);
        assert!(
            curve.db_at(12_000.0).abs() < 0.3,
            "12 kHz moved {:.1}",
            curve.db_at(12_000.0)
        );
        assert!(
            curve.db_at(16_000.0).abs() < 0.3,
            "16 kHz moved {:.1}",
            curve.db_at(16_000.0)
        );
        assert!(curve.db_at(1_000.0).abs() < 0.1);
        // Between two boosted neighbours the response does not sag away.
        settings.bands_db[7] = 12.0; // 12 kHz too
        let curve = settings.curve();
        assert!(
            curve.db_at(13_000.0) > 9.0,
            "13 kHz sags to {:.1}",
            curve.db_at(13_000.0)
        );
    }

    /// The outer sliders reach past their centres: the sub-bass follows
    /// the 60 Hz slider and the air follows the 16 kHz one, as they did.
    #[test]
    fn the_outer_sliders_reach_the_ends() {
        let mut settings = EqSettings::default();
        settings.bands_db[0] = 12.0;
        let curve = settings.curve();
        assert!(
            curve.db_at(30.0) > 6.0,
            "30 Hz gets {:.1}",
            curve.db_at(30.0)
        );
        assert!(curve.db_at(170.0).abs() < 0.3);
        let mut settings = EqSettings::default();
        settings.bands_db[9] = 12.0;
        let curve = settings.curve();
        // A peaking filter is back at 0 dB by the sample rate's top, so
        // half the slider is what 19 kHz can hold.
        assert!(
            curve.db_at(19_000.0) > 5.0,
            "19 kHz gets {:.1}",
            curve.db_at(19_000.0)
        );
        assert!(curve.db_at(14_000.0).abs() < 0.3);
    }

    #[test]
    fn every_preset_stays_within_the_range() {
        assert_eq!(PRESETS[0].name, "Flat");
        for preset in PRESETS {
            assert!(
                preset.bands_db.iter().all(|band| band.abs() <= RANGE_DB),
                "{} leaves the range",
                preset.name
            );
        }
    }

    #[test]
    fn preset_groups_cover_every_mode_once_in_order() {
        assert_eq!(PRESETS.len(), 83);
        assert_eq!(PRESET_GROUPS[0].end, CLASSIC_PRESET_COUNT);
        let mut next = 0;
        for group in PRESET_GROUPS {
            assert_eq!(group.start, next, "{} starts a gap", group.name);
            assert!(group.end > group.start, "{} is empty", group.name);
            next = group.end;
        }
        assert_eq!(next, PRESETS.len(), "the last group covers the tail");
        let mut names: Vec<&str> = PRESETS.iter().map(|preset| preset.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PRESETS.len(), "preset names are unique");
    }
}
