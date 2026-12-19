//! Local listening statistics, computed from the play history.
//!
//! Only plays recorded on this computer count. A period filters the plays by
//! their timestamp; the daily chart always shows the last seven local days.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::api::models::{Album, ArtistRef, Image, PlayHistory, Track};
use crate::i18n::{Locale, gettext};

/// How far back the statistics look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    Week,
    Month,
    Year,
    All,
}

impl Period {
    pub const ALL: [Period; 4] = [Self::Week, Self::Month, Self::Year, Self::All];

    /// The size of the window in seconds before `now`, or `None` for all time.
    fn window(self) -> Option<i64> {
        match self {
            Self::Week => Some(7 * 86_400),
            Self::Month => Some(30 * 86_400),
            Self::Year => Some(365 * 86_400),
            Self::All => None,
        }
    }

    pub fn label(self, locale: Locale) -> Cow<'static, str> {
        match self {
            Self::Week => gettext(locale, "Last 7 days"),
            Self::Month => gettext(locale, "Last 30 days"),
            Self::Year => gettext(locale, "Last 12 months"),
            Self::All => gettext(locale, "All time"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub plays: u32,
    pub ms: u64,
    pub artists: usize,
    pub tracks: usize,
    pub albums: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArtistTotal {
    pub id: Option<String>,
    pub name: String,
    pub plays: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackTotal {
    pub track: Track,
    pub plays: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlbumTotal {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub images: Vec<Image>,
    pub plays: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayTotal {
    /// The local date, `YYYY-MM-DD`.
    pub date: String,
    pub day: i8,
    pub month: i8,
    pub plays: u32,
    pub ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub totals: Totals,
    pub artists: Vec<ArtistTotal>,
    pub tracks: Vec<TrackTotal>,
    pub albums: Vec<AlbumTotal>,
    /// Seven days ending today, oldest first.
    pub days: Vec<DayTotal>,
}

/// How many entries each top list keeps.
const ARTISTS_KEPT: usize = 5;
const ALBUMS_KEPT: usize = 5;
const TRACKS_KEPT: usize = 10;

fn play_time(play: &PlayHistory) -> Option<Timestamp> {
    play.played_at
        .as_deref()
        .and_then(|at| at.parse::<Timestamp>().ok())
}

fn track_key(track: &Track) -> String {
    if !track.uri.is_empty() {
        format!("uri:{}", track.uri)
    } else {
        format!(
            "name:{}|{}",
            track.name.to_lowercase(),
            track.artist_names().to_lowercase()
        )
    }
}

fn artist_key(artist: &ArtistRef) -> String {
    match artist.id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => format!("id:{id}"),
        None => format!("name:{}", artist.name.to_lowercase()),
    }
}

fn album_key(album: &Album) -> String {
    if !album.id.is_empty() {
        format!("id:{}", album.id)
    } else {
        format!("name:{}", album.name.to_lowercase())
    }
}

/// Computes the selected period's totals and top lists, plus the daily chart
/// for the last seven local days ending at `now`.
pub fn compute(plays: &[PlayHistory], period: Period, now: Timestamp, tz: TimeZone) -> Stats {
    let now_second = now.as_second();
    let cutoff = period
        .window()
        .map(|window| now_second.saturating_sub(window));
    let today = now.to_zoned(tz.clone()).date();
    let mut days: Vec<DayTotal> = (0..7)
        .rev()
        .map(|days_ago| {
            let date = today
                .checked_sub(jiff::Span::new().days(days_ago))
                .unwrap_or(today);
            DayTotal {
                date: date.to_string(),
                day: date.day(),
                month: date.month(),
                plays: 0,
                ms: 0,
            }
        })
        .collect();
    let day_index: HashMap<String, usize> = days
        .iter()
        .enumerate()
        .map(|(index, day)| (day.date.clone(), index))
        .collect();

    let mut totals = Totals::default();
    let mut seen_artists: HashSet<String> = HashSet::new();
    let mut seen_tracks: HashSet<String> = HashSet::new();
    let mut seen_albums: HashSet<String> = HashSet::new();
    let mut artists: HashMap<String, ArtistTotal> = HashMap::new();
    let mut tracks: HashMap<String, TrackTotal> = HashMap::new();
    let mut albums: HashMap<String, AlbumTotal> = HashMap::new();

    for play in plays {
        let time = play_time(play);
        let in_period = match cutoff {
            None => true,
            Some(cutoff) => time.is_some_and(|time| time.as_second() >= cutoff),
        };
        if in_period {
            let track = &play.track;
            let ms = u64::from(track.duration_ms);
            totals.plays += 1;
            totals.ms += ms;
            seen_tracks.insert(track_key(track));
            if !track.name.is_empty() {
                tracks
                    .entry(track_key(track))
                    .and_modify(|total| total.plays += 1)
                    .or_insert_with(|| TrackTotal {
                        track: track.clone(),
                        plays: 1,
                    });
            }
            if let Some(album) = track.album.as_ref().filter(|album| !album.name.is_empty()) {
                let key = album_key(album);
                seen_albums.insert(key.clone());
                let artist = track.artist_names();
                albums
                    .entry(key)
                    .and_modify(|total| total.plays += 1)
                    .or_insert_with(|| AlbumTotal {
                        id: album.id.clone(),
                        name: album.name.clone(),
                        artist,
                        images: album.images.clone(),
                        plays: 1,
                    });
            }
            for artist in &track.artists {
                if artist.name.is_empty() {
                    continue;
                }
                let key = artist_key(artist);
                seen_artists.insert(key.clone());
                artists
                    .entry(key)
                    .and_modify(|total| total.plays += 1)
                    .or_insert_with(|| ArtistTotal {
                        id: artist.id.clone().filter(|id| !id.is_empty()),
                        name: artist.name.clone(),
                        plays: 1,
                    });
            }
        }
        // The chart does not depend on the selected period.
        if let Some(time) = time {
            let date = time.to_zoned(tz.clone()).date().to_string();
            if let Some(&index) = day_index.get(&date) {
                days[index].plays += 1;
                days[index].ms += u64::from(play.track.duration_ms);
            }
        }
    }

    totals.artists = seen_artists.len();
    totals.tracks = seen_tracks.len();
    totals.albums = seen_albums.len();

    let mut artists: Vec<ArtistTotal> = artists.into_values().collect();
    artists.sort_by(|a, b| {
        b.plays
            .cmp(&a.plays)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    artists.truncate(ARTISTS_KEPT);

    let mut tracks: Vec<TrackTotal> = tracks.into_values().collect();
    tracks.sort_by(|a, b| {
        b.plays.cmp(&a.plays).then_with(|| {
            a.track
                .name
                .to_lowercase()
                .cmp(&b.track.name.to_lowercase())
                .then_with(|| {
                    a.track
                        .artist_names()
                        .to_lowercase()
                        .cmp(&b.track.artist_names().to_lowercase())
                })
        })
    });
    tracks.truncate(TRACKS_KEPT);

    let mut albums: Vec<AlbumTotal> = albums.into_values().collect();
    albums.sort_by(|a, b| {
        b.plays
            .cmp(&a.plays)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    albums.truncate(ALBUMS_KEPT);

    Stats {
        totals,
        artists,
        tracks,
        albums,
        days,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn play(uri: &str, name: &str, artist: &str, played_at: &str, duration_ms: u32) -> PlayHistory {
        PlayHistory {
            track: Track {
                uri: uri.into(),
                name: name.into(),
                duration_ms,
                artists: vec![ArtistRef {
                    id: Some(format!("artist-{artist}")),
                    name: artist.into(),
                    uri: None,
                }],
                ..Track::default()
            },
            played_at: Some(played_at.into()),
            context: None,
        }
    }

    #[test]
    fn periods_filter_plays_by_age() {
        let now = at("2026-12-19T12:00:00Z");
        let plays = vec![
            play(
                "spotify:track:a",
                "A",
                "One",
                "2026-12-18T12:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:b",
                "B",
                "Two",
                "2026-12-09T12:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:c",
                "C",
                "Three",
                "2026-11-09T12:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:d",
                "D",
                "Four",
                "2025-12-18T12:00:00Z",
                60_000,
            ),
        ];
        let tz = TimeZone::UTC;
        assert_eq!(
            compute(&plays, Period::Week, now, tz.clone()).totals.plays,
            1
        );
        assert_eq!(
            compute(&plays, Period::Month, now, tz.clone()).totals.plays,
            2
        );
        assert_eq!(
            compute(&plays, Period::Year, now, tz.clone()).totals.plays,
            3
        );
        assert_eq!(compute(&plays, Period::All, now, tz).totals.plays, 4);
    }

    #[test]
    fn plays_without_a_timestamp_only_count_in_all_time() {
        let now = at("2026-12-19T12:00:00Z");
        let mut timeless = play("spotify:track:a", "A", "One", "", 60_000);
        timeless.played_at = None;
        let plays = vec![timeless];
        let tz = TimeZone::UTC;
        assert_eq!(
            compute(&plays, Period::Week, now, tz.clone()).totals.plays,
            0
        );
        let all = compute(&plays, Period::All, now, tz);
        assert_eq!(all.totals.plays, 1);
        assert_eq!(all.totals.artists, 1);
    }

    #[test]
    fn totals_and_top_lists_aggregate_and_rank() {
        let now = at("2026-12-19T12:00:00Z");
        let mut first = play(
            "spotify:track:a",
            "Alpha",
            "One",
            "2026-12-18T12:00:00Z",
            120_000,
        );
        first.track.album = Some(Album {
            id: "album-a".into(),
            name: "First".into(),
            images: vec![Image {
                url: "https://example.test/a.jpg".into(),
                width: None,
                height: None,
            }],
            ..Album::default()
        });
        let second = play(
            "spotify:track:b",
            "Beta",
            "Two",
            "2026-12-17T12:00:00Z",
            60_000,
        );
        let third = play(
            "spotify:track:a",
            "Alpha",
            "One",
            "2026-12-16T12:00:00Z",
            120_000,
        );
        let stats = compute(&[first, second, third], Period::Week, now, TimeZone::UTC);

        assert_eq!(stats.totals.plays, 3);
        assert_eq!(stats.totals.ms, 300_000);
        assert_eq!(stats.totals.tracks, 2);
        assert_eq!(stats.totals.artists, 2);
        assert_eq!(stats.totals.albums, 1, "only one play had an album");
        assert_eq!(stats.artists[0].name, "One");
        assert_eq!(stats.artists[0].plays, 2);
        assert_eq!(stats.artists[1].name, "Two");
        assert_eq!(stats.tracks[0].track.name, "Alpha");
        assert_eq!(stats.tracks[0].plays, 2);
        assert_eq!(stats.albums[0].name, "First");
        assert_eq!(stats.albums[0].plays, 1);
        assert_eq!(stats.albums[0].id, "album-a");
    }

    #[test]
    fn artists_without_a_name_are_not_counted() {
        let now = at("2026-12-19T12:00:00Z");
        let mut unnamed = play(
            "spotify:track:a",
            "Alpha",
            "One",
            "2026-12-18T12:00:00Z",
            60_000,
        );
        unnamed.track.artists[0].name.clear();
        let stats = compute(&[unnamed], Period::Week, now, TimeZone::UTC);
        assert!(stats.artists.is_empty());
        assert_eq!(stats.totals.plays, 1);
        assert_eq!(stats.totals.artists, 0);
    }

    #[test]
    fn the_daily_chart_keeps_seven_local_days_oldest_first() {
        let now = at("2026-12-19T12:00:00Z");
        let plays = vec![
            play(
                "spotify:track:a",
                "A",
                "One",
                "2026-12-19T01:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:b",
                "B",
                "Two",
                "2026-12-19T02:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:c",
                "C",
                "Three",
                "2026-12-16T23:30:00Z",
                60_000,
            ),
            // Older than the chart's window.
            play(
                "spotify:track:d",
                "D",
                "Four",
                "2026-12-01T12:00:00Z",
                60_000,
            ),
        ];
        let stats = compute(&plays, Period::All, now, TimeZone::UTC);
        assert_eq!(stats.days.len(), 7);
        assert_eq!(stats.days[0].date, "2026-12-13");
        assert_eq!(stats.days[6].date, "2026-12-19");
        assert_eq!(stats.days[6].day, 19);
        assert_eq!(stats.days[6].month, 12);
        assert_eq!(stats.days[6].plays, 2);
        assert_eq!(stats.days[3].date, "2026-12-16");
        assert_eq!(stats.days[3].plays, 1);
        assert_eq!(stats.days[0].plays, 0);
        assert_eq!(stats.days.iter().map(|day| day.plays).sum::<u32>(), 3);
    }

    #[test]
    fn top_lists_are_capped() {
        let now = at("2026-12-19T12:00:00Z");
        let plays: Vec<PlayHistory> = (0..20)
            .map(|index| {
                play(
                    &format!("spotify:track:{index}"),
                    &format!("Track {index}"),
                    &format!("Artist {index}"),
                    "2026-12-18T12:00:00Z",
                    60_000,
                )
            })
            .collect();
        let stats = compute(&plays, Period::Week, now, TimeZone::UTC);
        assert_eq!(stats.artists.len(), ARTISTS_KEPT);
        assert_eq!(stats.tracks.len(), TRACKS_KEPT);
    }
}
