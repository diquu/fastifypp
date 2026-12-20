//! The Notifications page: recent confirmations and errors, newest first.

use egui::{CornerRadius, Frame, Margin, Rect, Sense, Stroke, Vec2};

use crate::app::App;
use crate::i18n::{Locale, gettext};
use crate::model::Action;
use crate::prefs::{NotificationEntry, NotificationKind};
use crate::theme::{self, Icon};

use super::widgets;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let count = app.prefs.notifications.len();
    ui.add_space(8.0);
    theme::text(
        ui,
        gettext(locale, "Notifications"),
        theme::bold(28.0),
        palette.text,
    );
    ui.add_space(4.0);
    theme::text(
        ui,
        gettext(
            locale,
            "Recent confirmations and errors appear here, newest first.",
        ),
        theme::regular(14.0),
        palette.secondary,
    );
    ui.add_space(12.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_enabled_ui(count > 0, |ui| {
            if theme::soft_button(
                ui,
                &palette,
                Some(Icon::Trash),
                &gettext(locale, "Clear notifications"),
                false,
            )
            .clicked()
            {
                app.actions.push(Action::ClearNotifications);
            }
        });
    });
    ui.add_space(12.0);

    if count == 0 {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Bell,
            &gettext(locale, "No notifications yet"),
            &gettext(locale, "Playlist edits, saves and errors appear here."),
        );
        return;
    }

    let now = jiff::Timestamp::now();
    let tz = jiff::tz::TimeZone::system();
    let entries = app.prefs.notifications.clone();
    for (index, entry) in entries.iter().enumerate() {
        if index > 0 {
            ui.add_space(6.0);
        }
        notification_row(ui, &palette, locale, entry, now, tz.clone());
    }
    ui.add_space(16.0);
}

fn notification_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    locale: Locale,
    entry: &NotificationEntry,
    now: jiff::Timestamp,
    tz: jiff::tz::TimeZone,
) {
    let (accent, icon) = match entry.kind {
        NotificationKind::Info => (palette.accent, Icon::CircleCheck),
        NotificationKind::Error => (palette.danger, Icon::CircleAlert),
    };
    let when = sent_label(locale, entry.at, now, tz);
    Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                if ui.is_rect_visible(rect) {
                    ui.painter()
                        .circle_filled(rect.center(), 13.0, accent.gamma_multiply(0.18));
                    icon.image(accent, 14.0)
                        .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(14.0)));
                }
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    let font = theme::medium(14.0);
                    if crate::bidi::is_rtl(&entry.message) {
                        let galley = crate::bidi::layout(
                            ui.painter(),
                            &entry.message,
                            font,
                            palette.text,
                            ui.available_width().max(80.0),
                            4,
                            Some(crate::bidi::ELLIPSIS),
                        );
                        ui.add(egui::Label::new(galley).selectable(false));
                    } else {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&entry.message)
                                    .font(font)
                                    .color(palette.text),
                            )
                            .wrap()
                            .selectable(false),
                        );
                    }
                    theme::text(ui, &when, theme::regular(12.0), palette.secondary);
                });
            });
        });
}

/// The local date and time a notification was shown, such as
/// `Dec 20, 2026 · 15:04`.
fn sent_label(locale: Locale, at: i64, now: jiff::Timestamp, tz: jiff::tz::TimeZone) -> String {
    let Ok(time) = jiff::Timestamp::from_millisecond(at) else {
        return String::new();
    };
    // Ignore clearly future timestamps from a broken clock.
    if time.duration_until(now).as_secs_f64() < -300.0 {
        return crate::util::format_date(locale, &time.to_zoned(tz).date().to_string());
    }
    let local = time.to_zoned(tz);
    let date = crate::util::format_date(locale, &local.date().to_string());
    format!("{date} · {:02}:{:02}", local.hour(), local.minute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_is_labelled_with_its_local_date_and_time() {
        let now: jiff::Timestamp = "2026-12-20T12:00:00Z".parse().unwrap();
        let at = "2026-12-20T09:05:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond();
        let text = sent_label(Locale::English, at, now, jiff::tz::TimeZone::UTC);
        assert_eq!(text, "Dec 20, 2026 · 09:05");
        assert!(sent_label(Locale::English, i64::MAX, now, jiff::tz::TimeZone::UTC).is_empty());
    }
}
