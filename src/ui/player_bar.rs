//! The now-playing bar along the bottom of the window.

use egui::emath::GuiRounding as _;
use egui::{Align, Color32, Frame, Layout, Rect, Sense, UiBuilder, Vec2, pos2, vec2};

use crate::app::{App, NowPlaying};
use crate::i18n::gettext;
use crate::model::{Action, DragTrack, Page};
use crate::player::RepeatMode;
use crate::theme::{self, Icon};
use crate::util;

use super::widgets::{
    PlaylistChecks, SliderEvent, WAVY_SLIDER_HEIGHT, menu_item, menu_separator, thin_slider,
    wavy_slider_at,
};

/// How much of the playing art's tint the bar's fill carries.
const TINT_STRENGTH: f32 = 0.12;
/// How long the bar takes to cross over to a new song's tint.
const TINT_FADE_SECONDS: f32 = 0.45;
const TINT_SESSION_ID: &str = "player-bar-tint-session";
/// The playlist checklist a liked song's heart opens.
const LIKED_POPUP_ID: &str = "player-bar-liked-playlists";
/// Forget this bar's animation session while the sign-in screen is shown.
pub(crate) fn end_tint_session(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<u64>(egui::Id::unique(TINT_SESSION_ID)));
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let fill = eased_fill(ui.ctx(), palette.panel, app.now_playing_tint());
    egui::Panel::bottom("player-bar")
        .exact_size(theme::PLAYER_BAR_HEIGHT)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new())
        .show(ui, |ui| {
            let panel = ui.max_rect();
            // The bar floats as its own rounded glass card above the
            // wallpaper, with a little air around it.
            let card = Rect::from_min_max(
                pos2(panel.left() + 12.0, panel.top() + 6.0),
                pos2(panel.right() - 12.0, panel.bottom() - 6.0),
            );
            super::glass::paint_card_pulse(
                ui.painter(),
                card,
                26,
                fill,
                &palette,
                app.ambient_pulse,
            );
            // Keep the panel's own rect as its used rect so its resizable
            // size never collapses to the content child's smaller extent.
            ui.expand_to_include_rect(ui.max_rect());
            let content =
                Rect::from_min_max(card.min + vec2(16.0, 0.0), card.max - vec2(16.0, 0.0));
            let mut content_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(content)
                    .layout(Layout::top_down(Align::Min)),
            );
            let ui = &mut content_ui;
            let rect = ui.max_rect();
            let now = app.now_playing();
            let width = rect.width();
            let side = (width * 0.3).clamp(200.0, 420.0);
            let cy = rect.center().y;
            let left = Rect::from_min_max(rect.min, pos2(rect.left() + side, rect.bottom()));
            let center = Rect::from_min_max(
                pos2(rect.left() + side, rect.top()),
                pos2(rect.right() - side, rect.bottom()),
            );

            // egui's cross-axis centring is unreliable across nested layouts of
            // mixed heights, so each region is placed in an explicit band that
            // is sized to its content and centred on the bar's midline.
            now_playing_block(app, ui, left, now.as_ref());

            transport(app, ui, now.as_ref(), center);

            let right_band =
                Rect::from_min_size(pos2(rect.right() - side, cy - 15.0), vec2(side, 30.0));
            let mut right_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(right_band)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            let transport_right = center.center().x + transport_width() / 2.0;
            extras(app, &mut right_ui, now.as_ref(), transport_right);
        });
}

fn eased_fill(ctx: &egui::Context, panel: Color32, tint: Option<Color32>) -> Color32 {
    // A tinted bar keeps the panel's transparency, so the glass stays
    // consistent whether or not a song has art.
    let target = tint.map_or(panel, |tint| {
        let [r, g, b, _] = super::blend(panel, tint, TINT_STRENGTH).to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(r, g, b, panel.a())
    });
    // Color32 stores premultiplied RGB, so interpolate unmultiplied channels.
    let [r, g, b, _] = target.to_srgba_unmultiplied();
    // A new pass after sign-out gets new ids without clearing other animations.
    let pass = ctx.cumulative_pass_nr();
    let session = ctx.data_mut(|data| {
        *data.get_temp_mut_or_insert_with(egui::Id::unique(TINT_SESSION_ID), || pass)
    });
    let channel = |axis: &'static str, value: u8| {
        ctx.animate_value_with_time(
            egui::Id::unique(("player-bar-tint", session, axis)),
            f32::from(value),
            crate::motion::seconds(ctx, TINT_FADE_SECONDS),
        )
        .round() as u8
    };
    let eased = [channel("r", r), channel("g", g), channel("b", b)];
    if eased == [r, g, b] {
        target
    } else {
        Color32::from_rgba_unmultiplied(eased[0], eased[1], eased[2], target.a())
    }
}

fn now_playing_block(app: &mut App, ui: &mut egui::Ui, region: Rect, now: Option<&NowPlaying>) {
    let palette = app.palette;
    let cy = region.center().y;
    let cover_rect = Rect::from_min_size(pos2(region.left() + 4.0, cy - 28.0), Vec2::splat(56.0));

    let Some(now) = now else {
        super::widgets::paint_cover(ui, &palette, None, cover_rect, 10.0, Icon::Music, None);
        let text_left = cover_rect.right() + 12.0;
        let text_rect = Rect::from_min_size(
            pos2(text_left, cy - 17.0),
            vec2((region.right() - text_left - 8.0).max(40.0), 34.0),
        );
        let mut text_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(text_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        text_ui.spacing_mut().item_spacing.y = 2.0;
        theme::text(
            &mut text_ui,
            gettext(app.locale, "Nothing playing"),
            theme::medium(14.0),
            palette.secondary,
        );
        theme::text(
            &mut text_ui,
            gettext(app.locale, "Pick a song, album, or playlist"),
            theme::regular(12.0),
            palette.dim,
        );
        return;
    };

    super::widgets::playing_cover(
        ui,
        &palette,
        app.backend.art(),
        "player-bar",
        app.small_art(now, cover_rect.width()),
        cover_rect,
        10.0,
    );
    let song = app.now_playing_item();
    let drag_sense = if song.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let cover_response = ui
        .interact(
            cover_rect,
            egui::Id::unique("now-playing-cover"),
            drag_sense,
        )
        .on_hover_cursor(if song.is_some() {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::Default
        });
    // Hovering the cover offers to dock the art large at the sidebar's
    // bottom, the way Spotify expands it. (#92)
    let art_available = now.art_url.is_some() || now.art_small.is_some();
    let expand_rect = Rect::from_center_size(
        pos2(cover_rect.right() - 10.0, cover_rect.top() + 10.0),
        Vec2::splat(18.0),
    );
    let offer_expand = art_available && !app.settings.art_expanded && app.settings.sidebar_visible;
    let over_expand = offer_expand && ui.rect_contains_pointer(expand_rect);
    let expand_reveal = crate::motion::hover(
        ui.ctx(),
        egui::Id::unique("now-playing-art-expand-reveal"),
        offer_expand && (cover_response.hovered() || over_expand),
    );
    if cover_response.clicked() && !over_expand {
        if let Some(id) = &now.album_id {
            app.actions.push(Action::Open(Page::Album(id.clone())));
        } else if let Some(id) = &now.show_id {
            app.actions.push(Action::Open(Page::Show(id.clone())));
        }
    }
    if offer_expand && (cover_response.hovered() || over_expand) {
        let expand = ui.interact(
            expand_rect,
            egui::Id::unique("now-playing-art-expand"),
            Sense::click(),
        );
        if expand.clicked() {
            app.settings.art_expanded = true;
            app.actions.push(Action::SettingsChanged);
        }
    }
    if expand_reveal > 0.001 {
        ui.painter().circle_filled(
            expand_rect.center(),
            9.0,
            palette.panel.gamma_multiply(0.9 * expand_reveal),
        );
        Icon::ChevronUp
            .image(crate::motion::fade(palette.text, expand_reveal), 12.0)
            .paint_at(
                ui,
                Rect::from_center_size(expand_rect.center(), Vec2::splat(12.0)),
            );
    }
    let heart_width = if now.is_episode || now.dj_narration {
        0.0
    } else {
        74.0
    };
    let text_left = cover_rect.right() + 12.0;
    let text_width = (region.right() - text_left - heart_width).max(40.0);
    let displayed_text_width: f32 = {
        let title =
            ui.painter()
                .layout_no_wrap(now.title.clone(), theme::medium(14.0), palette.text);
        let subtitle = ui.painter().layout_no_wrap(
            now.subtitle.clone(),
            theme::regular(12.0),
            palette.secondary,
        );
        title.size().x.max(subtitle.size().x).min(text_width)
    };
    let info_rect = Rect::from_min_size(pos2(text_left, cy - 18.0), vec2(text_width, 36.0));
    // While Spotify DJ speaks, outline the commentary title and DJ name in
    // red, the way the DJ's speaking marker reads beside the now playing art.
    if now.dj_narration {
        let mark = Rect::from_min_max(
            pos2(text_left - 6.0, cy - 21.0),
            pos2(
                (text_left + displayed_text_width + 12.0).min(region.right() - 2.0),
                cy + 21.0,
            ),
        );
        ui.painter().rect(
            mark,
            10.0,
            Color32::from_rgba_unmultiplied(226, 48, 48, 26),
            egui::Stroke::new(1.2, Color32::from_rgb(235, 64, 52)),
            egui::StrokeKind::Inside,
        );
    }

    let mut text_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(info_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.set_clip_rect(info_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 2.0;
    let title_response = if now.dj_narration {
        theme::text(&mut text_ui, &now.title, theme::medium(14.0), palette.text)
            .interact(drag_sense)
    } else {
        let response = theme::link(&mut text_ui, &now.title, theme::medium(14.0), palette.text)
            .interact(drag_sense);
        if response.clicked() {
            if let Some(id) = &now.album_id {
                app.actions.push(Action::Open(Page::Album(id.clone())));
            } else if let Some(id) = &now.show_id {
                app.actions.push(Action::Open(Page::Show(id.clone())));
            }
        }
        response
    };
    let mut responses = vec![cover_response, title_response];
    text_ui.horizontal_top(|ui| {
        if now.artists.is_empty() {
            let response = if now.dj_narration {
                theme::text(ui, &now.subtitle, theme::regular(12.0), palette.secondary)
            } else {
                theme::link(ui, &now.subtitle, theme::regular(12.0), palette.secondary)
            }
            .interact(drag_sense);
            if response.clicked()
                && let Some(id) = &now.show_id
            {
                app.actions.push(Action::Open(Page::Show(id.clone())));
            }
            responses.push(response);
        } else {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (index, artist) in now.artists.iter().enumerate() {
                if index > 0 {
                    theme::text(ui, ", ", theme::regular(12.0), palette.secondary);
                }
                let response = if artist.id.is_some() {
                    theme::link(ui, &artist.name, theme::regular(12.0), palette.secondary)
                } else {
                    theme::text(ui, &artist.name, theme::regular(12.0), palette.secondary)
                }
                .interact(drag_sense);
                if response.clicked()
                    && let Some(id) = &artist.id
                {
                    app.actions.push(Action::Open(Page::Artist(id.clone())));
                }
                responses.push(response);
            }
        }
    });
    if responses
        .iter()
        .any(|response| response.drag_started_by(egui::PointerButton::Primary))
        && let Some(item) = &song
    {
        egui::DragAndDrop::set_payload(
            ui.ctx(),
            DragTrack {
                title: item.name().to_string(),
                image: app.item_image(item, 64),
                items: vec![item.clone()],
                from: None,
                source_playlist: None,
            },
        );
    }

    // The playing thing answers the same right-click menu as a table row,
    // from the cover or the words.
    if let Some(item) = &song {
        let context = app.editable_context_playlist();
        for response in &responses {
            fastframe_ui::Menu::new().show_context(response, |ui| {
                super::widgets::item_menu(ui, app, item, context.as_ref(), None)
            });
        }
    }

    if !now.is_episode && !now.dj_narration {
        let saved = app.is_saved(&now.uri).unwrap_or(false);
        // A liked heart stays green under the pointer, like shuffle.
        let (icon, color, hover, tooltip) = if saved {
            (
                Icon::HeartFilled,
                palette.accent,
                palette.accent_hover,
                gettext(app.locale, "Add to playlist"),
            )
        } else {
            (
                Icon::Heart,
                palette.secondary,
                palette.text,
                gettext(app.locale, "Save to Liked Songs"),
            )
        };
        // Sit the heart just past the actual text, not at the region's far
        // edge, so it stays visually attached to the title, with the Listen
        // Later bookmark right beside it.
        let heart_x = (text_left + displayed_text_width + 21.0).min(region.right() - 53.0);
        let heart_rect = Rect::from_center_size(pos2(heart_x, cy), Vec2::splat(30.0));
        let mut heart_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(heart_rect)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        let response = theme::icon_button(&mut heart_ui, icon, 17.0, color, hover, &tooltip);
        let in_listen_later = app.listen_later_contains(&now.uri);
        let (bookmark_icon, bookmark_color, bookmark_hover, bookmark_tooltip) = if in_listen_later {
            (
                Icon::BookmarkFilled,
                palette.accent,
                palette.accent_hover,
                gettext(app.locale, "Remove from Listen Later"),
            )
        } else {
            (
                Icon::Bookmark,
                palette.secondary,
                palette.text,
                gettext(app.locale, "Save to Listen Later"),
            )
        };
        let bookmark_rect = Rect::from_center_size(pos2(heart_x + 32.0, cy), Vec2::splat(30.0));
        let mut bookmark_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(bookmark_rect)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        if theme::icon_button(
            &mut bookmark_ui,
            bookmark_icon,
            16.0,
            bookmark_color,
            bookmark_hover,
            &bookmark_tooltip,
        )
        .clicked()
        {
            if in_listen_later {
                app.actions.push(Action::RemoveListenLater(now.uri.clone()));
            } else {
                app.actions.push(Action::CaptureNowPlaying);
            }
        }
        let popup_id = egui::Id::unique(LIKED_POPUP_ID);
        let query_id = popup_id.with("query");
        let checks_id = popup_id.with("checks");
        // What the menu holds while open, dropped once it closes.
        let forget = |ui: &mut egui::Ui| {
            ui.data_mut(|data| {
                data.remove::<String>(query_id);
                data.remove::<PlaylistChecks>(checks_id);
            });
        };
        // A liked song's heart opens a checklist of Liked Songs and the
        // playlists, as Spotify's phone app does: checks change nothing
        // until Done, and a click outside drops them. The first click on a
        // song not yet liked still likes it at once (#792).
        match song.as_ref().filter(|_| saved) {
            None => {
                egui::Popup::close_id(ui.ctx(), popup_id);
                forget(ui);
                if response.clicked() {
                    app.actions.push(Action::ToggleSaved(now.uri.clone()));
                }
            }
            Some(item) => {
                let shown = fastframe_ui::Menu::new()
                    .id(popup_id)
                    .close_on_click_outside(true)
                    .show(&response, |menu| {
                        let ui = menu.ui();
                        let stored = ui.data(|data| data.get_temp::<String>(query_id));
                        let fresh = stored.is_none();
                        let mut query = stored.unwrap_or_default();
                        let mut checks = ui
                            .data(|data| data.get_temp::<PlaylistChecks>(checks_id))
                            .filter(|checks| checks.uri == item.uri())
                            .unwrap_or_else(|| PlaylistChecks::new(app, item));
                        let before = app.actions.len();
                        let field = super::widgets::playlist_picker(
                            ui,
                            app,
                            std::slice::from_ref(item),
                            &mut query,
                            Some(&mut checks),
                        );
                        if fresh {
                            field.request_focus();
                        }
                        super::widgets::picker_separator(ui, &palette);
                        let done = ui
                            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let done = theme::pill_button(
                                    ui,
                                    &palette,
                                    &gettext(app.locale, "Done"),
                                    true,
                                )
                                .clicked();
                                let selected = checks.selected_count();
                                if selected > 0 {
                                    ui.add_space(8.0);
                                    super::widgets::picker_count_badge(ui, &palette, selected);
                                }
                                done
                            })
                            .inner;
                        if done {
                            if !checks.liked {
                                app.actions.push(Action::ToggleSaved(now.uri.clone()));
                            }
                            let changes = checks.changes(app, item);
                            app.actions.extend(changes);
                        }
                        ui.data_mut(|data| {
                            data.insert_temp(query_id, query);
                            data.insert_temp(checks_id, checks);
                        });
                        // Done or New playlist closes it.
                        if done || app.actions.len() > before {
                            menu.close();
                        }
                    });
                if shown.is_none() {
                    forget(ui);
                }
            }
        }
    }
}

/// The transport's button widths: icon buttons occupy icon size + 12; the
/// disc is 36.
const TRANSPORT_WIDTHS: [f32; 5] = [29.0, 30.0, 36.0, 30.0, 29.0];
const TRANSPORT_GAP: f32 = 10.0;

/// The transport's buttons from Shuffle to Repeat, centred in the bar.
fn transport_width() -> f32 {
    TRANSPORT_WIDTHS.iter().sum::<f32>() + TRANSPORT_GAP * 4.0
}

/// The id of the transport's `name` button, drawn in its cell without the
/// child Ui it once had: the id the child took from `ui` stays taken, so
/// the bar's later widgets keep theirs.
fn transport_id(ui: &mut egui::Ui, name: &'static str) -> egui::Id {
    ui.skip_ahead_auto_ids(1);
    ui.scope_id().with(("transport", name))
}

fn transport(app: &mut App, ui: &mut egui::Ui, now: Option<&NowPlaying>, region: Rect) {
    let palette = app.palette;
    // Everything here is placed with explicit rects: egui's implicit rows
    // centre each widget in the row height known when it is added, which
    // left earlier icons riding high next to the play disc.
    //
    // The buttons row (36) and the progress row (~15, after a 6px gap) form
    // one cluster, centred as a group in the 88px bar: the buttons sit 8px
    // above the bar's midline and the progress row 23px below it. Measured
    // on screen this puts equal breathing room above and beneath the
    // cluster.
    let cy = region.center().y - 8.0;
    let enabled = now.is_some_and(|now| now.can_control) || app.is_connected();
    let playing = now.is_some_and(|now| now.playing);
    let loading = now.is_some_and(|now| now.loading);
    let shuffle = now.map_or_else(|| app.playing_context_shuffle(), |now| now.shuffle);
    let repeat = now.map(|now| now.repeat).unwrap_or_default();
    let dim = if enabled {
        palette.secondary
    } else {
        palette.dim
    };

    let widths = TRANSPORT_WIDTHS;
    let mut x = region.center().x - transport_width() / 2.0;
    let mut slot = |width: f32| {
        let rect = Rect::from_center_size(pos2(x + width / 2.0, cy), vec2(width, 36.0));
        x += width + TRANSPORT_GAP;
        rect
    };
    let centered = |ui: &mut egui::Ui, rect: Rect| {
        ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        )
    };
    let hidden = ui.opacity() == 0.0;

    let shuffle_color = if shuffle { palette.accent } else { dim };
    let id = transport_id(ui, "shuffle");
    let shuffle_button = theme::icon_button_in_cell(
        ui,
        id,
        slot(widths[0]),
        Icon::Shuffle,
        17.0,
        shuffle_color,
        if shuffle {
            palette.accent_hover
        } else {
            palette.text
        },
        hidden,
        &gettext(app.locale, "Shuffle"),
    );
    shuffle_button.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            ui.is_enabled(),
            shuffle,
            gettext(app.locale, "Shuffle"),
        )
    });
    if shuffle_button.clicked() {
        app.actions.push(Action::ToggleShuffle);
    }

    let id = transport_id(ui, "previous");
    if theme::icon_button_in_cell(
        ui,
        id,
        slot(widths[1]),
        Icon::SkipBackFilled,
        18.0,
        dim,
        palette.text,
        hidden,
        &gettext(app.locale, "Previous"),
    )
    .clicked()
    {
        app.actions.push(Action::Previous);
    }

    let disc = slot(widths[2]);
    if loading || app.any_play_pending() {
        let mut cell = centered(ui, disc);
        theme::circle_spinner(
            &mut cell,
            36.0,
            palette.text,
            palette.on_text(),
            &gettext(app.locale, "Loading…"),
        );
    } else {
        let icon = if playing {
            Icon::PauseFilled
        } else {
            Icon::PlayFilled
        };
        let hover = palette.text_hover();
        let id = transport_id(ui, "play");
        if theme::circle_button_in_cell(
            ui,
            id,
            disc,
            icon,
            36.0,
            palette.text,
            hover,
            palette.on_text(),
            &if playing {
                gettext(app.locale, "Pause")
            } else {
                gettext(app.locale, "Play")
            },
        )
        .clicked()
        {
            app.actions.push(Action::TogglePlay);
        }
    }

    let id = transport_id(ui, "next");
    if theme::icon_button_in_cell(
        ui,
        id,
        slot(widths[3]),
        Icon::SkipForwardFilled,
        18.0,
        dim,
        palette.text,
        hidden,
        &gettext(app.locale, "Next"),
    )
    .clicked()
    {
        app.actions.push(Action::Next);
    }

    let (repeat_icon, repeat_color, tooltip) = match repeat {
        RepeatMode::Off => (Icon::Repeat, dim, gettext(app.locale, "Repeat")),
        RepeatMode::Context => (
            Icon::Repeat,
            palette.accent,
            gettext(app.locale, "Repeat one"),
        ),
        RepeatMode::Track => (
            Icon::Repeat1,
            palette.accent,
            gettext(app.locale, "Repeat off"),
        ),
    };
    let id = transport_id(ui, "repeat");
    if theme::icon_button_in_cell(
        ui,
        id,
        slot(widths[4]),
        repeat_icon,
        17.0,
        repeat_color,
        if repeat == RepeatMode::Off {
            palette.text
        } else {
            palette.accent_hover
        },
        hidden,
        &tooltip,
    )
    .clicked()
    {
        app.actions.push(Action::CycleRepeat);
    }

    // Progress row, just below the buttons (disc bottom + 6px gap + half of
    // the time text's line height).
    let row_cy = cy + 31.0;
    let slider_width = (region.width() - 120.0).clamp(120.0, 620.0);
    let (position, duration) = now
        .map(|now| (now.position_ms, now.duration_ms))
        .unwrap_or((0, 0));
    let shown_position = match app.seek_preview {
        Some(fraction) => (fraction * duration as f32) as u32,
        None => position,
    };
    let time_color = if now.is_some() {
        palette.secondary
    } else {
        palette.dim
    };
    let slider_left = region.center().x - slider_width / 2.0;
    ui.painter().text(
        pos2(slider_left - 8.0, row_cy),
        egui::Align2::RIGHT_CENTER,
        util::format_duration_ms(shown_position),
        theme::regular(11.5),
        time_color,
    );
    let slider_rect = Rect::from_center_size(
        pos2(region.center().x, row_cy),
        vec2(slider_width, WAVY_SLIDER_HEIGHT),
    );
    // The slider fills its rectangle, as it did in a child Ui of its own;
    // the id that child took stays taken, so the bar's later ids keep.
    ui.skip_ahead_auto_ids(1);
    let fraction = if duration > 0 {
        position as f32 / duration as f32
    } else {
        0.0
    };
    match wavy_slider_at(
        ui,
        &palette,
        egui::Id::unique("seek-slider"),
        &gettext(app.locale, "Playback position (%)"),
        fraction,
        slider_rect.round_ui(),
        None,
    ) {
        SliderEvent::Dragging(value) => app.seek_preview = Some(value),
        SliderEvent::Committed(value) => {
            app.seek_preview = None;
            if duration > 0 {
                app.actions
                    .push(Action::Seek((value * duration as f32) as u32));
            }
        }
        SliderEvent::None => {}
    }
    ui.painter().text(
        pos2(slider_left + slider_width + 8.0, row_cy),
        egui::Align2::LEFT_CENTER,
        util::format_duration_ms(duration),
        theme::regular(11.5),
        time_color,
    );
}

/// The volume slider's normal width, and the narrower width it can give way
/// to in the narrowest windows.
const VOLUME_SLIDER_WIDTH: f32 = 92.0;
const VOLUME_SLIDER_MIN_WIDTH: f32 = 56.0;

/// What the right of the bar always holds, in points: the volume slider and
/// its button, the devices, queue, lyrics and sleep timer buttons, and the
/// gaps. The DJ button, when shown, reserves its own width beside these.
const EXTRAS_WIDTH: f32 =
    VOLUME_SLIDER_WIDTH + 5.0 * (18.0 + theme::ICON_BUTTON_PAD) + 5.0 * 6.0 + 4.0;

/// The width of the blue Spotify DJ button shown while DJ plays.
const DJ_BUTTON_WIDTH: f32 = 36.0;

/// The volume slider's width within `room` points right of the transport:
/// its normal width, narrowing so the controls stay clear of the transport
/// in the smallest windows.
fn volume_slider_width(room: f32) -> f32 {
    let fixed = EXTRAS_WIDTH - VOLUME_SLIDER_WIDTH;
    (room - fixed - TRANSPORT_GAP).clamp(VOLUME_SLIDER_MIN_WIDTH, VOLUME_SLIDER_WIDTH)
}

/// Whether the full screen button has room beside the rest, keeping clear of
/// the transport, with `room` points to the right of it.
fn full_screen_button_fits(room: f32) -> bool {
    room >= EXTRAS_WIDTH + 18.0 + theme::ICON_BUTTON_PAD + 6.0 + TRANSPORT_GAP
}

fn extras(app: &mut App, ui: &mut egui::Ui, now: Option<&NowPlaying>, transport_right: f32) {
    let palette = app.palette;
    ui.spacing_mut().item_spacing.x = 6.0;
    let volume = now
        .map(|now| now.volume_percent)
        .unwrap_or_else(|| crate::app::volume_to_percent(app.local.volume));
    let shown = match app.volume_preview {
        Some(fraction) => (fraction * 100.0).round() as u8,
        None => volume,
    };
    // Some remote devices, such as a phone playing over Bluetooth, refuse
    // volume changes from other apps: show their volume but don't offer to
    // change it.
    let adjustable = !app.soloist_waiting() && now.is_none_or(|now| now.can_set_volume);
    let show_dj = app.dj_button_visible(now);
    let dj_reserve = if show_dj { DJ_BUTTON_WIDTH + 6.0 } else { 0.0 };
    // The bar's last control, right of the volume, like Spotify's. It gives
    // way before anything else, once Listening activity has; **F** stays.
    let room = (ui.max_rect().right() - transport_right - dj_reserve).max(0.0);
    if full_screen_button_fits(room) {
        let inside = app.lyrics_fullscreen.is_some();
        let (icon, tip) = if inside {
            (Icon::Shrink, gettext(app.locale, "Leave full screen (Esc)"))
        } else if app.show_lyrics_panel {
            (Icon::X, gettext(app.locale, "Close lyrics"))
        } else {
            (Icon::Expand, gettext(app.locale, "Full screen lyrics"))
        };
        if theme::icon_button(ui, icon, 18.0, palette.secondary, palette.text, &tip).clicked() {
            if inside {
                app.actions.push(Action::SetLyricsFullscreen(false));
            } else {
                app.actions.push(Action::ToggleLyricsPanel);
            }
        }
    }
    let controls = ui.add_enabled_ui(adjustable, |ui| {
        match thin_slider(
            ui,
            &palette,
            egui::Id::unique("volume-slider"),
            &gettext(app.locale, "Volume (%)"),
            shown as f32 / 100.0,
            volume_slider_width(room),
            Some(0.05),
        ) {
            SliderEvent::Dragging(value) => {
                app.volume_preview = Some(value);
                app.actions
                    .push(Action::PreviewVolume((value * 100.0).round() as u8));
            }
            SliderEvent::Committed(value) => {
                app.volume_preview = None;
                app.actions
                    .push(Action::SetVolume((value * 100.0).round() as u8));
            }
            SliderEvent::None => {}
        }
        let volume_icon = match shown {
            0 => Icon::VolumeX,
            1..=33 => Icon::Volume,
            34..=66 => Icon::Volume1,
            _ => Icon::Volume2,
        };
        if theme::icon_button(
            ui,
            volume_icon,
            18.0,
            palette.secondary,
            palette.text,
            &if shown == 0 {
                gettext(app.locale, "Unmute")
            } else {
                gettext(app.locale, "Mute")
            },
        )
        .clicked()
        {
            app.actions.push(Action::ToggleMute);
        }
    });
    if !adjustable {
        ui.interact(
            controls.response.rect,
            egui::Id::unique("volume-fixed"),
            egui::Sense::hover(),
        )
        .on_hover_text(gettext(
            app.locale,
            "This device's volume can't be changed from fastify++",
        ));
    }
    ui.add_space(4.0);
    let remote = now.is_some_and(|now| !now.local) && !app.targets_own_soloist();
    // Playing elsewhere, the button shows that device's own icon.
    let icon = now
        .filter(|_| remote)
        .and_then(|now| now.device_kind.as_deref())
        .map_or(Icon::Speaker, super::devices::device_icon);
    let devices = theme::icon_button(
        ui,
        icon,
        18.0,
        if remote {
            palette.accent
        } else {
            palette.secondary
        },
        palette.text,
        &gettext(app.locale, "Connect to a device"),
    );
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(super::devices::BUTTON_RECT_ID),
            devices.rect,
        )
    });
    if devices.clicked() {
        app.actions.push(Action::ToggleDevicesPopup);
    }
    let queue_open = app.show_queue_panel || matches!(app.page(), Page::Queue);
    let queue_button = theme::icon_button(
        ui,
        Icon::ListVideo,
        18.0,
        if queue_open {
            palette.accent
        } else {
            palette.secondary
        },
        palette.text,
        &gettext(app.locale, "Queue"),
    );
    if queue_button.clicked() {
        app.actions.push(Action::ToggleQueuePanel);
    }
    // A dragged song dropped on the queue button queues it, same as the
    // "Add to queue" menu item.
    if let Some(track) = queue_button.dnd_release_payload::<DragTrack>() {
        app.actions.push(Action::QueueMany {
            songs: track
                .items
                .iter()
                .map(|item| (item.uri().to_string(), item.name().to_string()))
                .collect(),
        });
    }
    if theme::icon_button(
        ui,
        Icon::Mic,
        18.0,
        if app.show_lyrics_panel {
            palette.accent
        } else {
            palette.secondary
        },
        palette.text,
        &gettext(app.locale, "Lyrics"),
    )
    .clicked()
    {
        app.actions.push(Action::ToggleLyricsPanel);
    }
    let timer = app.sleep_timer_status();
    let clock_tip = match timer {
        Some((_, remaining)) => gettext(app.locale, "Sleep timer: {time} left")
            .replace("{time}", &crate::sleep_timer::format_remaining(remaining)),
        None => gettext(app.locale, "Sleep timer").into_owned(),
    };
    let clock = theme::icon_button(
        ui,
        Icon::Clock,
        18.0,
        if timer.is_some() {
            palette.accent
        } else {
            palette.secondary
        },
        palette.text,
        &clock_tip,
    );
    fastframe_ui::Menu::new()
        .id(egui::Id::unique("sleep-timer-menu"))
        .min_width(210.0)
        .max_width(260.0)
        .placement(fastframe_ui::PopoverPlacement::BottomEnd)
        .show(&clock, |menu| {
            if let Some((_, remaining)) = app.sleep_timer_status() {
                let status = gettext(app.locale, "Sleep timer: {time} left")
                    .replace("{time}", &crate::sleep_timer::format_remaining(remaining));
                let ui = menu.ui();
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    theme::text(ui, status, theme::regular(13.0), palette.secondary);
                });
                if menu_item(
                    menu,
                    &palette,
                    Some(Icon::X),
                    &gettext(app.locale, "Cancel sleep timer"),
                ) {
                    app.actions.push(Action::CancelSleepTimer);
                }
                menu_separator(menu, &palette);
            }
            let active_minutes = timer.map(|(minutes, _)| minutes);
            for minutes in crate::sleep_timer::PRESETS_MINUTES {
                let label =
                    gettext(app.locale, "{minutes} min").replace("{minutes}", &minutes.to_string());
                if menu
                    .add(
                        fastframe_ui::MenuItem::new(label).checked(active_minutes == Some(minutes)),
                    )
                    .clicked()
                {
                    app.actions.push(Action::StartSleepTimer(minutes));
                }
            }
            menu_separator(menu, &palette);
            let locale = app.locale;
            let input_id = egui::Id::unique("sleep-timer-custom-minutes");
            let mut start = None;
            {
                let ui = menu.ui();
                ui.add_space(4.0);
                let mut text = ui
                    .data(|data| data.get_temp::<String>(input_id))
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .id(input_id)
                            .hint_text(gettext(locale, "1 to 1440 min"))
                            .desired_width(118.0)
                            .font(theme::regular(13.0)),
                    );
                    if field.changed() {
                        text = text
                            .chars()
                            .filter(|c| c.is_ascii_digit())
                            .take(4)
                            .collect();
                    }
                    let valid = crate::sleep_timer::parse_custom_minutes(&text);
                    ui.add_enabled_ui(valid.is_some(), |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Start"), true)
                            .clicked()
                        {
                            start = valid;
                        }
                    });
                });
                ui.add_space(4.0);
                if start.is_some() {
                    text.clear();
                }
                ui.data_mut(|data| data.insert_temp(input_id, text));
            }
            if let Some(minutes) = start {
                app.actions.push(Action::StartSleepTimer(minutes));
                menu.close();
            }
        });
    // Playing Spotify DJ keeps its blue button in the extras; Listening
    // activity is the first to go in a narrow window, so it never crowds
    // the transport.
    dj_button(app, ui, show_dj, transport_right);
    let left = ui.min_rect().left() - ui.spacing().item_spacing.x - (18.0 + theme::ICON_BUTTON_PAD);
    if left - transport_right >= TRANSPORT_GAP
        && theme::icon_button(
            ui,
            Icon::Users,
            18.0,
            if app.show_friends_panel {
                palette.accent
            } else {
                palette.secondary
            },
            palette.text,
            &gettext(app.locale, "Listening activity"),
        )
        .clicked()
    {
        app.actions.push(Action::ToggleFriendsPanel);
    }
}

/// The blue Spotify DJ button, shown only while the playing context is DJ.
/// Pressing it starts the DJ context again, which makes DJ change the music.
fn dj_button(app: &mut App, ui: &mut egui::Ui, show: bool, transport_right: f32) {
    if !show {
        return;
    }
    let palette = app.palette;
    let tooltip = gettext(app.locale, "Spotify DJ");
    let size = vec2(DJ_BUTTON_WIDTH, 24.0);
    let left = ui.min_rect().left() - ui.spacing().item_spacing.x - size.x;
    if left - transport_right < TRANSPORT_GAP {
        return;
    }
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let lit = response.hovered() || response.has_focus();
    let painter = ui.painter();
    paint_dj_mark(painter, rect, lit);
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            12.0,
            egui::Stroke::new(1.5, palette.text),
            egui::StrokeKind::Outside,
        );
    }
    let enabled = ui.is_enabled();
    let label = tooltip.clone();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label.clone()));
    if response.on_hover_text(tooltip).clicked() {
        app.actions.push(Action::PlayContext {
            uri: crate::made_for_you::DJ_URI.to_owned(),
            offset_uri: None,
            offset_index: None,
        });
    }
}

/// Where the ring's upper-right shoulder eases inward for the wave, in
/// radians (screen space, y down) and how broadly the bend spreads.
const DJ_SHIFT_ANGLE: f32 = -0.88;
const DJ_SHIFT_SIGMA: f32 = 0.44;
const DJ_SHIFT_DEPTH: f32 = 0.18;
/// The span of the teal crest that rides outside the ring's upper-right arc.
const DJ_CREST_START: f32 = -2.04;
const DJ_CREST_END: f32 = -0.06;

/// The Spotify DJ mark: a deep blue rounded tile with a soft vertical light
/// gradient, holding a bright green ring whose upper-right shoulder eases
/// inward under a translucent teal wave crest.
fn paint_dj_mark(painter: &egui::Painter, rect: Rect, lit: bool) {
    let radius = 9.5_f32.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let (top, bottom) = if lit {
        (
            Color32::from_rgb(34, 130, 232),
            Color32::from_rgb(16, 96, 196),
        )
    } else {
        (
            Color32::from_rgb(16, 104, 208),
            Color32::from_rgb(8, 80, 172),
        )
    };
    painter.rect_filled(rect, radius, bottom);
    super::glass::paint_rounded_veil(painter, rect, radius, top, bottom);
    // A hairline rim along the top shoulder seats the tile in the bar.
    painter.rect_stroke(
        rect.shrink(0.5),
        (radius - 0.5).max(0.0),
        egui::Stroke::new(0.8, Color32::from_white_alpha(if lit { 64 } else { 44 })),
        egui::StrokeKind::Inside,
    );

    let height = rect.height();
    let center = pos2(rect.center().x + 0.15, rect.center().y);
    let stroke = (height * 0.094).max(1.6);
    let half = stroke * 0.5;
    let rx = height * 0.402;
    let ry = height * 0.420;
    let green = if lit {
        Color32::from_rgb(38, 240, 152)
    } else {
        Color32::from_rgb(25, 230, 140)
    };

    paint_dj_crest(painter, center, rx, ry, half, stroke, lit);
    // The ring is a smooth antialiased loop, eased inward at the wave crest.
    let steps = 144_usize;
    let mut ring = Vec::with_capacity(steps);
    for step in 0..steps {
        let angle = step as f32 / steps as f32 * std::f32::consts::TAU;
        let shift = dj_shift(angle);
        ring.push(pos2(
            center.x + rx * shift * angle.cos(),
            center.y + ry * shift * angle.sin(),
        ));
    }
    painter.add(egui::Shape::closed_line(
        ring,
        egui::Stroke::new(stroke, green),
    ));
}

/// How far the ring's radius eases inward at `angle`: `1.0` everywhere
/// except a smooth shoulder at the upper right for the wave to curl over.
fn dj_shift(angle: f32) -> f32 {
    let delta = (angle - DJ_SHIFT_ANGLE + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    1.0 - DJ_SHIFT_DEPTH * (-(delta / DJ_SHIFT_SIGMA).powi(2)).exp()
}

/// The soft teal wave crest riding outside the ring's eased shoulder: thin
/// at both tips, fullest at the top-right corner, shading from green-teal
/// where it meets the ring to a translucent cyan at the outer lip.
#[allow(clippy::too_many_arguments)]
fn paint_dj_crest(
    painter: &egui::Painter,
    center: egui::Pos2,
    rx: f32,
    ry: f32,
    half: f32,
    stroke: f32,
    lit: bool,
) {
    let steps = 56_usize;
    let lift = if lit { 1.0 } else { 0.94 };
    let inner_color = Color32::from_rgba_unmultiplied(25, 214, 158, 235);
    let outer_color = Color32::from_rgba_unmultiplied(30, 188, 198, 220);
    let mut mesh = egui::Mesh::default();
    // Each cross-section is three vertices: the inner lip tucked behind the
    // ring, the outer lip and a transparent fringe so the crest melts into
    // the tile instead of ending on a hard mesh edge.
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let angle = DJ_CREST_START + (DJ_CREST_END - DJ_CREST_START) * t;
        let profile = (std::f32::consts::PI * t).sin().powf(0.88);
        let thickness = stroke * (0.06 + 0.80 * profile) * lift;
        let fade = ((std::f32::consts::PI * t).sin() * 3.0).clamp(0.0, 1.0);
        let cos = angle.cos();
        let sin = angle.sin();
        let point = pos2(center.x + rx * cos, center.y + ry * sin);
        let nx = cos / rx;
        let ny = sin / ry;
        let norm = (nx * nx + ny * ny).sqrt().max(1e-4);
        let normal = vec2(nx / norm, ny / norm);
        let base = pos2(
            point.x + normal.x * (half - 0.35),
            point.y + normal.y * (half - 0.35),
        );
        let lip = pos2(base.x + normal.x * thickness, base.y + normal.y * thickness);
        let fringe = pos2(lip.x + normal.x * 0.75, lip.y + normal.y * 0.75);
        let vertices = [
            (
                base,
                Color32::from_rgba_unmultiplied(
                    inner_color.r(),
                    inner_color.g(),
                    inner_color.b(),
                    (f32::from(inner_color.a()) * fade).round() as u8,
                ),
            ),
            (
                lip,
                Color32::from_rgba_unmultiplied(
                    outer_color.r(),
                    outer_color.g(),
                    outer_color.b(),
                    (f32::from(outer_color.a()) * fade).round() as u8,
                ),
            ),
            (fringe, Color32::TRANSPARENT),
        ];
        for (vertex, color) in vertices {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: vertex,
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
    }
    for step in 0..steps {
        let base = step as u32 * 3;
        let next = base + 3;
        for lane in 0..2 {
            mesh.add_triangle(base + lane, next + lane, next + lane + 1);
            mesh.add_triangle(base + lane, next + lane + 1, base + lane + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod player_bar_tint_tests {
    use super::*;
    use crate::theme::Palette;

    /// The fill a bar reaches once it has faded to `art`, keeping the
    /// panel's transparency.
    fn tinted(panel: Color32, art: Color32) -> Color32 {
        let [r, g, b, _] = super::super::blend(panel, art, TINT_STRENGTH).to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(r, g, b, panel.a())
    }

    /// Run one frame at `time` and report the bar's actual fill.
    fn frame(ctx: &egui::Context, time: f64, panel: Color32, tint: Option<Color32>) -> Color32 {
        let mut fill = Color32::PLACEHOLDER;
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ui| fill = eased_fill(ui.ctx(), panel, tint),
        );
        output.textures_delta.clear();
        fill
    }

    #[test]
    fn a_song_without_art_preserves_translucent_panel() {
        for panel in [
            Palette::dark().panel,
            Palette::light().panel,
            Color32::from_rgba_unmultiplied(80, 120, 180, 128),
        ] {
            let ctx = egui::Context::default();
            assert_eq!(frame(&ctx, 0.0, panel, None), panel);
            let art = Color32::from_rgb(200, 40, 90);
            frame(&ctx, 0.1, panel, Some(art));
            frame(&ctx, 0.6, panel, Some(art));
            assert_eq!(frame(&ctx, 0.7, panel, None).a(), panel.a());
            assert_eq!(frame(&ctx, 1.2, panel, None), panel);
        }
    }

    #[test]
    fn the_first_frame_shows_the_tint_without_fading_in() {
        let ctx = egui::Context::default();
        let panel = Palette::dark().panel;
        let art = Color32::from_rgb(200, 40, 90);
        assert_eq!(frame(&ctx, 0.0, panel, Some(art)), tinted(panel, art));
    }

    #[test]
    fn first_art_after_an_untinted_frame_fades_in() {
        let ctx = egui::Context::default();
        let panel = Palette::dark().panel;
        let art = Color32::from_rgb(220, 140, 160);
        let target = tinted(panel, art);
        let fade = f64::from(TINT_FADE_SECONDS);

        assert_eq!(frame(&ctx, 0.0, panel, None), panel);
        assert_eq!(frame(&ctx, 0.1, panel, Some(art)), panel);
        let middle = frame(&ctx, 0.1 + fade / 2.0, panel, Some(art));
        assert_ne!(middle, panel);
        assert_ne!(middle, target);
        assert_eq!(frame(&ctx, 0.1 + fade, panel, Some(art)), target);
    }

    #[test]
    fn changing_songs_mid_fade_continues_from_the_visible_colour() {
        let ctx = egui::Context::default();
        let panel = Palette::dark().panel;
        let first = Color32::from_rgb(20, 40, 60);
        let second = Color32::from_rgb(220, 140, 160);
        let third = Color32::from_rgb(40, 230, 30);
        let first_fill = tinted(panel, first);
        let second_fill = tinted(panel, second);
        let third_fill = tinted(panel, third);
        let fade = f64::from(TINT_FADE_SECONDS);

        assert_eq!(frame(&ctx, 0.0, panel, Some(first)), first_fill);
        assert_eq!(frame(&ctx, 0.05, panel, Some(second)), first_fill);
        let middle = frame(&ctx, 0.2, panel, Some(second));
        assert_ne!(middle, first_fill);
        assert_ne!(middle, second_fill);
        assert_eq!(frame(&ctx, 0.2, panel, Some(third)), middle);
        assert_ne!(frame(&ctx, 0.2 + fade / 2.0, panel, Some(third)), middle);
        assert_eq!(frame(&ctx, 0.2 + fade, panel, Some(third)), third_fill);
    }

    #[test]
    fn a_new_session_does_not_reuse_the_previous_tint() {
        let ctx = egui::Context::default();
        let panel = Palette::dark().panel;
        let first = Color32::from_rgb(20, 40, 60);
        let second = Color32::from_rgb(220, 140, 160);
        let next_session = Color32::from_rgb(40, 230, 30);

        frame(&ctx, 0.0, panel, Some(first));
        frame(&ctx, 0.1, panel, Some(second));
        assert_ne!(frame(&ctx, 0.2, panel, Some(second)), tinted(panel, second));

        end_tint_session(&ctx);
        assert_eq!(
            frame(&ctx, 0.21, panel, Some(next_session)),
            tinted(panel, next_session)
        );

        end_tint_session(&ctx);
        assert_eq!(frame(&ctx, 0.22, panel, None), panel);
    }

    /// The volume slider gives way so the extras and DJ button stay clear
    /// of the transport, while the full screen button waits for its width.
    #[test]
    fn the_volume_slider_gives_room_to_the_extras_before_the_transport() {
        assert_eq!(volume_slider_width(300.0), VOLUME_SLIDER_WIDTH);
        assert_eq!(volume_slider_width(255.0), 61.0);
        let fixed = EXTRAS_WIDTH - VOLUME_SLIDER_WIDTH;
        for room in [255.0, 270.0, 285.0, 400.0] {
            assert!(
                fixed + volume_slider_width(room) + TRANSPORT_GAP <= room + 1e-3,
                "{room}"
            );
        }
        let dj = DJ_BUTTON_WIDTH + 6.0;
        for available in [292.0, 310.0, 330.0, 400.0] {
            let room = available - dj;
            assert!(
                fixed + volume_slider_width(room) + dj + TRANSPORT_GAP <= available + 1e-3,
                "{available}"
            );
        }
        assert_eq!(volume_slider_width(100.0), VOLUME_SLIDER_MIN_WIDTH);
        // The full screen button still waits for the full-width layout.
        let needed = EXTRAS_WIDTH + 18.0 + theme::ICON_BUTTON_PAD + 6.0 + TRANSPORT_GAP;
        assert!(!full_screen_button_fits(needed - 1.0));
        assert!(full_screen_button_fits(needed));
    }
}
