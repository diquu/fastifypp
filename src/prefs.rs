//! Interface preferences remembered outside `settings.json`.
//!
//! `settings.json` holds what the person chose; `prefs.json` holds what the
//! interface remembers for them: recent commands and recent searches. It is
//! safe to delete, and a missing or unreadable file starts from defaults.
//! The app writes it atomically through its [`fastframe_file::Writer`].

use std::path::Path;

use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;
/// How many executed commands the palette remembers.
pub const MAX_RECENT_COMMANDS: usize = 8;
/// How many recent searches are kept, matching `Settings::search_history`.
pub const MAX_RECENT_SEARCHES: usize = 12;
/// Longest entry kept, so a damaged file cannot grow without bound.
const MAX_ENTRY_CHARS: usize = 256;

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
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            version: VERSION,
            recent_commands: Vec::new(),
            recent_searches: Vec::new(),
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
    let entry: String = entry
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_ENTRY_CHARS)
        .collect();
    let entry = entry.trim();
    (!entry.is_empty()).then(|| entry.to_string())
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
}
