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

/// One command the palette can run.
#[derive(Debug)]
pub(super) struct Command {
    pub label: Cow<'static, str>,
    pub group: &'static str,
    pub icon: Icon,
    pub shortcut: Option<&'static str>,
    pub action: Action,
}

/// The localized heading for a command group.
fn group_label(locale: Locale, group: &'static str) -> Cow<'static, str> {
    match group {
        "Go to" => gettext(locale, "Go to"),
        "Playback" => gettext(locale, "Playback"),
        "Panels" => gettext(locale, "Panels"),
        _ => Cow::Borrowed(group),
    }
}

/// The commands shown for `app`, in the order the palette lists them.
pub(super) fn commands(app: &App, locale: Locale) -> Vec<Command> {
    let go = "Go to";
    let play = "Playback";
    let panels = "Panels";
    let mut list = vec![
        Command {
            label: gettext(locale, "Home"),
            group: go,
            icon: Icon::House,
            shortcut: Some(platform_shortcut("Ctrl+H", "Cmd+Shift+H")),
            action: Action::Open(Page::Home),
        },
        Command {
            label: gettext(locale, "Search"),
            group: go,
            icon: Icon::Search,
            shortcut: Some(platform_shortcut("Ctrl+F", "Cmd+F")),
            action: Action::FocusSearch,
        },
        Command {
            label: gettext(locale, "Liked Songs"),
            group: go,
            icon: Icon::Heart,
            shortcut: Some(platform_shortcut("Ctrl+L", "Cmd+L")),
            action: Action::Open(Page::LikedSongs),
        },
        Command {
            label: gettext(locale, "History"),
            group: go,
            icon: Icon::Clock,
            shortcut: None,
            action: Action::Open(Page::History),
        },
        Command {
            label: gettext(locale, "Statistics"),
            group: go,
            icon: Icon::TrendingUp,
            shortcut: None,
            action: Action::Open(Page::Stats),
        },
        Command {
            label: gettext(locale, "Settings"),
            group: go,
            icon: Icon::Settings,
            shortcut: Some(platform_shortcut("Ctrl+,", "Cmd+,")),
            action: Action::Open(Page::Settings),
        },
    ];
    let (play_label, play_icon) = if app.believed_playing() {
        (gettext(locale, "Pause"), Icon::PauseFilled)
    } else {
        (gettext(locale, "Play"), Icon::PlayFilled)
    };
    list.extend([
        Command {
            label: play_label,
            group: play,
            icon: play_icon,
            shortcut: Some("Space"),
            action: Action::TogglePlay,
        },
        Command {
            label: gettext(locale, "Next song"),
            group: play,
            icon: Icon::SkipForward,
            shortcut: Some(platform_shortcut("Ctrl+→", "Cmd+→")),
            action: Action::Next,
        },
        Command {
            label: gettext(locale, "Previous song"),
            group: play,
            icon: Icon::SkipBack,
            shortcut: Some(platform_shortcut("Ctrl+←", "Cmd+←")),
            action: Action::Previous,
        },
        Command {
            label: gettext(locale, "Shuffle"),
            group: play,
            icon: Icon::Shuffle,
            shortcut: Some("S"),
            action: Action::ToggleShuffle,
        },
        Command {
            label: gettext(locale, "Repeat"),
            group: play,
            icon: Icon::Repeat,
            shortcut: Some("R"),
            action: Action::CycleRepeat,
        },
        Command {
            label: gettext(locale, "Mute or unmute"),
            group: play,
            icon: Icon::VolumeX,
            shortcut: Some("M"),
            action: Action::ToggleMute,
        },
        Command {
            label: gettext(locale, "Volume up"),
            group: play,
            icon: Icon::Volume2,
            shortcut: Some(platform_shortcut("Ctrl+↑", "Cmd+↑")),
            action: Action::VolumeBy(5),
        },
        Command {
            label: gettext(locale, "Volume down"),
            group: play,
            icon: Icon::Volume1,
            shortcut: Some(platform_shortcut("Ctrl+↓", "Cmd+↓")),
            action: Action::VolumeBy(-5),
        },
        Command {
            label: gettext(locale, "Show the queue"),
            group: panels,
            icon: Icon::ListMusic,
            shortcut: Some("Q"),
            action: Action::ToggleQueuePanel,
        },
        Command {
            label: gettext(locale, "Show the lyrics"),
            group: panels,
            icon: Icon::Mic,
            shortcut: Some("L"),
            action: Action::ToggleLyricsPanel,
        },
        Command {
            label: gettext(locale, "Full screen lyrics"),
            group: panels,
            icon: Icon::Expand,
            shortcut: Some("F"),
            action: Action::SetLyricsFullscreen(app.lyrics_fullscreen.is_none()),
        },
        Command {
            label: gettext(locale, "Show or hide the sidebar"),
            group: panels,
            icon: Icon::PanelLeft,
            shortcut: Some(platform_shortcut("Ctrl+B", "Cmd+B")),
            action: Action::ToggleSidebar,
        },
        Command {
            label: gettext(locale, "Mini player"),
            group: panels,
            icon: Icon::Monitor,
            shortcut: Some(platform_shortcut("Ctrl+M", "Cmd+Shift+M")),
            action: Action::ToggleWinampWindow,
        },
    ]);
    list
}

/// Whether every word of `query` appears in the command's label or group,
/// ignoring case and surrounding spaces.
fn matches_query(label: &str, group: &str, query: &str) -> bool {
    let haystack = format!("{label} {group}").to_lowercase();
    query
        .split_whitespace()
        .all(|word| haystack.contains(&word.to_lowercase()))
}

/// The indices of the commands that fit `query`, in their listed order.
pub(super) fn filtered(commands: &[Command], query: &str) -> Vec<usize> {
    commands
        .iter()
        .enumerate()
        .filter(|(_, command)| matches_query(&command.label, command.group, query))
        .map(|(index, _)| index)
        .collect()
}

/// Closes the palette, forgetting the query and which row was chosen.
pub(crate) fn close(app: &mut App) {
    app.palette_open = false;
    app.palette_query.clear();
    app.palette_selected = 0;
}

/// Draws the palette while it is open, reading its own keys and closing on
/// Escape or a click outside.
pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.palette_open {
        return;
    }
    if app.dialog.is_some() {
        close(app);
        return;
    }
    let palette = app.palette;
    let locale = app.locale;
    let all = commands(app, locale);
    let matches = filtered(&all, &app.palette_query);
    // A filter change may leave the chosen row past the end; the arrows
    // then start from the nearest row that exists.
    if matches.is_empty() {
        app.palette_selected = 0;
    } else {
        app.palette_selected = app.palette_selected.min(matches.len() - 1);
    }

    let mut moved = false;
    let mut chosen: Option<usize> = None;
    let mut dismiss = false;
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
    if !matches.is_empty() {
        if down {
            app.palette_selected = (app.palette_selected + 1) % matches.len();
            moved = true;
        }
        if up {
            app.palette_selected = (app.palette_selected + matches.len() - 1) % matches.len();
            moved = true;
        }
        if enter && !dismiss {
            chosen = Some(matches[app.palette_selected]);
        }
    }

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
            ui.painter().rect_filled(screen, 0.0, backdrop);
            if response.clicked() {
                dismiss = true;
            }
        });

    let margin = 16.0;
    let width = WIDTH.min((screen.width() - margin * 2.0).max(260.0));
    let row_height = 38.0;
    let results_height = (matches.len() as f32 * row_height
        + matches
            .windows(2)
            .filter(|pair| all[pair[0]].group != all[pair[1]].group)
            .count() as f32
            * 30.0)
        .min(380.0);
    let area = egui::Area::new(egui::Id::unique("command-palette"))
        .order(Order::Tooltip)
        .anchor(
            Align2::CENTER_TOP,
            vec2(0.0, (screen.height() * 0.12).clamp(48.0, 120.0)),
        );
    area.show(ctx, |ui| {
        ui.set_width(width);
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
                ui.add_space(6.0);
                if matches.is_empty() {
                    ui.add_space(14.0);
                    ui.vertical_centered(|ui| {
                        theme::text(
                            ui,
                            gettext(locale, "No matching commands"),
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
                            let mut last_group = "";
                            for (position, &index) in matches.iter().enumerate() {
                                let command = &all[index];
                                if command.group != last_group {
                                    if !last_group.is_empty() {
                                        ui.add_space(6.0);
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(8.0);
                                        theme::text(
                                            ui,
                                            group_label(locale, command.group),
                                            theme::medium(11.0),
                                            palette.dim,
                                        );
                                    });
                                    ui.add_space(2.0);
                                    last_group = command.group;
                                }
                                let selected = position == app.palette_selected;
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
                                let fill = if selected || response.hovered() {
                                    if selected {
                                        palette.surface_active
                                    } else {
                                        palette.surface_hover
                                    }
                                } else {
                                    egui::Color32::TRANSPARENT
                                };
                                if fill != egui::Color32::TRANSPARENT {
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
                                ui.painter().galley(
                                    egui::pos2(label_pos.x, label_pos.y - galley.size().y / 2.0),
                                    galley,
                                    palette.text,
                                );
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
                                    chosen = Some(index);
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
    } else if let Some(index) = chosen {
        let action = all.into_iter().nth(index).map(|command| command.action);
        close(app);
        if let Some(action) = action {
            app.actions.push(action);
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
        assert_eq!(
            filtered(&commands(&app, Locale::English), &app.palette_query),
            vec![3],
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
}
