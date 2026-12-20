//! The Statistics page: local listening totals, streaks, a yearly heatmap,
//! a daily chart, and top lists.

use std::sync::Arc;

use egui::{Align2, CornerRadius, Rect, Sense, pos2, vec2};

use crate::api::models::{PlayableItem, pick_image};
use crate::app::App;
use crate::i18n::{Locale, gettext, pgettext};
use crate::model::{Action, Dialog, Page, RowContext};
use crate::stats::{
    Period, Stats, listening_time, plays_comparison, plural_plays, streak_days, time_comparison,
    weekday_name,
};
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

    let has_plays = !app.plays.is_empty();
    let period_id = egui::Id::unique("stats-period");
    let mut period = ui
        .data(|data| data.get_temp::<Period>(period_id))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_enabled_ui(has_plays, |ui| {
            if theme::soft_button(ui, &palette, None, &gettext(locale, "Export CSV"), false)
                .clicked()
            {
                app.actions
                    .push(Action::ExportPlayHistory(crate::history::ExportFormat::Csv));
            }
            if theme::soft_button(ui, &palette, None, &gettext(locale, "Export JSON"), false)
                .clicked()
            {
                app.actions.push(Action::ExportPlayHistory(
                    crate::history::ExportFormat::Json,
                ));
            }
            if theme::soft_button(ui, &palette, None, &gettext(locale, "Export report"), false)
                .clicked()
            {
                app.actions.push(Action::ExportStatsReport(period));
            }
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

    if !has_plays {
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

    let stats = app.stats_for(period);
    summary(&palette, locale, ui, &stats);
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
    weekly_summary(&palette, locale, ui, &stats.week);
    ui.add_space(18.0);
    theme::section_title(ui, &palette, &gettext(locale, "Insights"));
    ui.add_space(6.0);
    insights_cards(&palette, locale, ui, &stats);
    ui.add_space(18.0);
    heatmap(ui, &palette, locale, &stats);
    ui.add_space(18.0);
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

fn summary(palette: &crate::theme::Palette, locale: Locale, ui: &mut egui::Ui, stats: &Stats) {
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
        (
            gettext(locale, "Current streak").into_owned(),
            streak_days(locale, stats.streaks.current),
        ),
        (
            gettext(locale, "Longest streak").into_owned(),
            streak_days(locale, stats.streaks.longest),
        ),
    ];
    let available = ui.available_width();
    let columns = if available >= 820.0 {
        3
    } else if available >= 460.0 {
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
                super::glass::paint_glass_finish(ui.painter(), rect, radius, palette);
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

/// Last 7 days compared with the 7 days before, independent of the chosen
/// period.
fn weekly_summary(
    palette: &crate::theme::Palette,
    locale: Locale,
    ui: &mut egui::Ui,
    week: &crate::stats::WeekSummary,
) {
    theme::section_title(ui, palette, &gettext(locale, "This week"));
    ui.add_space(2.0);
    theme::text(
        ui,
        gettext(locale, "Last 7 days compared with the 7 days before."),
        theme::regular(13.0),
        palette.secondary,
    );
    ui.add_space(6.0);
    let none = gettext(locale, "None yet").into_owned();
    let cards = [
        (
            gettext(locale, "Plays").into_owned(),
            format_count(u64::from(week.plays)),
            Some(plays_comparison(locale, week.plays, week.previous_plays)),
        ),
        (
            gettext(locale, "Listening time").into_owned(),
            listening_time(locale, week.ms),
            Some(time_comparison(locale, week.ms, week.previous_ms)),
        ),
        (
            gettext(locale, "Top artist").into_owned(),
            week.top_artist.clone().unwrap_or_else(|| none.clone()),
            None,
        ),
        (
            gettext(locale, "Top song").into_owned(),
            week.top_song.clone().unwrap_or_else(|| none.clone()),
            None,
        ),
    ];
    let available = ui.available_width();
    let columns = if available >= 760.0 {
        4
    } else if available >= 420.0 {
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
                let Some((title, value, note)) = cards.get(row * columns + column) else {
                    break;
                };
                let (rect, response) =
                    ui.allocate_exact_size(vec2(card_width, 80.0), Sense::hover());
                let radius = 12;
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(radius), palette.surface);
                super::glass::paint_glass_finish(ui.painter(), rect, radius, palette);
                crate::bidi::paint_line(
                    &ui.painter().with_clip_rect(rect),
                    rect.left() + 14.0,
                    rect.right() - 14.0,
                    rect.top() + 17.0,
                    title,
                    theme::medium(12.5),
                    palette.secondary,
                );
                crate::bidi::paint_line(
                    &ui.painter().with_clip_rect(rect),
                    rect.left() + 14.0,
                    rect.right() - 14.0,
                    rect.top() + 40.0,
                    value,
                    theme::semibold(18.0),
                    palette.text,
                );
                if let Some(note) = note {
                    crate::bidi::paint_line(
                        &ui.painter().with_clip_rect(rect),
                        rect.left() + 14.0,
                        rect.right() - 14.0,
                        rect.top() + 62.0,
                        note,
                        theme::regular(11.5),
                        palette.secondary,
                    );
                }
                let label = match note {
                    Some(note) => format!("{title}: {value} ({note})"),
                    None => format!("{title}: {value}"),
                };
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, label.clone())
                });
            }
        });
    }
}

/// Local summaries that need no extra stored data: active days, the busiest
/// weekday, the top artist's share and the average plays per active day.
fn insights_cards(
    palette: &crate::theme::Palette,
    locale: Locale,
    ui: &mut egui::Ui,
    stats: &Stats,
) {
    let none = gettext(locale, "None yet").into_owned();
    let active_days = gettext(locale, "{count} of 365")
        .replace("{count}", &stats.insights.active_days.to_string());
    let busiest = stats
        .insights
        .busiest_weekday
        .map(|weekday| weekday_name(locale, weekday))
        .unwrap_or_else(|| none.clone());
    let top_artist = match (stats.artists.first(), stats.insights.top_artist_share) {
        (Some(artist), Some(share)) => gettext(locale, "{name} ({percent}%)")
            .replace("{name}", &artist.name)
            .replace("{percent}", &share.to_string()),
        _ => none,
    };
    let tenths = stats.insights.plays_per_active_day_tenths;
    let average = format!("{}.{}", tenths / 10, tenths % 10);
    let cards = [
        (gettext(locale, "Active days").into_owned(), active_days),
        (gettext(locale, "Busiest weekday").into_owned(), busiest),
        (gettext(locale, "Top artist").into_owned(), top_artist),
        (
            gettext(locale, "Plays per active day").into_owned(),
            average,
        ),
    ];
    let available = ui.available_width();
    let columns = if available >= 760.0 {
        4
    } else if available >= 420.0 {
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
                    ui.allocate_exact_size(vec2(card_width, 68.0), Sense::hover());
                let radius = 12;
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(radius), palette.surface);
                super::glass::paint_glass_finish(ui.painter(), rect, radius, palette);
                crate::bidi::paint_line(
                    &ui.painter().with_clip_rect(rect),
                    rect.left() + 14.0,
                    rect.right() - 14.0,
                    rect.top() + 17.0,
                    title,
                    theme::medium(12.5),
                    palette.secondary,
                );
                crate::bidi::paint_line(
                    &ui.painter().with_clip_rect(rect),
                    rect.left() + 14.0,
                    rect.right() - 14.0,
                    rect.top() + 41.0,
                    value,
                    theme::semibold(17.0),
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

fn month_short(locale: Locale, month: i8) -> std::borrow::Cow<'static, str> {
    match month {
        1 => pgettext(locale, "month", "Jan"),
        2 => pgettext(locale, "month", "Feb"),
        3 => pgettext(locale, "month", "Mar"),
        4 => pgettext(locale, "month", "Apr"),
        5 => pgettext(locale, "month", "May"),
        6 => pgettext(locale, "month", "Jun"),
        7 => pgettext(locale, "month", "Jul"),
        8 => pgettext(locale, "month", "Aug"),
        9 => pgettext(locale, "month", "Sep"),
        10 => pgettext(locale, "month", "Oct"),
        11 => pgettext(locale, "month", "Nov"),
        12 => pgettext(locale, "month", "Dec"),
        _ => std::borrow::Cow::Borrowed(""),
    }
}

fn heatmap(ui: &mut egui::Ui, palette: &crate::theme::Palette, locale: Locale, stats: &Stats) {
    theme::section_title(ui, palette, &gettext(locale, "Activity"));
    ui.add_space(2.0);
    theme::text(
        ui,
        gettext(locale, "Plays per day over the last year."),
        theme::regular(13.0),
        palette.secondary,
    );
    ui.add_space(6.0);
    let days = &stats.heatmap;
    if days.is_empty() {
        return;
    }
    let first_weekday = (days[0].weekday.max(0)) as usize;
    let columns = (first_weekday + days.len()).div_ceil(7);
    let max_plays = days.iter().map(|day| day.plays).max().unwrap_or(0).max(1);
    let width = ui.available_width();
    let padding = 16.0;
    let gap = 3.0;
    let cell =
        ((width - padding * 2.0 - gap * (columns as f32 - 1.0)) / columns as f32).clamp(4.0, 13.0);
    let grid_width = columns as f32 * cell + (columns as f32 - 1.0) * gap;
    let rows = 7.0_f32;
    let grid_height = rows * cell + (rows - 1.0) * gap;
    let label_band = 16.0;
    let legend_band = 20.0;
    let height = padding * 2.0 + label_band + grid_height + legend_band;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let label = gettext(locale, "Activity: plays per day over the last year.");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label.clone()));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), palette.surface);
    super::glass::paint_glass_finish(painter, rect, 12, palette);
    let left = rect.left() + padding;
    let top = rect.top() + padding + label_band;
    let mut last_label_column: Option<usize> = None;
    for (index, day) in days.iter().enumerate() {
        let slot = (day.weekday.max(0) as usize) + index;
        let column = slot / 7;
        let row = slot % 7;
        let x = left + column as f32 * (cell + gap);
        let y = top + row as f32 * (cell + gap);
        let cell_rect = Rect::from_min_size(pos2(x, y), vec2(cell, cell));
        let color = if day.plays == 0 {
            palette.surface_hover
        } else {
            let ratio = day.plays as f32 / max_plays as f32;
            if ratio > 0.75 {
                palette.accent
            } else if ratio > 0.5 {
                palette.accent.gamma_multiply(0.72)
            } else if ratio > 0.25 {
                palette.accent.gamma_multiply(0.5)
            } else {
                palette.accent.gamma_multiply(0.3)
            }
        };
        let radius = (cell * 0.24).round().clamp(1.0, 3.0) as u8;
        painter.rect_filled(cell_rect, CornerRadius::same(radius), color);
        let hit = ui.interact(
            cell_rect.expand(gap * 0.5),
            ui.make_persistent_id(("stats-heat", day.date.as_str())),
            Sense::hover(),
        );
        hit.on_hover_text(format!(
            "{}: {}",
            crate::util::format_date(locale, &day.date),
            plural_plays(locale, day.plays)
        ));
        if cell >= 7.0 && day.day <= 7 {
            let fresh = last_label_column.is_none_or(|last| column >= last + 3);
            if fresh {
                painter.text(
                    pos2(x, rect.top() + padding - 1.0),
                    Align2::LEFT_TOP,
                    month_short(locale, day.month),
                    theme::regular(10.5),
                    palette.secondary,
                );
                last_label_column = Some(column);
            }
        }
    }
    // Legend: Less [five swatches] More, right-aligned to the grid.
    let swatch = 10.0;
    let swatch_gap = 3.0;
    let legend_y = rect.bottom() - padding - swatch;
    let legend_mid = legend_y + swatch / 2.0;
    let more = gettext(locale, "More");
    let less = gettext(locale, "Less");
    let right = left + grid_width;
    let more_galley =
        painter.layout_no_wrap(more.into_owned(), theme::regular(10.5), palette.secondary);
    let more_width = more_galley.size().x;
    painter.galley(
        pos2(right - more_width, legend_mid - more_galley.size().y / 2.0),
        more_galley,
        palette.secondary,
    );
    let swatches_width = 5.0 * swatch + 4.0 * swatch_gap;
    let swatches_left = right - more_width - 6.0 - swatches_width;
    let colors = [
        palette.surface_hover,
        palette.accent.gamma_multiply(0.3),
        palette.accent.gamma_multiply(0.5),
        palette.accent.gamma_multiply(0.72),
        palette.accent,
    ];
    for (index, color) in colors.into_iter().enumerate() {
        let x = swatches_left + index as f32 * (swatch + swatch_gap);
        painter.rect_filled(
            Rect::from_min_size(pos2(x, legend_y), vec2(swatch, swatch)),
            CornerRadius::same(2),
            color,
        );
    }
    let less_galley =
        painter.layout_no_wrap(less.into_owned(), theme::regular(10.5), palette.secondary);
    let less_width = less_galley.size().x;
    painter.galley(
        pos2(
            swatches_left - 6.0 - less_width,
            legend_mid - less_galley.size().y / 2.0,
        ),
        less_galley,
        palette.secondary,
    );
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
