//! Songs from music services besides Spotify.
//!
//! Apple Music (the iTunes Search API), Deezer, YouTube Music (the public
//! InnerTube search endpoint) and SoundCloud (the public web API) answer
//! without an account. Results are shown beside Spotify's and opened in
//! their own service: Spotify playback stays Spotify's. Amazon Music has no
//! unauthenticated search endpoint, so it contributes a search link.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::Value;

use crate::api::models::Track;
use crate::http::Http;

/// How many songs each service may contribute to one search.
const SEARCH_LIMIT: usize = 10;
/// Bound on one service's request so a slow service cannot hold the others.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Bound on one service's response so a corrupted or runaway body cannot
/// exhaust memory.
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const YOUTUBE_SEARCH_URL: &str = "https://music.youtube.com/youtubei/v1/search";
/// YouTube Music's "Songs" filter parameter.
const YOUTUBE_SONGS_PARAMS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D";
const SOUNDCLOUD_API_SEARCH: &str = "https://api-v2.soundcloud.com/search/tracks";

/// A music service whose catalogue can be searched without an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Service {
    AppleMusic,
    Deezer,
    YouTubeMusic,
    SoundCloud,
}

impl Service {
    /// The order services are searched and shown in. When more than one
    /// lists the same song, the earlier service keeps it.
    pub const PRIORITY: [Service; 4] = [
        Self::AppleMusic,
        Self::Deezer,
        Self::YouTubeMusic,
        Self::SoundCloud,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::AppleMusic => "Apple Music",
            Self::Deezer => "Deezer",
            Self::YouTubeMusic => "YouTube Music",
            Self::SoundCloud => "SoundCloud",
        }
    }
}

/// One song found on a service other than Spotify.
#[derive(Clone, Debug, PartialEq)]
pub struct ExternalTrack {
    pub service: Service,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u32,
    pub artwork: Option<String>,
    pub url: String,
    pub isrc: Option<String>,
}

/// Searches the other services at once. A service that fails is skipped; an
/// error is returned only when none of them answered.
pub async fn search(http: &Http, query: &str) -> Result<Vec<ExternalTrack>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let client = http.client()?;
    let (apple, deezer, youtube, soundcloud) = tokio::join!(
        search_apple(&client, query),
        search_deezer(&client, query),
        search_youtube(&client, query),
        search_soundcloud(&client, query),
    );
    let outcomes = [
        (Service::AppleMusic, apple),
        (Service::Deezer, deezer),
        (Service::YouTubeMusic, youtube),
        (Service::SoundCloud, soundcloud),
    ];
    let mut tracks = Vec::new();
    let mut answered = 0usize;
    let mut first_error = None;
    for (service, outcome) in outcomes {
        match outcome {
            Ok(mut found) => {
                answered += 1;
                tracks.append(&mut found);
            }
            Err(error) => {
                log::warn!("{} search failed: {error}", service.name());
                first_error.get_or_insert(error);
            }
        }
    }
    if answered == 0 {
        return Err(first_error.unwrap_or_else(|| "no other service answered".into()));
    }
    Ok(tracks)
}

/// The Amazon Music search page for `query`, opened in the browser.
pub fn amazon_search_url(query: &str) -> String {
    format!(
        "https://music.amazon.com/search/{}",
        urlencoding::encode(query.trim())
    )
}

async fn search_apple(client: &reqwest::Client, query: &str) -> Result<Vec<ExternalTrack>, String> {
    let response = client
        .get("https://itunes.apple.com/search")
        .query(&[
            ("term", query),
            ("media", "music"),
            ("entity", "song"),
            ("limit", "10"),
        ])
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    parse_apple(&read_body(response).await?)
}

async fn search_deezer(
    client: &reqwest::Client,
    query: &str,
) -> Result<Vec<ExternalTrack>, String> {
    let response = client
        .get("https://api.deezer.com/search")
        .query(&[("q", query), ("limit", "10")])
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    parse_deezer(&read_body(response).await?)
}

async fn search_youtube(
    client: &reqwest::Client,
    query: &str,
) -> Result<Vec<ExternalTrack>, String> {
    let body = serde_json::json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20250101.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "query": query,
        "params": YOUTUBE_SONGS_PARAMS
    });
    let response = client
        .post(YOUTUBE_SEARCH_URL)
        .query(&[("prettyPrint", "false")])
        .header(reqwest::header::ORIGIN, "https://music.youtube.com")
        .json(&body)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    parse_youtube(&read_body(response).await?)
}

async fn search_soundcloud(
    client: &reqwest::Client,
    query: &str,
) -> Result<Vec<ExternalTrack>, String> {
    let page = client
        .get("https://soundcloud.com/")
        .header(reqwest::header::ACCEPT, "text/html")
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    let html = read_body(page).await?;
    let client_id = parse_soundcloud_client_id(&html)
        .ok_or_else(|| "SoundCloud: no public API client in the page".to_string())?;
    let response = client
        .get(SOUNDCLOUD_API_SEARCH)
        .query(&[
            ("q", query),
            ("client_id", client_id.as_str()),
            ("limit", "10"),
            ("linked_partitioning", "1"),
        ])
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    parse_soundcloud_tracks(&read_body(response).await?)
}

async fn read_body(mut response: reqwest::Response) -> Result<String, String> {
    let status = response.status();
    if let Some(length) = response.content_length()
        && length > MAX_RESPONSE_BYTES as u64
    {
        return Err(format!("response exceeds {MAX_RESPONSE_BYTES} bytes"));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| error.without_url().to_string())?
    {
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(format!("response exceeds {MAX_RESPONSE_BYTES} bytes"));
        }
        body.extend_from_slice(&chunk);
    }
    if !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    String::from_utf8(body).map_err(|_| "response is not valid UTF-8".to_string())
}

fn str_at<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn duration_ms(value: Option<&Value>) -> u32 {
    value
        .and_then(Value::as_u64)
        .map_or(0, |ms| ms.min(u64::from(u32::MAX)) as u32)
}

fn parse_apple(body: &str) -> Result<Vec<ExternalTrack>, String> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| format!("Apple Music: {error}"))?;
    let results = root
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| "Apple Music: response has no results".to_string())?;
    let mut tracks = Vec::new();
    for item in results {
        if let Some(wrapper) = item.get("wrapperType").and_then(Value::as_str)
            && wrapper != "track"
        {
            continue;
        }
        if let Some(kind) = item.get("kind").and_then(Value::as_str)
            && kind != "song"
        {
            continue;
        }
        let Some(title) = str_at(item, "/trackName") else {
            continue;
        };
        let Some(artist) = str_at(item, "/artistName") else {
            continue;
        };
        let Some(url) =
            str_at(item, "/trackViewUrl").or_else(|| str_at(item, "/collectionViewUrl"))
        else {
            continue;
        };
        tracks.push(ExternalTrack {
            service: Service::AppleMusic,
            title: title.to_string(),
            artist: artist.to_string(),
            album: str_at(item, "/collectionName").unwrap_or("").to_string(),
            duration_ms: duration_ms(item.get("trackTimeMillis")),
            artwork: str_at(item, "/artworkUrl100")
                .map(|url| url.replace("100x100bb", "300x300bb")),
            url: url.to_string(),
            isrc: str_at(item, "/isrc").map(str::to_string),
        });
        if tracks.len() == SEARCH_LIMIT {
            break;
        }
    }
    Ok(tracks)
}

fn parse_deezer(body: &str) -> Result<Vec<ExternalTrack>, String> {
    let root: Value = serde_json::from_str(body).map_err(|error| format!("Deezer: {error}"))?;
    if let Some(error) = root.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("API error");
        return Err(format!("Deezer: {message}"));
    }
    let data = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "Deezer: response has no data".to_string())?;
    let mut tracks = Vec::new();
    for item in data {
        let Some(title) = str_at(item, "/title") else {
            continue;
        };
        let Some(artist) = str_at(item, "/artist/name") else {
            continue;
        };
        let Some(url) = str_at(item, "/link") else {
            continue;
        };
        let duration_ms = item
            .get("duration")
            .and_then(Value::as_u64)
            .map_or(0, |seconds| {
                seconds.saturating_mul(1000).min(u64::from(u32::MAX)) as u32
            });
        tracks.push(ExternalTrack {
            service: Service::Deezer,
            title: title.to_string(),
            artist: artist.to_string(),
            album: str_at(item, "/album/title").unwrap_or("").to_string(),
            duration_ms,
            artwork: str_at(item, "/album/cover_big")
                .or_else(|| str_at(item, "/album/cover_medium"))
                .map(str::to_string),
            url: url.to_string(),
            isrc: str_at(item, "/isrc").map(str::to_string),
        });
        if tracks.len() == SEARCH_LIMIT {
            break;
        }
    }
    Ok(tracks)
}

fn parse_youtube(body: &str) -> Result<Vec<ExternalTrack>, String> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| format!("YouTube Music: {error}"))?;
    let mut renderers = Vec::new();
    collect_youtube_renderers(&root, &mut renderers);
    let mut seen = HashSet::new();
    let mut tracks = Vec::new();
    for renderer in renderers {
        let Some(track) = youtube_track(renderer) else {
            continue;
        };
        if !seen.insert(track.url.clone()) {
            continue;
        }
        tracks.push(track);
        if tracks.len() == SEARCH_LIMIT {
            break;
        }
    }
    Ok(tracks)
}

fn collect_youtube_renderers<'a>(value: &'a Value, out: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            if let Some(renderer) = map.get("musicResponsiveListItemRenderer") {
                out.push(renderer);
            }
            for child in map.values() {
                collect_youtube_renderers(child, out);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_youtube_renderers(child, out);
            }
        }
        _ => {}
    }
}

fn youtube_column_runs(column: &Value) -> Option<&Vec<Value>> {
    let inner = column
        .get("musicResponsiveListItemFlexColumnRenderer")
        .or_else(|| column.get("flexColumnRenderer"))?;
    inner.pointer("/text/runs")?.as_array()
}

fn youtube_parts(runs: &[Value]) -> Vec<String> {
    let mut joined = String::new();
    for run in runs {
        if let Some(text) = run.get("text").and_then(Value::as_str) {
            joined.push_str(text);
        }
    }
    joined
        .split('\u{2022}')
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
        .map(str::to_string)
        .collect()
}

fn youtube_track(renderer: &Value) -> Option<ExternalTrack> {
    let columns = renderer.get("flexColumns")?.as_array()?;
    let title_runs = youtube_column_runs(columns.first()?)?;
    let title = title_runs
        .iter()
        .filter_map(|run| run.get("text").and_then(Value::as_str))
        .collect::<String>()
        .trim()
        .to_string();
    if title.is_empty() {
        return None;
    }
    let mut parts = columns
        .get(1)
        .and_then(youtube_column_runs)
        .map(|runs| youtube_parts(runs))
        .unwrap_or_default();
    let duration_ms = if let Some(last) = parts.last()
        && let Some(ms) = parse_clock(last)
    {
        parts.pop();
        ms
    } else {
        0
    };
    let artist = parts.first()?.trim();
    if artist.is_empty() {
        return None;
    }
    let album = if parts.len() > 1 {
        parts[1..].join(", ")
    } else {
        String::new()
    };
    let watch = renderer.pointer(
        "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint",
    );
    if let Some(kind) = watch
        .and_then(|watch| {
            watch.pointer(
                "/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType",
            )
        })
        .and_then(Value::as_str)
        && kind != "MUSIC_VIDEO_TYPE_ATV"
    {
        return None;
    }
    let video_id = watch
        .and_then(|watch| str_at(watch, "/videoId"))
        .or_else(|| str_at(renderer, "/playlistItemData/videoId"))
        .or_else(|| {
            title_runs
                .first()
                .and_then(|run| str_at(run, "/navigationEndpoint/watchEndpoint/videoId"))
        })?;
    if video_id.chars().any(char::is_whitespace) {
        return None;
    }
    let artwork = renderer
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|thumbnails| thumbnails.last())
        .and_then(|thumbnail| str_at(thumbnail, "/url"))
        .map(str::to_string);
    Some(ExternalTrack {
        service: Service::YouTubeMusic,
        title,
        artist: artist.to_string(),
        album,
        duration_ms,
        artwork,
        url: format!("https://music.youtube.com/watch?v={video_id}"),
        isrc: None,
    })
}

/// `4:03` or `1:02:03` as milliseconds.
fn parse_clock(text: &str) -> Option<u32> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut seconds: u64 = 0;
    for part in parts {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        seconds = seconds
            .checked_mul(60)?
            .checked_add(part.parse::<u64>().ok()?)?;
    }
    let ms = seconds.checked_mul(1000)?;
    u32::try_from(ms).ok()
}

fn parse_soundcloud_client_id(html: &str) -> Option<String> {
    const MARKER: &str = "window.__sc_hydration";
    let after_marker = &html[html.find(MARKER)? + MARKER.len()..];
    let after_equals = &after_marker[after_marker.find('=')? + 1..];
    let end = after_equals.find("</script>")?;
    let json = after_equals[..end].trim().trim_end_matches(';').trim();
    let hydration: Value = serde_json::from_str(json).ok()?;
    hydration.as_array()?.iter().find_map(|entry| {
        if entry.get("hydratable").and_then(Value::as_str) == Some("apiClient") {
            entry
                .pointer("/data/id")
                .and_then(Value::as_str)
                .map(str::to_string)
        } else {
            None
        }
    })
}

fn parse_soundcloud_tracks(body: &str) -> Result<Vec<ExternalTrack>, String> {
    let root: Value = serde_json::from_str(body).map_err(|error| format!("SoundCloud: {error}"))?;
    let collection = root
        .get("collection")
        .and_then(Value::as_array)
        .ok_or_else(|| "SoundCloud: response has no collection".to_string())?;
    let mut tracks = Vec::new();
    for item in collection {
        let Some(title) = str_at(item, "/title") else {
            continue;
        };
        let Some(artist) =
            str_at(item, "/publisher_metadata/artist").or_else(|| str_at(item, "/user/username"))
        else {
            continue;
        };
        let Some(url) = str_at(item, "/permalink_url") else {
            continue;
        };
        tracks.push(ExternalTrack {
            service: Service::SoundCloud,
            title: title.to_string(),
            artist: artist.to_string(),
            album: str_at(item, "/publisher_metadata/album_title")
                .or_else(|| str_at(item, "/publisher_metadata/release_title"))
                .unwrap_or("")
                .to_string(),
            duration_ms: duration_ms(item.get("duration")),
            artwork: str_at(item, "/artwork_url").map(|url| url.replace("-large.", "-t300x300.")),
            url: url.to_string(),
            isrc: str_at(item, "/publisher_metadata/isrc").map(str::to_string),
        });
        if tracks.len() == SEARCH_LIMIT {
            break;
        }
    }
    Ok(tracks)
}

/// The comparison form of a song title: lowercase, accents folded to Latin
/// letters, punctuation reduced to single spaces, and release-noise bracket
/// notes (remaster, edit, explicit, feat and the like) dropped. Notes that
/// change the recording (remix, live, acoustic, instrumental) stay.
pub fn normalize_title(title: &str) -> String {
    let without_brackets = strip_noise_brackets(title);
    let dashes = without_brackets.replace(['\u{2013}', '\u{2014}'], " - ");
    let mut pieces = dashes.split(" - ");
    let mut kept: Vec<&str> = Vec::new();
    if let Some(first) = pieces.next() {
        kept.push(first);
    }
    for piece in pieces {
        if !is_noise_note(piece) {
            kept.push(piece);
        }
    }
    normalized_words(&kept.join(" - "))
}

fn normalize_artist(artist: &str) -> String {
    let lowered = artist.to_lowercase();
    let mut cut = lowered.len();
    for separator in [
        ",",
        " & ",
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " with ",
        " x ",
    ] {
        if let Some(position) = lowered.find(separator) {
            cut = cut.min(position);
        }
    }
    let primary = if lowered.is_char_boundary(cut) && artist.is_char_boundary(cut) {
        &artist[..cut]
    } else {
        artist
    };
    normalized_words(primary)
}

/// The key under which a title and artist from any service compare equal.
pub fn track_key(title: &str, artist: &str) -> String {
    format!("{}|{}", normalize_title(title), normalize_artist(artist))
}

fn isrc_key(isrc: Option<&str>) -> Option<String> {
    let isrc = isrc?.trim();
    (!isrc.is_empty()).then(|| isrc.to_ascii_uppercase())
}

fn strip_noise_brackets(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        let closing = match chars[index] {
            '(' => Some(')'),
            '[' => Some(']'),
            '{' => Some('}'),
            _ => None,
        };
        if let Some(closing) = closing
            && let Some(offset) = chars[index + 1..].iter().position(|&c| c == closing)
        {
            let inner: String = chars[index + 1..index + 1 + offset].iter().collect();
            if is_noise_note(&inner) {
                out.push(' ');
                index += offset + 2;
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn is_noise_note(note: &str) -> bool {
    let words = normalized_words(note);
    let tokens: Vec<&str> = words.split_whitespace().collect();
    let changes_recording = tokens.iter().any(|token| {
        matches!(
            *token,
            "remix"
                | "remixes"
                | "mix"
                | "live"
                | "acoustic"
                | "instrumental"
                | "demo"
                | "unplugged"
                | "orchestral"
                | "piano"
                | "karaoke"
                | "sped"
                | "slowed"
                | "reverb"
                | "nightcore"
                | "8d"
        )
    });
    if changes_recording {
        return false;
    }
    tokens.iter().any(|token| {
        matches!(
            *token,
            "remaster"
                | "remastered"
                | "version"
                | "edit"
                | "explicit"
                | "clean"
                | "deluxe"
                | "feat"
                | "featuring"
                | "ft"
                | "bonus"
                | "anniversary"
                | "mono"
                | "stereo"
                | "radio"
                | "single"
                | "album"
                | "soundtrack"
        )
    })
}

fn fold_latin(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'æ' => 'a',
        'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => 'c',
        'ď' | 'đ' | 'ð' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ģ' | 'ġ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'į' | 'ı' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'œ' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ß' => 's',
        'ţ' | 'ť' | 'ŧ' | 'þ' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

fn normalized_words(input: &str) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for c in input.chars() {
        for lower in c.to_lowercase() {
            let folded = fold_latin(lower);
            if folded.is_alphanumeric() {
                if pending_space && !out.is_empty() {
                    out.push(' ');
                }
                out.push(folded);
                pending_space = false;
            } else {
                pending_space = true;
            }
        }
    }
    out
}

/// Drops songs that Spotify already lists and repeats across services.
///
/// `external` is expected in service-priority order (as [`search`] returns
/// it). Matching is by ISRC where both sides carry one, then by normalized
/// title and primary artist. Spotify is the reference: a song is kept only
/// if none of its Spotify tracks match it.
pub fn missing_from_spotify(external: &[ExternalTrack], spotify: &[Track]) -> Vec<ExternalTrack> {
    let mut spotify_keys = HashSet::new();
    let mut spotify_isrcs = HashSet::new();
    for track in spotify {
        let artist = track
            .artists
            .first()
            .map(|artist| artist.name.as_str())
            .unwrap_or("");
        spotify_keys.insert(track_key(&track.name, artist));
        if let Some(isrc) = isrc_key(track.external_ids.isrc.as_deref()) {
            spotify_isrcs.insert(isrc);
        }
    }
    let mut seen_keys = HashSet::new();
    let mut seen_isrcs = HashSet::new();
    let mut kept = Vec::new();
    for track in external {
        let isrc = isrc_key(track.isrc.as_deref());
        if let Some(isrc) = &isrc
            && (spotify_isrcs.contains(isrc) || seen_isrcs.contains(isrc))
        {
            continue;
        }
        let key = track_key(&track.title, &track.artist);
        if spotify_keys.contains(&key) || seen_keys.contains(&key) {
            continue;
        }
        if let Some(isrc) = isrc {
            seen_isrcs.insert(isrc);
        }
        seen_keys.insert(key);
        kept.push(track.clone());
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::{ArtistRef, ExternalIds};

    fn external(service: Service, title: &str, artist: &str, isrc: Option<&str>) -> ExternalTrack {
        ExternalTrack {
            service,
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration_ms: 0,
            artwork: None,
            url: format!("https://example.test/{}", title.replace(' ', "-")),
            isrc: isrc.map(str::to_string),
        }
    }

    fn spotify(title: &str, artist: &str, isrc: Option<&str>) -> Track {
        Track {
            name: title.into(),
            artists: vec![ArtistRef {
                name: artist.into(),
                ..Default::default()
            }],
            external_ids: ExternalIds {
                isrc: isrc.map(str::to_string),
            },
            ..Default::default()
        }
    }

    #[test]
    fn titles_fold_accents_noise_and_keep_recording_notes() {
        assert_eq!(normalize_title("Démons (Remastered 2011)"), "demons");
        assert_eq!(normalize_title("Rosewood - Radio Edit"), "rosewood");
        assert_eq!(normalize_title("Song (feat. Guest)"), "song");
        assert_eq!(normalize_title("Song [Explicit]"), "song");
        assert_eq!(normalize_title("Song (Live)"), "song live");
        assert_eq!(normalize_title("Song (Club Remix)"), "song club remix");
        assert_eq!(
            normalize_title("Song (Acoustic Version)"),
            "song acoustic version"
        );
        assert_eq!(normalize_title("Song (Instrumental)"), "song instrumental");
        assert_eq!(normalize_title("SELF-CONTROL"), "self control");
        assert_eq!(normalize_title("  Señor   Extraño  "), "senor extrano");
    }

    #[test]
    fn artists_compare_by_primary_name() {
        assert_eq!(
            track_key("Song (feat. Guest)", "Main, Guest"),
            track_key("Song", "Main")
        );
        assert_eq!(track_key("Song", "Main & Other"), track_key("Song", "Main"));
        assert_eq!(track_key("Song", "Tyler, The Creator"), "song|tyler");
    }

    #[test]
    fn spotify_songs_and_duplicates_across_services_are_hidden() {
        let spotify_tracks = vec![
            spotify("Démons", "Bonobo", Some("gbcfb2100677")),
            spotify("Tides", "Bonobo", None),
        ];
        let candidates = vec![
            external(Service::AppleMusic, "Demons", "Bonobo", None),
            external(
                Service::Deezer,
                "Another Song",
                "Someone",
                Some("GBCFB2100677"),
            ),
            external(Service::AppleMusic, "Tides (Remastered)", "Bonobo", None),
            external(Service::Deezer, "Tides", "Other Artist", None),
            external(Service::Deezer, "Unique Song", "Artist", None),
            external(Service::YouTubeMusic, "Unique Song", "Artist", None),
            external(Service::YouTubeMusic, "Tides (Live)", "Bonobo", None),
            external(
                Service::SoundCloud,
                "Unique Song",
                "Artist",
                Some("USDC12345678"),
            ),
        ];
        let kept = missing_from_spotify(&candidates, &spotify_tracks);
        let names: Vec<_> = kept
            .iter()
            .map(|track| (track.service, track.title.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                (Service::Deezer, "Tides"),
                (Service::Deezer, "Unique Song"),
                (Service::YouTubeMusic, "Tides (Live)"),
            ],
            "Spotify matches, ISRC matches and later-service repeats drop out"
        );
    }

    #[test]
    fn apple_keeps_only_songs_and_upsizes_artwork() {
        let body = r#"{
            "resultCount": 3,
            "results": [
                {
                    "wrapperType": "track", "kind": "song",
                    "trackName": "Rosewood", "artistName": "Bonobo",
                    "collectionName": "Fragments", "trackTimeMillis": 242773,
                    "trackViewUrl": "https://music.apple.com/us/album/rosewood/1584968878?i=1584968881",
                    "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/abc/100x100bb.jpg",
                    "isrc": "GBCFB2100677"
                },
                {
                    "wrapperType": "collection", "kind": "album",
                    "collectionName": "Fragments"
                },
                {
                    "wrapperType": "track", "kind": "song",
                    "trackName": "No Link", "artistName": "Nobody"
                }
            ]
        }"#;
        let tracks = parse_apple(body).unwrap();
        assert_eq!(tracks.len(), 1);
        let track = &tracks[0];
        assert_eq!(track.service, Service::AppleMusic);
        assert_eq!(track.title, "Rosewood");
        assert_eq!(track.artist, "Bonobo");
        assert_eq!(track.album, "Fragments");
        assert_eq!(track.duration_ms, 242_773);
        assert_eq!(
            track.artwork.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/abc/300x300bb.jpg")
        );
        assert_eq!(track.isrc.as_deref(), Some("GBCFB2100677"));
        assert!(track.url.contains("music.apple.com"));
    }

    #[test]
    fn deezer_converts_seconds_and_reports_api_errors() {
        let body = r#"{
            "data": [
                {
                    "title": "Rosewood",
                    "artist": {"name": "Bonobo"},
                    "album": {"title": "Fragments", "cover_medium": "https://cdn.example/250.jpg", "cover_big": "https://cdn.example/500.jpg"},
                    "duration": 242,
                    "link": "https://www.deezer.com/track/1514341902",
                    "isrc": "GBCFB2100677"
                },
                {
                    "title": "Broken", "artist": {"name": "Nobody"}
                }
            ]
        }"#;
        let tracks = parse_deezer(body).unwrap();
        assert_eq!(tracks.len(), 1);
        let track = &tracks[0];
        assert_eq!(track.service, Service::Deezer);
        assert_eq!(track.title, "Rosewood");
        assert_eq!(track.artist, "Bonobo");
        assert_eq!(track.album, "Fragments");
        assert_eq!(track.duration_ms, 242_000);
        assert_eq!(
            track.artwork.as_deref(),
            Some("https://cdn.example/500.jpg")
        );
        assert_eq!(track.url, "https://www.deezer.com/track/1514341902");
        assert_eq!(track.isrc.as_deref(), Some("GBCFB2100677"));
        let error =
            parse_deezer(r#"{"error":{"type":"InvalidQueryException","message":"no data"}}"#)
                .unwrap_err();
        assert!(error.contains("no data"));
    }

    #[test]
    fn youtube_reads_columns_overlay_and_duration() {
        let body = r#"{
            "contents": {
                "tabbedSearchResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "contents": [{
                                                "musicResponsiveListItemRenderer": {
                                                    "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [
                                                        {"url": "https://yt.example/small.jpg"},
                                                        {"url": "https://yt.example/large.jpg"}
                                                    ]}}},
                                                    "overlay": {"musicItemThumbnailOverlayRenderer": {"content": {"musicPlayButtonRenderer": {"playNavigationEndpoint": {"watchEndpoint": {
                                                        "videoId": "lpxz8oxJFcs",
                                                        "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}
                                                    }}}}}},
                                                    "flexColumns": [
                                                        {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Rosewood"}]}}},
                                                        {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
                                                            {"text": "Bonobo"}, {"text": " • "}, {"text": "Fragments"}, {"text": " • "}, {"text": "4:03"}
                                                        ]}}}
                                                    ]
                                                }
                                            }, {
                                                "musicResponsiveListItemRenderer": {
                                                    "overlay": {"musicItemThumbnailOverlayRenderer": {"content": {"musicPlayButtonRenderer": {"playNavigationEndpoint": {"watchEndpoint": {
                                                        "videoId": "videoOnly",
                                                        "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_OMV"}}
                                                    }}}}}},
                                                    "flexColumns": [
                                                        {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Clip"}]}}},
                                                        {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Artist • Album • 3:00"}]}}}
                                                    ]
                                                }
                                            }, {
                                                "musicResponsiveListItemRenderer": {
                                                    "playlistItemData": {"videoId": "fallback01"},
                                                    "flexColumns": [
                                                        {"flexColumnRenderer": {"text": {"runs": [{"text": "Old Shape"}]}}},
                                                        {"flexColumnRenderer": {"text": {"runs": [{"text": "Artist"}, {"text": " • "}, {"text": "Album"}, {"text": " • "}, {"text": "1:02:03"}]}}}
                                                    ]
                                                }
                                            }]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        }"#;
        let tracks = parse_youtube(body).unwrap();
        let names: Vec<_> = tracks
            .iter()
            .map(|track| {
                (
                    track.title.as_str(),
                    track.artist.as_str(),
                    track.album.as_str(),
                    track.url.as_str(),
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                (
                    "Rosewood",
                    "Bonobo",
                    "Fragments",
                    "https://music.youtube.com/watch?v=lpxz8oxJFcs"
                ),
                (
                    "Old Shape",
                    "Artist",
                    "Album",
                    "https://music.youtube.com/watch?v=fallback01"
                ),
            ],
            "non-song videos are skipped and both column shapes parse"
        );
        assert_eq!(tracks[0].duration_ms, 243_000);
        assert_eq!(
            tracks[0].artwork.as_deref(),
            Some("https://yt.example/large.jpg")
        );
        assert_eq!(tracks[1].duration_ms, 3_723_000);
    }

    #[test]
    fn soundcloud_finds_the_public_client_and_reads_tracks() {
        let html = r#"<html><script>window.__sc_hydration = [{"hydratable":"anonymousId","data":"x"},{"hydratable":"apiClient","data":{"id":"QhVEWrrJKvW4uSU5u5EoI0FTXYUGzy5k","isExpiring":true}}];</script></html>"#;
        assert_eq!(
            parse_soundcloud_client_id(html).as_deref(),
            Some("QhVEWrrJKvW4uSU5u5EoI0FTXYUGzy5k")
        );
        assert_eq!(parse_soundcloud_client_id("<html></html>"), None);

        let body = r#"{
            "collection": [
                {
                    "title": "Rosewood",
                    "duration": 242796,
                    "permalink_url": "https://soundcloud.com/bonobo/bonobo-rosewood",
                    "artwork_url": "https://i1.sndcdn.com/artworks-abc-large.png",
                    "user": {"username": "bonobo"},
                    "publisher_metadata": {"artist": "Bonobo", "album_title": "Fragments", "isrc": "GBCFB2100677"}
                },
                {
                    "title": "User Upload",
                    "duration": 180000,
                    "permalink_url": "https://soundcloud.com/someone/upload",
                    "artwork_url": null,
                    "user": {"username": "Someone"}
                },
                {
                    "title": "No Link", "user": {"username": "Nobody"}
                }
            ]
        }"#;
        let tracks = parse_soundcloud_tracks(body).unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].service, Service::SoundCloud);
        assert_eq!(tracks[0].title, "Rosewood");
        assert_eq!(tracks[0].artist, "Bonobo");
        assert_eq!(tracks[0].album, "Fragments");
        assert_eq!(tracks[0].duration_ms, 242_796);
        assert_eq!(
            tracks[0].artwork.as_deref(),
            Some("https://i1.sndcdn.com/artworks-abc-t300x300.png")
        );
        assert_eq!(tracks[0].isrc.as_deref(), Some("GBCFB2100677"));
        assert_eq!(tracks[1].artist, "Someone");
        assert_eq!(tracks[1].album, "");
        assert_eq!(tracks[1].artwork, None);
    }

    #[test]
    fn youtube_artist_runs_join_before_metadata_is_split() {
        let runs: Vec<Value> = serde_json::from_str(
            r#"[
                {"text": "Cool Breeze"},
                {"text": " & "},
                {"text": "The Wilde Empire"},
                {"text": " \u2022 "},
                {"text": "Album Name"},
                {"text": " \u2022 "},
                {"text": "5:04"}
            ]"#,
        )
        .unwrap();
        let parts = youtube_parts(&runs);
        assert_eq!(
            parts,
            ["Cool Breeze & The Wilde Empire", "Album Name", "5:04"]
        );
    }

    #[test]
    fn clock_parsing_rejects_junk() {
        assert_eq!(parse_clock("4:03"), Some(243_000));
        assert_eq!(parse_clock("0:07"), Some(7_000));
        assert_eq!(parse_clock("1:02:03"), Some(3_723_000));
        assert_eq!(parse_clock("Bonobo"), None);
        assert_eq!(parse_clock("4:aa"), None);
        assert_eq!(parse_clock("4"), None);
    }

    #[test]
    fn amazon_opens_a_search_url() {
        assert_eq!(
            amazon_search_url("rosewood bonobo"),
            "https://music.amazon.com/search/rosewood%20bonobo"
        );
        assert_eq!(
            amazon_search_url(" Björk "),
            "https://music.amazon.com/search/Bj%C3%B6rk"
        );
    }
}
