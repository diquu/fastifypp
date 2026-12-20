//! Lyrics for the playing track, from Spotify, a local file or LRCLIB.
//!
//! [LRCLIB](https://lrclib.net) provides plain and LRC-synced lyrics without an
//! account or key. fastify++ tries Spotify's transcription first when the
//! playback session is signed in, then LRCLIB.
//!
//! Matching starts with an exact lookup, then ranks search results. Track
//! length is the strongest signal for distinguishing versions with the same
//! title.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

const API: &str = "https://lrclib.net/api";
/// Lyrics do not change; a cached answer is good for this long.
const CACHE_LIFETIME: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A cached "Spotify has none" is good for this long: it may be wrong, and
/// costs a look at LRCLIB every time.
const NONE_LIFETIME: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// A candidate this far from the playing track's length is another
/// recording, however well the names match.
const MAX_DRIFT_SECS: f64 = 30.0;
/// LRCLIB answers about one request a second and says how long to wait.
/// A search right after a missed exact lookup often lands in that second.
const RATE_LIMIT_RETRIES: u32 = 3;
const SERVICE_RETRIES: u32 = 1;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(20);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// Any longer and the song may have moved on; the error shows instead,
/// and a click on it asks again.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(5);

/// Track metadata used for lyrics lookup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub duration_ms: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// When the line starts; `None` in lyrics that carry no timing.
    pub at_ms: Option<u32>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    /// Every line has a time, so the panel can follow the song.
    pub synced: bool,
    /// The database knows there are no words.
    pub instrumental: bool,
}

impl Lyrics {
    /// The line being sung at `position_ms`, or `None` before the first one
    /// starts and for lyrics without timing.
    pub fn active_line(&self, position_ms: u32) -> Option<usize> {
        if !self.synced {
            return None;
        }
        let started = self
            .lines
            .partition_point(|line| line.at_ms.is_some_and(|at| at <= position_ms));
        started.checked_sub(1)
    }

    /// Whether the line at `index` is a timed line without words, such as
    /// an instrumental break (shown as a single note when gaps are shown).
    pub fn is_instrumental_gap(&self, index: usize) -> bool {
        self.synced
            && self
                .lines
                .get(index)
                .is_some_and(|line| line.text.is_empty())
    }

    /// Where the view anchors when `target` is hidden by the hide-gaps
    /// setting: the nearest shown line above it, or the next shown line when
    /// no shown line sits above. Shown targets pass through unchanged.
    pub fn visible_target(&self, target: Option<usize>, hide_gaps: bool) -> Option<usize> {
        let target = target?;
        if !hide_gaps || !self.is_instrumental_gap(target) {
            return Some(target);
        }
        (0..target)
            .rev()
            .find(|index| !self.is_instrumental_gap(*index))
            .or_else(|| {
                (target + 1..self.lines.len()).find(|index| !self.is_instrumental_gap(*index))
            })
    }

    /// Which drawn line the scroll view measures its bottom room from: the
    /// active line when it is drawn, or the visible target standing in for a
    /// hidden instrumental gap. A song before its first line has none.
    pub fn anchor_line(
        &self,
        active: Option<usize>,
        target: Option<usize>,
        hide_gaps: bool,
    ) -> Option<usize> {
        match active {
            Some(index) if hide_gaps && self.is_instrumental_gap(index) => target,
            other => other,
        }
    }
}

/// Where the words on screen came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Lrclib,
    Spotify,
    LocalFile,
}

impl Source {
    fn is_lrclib(&self) -> bool {
        *self == Self::Lrclib
    }
}

/// One set of words for a track that can be chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub lyrics: Lyrics,
    /// Length the source lists for this recording, in seconds; 0 when unknown.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub duration_secs: u32,
    /// Album the source files this version under, when it names one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub album: String,
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

fn is_zero_usize(value: &usize) -> bool {
    *value == 0
}

/// Every version found for a track, and the one chosen last.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub versions: Vec<Version>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub selected: usize,
    /// Kept out of the cache file when it is LRCLIB, the only source cached
    /// here; Spotify and local files are cached elsewhere or read directly.
    #[serde(default, skip_serializing_if = "Source::is_lrclib")]
    pub source: Source,
}

impl Answer {
    /// The one version of a local file or Spotify transcription.
    pub fn single(lyrics: Lyrics, source: Source) -> Self {
        Self {
            versions: vec![Version {
                lyrics,
                ..Version::default()
            }],
            selected: 0,
            source,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }

    /// The chosen version, clamped to the versions present.
    pub fn selected_version(&self) -> Option<&Version> {
        if self.versions.is_empty() {
            return None;
        }
        self.versions
            .get(self.selected.min(self.versions.len() - 1))
    }

    /// The words of the chosen version.
    pub fn selected_lyrics(&self) -> Option<Lyrics> {
        self.selected_version()
            .map(|version| version.lyrics.clone())
    }

    fn normalize(&mut self) {
        if self.versions.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.versions.len() - 1);
        }
    }
}

/// The playback position used to look up timed lyrics when their offset is
/// `offset_ms`. Positive offsets delay the lines; negative offsets advance them.
pub fn shifted_position(position_ms: u32, offset_ms: i32) -> u32 {
    (i64::from(position_ms) - i64::from(offset_ms)).clamp(0, i64::from(u32::MAX)) as u32
}

/// Where clicking a line timed at `at_ms` seeks to, accounting for `offset_ms`.
pub fn seek_position(at_ms: u32, offset_ms: i32) -> u32 {
    (i64::from(at_ms) + i64::from(offset_ms)).clamp(0, i64::from(u32::MAX)) as u32
}

/// Parses Spotify's `color-lyrics` response.
pub fn from_spotify(json: &serde_json::Value) -> Option<Lyrics> {
    let lyrics = json.get("lyrics")?;
    let synced = lyrics.get("syncType").and_then(|value| value.as_str()) == Some("LINE_SYNCED");
    let lines: Vec<Line> = lyrics
        .get("lines")?
        .as_array()?
        .iter()
        .filter_map(|line| {
            let text = line.get("words")?.as_str()?.trim();
            if text.is_empty() || text == "\u{266a}" {
                return None;
            }
            let at_ms = line
                .get("startTimeMs")
                .and_then(|value| {
                    value
                        .as_str()
                        .and_then(|text| text.parse().ok())
                        .or_else(|| value.as_u64().and_then(|n| u32::try_from(n).ok()))
                })
                .filter(|_| synced);
            Some(Line {
                at_ms,
                text: text.to_string(),
            })
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    let synced = synced && lines.iter().all(|line| line.at_ms.is_some());
    Some(Lyrics {
        lines,
        synced,
        instrumental: false,
    })
}

/// The cached answer at `path`, while it is fresh.
pub fn cached(path: &Path) -> Option<Option<Lyrics>> {
    let answer = read_cache(&path.to_path_buf())?;
    if answer.is_none() && older_than(path, NONE_LIFETIME) {
        return None;
    }
    Some(answer)
}

/// Whether the file at `path` was written over `age` ago.
fn older_than(path: &Path, age: Duration) -> bool {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_none_or(|elapsed| elapsed > age)
}

/// Remember an answer at `path`, `None` included.
pub fn store(path: &Path, found: &Option<Lyrics>) {
    write_cache(path, found);
}

/// A previously found transcription still helps during an outage. An old
/// negative answer must never turn a failed request into "no lyrics".
pub fn previously_found(path: &Path) -> Option<Lyrics> {
    read_cache_contents(path).flatten()
}

/// Fetches lyrics for `query`, using the disk cache when available. With
/// `force`, the cache is skipped and a fresh answer replaces it.
pub async fn fetch(
    http: &reqwest::Client,
    cache_dir: &Path,
    query: &Query,
    force: bool,
) -> Result<Answer> {
    fetch_answer_from(http, API, cache_dir, query, force).await
}

async fn fetch_answer_from(
    http: &reqwest::Client,
    api: &str,
    cache_dir: &Path,
    query: &Query,
    force: bool,
) -> Result<Answer> {
    let cache_path = cache_dir.join(format!("{}.json", cache_key(query)));
    if !force && let Some(cached) = read_fresh_answer(&cache_path) {
        return Ok(cached);
    }
    let result = tokio::time::timeout(LOOKUP_TIMEOUT, lookup_answer(http, api, query))
        .await
        .context("lyrics service did not respond in time")
        .and_then(|result| result);
    let answer = match result {
        Ok(answer) => answer,
        Err(error) => {
            // A previously found transcription still helps during an outage,
            // unless a fresh answer was explicitly asked for.
            if !force
                && let Some(previous) = read_answer_contents(&cache_path)
                && previous.selected_lyrics().is_some()
            {
                return Ok(previous);
            }
            return Err(error);
        }
    };
    write_answer(&cache_path, &answer);
    Ok(answer)
}

/// The chosen words alone, for the tests that only need the best answer.
#[cfg(test)]
async fn fetch_from(
    http: &reqwest::Client,
    api: &str,
    cache_dir: &Path,
    query: &Query,
) -> Result<Option<Lyrics>> {
    let answer = fetch_answer_from(http, api, cache_dir, query, false).await?;
    Ok(answer.selected_lyrics())
}

/// Most versions kept for one song's picker.
const MAX_VERSIONS: usize = 6;

/// The best version alone, kept for the lookup tests.
#[cfg(test)]
async fn lookup(http: &reqwest::Client, api: &str, query: &Query) -> Result<Option<Lyrics>> {
    Ok(lookup_answer(http, api, query).await?.selected_lyrics())
}

/// Asks LRCLIB for every version that fits what is playing. The exact lookup
/// supplies the first choice; the search adds other recordings with the same
/// words when LRCLIB has them.
async fn lookup_answer(http: &reqwest::Client, api: &str, query: &Query) -> Result<Answer> {
    let title = clean_title(&query.title);
    let artist = clean_artist(&query.artist);
    if title.is_empty() || artist.is_empty() {
        return Ok(Answer::default());
    }
    let duration = (query.duration_ms / 1000).to_string();
    let mut exact = vec![
        ("artist_name", artist.as_str()),
        ("track_name", title.as_str()),
    ];
    if !query.album.trim().is_empty() {
        exact.push(("album_name", query.album.trim()));
    }
    if query.duration_ms > 0 {
        exact.push(("duration", duration.as_str()));
    }
    let mut versions = Vec::new();
    let mut exact_error = None;
    match get_from::<Record>(http, api, "/get", &exact).await {
        Ok(Some(record)) => {
            if let Some(lyrics) = record.lyrics() {
                versions.push(record.into_version(lyrics));
            }
        }
        Ok(None) => {}
        Err(error) => {
            // LRCLIB's exact lookup and search can fail independently. A
            // transient exact failure is not proof that search has no lyrics.
            let Some(wait) = search_after(&error) else {
                return Err(error);
            };
            tokio::time::sleep(wait).await;
            exact_error = Some(error);
        }
    }
    // A failed search never hides an exact answer that was already found.
    let candidates = match get_from::<Vec<Record>>(
        http,
        api,
        "/search",
        &[
            ("artist_name", artist.as_str()),
            ("track_name", title.as_str()),
        ],
    )
    .await
    {
        Ok(records) => records.unwrap_or_default(),
        Err(error) if !versions.is_empty() => {
            log::debug!("lyrics versions unavailable: {error:#}");
            Vec::new()
        }
        Err(error) => return Err(error),
    };
    if !candidates.is_empty() {
        let mut ranked: Vec<(i64, Record)> = candidates
            .into_iter()
            .filter_map(|record| score(&record, query).map(|score| (score, record)))
            .collect();
        ranked.sort_by(|(left, _), (right, _)| right.cmp(left));
        for (_, record) in ranked {
            if versions.len() >= MAX_VERSIONS {
                break;
            }
            let Some(lyrics) = record.lyrics() else {
                continue;
            };
            let version = record.into_version(lyrics);
            if versions.iter().any(|held| held.lyrics == version.lyrics) {
                continue;
            }
            versions.push(version);
        }
    }
    if versions.is_empty()
        && let Some(error) = exact_error
    {
        return Err(error);
    }
    Ok(Answer {
        versions,
        selected: 0,
        source: Source::Lrclib,
    })
}

#[derive(Debug)]
struct RequestFailure {
    status: reqwest::StatusCode,
    wait: Duration,
}

impl std::fmt::Display for RequestFailure {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "LRCLIB answered {}", self.status)
    }
}

impl std::error::Error for RequestFailure {}

fn service_busy(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 502..=504)
}

fn search_after(error: &anyhow::Error) -> Option<Duration> {
    if let Some(failure) = error.downcast_ref::<RequestFailure>() {
        return (service_busy(failure.status) && failure.wait <= MAX_RETRY_AFTER)
            .then_some(failure.wait);
    }
    error
        .downcast_ref::<reqwest::Error>()
        .filter(|error| error.is_connect() || error.is_timeout())
        .map(|_| Duration::from_secs(1))
}

fn retry_after(headers: &reqwest::header::HeaderMap) -> Duration {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .map_or(Duration::from_secs(1), |value| {
            value
                .to_str()
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
                .map_or(Duration::MAX, Duration::from_secs)
        })
}

/// One LRCLIB request. A 404 is "nobody has transcribed this" and a 400 is
/// "that is not a question I can answer"; neither is a fault worth showing.
/// Retry short overloads, but stop when the requested wait exceeds our
/// budget. Never shorten Retry-After, including an unparsed HTTP date.
async fn get_from<T: DeserializeOwned>(
    http: &reqwest::Client,
    api: &str,
    path: &str,
    params: &[(&str, &str)],
) -> Result<Option<T>> {
    let mut attempt = 0;
    let response = loop {
        let response = http
            .get(format!("{api}{path}"))
            .query(params)
            .header("Accept", "application/json")
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .context("cannot reach LRCLIB")?;
        let retries = if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            RATE_LIMIT_RETRIES
        } else if service_busy(response.status()) {
            SERVICE_RETRIES
        } else {
            0
        };
        let wait = retry_after(response.headers());
        if attempt >= retries || wait > MAX_RETRY_AFTER {
            break response;
        }
        attempt += 1;
        tokio::time::sleep(wait).await;
    };
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::BAD_REQUEST {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(RequestFailure {
            status,
            wait: retry_after(response.headers()),
        }
        .into());
    }
    Ok(Some(
        response
            .json()
            .await
            .context("unexpected answer from LRCLIB")?,
    ))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    track_name: String,
    artist_name: String,
    #[serde(default)]
    album_name: String,
    duration: Option<f64>,
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

impl Record {
    /// What the picker shows about this version, alongside its words.
    fn into_version(self, lyrics: Lyrics) -> Version {
        let duration_secs = self
            .duration
            .filter(|duration| duration.is_finite() && *duration > 0.0)
            .map(|duration| duration.round() as u32)
            .unwrap_or(0);
        Version {
            lyrics,
            duration_secs,
            album: self.album_name.trim().to_string(),
        }
    }

    fn synced(&self) -> Option<&str> {
        self.synced_lyrics
            .as_deref()
            .filter(|text| !text.trim().is_empty())
    }

    fn plain(&self) -> Option<&str> {
        self.plain_lyrics
            .as_deref()
            .filter(|text| !text.trim().is_empty())
    }

    fn lyrics(&self) -> Option<Lyrics> {
        if self.instrumental {
            return Some(Lyrics {
                instrumental: true,
                ..Lyrics::default()
            });
        }
        if let Some(synced) = self.synced() {
            let lines = parse_lrc(synced);
            if !lines.is_empty() {
                return Some(Lyrics {
                    lines,
                    synced: true,
                    instrumental: false,
                });
            }
        }
        let plain = self.plain()?;
        Some(Lyrics {
            lines: plain
                .lines()
                .map(|line| Line {
                    at_ms: None,
                    text: line.trim_end().to_string(),
                })
                .collect(),
            synced: false,
            instrumental: false,
        })
    }
}

/// How well a search result fits what is playing; `None` rules it out.
fn score(record: &Record, query: &Query) -> Option<i64> {
    if !loose_match(&record.track_name, &clean_title(&query.title)) {
        return None;
    }
    let mut score = 0;
    if loose_match(&record.artist_name, &clean_artist(&query.artist)) {
        score += 1000;
    }
    if query.duration_ms > 0
        && let Some(duration) = record.duration.filter(|duration| *duration > 0.0)
    {
        let drift = (duration - f64::from(query.duration_ms) / 1000.0).abs();
        if drift > MAX_DRIFT_SECS {
            return None;
        }
        score += ((MAX_DRIFT_SECS - drift) * 10.0) as i64;
    }
    // Timing is the point, so a synced upload wins a tie.
    if record.synced().is_some() {
        score += 200;
    } else if record.plain().is_some() {
        score += 50;
    }
    Some(score)
}

#[cfg(test)]
fn pick(records: Vec<Record>, query: &Query) -> Option<Record> {
    let mut best: Option<(i64, Record)> = None;
    for record in records {
        let Some(score) = score(&record, query) else {
            continue;
        };
        if best.as_ref().is_none_or(|(held, _)| score > *held) {
            best = Some((score, record));
        }
    }
    best.map(|(_, record)| record)
}

// ---- names ----------------------------------------------------------------

/// Words a title carries in brackets that a lyrics database does not.
const BRACKET_NOISE: &[&str] = &[
    "remaster",
    "remastered",
    "remix",
    "live",
    "acoustic",
    "version",
    "edit",
    "mix",
    "mono",
    "stereo",
    "deluxe",
    "bonus",
    "expanded",
    "explicit",
    "anniversary",
    "feat",
    "featuring",
    "with",
];

/// What a " - " suffix says when it is not part of the title.
const SUFFIX_NOISE: &[&str] = &[
    "remaster",
    "remastered",
    "radio edit",
    "single version",
    "album version",
    "live",
    "mono",
    "stereo",
    "rerecorded",
    "re-recorded",
];

/// Invisible characters that carry no meaning: a zero-width space, the word
/// joiner and the invisible operators, and a byte order mark. Not the
/// zero-width joiner or non-joiner, which hold emoji sequences and Indic
/// and Persian words together.
fn is_disposable(c: char) -> bool {
    matches!(c, '\u{200b}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
}

/// Whether `text` contains `phrase` as whole words, case-insensitively.
fn has_phrase(text: &str, phrase: &str) -> bool {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|word| !word.is_empty())
        .map(|word| word.trim_matches('-').to_string())
        .collect();
    let wanted: Vec<&str> = phrase.split(' ').collect();
    words
        .windows(wanted.len())
        .any(|window| window.iter().zip(&wanted).all(|(a, b)| a == b))
}

/// Strips what a player adds to a title and a database leaves out:
/// "(Remastered 2011)", " - Live at Wembley", "feat. Someone".
pub fn clean_title(title: &str) -> String {
    let original: String = title.chars().filter(|c| !is_disposable(*c)).collect();
    let mut cleaned = String::with_capacity(original.len());
    let mut rest = original.as_str();
    while let Some(open) = rest.find(['(', '[']) {
        let closer = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(close) = rest[open..].find(closer) else {
            break;
        };
        let inner = &rest[open + 1..open + close];
        let noisy = BRACKET_NOISE.iter().any(|word| has_phrase(inner, word));
        if noisy {
            cleaned.push_str(rest[..open].trim_end());
        } else {
            cleaned.push_str(&rest[..open + close + 1]);
        }
        rest = &rest[open + close + 1..];
    }
    cleaned.push_str(rest);
    let mut cleaned = cleaned.trim().to_string();
    // " - Remastered 2009" and friends, from the first dash whose tail is
    // noise; a dash inside a real title stays.
    let mut cut = None;
    for (index, _) in cleaned.match_indices(" - ") {
        let tail = &cleaned[index + 3..];
        if SUFFIX_NOISE.iter().any(|phrase| has_phrase(tail, phrase))
            || tail
                .split_whitespace()
                .next()
                .is_some_and(|word| word.len() == 4 && word.chars().all(|c| c.is_ascii_digit()))
                && has_phrase(tail, "version")
        {
            cut = Some(index);
            break;
        }
    }
    if let Some(index) = cut {
        cleaned.truncate(index);
    }
    let cleaned = strip_featuring(cleaned.trim());
    if cleaned.is_empty() {
        original.trim().to_string()
    } else {
        cleaned
    }
}

/// Everything from a standalone "feat", "ft", or "featuring" on.
fn strip_featuring(text: &str) -> String {
    // The marker is looked for in a lower-cased copy and the cut is made in
    // `text`, and lower casing does not preserve length: Turkish 'İ' becomes
    // two characters and one byte longer, capital sharp s one byte shorter.
    // An offset measured in the copy therefore means somewhere else in the
    // title -- letters kept that should have gone, or, when it lands inside a
    // character, a panic. `starts` carries every offset in the copy back to
    // the same place in `text`, so no offset is ever used in the string it
    // was not measured in.
    let mut lower = String::with_capacity(text.len());
    let mut starts: Vec<usize> = Vec::with_capacity(text.len() + 1);
    for (at, character) in text.char_indices() {
        for lowered in character.to_lowercase() {
            for _ in 0..lowered.len_utf8() {
                starts.push(at);
            }
            lower.push(lowered);
        }
    }
    starts.push(text.len());
    let mut cut = None;
    for marker in ["featuring", "feat", "ft"] {
        let mut from = 0;
        while let Some(found) = lower[from..].find(marker) {
            let start = from + found;
            let end = start + marker.len();
            let before = lower[..start].trim_end_matches(['-', '(']).trim_end();
            let preceded = before.len() < start && !before.is_empty();
            let followed = lower[end..]
                .strip_prefix('.')
                .unwrap_or(&lower[end..])
                .starts_with(' ');
            if preceded && followed {
                let at = before.len();
                cut = Some(cut.map_or(at, |held: usize| held.min(at)));
                break;
            }
            from = end;
        }
    }
    match cut {
        Some(at) => text[..starts[at]].trim().to_string(),
        None => text.trim().to_string(),
    }
}

/// Players report collaborations in ways a database does not file them, and
/// LRCLIB itself sometimes stores "TOOL;Tool" for one artist.
pub fn clean_artist(artist: &str) -> String {
    let original: String = artist.chars().filter(|c| !is_disposable(*c)).collect();
    let cleaned = strip_featuring(&original);
    let cleaned = cleaned.split(';').next().unwrap_or_default().trim();
    if cleaned.is_empty() {
        original.trim().to_string()
    } else {
        cleaned.to_string()
    }
}

/// Lowercase, accents folded, punctuation gone, one space between words.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        let folded = fold(c);
        if folded == '\'' || folded == '’' || folded == '`' {
            continue;
        }
        if folded == '&' {
            for word in [' ', 'a', 'n', 'd', ' '] {
                push_normalized(&mut out, &mut space, word);
            }
            continue;
        }
        push_normalized(&mut out, &mut space, folded);
    }
    out.trim().to_string()
}

fn push_normalized(out: &mut String, space: &mut bool, c: char) {
    if c.is_alphanumeric() {
        out.extend(c.to_lowercase());
        *space = false;
    } else if !*space {
        out.push(' ');
        *space = true;
    }
}

/// The plain letter behind the Latin accents titles most often carry.
fn fold(c: char) -> char {
    match c {
        'À'..='Å' | 'à'..='å' => 'a',
        'Ç' | 'ç' => 'c',
        'È'..='Ë' | 'è'..='ë' => 'e',
        'Ì'..='Ï' | 'ì'..='ï' => 'i',
        'Ñ' | 'ñ' => 'n',
        'Ò'..='Ö' | 'Ø' | 'ò'..='ö' | 'ø' => 'o',
        'Ù'..='Ü' | 'ù'..='ü' => 'u',
        'Ý' | 'ý' | 'ÿ' => 'y',
        'ß' => 's',
        _ => c,
    }
}

fn loose_match(left: &str, right: &str) -> bool {
    let a = normalize(left);
    let b = normalize(right);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || a.contains(&b) || b.contains(&a)
}

/// Lyrics from text a file holds: timed when its lines carry LRC stamps,
/// plain lines otherwise. `None` for text without words.
pub fn from_text(text: &str) -> Option<Lyrics> {
    if text.trim().is_empty() {
        return None;
    }
    let timed = parse_lrc(text);
    if !timed.is_empty() {
        return Some(Lyrics {
            lines: timed,
            synced: true,
            instrumental: false,
        });
    }
    Some(Lyrics {
        lines: text
            .trim()
            .lines()
            .map(|line| Line {
                at_ms: None,
                text: line.trim_end().to_string(),
            })
            .collect(),
        synced: false,
        instrumental: false,
    })
}

// ---- LRC ------------------------------------------------------------------

/// Parses `[mm:ss.xx]` lines. A line may open with several stamps when the
/// same words repeat; tags such as `[ar:...]` carry no digits and are
/// skipped. The result is sorted by time.
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim_start();
        let mut times = Vec::new();
        while let Some(stamp) = leading_stamp(rest) {
            times.push(stamp.0);
            rest = &rest[stamp.1..];
        }
        if times.is_empty() {
            continue;
        }
        let body = rest.trim();
        for at_ms in times {
            lines.push(Line {
                at_ms: Some(at_ms),
                text: body.to_string(),
            });
        }
    }
    lines.sort_by_key(|line| line.at_ms);
    lines
}

/// A timestamp at the head of `text`: its milliseconds and its length.
fn leading_stamp(text: &str) -> Option<(u32, usize)> {
    let inner = text.strip_prefix('[')?;
    let close = inner.find(']')?;
    let stamp = &inner[..close];
    let (minutes, seconds) = stamp.split_once(':')?;
    let (seconds, fraction) = match seconds.find(['.', ':']) {
        Some(dot) => (&seconds[..dot], Some(&seconds[dot + 1..])),
        None => (seconds, None),
    };
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: u32 = seconds.parse().ok()?;
    let fraction_ms = match fraction {
        Some(digits) if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) => {
            let value: u32 = digits.chars().take(3).collect::<String>().parse().ok()?;
            value * 10u32.pow(3u32.saturating_sub(digits.len().min(3) as u32))
        }
        Some(_) => return None,
        None => 0,
    };
    Some((minutes * 60_000 + seconds * 1_000 + fraction_ms, close + 2))
}

// ---- cache ------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default)]
struct Cached {
    /// The chosen words; written alone by Spotify's cache and by older files.
    #[serde(default)]
    found: Option<Lyrics>,
    /// Every version found for the track, when more than one is known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    versions: Vec<Version>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    selected: usize,
}

impl Cached {
    fn answer(self) -> Answer {
        let mut answer = if self.versions.is_empty() {
            match self.found {
                Some(lyrics) => Answer::single(lyrics, Source::Lrclib),
                None => Answer::default(),
            }
        } else {
            Answer {
                versions: self.versions,
                selected: self.selected,
                source: Source::Lrclib,
            }
        };
        answer.normalize();
        answer
    }
}

fn cache_key(query: &Query) -> String {
    let digest = Sha1::digest(
        format!(
            "{}|{}|{}|{}",
            query.artist, query.title, query.album, query.duration_ms
        )
        .as_bytes(),
    );
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn read_cache(path: &PathBuf) -> Option<Option<Lyrics>> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    if modified.elapsed().unwrap_or(CACHE_LIFETIME) >= CACHE_LIFETIME {
        return None;
    }
    read_cache_contents(path)
}

fn read_cache_contents(path: &Path) -> Option<Option<Lyrics>> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Cached>(&text)
        .ok()
        .map(|cached| cached.found)
}

/// The stored answer whatever its age, for picking up an outage.
fn read_answer_contents(path: &Path) -> Option<Answer> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Cached>(&text)
        .ok()
        .map(Cached::answer)
}

/// The stored answer while it is fresh.
fn read_fresh_answer(path: &Path) -> Option<Answer> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    if modified.elapsed().unwrap_or(CACHE_LIFETIME) >= CACHE_LIFETIME {
        return None;
    }
    read_answer_contents(path)
}

fn write_cache(path: &Path, found: &Option<Lyrics>) {
    write_cached(
        path,
        &Cached {
            found: found.clone(),
            ..Cached::default()
        },
    );
}

fn write_answer(path: &Path, answer: &Answer) {
    let mut answer = answer.clone();
    answer.normalize();
    write_cached(
        path,
        &Cached {
            found: answer.selected_lyrics(),
            versions: answer.versions,
            selected: answer.selected,
        },
    );
}

fn write_cached(path: &Path, cached: &Cached) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(cached) {
        let _ = std::fs::write(path, text);
    }
}

/// Remembers which of a track's stored versions was chosen. Does nothing
/// when the track has no cached list of versions.
pub fn remember_selection(cache_dir: &Path, query: &Query, selected: usize) {
    let path = cache_dir.join(format!("{}.json", cache_key(query)));
    let Some(text) = std::fs::read_to_string(&path).ok() else {
        return;
    };
    let Ok(mut cached) = serde_json::from_str::<Cached>(&text) else {
        return;
    };
    if cached.versions.is_empty() {
        return;
    }
    cached.selected = selected.min(cached.versions.len() - 1);
    cached.found = cached
        .versions
        .get(cached.selected)
        .map(|version| version.lyrics.clone());
    write_cached(&path, &cached);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A local LRCLIB that gives each request, in turn, one of `answers`.
    async fn lrclib(
        answers: Vec<impl Into<String>>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let answers: Vec<String> = answers.into_iter().map(Into::into).collect();
        let server = tokio::spawn(async move {
            let mut paths = Vec::new();
            for answer in answers {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = [0u8; 4096];
                let len = socket.read(&mut bytes).await.unwrap();
                assert!(len > 0);
                paths.push(
                    String::from_utf8_lossy(&bytes[..len])
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .split('?')
                        .next()
                        .unwrap()
                        .to_owned(),
                );
                socket.write_all(answer.as_bytes()).await.unwrap();
            }
            paths
        });
        (format!("http://{address}"), server)
    }

    const LIMITED: &str = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    const UNAVAILABLE: &str = "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

    fn answer(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn outage_query() -> Query {
        Query {
            artist: "Artist".into(),
            title: "Song".into(),
            album: "Album".into(),
            duration_ms: 120_000,
        }
    }

    #[tokio::test]
    async fn search_recovers_when_the_exact_lookup_stays_unavailable() {
        let found = answer(
            r#"[{"trackName":"Song","artistName":"Artist","duration":120,"syncedLyrics":"[00:01.00] A test line"}]"#,
        );
        let (api, server) =
            lrclib(vec![UNAVAILABLE.to_owned(), UNAVAILABLE.to_owned(), found]).await;
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        let lyrics = lookup(&http, &api, &outage_query()).await.unwrap().unwrap();
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines[0].text, "A test line");
        assert_eq!(server.await.unwrap(), ["/get", "/get", "/search"]);
    }

    #[tokio::test]
    async fn a_short_503_is_retried_before_search() {
        let found = answer(r#"{"plainLyrics":"A test line"}"#);
        let (api, server) = lrclib(vec![UNAVAILABLE.to_owned(), found]).await;
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        assert!(
            lookup(&http, &api, &outage_query())
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(server.await.unwrap(), ["/get", "/get"]);
    }

    #[tokio::test]
    async fn an_empty_search_after_a_failed_exact_lookup_is_not_a_cached_miss() {
        let (api, server) = lrclib(vec![
            UNAVAILABLE.to_owned(),
            UNAVAILABLE.to_owned(),
            answer("[]"),
        ])
        .await;
        let root =
            std::env::temp_dir().join(format!("spotifast-lyrics-miss-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        assert!(
            fetch_from(&http, &api, &root, &outage_query())
                .await
                .is_err()
        );
        assert!(
            !root
                .join(format!("{}.json", cache_key(&outage_query())))
                .exists()
        );
        assert_eq!(server.await.unwrap(), ["/get", "/get", "/search"]);
    }

    #[tokio::test]
    async fn outages_keep_old_lyrics_without_renewing_their_cache_or_reusing_old_misses() {
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        let root =
            std::env::temp_dir().join(format!("spotifast-lyrics-stale-{}", std::process::id()));
        let path = root.join(format!("{}.json", cache_key(&outage_query())));
        for found in [from_text("[00:01.00] A test line"), None] {
            write_cache(&path, &found);
            let stale = std::time::SystemTime::now() - CACHE_LIFETIME - Duration::from_secs(60);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(stale))
                .unwrap();
            assert!(read_cache(&path).is_none());
            let (api, server) = lrclib(vec![UNAVAILABLE; 4]).await;
            let result = fetch_from(&http, &api, &root, &outage_query()).await;
            if found.is_some() {
                assert_eq!(result.unwrap().unwrap().lines[0].text, "A test line");
            } else {
                assert!(result.is_err());
            }
            assert!(
                std::fs::metadata(&path)
                    .unwrap()
                    .modified()
                    .unwrap()
                    .elapsed()
                    .unwrap()
                    > CACHE_LIFETIME
            );
            assert_eq!(
                server.await.unwrap(),
                ["/get", "/get", "/search", "/search"]
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn a_long_retry_after_is_not_shortened_or_bypassed_by_search() {
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        for wait in ["60", "Thu, 29 Oct 2099 12:00:00 GMT"] {
            let response = format!(
                "HTTP/1.1 503 Service Unavailable\r\nRetry-After: {wait}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let (api, server) = lrclib(vec![response]).await;
            let result =
                tokio::time::timeout(Duration::from_secs(1), lookup(&http, &api, &outage_query()))
                    .await
                    .unwrap();
            assert!(result.unwrap_err().to_string().contains("503"));
            assert_eq!(server.await.unwrap(), ["/get"]);
        }
    }

    #[tokio::test]
    async fn a_busy_lrclib_is_asked_again_when_it_says() {
        let found = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]";
        let (api, server) = lrclib(vec![LIMITED, LIMITED, found]).await;
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        let answer = get_from::<Vec<Record>>(&http, &api, "/search", &[]).await;
        assert!(matches!(answer, Ok(Some(records)) if records.is_empty()));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn a_lrclib_that_stays_busy_is_an_error() {
        let answers = vec![LIMITED; RATE_LIMIT_RETRIES as usize + 1];
        let (api, server) = lrclib(answers).await;
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        let answer = get_from::<Vec<Record>>(&http, &api, "/search", &[]).await;
        let error = answer.expect_err("still limited");
        assert!(error.to_string().contains("429"), "{error}");
        server.await.unwrap();
    }

    #[test]
    fn a_featuring_is_cut_where_it_starts_whatever_the_case_costs() {
        // The cut is found in a lower-cased copy and applied to the original,
        // and lower casing is not always the same number of bytes. Turkish
        // 'İ' grows by one byte, so every offset past it points one byte too
        // far into the title, and the letters between are kept.
        assert_eq!(
            clean_title("\u{130}\u{130} feat. Someone"),
            "\u{130}\u{130}"
        );
        assert_eq!(clean_artist("\u{130}zel feat. Someone"), "\u{130}zel");

        // Capital sharp s shrinks by one, so the offset points one byte SHORT
        // -- and one byte short of the end of a character is a panic.
        assert_eq!(
            clean_title("\u{1e9e} caf\u{e9} feat. Someone"),
            "\u{1e9e} caf\u{e9}"
        );

        // The ASCII case, which already worked, still does.
        assert_eq!(clean_title("Song feat. Someone"), "Song");
        assert_eq!(clean_title("Song ft. Someone"), "Song");
        assert_eq!(clean_artist("Artist featuring Other"), "Artist");
    }

    #[test]
    fn titles_lose_what_a_database_leaves_out() {
        assert_eq!(clean_title("Song (Remastered 2011)"), "Song");
        assert_eq!(clean_title("Song - Live at Wembley"), "Song");
        assert_eq!(clean_title("Song - 2009 Remaster"), "Song");
        assert_eq!(clean_title("Song (feat. Someone)"), "Song");
        assert_eq!(clean_title("Song feat. Someone"), "Song");
        assert_eq!(clean_title("Song ft. Someone"), "Song");
        assert_eq!(clean_title("Song (Part One)"), "Song (Part One)");
        assert_eq!(clean_title("Hyphen - Ated"), "Hyphen - Ated");
        assert_eq!(clean_title("(Remastered)"), "(Remastered)", "never empty");
        assert_eq!(clean_title("Feat\u{200b}ure"), "Feature");
    }

    #[test]
    fn artists_keep_their_first_name() {
        assert_eq!(clean_artist("TOOL;Tool"), "TOOL");
        assert_eq!(clean_artist("Artist feat. Guest"), "Artist");
        assert_eq!(clean_artist("Artist (feat. Guest)"), "Artist");
        assert_eq!(clean_artist("Beyoncé"), "Beyoncé");
    }

    #[test]
    fn matching_is_loose_about_case_accents_and_punctuation() {
        assert!(loose_match("Beyoncé", "beyonce"));
        assert!(loose_match("Rock & Roll", "rock and roll"));
        assert!(loose_match("Don't Stop", "dont stop"));
        assert!(loose_match("Song (Live)", "Song"));
        assert!(!loose_match("Something", "Else"));
        assert!(!loose_match("", "Else"));
    }

    fn record(track: &str, artist: &str, duration: f64, synced: bool) -> Record {
        Record {
            track_name: track.into(),
            artist_name: artist.into(),
            album_name: String::new(),
            duration: Some(duration),
            instrumental: false,
            synced_lyrics: synced.then(|| "[00:01.00] a".to_string()),
            plain_lyrics: Some("a".to_string()),
        }
    }

    #[test]
    fn the_closest_length_wins_and_synced_breaks_ties() {
        let query = Query {
            artist: "Artist".into(),
            title: "Song".into(),
            album: String::new(),
            duration_ms: 200_000,
        };
        let picked = pick(
            vec![
                record("Song", "Artist", 260.0, true),
                record("Song", "Artist", 201.0, false),
                record("Song", "Artist", 202.0, true),
                record("Other", "Artist", 200.0, true),
            ],
            &query,
        )
        .unwrap();
        assert_eq!(picked.duration, Some(202.0));
        assert!(pick(vec![record("Song", "Artist", 400.0, true)], &query).is_none());
    }

    #[test]
    fn lrc_lines_parse_and_sort() {
        let lines = parse_lrc(
            "[ar:Someone]\n[00:12.50]First\n[00:05]Early\n[01:00.1][02:00.123]Twice\n\nNo stamp\n",
        );
        let times: Vec<u32> = lines.iter().filter_map(|line| line.at_ms).collect();
        assert_eq!(times, vec![5_000, 12_500, 60_100, 120_123]);
        assert_eq!(lines[0].text, "Early");
        assert_eq!(lines[2].text, "Twice");
        assert_eq!(lines[3].text, "Twice");
    }

    #[test]
    fn the_active_line_is_the_last_one_started() {
        let lyrics = Lyrics {
            lines: parse_lrc("[00:05]a\n[00:10]b\n[00:15]c"),
            synced: true,
            instrumental: false,
        };
        assert_eq!(lyrics.active_line(0), None);
        assert_eq!(lyrics.active_line(5_000), Some(0));
        assert_eq!(lyrics.active_line(12_000), Some(1));
        assert_eq!(lyrics.active_line(99_000), Some(2));
        let plain = Lyrics {
            lines: vec![Line::default()],
            synced: false,
            instrumental: false,
        };
        assert_eq!(plain.active_line(5_000), None);
    }

    #[test]
    fn an_offset_shifts_timed_lines_and_click_seeks_use_the_corrected_time() {
        let lyrics = Lyrics {
            lines: vec![
                Line {
                    at_ms: Some(1_000),
                    text: "a".into(),
                },
                Line {
                    at_ms: Some(5_000),
                    text: "b".into(),
                },
            ],
            synced: true,
            instrumental: false,
        };
        // Positive offsets show the line later.
        assert_eq!(shifted_position(1_000, 250), 750);
        assert_eq!(lyrics.active_line(shifted_position(1_249, 250)), None);
        assert_eq!(lyrics.active_line(shifted_position(1_250, 250)), Some(0));
        assert_eq!(seek_position(1_000, 250), 1_250);
        assert_eq!(
            lyrics.active_line(shifted_position(seek_position(5_000, 250), 250)),
            Some(1)
        );
        // Negative offsets show it earlier.
        assert_eq!(shifted_position(1_000, -250), 1_250);
        assert_eq!(lyrics.active_line(shifted_position(749, -250)), None);
        assert_eq!(lyrics.active_line(shifted_position(750, -250)), Some(0));
        assert_eq!(seek_position(1_000, -250), 750);
        // Both conversions clamp at the edges of the timeline.
        assert_eq!(shifted_position(100, 250), 0);
        assert_eq!(seek_position(100, -250), 0);
        assert_eq!(seek_position(u32::MAX, 250), u32::MAX);
        assert_eq!(shifted_position(0, -250), 250);
    }

    #[test]
    fn hidden_instrumental_gaps_keep_the_scroll_on_a_shown_line() {
        let lyrics = Lyrics {
            lines: parse_lrc("[00:01]a\n[00:05]\n[00:09]\n[00:12]b"),
            synced: true,
            instrumental: false,
        };
        assert!(!lyrics.is_instrumental_gap(0));
        assert!(lyrics.is_instrumental_gap(1));
        assert!(lyrics.is_instrumental_gap(2));
        assert!(!lyrics.is_instrumental_gap(3));
        assert!(!lyrics.is_instrumental_gap(9));
        // Shown lines, hidden gaps when shown, and the no-target case pass
        // through unchanged.
        assert_eq!(lyrics.visible_target(None, true), None);
        assert_eq!(lyrics.visible_target(Some(3), true), Some(3));
        assert_eq!(lyrics.visible_target(Some(1), false), Some(1));
        // A hidden gap anchors on the shown line above it...
        assert_eq!(lyrics.visible_target(Some(1), true), Some(0));
        assert_eq!(lyrics.visible_target(Some(2), true), Some(0));
        // ...or the next shown line when none sits above, and None when no
        // line is shown at all.
        let leading = Lyrics {
            lines: parse_lrc("[00:01]\n[00:05]\n[00:09]b"),
            synced: true,
            instrumental: false,
        };
        assert_eq!(leading.visible_target(Some(0), true), Some(2));
        let all_gaps = Lyrics {
            lines: parse_lrc("[00:01]\n[00:05]"),
            synced: true,
            instrumental: false,
        };
        assert_eq!(all_gaps.visible_target(Some(1), true), None);
        // Untimed lyrics have no hidden gaps.
        let untimed = Lyrics {
            lines: vec![Line::default()],
            synced: false,
            instrumental: false,
        };
        assert!(!untimed.is_instrumental_gap(0));
        assert_eq!(untimed.visible_target(Some(0), true), Some(0));
        // A drawn active line anchors the scroll itself; a hidden gap leaves
        // the visible target standing in, and nothing does before the start.
        assert_eq!(lyrics.anchor_line(Some(0), Some(1), true), Some(0));
        assert_eq!(lyrics.anchor_line(Some(1), Some(0), true), Some(0));
        assert_eq!(lyrics.anchor_line(Some(1), Some(0), false), Some(1));
        assert_eq!(lyrics.anchor_line(Some(1), None, true), None);
        assert_eq!(lyrics.anchor_line(None, Some(0), true), None);
    }

    #[test]
    fn records_turn_into_lyrics() {
        let mut instrumental = record("Song", "Artist", 100.0, false);
        instrumental.instrumental = true;
        assert!(instrumental.lyrics().unwrap().instrumental);
        let synced = record("Song", "Artist", 100.0, true).lyrics().unwrap();
        assert!(synced.synced);
        let plain = record("Song", "Artist", 100.0, false).lyrics().unwrap();
        assert!(!plain.synced);
        assert_eq!(plain.lines.len(), 1);
        let nothing = Record::default();
        assert!(nothing.lyrics().is_none());
    }

    fn not_found() -> String {
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
    }

    #[tokio::test]
    async fn search_versions_are_ranked_cached_and_chosen() {
        let search = answer(
            r#"[
                {"trackName":"Song","artistName":"Artist","albumName":"Live","duration":180,"syncedLyrics":"[00:01.00] live line"},
                {"trackName":"Song","artistName":"Artist","albumName":"Album","duration":120,"syncedLyrics":"[00:02.00] studio line"},
                {"trackName":"Song","artistName":"Artist","albumName":"Plain","duration":119,"plainLyrics":"plain line"},
                {"trackName":"Other","artistName":"Artist","albumName":"X","duration":120,"syncedLyrics":"[00:01.00] other"}
            ]"#,
        );
        let (api, server) = lrclib(vec![not_found(), search]).await;
        let root =
            std::env::temp_dir().join(format!("spotifast-lyrics-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        let query = outage_query();
        let found = fetch_answer_from(&http, &api, &root, &query, false)
            .await
            .unwrap();
        assert_eq!(server.await.unwrap(), ["/get", "/search"]);
        assert_eq!(found.source, Source::Lrclib);
        assert_eq!(found.selected, 0);
        assert_eq!(
            found.versions.len(),
            2,
            "the far-off live take is ruled out"
        );
        assert_eq!(found.versions[0].lyrics.lines[0].text, "studio line");
        assert_eq!(found.versions[0].album, "Album");
        assert_eq!(found.versions[0].duration_secs, 120);
        assert!(found.versions[0].lyrics.synced);
        assert_eq!(found.versions[1].lyrics.lines[0].text, "plain line");
        assert!(!found.versions[1].lyrics.synced);
        assert_eq!(found.versions[1].duration_secs, 119);

        // The answer and every version come back from the cache without a
        // service to ask.
        let cached = fetch_answer_from(&http, "http://127.0.0.1:1", &root, &query, false)
            .await
            .unwrap();
        assert_eq!(cached, found);

        // Choosing the other version is remembered and selected next time.
        remember_selection(&root, &query, 1);
        let chosen = read_fresh_answer(&root.join(format!("{}.json", cache_key(&query)))).unwrap();
        assert_eq!(chosen.selected, 1);
        assert_eq!(
            chosen.selected_lyrics().unwrap().lines[0].text,
            "plain line"
        );
        let again = fetch_answer_from(&http, "http://127.0.0.1:1", &root, &query, false)
            .await
            .unwrap();
        assert_eq!(again.selected, 1);
        assert_eq!(again.selected_lyrics().unwrap().lines[0].text, "plain line");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn an_exact_answer_keeps_its_search_alternatives_without_duplicates() {
        let exact = answer(
            r#"{"trackName":"Song","artistName":"Artist","albumName":"Album","duration":120,"syncedLyrics":"[00:01.00] A test line"}"#,
        );
        let search = answer(
            r#"[
                {"trackName":"Song","artistName":"Artist","albumName":"Album","duration":120,"syncedLyrics":"[00:01.00] A test line"},
                {"trackName":"Song","artistName":"Artist","albumName":"Other","duration":121,"syncedLyrics":"[00:01.50] Another take"}
            ]"#,
        );
        let (api, server) = lrclib(vec![exact, search]).await;
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        let found = lookup_answer(&http, &api, &outage_query()).await.unwrap();
        assert_eq!(server.await.unwrap(), ["/get", "/search"]);
        assert_eq!(found.versions.len(), 2);
        assert_eq!(found.versions[0].lyrics.lines[0].text, "A test line");
        assert_eq!(found.versions[1].lyrics.lines[0].text, "Another take");
        assert_eq!(found.versions[1].album, "Other");
        assert_eq!(found.versions[1].duration_secs, 121);
    }

    #[tokio::test]
    async fn an_exact_answer_survives_a_failed_search_for_versions() {
        let exact = answer(
            r#"{"trackName":"Song","artistName":"Artist","albumName":"Album","duration":120,"syncedLyrics":"[00:01.00] A test line"}"#,
        );
        let (api, server) =
            lrclib(vec![exact, UNAVAILABLE.to_owned(), UNAVAILABLE.to_owned()]).await;
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        let found = lookup_answer(&http, &api, &outage_query()).await.unwrap();
        assert_eq!(server.await.unwrap(), ["/get", "/search", "/search"]);
        assert_eq!(found.versions.len(), 1);
        assert_eq!(found.versions[0].lyrics.lines[0].text, "A test line");
    }

    #[tokio::test]
    async fn a_forced_reload_bypasses_the_cache_and_does_not_hide_a_new_failure() {
        let old_search = answer(
            r#"[{"trackName":"Song","artistName":"Artist","albumName":"Album","duration":120,"syncedLyrics":"[00:01.00] old line"}]"#,
        );
        let new_search = answer(
            r#"[{"trackName":"Song","artistName":"Artist","albumName":"Album","duration":120,"syncedLyrics":"[00:01.00] new line"}]"#,
        );
        let root =
            std::env::temp_dir().join(format!("spotifast-lyrics-force-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let http = crate::http::plain_builder().no_proxy().build().unwrap();
        let query = outage_query();
        let (api, server) = lrclib(vec![not_found(), old_search]).await;
        let first = fetch_answer_from(&http, &api, &root, &query, false)
            .await
            .unwrap();
        server.await.unwrap();
        assert_eq!(first.versions[0].lyrics.lines[0].text, "old line");

        let (api, server) = lrclib(vec![not_found(), new_search]).await;
        let second = fetch_answer_from(&http, &api, &root, &query, true)
            .await
            .unwrap();
        assert_eq!(server.await.unwrap(), ["/get", "/search"]);
        assert_eq!(second.versions[0].lyrics.lines[0].text, "new line");
        let cached = read_fresh_answer(&root.join(format!("{}.json", cache_key(&query)))).unwrap();
        assert_eq!(cached.versions[0].lyrics.lines[0].text, "new line");

        // A forced reload that fails reports the failure instead of passing
        // the old words off as a fresh answer, and leaves them cached.
        let (api, server) = lrclib(vec![UNAVAILABLE; 4]).await;
        assert!(
            fetch_answer_from(&http, &api, &root, &query, true)
                .await
                .is_err()
        );
        server.await.unwrap();
        let still = read_fresh_answer(&root.join(format!("{}.json", cache_key(&query)))).unwrap();
        assert_eq!(still.versions[0].lyrics.lines[0].text, "new line");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn old_cache_files_read_as_one_version_and_selections_clamp() {
        let root = std::env::temp_dir().join(format!(
            "spotifast-lyrics-legacy-cache-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("legacy.json");
        let lyrics = from_text("[00:01.00] A test line").unwrap();
        write_cache(&path, &Some(lyrics.clone()));
        let answer = read_fresh_answer(&path).unwrap();
        assert_eq!(answer.versions.len(), 1);
        assert_eq!(answer.selected, 0);
        assert_eq!(answer.versions[0].lyrics, lyrics);
        assert_eq!(answer.source, Source::Lrclib);

        write_cache(&path, &None);
        assert!(read_fresh_answer(&path).unwrap().versions.is_empty());

        let mut answer = Answer {
            versions: vec![
                Version {
                    lyrics,
                    ..Version::default()
                },
                Version::default(),
            ],
            selected: 99,
            source: Source::Lrclib,
        };
        answer.normalize();
        assert_eq!(answer.selected, 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}
