//! Interface preferences remembered outside `settings.json`.
//!
//! `settings.json` holds what the person chose; `prefs.json` holds what the
//! interface remembers for them: recent commands, recent searches, Listen
//! Later and saved Library views. It is safe to delete, and a missing or
//! unreadable file starts from defaults. The app writes it atomically through
//! its [`fastframe_file::Writer`].

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;
/// How many executed commands the palette remembers.
pub const MAX_RECENT_COMMANDS: usize = 8;
/// How many recent searches are kept, matching `Settings::search_history`.
pub const MAX_RECENT_SEARCHES: usize = 12;
/// How many entries Listen Later keeps.
pub const MAX_LISTEN_LATER: usize = 200;
/// How many local tags one Listen Later entry may carry.
pub const MAX_LISTEN_LATER_TAGS: usize = 12;
/// Longest local tag kept, in characters.
pub const MAX_LISTEN_LATER_TAG_CHARS: usize = 24;
/// How many recent notifications the history keeps.
pub const MAX_NOTIFICATIONS: usize = 50;
/// How many saved Library views are kept.
pub const MAX_SAVED_VIEWS: usize = 24;
/// Longest saved view name, so a long name cannot crowd the sidebar.
pub const MAX_VIEW_NAME_CHARS: usize = 40;
/// Longest entry kept, so a damaged file cannot grow without bound.
const MAX_ENTRY_CHARS: usize = 256;
/// Longest URI or artwork address kept.
const MAX_ADDRESS_CHARS: usize = 512;

/// What kind of thing an entry in Listen Later points at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListenLaterKind {
    #[default]
    Track,
    Album,
    Playlist,
}

impl ListenLaterKind {
    pub fn encode(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Playlist => "playlist",
        }
    }

    pub fn decode(text: &str) -> Self {
        match text {
            "album" => Self::Album,
            "playlist" => Self::Playlist,
            _ => Self::Track,
        }
    }
}

/// Where an entry sits in the Listen Later triage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListenLaterState {
    #[default]
    Inbox,
    UpNext,
    Done,
}

impl ListenLaterState {
    pub fn encode(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::UpNext => "up_next",
            Self::Done => "done",
        }
    }

    pub fn decode(text: &str) -> Self {
        match text {
            "up_next" => Self::UpNext,
            "done" => Self::Done,
            _ => Self::Inbox,
        }
    }
}

/// Whether a notification reported something done or something that failed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationKind {
    #[default]
    Info,
    Error,
}

impl NotificationKind {
    pub fn encode(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Error => "error",
        }
    }

    pub fn decode(text: &str) -> Self {
        match text {
            "error" => Self::Error,
            _ => Self::Info,
        }
    }
}

/// Reads unknown kinds as information, so a newer prefs file still loads.
mod notification_kind_text {
    use super::NotificationKind;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        kind: &NotificationKind,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(kind.encode())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<NotificationKind, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(NotificationKind::decode(&text))
    }
}

/// One confirmation or error shown as a toast, kept for the history page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationEntry {
    pub message: String,
    #[serde(with = "notification_kind_text")]
    pub kind: NotificationKind,
    /// Unix milliseconds when it last appeared.
    pub at: i64,
}

/// One song, album or playlist saved to the local Listen Later inbox.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListenLaterEntry {
    pub uri: String,
    pub name: String,
    pub subtitle: String,
    pub image: Option<String>,
    #[serde(with = "listen_later_kind_text")]
    pub kind: ListenLaterKind,
    #[serde(with = "listen_later_state_text")]
    pub state: ListenLaterState,
    pub added_at: i64,
    /// Local tags for searching and filtering the list.
    pub tags: Vec<String>,
}

/// Reads unknown kinds as a song, so a newer prefs file still loads.
mod listen_later_kind_text {
    use super::ListenLaterKind;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        kind: &ListenLaterKind,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(kind.encode())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ListenLaterKind, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(ListenLaterKind::decode(&text))
    }
}

/// Reads unknown states as the inbox, so a newer prefs file still loads.
mod listen_later_state_text {
    use super::ListenLaterState;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        state: &ListenLaterState,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(state.encode())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ListenLaterState, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(ListenLaterState::decode(&text))
    }
}

/// The ownership filter a saved Library view applies to playlists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedViewFilter {
    #[default]
    All,
    ByYou,
    Collaborative,
    /// Playlists holding at least [`LONG_PLAYLIST_TRACKS`] songs.
    Long,
}

/// How many songs make a playlist long for the Long view filter.
pub const LONG_PLAYLIST_TRACKS: u32 = 50;

impl SavedViewFilter {
    pub fn encode(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::ByYou => "by_you",
            Self::Collaborative => "collaborative",
            Self::Long => "long",
        }
    }

    pub fn decode(text: &str) -> Self {
        match text {
            "by_you" => Self::ByYou,
            "collaborative" => Self::Collaborative,
            "long" => Self::Long,
            _ => Self::All,
        }
    }
}

/// The order a saved Library view applies to playlists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedViewSort {
    #[default]
    Name,
    Owner,
    Tracks,
}

impl SavedViewSort {
    pub fn encode(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Owner => "owner",
            Self::Tracks => "tracks",
        }
    }

    pub fn decode(text: &str) -> Self {
        match text {
            "owner" => Self::Owner,
            "tracks" => Self::Tracks,
            _ => Self::Name,
        }
    }
}

/// A named playlist filter and order kept in `prefs.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedLibraryView {
    pub id: String,
    pub name: String,
    #[serde(with = "saved_view_filter_text")]
    pub filter: SavedViewFilter,
    #[serde(with = "saved_view_sort_text")]
    pub sort: SavedViewSort,
}

impl Default for SavedLibraryView {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            filter: SavedViewFilter::All,
            sort: SavedViewSort::Name,
        }
    }
}

mod saved_view_filter_text {
    use super::SavedViewFilter;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        filter: &SavedViewFilter,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(filter.encode())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<SavedViewFilter, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(SavedViewFilter::decode(&text))
    }
}

mod saved_view_sort_text {
    use super::SavedViewSort;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        sort: &SavedViewSort,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(sort.encode())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<SavedViewSort, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(SavedViewSort::decode(&text))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Bumped when the file's meaning changes. Unknown newer files are still
    /// read for the fields this version knows.
    pub version: u32,
    /// Executed palette command IDs, most recent first. Labels are localized,
    /// so the stable ID is what is kept.
    pub recent_commands: Vec<String>,
    /// The search history, mirrored from `settings.json` for the palette's
    /// Recent searches section.
    pub recent_searches: Vec<String>,
    /// The local Listen Later inbox, newest first.
    pub listen_later: Vec<ListenLaterEntry>,
    /// Named playlist filters and orders for the Library sidebar.
    pub saved_views: Vec<SavedLibraryView>,
    /// IDs of saved views pinned in the sidebar.
    pub pinned_views: Vec<String>,
    /// Recent notifications shown as toasts, newest first.
    pub notifications: Vec<NotificationEntry>,
    /// Whether the global shortcuts are registered. On by default;
    /// per-device state, so it lives here and not in `settings.json`.
    pub global_hotkeys: bool,
    /// Custom global shortcuts by action id, stored as canonical key combos.
    /// Missing actions use their defaults. Per-device, like the switch.
    pub global_bindings: BTreeMap<String, String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            version: VERSION,
            recent_commands: Vec::new(),
            recent_searches: Vec::new(),
            listen_later: Vec::new(),
            saved_views: Vec::new(),
            pinned_views: Vec::new(),
            notifications: Vec::new(),
            global_hotkeys: true,
            global_bindings: BTreeMap::new(),
        }
    }
}

impl Prefs {
    /// Reads the preferences at `path`, falling back to defaults when the
    /// file is missing, unreadable or corrupt.
    pub fn load(path: &Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Self::default();
            }
            Err(error) => {
                log::warn!("unable to read preferences at {}: {error}", path.display());
                return Self::default();
            }
        };
        // Notepad and Windows PowerShell may add a byte order mark.
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let mut prefs: Self = match serde_json::from_str(text) {
            Ok(prefs) => prefs,
            Err(error) => {
                log::warn!("preferences at {} are unreadable: {error}", path.display());
                return Self::default();
            }
        };
        prefs.version = VERSION;
        prefs.recent_commands = sanitize(prefs.recent_commands, MAX_RECENT_COMMANDS);
        prefs.recent_searches = sanitize(prefs.recent_searches, MAX_RECENT_SEARCHES);
        prefs.listen_later = sanitize_listen_later(prefs.listen_later);
        prefs.saved_views = sanitize_saved_views(prefs.saved_views);
        prefs.pinned_views = sanitize_pinned_views(prefs.pinned_views, &prefs.saved_views);
        prefs.notifications = sanitize_notifications(prefs.notifications);
        prefs.global_bindings = crate::global_hotkeys::sanitize_bindings(prefs.global_bindings);
        prefs
    }

    /// The preferences as their file holds them.
    pub fn encode(&self) -> Option<String> {
        serde_json::to_string_pretty(self)
            .map_err(|error| log::warn!("unable to encode preferences: {error}"))
            .ok()
    }

    /// Moves `id` to the front of the recent commands. Returns whether the
    /// list changed.
    pub fn remember_command(&mut self, id: &str) -> bool {
        let Some(id) = normalize(id) else {
            return false;
        };
        let before = self.recent_commands.clone();
        self.recent_commands.retain(|entry| entry != &id);
        self.recent_commands.insert(0, id);
        self.recent_commands.truncate(MAX_RECENT_COMMANDS);
        self.recent_commands != before
    }

    /// Replaces the mirrored recent searches with `entries`, cleaned the same
    /// way as [`Self::load`].
    pub fn set_recent_searches(&mut self, entries: impl IntoIterator<Item = String>) {
        self.recent_searches = sanitize(entries.into_iter().collect(), MAX_RECENT_SEARCHES);
    }

    /// Whether Listen Later already holds `uri`, in any triage state.
    pub fn listen_later_contains(&self, uri: &str) -> bool {
        self.listen_later.iter().any(|entry| entry.uri == uri)
    }

    /// Adds or refreshes entries in the Listen Later inbox. An entry already
    /// in the inbox keeps its place and age; one that was up next or done
    /// moves back to the inbox at `now_ms`. Returns whether anything changed.
    pub fn add_to_listen_later(
        &mut self,
        entries: impl IntoIterator<Item = ListenLaterEntry>,
        now_ms: i64,
    ) -> bool {
        let mut changed = false;
        // Reverse so the first entry handed in ends up at the front.
        for entry in entries.into_iter().collect::<Vec<_>>().into_iter().rev() {
            let Some(entry) = sanitize_listen_later_entry(entry) else {
                continue;
            };
            if let Some(position) = self
                .listen_later
                .iter()
                .position(|existing| existing.uri == entry.uri)
            {
                if self.listen_later[position].state == ListenLaterState::Inbox {
                    let existing = &mut self.listen_later[position];
                    let refreshed = existing.name != entry.name
                        || existing.subtitle != entry.subtitle
                        || existing.image != entry.image
                        || existing.kind != entry.kind;
                    if refreshed {
                        existing.name = entry.name;
                        existing.subtitle = entry.subtitle;
                        existing.image = entry.image;
                        existing.kind = entry.kind;
                        changed = true;
                    }
                } else {
                    self.listen_later.remove(position);
                    self.listen_later.insert(
                        0,
                        ListenLaterEntry {
                            state: ListenLaterState::Inbox,
                            added_at: now_ms.max(0),
                            ..entry
                        },
                    );
                    changed = true;
                }
                continue;
            }
            self.listen_later.insert(
                0,
                ListenLaterEntry {
                    state: ListenLaterState::Inbox,
                    added_at: now_ms.max(0),
                    ..entry
                },
            );
            changed = true;
        }
        if self.listen_later.len() > MAX_LISTEN_LATER {
            self.listen_later.truncate(MAX_LISTEN_LATER);
            changed = true;
        }
        changed
    }

    /// Moves an entry to a new triage state. Returns whether it changed.
    pub fn set_listen_later_state(&mut self, uri: &str, state: ListenLaterState) -> bool {
        let Some(entry) = self.listen_later.iter_mut().find(|entry| entry.uri == uri) else {
            return false;
        };
        if entry.state == state {
            return false;
        }
        entry.state = state;
        true
    }

    /// Swaps the places of two Listen Later entries so the page can move an
    /// entry up or down its list. Returns whether both were found and differed.
    pub fn swap_listen_later(&mut self, first: &str, second: &str) -> bool {
        if first == second {
            return false;
        }
        let Some(first_at) = self
            .listen_later
            .iter()
            .position(|entry| entry.uri == first)
        else {
            return false;
        };
        let Some(second_at) = self
            .listen_later
            .iter()
            .position(|entry| entry.uri == second)
        else {
            return false;
        };
        self.listen_later.swap(first_at, second_at);
        true
    }

    /// Replaces the local tags of one Listen Later entry, trimming, dropping
    /// blanks and duplicates without regard to case, and keeping at most
    /// [`MAX_LISTEN_LATER_TAGS`]. Returns whether they changed.
    pub fn set_listen_later_tags(
        &mut self,
        uri: &str,
        tags: impl IntoIterator<Item = String>,
    ) -> bool {
        let Some(entry) = self.listen_later.iter_mut().find(|entry| entry.uri == uri) else {
            return false;
        };
        let tags = sanitize_listen_later_tags(tags);
        if entry.tags == tags {
            return false;
        }
        entry.tags = tags;
        true
    }

    /// Removes an entry from Listen Later. Returns whether it was there.
    pub fn remove_from_listen_later(&mut self, uri: &str) -> bool {
        let before = self.listen_later.len();
        self.listen_later.retain(|entry| entry.uri != uri);
        self.listen_later.len() != before
    }

    /// Puts back a snapshot of Listen Later, as Undo does, cleaned the same
    /// way as [`Self::load`].
    pub fn replace_listen_later(&mut self, entries: Vec<ListenLaterEntry>) {
        self.listen_later = sanitize_listen_later(entries);
    }

    /// Adds a named Library view. Returns its new ID, or `None` when the
    /// name is empty or the list is full.
    pub fn add_saved_view(
        &mut self,
        name: &str,
        filter: SavedViewFilter,
        sort: SavedViewSort,
    ) -> Option<String> {
        let name = clean_text(name, MAX_VIEW_NAME_CHARS);
        if name.is_empty() || self.saved_views.len() >= MAX_SAVED_VIEWS {
            return None;
        }
        let mut serial = self.saved_views.len() + 1;
        let id = loop {
            let candidate = format!("view-{serial}");
            if !self.saved_views.iter().any(|view| view.id == candidate) {
                break candidate;
            }
            serial += 1;
        };
        self.saved_views.push(SavedLibraryView {
            id: id.clone(),
            name,
            filter,
            sort,
        });
        Some(id)
    }

    /// Removes a saved view and its pin. Returns whether it was there.
    pub fn delete_saved_view(&mut self, id: &str) -> bool {
        let before = self.saved_views.len();
        self.saved_views.retain(|view| view.id != id);
        self.pinned_views.retain(|pinned| pinned != id);
        self.saved_views.len() != before
    }

    /// Pins or unpins a saved view. Returns whether anything changed.
    pub fn set_saved_view_pinned(&mut self, id: &str, pinned: bool) -> bool {
        if pinned {
            if !self.saved_views.iter().any(|view| view.id == id)
                || self.pinned_views.iter().any(|held| held == id)
            {
                return false;
            }
            self.pinned_views.push(id.to_string());
            true
        } else {
            let before = self.pinned_views.len();
            self.pinned_views.retain(|held| held != id);
            self.pinned_views.len() != before
        }
    }

    pub fn saved_view(&self, id: &str) -> Option<&SavedLibraryView> {
        self.saved_views.iter().find(|view| view.id == id)
    }

    /// Records a notification shown at `at` (Unix milliseconds). The newest
    /// entry sits first; repeating the same message and kind refreshes that
    /// entry instead of adding a copy. Returns whether anything changed.
    pub fn add_notification(&mut self, message: &str, kind: NotificationKind, at: i64) -> bool {
        let Some(message) = normalize(message) else {
            return false;
        };
        let at = at.max(0);
        if let Some(first) = self.notifications.first_mut()
            && first.kind == kind
            && first.message == message
        {
            if at <= first.at {
                return false;
            }
            first.at = at;
            return true;
        }
        self.notifications
            .insert(0, NotificationEntry { message, kind, at });
        self.notifications.truncate(MAX_NOTIFICATIONS);
        true
    }

    /// Empties the notification history. Returns whether it held anything.
    pub fn clear_notifications(&mut self) -> bool {
        let held = !self.notifications.is_empty();
        self.notifications.clear();
        held
    }

    /// Sets one global shortcut from a stored combo, accepting aliases and
    /// saving the canonical form. Invalid, plain-key or conflicting combos
    /// are refused, and a combo equal to the action's default removes its
    /// override. Returns whether the call was accepted and changed anything.
    pub fn set_global_binding(
        &mut self,
        action: crate::global_hotkeys::GlobalAction,
        binding: &str,
    ) -> bool {
        use crate::global_hotkeys::{binding_text, conflict, parse_binding};

        let Some(parsed) = parse_binding(binding) else {
            return false;
        };
        let candidate = global_hotkey::hotkey::HotKey::new_with_repeat(
            Some(parsed.mods),
            parsed.key,
            action.repeats(),
        );
        if conflict(action, candidate, &self.global_bindings).is_some() {
            return false;
        }
        let mut next = self.global_bindings.clone();
        if candidate.id() == action.default_hotkey().id() {
            if next.remove(action.id()).is_none() {
                return false;
            }
        } else {
            let canonical = binding_text(candidate);
            if next.get(action.id()).map(String::as_str) == Some(canonical.as_str()) {
                return false;
            }
            next.insert(action.id().to_string(), canonical);
        }
        self.global_bindings = next;
        true
    }

    /// Clears every custom global shortcut so the defaults apply again.
    /// Returns whether there were any.
    pub fn reset_global_bindings(&mut self) -> bool {
        let held = !self.global_bindings.is_empty();
        self.global_bindings.clear();
        held
    }
}

/// Trims, drops empty and duplicate entries, and keeps at most `cap` of them.
fn sanitize(entries: Vec<String>, cap: usize) -> Vec<String> {
    let mut clean: Vec<String> = Vec::with_capacity(entries.len().min(cap));
    for entry in entries {
        let Some(entry) = normalize(&entry) else {
            continue;
        };
        if clean.iter().any(|seen| seen == &entry) {
            continue;
        }
        clean.push(entry);
        if clean.len() == cap {
            break;
        }
    }
    clean
}

/// One usable entry: trimmed, without control characters, not empty.
fn normalize(entry: &str) -> Option<String> {
    let entry = clean_text(entry, MAX_ENTRY_CHARS);
    (!entry.is_empty()).then_some(entry)
}

/// Text trimmed of control characters and spaces, cut to `limit` characters.
fn clean_text(entry: &str, limit: usize) -> String {
    entry
        .chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect::<String>()
        .trim()
        .to_string()
}

fn sanitize_address(entry: &str) -> Option<String> {
    let entry = clean_text(entry, MAX_ADDRESS_CHARS);
    (!entry.is_empty()).then_some(entry)
}

fn sanitize_notifications(entries: Vec<NotificationEntry>) -> Vec<NotificationEntry> {
    let mut clean: Vec<NotificationEntry> =
        Vec::with_capacity(entries.len().min(MAX_NOTIFICATIONS));
    for mut entry in entries {
        let Some(message) = normalize(&entry.message) else {
            continue;
        };
        entry.message = message;
        entry.at = entry.at.max(0);
        if let Some(last) = clean.last_mut()
            && last.kind == entry.kind
            && last.message == entry.message
        {
            last.at = last.at.max(entry.at);
            continue;
        }
        clean.push(entry);
        if clean.len() == MAX_NOTIFICATIONS {
            break;
        }
    }
    clean
}

/// Trims tags, drops blanks and duplicates without regard to case, and keeps
/// at most [`MAX_LISTEN_LATER_TAGS`] of them.
pub fn sanitize_listen_later_tags(tags: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for tag in tags {
        let tag = clean_text(&tag, MAX_LISTEN_LATER_TAG_CHARS);
        if tag.is_empty() {
            continue;
        }
        let folded = tag.to_lowercase();
        if clean.iter().any(|seen| seen.to_lowercase() == folded) {
            continue;
        }
        clean.push(tag);
        if clean.len() == MAX_LISTEN_LATER_TAGS {
            break;
        }
    }
    clean
}

fn sanitize_listen_later_entry(mut entry: ListenLaterEntry) -> Option<ListenLaterEntry> {
    entry.uri = sanitize_address(&entry.uri)?;
    entry.name = normalize(&entry.name)?;
    entry.subtitle = clean_text(&entry.subtitle, MAX_ENTRY_CHARS);
    entry.image = entry.image.as_deref().and_then(sanitize_address);
    entry.added_at = entry.added_at.max(0);
    entry.tags = sanitize_listen_later_tags(entry.tags);
    Some(entry)
}

fn sanitize_listen_later(entries: Vec<ListenLaterEntry>) -> Vec<ListenLaterEntry> {
    let mut clean: Vec<ListenLaterEntry> = Vec::with_capacity(entries.len().min(MAX_LISTEN_LATER));
    for entry in entries {
        let Some(entry) = sanitize_listen_later_entry(entry) else {
            continue;
        };
        if clean.iter().any(|seen| seen.uri == entry.uri) {
            continue;
        }
        clean.push(entry);
        if clean.len() == MAX_LISTEN_LATER {
            break;
        }
    }
    clean
}

fn sanitize_saved_views(views: Vec<SavedLibraryView>) -> Vec<SavedLibraryView> {
    let mut clean: Vec<SavedLibraryView> = Vec::with_capacity(views.len().min(MAX_SAVED_VIEWS));
    for mut view in views {
        let Some(id) = sanitize_address(&view.id) else {
            continue;
        };
        let name = clean_text(&view.name, MAX_VIEW_NAME_CHARS);
        if name.is_empty() || clean.iter().any(|seen| seen.id == id) {
            continue;
        }
        view.id = clean_text(&id, 64);
        view.name = name;
        clean.push(view);
        if clean.len() == MAX_SAVED_VIEWS {
            break;
        }
    }
    clean
}

fn sanitize_pinned_views(pinned: Vec<String>, views: &[SavedLibraryView]) -> Vec<String> {
    let mut clean = Vec::with_capacity(pinned.len().min(MAX_SAVED_VIEWS));
    for id in pinned {
        let Some(id) = normalize(&id) else {
            continue;
        };
        if views.iter().any(|view| view.id == id) && !clean.iter().any(|seen| seen == &id) {
            clean.push(id);
            if clean.len() == MAX_SAVED_VIEWS {
                break;
            }
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("fastifypp-prefs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("prefs.json")
    }

    #[test]
    fn missing_bom_and_corrupt_files_fall_back_to_defaults() {
        let path = temp_path("load");
        assert_eq!(Prefs::load(&path), Prefs::default());

        std::fs::write(
            &path,
            "\u{feff}{\"recent_commands\":[\"go.home\"],\"recent_searches\":[\"beat\"]}",
        )
        .unwrap();
        let loaded = Prefs::load(&path);
        assert_eq!(loaded.version, VERSION);
        assert_eq!(loaded.recent_commands, ["go.home"]);
        assert_eq!(loaded.recent_searches, ["beat"]);
        // Files written before global shortcuts existed get them on by default.
        assert!(loaded.global_hotkeys);

        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn encode_round_trips_and_load_sanitizes_entries() {
        let path = temp_path("roundtrip");
        let mut prefs = Prefs::default();
        assert!(prefs.remember_command("go.search"));
        assert!(prefs.remember_command("go.history"));
        assert!(!prefs.remember_command("   "));
        prefs.set_recent_searches(["beat".to_string(), "beat".to_string()]);
        let text = prefs.encode().unwrap();
        std::fs::write(&path, text).unwrap();
        let loaded = Prefs::load(&path);
        assert_eq!(loaded, prefs);
        assert_eq!(loaded.recent_commands, ["go.history", "go.search"]);
        assert_eq!(loaded.recent_searches, ["beat"]);

        // Duplicates, blanks, control characters and entries past the cap go.
        let commands: Vec<String> = ["id.0", " id.0 ", "a\nb", "   "]
            .into_iter()
            .map(String::from)
            .chain((0..12).map(|index| format!("id.{index}")))
            .collect();
        let searches: Vec<String> = (0..20).map(|index| format!("q{index}")).collect();
        let raw = serde_json::json!({
            "version": 99,
            "recent_commands": commands,
            "recent_searches": searches,
        });
        std::fs::write(&path, serde_json::to_string_pretty(&raw).unwrap()).unwrap();
        let loaded = Prefs::load(&path);
        assert_eq!(loaded.version, VERSION);
        assert_eq!(
            loaded.recent_commands,
            ["id.0", "ab", "id.1", "id.2", "id.3", "id.4", "id.5", "id.6"]
        );
        assert_eq!(loaded.recent_searches.len(), MAX_RECENT_SEARCHES);
        assert_eq!(loaded.recent_searches[0], "q0");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    fn listen_entry(uri: &str, name: &str) -> ListenLaterEntry {
        ListenLaterEntry {
            uri: uri.to_string(),
            name: name.to_string(),
            subtitle: "Artist".to_string(),
            image: Some("https://example.test/cover.jpg".to_string()),
            kind: ListenLaterKind::Track,
            state: ListenLaterState::Inbox,
            added_at: 0,
            tags: Vec::new(),
        }
    }

    #[test]
    fn listen_later_adds_dedupes_moves_and_restores_snapshots() {
        let mut prefs = Prefs::default();
        assert!(prefs.add_to_listen_later([listen_entry("spotify:track:a", "A")], 100));
        assert!(prefs.listen_later_contains("spotify:track:a"));
        assert_eq!(prefs.listen_later[0].added_at, 100);
        assert_eq!(prefs.listen_later[0].state, ListenLaterState::Inbox);

        // Refreshing an inbox entry keeps its place and age.
        assert!(prefs.add_to_listen_later(
            [ListenLaterEntry {
                name: "A (Remastered)".into(),
                ..listen_entry("spotify:track:a", "A")
            }],
            200
        ));
        assert_eq!(prefs.listen_later[0].name, "A (Remastered)");
        assert_eq!(prefs.listen_later[0].added_at, 100);
        assert!(
            !prefs.add_to_listen_later([listen_entry("spotify:track:a", "A (Remastered)")], 300)
        );

        // Moving out of the inbox and saving it again returns it to the top.
        assert!(prefs.add_to_listen_later([listen_entry("spotify:track:b", "B")], 400));
        assert_eq!(prefs.listen_later[0].uri, "spotify:track:b");
        assert!(prefs.set_listen_later_state("spotify:track:b", ListenLaterState::Done));
        assert!(!prefs.set_listen_later_state("spotify:track:b", ListenLaterState::Done));
        assert!(prefs.add_to_listen_later([listen_entry("spotify:track:b", "B")], 500));
        assert_eq!(prefs.listen_later[0].uri, "spotify:track:b");
        assert_eq!(prefs.listen_later[0].state, ListenLaterState::Inbox);
        assert_eq!(prefs.listen_later[0].added_at, 500);

        let snapshot = prefs.listen_later.clone();
        assert!(prefs.remove_from_listen_later("spotify:track:b"));
        assert!(!prefs.remove_from_listen_later("spotify:track:b"));
        assert!(!prefs.listen_later_contains("spotify:track:b"));
        prefs.replace_listen_later(snapshot.clone());
        assert_eq!(prefs.listen_later, snapshot);

        // Blank URIs, duplicates and the cap are cleaned on load and add.
        let mut many = Vec::new();
        many.push(listen_entry("   ", "blank"));
        for index in 0..MAX_LISTEN_LATER + 5 {
            many.push(listen_entry(&format!("spotify:track:{index}"), "Song"));
        }
        many.push(listen_entry("spotify:track:0", "Duplicate"));
        prefs.replace_listen_later(many);
        assert_eq!(prefs.listen_later.len(), MAX_LISTEN_LATER);
        assert_eq!(prefs.listen_later[0].uri, "spotify:track:0");
    }

    #[test]
    fn listen_later_tags_are_cleaned_and_order_is_kept_on_disk() {
        let mut prefs = Prefs::default();
        prefs.add_to_listen_later(
            [
                listen_entry("spotify:track:a", "A"),
                listen_entry("spotify:track:b", "B"),
                listen_entry("spotify:track:c", "C"),
            ],
            100,
        );
        // The first entry handed in stays at the front.
        assert_eq!(
            prefs
                .listen_later
                .iter()
                .map(|entry| entry.uri.as_str())
                .collect::<Vec<_>>(),
            ["spotify:track:a", "spotify:track:b", "spotify:track:c"]
        );

        // Moving b below c swaps just those two and survives a round trip.
        assert!(prefs.swap_listen_later("spotify:track:b", "spotify:track:c"));
        assert_eq!(
            prefs
                .listen_later
                .iter()
                .map(|entry| entry.uri.as_str())
                .collect::<Vec<_>>(),
            ["spotify:track:a", "spotify:track:c", "spotify:track:b"]
        );
        assert!(!prefs.swap_listen_later("spotify:track:b", "spotify:track:b"));
        assert!(!prefs.swap_listen_later("spotify:track:b", "spotify:track:missing"));

        // Tags are trimmed, blanks and case duplicates dropped, and capped.
        let raw = vec![
            "  Road trip  ".to_string(),
            "".to_string(),
            "  ".to_string(),
            "road TRIP".to_string(),
            "night\n drive".to_string(),
        ];
        assert!(prefs.set_listen_later_tags("spotify:track:a", raw));
        assert_eq!(prefs.listen_later[0].tags, ["Road trip", "night drive"]);
        assert!(!prefs.set_listen_later_tags(
            "spotify:track:a",
            ["Road trip".to_string(), "night drive".to_string()]
        ));
        assert!(!prefs.set_listen_later_tags("spotify:track:missing", ["x".to_string()]));
        let many: Vec<String> = (0..MAX_LISTEN_LATER_TAGS + 4)
            .map(|index| format!("tag {index}"))
            .collect();
        assert!(prefs.set_listen_later_tags("spotify:track:b", many));
        assert_eq!(prefs.listen_later[2].tags.len(), MAX_LISTEN_LATER_TAGS);
        let long = "x".repeat(MAX_LISTEN_LATER_TAG_CHARS + 10);
        assert!(prefs.set_listen_later_tags("spotify:track:b", [long]));
        assert_eq!(
            prefs.listen_later[2].tags[0].chars().count(),
            MAX_LISTEN_LATER_TAG_CHARS
        );

        let path = temp_path("listen-later-tags");
        std::fs::write(&path, prefs.encode().unwrap()).unwrap();
        let loaded = Prefs::load(&path);
        assert_eq!(loaded, prefs);
        assert_eq!(
            loaded.listen_later[2].tags[0].len(),
            MAX_LISTEN_LATER_TAG_CHARS
        );
        assert_eq!(loaded.listen_later[0].tags, ["Road trip", "night drive"]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn global_bindings_validate_conflicts_and_round_trip() {
        use crate::global_hotkeys::GlobalAction;
        let mut prefs = Prefs::default();
        assert!(prefs.global_bindings.is_empty());
        assert!(prefs.set_global_binding(GlobalAction::PlayPause, "control+alt+KeyP"));
        assert_eq!(
            prefs.global_bindings.get("play_pause").map(String::as_str),
            Some("control+alt+KeyP")
        );
        assert!(!prefs.set_global_binding(GlobalAction::PlayPause, "control+alt+KeyP"));
        // A combo already used by another action's default is refused.
        assert!(!prefs.set_global_binding(GlobalAction::PlayPause, "control+alt+KeyM"));
        // Plain keys and malformed combos are refused without touching the
        // saved override.
        assert!(!prefs.set_global_binding(GlobalAction::PlayPause, "KeyU"));
        assert!(!prefs.set_global_binding(GlobalAction::PlayPause, "shift+KeyU"));
        assert!(!prefs.set_global_binding(GlobalAction::PlayPause, "garbage"));
        assert_eq!(
            prefs.global_bindings.get("play_pause").map(String::as_str),
            Some("control+alt+KeyP")
        );

        // Moving another action onto the default Play or pause frees works
        // while the override holds that key, but Play or pause cannot return
        // to its default until the other action moves away.
        assert!(prefs.set_global_binding(GlobalAction::Next, "ctrl+alt+space"));
        assert_eq!(
            prefs.global_bindings.get("next").map(String::as_str),
            Some("control+alt+Space")
        );
        assert!(!prefs.set_global_binding(GlobalAction::PlayPause, "control+alt+Space"));
        assert_eq!(
            prefs.global_bindings.get("next").map(String::as_str),
            Some("control+alt+Space")
        );
        assert!(prefs.set_global_binding(GlobalAction::Next, "control+alt+ArrowRight"));
        assert!(!prefs.global_bindings.contains_key("next"));
        // An override that matches the default removes itself.
        assert!(prefs.set_global_binding(GlobalAction::PlayPause, "control+alt+Space"));
        assert!(prefs.global_bindings.is_empty());

        assert!(prefs.set_global_binding(GlobalAction::Like, "meta+KeyL"));
        let path = temp_path("global-bindings");
        std::fs::write(&path, prefs.encode().unwrap()).unwrap();
        let loaded = Prefs::load(&path);
        assert_eq!(loaded, prefs);
        assert_eq!(
            loaded.global_bindings.get("like").map(String::as_str),
            Some("meta+KeyL")
        );
        assert!(loaded.global_bindings.contains_key("like"));

        // Damaged files drop unknown ids, plain keys and conflicts.
        let raw = serde_json::json!({
            "global_bindings": {
                "play_pause": "control+alt+Space",
                "next": "control+alt+KeyL",
                "like": "shift+KeyL",
                "show": "garbage",
                "mute": "control+alt+KeyU",
                "ghost": "control+alt+KeyG"
            }
        });
        std::fs::write(&path, serde_json::to_string(&raw).unwrap()).unwrap();
        let mut loaded = Prefs::load(&path);
        // play_pause equals its default; next collides with like's default;
        // like has only Shift; show does not parse; ghost is unknown.
        assert_eq!(
            loaded
                .global_bindings
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["mute"]
        );
        assert!(loaded.reset_global_bindings());
        assert!(loaded.global_bindings.is_empty());
        assert!(!loaded.reset_global_bindings());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn saved_views_pin_delete_cap_and_load_unknown_values() {
        let mut prefs = Prefs::default();
        assert_eq!(
            prefs.add_saved_view("  ", SavedViewFilter::All, SavedViewSort::Name),
            None
        );
        let first = prefs
            .add_saved_view(
                "  Road trip  ",
                SavedViewFilter::Long,
                SavedViewSort::Tracks,
            )
            .unwrap();
        let second = prefs
            .add_saved_view("By me", SavedViewFilter::ByYou, SavedViewSort::Owner)
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(prefs.saved_views[0].name, "Road trip");
        assert!(prefs.set_saved_view_pinned(&first, true));
        assert!(!prefs.set_saved_view_pinned(&first, true));
        assert!(prefs.set_saved_view_pinned(&second, true));

        let path = temp_path("views");
        std::fs::write(&path, prefs.encode().unwrap()).unwrap();
        assert_eq!(Prefs::load(&path), prefs);

        // Unknown filter and sort names read as their defaults, and pins for
        // missing views are dropped.
        let raw = serde_json::json!({
            "saved_views": [
                {"id": "v1", "name": "Future", "filter": "smart", "sort": "shuffle"},
                {"id": "v1", "name": "Duplicate"},
                {"id": "", "name": "No id"},
            ],
            "pinned_views": ["v1", "v1", "missing"],
            "listen_later": [
                {"uri": "spotify:track:a", "name": "A", "kind": "podcast", "state": "snoozed"}
            ],
        });
        std::fs::write(&path, serde_json::to_string(&raw).unwrap()).unwrap();
        let loaded = Prefs::load(&path);
        assert_eq!(loaded.saved_views.len(), 1);
        assert_eq!(loaded.saved_views[0].filter, SavedViewFilter::All);
        assert_eq!(loaded.saved_views[0].sort, SavedViewSort::Name);
        assert_eq!(loaded.pinned_views, ["v1"]);
        assert_eq!(loaded.listen_later[0].kind, ListenLaterKind::Track);
        assert_eq!(loaded.listen_later[0].state, ListenLaterState::Inbox);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());

        assert!(prefs.delete_saved_view(&first));
        assert!(!prefs.pinned_views.iter().any(|id| id == &first));
        assert!(!prefs.delete_saved_view(&first));
        assert!(!prefs.set_saved_view_pinned("missing", true));

        prefs.saved_views.clear();
        prefs.pinned_views.clear();
        for index in 0..MAX_SAVED_VIEWS {
            prefs
                .add_saved_view(
                    &format!("View {index}"),
                    SavedViewFilter::All,
                    SavedViewSort::Name,
                )
                .unwrap();
        }
        assert_eq!(prefs.saved_views.len(), MAX_SAVED_VIEWS);
        assert_eq!(
            prefs.add_saved_view("Overflow", SavedViewFilter::All, SavedViewSort::Name),
            None
        );
    }

    #[test]
    fn remember_command_moves_existing_ids_to_the_front_and_caps_the_list() {
        let mut prefs = Prefs::default();
        for index in 0..MAX_RECENT_COMMANDS + 2 {
            prefs.remember_command(&format!("id.{index}"));
        }
        assert_eq!(prefs.recent_commands.len(), MAX_RECENT_COMMANDS);
        assert_eq!(prefs.recent_commands[0], "id.9");
        assert_eq!(prefs.recent_commands[MAX_RECENT_COMMANDS - 1], "id.2");
        assert!(prefs.remember_command("id.5"));
        assert_eq!(prefs.recent_commands[0], "id.5");
        assert_eq!(prefs.recent_commands.len(), MAX_RECENT_COMMANDS);
        assert_eq!(
            prefs
                .recent_commands
                .iter()
                .filter(|entry| entry.as_str() == "id.5")
                .count(),
            1
        );
    }

    #[test]
    fn notification_history_dedupes_caps_and_clears() {
        let mut prefs = Prefs::default();
        assert!(!prefs.add_notification("   ", NotificationKind::Info, 10));
        assert!(prefs.add_notification("a\nb", NotificationKind::Info, 10));
        assert_eq!(prefs.notifications[0].message, "ab");
        prefs.clear_notifications();

        assert!(prefs.add_notification("Added to Night drive", NotificationKind::Info, 100));
        assert!(!prefs.add_notification("Added to Night drive", NotificationKind::Info, 100));
        assert!(prefs.add_notification("Added to Night drive", NotificationKind::Info, 150));
        assert_eq!(prefs.notifications.len(), 1);
        assert_eq!(prefs.notifications[0].at, 150);
        assert!(prefs.add_notification("Added to Night drive", NotificationKind::Error, 200));
        assert_eq!(prefs.notifications.len(), 2);
        assert_eq!(prefs.notifications[0].kind, NotificationKind::Error);
        assert_eq!(prefs.notifications[1].at, 150);

        for index in 0..MAX_NOTIFICATIONS + 5 {
            assert!(prefs.add_notification(
                &format!("Message {index}"),
                NotificationKind::Info,
                index as i64,
            ));
        }
        assert_eq!(prefs.notifications.len(), MAX_NOTIFICATIONS);
        assert_eq!(
            prefs.notifications[0].message,
            format!("Message {}", MAX_NOTIFICATIONS + 4)
        );

        let path = temp_path("notifications");
        std::fs::write(&path, prefs.encode().unwrap()).unwrap();
        assert_eq!(Prefs::load(&path), prefs);

        // Damaged files drop blanks, read unknown kinds as information and
        // merge a repeated pair that sits together.
        let raw = serde_json::json!({
            "notifications": [
                {"message": "  ", "kind": "error", "at": 1},
                {"message": "Saved", "kind": "alarm", "at": 30},
                {"message": "Saved", "kind": "info", "at": 50},
                {"message": "Failed", "kind": "error", "at": -5},
            ],
        });
        std::fs::write(&path, serde_json::to_string(&raw).unwrap()).unwrap();
        let loaded = Prefs::load(&path);
        assert_eq!(loaded.notifications.len(), 2);
        assert_eq!(loaded.notifications[0].message, "Saved");
        assert_eq!(loaded.notifications[0].kind, NotificationKind::Info);
        assert_eq!(loaded.notifications[0].at, 50);
        assert_eq!(loaded.notifications[1].message, "Failed");
        assert_eq!(loaded.notifications[1].kind, NotificationKind::Error);
        assert_eq!(loaded.notifications[1].at, 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());

        assert!(prefs.clear_notifications());
        assert!(prefs.notifications.is_empty());
        assert!(!prefs.clear_notifications());
    }
}
