//! The command palette opened with Ctrl+K, for running a command by name.

use std::borrow::Cow;

use egui::{Align2, CornerRadius, Frame, Margin, Modifiers, Order, Sense, Stroke, vec2};

use crate::app::App;
use crate::i18n::{Locale, gettext};
use crate::model::{Action, Page};
use crate::theme::{self, Icon};

use super::keys::platform_shortcut;
use super::widgets;

const INPUT_ID: &str = "command-palette-input";
const WIDTH: f32 = 560.0;
/// At most this many recent commands lead the empty palette.
const RECENT_COMMANDS_SHOWN: usize = 5;
/// At most this many recent searches follow them.
const RECENT_SEARCHES_SHOWN: usize = 5;

/// A library page the palette browses in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PalettePage {
    Playlists,
    Albums,
    Artists,
    Podcasts,
    Episodes,
}

impl PalettePage {
    fn title(self, locale: Locale) -> Cow<'static, str> {
        match self {
            Self::Playlists => gettext(locale, "Playlists"),
            Self::Albums => gettext(locale, "Albums"),
            Self::Artists => gettext(locale, "Artists"),
            Self::Podcasts => gettext(locale, "Podcasts"),
            Self::Episodes => gettext(locale, "Episodes"),
        }
    }
}

/// What choosing a command does.
#[derive(Clone, Debug)]
pub(super) enum Target {
    Action(Action),
    /// Browses a library page in the palette instead of closing it.
    Page(PalettePage),
    /// Runs a recent search again.
    Search(String),
}

/// One command the palette can run.
#[derive(Clone, Debug)]
pub(super) struct Command {
    pub id: Cow<'static, str>,
    pub label: Cow<'static, str>,
    /// Extra text shown beside the label, such as an album's artists, and
    /// searched along with it.
    pub detail: Cow<'static, str>,
    pub group: &'static str,
    pub keywords: &'static str,
    pub icon: Icon,
    pub shortcut: Option<&'static str>,
    pub target: Target,
    /// Whether running it should be remembered in the Recent section.
    pub record: bool,
}

/// The localized heading for a command group.
fn group_label(locale: Locale, group: &'static str) -> Cow<'static, str> {
    match group {
        "Go to" => gettext(locale, "Go to"),
        "Playback" => gettext(locale, "Playback"),
        "Panels" => gettext(locale, "Panels"),
        "Library" => gettext(locale, "Library"),
        "Now playing" => gettext(locale, "Now playing"),
        _ => Cow::Borrowed(group),
    }
}

/// A palette command that runs `action` and is remembered in Recent.
fn cmd(
    id: &'static str,
    label: Cow<'static, str>,
    group: &'static str,
    keywords: &'static str,
    icon: Icon,
    shortcut: Option<&'static str>,
    action: Action,
) -> Command {
    Command {
        id: Cow::Borrowed(id),
        label,
        detail: Cow::Borrowed(""),
        group,
        keywords,
        icon,
        shortcut,
        target: Target::Action(action),
        record: true,
    }
}

/// A palette command that browses `page` in place.
fn browse(
    id: &'static str,
    label: Cow<'static, str>,
    keywords: &'static str,
    icon: Icon,
    page: PalettePage,
) -> Command {
    Command {
        id: Cow::Borrowed(id),
        label,
        detail: Cow::Borrowed(""),
        group: "Library",
        keywords,
        icon,
        shortcut: None,
        target: Target::Page(page),
        record: true,
    }
}

/// The commands shown for `app`, in the order the palette lists them.
pub(super) fn commands(app: &App, locale: Locale) -> Vec<Command> {
    let go = "Go to";
    let play = "Playback";
    let panels = "Panels";
    let mut list = vec![
        cmd(
            "go.home",
            gettext(locale, "Home"),
            go,
            "main start dashboard",
            Icon::House,
            Some(platform_shortcut("Ctrl+H", "Cmd+Shift+H")),
            Action::Open(Page::Home),
        ),
        cmd(
            "go.search",
            gettext(locale, "Search"),
            go,
            "find lookup",
            Icon::Search,
            Some(platform_shortcut("Ctrl+F", "Cmd+F")),
            Action::FocusSearch,
        ),
        cmd(
            "go.liked",
            gettext(locale, "Liked Songs"),
            go,
            "favorites favourites saved heart library",
            Icon::Heart,
            Some(platform_shortcut("Ctrl+L", "Cmd+L")),
            Action::Open(Page::LikedSongs),
        ),
        cmd(
            "go.listen_later",
            gettext(locale, "Listen Later"),
            go,
            "bookmark inbox saved for later queue up next",
            Icon::Bookmark,
            None,
            Action::Open(Page::ListenLater),
        ),
        cmd(
            "go.history",
            gettext(locale, "History"),
            go,
            "recent recently played listening",
            Icon::Clock,
            None,
            Action::Open(Page::History),
        ),
        cmd(
            "go.stats",
            gettext(locale, "Statistics"),
            go,
            "stats listening wrapped",
            Icon::TrendingUp,
            None,
            Action::Open(Page::Stats),
        ),
        cmd(
            "go.notifications",
            gettext(locale, "Notifications"),
            go,
            "alerts toast errors bell",
            Icon::Bell,
            None,
            Action::Open(Page::Notifications),
        ),
        cmd(
            "go.settings",
            gettext(locale, "Settings"),
            go,
            "preferences options configuration config",
            Icon::Settings,
            Some(platform_shortcut("Ctrl+,", "Cmd+,")),
            Action::Open(Page::Settings),
        ),
    ];
    let (play_label, play_icon) = if app.believed_playing() {
        (gettext(locale, "Pause"), Icon::PauseFilled)
    } else {
        (gettext(locale, "Play"), Icon::PlayFilled)
    };
    list.extend([
        cmd(
            "play.toggle",
            play_label,
            play,
            "resume pause",
            play_icon,
            Some("Space"),
            Action::TogglePlay,
        ),
        cmd(
            "play.next",
            gettext(locale, "Next song"),
            play,
            "skip forward track",
            Icon::SkipForward,
            Some(platform_shortcut("Ctrl+→", "Cmd+→")),
            Action::Next,
        ),
        cmd(
            "play.previous",
            gettext(locale, "Previous song"),
            play,
            "skip back track",
            Icon::SkipBack,
            Some(platform_shortcut("Ctrl+←", "Cmd+←")),
            Action::Previous,
        ),
        cmd(
            "play.shuffle",
            gettext(locale, "Shuffle"),
            play,
            "random mix",
            Icon::Shuffle,
            Some("S"),
            Action::ToggleShuffle,
        ),
        cmd(
            "play.repeat",
            gettext(locale, "Repeat"),
            play,
            "loop",
            Icon::Repeat,
            Some("R"),
            Action::CycleRepeat,
        ),
        cmd(
            "play.mute",
            gettext(locale, "Mute or unmute"),
            play,
            "sound volume audio",
            Icon::VolumeX,
            Some("M"),
            Action::ToggleMute,
        ),
        cmd(
            "play.volume_up",
            gettext(locale, "Volume up"),
            play,
            "sound audio louder",
            Icon::Volume2,
            Some(platform_shortcut("Ctrl+↑", "Cmd+↑")),
            Action::VolumeBy(5),
        ),
        cmd(
            "play.volume_down",
            gettext(locale, "Volume down"),
            play,
            "sound audio quieter",
            Icon::Volume1,
            Some(platform_shortcut("Ctrl+↓", "Cmd+↓")),
            Action::VolumeBy(-5),
        ),
        cmd(
            "panel.queue",
            gettext(locale, "Show the queue"),
            panels,
            "up next playing",
            Icon::ListMusic,
            Some("Q"),
            Action::ToggleQueuePanel,
        ),
        cmd(
            "panel.lyrics",
            gettext(locale, "Show the lyrics"),
            panels,
            "words karaoke text",
            Icon::Mic,
            Some("L"),
            Action::ToggleLyricsPanel,
        ),
        cmd(
            "panel.lyrics_fullscreen",
            gettext(locale, "Full screen lyrics"),
            panels,
            "karaoke words",
            Icon::Expand,
            Some("F"),
            Action::SetLyricsFullscreen(app.lyrics_fullscreen.is_none()),
        ),
        cmd(
            "panel.sidebar",
            gettext(locale, "Show or hide the sidebar"),
            panels,
            "layout navigation",
            Icon::PanelLeft,
            Some(platform_shortcut("Ctrl+B", "Cmd+B")),
            Action::ToggleSidebar,
        ),
        cmd(
            "panel.mini",
            gettext(locale, "Mini player"),
            panels,
            "winamp compact window",
            Icon::Monitor,
            Some(platform_shortcut("Ctrl+M", "Cmd+Shift+M")),
            Action::ToggleWinampWindow,
        ),
    ]);
    list.extend([
        browse(
            "library.playlists",
            gettext(locale, "Playlists"),
            "library playlists",
            Icon::ListMusic,
            PalettePage::Playlists,
        ),
        browse(
            "library.albums",
            gettext(locale, "Albums"),
            "library albums records",
            Icon::Disc,
            PalettePage::Albums,
        ),
        browse(
            "library.artists",
            gettext(locale, "Artists"),
            "library artists bands singers",
            Icon::Users,
            PalettePage::Artists,
        ),
        browse(
            "library.podcasts",
            gettext(locale, "Podcasts"),
            "library podcasts shows",
            Icon::Mic,
            PalettePage::Podcasts,
        ),
        browse(
            "library.episodes",
            gettext(locale, "Episodes"),
            "library episodes",
            Icon::AudioLines,
            PalettePage::Episodes,
        ),
    ]);
    if let Some(now) = app.now_playing() {
        let current = "Now playing";
        if let Some(id) = now.artists.first().and_then(|artist| artist.id.clone()) {
            list.push(cmd(
                "now.artist",
                gettext(locale, "Go to the playing artist"),
                current,
                "current playing",
                Icon::Mic,
                Some(platform_shortcut("Ctrl+Shift+A", "Cmd+Shift+A")),
                Action::Open(Page::Artist(id)),
            ));
        }
        if let Some(id) = now.album_id.clone() {
            list.push(cmd(
                "now.album",
                gettext(locale, "Go to the playing album"),
                current,
                "current playing",
                Icon::Disc,
                Some(platform_shortcut("Ctrl+Shift+B", "Cmd+Shift+B")),
                Action::Open(Page::Album(id)),
            ));
        }
        if !now.is_episode {
            let (label, icon) = if app.is_saved(&now.uri) == Some(true) {
                (
                    gettext(locale, "Remove from Liked Songs"),
                    Icon::HeartFilled,
                )
            } else {
                (gettext(locale, "Save to Liked Songs"), Icon::Heart)
            };
            list.push(cmd(
                "now.saved",
                label,
                current,
                "like unlike heart favorite",
                icon,
                Some("B"),
                Action::ToggleSaved(now.uri.clone()),
            ));
            let (label, icon, action) = if app.listen_later_contains(&now.uri) {
                (
                    gettext(locale, "Remove from Listen Later"),
                    Icon::BookmarkFilled,
                    Action::RemoveListenLater(now.uri.clone()),
                )
            } else {
                (
                    gettext(locale, "Save to Listen Later"),
                    Icon::Bookmark,
                    Action::CaptureNowPlaying,
                )
            };
            list.push(cmd(
                "now.listen_later",
                label,
                current,
                "bookmark save later inbox",
                icon,
                None,
                action,
            ));
        }
    }
    for view in &app.prefs.saved_views {
        list.push(Command {
            id: Cow::Owned(format!("view.{}", view.id)),
            label: Cow::Owned(view.name.clone()),
            detail: Cow::Borrowed(""),
            group: "Library",
            keywords: "saved view playlists filter sort",
            icon: Icon::Bookmark,
            shortcut: None,
            target: Target::Action(Action::ApplySavedView(view.id.clone())),
            record: true,
        });
    }
    list
}

/// How well `token` matches one lowercased field, adding `bonus` for the
/// field's role. A contiguous match beats a subsequence; word starts and
/// consecutive characters beat matches buried inside a word.
fn token_score(token: &str, field: &str, bonus: i64) -> Option<i64> {
    if token.is_empty() || field.is_empty() {
        return None;
    }
    if let Some(pos) = field.find(token) {
        let before = field[..pos].chars().next_back();
        let after = field[pos + token.len()..].chars().next();
        let starts_word = before.is_none_or(|before| !before.is_alphanumeric());
        let ends_word = after.is_none_or(|after| !after.is_alphanumeric());
        let mut score = 120 + bonus;
        score += if token == field {
            400
        } else if starts_word && ends_word {
            240
        } else if starts_word {
            160
        } else {
            40
        };
        score -= (pos as i64 / 4).min(30);
        return Some(score);
    }
    // A subsequence match across the field, rewarding the characters that
    // fall on word starts and follow each other directly.
    let wanted: Vec<char> = token.chars().collect();
    let mut matched = 0usize;
    let mut previous_index: Option<usize> = None;
    let mut previous_char: Option<char> = None;
    let mut score = 0i64;
    for (index, character) in field.chars().enumerate() {
        if matched == wanted.len() {
            break;
        }
        let starts_word = previous_char.is_none_or(|before| !before.is_alphanumeric());
        if character == wanted[matched] {
            score += 15;
            if starts_word {
                score += 22;
            }
            if let Some(previous) = previous_index {
                if index == previous + 1 {
                    score += 20;
                } else {
                    score -= (index - previous - 1).min(24) as i64;
                }
            }
            previous_index = Some(index);
            matched += 1;
        }
        previous_char = Some(character);
    }
    (matched == wanted.len()).then_some(bonus + score)
}

/// Scores `query` against the command's label, detail, group and keywords.
/// Every whitespace-separated word has to match one of them.
fn match_score(label: &str, detail: &str, group: &str, keywords: &str, query: &str) -> Option<i64> {
    let tokens: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if tokens.is_empty() {
        return Some(0);
    }
    let label = label.to_lowercase();
    let detail = detail.to_lowercase();
    let group = group.to_lowercase();
    let keywords = keywords.to_lowercase();
    let mut total = 0i64;
    for token in &tokens {
        let parts = [
            token_score(token, &label, 180),
            token_score(token, &detail, 90),
            token_score(token, &group, 45),
            token_score(token, &keywords, 15),
        ];
        total += parts.into_iter().flatten().max()?;
    }
    Some(total)
}

impl Command {
    fn score(&self, query: &str) -> Option<i64> {
        match_score(&self.label, &self.detail, self.group, self.keywords, query)
    }
}

/// Whether every word of `query` matches the command's label or group.
#[cfg(test)]
fn matches_query(label: &str, group: &str, query: &str) -> bool {
    match_score(label, "", group, "", query).is_some()
}

/// The commands that fit `query`, best match first. Recently run commands
/// win ties against equally good matches. A blank query keeps the listed
/// order.
fn ranked(commands: &[Command], query: &str, recent_ids: &[String]) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..commands.len()).collect();
    }
    let mut scored: Vec<(usize, i64)> = commands
        .iter()
        .enumerate()
        .filter_map(|(index, command)| {
            let mut score = command.score(query)?;
            if recent_ids.iter().any(|id| id == command.id.as_ref()) {
                score += 300;
            }
            Some((index, score))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.into_iter().map(|(index, _)| index).collect()
}

/// The indices of the commands that fit `query`, best match first.
#[cfg(test)]
pub(super) fn filtered(commands: &[Command], query: &str) -> Vec<usize> {
    ranked(commands, query, &[])
}

/// The commands of one library page, from what the app has loaded.
fn library_commands(app: &App, page: PalettePage) -> Vec<Command> {
    match page {
        PalettePage::Playlists => app
            .library
            .playlists
            .get()
            .into_iter()
            .flatten()
            .map(|playlist| Command {
                id: Cow::Owned(format!("library.playlist:{}", playlist.id)),
                label: Cow::Owned(playlist.name.clone()),
                detail: Cow::Owned(playlist.owner.display_name.clone().unwrap_or_default()),
                group: "",
                keywords: "playlist",
                icon: Icon::ListMusic,
                shortcut: None,
                target: Target::Action(Action::Open(Page::Playlist(playlist.id.clone()))),
                record: false,
            })
            .collect(),
        PalettePage::Albums => app
            .library
            .albums
            .items
            .iter()
            .map(|saved| {
                let album = &saved.album;
                let detail = album
                    .artists
                    .iter()
                    .map(|artist| artist.name.as_str())
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                Command {
                    id: Cow::Owned(format!("library.album:{}", album.id)),
                    label: Cow::Owned(album.name.clone()),
                    detail: Cow::Owned(detail),
                    group: "",
                    keywords: "album",
                    icon: Icon::Disc,
                    shortcut: None,
                    target: Target::Action(Action::Open(Page::Album(album.id.clone()))),
                    record: false,
                }
            })
            .collect(),
        PalettePage::Artists => app
            .library
            .artists
            .items
            .iter()
            .map(|artist| Command {
                id: Cow::Owned(format!("library.artist:{}", artist.id)),
                label: Cow::Owned(artist.name.clone()),
                detail: Cow::Borrowed(""),
                group: "",
                keywords: "artist",
                icon: Icon::Users,
                shortcut: None,
                target: Target::Action(Action::Open(Page::Artist(artist.id.clone()))),
                record: false,
            })
            .collect(),
        PalettePage::Podcasts => app
            .library
            .shows
            .items
            .iter()
            .map(|saved| {
                let show = &saved.show;
                Command {
                    id: Cow::Owned(format!("library.show:{}", show.id)),
                    label: Cow::Owned(show.name.clone()),
                    detail: Cow::Owned(show.publisher.clone()),
                    group: "",
                    keywords: "podcast show",
                    icon: Icon::Mic,
                    shortcut: None,
                    target: Target::Action(Action::Open(Page::Show(show.id.clone()))),
                    record: false,
                }
            })
            .collect(),
        PalettePage::Episodes => app
            .library
            .episodes
            .items
            .iter()
            .map(|saved| {
                let episode = &saved.episode;
                let detail = episode
                    .show
                    .as_ref()
                    .map(|show| show.name.clone())
                    .unwrap_or_default();
                Command {
                    id: Cow::Owned(format!("library.episode:{}", episode.id)),
                    label: Cow::Owned(episode.name.clone()),
                    detail: Cow::Owned(detail),
                    group: "",
                    keywords: "episode podcast",
                    icon: Icon::CirclePlay,
                    shortcut: None,
                    target: Target::Action(Action::PlayEpisode {
                        uri: episode.uri.clone(),
                        resume_ms: episode.resume_ms(),
                    }),
                    record: false,
                }
            })
            .collect(),
    }
}

/// One line in the palette's results list, with the heading that starts its
/// section when it is the first of one.
#[derive(Clone, Debug)]
struct Row {
    header: Option<Cow<'static, str>>,
    command: Command,
}

/// The rows the palette shows for the current page and query, and whether
/// the library page itself was empty.
fn command_rows(app: &App, locale: Locale) -> (Vec<Row>, bool) {
    if let Some(page) = app.palette_path.last().copied() {
        let entries = library_commands(app, page);
        let library_empty = entries.is_empty();
        let ordered: Vec<usize> = if app.palette_query.trim().is_empty() {
            (0..entries.len()).collect()
        } else {
            ranked(&entries, &app.palette_query, &[])
        };
        let rows = ordered
            .into_iter()
            .map(|index| Row {
                header: None,
                command: entries[index].clone(),
            })
            .collect();
        return (rows, library_empty);
    }
    let root = commands(app, locale);
    let mut rows = Vec::new();
    if app.palette_query.trim().is_empty() {
        let mut recent_commands = 0usize;
        for id in &app.prefs.recent_commands {
            if recent_commands == RECENT_COMMANDS_SHOWN {
                break;
            }
            let Some(command) = root
                .iter()
                .find(|command| command.id.as_ref() == id.as_str())
            else {
                continue;
            };
            rows.push(Row {
                header: (recent_commands == 0).then(|| gettext(locale, "Recent")),
                command: command.clone(),
            });
            recent_commands += 1;
        }
        let mut recent_searches = 0usize;
        for search in &app.prefs.recent_searches {
            if recent_searches == RECENT_SEARCHES_SHOWN {
                break;
            }
            let search = search.trim();
            if search.is_empty() {
                continue;
            }
            rows.push(Row {
                header: (recent_searches == 0).then(|| gettext(locale, "Recent searches")),
                command: Command {
                    id: Cow::Owned(format!("recent-search:{search}")),
                    label: Cow::Owned(search.to_string()),
                    detail: Cow::Borrowed(""),
                    group: "Recent searches",
                    keywords: "",
                    icon: Icon::Search,
                    shortcut: None,
                    target: Target::Search(search.to_string()),
                    record: false,
                },
            });
            recent_searches += 1;
        }
        let mut last_group = None;
        for command in root {
            let header = if last_group != Some(command.group) {
                last_group = Some(command.group);
                Some(group_label(locale, command.group))
            } else {
                None
            };
            rows.push(Row { header, command });
        }
    } else {
        let matches = ranked(&root, &app.palette_query, &app.prefs.recent_commands);
        let mut last_group = None;
        for index in matches {
            let command = root[index].clone();
            let header = if last_group != Some(command.group) {
                last_group = Some(command.group);
                Some(group_label(locale, command.group))
            } else {
                None
            };
            rows.push(Row { header, command });
        }
    }
    (rows, false)
}

/// Removes a plain key press from the input and reports whether it was
/// there. Extra modifiers are left alone for the shortcuts that own them.
fn consume_plain_key(input: &mut egui::InputState, key: egui::Key) -> bool {
    let mut found = false;
    input.events.retain(|event| {
        let hit = matches!(
            event,
            egui::Event::Key {
                key: pressed,
                pressed: true,
                modifiers,
                ..
            } if *pressed == key && modifiers.is_none()
        );
        found |= hit;
        !hit
    });
    found
}

/// Closes the palette, forgetting the query, the chosen row and any nested
/// library page.
pub(crate) fn close(app: &mut App) {
    app.palette_open = false;
    app.palette_query.clear();
    app.palette_selected = 0;
    app.palette_path.clear();
}

/// Draws the palette while it is open, reading its own keys and closing on
/// Escape or a click outside.
pub fn show(app: &mut App, ctx: &egui::Context) {
    // Seeded every frame, closed or open, so opening starts from nothing
    // rather than landing on the end state. Reduced motion opens at once.
    let reveal = crate::motion::reveal(
        ctx,
        egui::Id::unique("command-palette-reveal"),
        app.palette_open,
    );
    if !app.palette_open {
        return;
    }
    if app.dialog.is_some() {
        close(app);
        return;
    }
    // Backspace or Left with nothing typed steps out of a nested library
    // page before the text field sees the key.
    if !app.palette_path.is_empty() && app.palette_query.is_empty() {
        let back = ctx.input_mut(|input| {
            consume_plain_key(input, egui::Key::Backspace)
                || consume_plain_key(input, egui::Key::ArrowLeft)
        });
        if back {
            app.palette_path.pop();
            app.palette_query.clear();
            app.palette_selected = 0;
        }
    }
    let palette = app.palette;
    let locale = app.locale;
    let page = app.palette_path.last().copied();
    let (rows, library_empty) = command_rows(app, locale);
    let empty_message = rows.is_empty().then(|| {
        if library_empty {
            gettext(locale, "Nothing here yet")
        } else {
            gettext(locale, "No matching commands")
        }
    });
    // A filter change may leave the chosen row past the end; the arrows
    // then start from the nearest row that exists.
    if rows.is_empty() {
        app.palette_selected = 0;
    } else {
        app.palette_selected = app.palette_selected.min(rows.len() - 1);
    }

    let mut moved = false;
    let mut chosen: Option<usize> = None;
    let mut dismiss = false;
    let mut go_back = false;
    let (down, up, enter, escape) = ctx.input_mut(|input| {
        (
            input.consume_key(Modifiers::NONE, egui::Key::ArrowDown),
            input.consume_key(Modifiers::NONE, egui::Key::ArrowUp),
            input.consume_key(Modifiers::NONE, egui::Key::Enter),
            input.consume_key(Modifiers::NONE, egui::Key::Escape),
        )
    });
    if escape {
        dismiss = true;
    }
    if !rows.is_empty() {
        if down {
            app.palette_selected = (app.palette_selected + 1) % rows.len();
            moved = true;
        }
        if up {
            app.palette_selected = (app.palette_selected + rows.len() - 1) % rows.len();
            moved = true;
        }
        if enter && !dismiss {
            chosen = Some(app.palette_selected);
        }
    }
    let selected_index = app.palette_selected;

    let screen = ctx.content_rect();
    let backdrop = if palette.dark {
        egui::Color32::from_black_alpha(150)
    } else {
        egui::Color32::from_black_alpha(90)
    };
    egui::Area::new(egui::Id::unique("command-palette-backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let response = ui.allocate_rect(screen, Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, crate::motion::fade(backdrop, reveal));
            if response.clicked() {
                dismiss = true;
            }
        });

    let margin = 16.0;
    let width = WIDTH.min((screen.width() - margin * 2.0).max(260.0));
    let row_height = 38.0;
    let results_height = (rows.len() as f32 * row_height
        + rows.iter().filter(|row| row.header.is_some()).count() as f32 * 30.0)
        .min(380.0);
    let area = egui::Area::new(egui::Id::unique("command-palette"))
        .order(Order::Tooltip)
        .anchor(
            Align2::CENTER_TOP,
            vec2(
                0.0,
                (screen.height() * 0.12).clamp(48.0, 120.0) + (1.0 - reveal) * 12.0,
            ),
        );
    area.show(ctx, |ui| {
        ui.set_width(width);
        ui.multiply_opacity(reveal);
        Frame::new()
            .fill(palette.overlay)
            .stroke(Stroke::new(1.0, palette.outline))
            .corner_radius(CornerRadius::same(theme::RADIUS + 4))
            .inner_margin(Margin::same(10))
            .shadow(egui::epaint::Shadow {
                offset: [0, 12],
                blur: 40,
                spread: 0,
                color: palette.shadow,
            })
            .show(ui, |ui| {
                ui.set_width(width - 20.0);
                let field_id = egui::Id::unique(INPUT_ID);
                Frame::new()
                    .fill(palette.surface)
                    .corner_radius(CornerRadius::same(theme::RADIUS))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            theme::icon(ui, Icon::Search, 17.0, palette.secondary);
                            let edit = egui::TextEdit::singleline(&mut app.palette_query)
                                .id(field_id)
                                .frame(egui::Frame::NONE)
                                .hint_text(gettext(locale, "Type a command"))
                                .font(theme::regular(15.0))
                                .text_color(palette.text)
                                .desired_width(f32::INFINITY);
                            let response = widgets::text_edit(ui, locale, edit);
                            response.request_focus();
                        });
                    });
                if let Some(page) = page {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        if theme::pill_button(ui, &palette, &gettext(locale, "Back"), false)
                            .clicked()
                        {
                            go_back = true;
                        }
                        ui.add_space(2.0);
                        theme::text(ui, page.title(locale), theme::medium(13.0), palette.text);
                    });
                }
                ui.add_space(6.0);
                if rows.is_empty() {
                    ui.add_space(14.0);
                    ui.vertical_centered(|ui| {
                        theme::text(
                            ui,
                            empty_message
                                .unwrap_or_else(|| gettext(locale, "No matching commands")),
                            theme::regular(13.5),
                            palette.secondary,
                        );
                    });
                    ui.add_space(14.0);
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("command-palette-results")
                        .max_height(results_height.max(row_height))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (position, row) in rows.iter().enumerate() {
                                if let Some(header) = &row.header {
                                    if position > 0 {
                                        ui.add_space(6.0);
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(8.0);
                                        theme::text(
                                            ui,
                                            header.clone(),
                                            theme::medium(11.0),
                                            palette.dim,
                                        );
                                    });
                                    ui.add_space(2.0);
                                }
                                let command = &row.command;
                                let selected = position == selected_index;
                                let (rect, response) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), row_height),
                                    Sense::click(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        command.label.as_ref(),
                                    )
                                });
                                let hover = crate::motion::hover(
                                    ui.ctx(),
                                    response.id.with(command.id.as_ref()),
                                    response.hovered(),
                                );
                                let fill = if selected {
                                    palette.surface_active
                                } else {
                                    crate::motion::fade(palette.surface_hover, hover)
                                };
                                if fill != egui::Color32::TRANSPARENT && fill.a() > 0 {
                                    ui.painter().rect_filled(
                                        rect,
                                        CornerRadius::same(theme::RADIUS),
                                        fill,
                                    );
                                }
                                let icon_color = if selected {
                                    palette.accent
                                } else {
                                    palette.secondary
                                };
                                theme::paint_icon(
                                    ui,
                                    command.icon,
                                    egui::Rect::from_center_size(
                                        egui::pos2(rect.left() + 24.0, rect.center().y),
                                        egui::Vec2::splat(17.0),
                                    ),
                                    17.0,
                                    icon_color,
                                );
                                let text_left = rect.left() + 44.0;
                                let text_right = if command.shortcut.is_some() {
                                    rect.right() - 96.0
                                } else {
                                    rect.right() - 12.0
                                };
                                let label_pos = egui::pos2(text_left, rect.center().y);
                                let galley = ui.painter().layout(
                                    command.label.to_string(),
                                    theme::medium(14.0),
                                    palette.text,
                                    (text_right - text_left).max(40.0),
                                );
                                let label_width = galley.size().x;
                                ui.painter().galley(
                                    egui::pos2(label_pos.x, label_pos.y - galley.size().y / 2.0),
                                    galley,
                                    palette.text,
                                );
                                if !command.detail.is_empty() {
                                    let detail_left = text_left + label_width + 8.0;
                                    let detail_room = text_right - detail_left;
                                    if detail_room > 16.0 {
                                        let galley = ui.painter().layout(
                                            command.detail.to_string(),
                                            theme::regular(12.5),
                                            palette.dim,
                                            detail_room,
                                        );
                                        ui.painter().galley(
                                            egui::pos2(
                                                detail_left,
                                                rect.center().y - galley.size().y / 2.0,
                                            ),
                                            galley,
                                            palette.dim,
                                        );
                                    }
                                }
                                if let Some(shortcut) = command.shortcut {
                                    let galley = ui.painter().layout_no_wrap(
                                        shortcut.to_string(),
                                        theme::regular(11.5),
                                        palette.dim,
                                    );
                                    let pad = 6.0;
                                    let pill = egui::Rect::from_min_size(
                                        egui::pos2(
                                            rect.right() - galley.size().x - pad * 2.0 - 10.0,
                                            rect.center().y - galley.size().y / 2.0 - 2.0,
                                        ),
                                        vec2(galley.size().x + pad * 2.0, galley.size().y + 4.0),
                                    );
                                    ui.painter().rect_filled(
                                        pill,
                                        CornerRadius::same(5),
                                        palette.surface,
                                    );
                                    ui.painter().galley(
                                        egui::pos2(pill.left() + pad, pill.top() + 2.0),
                                        galley,
                                        palette.dim,
                                    );
                                }
                                if moved && selected {
                                    response.scroll_to_me(Some(egui::Align::Center));
                                }
                                if response.clicked() {
                                    chosen = Some(position);
                                }
                            }
                        });
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    theme::text(
                        ui,
                        gettext(locale, "Enter to run · Esc to close"),
                        theme::regular(11.5),
                        palette.dim,
                    );
                });
            });
    });

    if dismiss {
        close(app);
    } else if go_back {
        app.palette_path.pop();
        app.palette_query.clear();
        app.palette_selected = 0;
        ctx.request_repaint();
    } else if let Some(index) = chosen {
        let Some(row) = rows.into_iter().nth(index) else {
            return;
        };
        let command = row.command;
        match command.target {
            Target::Action(action) => {
                close(app);
                if command.record {
                    app.remember_command(&command.id);
                }
                app.actions.push(action);
            }
            Target::Page(page) => {
                if command.record {
                    app.remember_command(&command.id);
                }
                app.palette_path.push(page);
                app.palette_query.clear();
                app.palette_selected = 0;
                ctx.request_repaint();
            }
            Target::Search(query) => {
                close(app);
                app.actions.push(Action::Search(query));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppOptions;
    use crate::backend::Waker;
    use crate::paths::AppDirs;
    use crate::settings::Settings;

    fn test_app(tag: &str) -> (App, std::path::PathBuf) {
        let root =
            std::env::temp_dir().join(format!("fastifypp-palette-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = AppDirs {
            config: root.join("config"),
            state: root.join("state"),
            cache: root.join("cache"),
        };
        let mut app = App::new(
            &Waker::default(),
            dirs,
            Settings::default(),
            AppOptions {
                media_controls: false,
                restore_sign_in: false,
                tray: false,
                autostart: false,
            },
        );
        crate::demo::populate(&mut app);
        (app, root)
    }

    #[test]
    fn commands_cover_navigation_playback_and_panels_with_unique_labels() {
        let (mut app, root) = test_app("list");
        let list = commands(&app, Locale::English);
        let labels: Vec<&str> = list.iter().map(|command| command.label.as_ref()).collect();
        for needed in [
            "Home",
            "Search",
            "Liked Songs",
            "Listen Later",
            "History",
            "Statistics",
            "Settings",
            "Shuffle",
            "Repeat",
            "Show the queue",
            "Show the lyrics",
        ] {
            assert!(labels.contains(&needed), "missing command {needed}");
        }
        let mut unique = labels.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), labels.len(), "command labels must be unique");
        // Every command that is not one of the two playback labels has a
        // name matching its group in the default locale.
        assert!(matches_query("Liked Songs", "Go to", "liked"));
        assert!(matches_query("Liked Songs", "Go to", "LIKED go"));
        assert!(!matches_query("Liked Songs", "Go to", "queue"));
        assert!(matches_query("Show the queue", "Panels", "queue"));
        assert!(matches_query("Show the queue", "Panels", "  "));
        assert!(filtered(&list, "lyrics").len() >= 2);
        assert!(filtered(&list, "zzzz").is_empty());
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn typing_filters_and_enter_runs_the_highlighted_command_then_closes() {
        let (mut app, root) = test_app("run");
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0));
        let key = |key: egui::Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        app.apply(Action::ToggleCommandPalette, &ctx);
        app.palette_query = "history".into();
        let history = commands(&app, Locale::English)
            .iter()
            .position(|command| command.id == "go.history")
            .expect("History command");
        assert_eq!(
            filtered(&commands(&app, Locale::English), &app.palette_query),
            vec![history],
            "History is the only matching command"
        );
        app.actions.clear();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![key(egui::Key::Enter)],
                ..Default::default()
            },
            |ui| show(&mut app, ui.ctx()),
        );
        output.textures_delta.clear();
        assert!(!app.palette_open);
        assert!(app.palette_query.is_empty());
        assert!(
            matches!(app.actions.as_slice(), [Action::Open(Page::History)]),
            "{:?}",
            app.actions
        );
        assert_eq!(
            app.prefs.recent_commands.first().map(String::as_str),
            Some("go.history"),
            "running a command remembers it"
        );

        // Querying "liked" and pressing Escape closes without doing anything.
        app.actions.clear();
        app.apply(Action::ToggleCommandPalette, &ctx);
        app.palette_query = "liked".into();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![key(egui::Key::Escape)],
                ..Default::default()
            },
            |ui| show(&mut app, ui.ctx()),
        );
        output.textures_delta.clear();
        assert!(!app.palette_open);
        assert!(app.actions.is_empty(), "{:?}", app.actions);
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ctrl_k_opens_and_closes_the_palette_and_blocks_plain_shortcuts_while_open() {
        let (mut app, root) = test_app("keys");
        let command = if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD | Modifiers::COMMAND
        } else {
            Modifiers::CTRL | Modifiers::COMMAND
        };
        let ctx = egui::Context::default();
        let press = |app: &mut App, key: egui::Key, modifiers: Modifiers| {
            app.actions.clear();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ui| super::super::keys::handle(app, ui.ctx()),
            );
            output.textures_delta.clear();
            format!("{:?}", app.actions)
        };
        assert_eq!(
            press(&mut app, egui::Key::K, command),
            format!("{:?}", [Action::ToggleCommandPalette])
        );
        // The action is applied after the frame, as the app does.
        app.apply(Action::ToggleCommandPalette, &ctx);
        assert!(app.palette_open);
        assert_eq!(
            press(&mut app, egui::Key::Q, Modifiers::NONE),
            "[]",
            "plain shortcuts wait while the palette is open"
        );
        assert_eq!(
            press(&mut app, egui::Key::Escape, Modifiers::NONE),
            "[]",
            "Escape is left to the palette"
        );
        assert_eq!(
            press(&mut app, egui::Key::K, command),
            format!("{:?}", [Action::ToggleCommandPalette]),
            "Ctrl+K toggles it closed"
        );
        app.apply(Action::ToggleCommandPalette, &ctx);
        assert!(!app.palette_open);
        assert_eq!(
            press(&mut app, egui::Key::Q, Modifiers::NONE),
            format!("{:?}", [Action::ToggleQueuePanel])
        );
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn fuzzy_matching_prefers_word_starts_and_recent_commands() {
        let (mut app, root) = test_app("ranking");
        let list = commands(&app, Locale::English);
        let settings = list
            .iter()
            .position(|command| command.id == "go.settings")
            .unwrap();
        assert!(
            filtered(&list, "sttngs").contains(&settings),
            "a subsequence finds Settings"
        );
        let history = list
            .iter()
            .position(|command| command.id == "go.history")
            .unwrap();
        assert_eq!(filtered(&list, "history"), vec![history]);
        assert!(filtered(&list, "lyrics").len() >= 2);

        let liked = list
            .iter()
            .position(|command| command.id == "go.liked")
            .unwrap();
        let without = ranked(&list, "liked songs", &[]);
        let with_recent = ranked(&list, "liked songs", &["go.liked".to_string()]);
        assert!(
            with_recent.iter().position(|index| *index == liked)
                <= without.iter().position(|index| *index == liked)
        );
        assert_eq!(with_recent[0], liked);
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn empty_query_leads_with_recent_commands_and_recent_searches() {
        let (mut app, root) = test_app("recent");
        app.palette_query.clear();
        app.remember_command("go.settings");
        app.prefs.set_recent_searches(["beat".to_string()]);
        let (rows, _) = command_rows(&app, Locale::English);
        assert_eq!(rows[0].header.as_deref(), Some("Recent"));
        assert_eq!(rows[0].command.id, "go.settings");
        assert_eq!(rows[1].header.as_deref(), Some("Recent searches"));
        assert!(
            matches!(&rows[1].command.target, Target::Search(query) if query == "beat"),
            "{:?}",
            rows[1].command
        );
        assert_eq!(rows[2].header.as_deref(), Some("Go to"));
        assert_eq!(rows[2].command.id, "go.home");

        // A query hides the sections and shows only ranked commands.
        app.palette_query = "history".into();
        let (rows, _) = command_rows(&app, Locale::English);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].command.id, "go.history");
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn library_pages_filter_and_select_entries() {
        let (mut app, root) = test_app("library");
        let playlists = library_commands(&app, PalettePage::Playlists);
        assert!(
            playlists
                .iter()
                .any(|command| command.label == "Discover Weekly")
        );
        let albums = library_commands(&app, PalettePage::Albums);
        assert!(!albums.is_empty());
        assert!(albums.iter().any(|command| !command.detail.is_empty()));
        let episodes = library_commands(&app, PalettePage::Episodes);
        assert!(
            episodes.iter().any(|command| matches!(
                command.target,
                Target::Action(Action::PlayEpisode { .. })
            ))
        );

        // An artist's name in the detail finds their album.
        let artist = albums
            .iter()
            .find(|command| !command.detail.is_empty())
            .unwrap()
            .detail
            .to_string();
        let matches = ranked(&albums, &artist, &[]);
        assert!(!matches.is_empty());
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn nested_library_page_runs_an_entry_and_backspace_steps_back() {
        let (mut app, root) = test_app("nested");
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0));
        let key = |key: egui::Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| show(app, ui.ctx()),
            );
            output.textures_delta.clear();
        };
        app.apply(Action::ToggleCommandPalette, &ctx);
        app.palette_query = "playlists".into();
        frame(&mut app, vec![key(egui::Key::Enter)]);
        assert!(
            app.palette_open,
            "browsing a library keeps the palette open"
        );
        assert_eq!(app.palette_path, vec![PalettePage::Playlists]);
        assert!(app.palette_query.is_empty());
        assert!(app.actions.is_empty(), "{:?}", app.actions);

        // Left on an empty query also returns to the root commands.
        frame(&mut app, vec![key(egui::Key::ArrowLeft)]);
        assert_eq!(app.palette_path, Vec::new());
        assert!(app.palette_open);
        app.palette_query = "playlists".into();
        frame(&mut app, vec![key(egui::Key::Enter)]);
        assert_eq!(app.palette_path, vec![PalettePage::Playlists]);

        // Backspace on an empty query returns to the root commands.
        frame(&mut app, vec![key(egui::Key::Backspace)]);
        assert_eq!(app.palette_path, Vec::new());
        assert!(app.palette_open);
        assert!(app.palette_query.is_empty());

        // Enter on a library entry opens it and closes the palette.
        app.palette_query = "playlists".into();
        frame(&mut app, vec![key(egui::Key::Enter)]);
        let chosen = format!("{:?}", app.palette_selected);
        assert_eq!(chosen, "0");
        frame(&mut app, vec![key(egui::Key::Enter)]);
        assert!(!app.palette_open);
        assert!(
            matches!(app.actions.as_slice(), [Action::Open(Page::Playlist(_))]),
            "{:?}",
            app.actions
        );
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn now_playing_commands_follow_the_playing_song() {
        let (mut app, root) = test_app("now-playing");
        let now = app.now_playing().expect("the demo is playing");
        let list = commands(&app, Locale::English);
        let saved = list
            .iter()
            .find(|command| command.id == "now.saved")
            .expect("a save command for the playing song");
        let expected = if app.is_saved(&now.uri) == Some(true) {
            "Remove from Liked Songs"
        } else {
            "Save to Liked Songs"
        };
        assert_eq!(saved.label, expected);
        assert!(matches!(
            &saved.target,
            Target::Action(Action::ToggleSaved(uri)) if uri == &now.uri
        ));
        assert!(list.iter().any(|command| command.id == "now.artist"));
        assert!(list.iter().any(|command| command.id == "now.album"));
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn running_a_recent_search_searches_without_remembering_a_command() {
        let (mut app, root) = test_app("recent-run");
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0));
        app.apply(Action::ToggleCommandPalette, &ctx);
        app.prefs.set_recent_searches(["beat".to_string()]);
        app.actions.clear();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| show(&mut app, ui.ctx()),
        );
        output.textures_delta.clear();
        assert!(!app.palette_open);
        assert!(
            matches!(app.actions.as_slice(), [Action::Search(query)] if query == "beat"),
            "{:?}",
            app.actions
        );
        assert!(
            app.prefs.recent_commands.is_empty(),
            "a recent search is not a command"
        );
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_empty_library_page_reports_nothing_yet() {
        let (mut app, root) = test_app("empty-library");
        app.library.playlists = crate::model::Loadable::Loaded(Vec::new());
        app.palette_path = vec![PalettePage::Playlists];
        let (rows, library_empty) = command_rows(&app, Locale::English);
        assert!(rows.is_empty());
        assert!(library_empty, "an empty library is not a failed search");
        app.palette_query = "x".into();
        let (rows, library_empty) = command_rows(&app, Locale::English);
        assert!(rows.is_empty());
        assert!(library_empty);
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }
}
