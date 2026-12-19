//! Discord Rich Presence over its local IPC socket.
//!
//! Discord's desktop client listens on a named pipe on Windows and a Unix
//! socket elsewhere. A worker thread owns that connection, so a slow or
//! missing Discord never blocks a frame. The presence is best effort: no
//! Discord, no error, no interface change.

use std::io::{self, Read, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::i18n::{Locale, gettext};

/// Public client id of the generic "Music" Discord application. An
/// application id is not a secret. The activity names itself fastify++, and a
/// registered application can be chosen with `FASTIFYPP_DISCORD_CLIENT_ID`.
const DEFAULT_CLIENT_ID: &str = "1301849203378622545";
/// The fastify++ logo shown on the card as its small image.
const LOGO_URL: &str = "https://cdn.jsdelivr.net/gh/diquu/fastifypp@main/assets/logo.png";
/// Where the "Get fastify++" button goes.
const GET_URL: &str = "https://github.com/diquu/fastifypp/releases/latest";
const RECONNECT: Duration = Duration::from_secs(5);
/// A position jump larger than this is a seek, not playback moving on.
const SEEK_MS: u32 = 2_000;

/// What the playing song contributes to Discord's card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub uri: String,
    pub title: String,
    pub artists: String,
    pub album: String,
    pub art_url: Option<String>,
    pub duration_ms: u32,
    pub playing: bool,
}

#[derive(Clone, Debug)]
struct Update {
    track: Option<Track>,
    position_ms: u32,
    at: Instant,
    locale: Locale,
}

impl Update {
    /// Where playback is now, including the time since the snapshot was taken.
    fn position(&self, now: Instant) -> u32 {
        let Some(track) = &self.track else {
            return 0;
        };
        let position = if track.playing {
            let elapsed = now
                .duration_since(self.at)
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            self.position_ms.saturating_add(elapsed)
        } else {
            self.position_ms
        };
        if track.duration_ms > 0 {
            position.min(track.duration_ms)
        } else {
            position
        }
    }
}

struct Last {
    track: Track,
    position_ms: u32,
    at: Instant,
    locale: Locale,
}

/// The app's handle to the worker. Dropping it closes the channel, and the
/// worker exits after its next wait.
pub struct Presence {
    tx: Sender<Update>,
    last: Mutex<Option<Last>>,
}

impl Presence {
    /// Starts the worker unless `FASTIFYPP_DISCORD_RPC` turns it off.
    pub fn start() -> Option<Self> {
        if matches!(
            std::env::var("FASTIFYPP_DISCORD_RPC").as_deref(),
            Ok("0" | "false" | "off" | "no")
        ) {
            return None;
        }
        let client_id = client_id();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("discord-rich-presence".into())
            .spawn(move || run(client_id, rx))
            .ok()?;
        Some(Self {
            tx,
            last: Mutex::new(None),
        })
    }

    /// Sends the current song, or clears the card when `track` is `None`.
    /// Ordinary playback moving on is left to Discord's timestamp; a seek, a
    /// new song or a different interface language sends again.
    pub fn update(&self, locale: Locale, track: Option<Track>, position_ms: u32) {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        match track {
            Some(track) => {
                let changed = last.as_ref().is_none_or(|last| {
                    last.track != track || last.locale != locale || seeked(last, position_ms, now)
                });
                if !changed {
                    return;
                }
                *last = Some(Last {
                    track: track.clone(),
                    position_ms,
                    at: now,
                    locale,
                });
                let _ = self.tx.send(Update {
                    track: Some(track),
                    position_ms,
                    at: now,
                    locale,
                });
            }
            None => {
                if last.is_none() {
                    return;
                }
                *last = None;
                let _ = self.tx.send(Update {
                    track: None,
                    position_ms: 0,
                    at: now,
                    locale,
                });
            }
        }
    }
}

fn seeked(last: &Last, position_ms: u32, now: Instant) -> bool {
    // A zero is an unknown position, not a jump back to the start.
    if position_ms == 0 || last.position_ms == 0 {
        return false;
    }
    let elapsed = if last.track.playing {
        now.duration_since(last.at)
            .as_millis()
            .min(u128::from(u32::MAX)) as u32
    } else {
        0
    };
    let expected = last.position_ms.saturating_add(elapsed);
    position_ms.abs_diff(expected) > SEEK_MS
}

fn client_id() -> String {
    std::env::var("FASTIFYPP_DISCORD_CLIENT_ID")
        .ok()
        .map(|id| id.trim().to_string())
        .filter(|id| valid_client_id(id))
        .unwrap_or_else(|| DEFAULT_CLIENT_ID.to_string())
}

fn valid_client_id(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())
}

fn run(client_id: String, updates: Receiver<Update>) {
    let mut connection: Option<Connection> = None;
    let mut last: Option<Update> = None;
    loop {
        match updates.recv_timeout(RECONNECT) {
            Ok(update) => {
                last = Some(update);
                send_last(&mut connection, &client_id, last.as_ref());
            }
            Err(RecvTimeoutError::Timeout) => {
                // Discord may have started after fastify++: try again, and
                // restore the card if it has.
                if connection.is_none() {
                    send_last(&mut connection, &client_id, last.as_ref());
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn send_last(connection: &mut Option<Connection>, client_id: &str, update: Option<&Update>) {
    if connection.is_none() {
        *connection = Connection::open(client_id);
    }
    let Some(update) = update else {
        return;
    };
    let failed = connection
        .as_mut()
        .is_some_and(|connection| connection.send(update).is_err());
    if failed {
        *connection = None;
    }
}

struct Connection {
    stream: Box<dyn ReadWrite>,
}

impl Connection {
    fn open(client_id: &str) -> Option<Self> {
        for index in 0..10 {
            let Some(mut stream) = connect(index) else {
                continue;
            };
            let handshake = serde_json::json!({ "v": 1, "client_id": client_id });
            if write_frame(&mut *stream, 0, &handshake).is_ok() {
                return Some(Self { stream });
            }
        }
        None
    }

    fn send(&mut self, update: &Update) -> io::Result<()> {
        let pid = std::process::id();
        let payload = match &update.track {
            Some(track) => serde_json::json!({
                "cmd": "SET_ACTIVITY",
                "args": {
                    "pid": pid,
                    "activity": activity(
                        track,
                        update.position(Instant::now()),
                        now_ms(),
                        update.locale,
                    ),
                },
                "nonce": nonce(),
            }),
            None => serde_json::json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": pid },
                "nonce": nonce(),
            }),
        };
        write_frame(&mut *self.stream, 1, &payload)
    }
}

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

fn write_frame(
    stream: &mut dyn ReadWrite,
    opcode: u32,
    payload: &serde_json::Value,
) -> io::Result<()> {
    let bytes = serde_json::to_vec(payload).map_err(io::Error::other)?;
    stream.write_all(&opcode.to_le_bytes())?;
    stream.write_all(&(bytes.len() as u32).to_le_bytes())?;
    stream.write_all(&bytes)?;
    stream.flush()
}

#[cfg(windows)]
fn connect(index: u32) -> Option<Box<dyn ReadWrite>> {
    let path = format!(r"\\.\pipe\discord-ipc-{index}");
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .ok()
        .map(|file| Box::new(file) as Box<dyn ReadWrite>)
}

#[cfg(unix)]
fn connect(index: u32) -> Option<Box<dyn ReadWrite>> {
    let name = format!("discord-ipc-{index}");
    let mut paths = Vec::new();
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = std::path::PathBuf::from(dir);
        paths.push(dir.join(&name));
        paths.push(dir.join("app/com.discordapp.Discord").join(&name));
        paths.push(dir.join("snap.discord").join(&name));
    }
    if let Some(dir) = std::env::var_os("TMPDIR") {
        paths.push(std::path::PathBuf::from(dir).join(&name));
    }
    paths.push(std::path::PathBuf::from("/tmp").join(&name));
    for path in paths {
        if let Ok(stream) = std::os::unix::net::UnixStream::connect(path) {
            return Some(Box::new(stream));
        }
    }
    None
}

#[cfg(not(any(windows, unix)))]
fn connect(_index: u32) -> Option<Box<dyn ReadWrite>> {
    None
}

fn activity(track: &Track, position_ms: u32, now_ms: i64, locale: Locale) -> serde_json::Value {
    let mut activity = serde_json::json!({
        "type": 2,
        "name": gettext(locale, "music with fastify++"),
        "details": clip(&track.title, 128),
        "state": clip(&track.artists, 128),
        "instance": false,
    });
    let mut assets = serde_json::Map::new();
    if let Some(art) = track
        .art_url
        .as_deref()
        .filter(|url| url.starts_with("https://"))
    {
        assets.insert(
            "large_image".into(),
            serde_json::json!(discord_art_url(art)),
        );
        if !track.album.is_empty() {
            assets.insert(
                "large_text".into(),
                serde_json::json!(clip(&track.album, 128)),
            );
        }
    }
    assets.insert("small_image".into(), serde_json::json!(LOGO_URL));
    assets.insert(
        "small_text".into(),
        if track.playing {
            serde_json::json!("fastify++")
        } else {
            serde_json::json!(gettext(locale, "Paused"))
        },
    );
    activity["assets"] = serde_json::Value::Object(assets);
    if track.playing {
        let start = now_ms.saturating_sub(i64::from(position_ms));
        let mut timestamps = serde_json::json!({ "start": start });
        if track.duration_ms > 0 {
            timestamps["end"] = serde_json::json!(start + i64::from(track.duration_ms));
        }
        activity["timestamps"] = timestamps;
    }
    let mut buttons = Vec::new();
    if let Some(url) = spotify_url(&track.uri) {
        buttons.push(serde_json::json!({
            "label": gettext(locale, "Open in Spotify"),
            "url": url,
        }));
    }
    buttons.push(serde_json::json!({
        "label": gettext(locale, "Get fastify++"),
        "url": GET_URL,
    }));
    activity["buttons"] = serde_json::json!(buttons);
    activity
}

/// Spotify serves the same covers from this host, on the Fastly CDN and
/// certificate chain the small jsDelivr logo already loads through. Covers
/// sent as `i.scdn.co` links reach Discord's media proxy as `mp:external/...`
/// assets but can come back blank in the client.
const SPOTIFY_ART_HOST: &str = "image-cdn-fa.spotifycdn.com";

/// Spotify art for Discord's external-asset proxy. Other hosts are left alone.
fn discord_art_url(url: &str) -> String {
    match url.strip_prefix("https://i.scdn.co/") {
        Some(rest) => format!("https://{SPOTIFY_ART_HOST}/{rest}"),
        None => url.to_string(),
    }
}

fn spotify_url(uri: &str) -> Option<String> {
    let (kind, id) = uri.strip_prefix("spotify:")?.split_once(':')?;
    if id.is_empty() || !matches!(kind, "track" | "episode") {
        return None;
    }
    Some(format!("https://open.spotify.com/{kind}/{id}"))
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn nonce() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track {
            uri: "spotify:track:abc".into(),
            title: "Song".into(),
            artists: "Artist".into(),
            album: "Album".into(),
            art_url: Some("https://example.com/cover.jpg".into()),
            duration_ms: 180_000,
            playing: true,
        }
    }

    #[test]
    fn a_playing_song_is_a_listening_card_with_progress_and_a_link() {
        let card = activity(&track(), 30_000, 1_700_000_000_000, Locale::English);
        assert_eq!(card["type"], 2);
        assert_eq!(card["name"], "music with fastify++");
        assert_eq!(card["details"], "Song");
        assert_eq!(card["state"], "Artist");
        assert_eq!(
            card["assets"]["large_image"],
            "https://example.com/cover.jpg"
        );
        assert_eq!(card["assets"]["large_text"], "Album");
        assert_eq!(card["assets"]["small_image"], LOGO_URL);
        assert_eq!(card["assets"]["small_text"], "fastify++");
        assert_eq!(card["timestamps"]["start"], 1_699_999_970_000_i64);
        assert_eq!(card["timestamps"]["end"], 1_699_999_970_000_i64 + 180_000);
        assert_eq!(card["buttons"][0]["label"], "Open in Spotify");
        assert_eq!(
            card["buttons"][0]["url"],
            "https://open.spotify.com/track/abc"
        );
        assert_eq!(card["buttons"][1]["label"], "Get fastify++");
        assert_eq!(card["buttons"][1]["url"], GET_URL);
    }

    #[test]
    fn spotify_art_uses_the_image_host_discord_fetches() {
        let mut track = track();
        track.art_url =
            Some("https://i.scdn.co/image/ab67616d0000b273308fa2daca7957cc1651faad".into());
        let card = activity(&track, 30_000, 1_700_000_000_000, Locale::English);
        assert_eq!(
            card["assets"]["large_image"],
            "https://image-cdn-fa.spotifycdn.com/image/ab67616d0000b273308fa2daca7957cc1651faad"
        );
        assert_eq!(
            discord_art_url("https://i.scdn.co/image/abc?size=large"),
            "https://image-cdn-fa.spotifycdn.com/image/abc?size=large"
        );
        assert_eq!(
            discord_art_url("https://image-cdn-ak.spotifycdn.com/image/abc"),
            "https://image-cdn-ak.spotifycdn.com/image/abc"
        );
        assert_eq!(
            discord_art_url("https://i.scdn.co.evil.example/image/abc"),
            "https://i.scdn.co.evil.example/image/abc"
        );
    }

    #[test]
    fn a_paused_song_has_no_progress_and_names_the_pause() {
        let mut track = track();
        track.playing = false;
        let card = activity(&track, 30_000, 1_700_000_000_000, Locale::English);
        assert!(card.get("timestamps").is_none());
        assert_eq!(card["assets"]["small_text"], "Paused");
        assert_eq!(card["assets"]["small_image"], LOGO_URL);
    }

    #[test]
    fn the_card_follows_the_interface_language() {
        let card = activity(&track(), 30_000, 1_700_000_000_000, Locale::Spanish);
        assert_eq!(
            card["name"],
            gettext(Locale::Spanish, "music with fastify++").as_ref()
        );
        assert_eq!(
            card["buttons"][0]["label"],
            gettext(Locale::Spanish, "Open in Spotify").as_ref()
        );
        assert_eq!(
            card["buttons"][1]["label"],
            gettext(Locale::Spanish, "Get fastify++").as_ref()
        );
        let mut paused = track();
        paused.playing = false;
        let card = activity(&paused, 30_000, 1_700_000_000_000, Locale::Spanish);
        assert_eq!(
            card["assets"]["small_text"],
            gettext(Locale::Spanish, "Paused").as_ref()
        );
    }

    #[test]
    fn a_language_change_sends_the_same_song_again() {
        let (tx, rx) = mpsc::channel();
        let presence = Presence {
            tx,
            last: Mutex::new(None),
        };
        presence.update(Locale::English, Some(track()), 10_000);
        assert_eq!(rx.try_recv().unwrap().locale, Locale::English);
        presence.update(Locale::English, Some(track()), 10_000);
        assert!(rx.try_recv().is_err());
        presence.update(Locale::Spanish, Some(track()), 10_000);
        assert_eq!(rx.try_recv().unwrap().locale, Locale::Spanish);
    }

    #[test]
    fn a_seek_sends_again_but_ordinary_playback_does_not() {
        let last = Last {
            track: track(),
            position_ms: 10_000,
            at: Instant::now() - Duration::from_secs(1),
            locale: Locale::English,
        };
        assert!(!seeked(&last, 11_000, Instant::now()));
        assert!(seeked(&last, 40_000, Instant::now()));
        // An unknown position is not a jump back to the start.
        assert!(!seeked(&last, 0, Instant::now()));
    }

    #[test]
    fn frame_headers_are_little_endian_opcode_and_length() {
        let mut stream = std::io::Cursor::new(Vec::new());
        write_frame(&mut stream, 1, &serde_json::json!({ "a": 1 })).unwrap();
        let bytes = stream.into_inner();
        assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), 1);
        let len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert_eq!(len, bytes.len() - 8);
        assert_eq!(&bytes[8..], br#"{"a":1}"#);
    }

    #[test]
    fn only_digit_client_ids_are_used() {
        assert!(valid_client_id(DEFAULT_CLIENT_ID));
        assert!(!valid_client_id(""));
        assert!(!valid_client_id("not-a-client-id"));
        assert!(!valid_client_id("123"));
    }

    #[test]
    fn local_files_and_other_contexts_have_no_spotify_link() {
        assert_eq!(
            spotify_url("spotify:episode:abc").as_deref(),
            Some("https://open.spotify.com/episode/abc")
        );
        assert_eq!(spotify_url("spotify:local:a:b:1"), None);
        assert_eq!(spotify_url("spotify:playlist:abc"), None);
    }
}
