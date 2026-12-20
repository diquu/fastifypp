//! Local play history.
//!
//! Spotify does not record playback from librespot clients. fastify++ stores
//! local plays in an append-only JSON Lines log and merges the newest with
//! `/me/player/recently-played`, which covers other devices. A track counts
//! only after enough listening time, so skips do not fill the history.
//!
//! The log is kept whole on disk; only the newest few hundred plays stay in
//! memory for Recently played. Statistics, the History page, and exports
//! stream the file instead of loading every play into memory.

use std::collections::{HashMap, VecDeque};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use crate::api::models::{Album, Image, PlayHistory, Track};

/// A play counts after 30 seconds, or halfway through a shorter track.
const COUNTS_AFTER: Duration = Duration::from_secs(30);

/// How many recent plays stay in memory for Recently played.
const KEPT: usize = 500;

/// A play made here and a play of the same song Spotify reports within this
/// many seconds of it are the same play. Spotify dates a play at its end, so
/// its report may also come later by up to the song's length.
const SAME_PLAY: i64 = 60;

/// How many bytes the backward reader takes from the log at a time.
const PAGE_CHUNK: u64 = 64 * 1024;

/// When a song has been listened to long enough to count.
pub fn counts_after(duration_ms: u32) -> std::time::Duration {
    let half = std::time::Duration::from_millis(u64::from(duration_ms) / 2);
    COUNTS_AFTER
        .min(half)
        .max(std::time::Duration::from_secs(1))
}

/// The plays made here: the newest few hundred in memory, the whole log on
/// disk. Pending appends and clears are handed to a writer thread by `save`.
pub struct History {
    /// The newest plays, newest first, for Recently played and the session.
    plays: Vec<PlayHistory>,
    /// Every play in the log, oldest entries included.
    total: u64,
    /// Bumped on every change so cached statistics and History rows reload.
    revision: u64,
    /// Plays recorded since the last save, oldest first.
    pending: Vec<PlayHistory>,
    /// A clear is waiting to replace the log with nothing (plus newer plays).
    replace_empty: bool,
    /// A failed legacy migration waits to replace the log with `plays`.
    replace_from_recent: bool,
    /// The old `history.json` to remove once a migration replaces the log.
    legacy_to_remove: Option<PathBuf>,
    /// The writer thread, started by the first save.
    io: Option<HistoryIo>,
    /// Set by the writer thread when the last write failed.
    failed: Arc<AtomicBool>,
}

struct HistoryIo {
    sender: Sender<HistoryOp>,
}

enum HistoryOp {
    Replace {
        bytes: Vec<u8>,
        remove: Option<PathBuf>,
    },
    Append(Vec<u8>),
    Flush(Sender<()>),
}

impl Default for History {
    fn default() -> Self {
        Self {
            plays: Vec::new(),
            total: 0,
            revision: 0,
            pending: Vec::new(),
            replace_empty: false,
            replace_from_recent: false,
            legacy_to_remove: None,
            io: None,
            failed: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// Where earlier builds kept the history array, beside the JSON Lines log.
pub fn legacy_path(path: &Path) -> PathBuf {
    if path.extension().and_then(|extension| extension.to_str()) == Some("jsonl") {
        path.with_extension("json")
    } else {
        path.with_file_name("history.json")
    }
}

fn parse_line(line: &[u8]) -> Option<PlayHistory> {
    let text = std::str::from_utf8(line).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    serde_json::from_str(text).ok()
}

fn push_recent(recent: &mut VecDeque<PlayHistory>, play: PlayHistory) {
    if recent.len() == KEPT {
        recent.pop_front();
    }
    recent.push_back(play);
}

impl History {
    /// Reads the history, or returns an empty history if the file is
    /// unreadable. An old `history.json` array is migrated to the JSON Lines
    /// log on the spot, keeping every play it held.
    pub fn load(path: &Path) -> Self {
        let mut history = Self::default();
        if path.exists() {
            let Ok(file) = std::fs::File::open(path) else {
                return history;
            };
            let mut recent = VecDeque::new();
            for line in BufReader::new(file).split(b'\n').map_while(Result::ok) {
                if let Some(play) = parse_line(&line) {
                    history.total += 1;
                    push_recent(&mut recent, play);
                }
            }
            history.plays = recent.into_iter().rev().collect();
            return history;
        }
        let legacy = legacy_path(path);
        let Ok(text) = std::fs::read_to_string(&legacy) else {
            return history;
        };
        let Ok(plays) = serde_json::from_str::<Vec<PlayHistory>>(&text) else {
            return history;
        };
        history.total = plays.len() as u64;
        history.plays = plays.into_iter().take(KEPT).collect();
        let bytes = serialize_oldest_first(history.plays.iter().rev());
        match fastframe_file::write_private(path, &bytes) {
            Ok(()) => {
                if let Err(error) = std::fs::remove_file(&legacy)
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    log::warn!("could not remove the old history file: {error}");
                }
            }
            Err(error) => {
                log::warn!("could not migrate the play history: {error}");
                history.replace_from_recent = true;
                history.legacy_to_remove = Some(legacy);
            }
        }
        history.revision = 1;
        history
    }

    /// The newest plays, newest first, as recently played uses them.
    pub fn plays(&self) -> &[PlayHistory] {
        &self.plays
    }

    /// Every play in the log, including the ones no longer held in memory.
    pub fn total_plays(&self) -> u64 {
        self.total
    }

    /// Whether `plays()` holds every play, so statistics need not read disk.
    pub fn kept_in_memory(&self) -> bool {
        !self.replace_from_recent && self.total <= KEPT as u64
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Bumped by every record and clear.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the disk may not hold the plays in memory yet.
    pub fn needs_save(&self) -> bool {
        self.replace_empty
            || self.replace_from_recent
            || !self.pending.is_empty()
            || self.failed.load(Ordering::SeqCst)
    }

    fn ensure_io(&mut self, path: &Path) -> bool {
        if self.io.is_some() {
            return true;
        }
        let (sender, receiver) = mpsc::channel();
        let failed = Arc::clone(&self.failed);
        let owned = path.to_path_buf();
        match std::thread::Builder::new()
            .name("history-writer".into())
            .spawn(move || write_history(owned, receiver, failed))
        {
            Ok(_) => {
                self.io = Some(HistoryIo { sender });
                true
            }
            Err(error) => {
                log::error!("could not start the history writer: {error}");
                false
            }
        }
    }

    /// Hands pending appends or a clear to the writer thread. A write that
    /// fails keeps its bytes for the next save or flush to try again.
    pub fn save(&mut self, path: &Path) {
        let failed = self.failed.swap(false, Ordering::SeqCst);
        if !self.needs_save() && !failed {
            return;
        }
        enum Work {
            Replace {
                bytes: Vec<u8>,
                remove: Option<PathBuf>,
            },
            Append(Vec<u8>),
        }
        let work = if self.replace_from_recent {
            let bytes = serialize_oldest_first(self.plays.iter().rev());
            self.replace_from_recent = false;
            self.replace_empty = false;
            self.pending.clear();
            Work::Replace {
                bytes,
                remove: self.legacy_to_remove.take(),
            }
        } else if self.replace_empty {
            let mut bytes = Vec::new();
            for play in self.pending.drain(..) {
                append_line(&mut bytes, &play);
            }
            self.replace_empty = false;
            Work::Replace {
                bytes,
                remove: self.legacy_to_remove.take(),
            }
        } else {
            let mut bytes = Vec::new();
            for play in self.pending.drain(..) {
                append_line(&mut bytes, &play);
            }
            if bytes.is_empty() && !failed {
                return;
            }
            Work::Append(bytes)
        };
        if !self.ensure_io(path) {
            match work {
                Work::Replace { bytes, remove } => {
                    if replace_file(path, &bytes) {
                        if let Some(remove) = remove {
                            let _ = std::fs::remove_file(remove);
                        }
                    } else {
                        self.failed.store(true, Ordering::SeqCst);
                    }
                }
                Work::Append(bytes) => {
                    if !bytes.is_empty() && !append_bytes(path, &bytes) {
                        self.failed.store(true, Ordering::SeqCst);
                    }
                }
            }
            return;
        }
        let sender = &self.io.as_ref().expect("writer started").sender;
        let op = match work {
            Work::Replace { bytes, remove } => HistoryOp::Replace { bytes, remove },
            Work::Append(bytes) => HistoryOp::Append(bytes),
        };
        let _ = sender.send(op);
    }

    /// Waits up to `timeout` for writes handed over so far to finish.
    pub fn flush(&self, timeout: Duration) -> bool {
        let Some(io) = &self.io else {
            return true;
        };
        let (reply, answer) = mpsc::channel();
        if io.sender.send(HistoryOp::Flush(reply)).is_err() {
            return false;
        }
        match answer.recv_timeout(timeout) {
            Ok(()) => true,
            Err(_) => {
                log::warn!(
                    "play history writes were still pending after {} ms",
                    timeout.as_millis()
                );
                false
            }
        }
    }

    /// Writes down that `track` was played at `at`, newest first.
    pub fn record(&mut self, track: Track, at: jiff::Timestamp) {
        let play = PlayHistory {
            track,
            played_at: Some(at.to_string()),
            context: None,
        };
        self.plays.insert(0, play.clone());
        self.plays.truncate(KEPT);
        self.total += 1;
        if !self.replace_from_recent {
            self.pending.push(play);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        if self.total == 0 && self.plays.is_empty() && !self.replace_from_recent {
            return;
        }
        self.plays.clear();
        self.total = 0;
        self.pending.clear();
        self.replace_empty = true;
        self.replace_from_recent = false;
        self.revision = self.revision.wrapping_add(1);
    }
}

fn append_line(bytes: &mut Vec<u8>, play: &PlayHistory) {
    if let Ok(line) = serde_json::to_string(play) {
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
    }
}

fn serialize_oldest_first<'a>(plays: impl Iterator<Item = &'a PlayHistory>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for play in plays {
        append_line(&mut bytes, play);
    }
    bytes
}

fn replace_file(path: &Path, bytes: &[u8]) -> bool {
    match fastframe_file::write_private(path, bytes) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("could not write the play history: {error}");
            false
        }
    }
}

fn append_bytes(path: &Path, bytes: &[u8]) -> bool {
    let result = (|| -> std::io::Result<()> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut options = OpenOptions::new();
        options.create(true).append(true).read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        let length = file.metadata()?.len();
        let mut prefix_newline = false;
        if length > 0 {
            file.seek(SeekFrom::Start(length - 1))?;
            let mut last = [0_u8; 1];
            file.read_exact(&mut last)?;
            prefix_newline = last[0] != b'\n';
        }
        // Append mode writes at the end whatever the read cursor did.
        if prefix_newline {
            file.write_all(b"\n")?;
        }
        file.write_all(bytes)?;
        file.sync_data()
    })();
    match result {
        Ok(()) => true,
        Err(error) => {
            log::warn!("could not append to the play history: {error}");
            false
        }
    }
}

fn write_history(path: PathBuf, receiver: Receiver<HistoryOp>, failed: Arc<AtomicBool>) {
    let mut pending_replace: Option<(Vec<u8>, Option<PathBuf>)> = None;
    let mut unsent_append: Vec<u8> = Vec::new();
    let mut flush_waiters: Vec<Sender<()>> = Vec::new();
    loop {
        let op = match receiver.recv_timeout(if flush_waiters.is_empty() {
            Duration::from_millis(250)
        } else {
            Duration::ZERO
        }) {
            Ok(op) => Some(op),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let mut ack_now = false;
        match op {
            Some(HistoryOp::Replace { bytes, remove }) => {
                if let Some((held, _)) = pending_replace.take() {
                    let mut merged = held;
                    merged.extend_from_slice(&bytes);
                    pending_replace = Some((merged, remove));
                } else {
                    pending_replace = Some((bytes, remove));
                }
                unsent_append.clear();
            }
            Some(HistoryOp::Append(bytes)) => {
                if let Some((held, _)) = pending_replace.as_mut() {
                    held.extend_from_slice(&bytes);
                } else if bytes.is_empty() {
                    // Only a retry trigger.
                } else if unsent_append.is_empty() {
                    unsent_append = bytes;
                } else {
                    unsent_append.extend_from_slice(&bytes);
                }
            }
            Some(HistoryOp::Flush(reply)) => {
                flush_waiters.push(reply);
                ack_now = true;
            }
            None => {}
        }
        // Work through queued operations before writing, merging bursts.
        if !ack_now {
            while let Ok(op) = receiver.try_recv() {
                match op {
                    HistoryOp::Replace { bytes, remove } => {
                        if let Some((held, _)) = pending_replace.take() {
                            let mut merged = held;
                            merged.extend_from_slice(&bytes);
                            pending_replace = Some((merged, remove));
                        } else {
                            pending_replace = Some((bytes, remove));
                        }
                        unsent_append.clear();
                    }
                    HistoryOp::Append(bytes) => {
                        if let Some((held, _)) = pending_replace.as_mut() {
                            held.extend_from_slice(&bytes);
                        } else if !bytes.is_empty() {
                            unsent_append.extend_from_slice(&bytes);
                        }
                    }
                    HistoryOp::Flush(reply) => {
                        flush_waiters.push(reply);
                        ack_now = true;
                    }
                }
            }
        }
        let mut ok = true;
        if let Some((bytes, remove)) = pending_replace.take() {
            if replace_file(&path, &bytes) {
                if let Some(remove) = remove {
                    match std::fs::remove_file(remove) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => log::warn!("could not remove the old history file: {error}"),
                    }
                }
            } else {
                pending_replace = Some((bytes, remove));
                ok = false;
            }
        }
        if ok && !unsent_append.is_empty() {
            if append_bytes(&path, &unsent_append) {
                unsent_append.clear();
            } else {
                ok = false;
            }
        }
        if ok {
            failed.store(false, Ordering::SeqCst);
        } else {
            failed.store(true, Ordering::SeqCst);
        }
        if ack_now {
            for waiter in flush_waiters.drain(..) {
                let _ = waiter.send(());
            }
        }
    }
    for waiter in flush_waiters {
        let _ = waiter.send(());
    }
}

/// Which file format a history export uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Csv,
    Json,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    pub fn filter_name(self) -> &'static str {
        match self {
            Self::Csv => "CSV table",
            Self::Json => "JSON",
        }
    }
}

fn csv_field(out: &mut String, value: &str) {
    if value.contains([',', '"', '\n', '\r']) {
        out.push('"');
        for character in value.chars() {
            if character == '"' {
                out.push('"');
            }
            out.push(character);
        }
        out.push('"');
    } else {
        out.push_str(value);
    }
}

/// Writes every play as CSV rows, oldest first, streaming from the log.
pub fn export_csv(path: &Path, writer: &mut impl std::io::Write) -> std::io::Result<()> {
    writer.write_all(
        b"played_at,track_uri,track_name,artists,album,album_id,duration_ms,context_type,context_uri\n",
    )?;
    let mut failed = None;
    for_each_play(path, |play| {
        if failed.is_some() {
            return;
        }
        let album = play.track.album.as_ref();
        let fields = [
            play.played_at.as_deref().unwrap_or(""),
            play.track.uri.as_str(),
            play.track.name.as_str(),
            &play.track.artist_names(),
            album.map_or("", |album| album.name.as_str()),
            album.map_or("", |album| album.id.as_str()),
            &play.track.duration_ms.to_string(),
            play.context
                .as_ref()
                .map_or("", |context| context.kind.as_str()),
            play.context
                .as_ref()
                .map_or("", |context| context.uri.as_str()),
        ];
        let mut row = String::new();
        for (index, field) in fields.iter().enumerate() {
            if index > 0 {
                row.push(',');
            }
            csv_field(&mut row, field);
        }
        row.push('\n');
        if let Err(error) = writer.write_all(row.as_bytes()) {
            failed = Some(error);
        }
    });
    match failed {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Writes every play as one JSON array, oldest first, streaming from the log.
pub fn export_json(path: &Path, writer: &mut impl std::io::Write) -> std::io::Result<()> {
    writer.write_all(b"[\n")?;
    let mut failed: Option<std::io::Error> = None;
    let mut first = true;
    for_each_play(path, |play| {
        if failed.is_some() {
            return;
        }
        let result = (|| -> std::io::Result<()> {
            if !first {
                writer.write_all(b",\n")?;
            }
            let line = serde_json::to_vec(play).map_err(std::io::Error::other)?;
            writer.write_all(&line)
        })();
        if let Err(error) = result {
            failed = Some(error);
        }
        first = false;
    });
    if let Some(error) = failed {
        return Err(error);
    }
    writer.write_all(b"\n]\n")
}

/// Visits every play in the log, oldest first, without holding the whole file
/// in memory. Falls back to an unmigrated `history.json` array when the log
/// does not exist yet.
pub fn for_each_play(path: &Path, mut visit: impl FnMut(&PlayHistory)) {
    if path.exists() {
        let Ok(file) = std::fs::File::open(path) else {
            return;
        };
        for line in BufReader::new(file).split(b'\n').map_while(Result::ok) {
            if let Some(play) = parse_line(&line) {
                visit(&play);
            }
        }
        return;
    }
    let Ok(text) = std::fs::read_to_string(legacy_path(path)) else {
        return;
    };
    let Ok(plays) = serde_json::from_str::<Vec<PlayHistory>>(&text) else {
        return;
    };
    for play in plays.iter().rev() {
        visit(play);
    }
}

/// Reads one page of plays newest first, reading the log backwards so a long
/// history costs only the bytes the page needs.
pub fn page(path: &Path, skip: usize, limit: usize) -> Vec<PlayHistory> {
    if limit == 0 {
        return Vec::new();
    }
    if !path.exists() {
        let Ok(text) = std::fs::read_to_string(legacy_path(path)) else {
            return Vec::new();
        };
        return serde_json::from_str::<Vec<PlayHistory>>(&text)
            .unwrap_or_default()
            .into_iter()
            .skip(skip)
            .take(limit)
            .collect();
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(length) = file.metadata().map(|metadata| metadata.len()) else {
        return Vec::new();
    };
    let mut position = length;
    let mut carry: Vec<u8> = Vec::new();
    let mut skipped = 0_usize;
    let mut out = Vec::new();
    while position > 0 && out.len() < limit {
        let start = position.saturating_sub(PAGE_CHUNK);
        let mut chunk = vec![0_u8; (position - start) as usize];
        if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut chunk).is_err() {
            break;
        }
        position = start;
        chunk.extend_from_slice(&carry);
        let mut end = chunk.len();
        while let Some(newline) = chunk[..end].iter().rposition(|byte| *byte == b'\n') {
            let line = &chunk[newline + 1..end];
            end = newline;
            if let Some(play) = parse_line(line) {
                if skipped < skip {
                    skipped += 1;
                } else {
                    out.push(play);
                    if out.len() == limit {
                        return out;
                    }
                }
            }
        }
        carry = chunk[..end].to_vec();
    }
    if position == 0
        && !carry.is_empty()
        && let Some(play) = parse_line(&carry)
    {
        if skipped < skip {
            skipped += 1;
        } else {
            out.push(play);
        }
    }
    let _ = skipped;
    out
}

/// Converts the playing track into a history record.
pub fn played_track(now: &crate::app::NowPlaying) -> Track {
    Track {
        id: now.id.clone(),
        name: now.title.clone(),
        uri: now.uri.clone(),
        duration_ms: now.duration_ms,
        artists: now.artists.clone(),
        album: Some(Album {
            id: now.album_id.clone().unwrap_or_default(),
            name: now.album_name.clone(),
            images: now
                .art_url
                .as_deref()
                .or(now.art_small.as_deref())
                .map(|url| {
                    vec![Image {
                        url: url.to_string(),
                        width: None,
                        height: None,
                    }]
                })
                .unwrap_or_default(),
            ..Album::default()
        }),
        ..Track::default()
    }
}

/// Merges local and Spotify history, newest first.
///
/// A play Spotify reports within the duplicate window of one made here is
/// that same play, and is shown once. Plays from one source are never
/// merged with each other: each is its own listen, however close together
/// they start. Entries without a timestamp sort to the end.
pub fn merged(local: &[PlayHistory], remote: &[PlayHistory]) -> Vec<PlayHistory> {
    let time = |play: &PlayHistory| {
        play.played_at
            .as_deref()
            .and_then(|at| at.parse::<jiff::Timestamp>().ok())
            .map(|at| at.as_second())
    };
    // The plays made here that no report from Spotify has matched yet.
    let mut unmatched: HashMap<&str, Vec<i64>> = HashMap::new();
    let mut out: Vec<(Option<i64>, PlayHistory)> = Vec::new();
    for play in local {
        let at = time(play);
        if let Some(at) = at {
            unmatched
                .entry(play.track.uri.as_str())
                .or_default()
                .push(at);
        }
        out.push((at, play.clone()));
    }
    // Each play made here stands for at most one report. Taken oldest
    // first, a report goes to the earliest play made here it can be, so a
    // song played back to back pairs up in order.
    let mut reports: Vec<_> = remote.iter().map(|play| (time(play), play)).collect();
    reports.sort_by_key(|&(at, _)| at);
    for (at, play) in reports {
        // Spotify dates a play when it ends, fastify++ when it counts, so a
        // report can follow the play made here by up to the song's length.
        let lag = i64::from(play.track.duration_ms / 1000) + SAME_PLAY;
        if let Some(at) = at
            && let Some(times) = unmatched.get_mut(play.track.uri.as_str())
            && let Some(earliest) = times
                .iter()
                .enumerate()
                .filter(|&(_, &held)| (-SAME_PLAY..=lag).contains(&(at - held)))
                .min_by_key(|&(_, &held)| held)
                .map(|(index, _)| index)
        {
            times.swap_remove(earliest);
            continue;
        }
        out.push((at, play.clone()));
    }
    out.sort_by(|a, b| match (a.0, b.0) {
        (Some(a), Some(b)) => b.cmp(&a),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    out.into_iter().map(|(_, play)| play).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(uri: &str, at: &str) -> PlayHistory {
        PlayHistory {
            track: Track {
                uri: uri.to_string(),
                ..Track::default()
            },
            played_at: Some(at.to_string()),
            context: None,
        }
    }

    fn song(uri: &str, at: &str, seconds: u32) -> PlayHistory {
        let mut heard = play(uri, at);
        heard.track.duration_ms = seconds * 1000;
        heard
    }

    /// A play counts after 30 seconds or halfway through a shorter track.
    #[test]
    fn a_song_counts_after_half_a_minute_or_half_of_it() {
        assert_eq!(counts_after(240_000).as_secs(), 30, "a four minute song");
        assert_eq!(counts_after(40_000).as_secs(), 20, "a forty second song");
        // Always require at least one second.
        assert!(counts_after(0) >= std::time::Duration::from_secs(1));
    }

    /// A counted play is not added again on later frames.
    #[test]
    fn counting_never_overflows_however_long_a_song_runs() {
        let threshold = counts_after(240_000);
        let mut listened = std::time::Duration::ZERO;
        let mut recorded = 0;
        // Continue for an hour after crossing the threshold.
        for _ in 0..3_600 {
            listened += std::time::Duration::from_secs(1);
            if recorded == 0 && listened >= threshold {
                recorded += 1;
            }
        }
        assert_eq!(recorded, 1, "written down once, and it did not panic");
    }

    /// Both sources are sorted together, newest first.
    #[test]
    fn the_two_histories_interleave_by_time() {
        let local = vec![
            play("spotify:track:here-late", "2026-09-01T15:00:00Z"),
            play("spotify:track:here-early", "2026-09-01T09:00:00Z"),
        ];
        let remote = vec![play("spotify:track:phone", "2026-09-01T12:00:00Z")];
        let rows = merged(&local, &remote);
        let uris: Vec<&str> = rows.iter().map(|play| play.track.uri.as_str()).collect();
        assert_eq!(
            uris,
            vec![
                "spotify:track:here-late",
                "spotify:track:phone",
                "spotify:track:here-early"
            ]
        );
    }

    /// Separate plays of the same track remain separate rows.
    #[test]
    fn the_same_song_played_twice_is_two_rows() {
        let local = vec![
            play("spotify:track:a", "2026-09-01T15:00:00Z"),
            play("spotify:track:a", "2026-09-01T09:00:00Z"),
        ];
        assert_eq!(merged(&local, &[]).len(), 2);
    }

    /// A play reported by both sources appears once.
    #[test]
    fn one_play_seen_twice_is_one_row() {
        let local = vec![play("spotify:track:a", "2026-09-01T15:00:00Z")];
        let remote = vec![play("spotify:track:a", "2026-09-01T15:00:20Z")];
        assert_eq!(merged(&local, &remote).len(), 1, "twenty seconds apart");
        let distant = vec![play("spotify:track:a", "2026-09-01T15:05:00Z")];
        assert_eq!(merged(&local, &distant).len(), 2, "five minutes apart");
    }

    /// Spotify dates a play when it ends, fastify++ half a minute in, when
    /// it counts. A play both report is one row, minutes apart.
    #[test]
    fn a_play_spotify_dates_at_its_end_is_one_row() {
        // Two songs heard on a Sonos, recorded here as they counted.
        let local = vec![
            song("spotify:track:caramelle", "2026-11-02T01:46:09Z", 191),
            song("spotify:track:limitless", "2026-11-02T01:43:42Z", 146),
        ];
        // Spotify reports each as it ended.
        let remote = vec![
            song("spotify:track:caramelle", "2026-11-02T01:48:51Z", 191),
            song("spotify:track:limitless", "2026-11-02T01:45:40Z", 146),
        ];
        assert_eq!(merged(&local, &remote).len(), 2);
        // A song played back to back: the first report is nearer the
        // second play made here, yet belongs to the first.
        let local = vec![
            song("spotify:track:a", "2026-11-02T01:03:50Z", 200),
            song("spotify:track:a", "2026-11-02T01:00:30Z", 200),
        ];
        let remote = vec![
            song("spotify:track:a", "2026-11-02T01:06:40Z", 200),
            song("spotify:track:a", "2026-11-02T01:03:20Z", 200),
        ];
        assert_eq!(merged(&local, &remote).len(), 2, "two plays, each once");
        // Reported long after the song ended, it is another play.
        let later = vec![song("spotify:track:a", "2026-11-02T01:15:00Z", 200)];
        assert_eq!(merged(&local[1..], &later).len(), 2);
    }

    /// Each source reports every play it heard: a short song played twice
    /// in a row is two plays, however close together they start. Only a
    /// play that both sources report becomes one row.
    #[test]
    fn a_short_song_played_twice_by_one_source_is_two_rows() {
        // A forty-second interlude played twice, on another device.
        let remote = vec![
            play("spotify:track:short", "2026-09-01T15:00:40Z"),
            play("spotify:track:short", "2026-09-01T15:00:00Z"),
        ];
        assert_eq!(merged(&[], &remote).len(), 2, "two plays on another device");
        // The same two plays, made here.
        assert_eq!(merged(&remote, &[]).len(), 2, "two plays on this computer");
        // Made here and reported by Spotify as well: two plays, each once.
        let reported = vec![
            play("spotify:track:short", "2026-09-01T15:00:45Z"),
            play("spotify:track:short", "2026-09-01T15:00:05Z"),
        ];
        assert_eq!(merged(&remote, &reported).len(), 2, "each play once");
    }

    /// A play without a timestamp sorts to the end.
    #[test]
    fn a_play_with_no_time_sinks_to_the_end() {
        let mut timeless = play("spotify:track:timeless", "");
        timeless.played_at = None;
        let local = vec![timeless, play("spotify:track:a", "2026-09-01T09:00:00Z")];
        let rows = merged(&local, &[]);
        let uris: Vec<&str> = rows.iter().map(|play| play.track.uri.as_str()).collect();
        assert_eq!(uris, vec!["spotify:track:a", "spotify:track:timeless"]);
    }

    /// The newest play comes first in memory; the whole log stays on disk.
    #[test]
    fn the_newest_play_is_first_and_the_list_is_capped() {
        let mut history = History::default();
        let at: jiff::Timestamp = "2026-09-01T09:00:00Z".parse().unwrap();
        for index in 0..KEPT + 10 {
            history.record(
                Track {
                    uri: format!("spotify:track:{index}"),
                    ..Track::default()
                },
                at,
            );
        }
        assert_eq!(
            history.plays().len(),
            KEPT,
            "only the newest stay in memory"
        );
        assert_eq!(history.total_plays(), (KEPT + 10) as u64);
        assert_eq!(
            history.plays()[0].track.uri,
            format!("spotify:track:{}", KEPT + 9),
            "the newest is first"
        );
    }

    fn temp_history(prefix: &str) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("spotifast-{prefix}-{:016x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.jsonl");
        (dir, path)
    }

    fn track(uri: &str) -> Track {
        Track {
            uri: uri.into(),
            ..Track::default()
        }
    }

    /// Appends reach the log in order, leave no temporary behind, and read
    /// back whole beyond the in-memory cap.
    #[test]
    fn a_saved_history_reads_back_whole() {
        let (dir, path) = temp_history("history");
        let at: jiff::Timestamp = "2026-09-01T09:00:00Z".parse().unwrap();
        let mut history = History::default();
        for index in 0..KEPT + 5 {
            history.record(track(&format!("spotify:track:{index}")), at);
            history.save(&path);
        }
        assert!(history.flush(Duration::from_secs(10)));
        let read = History::load(&path);
        assert_eq!(read.total_plays(), (KEPT + 5) as u64);
        assert_eq!(read.plays().len(), KEPT);
        assert_eq!(
            read.plays()[0].track.uri,
            format!("spotify:track:{}", KEPT + 4)
        );
        assert_eq!(
            read.plays().last().unwrap().track.uri,
            "spotify:track:5",
            "the newest 500 are held for Recently played"
        );
        let first_page = page(&path, 0, 3);
        let uris: Vec<_> = first_page
            .iter()
            .map(|play| play.track.uri.as_str())
            .collect();
        assert_eq!(
            uris,
            [
                format!("spotify:track:{}", KEPT + 4),
                format!("spotify:track:{}", KEPT + 3),
                format!("spotify:track:{}", KEPT + 2),
            ]
        );
        let older = page(&path, 1, 2);
        assert_eq!(older[0].track.uri, format!("spotify:track:{}", KEPT + 3));
        assert!(page(&path, 10_000, 5).is_empty());
        assert!(crate::util::temporary_files(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An old history.json array is moved into the JSON Lines log, keeping
    /// every play and its order.
    #[test]
    fn an_old_history_file_is_migrated_without_losing_plays() {
        let (dir, path) = temp_history("history-migrate");
        let legacy = legacy_path(&path);
        let plays = vec![
            play("spotify:track:new", "2026-09-01T15:00:00Z"),
            play("spotify:track:old", "2026-09-01T09:00:00Z"),
        ];
        std::fs::write(&legacy, serde_json::to_vec(&plays).unwrap()).unwrap();
        let mut history = History::load(&path);
        assert!(path.exists());
        assert!(!legacy.exists());
        assert_eq!(history.total_plays(), 2);
        assert_eq!(history.plays().len(), 2);
        assert_eq!(history.revision(), 1);
        let page = page(&path, 0, 5);
        assert_eq!(page[0].track.uri, "spotify:track:new");
        assert_eq!(page[1].track.uri, "spotify:track:old");
        history.record(
            track("spotify:track:newest"),
            "2026-09-01T16:00:00Z".parse().unwrap(),
        );
        history.save(&path);
        assert!(history.flush(Duration::from_secs(10)));
        let read = History::load(&path);
        assert_eq!(read.total_plays(), 3);
        assert_eq!(read.plays()[0].track.uri, "spotify:track:newest");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Clearing empties the file, and plays recorded afterwards append to it.
    #[test]
    fn clearing_replaces_the_log_and_later_plays_are_kept() {
        let (dir, path) = temp_history("history-clear");
        let at: jiff::Timestamp = "2026-09-01T09:00:00Z".parse().unwrap();
        let mut history = History::default();
        history.record(track("spotify:track:a"), at);
        history.save(&path);
        assert!(history.flush(Duration::from_secs(10)));
        history.clear();
        history.save(&path);
        assert!(history.flush(Duration::from_secs(10)));
        assert_eq!(History::load(&path).total_plays(), 0);
        history.record(track("spotify:track:b"), at);
        history.save(&path);
        assert!(history.flush(Duration::from_secs(10)));
        let read = History::load(&path);
        assert_eq!(read.total_plays(), 1);
        assert_eq!(read.plays()[0].track.uri, "spotify:track:b");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A save that cannot write keeps the plays to write, so the next save
    /// still has them rather than losing the song just recorded.
    #[test]
    fn a_failed_save_keeps_the_history_to_write() {
        let (dir, _) = temp_history("history-fail");
        // A file where the history's folder should be: nothing can be
        // written under it.
        let blocked = dir.join("blocked");
        std::fs::write(&blocked, "").unwrap();
        let path = blocked.join("history.jsonl");
        let mut history = History::default();
        history.record(
            track("spotify:track:a"),
            "2026-09-01T09:00:00Z".parse().unwrap(),
        );
        history.save(&path);
        assert!(history.flush(Duration::from_secs(10)));
        assert!(history.needs_save(), "the failed write is still to be done");

        std::fs::remove_file(&blocked).unwrap();
        std::fs::create_dir_all(&blocked).unwrap();
        history.save(&path);
        assert!(history.flush(Duration::from_secs(10)));
        assert!(!history.needs_save());
        assert_eq!(History::load(&path).total_plays(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The history is readable by its owner only, even when it appends to a
    /// file others could read.
    #[cfg(unix)]
    #[test]
    fn the_history_is_kept_from_other_accounts() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, path) = temp_history("history-private");
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut history = History::default();
        history.record(
            track("spotify:track:a"),
            "2026-09-01T09:00:00Z".parse().unwrap(),
        );
        history.save(&path);
        assert!(history.flush(Duration::from_secs(10)));
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn exports_stream_csv_and_json_from_the_log() {
        let (dir, path) = temp_history("history-export");
        let mut history = History::default();
        let mut first = track("spotify:track:a");
        first.name = "Hello, \"world\"".into();
        first.duration_ms = 61_000;
        first.artists = vec![crate::api::models::ArtistRef {
            name: "One".into(),
            ..Default::default()
        }];
        history.record(first, "2026-09-01T09:00:00Z".parse().unwrap());
        history.record(
            track("spotify:track:b"),
            "2026-09-01T10:00:00Z".parse().unwrap(),
        );
        history.save(&path);
        assert!(history.flush(Duration::from_secs(10)));

        let mut csv = Vec::new();
        export_csv(&path, &mut csv).unwrap();
        let csv = String::from_utf8(csv).unwrap();
        assert!(csv.starts_with("played_at,track_uri,track_name,"));
        assert!(csv.contains(
            "2026-09-01T09:00:00Z,spotify:track:a,\"Hello, \"\"world\"\"\",One,,,61000,,\n"
        ));
        assert!(csv.contains("2026-09-01T10:00:00Z,spotify:track:b,,,,,0,,\n"));

        let mut json = Vec::new();
        export_json(&path, &mut json).unwrap();
        let parsed: Vec<PlayHistory> = serde_json::from_slice(&json).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].track.uri, "spotify:track:a");
        assert_eq!(parsed[1].track.uri, "spotify:track:b");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
