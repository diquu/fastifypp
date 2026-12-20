//! The Listen Later page: a local inbox for songs, albums and playlists.

use egui::{Align, CornerRadius, Frame, Layout, Margin, Sense, Vec2};

use crate::app::App;
use crate::i18n::gettext;
use crate::model::Action;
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
    ui.data_mut(|data| data.insert_temp(tab_id, tab));
    ui.add_space(12.0);

    let mut entries: Vec<ListenLaterEntry> = app
        .prefs
        .listen_later
        .iter()
        .filter(|entry| entry.state == tab)
        .cloned()
        .collect();
    entries.sort_by(|a, b| {
        b.added_at
            .cmp(&a.added_at)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    if entries.is_empty() {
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

    let art = app.backend.art().clone();
    for entry in entries {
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
                                app.actions.push(play_now_action(&entry));
                            }
                            // Translators: {kind} is Song, Album or Playlist.
                            let detail = gettext(locale, "{kind} • {subtitle}")
                                .replace("{kind}", &kind_label(locale, entry.kind))
                                .replace("{subtitle}", &entry.subtitle);
                            theme::text(ui, detail, theme::regular(12.5), palette.secondary);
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
                                app.actions.push(play_now_action(&entry));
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
