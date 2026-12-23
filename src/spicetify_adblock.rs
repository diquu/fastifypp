//! Installs the bundled ad-blocking extension into a Spicetify setup and
//! applies it.
//!
//! The extension is adblockify from rxri/spicetify-extensions (MIT), vendored
//! under `assets/spicetify/fastifypp-adblock.js`. It blocks Spotify's audio
//! and interface ads and enables the Premium client state inside the Spotify
//! desktop client. fastify++ only writes the extension into the local
//! Spicetify install, enables it in `config-xpui.ini`, and runs
//! `spicetify apply`.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::i18n::{Locale, gettext};

/// How long `spicetify apply` may run before it is stopped. The CLI can
/// wait on Spotify or a shell prompt, so it is bounded like any subprocess.
const APPLY_TIMEOUT: Duration = Duration::from_secs(60);
const OUTPUT_LIMIT: usize = 64 * 1024;

/// File name Spicetify loads from its `Extensions` folder.
pub const EXTENSION_FILE: &str = "fastifypp-adblock.js";
/// Spicetify's settings file.
pub const CONFIG_FILE: &str = "config-xpui.ini";
/// The vendored extension source.
pub const EXTENSION_SOURCE: &str = include_str!("../assets/spicetify/fastifypp-adblock.js");

/// What an install placed and whether `spicetify apply` succeeded.
#[derive(Debug)]
pub struct Installed {
    /// The extension file written under the Spicetify `Extensions` folder.
    pub extension: PathBuf,
    /// The result of running `spicetify apply` after enabling the extension.
    pub applied: Result<(), String>,
}

/// Folders where Spicetify keeps `config-xpui.ini`, in search order.
/// `SPICETIFY_CONFIG_DIR` overrides the platform defaults.
pub fn config_roots() -> Vec<PathBuf> {
    if let Some(dir) = std::env::var_os("SPICETIFY_CONFIG_DIR") {
        return vec![PathBuf::from(dir)];
    }
    let mut roots = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            roots.push(PathBuf::from(appdata).join("spicetify"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            roots.push(PathBuf::from(xdg).join("spicetify"));
        } else if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(&home).join(".config").join("spicetify"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(home).join(".spicetify"));
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
        if let Some(base) = base {
            roots.push(base.join("spicetify"));
        }
    }
    roots
}

/// The first Spicetify config folder that has a `config-xpui.ini`.
pub fn find_config_root() -> Option<PathBuf> {
    config_roots()
        .into_iter()
        .find(|root| root.join(CONFIG_FILE).is_file())
}

/// Installs the bundled extension into the local Spicetify config, enables it,
/// and then runs `spicetify apply`. A missing Spicetify install or an install
/// failure is an error; an apply failure keeps the installed extension and is
/// reported in [`Installed::applied`].
pub fn install_installed(locale: Locale) -> Result<Installed, String> {
    let root = find_config_root().ok_or_else(|| {
        gettext(
            locale,
            "Spicetify was not found: config-xpui.ini is missing",
        )
        .into_owned()
    })?;
    let extension = install_in(&root, locale)?;
    let applied = apply(locale);
    Ok(Installed { extension, applied })
}

/// Writes the extension into `root/Extensions` and adds it to the
/// `[AdditionalOptions] extensions` list in `root/config-xpui.ini`.
/// Existing entries and the rest of the file are preserved.
pub fn install_in(root: &Path, locale: Locale) -> Result<PathBuf, String> {
    let config = root.join(CONFIG_FILE);
    let text = std::fs::read_to_string(&config).map_err(|error| {
        gettext(locale, "could not read {path}: {error}")
            .replace("{path}", &config.display().to_string())
            .replace("{error}", &error.to_string())
    })?;
    let updated = enable_extension(&text, EXTENSION_FILE);
    let extension = root.join("Extensions").join(EXTENSION_FILE);
    fastframe_file::write(&extension, EXTENSION_SOURCE).map_err(|error| {
        gettext(locale, "could not write {path}: {error}")
            .replace("{path}", &extension.display().to_string())
            .replace("{error}", &error.to_string())
    })?;
    if updated != text {
        fastframe_file::write(&config, updated).map_err(|error| {
            gettext(locale, "could not write {path}: {error}")
                .replace("{path}", &config.display().to_string())
                .replace("{error}", &error.to_string())
        })?;
    }
    log::info!(
        "installed Spicetify ad blocker {} and enabled {}",
        EXTENSION_FILE,
        EXTENSION_FILE
    );
    Ok(extension)
}

enum ApplyError {
    /// This candidate path does not exist; try the next one.
    NotFound,
    /// The program ran and failed, or could not be started.
    Failed(String),
}

fn apply(locale: Locale) -> Result<(), String> {
    for program in spicetify_programs() {
        match run_apply(&program, locale) {
            Ok(()) => return Ok(()),
            Err(ApplyError::NotFound) => {}
            Err(ApplyError::Failed(message)) => return Err(message),
        }
    }
    Err(gettext(
        locale,
        "the spicetify command was not found; run spicetify apply in a terminal",
    )
    .into_owned())
}

fn run_apply(program: &Path, locale: Locale) -> Result<(), ApplyError> {
    let mut command = Command::new(program);
    command
        .arg("apply")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApplyError::NotFound);
        }
        Err(error) => {
            return Err(ApplyError::Failed(
                gettext(locale, "could not run spicetify: {error}")
                    .replace("{error}", &error.to_string()),
            ));
        }
    };
    // Drain both pipes to EOF while keeping only the first OUTPUT_LIMIT bytes,
    // so a chatty or stuck `spicetify apply` cannot fill a pipe or the disk.
    let stdout = child
        .stdout
        .take()
        .map(|pipe| std::thread::spawn(move || read_capped(pipe)));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| std::thread::spawn(move || read_capped(pipe)));
    let deadline = Instant::now() + APPLY_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(ApplyError::Failed(
                    gettext(locale, "spicetify apply timed out after {seconds} seconds")
                        .replace("{seconds}", &APPLY_TIMEOUT.as_secs().to_string()),
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(ApplyError::Failed(
                    gettext(locale, "could not run spicetify: {error}")
                        .replace("{error}", &error.to_string()),
                ));
            }
        }
    };
    let stdout = stdout
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr = stderr
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let status = status?;
    if status.success() {
        return Ok(());
    }
    let detail = output_detail(&status, &stdout, &stderr);
    Err(ApplyError::Failed(
        gettext(locale, "spicetify apply failed: {error}").replace("{error}", &detail),
    ))
}

fn read_capped(mut reader: impl std::io::Read) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let remaining = OUTPUT_LIMIT.saturating_sub(bytes.len());
                if remaining > 0 {
                    bytes.extend_from_slice(&buffer[..read.min(remaining)]);
                }
            }
        }
    }
    bytes
}

fn spicetify_programs() -> Vec<PathBuf> {
    let mut programs = vec![PathBuf::from("spicetify")];
    #[cfg(target_os = "windows")]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let fallback = PathBuf::from(local).join("spicetify").join("spicetify.exe");
        if fallback.is_file() {
            programs.push(fallback);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let fallback = PathBuf::from(home)
                .join(".local")
                .join("bin")
                .join("spicetify");
            if fallback.is_file() {
                programs.push(fallback);
            }
        }
        for candidate in [
            "/usr/local/bin/spicetify",
            "/opt/homebrew/bin/spicetify",
            "/usr/bin/spicetify",
        ] {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                programs.push(path);
            }
        }
    }
    programs
}

fn output_detail(status: &ExitStatus, stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::new();
    if !stderr.is_empty() {
        text.push_str(&String::from_utf8_lossy(stderr));
    }
    if !stdout.is_empty() {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&String::from_utf8_lossy(stdout));
    }
    let text = text.trim();
    if text.is_empty() {
        return format!("exit status {status}");
    }
    const LIMIT: usize = 400;
    if text.chars().count() > LIMIT {
        let short: String = text.chars().take(LIMIT).collect();
        format!("{short}...")
    } else {
        text.to_string()
    }
}

/// Adds `name` to the `[AdditionalOptions] extensions` value while keeping
/// every other line, entry, and line ending intact. A file that already lists
/// the extension is returned unchanged.
pub fn enable_extension(config: &str, name: &str) -> String {
    // Spicetify on Windows can save config-xpui.ini with a UTF-8 byte order
    // mark. Keep it at the front instead of losing the first section header.
    if let Some(rest) = config.strip_prefix('\u{feff}') {
        return format!("\u{feff}{}", enable_extension(rest, name));
    }
    let eol = if config.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut lines: Vec<String> = config.split_inclusive('\n').map(str::to_string).collect();
    let mut section_start = None;
    let mut section_end = lines.len();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
            continue;
        }
        if section_start.is_some() {
            section_end = index;
            break;
        }
        if trimmed[1..trimmed.len() - 1]
            .trim()
            .eq_ignore_ascii_case("AdditionalOptions")
        {
            section_start = Some(index);
        }
    }

    if let Some(start) = section_start {
        for line in &mut lines[start + 1..section_end] {
            let Some(eq) = line.find('=') else {
                continue;
            };
            let key = line[..eq].trim();
            if !key.eq_ignore_ascii_case("extensions") {
                continue;
            }
            let newline = if line.ends_with("\r\n") {
                "\r\n"
            } else if line.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            let body = &line[..line.len() - newline.len()];
            let (lhs, rhs) = body.split_at(eq + 1);
            let existing: Vec<&str> = rhs
                .split('|')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .collect();
            if existing
                .iter()
                .any(|entry| entry.eq_ignore_ascii_case(name))
            {
                return config.to_string();
            }
            let value = if existing.is_empty() {
                name.to_string()
            } else {
                format!("{} | {}", existing.join(" | "), name)
            };
            let spacing = if rhs.chars().next().is_some_and(char::is_whitespace) {
                " "
            } else {
                ""
            };
            *line = format!("{lhs}{spacing}{value}{newline}");
            return lines.concat();
        }

        // The section exists but has no extensions key. Insert it before the
        // next section, or at the end of the file when this is the last one.
        let insert_at = section_end;
        if insert_at > 0 && !lines[insert_at - 1].ends_with('\n') {
            lines[insert_at - 1].push_str(eol);
        }
        lines.insert(insert_at, format!("extensions = {name}{eol}"));
        return lines.concat();
    }

    // No AdditionalOptions section: add one at the end of the file.
    let mut updated = config.to_string();
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push_str(eol);
    }
    updated.push_str("[AdditionalOptions]");
    updated.push_str(eol);
    updated.push_str("extensions = ");
    updated.push_str(name);
    updated.push_str(eol);
    updated
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "fastifypp-spicetify-adblock-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn existing_extensions_are_kept_and_the_new_one_is_appended() {
        let config = "[Setting]\r\ninject_css = 1\r\n\r\n[AdditionalOptions]\r\nextensions = autoSkipExplicit.js | adblock.js\r\ncustom_apps = marketplace\r\n";
        let updated = enable_extension(config, EXTENSION_FILE);
        assert_eq!(
            updated,
            "[Setting]\r\ninject_css = 1\r\n\r\n[AdditionalOptions]\r\nextensions = autoSkipExplicit.js | adblock.js | fastifypp-adblock.js\r\ncustom_apps = marketplace\r\n"
        );
        assert_eq!(enable_extension(&updated, EXTENSION_FILE), updated);
    }

    #[test]
    fn an_empty_extensions_value_gets_only_the_new_name() {
        let config = "[AdditionalOptions]\nextensions = \ncustom_apps = marketplace\n";
        assert_eq!(
            enable_extension(config, EXTENSION_FILE),
            "[AdditionalOptions]\nextensions = fastifypp-adblock.js\ncustom_apps = marketplace\n"
        );
    }

    #[test]
    fn a_missing_extensions_key_is_added_to_the_section() {
        let config = "[AdditionalOptions]\ncustom_apps = marketplace\n[Patch]\n";
        assert_eq!(
            enable_extension(config, EXTENSION_FILE),
            "[AdditionalOptions]\ncustom_apps = marketplace\nextensions = fastifypp-adblock.js\n[Patch]\n"
        );
    }

    #[test]
    fn a_missing_section_is_added_at_the_end() {
        let config = "[Setting]\ninject_css = 1";
        assert_eq!(
            enable_extension(config, EXTENSION_FILE),
            "[Setting]\ninject_css = 1\n[AdditionalOptions]\nextensions = fastifypp-adblock.js\n"
        );
    }

    #[test]
    fn a_byte_order_mark_is_kept_and_does_not_hide_the_section() {
        let config = "\u{feff}[AdditionalOptions]\nextensions = other.js\n";
        assert_eq!(
            enable_extension(config, EXTENSION_FILE),
            "\u{feff}[AdditionalOptions]\nextensions = other.js | fastifypp-adblock.js\n"
        );
    }

    #[test]
    fn an_uninstalled_spicetify_program_is_not_found() {
        let missing = std::env::temp_dir().join(format!(
            "fastifypp-no-such-spicetify-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        assert!(matches!(
            run_apply(&missing, Locale::English),
            Err(ApplyError::NotFound)
        ));
    }

    #[test]
    fn captured_output_is_capped() {
        use std::io::Read;
        let long = std::io::repeat(b'x').take(OUTPUT_LIMIT as u64 + 512);
        assert_eq!(read_capped(long).len(), OUTPUT_LIMIT);
        let short = std::io::repeat(b'y').take(128);
        assert_eq!(read_capped(short).len(), 128);
    }

    #[test]
    fn adblock_extension_source_includes_its_license() {
        assert!(EXTENSION_SOURCE.contains("MIT License"));
        assert!(EXTENSION_SOURCE.contains("Copyright (c) 2024 ririxi"));
        assert!(EXTENSION_SOURCE.contains("THE SOFTWARE IS PROVIDED \"AS IS\""));
    }

    #[test]
    fn install_writes_the_script_and_enables_it_once() {
        let root = temp_root("install");
        let config = root.join(CONFIG_FILE);
        std::fs::write(
            &config,
            "[AdditionalOptions]\nextensions = other.js\ncustom_apps = marketplace\n",
        )
        .unwrap();
        let extension = install_in(&root, Locale::English).unwrap();
        assert_eq!(extension, root.join("Extensions").join(EXTENSION_FILE));
        assert!(extension.is_file());
        assert!(
            std::fs::read_to_string(&extension)
                .unwrap()
                .contains("adblockify")
        );
        let first = std::fs::read_to_string(&config).unwrap();
        assert!(first.contains("extensions = other.js | fastifypp-adblock.js\n"));
        install_in(&root, Locale::English).unwrap();
        assert_eq!(std::fs::read_to_string(&config).unwrap(), first);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn install_reports_a_missing_config_file() {
        let root = temp_root("missing");
        let error = install_in(&root, Locale::English).unwrap_err();
        assert!(error.contains("config-xpui.ini"));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn adblock_extension_source_is_the_bundled_script() {
        assert!(EXTENSION_SOURCE.contains("Spicetify"));
        assert!(EXTENSION_SOURCE.contains("putOverridesValues"));
        assert!(EXTENSION_SOURCE.contains("fastifypp-adblock.js"));
    }
}
