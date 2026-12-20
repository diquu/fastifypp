//! Local listening statistics, computed from the play history.
//!
//! Only plays recorded on this computer count. A period filters the totals and
//! top lists; the heatmap always covers the last 365 local days, and streaks
//! come from every dated play on disk. Long histories are streamed from the
//! JSON Lines log instead of being loaded into memory.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::api::models::{Album, ArtistRef, Image, PlayHistory, Track};
use crate::i18n::{Locale, gettext, ngettext};

/// Days shown in the activity heatmap.
pub const HEATMAP_DAYS: usize = 365;

/// How far back the statistics look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    Week,
    Month,
    Quarter,
    Year,
    All,
}

impl Period {
    pub const ALL: [Period; 5] = [
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::Year,
        Self::All,
    ];

    /// The size of the window in seconds before `now`, or `None` for all time.
    fn window(self) -> Option<i64> {
        match self {
            Self::Week => Some(7 * 86_400),
            Self::Month => Some(30 * 86_400),
            Self::Quarter => Some(90 * 86_400),
            Self::Year => Some(365 * 86_400),
            Self::All => None,
        }
    }

    pub fn label(self, locale: Locale) -> Cow<'static, str> {
        match self {
            Self::Week => gettext(locale, "Last 7 days"),
            Self::Month => gettext(locale, "Last 30 days"),
            Self::Quarter => gettext(locale, "Last 90 days"),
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
    /// Monday is 0 through Sunday is 6.
    pub weekday: i8,
    pub plays: u32,
    pub ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Streaks {
    /// Consecutive days with a play ending today or yesterday.
    pub current: u32,
    /// The longest consecutive run of days with a play.
    pub longest: u32,
}

/// The last 7 days and the 7 days before them, for the weekly summary.
/// The current window matches the `Period::Week` totals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeekSummary {
    pub plays: u32,
    pub ms: u64,
    pub previous_plays: u32,
    pub previous_ms: u64,
    /// Name of the artist with the most plays in the last 7 days.
    pub top_artist: Option<String>,
    /// Name of the song with the most plays in the last 7 days.
    pub top_song: Option<String>,
}

/// Short summaries derived from the same local plays the rest of the dashboard
/// uses, so they add no new stored data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Insights {
    /// Days with at least one play in the last 365 local days.
    pub active_days: u32,
    /// Monday is 0 through Sunday is 6; `None` when the year has no plays.
    pub busiest_weekday: Option<i8>,
    /// Plays on the busiest weekday in the last 365 local days.
    pub busiest_weekday_plays: u32,
    /// The top artist's share of all artist credits in the selected period.
    pub top_artist_share: Option<u8>,
    /// Plays per active day in the last 365 local days, rounded to tenths.
    pub plays_per_active_day_tenths: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub totals: Totals,
    pub artists: Vec<ArtistTotal>,
    pub tracks: Vec<TrackTotal>,
    pub albums: Vec<AlbumTotal>,
    /// Seven days ending today, oldest first.
    pub days: Vec<DayTotal>,
    /// 365 days ending today, oldest first, for the heatmap.
    pub heatmap: Vec<DayTotal>,
    pub streaks: Streaks,
    pub insights: Insights,
    /// Last 7 days compared with the 7 days before, independent of the
    /// selected period.
    pub week: WeekSummary,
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

fn day_range(today: Date, count: usize) -> Vec<DayTotal> {
    (0..count)
        .rev()
        .map(|days_ago| {
            let date = today
                .checked_sub(jiff::Span::new().days(days_ago as i64))
                .unwrap_or(today);
            DayTotal {
                date: date.to_string(),
                day: date.day(),
                month: date.month(),
                weekday: date.weekday().to_monday_zero_offset(),
                plays: 0,
                ms: 0,
            }
        })
        .collect()
}

struct Accumulator {
    cutoff: Option<i64>,
    tz: TimeZone,
    totals: Totals,
    seen_artists: HashSet<String>,
    seen_tracks: HashSet<String>,
    seen_albums: HashSet<String>,
    artists: HashMap<String, ArtistTotal>,
    tracks: HashMap<String, TrackTotal>,
    albums: HashMap<String, AlbumTotal>,
    week_start: i64,
    previous_start: i64,
    week_plays: u32,
    week_ms: u64,
    previous_plays: u32,
    previous_ms: u64,
    week_artists: HashMap<String, (String, u32)>,
    week_tracks: HashMap<String, (String, u32)>,
    days: Vec<DayTotal>,
    day_index: HashMap<Date, usize>,
    heatmap: Vec<DayTotal>,
    heatmap_index: HashMap<Date, usize>,
    played_dates: BTreeSet<Date>,
    today: Date,
}

impl Accumulator {
    fn new(period: Period, now: Timestamp, tz: TimeZone) -> Self {
        let cutoff = period
            .window()
            .map(|window| now.as_second().saturating_sub(window));
        let week = 7 * 86_400;
        let week_start = now.as_second().saturating_sub(week);
        let previous_start = week_start.saturating_sub(week);
        let today = now.to_zoned(tz.clone()).date();
        let days = day_range(today, 7);
        let heatmap = day_range(today, HEATMAP_DAYS);
        let parse = |day: &DayTotal| day.date.parse::<Date>().expect("a formatted date");
        let day_index = days
            .iter()
            .enumerate()
            .map(|(index, day)| (parse(day), index))
            .collect();
        let heatmap_index = heatmap
            .iter()
            .enumerate()
            .map(|(index, day)| (parse(day), index))
            .collect();
        Self {
            cutoff,
            tz,
            totals: Totals::default(),
            seen_artists: HashSet::new(),
            seen_tracks: HashSet::new(),
            seen_albums: HashSet::new(),
            artists: HashMap::new(),
            tracks: HashMap::new(),
            albums: HashMap::new(),
            week_start,
            previous_start,
            week_plays: 0,
            week_ms: 0,
            previous_plays: 0,
            previous_ms: 0,
            week_artists: HashMap::new(),
            week_tracks: HashMap::new(),
            days,
            day_index,
            heatmap,
            heatmap_index,
            played_dates: BTreeSet::new(),
            today,
        }
    }

    fn add(&mut self, play: &PlayHistory) {
        let time = play_time(play);
        let local_date = time.map(|time| time.to_zoned(self.tz.clone()).date());
        if let Some(date) = local_date {
            self.played_dates.insert(date);
            let ms = u64::from(play.track.duration_ms);
            if let Some(&index) = self.heatmap_index.get(&date) {
                self.heatmap[index].plays += 1;
                self.heatmap[index].ms += ms;
            }
            if let Some(&index) = self.day_index.get(&date) {
                self.days[index].plays += 1;
                self.days[index].ms += ms;
            }
        }
        let track = &play.track;
        let ms = u64::from(track.duration_ms);
        match time.map(|time| time.as_second()) {
            Some(at) if at >= self.week_start => {
                self.week_plays += 1;
                self.week_ms += ms;
                if !track.name.is_empty() {
                    let entry = self
                        .week_tracks
                        .entry(track_key(track))
                        .or_insert_with(|| (track.name.clone(), 0));
                    entry.1 += 1;
                }
                for artist in &track.artists {
                    if artist.name.is_empty() {
                        continue;
                    }
                    let entry = self
                        .week_artists
                        .entry(artist_key(artist))
                        .or_insert_with(|| (artist.name.clone(), 0));
                    entry.1 += 1;
                }
            }
            Some(at) if at >= self.previous_start => {
                self.previous_plays += 1;
                self.previous_ms += ms;
            }
            _ => {}
        }
        let in_period = match self.cutoff {
            None => true,
            Some(cutoff) => time.is_some_and(|time| time.as_second() >= cutoff),
        };
        if !in_period {
            return;
        }
        self.totals.plays += 1;
        self.totals.ms += ms;
        self.seen_tracks.insert(track_key(track));
        if !track.name.is_empty() {
            self.tracks
                .entry(track_key(track))
                .and_modify(|total| total.plays += 1)
                .or_insert_with(|| TrackTotal {
                    track: track.clone(),
                    plays: 1,
                });
        }
        if let Some(album) = track.album.as_ref().filter(|album| !album.name.is_empty()) {
            let key = album_key(album);
            self.seen_albums.insert(key.clone());
            let artist = track.artist_names();
            self.albums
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
            self.seen_artists.insert(key.clone());
            self.artists
                .entry(key)
                .and_modify(|total| total.plays += 1)
                .or_insert_with(|| ArtistTotal {
                    id: artist.id.clone().filter(|id| !id.is_empty()),
                    name: artist.name.clone(),
                    plays: 1,
                });
        }
    }

    fn finish(self) -> Stats {
        let mut totals = self.totals;
        totals.artists = self.seen_artists.len();
        totals.tracks = self.seen_tracks.len();
        totals.albums = self.seen_albums.len();

        let mut artists: Vec<ArtistTotal> = self.artists.into_values().collect();
        artists.sort_by(|a, b| {
            b.plays
                .cmp(&a.plays)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let artist_credits: u64 = artists.iter().map(|artist| u64::from(artist.plays)).sum();
        let top_artist_share = artists.first().and_then(|top| {
            (artist_credits > 0)
                .then(|| ((u64::from(top.plays) * 100 + artist_credits / 2) / artist_credits) as u8)
        });
        artists.truncate(ARTISTS_KEPT);

        let mut tracks: Vec<TrackTotal> = self.tracks.into_values().collect();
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

        let mut albums: Vec<AlbumTotal> = self.albums.into_values().collect();
        albums.sort_by(|a, b| {
            b.plays
                .cmp(&a.plays)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        albums.truncate(ALBUMS_KEPT);

        let active_days = self.heatmap.iter().filter(|day| day.plays > 0).count() as u32;
        let year_plays = self.heatmap.iter().map(|day| day.plays).sum::<u32>();
        let mut weekday_plays = [0_u32; 7];
        for day in &self.heatmap {
            if (0..7).contains(&day.weekday) {
                weekday_plays[day.weekday as usize] += day.plays;
            }
        }
        let (busiest_weekday, busiest_weekday_plays) = weekday_plays
            .iter()
            .enumerate()
            .max_by_key(|(_, plays)| **plays)
            .filter(|(_, plays)| **plays > 0)
            .map(|(weekday, plays)| (Some(weekday as i8), *plays))
            .unwrap_or((None, 0));
        let plays_per_active_day_tenths = (year_plays * 10 + active_days / 2)
            .checked_div(active_days)
            .unwrap_or(0);
        let week = WeekSummary {
            plays: self.week_plays,
            ms: self.week_ms,
            previous_plays: self.previous_plays,
            previous_ms: self.previous_ms,
            top_artist: top_weekly(self.week_artists),
            top_song: top_weekly(self.week_tracks),
        };
        Stats {
            totals,
            artists,
            tracks,
            albums,
            days: self.days,
            heatmap: self.heatmap,
            streaks: streaks(&self.played_dates, self.today),
            insights: Insights {
                active_days,
                busiest_weekday,
                busiest_weekday_plays,
                top_artist_share,
                plays_per_active_day_tenths,
            },
            week,
        }
    }
}

/// The most played name in a weekly map, breaking ties alphabetically.
fn top_weekly(entries: HashMap<String, (String, u32)>) -> Option<String> {
    let mut entries: Vec<(String, u32)> = entries.into_values().collect();
    entries.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    entries.into_iter().next().map(|(name, _)| name)
}

fn streaks(dates: &BTreeSet<Date>, today: Date) -> Streaks {
    let mut longest = 0_u32;
    let mut run = 0_u32;
    let mut previous: Option<Date> = None;
    for &date in dates {
        let consecutive = previous.is_some_and(|previous| {
            previous
                .checked_add(jiff::Span::new().days(1))
                .is_ok_and(|next| next == date)
        });
        run = if consecutive { run + 1 } else { 1 };
        longest = longest.max(run);
        previous = Some(date);
    }
    let mut current = 0_u32;
    let mut cursor = if dates.contains(&today) {
        Some(today)
    } else {
        today.yesterday().ok().filter(|date| dates.contains(date))
    };
    while let Some(date) = cursor {
        if !dates.contains(&date) {
            break;
        }
        current += 1;
        cursor = date.yesterday().ok();
    }
    Streaks { current, longest }
}

/// Computes the selected period's totals and top lists, plus the heatmap and
/// streaks, from plays already in memory.
pub fn compute(plays: &[PlayHistory], period: Period, now: Timestamp, tz: TimeZone) -> Stats {
    let mut accumulator = Accumulator::new(period, now, tz);
    for play in plays {
        accumulator.add(play);
    }
    accumulator.finish()
}

/// Computes the same statistics by streaming the play history log from disk,
/// so the whole history takes part without being held in memory.
pub fn compute_path(path: &Path, period: Period, now: Timestamp, tz: TimeZone) -> Stats {
    let mut accumulator = Accumulator::new(period, now, tz);
    crate::history::for_each_play(path, |play| accumulator.add(play));
    accumulator.finish()
}

/// `{count} plays` with the locale's plural form.
pub fn plural_plays(locale: Locale, count: u32) -> String {
    ngettext(
        locale,
        // Translators: Keep {count} exactly as written. It becomes a number of plays.
        "{count} play",
        "{count} plays",
        count,
    )
    .replace("{count}", &crate::util::format_count(u64::from(count)))
}

/// `{count} days` with the locale's plural form.
pub fn streak_days(locale: Locale, count: u32) -> String {
    ngettext(
        locale,
        // Translators: Keep {count} exactly as written. It becomes a number of days.
        "{count} day",
        "{count} days",
        count,
    )
    .replace("{count}", &crate::util::format_count(u64::from(count)))
}

/// `2 hr 13 min` or `45 min` from a listening total.
pub fn listening_time(locale: Locale, ms: u64) -> String {
    let minutes = (ms / 60_000).max(u64::from(ms > 0));
    let hours = minutes / 60;
    let minutes = minutes % 60;
    if hours > 0 {
        gettext(locale, "{hours} hr {minutes} min")
            .replace("{hours}", &hours.to_string())
            .replace("{minutes}", &minutes.to_string())
    } else {
        gettext(locale, "{minutes} min").replace("{minutes}", &minutes.to_string())
    }
}

/// Weekday name, with Monday as 0 through Sunday as 6.
pub fn weekday_name(locale: Locale, weekday: i8) -> String {
    match weekday {
        0 => gettext(locale, "Monday"),
        1 => gettext(locale, "Tuesday"),
        2 => gettext(locale, "Wednesday"),
        3 => gettext(locale, "Thursday"),
        4 => gettext(locale, "Friday"),
        5 => gettext(locale, "Saturday"),
        6 => gettext(locale, "Sunday"),
        _ => gettext(locale, "None yet"),
    }
    .into_owned()
}

/// How the last 7 days' plays compare with the 7 days before.
pub fn plays_comparison(locale: Locale, current: u32, previous: u32) -> String {
    match current.cmp(&previous) {
        Ordering::Equal => gettext(locale, "Same as the previous week").into_owned(),
        Ordering::Greater => {
            let count = current - previous;
            ngettext(
                locale,
                // Translators: {count} becomes a number of plays, compared with the previous week.
                "{count} more play than the previous week",
                "{count} more plays than the previous week",
                count,
            )
            .replace("{count}", &crate::util::format_count(u64::from(count)))
        }
        Ordering::Less => {
            let count = previous - current;
            ngettext(
                locale,
                // Translators: {count} becomes a number of plays, compared with the previous week.
                "{count} fewer play than the previous week",
                "{count} fewer plays than the previous week",
                count,
            )
            .replace("{count}", &crate::util::format_count(u64::from(count)))
        }
    }
}

/// How the last 7 days' listening time compares with the 7 days before.
pub fn time_comparison(locale: Locale, current_ms: u64, previous_ms: u64) -> String {
    match current_ms.cmp(&previous_ms) {
        Ordering::Equal => gettext(locale, "Same as the previous week").into_owned(),
        // Translators: {amount} is a listening duration such as 8 min.
        Ordering::Greater => gettext(locale, "{amount} more than the previous week").replace(
            "{amount}",
            &listening_time(locale, current_ms - previous_ms),
        ),
        // Translators: {amount} is a listening duration such as 8 min.
        Ordering::Less => gettext(locale, "{amount} less than the previous week").replace(
            "{amount}",
            &listening_time(locale, previous_ms - current_ms),
        ),
    }
}

/// A Markdown summary of the Statistics page for the chosen period, including
/// the weekly comparison and top lists. `generated` is an ISO date.
pub fn report(stats: &Stats, period: Period, locale: Locale, generated: &str) -> String {
    let mut out = String::new();
    out.push_str("# ");
    out.push_str(&gettext(locale, "Listening report"));
    out.push_str("\n\n");
    // Translators: {date} is a date and {period} is a period such as Last 7 days.
    let subtitle = gettext(locale, "Generated {date} · {period}")
        .replace("{date}", &crate::util::format_date(locale, generated))
        .replace("{period}", &period.label(locale));
    out.push_str(&subtitle);
    out.push_str("\n\n");

    out.push_str("## ");
    out.push_str(&gettext(locale, "Summary"));
    out.push_str("\n\n");
    report_item(
        &mut out,
        &gettext(locale, "Listening time"),
        &listening_time(locale, stats.totals.ms),
        None,
    );
    report_item(
        &mut out,
        &gettext(locale, "Plays"),
        &crate::util::format_count(u64::from(stats.totals.plays)),
        None,
    );
    report_item(
        &mut out,
        &gettext(locale, "Artists"),
        &crate::util::format_count(stats.totals.artists as u64),
        None,
    );
    report_item(
        &mut out,
        &gettext(locale, "Songs"),
        &crate::util::format_count(stats.totals.tracks as u64),
        None,
    );
    report_item(
        &mut out,
        &gettext(locale, "Current streak"),
        &streak_days(locale, stats.streaks.current),
        None,
    );
    report_item(
        &mut out,
        &gettext(locale, "Longest streak"),
        &streak_days(locale, stats.streaks.longest),
        None,
    );
    out.push('\n');

    out.push_str("## ");
    out.push_str(&gettext(locale, "This week"));
    out.push_str("\n\n");
    let week = &stats.week;
    let plays_note = plays_comparison(locale, week.plays, week.previous_plays);
    report_item(
        &mut out,
        &gettext(locale, "Plays"),
        &crate::util::format_count(u64::from(week.plays)),
        Some(&plays_note),
    );
    let time_note = time_comparison(locale, week.ms, week.previous_ms);
    report_item(
        &mut out,
        &gettext(locale, "Listening time"),
        &listening_time(locale, week.ms),
        Some(&time_note),
    );
    let none = gettext(locale, "None yet").into_owned();
    let week_artist = week
        .top_artist
        .as_deref()
        .map(|name| one_line(name).into_owned())
        .unwrap_or_else(|| none.clone());
    report_item(&mut out, &gettext(locale, "Top artist"), &week_artist, None);
    let week_song = week
        .top_song
        .as_deref()
        .map(|name| one_line(name).into_owned())
        .unwrap_or_else(|| none.clone());
    report_item(&mut out, &gettext(locale, "Top song"), &week_song, None);
    out.push('\n');

    out.push_str("## ");
    out.push_str(&gettext(locale, "Insights"));
    out.push_str("\n\n");
    let active_days = gettext(locale, "{count} of 365")
        .replace("{count}", &stats.insights.active_days.to_string());
    report_item(
        &mut out,
        &gettext(locale, "Active days"),
        &active_days,
        None,
    );
    let busiest = stats
        .insights
        .busiest_weekday
        .map(|weekday| weekday_name(locale, weekday))
        .unwrap_or_else(|| none.clone());
    report_item(
        &mut out,
        &gettext(locale, "Busiest weekday"),
        &busiest,
        None,
    );
    let top_artist = match (stats.artists.first(), stats.insights.top_artist_share) {
        (Some(artist), Some(share)) => gettext(locale, "{name} ({percent}%)")
            .replace("{name}", &one_line(&artist.name))
            .replace("{percent}", &share.to_string()),
        _ => none.clone(),
    };
    report_item(&mut out, &gettext(locale, "Top artist"), &top_artist, None);
    let tenths = stats.insights.plays_per_active_day_tenths;
    let average = format!("{}.{}", tenths / 10, tenths % 10);
    report_item(
        &mut out,
        &gettext(locale, "Plays per active day"),
        &average,
        None,
    );
    out.push('\n');

    let artists: Vec<String> = stats
        .artists
        .iter()
        .map(|artist| {
            format!(
                "{}: {}",
                one_line(&artist.name),
                plural_plays(locale, artist.plays)
            )
        })
        .collect();
    report_list(
        &mut out,
        &gettext(locale, "Your top artists"),
        &artists,
        &none,
    );
    let albums: Vec<String> = stats
        .albums
        .iter()
        .map(|album| {
            format!(
                "{} ({}): {}",
                one_line(&album.name),
                one_line(&album.artist),
                plural_plays(locale, album.plays)
            )
        })
        .collect();
    report_list(
        &mut out,
        &gettext(locale, "Your top albums"),
        &albums,
        &none,
    );
    let songs: Vec<String> = stats
        .tracks
        .iter()
        .map(|total| {
            format!(
                "{}: {}",
                one_line(&total.track.name),
                plural_plays(locale, total.plays)
            )
        })
        .collect();
    report_list(&mut out, &gettext(locale, "Your top songs"), &songs, &none);
    out
}

fn one_line(text: &str) -> Cow<'_, str> {
    if text.contains(['\n', '\r']) {
        Cow::Owned(text.replace(['\n', '\r'], " "))
    } else {
        Cow::Borrowed(text)
    }
}

fn report_item(out: &mut String, label: &str, value: &str, note: Option<&str>) {
    out.push_str("- ");
    out.push_str(label);
    out.push_str(": ");
    out.push_str(value);
    if let Some(note) = note {
        out.push_str(" (");
        out.push_str(note);
        out.push(')');
    }
    out.push('\n');
}

fn report_list(out: &mut String, title: &str, items: &[String], none: &str) {
    out.push_str("## ");
    out.push_str(title);
    out.push_str("\n\n");
    if items.is_empty() {
        out.push_str("- ");
        out.push_str(none);
        out.push_str("\n\n");
        return;
    }
    for item in items {
        out.push_str("- ");
        out.push_str(item);
        out.push('\n');
    }
    out.push('\n');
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
            play(
                "spotify:track:e",
                "E",
                "Five",
                "2026-06-02T12:00:00Z",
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
            compute(&plays, Period::Quarter, now, tz.clone())
                .totals
                .plays,
            3
        );
        assert_eq!(
            compute(&plays, Period::Year, now, tz.clone()).totals.plays,
            4
        );
        assert_eq!(compute(&plays, Period::All, now, tz).totals.plays, 5);
    }

    #[test]
    fn quarter_period_is_last_ninety_days_and_the_chips_keep_their_order() {
        assert_eq!(
            Period::ALL.map(|period| period.window()),
            [
                Some(7 * 86_400),
                Some(30 * 86_400),
                Some(90 * 86_400),
                Some(365 * 86_400),
                None
            ]
        );
        assert_eq!(Period::Quarter.label(Locale::English), "Last 90 days");
    }

    #[test]
    fn insights_summarize_active_days_busiest_weekday_and_top_artist() {
        let now = at("2026-12-19T12:00:00Z");
        let plays = [
            play(
                "spotify:track:a",
                "A",
                "One",
                "2026-12-19T08:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:b",
                "B",
                "One",
                "2026-12-19T09:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:c",
                "C",
                "One",
                "2026-11-20T09:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:d",
                "D",
                "Two",
                "2026-11-17T09:00:00Z",
                60_000,
            ),
        ];
        let stats = compute(&plays, Period::Quarter, now, TimeZone::UTC);
        assert_eq!(stats.insights.active_days, 3);
        assert_eq!(stats.insights.busiest_weekday, Some(5), "Saturday");
        assert_eq!(stats.insights.busiest_weekday_plays, 2);
        assert_eq!(stats.insights.top_artist_share, Some(75));
        assert_eq!(stats.insights.plays_per_active_day_tenths, 13);
        // The window filters top lists, not the year-long insights.
        let all = compute(&plays, Period::Week, now, TimeZone::UTC);
        assert_eq!(all.totals.plays, 2);
        assert_eq!(all.insights.active_days, 3);
        let empty = compute(&[], Period::Quarter, now, TimeZone::UTC);
        assert_eq!(empty.insights, Insights::default());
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

    #[test]
    fn heatmap_covers_365_local_days_and_keeps_period_independent() {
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
                "2026-12-18T23:00:00Z",
                60_000,
            ),
            // Outside the heatmap but inside all-time stats.
            play(
                "spotify:track:d",
                "D",
                "Four",
                "2025-01-01T12:00:00Z",
                60_000,
            ),
        ];
        let stats = compute(&plays, Period::Week, now, TimeZone::UTC);
        assert_eq!(stats.heatmap.len(), HEATMAP_DAYS);
        assert_eq!(stats.heatmap.last().unwrap().date, "2026-12-19");
        assert_eq!(stats.heatmap.last().unwrap().plays, 2);
        assert_eq!(stats.heatmap[HEATMAP_DAYS - 2].date, "2026-12-18");
        assert_eq!(stats.heatmap[HEATMAP_DAYS - 2].plays, 1);
        assert_eq!(stats.days[6].plays, 2);
        assert_eq!(stats.heatmap[0].date, "2025-12-20");
        let first = &stats.heatmap[0];
        assert_eq!(first.weekday, 5, "2025-12-20 is a Saturday, Monday is 0");
    }

    #[test]
    fn streaks_count_consecutive_days_and_allow_today_to_be_quiet() {
        let now = at("2026-12-19T12:00:00Z");
        let make = |dates: &[&str]| -> Vec<PlayHistory> {
            dates
                .iter()
                .map(|date| {
                    play(
                        "spotify:track:a",
                        "A",
                        "One",
                        &format!("{date}T12:00:00Z"),
                        60_000,
                    )
                })
                .collect()
        };
        let tz = TimeZone::UTC;
        let played_today = make(&["2026-12-19", "2026-12-18", "2026-12-17", "2026-12-10"]);
        let stats = compute(&played_today, Period::All, now, tz.clone());
        assert_eq!(stats.streaks.current, 3);
        assert_eq!(stats.streaks.longest, 3);

        let yesterday = make(&["2026-12-18", "2026-12-17", "2026-12-16", "2026-12-15"]);
        let stats = compute(&yesterday, Period::All, now, tz.clone());
        assert_eq!(stats.streaks.current, 4);
        assert_eq!(stats.streaks.longest, 4);

        let stale = make(&["2026-12-10", "2026-12-11", "2026-12-12", "2026-12-14"]);
        let stats = compute(&stale, Period::All, now, tz.clone());
        assert_eq!(stats.streaks.current, 0);
        assert_eq!(stats.streaks.longest, 3);

        let same_day = make(&["2026-12-19", "2026-12-19", "2026-12-19"]);
        assert_eq!(
            compute(&same_day, Period::All, now, tz).streaks,
            Streaks {
                current: 1,
                longest: 1
            }
        );
    }

    #[test]
    fn stats_stream_from_the_history_log() {
        let dir =
            std::env::temp_dir().join(format!("fastifypp-stats-{:016x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.jsonl");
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
                "2026-12-18T02:00:00Z",
                90_000,
            ),
            play(
                "spotify:track:a",
                "A",
                "One",
                "2026-12-17T03:00:00Z",
                60_000,
            ),
        ];
        let mut bytes = Vec::new();
        for play in &plays {
            bytes.extend_from_slice(serde_json::to_string(play).unwrap().as_bytes());
            bytes.push(b'\n');
        }
        std::fs::write(&path, bytes).unwrap();
        let now = at("2026-12-19T12:00:00Z");
        let streamed = compute_path(&path, Period::Week, now, TimeZone::UTC);
        let in_memory = compute(&plays, Period::Week, now, TimeZone::UTC);
        assert_eq!(streamed, in_memory);
        assert_eq!(streamed.totals.plays, 3);
        assert_eq!(streamed.streaks.current, 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn weekly_sample_plays() -> Vec<PlayHistory> {
        let mut plays = vec![
            play(
                "spotify:track:a",
                "Alpha",
                "One",
                "2026-12-19T10:00:00Z",
                240_000,
            ),
            play(
                "spotify:track:a",
                "Alpha",
                "One",
                "2026-12-14T10:00:00Z",
                240_000,
            ),
            play(
                "spotify:track:b",
                "Beta",
                "Two",
                "2026-12-13T10:00:00Z",
                180_000,
            ),
            play(
                "spotify:track:c",
                "Gamma",
                "Three",
                "2026-12-10T10:00:00Z",
                120_000,
            ),
            play(
                "spotify:track:d",
                "Delta",
                "Three",
                "2026-12-06T10:00:00Z",
                60_000,
            ),
            // One hour before the previous week's window opens.
            play(
                "spotify:track:e",
                "Epsilon",
                "Four",
                "2026-12-05T11:00:00Z",
                60_000,
            ),
            play(
                "spotify:track:f",
                "Zeta",
                "Five",
                "2026-11-01T10:00:00Z",
                60_000,
            ),
        ];
        let mut timeless = play("spotify:track:g", "Eta", "Six", "", 60_000);
        timeless.played_at = None;
        plays.push(timeless);
        plays
    }

    #[test]
    fn weekly_summary_compares_the_last_seven_days_with_the_week_before() {
        let now = at("2026-12-19T12:00:00Z");
        let plays = weekly_sample_plays();
        let stats = compute(&plays, Period::All, now, TimeZone::UTC.clone());
        assert_eq!(stats.totals.plays, 8);
        let week = WeekSummary {
            plays: 3,
            ms: 660_000,
            previous_plays: 2,
            previous_ms: 180_000,
            top_artist: Some("One".into()),
            top_song: Some("Alpha".into()),
        };
        assert_eq!(stats.week, week);
        // The selected period filters totals but not the weekly comparison.
        let week_period = compute(&plays, Period::Week, now, TimeZone::UTC);
        assert_eq!(week_period.totals.plays, 3);
        assert_eq!(week_period.week, week);
        let empty = compute(&[], Period::Month, now, TimeZone::UTC);
        assert_eq!(empty.week, WeekSummary::default());
    }

    #[test]
    fn weekly_top_names_break_ties_alphabetically() {
        let entries = HashMap::from([
            ("a".to_string(), ("Zed".to_string(), 2)),
            ("b".to_string(), ("alpha".to_string(), 2)),
            ("c".to_string(), ("Beta".to_string(), 1)),
        ]);
        assert_eq!(top_weekly(entries), Some("alpha".to_string()));
        assert_eq!(top_weekly(HashMap::new()), None);
    }

    #[test]
    fn weekly_comparison_text_names_the_change() {
        assert_eq!(
            plays_comparison(Locale::English, 5, 3),
            "2 more plays than the previous week"
        );
        assert_eq!(
            plays_comparison(Locale::English, 4, 3),
            "1 more play than the previous week"
        );
        assert_eq!(
            plays_comparison(Locale::English, 3, 5),
            "2 fewer plays than the previous week"
        );
        assert_eq!(
            plays_comparison(Locale::English, 3, 4),
            "1 fewer play than the previous week"
        );
        assert_eq!(
            plays_comparison(Locale::English, 3, 3),
            "Same as the previous week"
        );
        assert_eq!(
            time_comparison(Locale::English, 0, 0),
            "Same as the previous week"
        );
        assert_eq!(
            time_comparison(Locale::English, 240_000, 120_000),
            "2 min more than the previous week"
        );
        assert_eq!(
            time_comparison(Locale::English, 120_000, 7_260_000),
            "1 hr 59 min less than the previous week"
        );
        assert_eq!(
            time_comparison(Locale::English, 120_000, 30_000),
            "1 min more than the previous week"
        );
        assert_eq!(listening_time(Locale::English, 0), "0 min");
        assert_eq!(listening_time(Locale::English, 30_000), "1 min");
    }

    #[test]
    fn listening_report_is_markdown_with_summary_week_and_top_lists() {
        let now = at("2026-12-19T12:00:00Z");
        let plays = weekly_sample_plays();
        let stats = compute(&plays, Period::Week, now, TimeZone::UTC);
        let text = report(&stats, Period::Week, Locale::English, "2026-12-19");
        let expected = "\
# Listening report

Generated Dec 19, 2026 · Last 7 days

## Summary

- Listening time: 11 min
- Plays: 3
- Artists: 2
- Songs: 2
- Current streak: 1 day
- Longest streak: 2 days

## This week

- Plays: 3 (1 more play than the previous week)
- Listening time: 11 min (8 min more than the previous week)
- Top artist: One
- Top song: Alpha

## Insights

- Active days: 7 of 365
- Busiest weekday: Sunday
- Top artist: One (67%)
- Plays per active day: 1.0

## Your top artists

- One: 2 plays
- Two: 1 play

## Your top albums

- None yet

## Your top songs

- Alpha: 2 plays
- Beta: 1 play

";
        assert_eq!(text, expected);
    }

    #[test]
    fn listening_report_keeps_names_on_one_line_and_handles_empty_stats() {
        let now = at("2026-12-19T12:00:00Z");
        let noisy = play(
            "spotify:track:n",
            "Line\nBreak",
            "Art\nIst",
            "2026-12-19T10:00:00Z",
            60_000,
        );
        let stats = compute(&[noisy], Period::Week, now, TimeZone::UTC);
        let text = report(&stats, Period::Week, Locale::English, "2026-12-19");
        assert!(text.contains("- Line Break: 1 play"), "{text}");
        assert!(text.contains("- Art Ist: 1 play"), "{text}");
        assert!(text.contains("- Top artist: Art Ist"), "{text}");
        assert!(!text.contains("Line\nBreak"), "{text}");
        assert!(!text.contains("Art\nIst"), "{text}");

        let empty = report(
            &Stats::default(),
            Period::All,
            Locale::English,
            "2026-12-19",
        );
        assert!(empty.contains("- Plays: 0"), "{empty}");
        assert!(empty.contains("- Top artist: None yet"), "{empty}");
        assert!(empty.contains("## Your top songs\n\n- None yet"), "{empty}");
    }
}
