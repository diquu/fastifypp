//! Imports Spicetify theme palettes (`color.ini`) into fastify++'s own
//! palette files.
//!
//! Spicetify themes style the Spotify web client with CSS and JavaScript;
//! those scripts do not run in this native client. Their colour scheme does:
//! each `color.ini` section becomes a palette file in the themes folder,
//! mapping Spotify's interface colours onto fastify++'s liquid-glass palette.

use std::path::{Path, PathBuf};

use egui::Color32;

use crate::i18n::{Locale, gettext};
use crate::theme::Palette;

/// One colour scheme read from a Spicetify `color.ini`.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedTheme {
    /// Display and file stem, such as `Catppuccin` or `Catppuccin (Light)`.
    pub name: String,
    /// The mapped fastify++ palette.
    pub palette: Palette,
}

/// The folders where a Spicetify install keeps its themes, in the order they
/// are searched. `SPICETIFY_THEMES_DIR` overrides the defaults.
pub fn theme_dirs() -> Vec<PathBuf> {
    if let Some(dir) = std::env::var_os("SPICETIFY_THEMES_DIR") {
        return vec![PathBuf::from(dir)];
    }
    let mut dirs = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("spicetify").join("Themes"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(
                PathBuf::from(&home)
                    .join("Library")
                    .join("Application Support")
                    .join("spicetify")
                    .join("Themes"),
            );
            dirs.push(
                PathBuf::from(home)
                    .join(".config")
                    .join("spicetify")
                    .join("Themes"),
            );
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
        if let Some(base) = base {
            dirs.push(base.join("spicetify").join("Themes"));
        }
    }
    dirs
}

/// Parses a Spicetify `color.ini`. Every section with colours becomes one
/// theme; the `Base` section keeps the theme's plain name and any other
/// section is suffixed with its name.
pub fn parse_color_ini(
    theme_name: &str,
    text: &str,
    locale: Locale,
) -> Result<Vec<ImportedTheme>, String> {
    let sections = parse_sections(text);
    if sections.is_empty() {
        return Err(gettext(locale, "{theme_name}: color.ini has no sections")
            .replace("{theme_name}", theme_name));
    }
    let mut themes = Vec::new();
    let filled = sections
        .iter()
        .filter(|(_, colours)| !colours.is_empty())
        .count();
    for (section, colours) in sections {
        if colours.is_empty() {
            continue;
        }
        let palette = palette_from_colors(&colours);
        let name = if filled <= 1 || section.eq_ignore_ascii_case("base") {
            theme_name.to_string()
        } else {
            format!("{theme_name} ({section})")
        };
        themes.push(ImportedTheme { name, palette });
    }
    if themes.is_empty() {
        return Err(gettext(locale, "{theme_name}: color.ini has no colours")
            .replace("{theme_name}", theme_name));
    }
    // Repeated section headers get a numeric suffix so every file has its
    // own name.
    let mut seen = std::collections::BTreeMap::new();
    for theme in &mut themes {
        let count = seen.entry(theme.name.clone()).or_insert(0u32);
        *count += 1;
        if *count > 1 {
            theme.name = format!("{} {}", theme.name, *count);
        }
    }
    Ok(themes)
}

fn parse_sections(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    let mut current: Option<usize> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[')
            && let Some(name) = rest.strip_suffix(']')
        {
            let name = name.trim().to_string();
            if let Some(index) = sections
                .iter()
                .position(|(existing, _)| existing.eq_ignore_ascii_case(&name))
            {
                current = Some(index);
            } else {
                sections.push((name, Vec::new()));
                current = Some(sections.len() - 1);
            }
            continue;
        }
        let Some(index) = current else {
            continue;
        };
        let Some((key, value)) = line.split_once('=').or_else(|| line.split_once(':')) else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().trim_matches('"').trim_matches('\'');
        if key.is_empty() || value.is_empty() {
            continue;
        }
        sections[index].1.push((key, value.to_string()));
    }
    sections
}

fn parse_hex(value: &str) -> Option<Color32> {
    let hex = value
        .trim()
        .trim_start_matches('#')
        .trim_start_matches("0x")
        .trim();
    let expanded;
    let hex = if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        expanded = hex.chars().flat_map(|c| [c, c]).collect::<String>();
        expanded.as_str()
    } else {
        hex
    };
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let [a, r, g, b] = value.to_be_bytes();
    Some(if hex.len() == 6 {
        Color32::from_rgb(r, g, b)
    } else {
        Color32::from_rgba_unmultiplied(r, g, b, a)
    })
}

fn rgb(color: Color32) -> [u8; 3] {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    [r, g, b]
}

fn luminance(color: Color32) -> f32 {
    let [r, g, b] = rgb(color).map(|c| f32::from(c) / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    let [r, g, b] = rgb(color);
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

fn mix(a: Color32, b: Color32, amount: f32) -> Color32 {
    let amount = amount.clamp(0.0, 1.0);
    let [ar, ag, ab] = rgb(a);
    let [br, bg, bb] = rgb(b);
    let blend =
        |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * amount).round() as u8;
    Color32::from_rgb(blend(ar, br), blend(ag, bg), blend(ab, bb))
}

/// Turns one section of Spicetify colours into a fastify++ palette. Missing
/// keys fall back to the dark or light palette that best fits the scheme's
/// background.
pub fn palette_from_colors(colours: &[(String, String)]) -> Palette {
    let get = |name: &str| -> Option<Color32> {
        colours
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| parse_hex(value))
    };
    let raw = |name: &str| -> Option<String> {
        colours
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.trim().to_ascii_lowercase())
    };
    let main = get("main")
        .or_else(|| get("background"))
        .unwrap_or(Color32::from_rgb(0x12, 0x12, 0x12));
    let sidebar = get("sidebar");
    let player = get("player");
    let text = get("text")
        .or_else(|| get("foreground"))
        .unwrap_or(Color32::WHITE);
    // A bright interface background with dark text is a light scheme; an
    // explicit `base = light` or `base = dark` wins when a theme states it.
    let dark_hint = match raw("base").as_deref() {
        Some("light") => false,
        Some("dark") => true,
        _ => luminance(main) < 0.5 && luminance(main) <= luminance(text),
    };
    let base = <Palette as fastframe_theme::Palette>::base(if dark_hint {
        fastframe_theme::Base::Dark
    } else {
        fastframe_theme::Base::Light
    });
    let text = if get("text").is_some() {
        text
    } else if dark_hint {
        Color32::WHITE
    } else {
        Color32::from_rgb(0x18, 0x18, 0x18)
    };
    let secondary = get("subtext").unwrap_or_else(|| mix(text, main, 0.35));
    let dim = get("misc")
        .or_else(|| get("button-disabled"))
        .unwrap_or_else(|| mix(text, main, 0.55));
    let accent = get("button")
        .or_else(|| get("tab-active"))
        .or_else(|| get("notification"))
        .unwrap_or(base.accent);
    let accent_hover = get("button-active")
        .or_else(|| get("tab-active"))
        .unwrap_or_else(|| mix(accent, Color32::WHITE, 0.22));
    let on_accent = if luminance(accent) > 0.58 {
        Color32::from_rgb(0x10, 0x10, 0x10)
    } else {
        Color32::WHITE
    };
    let selected = get("selected-row")
        .or_else(|| get("selected"))
        .unwrap_or_else(|| mix(main, text, 0.22));
    let sidebar_color = sidebar.or(player).unwrap_or_else(|| mix(main, text, 0.05));
    let card = get("card")
        .or_else(|| get("mainTrans"))
        .unwrap_or_else(|| mix(main, text, 0.07));
    let window = with_alpha(main, base.window.a());
    let panel = with_alpha(sidebar_color, base.panel.a());
    let surface = with_alpha(card, base.surface.a());
    let surface_hover = with_alpha(mix(selected, text, 0.08), base.surface_hover.a());
    let surface_active = with_alpha(mix(selected, text, 0.18), base.surface_active.a());
    let outline = with_alpha(mix(text, main, 0.35), base.outline.a());
    let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, base.shadow.a());
    let overlay = with_alpha(mix(main, text, 0.05), base.overlay.a());
    let danger = get("notification-error")
        .or_else(|| get("red"))
        .unwrap_or(base.danger);
    let warning = get("warning")
        .or_else(|| get("yellow"))
        .unwrap_or(base.warning);
    Palette {
        dark: dark_hint,
        window,
        panel,
        surface,
        surface_hover,
        surface_active,
        outline,
        text,
        secondary,
        dim,
        accent,
        accent_hover,
        on_accent,
        danger,
        warning,
        overlay,
        shadow,
        tint: with_alpha(accent, base.tint.a()),
    }
}

fn hex(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 0xff {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

/// Serialises a palette as one of fastify++'s theme files.
pub fn palette_json(palette: &Palette) -> String {
    let colors = serde_json::json!({
        "window": hex(palette.window),
        "panel": hex(palette.panel),
        "surface": hex(palette.surface),
        "surface_hover": hex(palette.surface_hover),
        "surface_active": hex(palette.surface_active),
        "outline": hex(palette.outline),
        "text": hex(palette.text),
        "secondary": hex(palette.secondary),
        "dim": hex(palette.dim),
        "accent": hex(palette.accent),
        "accent_hover": hex(palette.accent_hover),
        "on_accent": hex(palette.on_accent),
        "danger": hex(palette.danger),
        "warning": hex(palette.warning),
        "overlay": hex(palette.overlay),
        "shadow": hex(palette.shadow),
        "tint": hex(palette.tint),
    });
    let file = serde_json::json!({
        "base": if palette.dark { "dark" } else { "light" },
        "colors": colors,
    });
    let mut text = serde_json::to_string_pretty(&file).unwrap_or_default();
    text.push('\n');
    text
}

fn sanitise_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.' | '(' | ')') {
            out.push(ch);
        } else if ch.is_whitespace() {
            out.push(' ');
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim().trim_matches('.').trim();
    let mut short: String = trimmed.chars().take(64).collect();
    if short.is_empty() {
        short = "Theme".to_string();
    }
    short
}

/// Writes every imported section as `<themes_dir>/Spicetify <name>.json` and
/// returns the file names written.
pub fn write_palettes(
    themes_dir: &Path,
    theme_name: &str,
    text: &str,
    locale: Locale,
) -> Result<Vec<String>, String> {
    let imported = parse_color_ini(theme_name, text, locale)?;
    std::fs::create_dir_all(themes_dir).map_err(|error| {
        gettext(locale, "could not create the themes folder: {error}")
            .replace("{error}", &error.to_string())
    })?;
    let mut written = Vec::new();
    for theme in imported {
        let filename = format!("Spicetify {}.json", sanitise_name(&theme.name));
        let path = themes_dir.join(&filename);
        std::fs::write(&path, palette_json(&theme.palette)).map_err(|error| {
            gettext(locale, "could not write {path}: {error}")
                .replace("{path}", &path.display().to_string())
                .replace("{error}", &error.to_string())
        })?;
        written.push(filename);
    }
    Ok(written)
}

/// Imports every `color.ini` under the Spicetify themes folders into
/// `themes_dir`. Returns the filenames written and how many theme folders
/// were read.
pub fn import_installed(themes_dir: &Path, locale: Locale) -> Result<Vec<String>, String> {
    let roots = theme_dirs();
    let mut files = Vec::new();
    for root in &roots {
        collect_color_inis(root, &mut files);
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        return Err(
            gettext(locale, "no Spicetify themes with a color.ini were found").into_owned(),
        );
    }
    let mut written = Vec::new();
    let mut errors = Vec::new();
    for color_ini in &files {
        let folder = color_ini.parent().unwrap_or(color_ini);
        let name = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Spicetify".to_string());
        let text = match std::fs::read_to_string(color_ini) {
            Ok(text) => text,
            Err(error) => {
                errors.push(format!("{}: {error}", color_ini.display()));
                continue;
            }
        };
        match write_palettes(themes_dir, &name, &text, locale) {
            Ok(names) => written.extend(names),
            Err(error) => errors.push(error),
        }
    }
    if written.is_empty() {
        return Err(errors.first().cloned().unwrap_or_else(|| {
            gettext(locale, "no Spicetify theme could be imported").into_owned()
        }));
    }
    log::info!(
        "imported {} Spicetify palette files from {} color.ini files",
        written.len(),
        files.len()
    );
    for error in errors {
        log::warn!("Spicetify import skipped {error}");
    }
    Ok(written)
}

fn collect_color_inis(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for child in children {
        if child.is_file() {
            if child
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("color.ini"))
            {
                out.push(child);
            }
        } else if child.is_dir() {
            let color = child.join("color.ini");
            if color.is_file() {
                out.push(color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATPPUCCIN: &str = r#"
[Base]
text               = CDD6F4
subtext            = A6ADC8
main               = 1E1E2E
mainTrans          = 11111B
sidebar            = 181825
player             = 181825
card               = 313244
shadow             = 000000
selected-row       = 585B70
button             = CBA6F7
button-active      = B4BEFE
button-disabled    = 6C7086
tab-active         = CBA6F7
notification       = CBA6F7
notification-error = F38BA8
misc               = 7F849C

[Light]
text               = 4C4F69
subtext            = 5C5F77
main               = EFF1F5
sidebar            = E6E9EF
player             = E6E9EF
card               = DCE0E8
selected-row       = CCD0DA
button             = 8839EF
button-active      = 7287FD
notification-error = D20F39
misc               = 9CA0B0
"#;

    #[test]
    fn a_spicetify_color_ini_becomes_dark_and_light_palettes() {
        let themes = parse_color_ini("Catppuccin", CATPPUCCIN, Locale::English).unwrap();
        assert_eq!(themes.len(), 2);
        let dark = &themes[0];
        assert_eq!(dark.name, "Catppuccin");
        assert!(dark.palette.dark);
        assert_eq!(dark.palette.text, Color32::from_rgb(0xCD, 0xD6, 0xF4));
        assert_eq!(dark.palette.accent, Color32::from_rgb(0xCB, 0xA6, 0xF7));
        assert_eq!(dark.palette.danger, Color32::from_rgb(0xF3, 0x8B, 0xA8));
        assert_eq!(dark.palette.window.a(), Palette::dark().window.a());
        assert_eq!(dark.palette.overlay.a(), Palette::dark().overlay.a());
        let light = &themes[1];
        assert_eq!(light.name, "Catppuccin (Light)");
        assert!(!light.palette.dark);
        assert_eq!(light.palette.text, Color32::from_rgb(0x4C, 0x4F, 0x69));
        assert_eq!(light.palette.accent, Color32::from_rgb(0x88, 0x39, 0xEF));
    }

    #[test]
    fn a_single_base_section_keeps_the_theme_name() {
        let themes = parse_color_ini(
            "Nord",
            "[Base]\nmain = 2E3440\ntext = ECEFF4\nbutton = 88C0D0\n",
            Locale::English,
        )
        .unwrap();
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].name, "Nord");
        assert!(themes[0].palette.dark);
        assert_eq!(
            themes[0].palette.accent,
            Color32::from_rgb(0x88, 0xC0, 0xD0)
        );
        assert_eq!(
            themes[0].palette.secondary,
            mix(
                Color32::from_rgb(0xEC, 0xEF, 0xF4),
                Color32::from_rgb(0x2E, 0x34, 0x40),
                0.35
            )
        );
    }

    #[test]
    fn palette_files_round_trip_through_the_theme_parser() {
        let themes = parse_color_ini("Catppuccin", CATPPUCCIN, Locale::English).unwrap();
        for theme in themes {
            let json = palette_json(&theme.palette);
            let parsed: Palette = fastframe_theme::parse_palette(&json).unwrap();
            assert_eq!(parsed, theme.palette, "{}", theme.name);
        }
    }

    #[test]
    fn writing_palettes_creates_theme_files() {
        let root = std::env::temp_dir().join(format!(
            "fastifypp-spicetify-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let written = write_palettes(&root, "Catppuccin", CATPPUCCIN, Locale::English).unwrap();
        assert_eq!(
            written,
            vec![
                "Spicetify Catppuccin.json".to_string(),
                "Spicetify Catppuccin (Light).json".to_string()
            ]
        );
        let text = std::fs::read_to_string(root.join(&written[0])).unwrap();
        let palette: Palette = fastframe_theme::parse_palette(&text).unwrap();
        assert!(palette.dark);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn bad_input_reports_an_error() {
        assert!(parse_color_ini("Empty", "", Locale::English).is_err());
        assert!(parse_color_ini("Blank", "[Base]\n", Locale::English).is_err());
    }

    #[test]
    fn import_finds_nested_color_ini_files() {
        let root = std::env::temp_dir().join(format!(
            "fastifypp-spicetify-scan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let spicetify = root.join("Themes").join("Nord");
        let output = root.join("themes");
        std::fs::create_dir_all(&spicetify).unwrap();
        std::fs::write(
            spicetify.join("color.ini"),
            "[Base]\nmain = 2E3440\ntext = ECEFF4\nbutton = 88C0D0\n",
        )
        .unwrap();
        let mut files = Vec::new();
        collect_color_inis(&root.join("Themes"), &mut files);
        assert_eq!(files, vec![spicetify.join("color.ini")]);
        let written = write_palettes(
            &output,
            "Nord",
            &std::fs::read_to_string(&files[0]).unwrap(),
            Locale::English,
        )
        .unwrap();
        assert_eq!(written, vec!["Spicetify Nord.json".to_string()]);
        assert!(output.join(&written[0]).is_file());
        std::fs::remove_dir_all(root).ok();
    }
}
