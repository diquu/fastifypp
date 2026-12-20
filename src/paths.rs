//! Where fastify++ keeps its files.
//!
//! Configuration, durable non-secret state, and disposable caches live in the
//! platform's conventional directories under `fastify++`, or, for a copy
//! started from the portable Windows zip, in `fastify++-data` next to the
//! executable (#703). Spotify grants use the platform store; the token paths
//! below are retained only for migration and sign-out cleanup.
//!
//! Earlier builds kept their files under a `paolino/fastifypp` path (or the
//! bundled `me.paolino.fastifypp` on macOS). The first launch moves that
//! profile's files into the `fastify++` folders, keeping the credential
//! profile so the existing sign-in keeps working.

use std::path::{Path, PathBuf};

/// Where fastify++'s folders are: the per-user folders, or a portable copy's
/// own. A new portable folder copies the per-user settings and state, except
/// the single-instance files a running installed copy holds locked and the
/// logs of its runs.
const FOLDERS: fastframe_dirs::App = fastframe_dirs::App {
    not_copied: &[
        "instance",
        "fastify++.log",
        "fastify++.previous.log",
        "fastify++.1.log",
        "panic.log",
    ],
    ..fastframe_dirs::App::new("fastify++", "", "", "fastify++")
};

/// The folders earlier builds used, read once to move an existing profile
/// into [`FOLDERS`].
const LEGACY_FOLDERS: fastframe_dirs::App =
    fastframe_dirs::App::new("fastifypp", "me", "paolino", "fastifypp");

#[derive(Clone, Debug)]
pub struct AppDirs {
    pub config: PathBuf,
    pub state: PathBuf,
    pub cache: PathBuf,
}

impl From<fastframe_dirs::Dirs> for AppDirs {
    fn from(dirs: fastframe_dirs::Dirs) -> Self {
        Self {
            config: dirs.config,
            state: dirs.state,
            cache: dirs.cache,
        }
    }
}

/// The folders [`AppDirs::discover`] chose, and what to log about them once
/// logging has started.
pub struct Found {
    pub dirs: AppDirs,
    /// Whether `dirs` is a portable copy's own folder.
    portable: bool,
    lines: Vec<(log::Level, String)>,
}

impl Found {
    /// Folders chosen elsewhere, such as a demo's, with nothing to log.
    pub fn given(dirs: AppDirs) -> Self {
        Self {
            dirs,
            portable: false,
            lines: Vec::new(),
        }
    }

    /// Where eframe remembers the main window: in a portable copy's own
    /// folder, or in eframe's per-user one (#1144).
    pub fn window_file(&self) -> Option<PathBuf> {
        if self.portable {
            Some(self.dirs.portable_window_file())
        } else {
            installed_window_file()
        }
    }

    pub fn log(&self) {
        for (level, line) in &self.lines {
            log::log!(*level, "{line}");
        }
    }
}

impl AppDirs {
    /// The folders this copy uses: a portable copy's own, made the first
    /// time from the per-user ones, or the per-user ones. Call it once this
    /// process is the running copy, before the window opens.
    pub fn discover() -> Found {
        let mut migrated = Vec::new();
        migrate_installed(&mut migrated);
        let found = FOLDERS.discover(|copy, from| {
            // The copy starts with the sign-in it was made from, under
            // credential entries of its own.
            crate::credentials::adopt_profile(&copy.state, &from.state)
        });
        let dirs = found.dirs.map_or_else(Self::fallback, Self::from);
        let mut lines = migrated;
        lines.extend(describe(&dirs, &found.mode));
        let portable = matches!(found.mode, fastframe_dirs::Mode::Portable { .. });
        if portable {
            // The per-user file may be an installed copy's, so it stays.
            if let Some(from) = installed_window_file()
                && let Err(error) = adopt_window_file(&from, &dirs.portable_window_file())
            {
                lines.push((
                    log::Level::Warn,
                    format!("unable to copy {}: {error}", from.display()),
                ));
            }
            // Its sign-in follows the folder when it moves to another drive.
            if let Err(error) = crate::credentials::keep_profile(&dirs.state) {
                lines.push((
                    log::Level::Warn,
                    format!("unable to record the portable credential profile: {error}"),
                ));
            }
        }
        Found {
            dirs,
            portable,
            lines,
        }
    }

    /// The per-user folders, which an installed copy uses whether or not
    /// this copy is portable.
    pub fn installed() -> Self {
        FOLDERS.installed().map_or_else(Self::fallback, Self::from)
    }

    /// The single-instance slot's scope for a portable copy, so it never
    /// hands its launches to an installed copy, or to a portable copy in
    /// another folder, which keep other settings.
    pub fn instance_scope() -> Option<String> {
        FOLDERS.portable().instance_scope()
    }

    /// No home folder at all: the current directory.
    fn fallback() -> Self {
        let fallback = std::env::current_dir().unwrap_or_default();
        Self {
            config: fallback.join("fastify++-config"),
            state: fallback.join("fastify++-state"),
            cache: fallback.join("fastify++-cache"),
        }
    }

    /// What eframe remembers about a portable copy's main window.
    fn portable_window_file(&self) -> PathBuf {
        self.state.join("app.ron")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    /// Recent commands and searches remembered by the interface; safe to
    /// delete, and separate from the person's settings.
    pub fn prefs_file(&self) -> PathBuf {
        self.config.join("prefs.json")
    }

    /// Winamp skins the listener has added, as `.wsz` files or folders.
    pub fn skins_dir(&self) -> PathBuf {
        self.config.join("skins")
    }

    pub fn session_file(&self) -> PathBuf {
        self.state.join("session.json")
    }

    /// Every play made here, appended as one JSON object per line. Spotify
    /// never hears about these. See [`crate::history`].
    pub fn history_file(&self) -> PathBuf {
        self.state.join("history.jsonl")
    }

    pub fn shared_web_token_file(&self) -> PathBuf {
        self.state.join("shared_web_api_token.json")
    }

    pub fn personal_web_token_file(&self) -> PathBuf {
        self.state.join("personal_web_api_token.json")
    }

    pub fn legacy_web_token_file(&self) -> PathBuf {
        self.state.join("web_api_token.json")
    }

    /// The log of the current run, replaced at every start.
    pub fn log_file(&self) -> PathBuf {
        self.state.join("fastify++.log")
    }

    /// Where a panic is recorded before the process dies of it.
    pub fn panic_log(&self) -> PathBuf {
        self.state.join("panic.log")
    }

    pub fn credentials_dir(&self) -> PathBuf {
        self.state.join("credentials")
    }

    /// Optional proxy password, owner-only, never written to settings.json.
    pub fn proxy_secret_file(&self) -> PathBuf {
        self.state.join("proxy_password")
    }

    pub fn volume_dir(&self) -> PathBuf {
        self.state.join("volume")
    }

    pub fn audio_cache_dir(&self) -> PathBuf {
        self.cache.join("audio")
    }

    pub fn art_cache_dir(&self) -> PathBuf {
        self.cache.join("art")
    }

    /// Pictures of the installed skins, for their cards in Settings.
    pub fn skin_preview_dir(&self) -> PathBuf {
        self.cache.join("skin-previews")
    }

    pub fn lyrics_cache_dir(&self) -> PathBuf {
        self.cache.join("lyrics")
    }

    pub fn playlist_cache_dir(&self) -> PathBuf {
        self.cache.join("playlists")
    }

    pub fn account_playlist_cache_dir(&self, account_id: &str) -> PathBuf {
        self.playlist_cache_dir().join(path_component(account_id))
    }

    /// Where one playlist's pages are kept for an account.
    pub fn playlist_cache_file(&self, account_id: &str, playlist_id: &str) -> PathBuf {
        self.account_playlist_cache_dir(account_id)
            .join(format!("{}.json", path_component(playlist_id)))
    }

    pub fn liked_songs_cache_file(&self, account_id: &str) -> PathBuf {
        self.cache
            .join("liked-songs")
            .join(account_file_name(account_id))
    }

    /// The account's last playlist list, shown while it is read again.
    pub fn library_cache_file(&self, account_id: &str) -> PathBuf {
        self.cache
            .join("library")
            .join(account_file_name(account_id))
    }

    /// The account's last Home shelves, shown while Home is read again.
    pub fn home_cache_file(&self, account_id: &str) -> PathBuf {
        self.cache.join("home").join(account_file_name(account_id))
    }

    /// The account snapshots the backend writes as it goes: the playlist
    /// list, Home and Liked Songs.
    pub fn account_snapshot_dirs(&self) -> [PathBuf; 3] {
        [
            self.cache.join("library"),
            self.cache.join("home"),
            self.cache.join("liked-songs"),
        ]
    }

    /// Every cache that holds an account's library: the playlist pages and
    /// the snapshots. Signing out removes them all.
    pub fn account_cache_dirs(&self) -> [PathBuf; 4] {
        let [library, home, liked] = self.account_snapshot_dirs();
        [self.playlist_cache_dir(), library, home, liked]
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [&self.config, &self.state, &self.cache] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

/// A Spotify id as one file or folder name. Playlist ids and most account
/// ids are plain letters and digits and keep their name, so caches written
/// before stay found; anything else, such as the `|-|shadow|-|` username
/// Windows refuses as a folder (#1233), is hex encoded behind a `~`, which
/// no plain id contains.
fn path_component(id: &str) -> String {
    let plain = !id.is_empty()
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if plain {
        return id.to_string();
    }
    let hex: String = id.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("~{hex}")
}

/// One account's JSON file name. Hex encoding also keeps unusual account
/// IDs within the cache root.
fn account_file_name(account_id: &str) -> String {
    let account: String = account_id
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{account}.json")
}

/// What eframe remembers about the main window, in the folder it picks
/// itself, which on Windows is `%APPDATA%\fastify++\data`.
pub fn installed_window_file() -> Option<PathBuf> {
    eframe::storage_dir("fastify++").map(|dir| dir.join("app.ron"))
}

/// What earlier builds' eframe window state was saved in.
fn legacy_window_file() -> Option<PathBuf> {
    eframe::storage_dir("fastifypp").map(|dir| dir.join("app.ron"))
}

/// Moves an earlier build's per-user profile into `fastify++` once, before
/// the window or credentials open. Existing files in the new folders win,
/// and files a running old copy holds locked are left for the next start.
/// The state folder records the old credential profile so grants saved under
/// it stay reachable.
fn migrate_installed(lines: &mut Vec<(log::Level, String)>) {
    let (Some(legacy), Some(current)) = (LEGACY_FOLDERS.installed(), FOLDERS.installed()) else {
        return;
    };
    let mut report = migrate_folders(&legacy, &current);
    if let (Some(from), Some(to)) = (legacy_window_file(), installed_window_file()) {
        report.merge(migrate_file(&from, &to));
    }
    lines.extend(report.lines);
}

/// Files moved from one profile folder set to another, and anything that
/// could not be moved yet.
#[derive(Default)]
struct Migration {
    moved: usize,
    lines: Vec<(log::Level, String)>,
}

impl Migration {
    fn merge(&mut self, other: Self) {
        self.moved += other.moved;
        self.lines.extend(other.lines);
    }

    fn moved_from(&mut self, from: &Path, to: &Path) {
        self.moved += 1;
        self.lines.push((
            log::Level::Info,
            format!("moved {} into {}", from.display(), to.display()),
        ));
    }

    fn failed(&mut self, from: &Path, to: &Path, error: &std::io::Error) {
        self.lines.push((
            log::Level::Warn,
            format!(
                "unable to move legacy file {} to {}: {error}",
                from.display(),
                to.display()
            ),
        ));
    }
}

/// Moves the contents of `legacy` into `current`, folder by folder. Earlier
/// builds' logs and the single-instance slot are left behind: the new
/// profile has its own. The old credential profile is recorded in the new
/// state so grants stay reachable.
fn migrate_folders(legacy: &fastframe_dirs::Dirs, current: &fastframe_dirs::Dirs) -> Migration {
    let mut report = Migration::default();
    if !legacy.state.is_dir() && !legacy.config.is_dir() && !legacy.cache.is_dir() {
        return report;
    }
    if legacy.state.is_dir() {
        if let Err(error) = std::fs::create_dir_all(&current.state) {
            report.failed(&legacy.state, &current.state, &error);
        } else if let Err(error) =
            crate::credentials::preserve_profile(&current.state, &legacy.state)
        {
            report.lines.push((
                log::Level::Warn,
                format!("unable to keep the legacy credential profile: {error}"),
            ));
        }
    }
    // Config first, then state, then cache: settings and sign-in matter most.
    for (from, to, skip_logs) in [
        (&legacy.config, &current.config, false),
        (&legacy.state, &current.state, true),
        (&legacy.cache, &current.cache, false),
    ] {
        migrate_children(from, to, skip_logs, &mut report);
    }
    report
}

fn migrate_children(from: &Path, to: &Path, skip_logs: bool, report: &mut Migration) {
    let entries = match std::fs::read_dir(from) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            report.failed(from, to, &error);
            return;
        }
    };
    if let Err(error) = std::fs::create_dir_all(to) {
        report.failed(from, to, &error);
        return;
    }
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                report.failed(from, to, &error);
                continue;
            }
        };
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if skip_logs && (text == "instance" || text.ends_with(".log")) {
            continue;
        }
        let source = entry.path();
        let target = to.join(&name);
        if target.exists() {
            continue;
        }
        match move_path(&source, &target) {
            Ok(()) => report.moved_from(&source, &target),
            Err(error) => report.failed(&source, &target, &error),
        }
    }
}

/// Moves one file into place, without replacing one that appeared meanwhile.
fn migrate_file(from: &Path, to: &Path) -> Migration {
    let mut report = Migration::default();
    if !from.is_file() || to.exists() {
        return report;
    }
    if let Some(parent) = to.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        report.failed(from, to, &error);
        return report;
    }
    match move_path(from, to) {
        Ok(()) => report.moved_from(from, to),
        Err(error) => report.failed(from, to, &error),
    }
    report
}

/// Renames `from` to `to`; across volumes it copies first and removes the
/// original only once the copy is complete. A failed copy leaves no partial
/// target behind.
fn move_path(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            if to.exists() {
                return Err(rename_error);
            }
            let copied = if from.is_dir() {
                copy_dir(from, to)
            } else {
                std::fs::copy(from, to).and_then(|_| copy_permissions(from, to))
            };
            match copied {
                Ok(()) => {
                    if from.is_dir() {
                        std::fs::remove_dir_all(from)
                    } else {
                        std::fs::remove_file(from)
                    }
                }
                Err(error) => {
                    if from.is_dir() {
                        let _ = std::fs::remove_dir_all(to);
                    } else {
                        let _ = std::fs::remove_file(to);
                    }
                    Err(error)
                }
            }
        }
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            let source = entry.path();
            std::fs::copy(&source, &target).and_then(|_| copy_permissions(&source, &target))?;
        }
    }
    copy_permissions(from, to)
}

/// Copies the source's permission bits on Unix, so sealed credential files
/// stay owner-only when they cross volumes.
#[cfg(unix)]
fn copy_permissions(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(from)?.permissions().mode();
    std::fs::set_permissions(to, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn copy_permissions(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Gives a portable copy that has no window file yet a copy of `from`, so
/// the window opens as it was left. Later runs keep their own.
fn adopt_window_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        return Ok(());
    }
    match std::fs::read(from) {
        Ok(contents) => fastframe_file::write(to, contents),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// The log line for the folders a copy uses, `dirs`, chosen for `mode`. An
/// installed copy says nothing.
fn describe(dirs: &AppDirs, mode: &fastframe_dirs::Mode) -> Option<(log::Level, String)> {
    Some(match mode {
        fastframe_dirs::Mode::Installed => return None,
        fastframe_dirs::Mode::Portable {
            folder,
            copied_from: None,
        } => (
            log::Level::Info,
            format!("portable copy: keeping files in {}", folder.display()),
        ),
        fastframe_dirs::Mode::Portable {
            folder,
            copied_from: Some(from),
        } => (
            log::Level::Info,
            format!(
                "portable copy: keeping files in {}, starting from a copy of the settings in {} and the state in {}",
                folder.display(),
                from.config.display(),
                from.state.display()
            ),
        ),
        fastframe_dirs::Mode::Fallback { folder, error } => (
            log::Level::Warn,
            format!(
                "portable copy, but {} is not usable ({error}); keeping files in {} and {}",
                folder.display(),
                dirs.config.display(),
                dirs.state.display()
            ),
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("spotifast-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// #1233: a username Windows refuses as a folder name gets a name it
    /// accepts, and ordinary ids keep the names their caches already have.
    #[test]
    fn playlist_cache_files_have_names_every_system_accepts() {
        let dirs = AppDirs::from(fastframe_dirs::Dirs::inside(Path::new("/data")));
        let playlists = dirs.playlist_cache_dir();
        assert_eq!(
            dirs.playlist_cache_file("alice", "37i9dQZF1E8LT4nAANitx8"),
            playlists.join("alice").join("37i9dQZF1E8LT4nAANitx8.json")
        );
        assert_eq!(
            dirs.playlist_cache_file("|-|shadow|-|", "37i9dQZF1E8LT4nAANitx8"),
            playlists
                .join("~7c2d7c736861646f777c2d7c")
                .join("37i9dQZF1E8LT4nAANitx8.json")
        );
        for id in ["..", ".", "", "a/b", "a\\b", "con:"] {
            let name = path_component(id);
            assert!(name.starts_with('~'), "{id:?} kept as {name:?}");
        }
    }

    /// #1144: a portable copy remembers its window in its own folder.
    #[test]
    fn a_portable_copy_keeps_its_window_file_in_its_folder() {
        let dirs = AppDirs::from(fastframe_dirs::Dirs::inside(Path::new(
            "/usb/fastify++-data",
        )));
        let portable = Found {
            dirs: dirs.clone(),
            portable: true,
            lines: Vec::new(),
        };
        assert_eq!(
            portable.window_file(),
            Some(PathBuf::from("/usb/fastify++-data/state/app.ron"))
        );
        assert_eq!(Found::given(dirs).window_file(), installed_window_file());
    }

    /// #1144: the first run after the file moved opens the window as it was
    /// left, the per-user file stays for an installed copy, and later runs
    /// keep what the portable copy saved.
    #[test]
    fn a_portable_copy_starts_from_a_copy_of_the_window_file() {
        let dir = folder("window-file");
        let from = dir.join("roaming").join("app.ron");
        let to = dir.join("spotifast-data").join("state").join("app.ron");

        adopt_window_file(&from, &to).unwrap();
        assert!(!to.exists(), "nothing to copy");

        std::fs::create_dir_all(from.parent().unwrap()).unwrap();
        std::fs::write(&from, "installed").unwrap();
        adopt_window_file(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "installed");
        assert!(from.exists(), "copied, never moved");

        std::fs::write(&to, "portable").unwrap();
        adopt_window_file(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "portable");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_log_says_which_folders_a_portable_copy_uses_and_why() {
        let installed = AppDirs::from(fastframe_dirs::Dirs::inside(Path::new("/user")));
        assert!(describe(&installed, &fastframe_dirs::Mode::Installed).is_none());
        let folder = PathBuf::from("/usb/fastify++/fastify++-data");
        let portable = AppDirs::from(fastframe_dirs::Dirs::inside(&folder));
        let (level, line) = describe(
            &portable,
            &fastframe_dirs::Mode::Portable {
                folder: folder.clone(),
                copied_from: Some(fastframe_dirs::Dirs::inside(Path::new("/user"))),
            },
        )
        .unwrap();
        assert_eq!(level, log::Level::Info);
        assert!(
            line.contains("fastify++-data") && line.contains("/user"),
            "{line}"
        );
        let (level, line) = describe(
            &installed,
            &fastframe_dirs::Mode::Fallback {
                folder,
                error: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            },
        )
        .unwrap();
        assert_eq!(level, log::Level::Warn);
        assert!(
            line.contains("not usable") && line.contains("/user"),
            "{line}"
        );
    }

    /// Installed copies, and every copy on Linux and macOS, use the
    /// fork's own `fastify++` folders, with no `paolino` or `fastifypp`
    /// component left in the paths.
    #[test]
    fn the_per_user_folders_are_the_ones_fastify_uses() {
        let Some(project) = directories::ProjectDirs::from("", "", "fastify++") else {
            return;
        };
        let dirs = AppDirs::installed();
        assert_eq!(dirs.config, project.config_dir());
        assert_eq!(
            dirs.state,
            project.state_dir().unwrap_or(project.data_local_dir())
        );
        assert_eq!(dirs.cache, project.cache_dir());
        for path in [&dirs.config, &dirs.state, &dirs.cache] {
            let text = path.to_string_lossy().to_ascii_lowercase();
            assert!(!text.contains("paolino"), "{path:?}");
            assert!(text.contains("fastify++"), "{path:?}");
            assert!(!text.contains("fastifypp"), "{path:?}");
        }
        assert_eq!(
            dirs.log_file().file_name().and_then(|name| name.to_str()),
            Some("fastify++.log")
        );
    }

    #[test]
    fn the_first_launch_moves_the_legacy_profile_into_fastify_plus_plus() {
        let root = folder("legacy-migration");
        let legacy = fastframe_dirs::Dirs {
            config: root.join("paolino").join("fastifypp").join("config"),
            state: root.join("paolino").join("fastifypp").join("data"),
            cache: root.join("paolino").join("fastifypp").join("cache"),
        };
        let current = fastframe_dirs::Dirs {
            config: root.join("fastify++").join("config"),
            state: root.join("fastify++").join("data"),
            cache: root.join("fastify++").join("cache"),
        };
        for dir in [&legacy.config, &legacy.state, &legacy.cache] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::create_dir_all(legacy.config.join("themes")).unwrap();
        std::fs::create_dir_all(legacy.config.join("skins")).unwrap();
        std::fs::write(legacy.config.join("settings.json"), "old settings").unwrap();
        std::fs::write(legacy.config.join("themes").join("custom.json"), "{}").unwrap();
        std::fs::write(legacy.config.join("skins").join("one.wsz"), "skin").unwrap();
        std::fs::create_dir_all(legacy.state.join("credential-storage")).unwrap();
        std::fs::create_dir_all(legacy.state.join("soloist").join("accounts").join("a")).unwrap();
        std::fs::write(legacy.state.join("history.json"), "[]").unwrap();
        std::fs::write(legacy.state.join("session.json"), "{}").unwrap();
        std::fs::write(
            legacy.state.join("credential-storage").join("grant"),
            "sealed",
        )
        .unwrap();
        std::fs::write(
            legacy
                .state
                .join("soloist")
                .join("accounts")
                .join("a")
                .join(".device_id"),
            "id",
        )
        .unwrap();
        std::fs::write(legacy.state.join("instance"), "lock").unwrap();
        std::fs::write(legacy.state.join("fastifypp.log"), "old log").unwrap();
        std::fs::write(legacy.state.join("fastifypp.previous.log"), "older log").unwrap();
        std::fs::write(legacy.state.join("panic.log"), "panic").unwrap();
        let profile = "0123456789abcdef".repeat(4);
        std::fs::write(legacy.state.join("credential-profile"), &profile).unwrap();
        std::fs::create_dir_all(legacy.cache.join("art")).unwrap();
        std::fs::write(legacy.cache.join("art").join("cover.jpg"), "art").unwrap();

        // New content already present wins, and the legacy copy is left alone.
        std::fs::create_dir_all(&current.config).unwrap();
        std::fs::write(current.config.join("settings.json"), "new settings").unwrap();

        let report = migrate_folders(&legacy, &current);
        assert!(
            report.moved > 0,
            "{:?}",
            report.lines.iter().map(|l| &l.1).collect::<Vec<_>>()
        );

        assert_eq!(
            std::fs::read_to_string(current.config.join("settings.json")).unwrap(),
            "new settings"
        );
        assert_eq!(
            std::fs::read_to_string(legacy.config.join("settings.json")).unwrap(),
            "old settings"
        );
        assert_eq!(
            std::fs::read_to_string(current.config.join("themes").join("custom.json")).unwrap(),
            "{}"
        );
        assert_eq!(
            std::fs::read_to_string(current.config.join("skins").join("one.wsz")).unwrap(),
            "skin"
        );
        assert!(!legacy.config.join("themes").exists());
        assert!(!legacy.config.join("skins").exists());

        assert_eq!(
            std::fs::read_to_string(current.state.join("history.json")).unwrap(),
            "[]"
        );
        assert_eq!(
            std::fs::read_to_string(current.state.join("session.json")).unwrap(),
            "{}"
        );
        assert_eq!(
            std::fs::read_to_string(current.state.join("credential-storage").join("grant"))
                .unwrap(),
            "sealed"
        );
        assert_eq!(
            std::fs::read_to_string(
                current
                    .state
                    .join("soloist")
                    .join("accounts")
                    .join("a")
                    .join(".device_id")
            )
            .unwrap(),
            "id"
        );
        assert_eq!(
            std::fs::read_to_string(current.state.join("credential-profile")).unwrap(),
            profile
        );
        assert_eq!(
            std::fs::read_to_string(current.cache.join("art").join("cover.jpg")).unwrap(),
            "art"
        );
        assert!(!legacy.cache.join("art").exists());

        // Live single-instance slot and logs stay behind.
        assert!(legacy.state.join("instance").exists());
        assert!(legacy.state.join("fastifypp.log").exists());
        assert!(legacy.state.join("fastifypp.previous.log").exists());
        assert!(!current.state.join("instance").exists());
        assert!(!current.state.join("fastifypp.log").exists());
        assert!(!current.state.join("panic.log").exists());

        // A second pass moves nothing and is quiet.
        let again = migrate_folders(&legacy, &current);
        assert_eq!(again.moved, 0);
        assert!(again.lines.is_empty(), "{:?}", again.lines);

        // The window file moves only when the new profile has none.
        let old_window = root.join("roaming-old").join("app.ron");
        let new_window = root.join("roaming-new").join("data").join("app.ron");
        std::fs::create_dir_all(old_window.parent().unwrap()).unwrap();
        std::fs::write(&old_window, "window").unwrap();
        let moved = migrate_file(&old_window, &new_window);
        assert_eq!(moved.moved, 1);
        assert_eq!(std::fs::read_to_string(&new_window).unwrap(), "window");
        assert!(!old_window.exists());
        std::fs::write(&old_window, "stale").unwrap();
        std::fs::create_dir_all(new_window.parent().unwrap()).unwrap();
        let kept = migrate_file(&old_window, &new_window);
        assert_eq!(kept.moved, 0);
        assert_eq!(std::fs::read_to_string(&new_window).unwrap(), "window");

        std::fs::remove_dir_all(&root).unwrap();
    }
}
