//! The Listen Later page: a local inbox for songs, albums and playlists.

use egui::{Align, CornerRadius, Frame, Layout, Margin, Sense, Vec2};

use crate::app::App;
use crate::i18n::gettext;
use crate::model::{Action, Dialog};
use crate::prefs::{ListenLaterEntry, ListenLaterKind, ListenLaterState};
use crate::theme::{self, Icon};

use super::widgets;

const COVER_SIZE: f32 = 48.0;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    ui.add_space(8.0);
    theme::text(
        ui,
        gettext(locale, "Listen Later"),
        theme::bold(28.0),
        palette.text,
    );
    ui.add_space(4.0);
    theme::text(
        ui,
        gettext(
            locale,
            "A local inbox for songs, albums and playlists you want to come back to.",
        ),
        theme::regular(14.0),
        palette.secondary,
    );
    ui.add_space(12.0);

    let tab_id = egui::Id::unique("listen-later-tab");
    let mut tab = ui
        .data(|data| data.get_temp::<ListenLaterState>(tab_id))
        .unwrap_or_default();
    let search_id = egui::Id::unique("listen-later-search");
    let mut search = ui
        .data(|data| data.get_temp::<String>(search_id))
        .unwrap_or_default();
    let tag_id = egui::Id::unique("listen-later-tag");
    let mut tag_filter = ui
        .data(|data| data.get_temp::<String>(tag_id))
        .unwrap_or_default();

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for state in [
            ListenLaterState::Inbox,
            ListenLaterState::UpNext,
            ListenLaterState::Done,
        ] {
            let count = app
                .prefs
                .listen_later
                .iter()
                .filter(|entry| entry.state == state)
                .count();
            // Translators: {tab} is Inbox, Up next or Done, and {count} is how many items it holds.
            let label = gettext(locale, "{tab} ({count})")
                .replace("{tab}", &state_label(locale, state))
                .replace("{count}", &count.to_string());
            if theme::soft_button(ui, &palette, None, &label, tab == state).clicked() {
                tab = state;
            }
        }
    });

    // The tag chips below belong to the tab on screen, so a tag that only
    // existed in another tab stops filtering instead of hiding everything.
    let mut tags: Vec<String> = Vec::new();
    for entry in app
        .prefs
        .listen_later
        .iter()
        .filter(|entry| entry.state == tab)
    {
        for tag in &entry.tags {
            if !tags
                .iter()
                .any(|seen| seen.to_lowercase() == tag.to_lowercase())
            {
                tags.push(tag.clone());
            }
        }
    }
    tags.sort_by_key(|tag| tag.to_lowercase());
    if !tag_filter.is_empty()
        && !tags
            .iter()
            .any(|tag| tag.to_lowercase() == tag_filter.to_lowercase())
    {
        tag_filter.clear();
    }

    ui.add_space(10.0);
    let search_width = ui.available_width().min(360.0);
    widgets::search_field(
        ui,
        &palette,
        locale,
        search_id,
        &mut search,
        &gettext(locale, "Search Listen Later"),
        search_width,
    );
    if !tags.is_empty() {
        ui.add_space(8.0);
        widgets::chip_row(
            ui,
            egui::Id::unique("listen-later-tags"),
            palette.window,
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if theme::soft_button(
                    ui,
                    &palette,
                    None,
                    &gettext(locale, "All"),
                    tag_filter.is_empty(),
                )
                .clicked()
                {
                    tag_filter.clear();
                }
                for tag in &tags {
                    let active = tag_filter.eq_ignore_ascii_case(tag);
                    if theme::soft_button(ui, &palette, None, tag, active).clicked() {
                        tag_filter = if active { String::new() } else { tag.clone() };
                    }
                }
            },
        );
    }
    ui.add_space(12.0);
    ui.data_mut(|data| {
        data.insert_temp(tab_id, tab);
        data.insert_temp(search_id, search.clone());
        data.insert_temp(tag_id, tag_filter.clone());
    });

    let total = app
        .prefs
        .listen_later
        .iter()
        .filter(|entry| entry.state == tab)
        .count();
    let needle = search.trim().to_lowercase();
    let chosen_tag = tag_filter.trim().to_lowercase();
    let entries: Vec<ListenLaterEntry> = app
        .prefs
        .listen_later
        .iter()
        .filter(|entry| entry.state == tab)
        .filter(|entry| {
            needle.is_empty()
                || entry.name.to_lowercase().contains(&needle)
                || entry.subtitle.to_lowercase().contains(&needle)
                || entry
                    .tags
                    .iter()
                    .any(|tag| tag.to_lowercase().contains(&needle))
        })
        .filter(|entry| {
            chosen_tag.is_empty()
                || entry
                    .tags
                    .iter()
                    .any(|tag| tag.to_lowercase() == chosen_tag)
        })
        .cloned()
        .collect();

    if total == 0 {
        let (title, body) = match tab {
            ListenLaterState::Inbox => (
                gettext(locale, "Nothing in your inbox"),
                gettext(
                    locale,
                    "Press a on a song, or use its menu or Now Playing, to save songs, albums and playlists here.",
                ),
            ),
            ListenLaterState::UpNext => (
                gettext(locale, "Nothing up next"),
                gettext(
                    locale,
                    "Items you send to Up next from the inbox appear here.",
                ),
            ),
            ListenLaterState::Done => (
                gettext(locale, "Nothing done yet"),
                gettext(locale, "Items you mark as done appear here."),
            ),
        };
        widgets::empty_state(ui, &palette, Icon::Bookmark, &title, &body);
        return;
    }
    if entries.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Search,
            &gettext(locale, "No matching items"),
            &gettext(locale, "Try another search or tag."),
        );
        return;
    }

    let art = app.backend.art().clone();
    for (index, entry) in entries.iter().enumerate() {
        ui.push_id(entry.uri.as_str(), |ui| {
            Frame::new()
                .fill(palette.surface)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (cover_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(COVER_SIZE), Sense::hover());
                        widgets::paint_cover(
                            ui,
                            &palette,
                            entry.image.as_deref(),
                            cover_rect,
                            6.0,
                            kind_icon(entry.kind),
                            Some(&art),
                        );
                        ui.add_space(2.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let title =
                                theme::link(ui, &entry.name, theme::medium(14.5), palette.text);
                            if title.clicked() {
                                app.actions.push(play_now_action(entry));
                            }
                            // Translators: {kind} is Song, Album or Playlist.
                            let detail = gettext(locale, "{kind} • {subtitle}")
                                .replace("{kind}", &kind_label(locale, entry.kind))
                                .replace("{subtitle}", &entry.subtitle);
                            theme::text(ui, detail, theme::regular(12.5), palette.secondary);
                            if !entry.tags.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                    for tag in &entry.tags {
                                        let active = tag_filter.eq_ignore_ascii_case(tag);
                                        if theme::soft_button(ui, &palette, None, tag, active)
                                            .on_hover_text(gettext(locale, "Filter by tag"))
                                            .clicked()
                                        {
                                            tag_filter =
                                                if active { String::new() } else { tag.clone() };
                                            ui.data_mut(|data| {
                                                data.insert_temp(tag_id, tag_filter.clone());
                                            });
                                        }
                                    }
                                });
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let discard = gettext(locale, "Discard");
                            if theme::icon_button(
                                ui,
                                Icon::X,
                                16.0,
                                palette.secondary,
                                palette.text,
                                &discard,
                            )
                            .clicked()
                            {
                                app.actions
                                    .push(Action::RemoveListenLater(entry.uri.clone()));
                            }
                            if entry.state != ListenLaterState::Done {
                                let done = gettext(locale, "Mark as done");
                                if theme::icon_button(
                                    ui,
                                    Icon::Check,
                                    16.0,
                                    palette.secondary,
                                    palette.text,
                                    &done,
                                )
                                .clicked()
                                {
                                    app.actions.push(Action::SetListenLaterState {
                                        uri: entry.uri.clone(),
                                        state: ListenLaterState::Done,
                                    });
                                }
                            }
                            if entry.state != ListenLaterState::UpNext {
                                let up_next = gettext(locale, "Move to Up next");
                                if theme::icon_button(
                                    ui,
                                    Icon::ListEnd,
                                    16.0,
                                    palette.secondary,
                                    palette.text,
                                    &up_next,
                                )
                                .clicked()
                                {
                                    if entry.kind == ListenLaterKind::Track {
                                        app.actions.push(Action::QueueMany {
                                            songs: vec![(entry.uri.clone(), entry.name.clone())],
                                        });
                                    }
                                    app.actions.push(Action::SetListenLaterState {
                                        uri: entry.uri.clone(),
                                        state: ListenLaterState::UpNext,
                                    });
                                }
                            }
                            if entry.state != ListenLaterState::Inbox {
                                let inbox = gettext(locale, "Move to Inbox");
                                if theme::icon_button(
                                    ui,
                                    Icon::Bookmark,
                                    16.0,
                                    palette.secondary,
                                    palette.text,
                                    &inbox,
                                )
                                .clicked()
                                {
                                    app.actions.push(Action::SetListenLaterState {
                                        uri: entry.uri.clone(),
                                        state: ListenLaterState::Inbox,
                                    });
                                }
                            }
                            let play = gettext(locale, "Play now");
                            if theme::icon_button(
                                ui,
                                Icon::Play,
                                16.0,
                                palette.secondary,
                                palette.text,
                                &play,
                            )
                            .clicked()
                            {
                                app.actions.push(play_now_action(entry));
                            }
                            let edit_tags = gettext(locale, "Edit tags");
                            if theme::icon_button(
                                ui,
                                Icon::Pencil,
                                16.0,
                                palette.secondary,
                                palette.text,
                                &edit_tags,
                            )
                            .clicked()
                            {
                                app.actions
                                    .push(Action::ShowDialog(Dialog::ListenLaterTags {
                                        uri: entry.uri.clone(),
                                        name: entry.name.clone(),
                                        tags: entry.tags.join(", "),
                                    }));
                            }
                            let move_down = gettext(locale, "Move down");
                            let down_enabled = index + 1 < entries.len();
                            if ui
                                .add_enabled_ui(down_enabled, |ui| {
                                    theme::icon_button(
                                        ui,
                                        Icon::ChevronDown,
                                        16.0,
                                        palette.secondary,
                                        palette.text,
                                        &move_down,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                app.actions.push(Action::SwapListenLater {
                                    first: entry.uri.clone(),
                                    second: entries[index + 1].uri.clone(),
                                });
                            }
                            let move_up = gettext(locale, "Move up");
                            let up_enabled = index > 0;
                            if ui
                                .add_enabled_ui(up_enabled, |ui| {
                                    theme::icon_button(
                                        ui,
                                        Icon::ChevronUp,
                                        16.0,
                                        palette.secondary,
                                        palette.text,
                                        &move_up,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                app.actions.push(Action::SwapListenLater {
                                    first: entries[index - 1].uri.clone(),
                                    second: entry.uri.clone(),
                                });
                            }
                        });
                    });
                });
        });
        ui.add_space(6.0);
    }
}

fn state_label(locale: crate::i18n::Locale, state: ListenLaterState) -> String {
    match state {
        ListenLaterState::Inbox => gettext(locale, "Inbox").into_owned(),
        ListenLaterState::UpNext => gettext(locale, "Up next").into_owned(),
        ListenLaterState::Done => gettext(locale, "Done").into_owned(),
    }
}

fn kind_label(locale: crate::i18n::Locale, kind: ListenLaterKind) -> String {
    match kind {
        ListenLaterKind::Track => gettext(locale, "Song").into_owned(),
        ListenLaterKind::Album => gettext(locale, "Album").into_owned(),
        ListenLaterKind::Playlist => gettext(locale, "Playlist").into_owned(),
    }
}

fn kind_icon(kind: ListenLaterKind) -> Icon {
    match kind {
        ListenLaterKind::Track => Icon::Music,
        ListenLaterKind::Album => Icon::Disc,
        ListenLaterKind::Playlist => Icon::ListMusic,
    }
}

fn play_now_action(entry: &ListenLaterEntry) -> Action {
    match entry.kind {
        ListenLaterKind::Track => Action::PlayUris {
            uris: vec![entry.uri.clone()],
            index: 0,
        },
        ListenLaterKind::Album | ListenLaterKind::Playlist => Action::PlayContext {
            uri: entry.uri.clone(),
            offset_uri: None,
            offset_index: None,
        },
    }
}
