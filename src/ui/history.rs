//! The History page: every play recorded on this computer, newest first.

use std::sync::Arc;

use egui::{Align2, CornerRadius, Sense, pos2, vec2};

use crate::api::models::{PlayHistory, pick_image};
use crate::app::App;
use crate::history::ExportFormat;
use crate::i18n::{Locale, gettext};
use crate::model::{Action, Dialog, RowContext};
use crate::theme::{self, Icon};
use crate::util::format_count;

use super::widgets;

/// Plays shown on one page of the History view.
const PAGE_SIZE: usize = 50;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let total = app.plays.total_plays();
    ui.add_space(8.0);
    theme::text(
        ui,
        gettext(locale, "History"),
        theme::bold(28.0),
        palette.text,
    );
    ui.add_space(4.0);
    let subtitle = if total == 0 {
        gettext(
            locale,
            "Every play recorded on this computer appears here, newest first.",
        )
        .into_owned()
    } else {
        // Translators: {count} is a number of plays, already formatted.
        gettext(
            locale,
            "Every play recorded on this computer, newest first. {count} in total.",
        )
        .replace("{count}", &format_count(total))
    };
    theme::text(ui, subtitle, theme::regular(14.0), palette.secondary);
    ui.add_space(12.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if theme::soft_button(ui, &palette, None, &gettext(locale, "Export CSV"), false).clicked() {
            app.actions
                .push(Action::ExportPlayHistory(ExportFormat::Csv));
        }
        if theme::soft_button(ui, &palette, None, &gettext(locale, "Export JSON"), false).clicked()
        {
            app.actions
                .push(Action::ExportPlayHistory(ExportFormat::Json));
        }
        ui.add_enabled_ui(total > 0, |ui| {
            if theme::soft_button(
                ui,
                &palette,
                Some(Icon::Trash),
                &gettext(locale, "Clear history"),
                false,
            )
            .clicked()
            {
                app.actions
                    .push(Action::ShowDialog(Dialog::ConfirmClearPlayHistory));
            }
        });
    });
    ui.add_space(12.0);

    if total == 0 {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Clock,
            &gettext(locale, "No plays yet"),
            &gettext(locale, "Songs you listen to for 30 seconds are kept here."),
        );
        return;
    }

    let total_pages = (total as usize).div_ceil(PAGE_SIZE).max(1);
    let page_id = egui::Id::unique("history-page-index");
    let mut page_index = ui
        .data(|data| data.get_temp::<usize>(page_id))
        .unwrap_or(0)
        .min(total_pages - 1);

    let cache_id = egui::Id::unique("history-page-rows");
    let revision = app.plays.revision();
    let cache = ui.data(|data| data.get_temp::<(u64, usize, Arc<Vec<PlayHistory>>)>(cache_id));
    let rows = match cache {
        Some((cached_revision, cached_index, rows))
            if cached_revision == revision && cached_index == page_index =>
        {
            rows
        }
        _ => {
            let offset = page_index * PAGE_SIZE;
            let mut loaded = Vec::with_capacity(PAGE_SIZE);
            let memory = app.plays.plays();
            if offset < memory.len() {
                let take = PAGE_SIZE.min(memory.len() - offset);
                loaded.extend(memory[offset..offset + take].iter().cloned());
            }
            if loaded.len() < PAGE_SIZE {
                let from = offset + loaded.len();
                let remaining = PAGE_SIZE - loaded.len();
                loaded.extend(crate::history::page(
                    &app.dirs.history_file(),
                    from,
                    remaining,
                ));
            }
            let rows = Arc::new(loaded);
            ui.data_mut(|data| {
                data.insert_temp(cache_id, (revision, page_index, Arc::clone(&rows)))
            });
            rows
        }
    };

    let now = jiff::Timestamp::now();
    let tz = jiff::tz::TimeZone::system();
    let uris: Arc<[String]> = rows
        .iter()
        .map(|play| play.track.uri.clone())
        .collect::<Vec<_>>()
        .into();
    let context = RowContext::Uris(Arc::clone(&uris));

    for (index, play) in rows.iter().enumerate() {
        history_row(app, ui, index, play, &context, now, tz.clone());
    }

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let back = ui.add_enabled_ui(page_index > 0, |ui| {
            theme::soft_button(
                ui,
                &palette,
                Some(Icon::ChevronLeft),
                &gettext(locale, "Previous"),
                false,
            )
        });
        if back.inner.clicked() && page_index > 0 {
            page_index -= 1;
            ui.data_mut(|data| data.insert_temp(page_id, page_index));
        }
        // Translators: {page} and {pages} are page numbers.
        let position = gettext(locale, "Page {page} of {pages}")
            .replace("{page}", &(page_index + 1).to_string())
            .replace("{pages}", &total_pages.to_string());
        theme::text(ui, position, theme::regular(13.0), palette.secondary);
        let next = ui.add_enabled_ui(page_index + 1 < total_pages, |ui| {
            theme::soft_button(
                ui,
                &palette,
                Some(Icon::ChevronRight),
                &gettext(locale, "Next"),
                false,
            )
        });
        if next.inner.clicked() && page_index + 1 < total_pages {
            page_index += 1;
            ui.data_mut(|data| data.insert_temp(page_id, page_index));
        }
    });
    ui.add_space(16.0);
}

/// Draws one history play. Returns after queuing its playback action when clicked.
fn history_row(
    app: &mut App,
    ui: &mut egui::Ui,
    index: usize,
    play: &PlayHistory,
    context: &RowContext,
    now: jiff::Timestamp,
    tz: jiff::tz::TimeZone,
) {
    let palette = app.palette;
    let locale = app.locale;
    let track = &play.track;
    let art = app.backend.art().clone();
    let art_px = app.art_px(40.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
    let when = played_label(locale, play.played_at.as_deref(), now, tz);
    let title = if track.name.is_empty() {
        gettext(locale, "Unknown song").into_owned()
    } else {
        track.name.clone()
    };
    let artists = track.artist_names();
    let album = track
        .album
        .as_ref()
        .map(|album| album.name.as_str())
        .filter(|name| !name.is_empty());
    let subtitle = match (artists.is_empty(), album) {
        (false, Some(album)) => format!("{artists} · {album}"),
        (false, None) => artists,
        (true, Some(album)) => album.to_string(),
        (true, None) => String::new(),
    };
    let label = format!(
        "{}: {}{}",
        title,
        subtitle,
        if when.is_empty() {
            String::new()
        } else {
            format!(", {when}")
        }
    );

    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), palette.surface_hover);
        }
        let cover = egui::Rect::from_min_size(
            pos2(rect.left() + 5.0, rect.center().y - 20.0),
            vec2(40.0, 40.0),
        );
        widgets::paint_cover(
            ui,
            &palette,
            pick_image(
                track
                    .album
                    .as_ref()
                    .map(|album| album.images.as_slice())
                    .unwrap_or(&[]),
                art_px,
            ),
            cover,
            6.0,
            Icon::Music,
            Some(&art),
        );
        let right = rect.right() - 10.0;
        let title_right = right - 150.0;
        crate::bidi::paint_line(
            &ui.painter().with_clip_rect(rect),
            rect.left() + 54.0,
            title_right,
            rect.center().y - 9.0,
            &title,
            theme::medium(14.5),
            palette.text,
        );
        crate::bidi::paint_line(
            &ui.painter().with_clip_rect(rect),
            rect.left() + 54.0,
            title_right,
            rect.center().y + 10.0,
            &subtitle,
            theme::regular(12.5),
            palette.secondary,
        );
        ui.painter().text(
            pos2(right, rect.center().y),
            Align2::RIGHT_CENTER,
            &when,
            theme::regular(12.5),
            palette.secondary,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    theme::focus_ring(ui, &response);
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        && !track.uri.is_empty()
    {
        app.actions.push(Action::PlayFromRow {
            context: context.clone(),
            uri: track.uri.clone(),
            index: index as u32,
        });
    }
}

/// The local date and time of a play, such as `Dec 19, 2026 · 14:32`.
fn played_label(
    locale: Locale,
    played_at: Option<&str>,
    now: jiff::Timestamp,
    tz: jiff::tz::TimeZone,
) -> String {
    let Some(text) = played_at else {
        return String::new();
    };
    let Ok(time) = text.parse::<jiff::Timestamp>() else {
        return text.to_string();
    };
    // Ignore clearly future timestamps from a broken clock.
    if time.duration_until(now).as_secs_f64() < -300.0 {
        return crate::util::format_date(locale, text);
    }
    let local = time.to_zoned(tz);
    let date = crate::util::format_date(locale, &local.date().to_string());
    format!("{date} · {:02}:{:02}", local.hour(), local.minute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_play_is_labelled_with_its_local_date_and_time() {
        let now: jiff::Timestamp = "2026-12-19T12:00:00Z".parse().unwrap();
        let text = played_label(
            Locale::English,
            Some("2026-12-19T09:05:00Z"),
            now,
            jiff::tz::TimeZone::UTC,
        );
        assert_eq!(text, "Dec 19, 2026 · 09:05");
        assert!(played_label(Locale::English, None, now, jiff::tz::TimeZone::UTC).is_empty());
    }
}
