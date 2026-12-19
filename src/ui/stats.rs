//! The Statistics page: local listening totals, a daily chart, and top lists.

use std::sync::Arc;

use egui::{Align2, CornerRadius, Rect, Sense, pos2, vec2};

use crate::api::models::{PlayableItem, pick_image};
use crate::app::App;
use crate::i18n::{Locale, gettext, ngettext};
use crate::model::{Action, Page, RowContext};
use crate::stats::{self, Period, Stats};
use crate::theme::{self, Icon};
use crate::util::format_count;

use super::widgets::{self, TrackRow};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    ui.add_space(8.0);
    theme::text(
        ui,
        gettext(locale, "Statistics"),
        theme::bold(28.0),
        palette.text,
    );
    ui.add_space(4.0);
    theme::text(
        ui,
        gettext(
            locale,
            "Your listening, from the plays recorded on this computer.",
        ),
        theme::regular(14.0),
        palette.secondary,
    );
    ui.add_space(12.0);

    let period_id = egui::Id::unique("stats-period");
    let mut period = ui
        .data(|data| data.get_temp::<Period>(period_id))
        .unwrap_or_default();
    let labels: Vec<_> = Period::ALL
        .iter()
        .map(|candidate| (*candidate, candidate.label(locale)))
        .collect();
    let options: Vec<(Period, &str)> = labels
        .iter()
        .map(|(candidate, label)| (*candidate, label.as_ref()))
        .collect();
    if let Some(picked) = widgets::chips(ui, &palette, &options, period) {
        period = picked;
        ui.data_mut(|data| data.insert_temp(period_id, period));
    }
    ui.add_space(12.0);

    if app.plays.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::TrendingUp,
            &gettext(locale, "No plays yet"),
            &gettext(
                locale,
                "Songs you listen to for 30 seconds are counted here.",
            ),
        );
        return;
    }

    let now = jiff::Timestamp::now();
    let stats = stats::compute(app.plays.plays(), period, now, jiff::tz::TimeZone::system());
    summary(app, ui, &stats);
    ui.add_space(18.0);
    if stats.totals.plays == 0 {
        theme::text(
            ui,
            gettext(locale, "No plays in this period"),
            theme::semibold(14.0),
            palette.text,
        );
        ui.add_space(2.0);
        theme::text(
            ui,
            gettext(locale, "Try a longer period to see your listening."),
            theme::regular(13.0),
            palette.secondary,
        );
        ui.add_space(10.0);
    }
    chart(app, ui, &stats);
    ui.add_space(18.0);

    if stats.totals.plays > 0 {
        if ui.available_width() >= 720.0 {
            ui.columns(2, |columns| {
                top_artists(app, &mut columns[0], &stats);
                top_albums(app, &mut columns[1], &stats);
            });
        } else {
            top_artists(app, ui, &stats);
            ui.add_space(14.0);
            top_albums(app, ui, &stats);
        }
        ui.add_space(8.0);
        top_songs(app, ui, &stats);
    }
    ui.add_space(16.0);
}

fn plural_plays(locale: Locale, count: u32) -> String {
    ngettext(
        locale,
        // Translators: Keep {count} exactly as written. It becomes a number of plays.
        "{count} play",
        "{count} plays",
        count,
    )
    .replace("{count}", &format_count(u64::from(count)))
}

/// `2 hr 13 min` or `45 min` from a listening total.
fn listening_time(locale: Locale, ms: u64) -> String {
    let minutes = (ms / 60_000).max(u64::from(ms > 0));
    let hours = minutes / 60;
    let minutes = minutes % 60;
    if hours > 0 {
        gettext(locale, "{hours} hr {minutes} min")
            .replace("{hours}", &hours.to_string())
            .replace("{minutes}", &minutes.to_string())
    } else {
        gettext(locale, "{minutes} min").replace("{minutes}", &minutes.to_string())
    }
}

fn summary(app: &App, ui: &mut egui::Ui, stats: &Stats) {
    let palette = app.palette;
    let locale = app.locale;
    let cards = [
        (
            gettext(locale, "Listening time").into_owned(),
            listening_time(locale, stats.totals.ms),
        ),
        (
            gettext(locale, "Plays").into_owned(),
            format_count(u64::from(stats.totals.plays)),
        ),
        (
            gettext(locale, "Artists").into_owned(),
            format_count(stats.totals.artists as u64),
        ),
        (
            gettext(locale, "Songs").into_owned(),
            format_count(stats.totals.tracks as u64),
        ),
    ];
    let available = ui.available_width();
    let columns = if available >= 660.0 {
        4
    } else if available >= 380.0 {
        2
    } else {
        1
    };
    let gap = 10.0;
    let card_width = (available - gap * (columns as f32 - 1.0)) / columns as f32;
    let rows = cards.len().div_ceil(columns);
    for row in 0..rows {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for column in 0..columns {
                let Some((title, value)) = cards.get(row * columns + column) else {
                    break;
                };
                let (rect, response) =
                    ui.allocate_exact_size(vec2(card_width, 76.0), Sense::hover());
                let radius = 12;
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(radius), palette.surface);
                super::glass::paint_glass_finish(ui.painter(), rect, radius, &palette);
                crate::bidi::paint_line(
                    &ui.painter().with_clip_rect(rect),
                    rect.left() + 14.0,
                    rect.right() - 14.0,
                    rect.top() + 20.0,
                    title,
                    theme::medium(12.5),
                    palette.secondary,
                );
                crate::bidi::paint_line(
                    &ui.painter().with_clip_rect(rect),
                    rect.left() + 14.0,
                    rect.right() - 14.0,
                    rect.top() + 47.0,
                    value,
                    theme::bold(22.0),
                    palette.text,
                );
                let label = format!("{title}: {value}");
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, label.clone())
                });
            }
        });
    }
}

fn chart(app: &App, ui: &mut egui::Ui, stats: &Stats) {
    let palette = app.palette;
    let locale = app.locale;
    theme::section_title(ui, &palette, &gettext(locale, "Listening by day"));
    ui.add_space(2.0);
    theme::text(
        ui,
        gettext(locale, "Plays per day over the last 7 days."),
        theme::regular(13.0),
        palette.secondary,
    );
    ui.add_space(6.0);
    let height = 156.0;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, true, gettext(locale, "Listening by day"))
    });
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), palette.surface);
    super::glass::paint_glass_finish(painter, rect, 12, &palette);
    let days = &stats.days;
    if days.is_empty() {
        return;
    }
    let max_plays = days.iter().map(|day| day.plays).max().unwrap_or(0).max(1);
    let inset = 16.0;
    let top = rect.top() + 22.0;
    let baseline = rect.bottom() - 24.0;
    let plot_height = (baseline - top).max(1.0);
    let plot_width = (rect.width() - inset * 2.0).max(1.0);
    let slot = plot_width / days.len() as f32;
    let bar_width = (slot * 0.5).clamp(8.0, 34.0);
    for (index, day) in days.iter().enumerate() {
        let center = rect.left() + inset + slot * (index as f32 + 0.5);
        let bar_height = if day.plays == 0 {
            2.0
        } else {
            (day.plays as f32 / max_plays as f32 * plot_height).max(4.0)
        };
        let bar = Rect::from_min_max(
            pos2(center - bar_width / 2.0, baseline - bar_height),
            pos2(center + bar_width / 2.0, baseline),
        );
        let color = if day.plays > 0 {
            palette.accent
        } else {
            palette.surface_hover
        };
        painter.rect_filled(bar, CornerRadius::same(4), color);
        painter.text(
            pos2(center, baseline + 13.0),
            Align2::CENTER_CENTER,
            day.day.to_string(),
            theme::regular(11.5),
            palette.secondary,
        );
        if day.plays > 0 {
            painter.text(
                pos2(center, bar.top() - 9.0),
                Align2::CENTER_CENTER,
                format_count(u64::from(day.plays)),
                theme::semibold(11.5),
                palette.text,
            );
        }
        let hit = Rect::from_min_max(
            pos2(center - slot / 2.0, rect.top()),
            pos2(center + slot / 2.0, baseline),
        );
        let tooltip = format!("{}: {}", day.date, plural_plays(locale, day.plays));
        ui.interact(
            hit,
            ui.make_persistent_id(("stats-day", day.date.as_str())),
            Sense::hover(),
        )
        .on_hover_text(tooltip);
    }
}

fn top_artists(app: &mut App, ui: &mut egui::Ui, stats: &Stats) {
    let palette = app.palette;
    let locale = app.locale;
    theme::section_title(ui, &palette, &gettext(locale, "Your top artists"));
    ui.add_space(4.0);
    for (index, artist) in stats.artists.iter().enumerate() {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
        let plays = plural_plays(locale, artist.plays);
        if ui.is_rect_visible(rect) {
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), palette.surface_hover);
            }
            let middle = rect.center().y;
            ui.painter().text(
                pos2(rect.left() + 10.0, middle),
                Align2::LEFT_CENTER,
                (index + 1).to_string(),
                theme::semibold(13.0),
                palette.secondary,
            );
            crate::bidi::paint_line(
                &ui.painter().with_clip_rect(rect),
                rect.left() + 34.0,
                rect.right() - 104.0,
                middle,
                &artist.name,
                theme::semibold(14.5),
                palette.text,
            );
            ui.painter().text(
                pos2(rect.right() - 10.0, middle),
                Align2::RIGHT_CENTER,
                &plays,
                theme::regular(13.0),
                palette.secondary,
            );
        }
        let label = format!("{}: {}", artist.name, plays);
        let clickable = artist.id.is_some();
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, clickable, label.clone())
        });
        if clickable {
            theme::focus_ring(ui, &response);
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                && let Some(id) = &artist.id
            {
                app.actions.push(Action::Open(Page::Artist(id.clone())));
            }
        }
    }
}

fn top_albums(app: &mut App, ui: &mut egui::Ui, stats: &Stats) {
    let palette = app.palette;
    let locale = app.locale;
    theme::section_title(ui, &palette, &gettext(locale, "Your top albums"));
    ui.add_space(4.0);
    let art = app.backend.art().clone();
    let art_px = app.art_px(40.0);
    for album in &stats.albums {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        let plays = plural_plays(locale, album.plays);
        if ui.is_rect_visible(rect) {
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), palette.surface_hover);
            }
            let cover = Rect::from_min_size(
                pos2(rect.left() + 5.0, rect.center().y - 20.0),
                vec2(40.0, 40.0),
            );
            widgets::paint_cover(
                ui,
                &palette,
                pick_image(&album.images, art_px),
                cover,
                6.0,
                Icon::Music,
                Some(&art),
            );
            let middle = rect.center().y;
            crate::bidi::paint_line(
                &ui.painter().with_clip_rect(rect),
                rect.left() + 54.0,
                rect.right() - 104.0,
                middle - 8.0,
                &album.name,
                theme::semibold(14.0),
                palette.text,
            );
            crate::bidi::paint_line(
                &ui.painter().with_clip_rect(rect),
                rect.left() + 54.0,
                rect.right() - 104.0,
                middle + 10.0,
                &album.artist,
                theme::regular(12.5),
                palette.secondary,
            );
            ui.painter().text(
                pos2(rect.right() - 10.0, middle),
                Align2::RIGHT_CENTER,
                &plays,
                theme::regular(13.0),
                palette.secondary,
            );
        }
        let label = format!("{}: {}", album.name, plays);
        let clickable = !album.id.is_empty();
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, clickable, label.clone())
        });
        if clickable {
            theme::focus_ring(ui, &response);
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                app.actions
                    .push(Action::Open(Page::Album(album.id.clone())));
            }
        }
    }
}

fn top_songs(app: &mut App, ui: &mut egui::Ui, stats: &Stats) {
    let locale = app.locale;
    theme::section_title(ui, &app.palette, &gettext(locale, "Your top songs"));
    ui.add_space(4.0);
    let uris: Arc<[String]> = stats
        .tracks
        .iter()
        .map(|total| total.track.uri.clone())
        .collect::<Vec<_>>()
        .into();
    let context = RowContext::Uris(Arc::clone(&uris));
    for (index, total) in stats.tracks.iter().enumerate() {
        let item = PlayableItem::Track(total.track.clone());
        widgets::track_row(
            ui,
            app,
            TrackRow {
                index,
                number: None,
                item: &item,
                context: &context,
                show_cover: !app.settings.tracklist_compact,
                show_album: true,
                added_at: None,
                added_by: None,
                show_added_by: false,
                show_plays: false,
                compact: false,
                thin: app.settings.tracklist_compact,
                shift: 0.0,
                picked: false,
                picked_songs: &[],
                picked_positions: &[],
                position: None,
            },
        );
    }
}
