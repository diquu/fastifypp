//! Modal dialogs: playlist details, confirmations, shortcuts.

use egui::{Align, CornerRadius, Frame, Layout, Margin};

use crate::app::App;
use crate::i18n::{Locale, gettext, ngettext};
use crate::model::{Action, Dialog};
use crate::theme;

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(dialog) = app.dialog.clone() else {
        return;
    };
    if let Dialog::CoverArt { url, shown, title } = &dialog {
        cover_art(app, ctx, url, shown.as_deref(), title);
        return;
    }
    let palette = app.palette;
    let locale = app.locale;
    // fastframe-ui's dialog: the look's surface, scrim, Escape and
    // click-outside closing, and focus kept inside.
    let mut open = true;
    let done = std::cell::Cell::new(false);
    let reset = std::cell::Cell::new(false);
    let mut builder = fastframe_ui::Dialog::new("dialog")
        .width(420.0 + 48.0)
        .padding(24.0)
        .close_button(false)
        .centered()
        .entrance(fastframe_ui::DialogEntrance::FadeSlide);
    let global = matches!(dialog, Dialog::GlobalShortcuts);
    let has_custom = !app.prefs.global_bindings.is_empty();
    if matches!(dialog, Dialog::Shortcuts | Dialog::GlobalShortcuts) {
        // The list is longer than a short window is tall. The buttons sit in
        // the dialog's footer, which stays in view while the list scrolls
        // above them.
        builder = builder.footer(|ui| {
            buttons(ui, |ui| {
                if theme::pill_button(ui, &palette, &gettext(locale, "Done"), true).clicked() {
                    done.set(true);
                }
                if global {
                    let reset_label = gettext(locale, "Reset to defaults");
                    if ui
                        .add_enabled_ui(has_custom, |ui| {
                            theme::pill_button(ui, &palette, &reset_label, false)
                        })
                        .inner
                        .clicked()
                    {
                        reset.set(true);
                    }
                }
            });
        });
    }
    let response = builder.show(ctx, &mut open, |ui| {
            ui.set_width(420.0);
            match dialog {
                // Drawn by cover_art above.
                Dialog::CoverArt { .. } => {}
                Dialog::PersonalAppIntro => {
                    theme::text(ui, gettext(locale, "Register fastify++ with Spotify"), theme::bold(20.0), palette.text);
                    ui.add_space(12.0);
                    ui.add(egui::Label::new(egui::RichText::new(gettext(locale, "You're on the shared sign-in fastify++ used before. fastify++ no longer offers it, and Spotify can stop accepting it at any time. Register fastify++ so nothing stops your music. It takes about two minutes.")).font(theme::regular(14.0)).color(palette.secondary)).wrap());
                    ui.add_space(10.0);
                    ui.add_space(8.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Register fastify++"), true).clicked() {
                            app.actions.push(Action::OpenPersonalAppSetup);
                        }
                        if theme::pill_button(ui, &palette, &gettext(locale, "Not now"), false).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
                Dialog::CreatePlaylist { .. } => create_playlist(app, ui),
                Dialog::EditPlaylist { .. } => edit_playlist(app, ui),
                Dialog::ConfirmDeletePlaylist { id, name, owned } => {
                    theme::text(
                        ui,
                        if owned {
                            gettext(locale, "Delete playlist?")
                        } else {
                            gettext(locale, "Remove from Your Library?")
                        },
                        theme::bold(20.0),
                        palette.text,
                    );
                    ui.add_space(8.0);
                    let body = if owned {
                        // Translators: {name} is a playlist name.
                        gettext(locale, "Delete “{name}”? You can recover it from Spotify for 90 days.")
                    } else {
                        // Translators: {name} is a playlist name.
                        gettext(locale, "“{name}” will no longer appear in Your Library.")
                    }
                    .replace("{name}", &name);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(body)
                                .font(theme::regular(14.0))
                                .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(20.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(
                            ui,
                            &palette,
                            &if owned {
                                gettext(locale, "Delete")
                            } else {
                                gettext(locale, "Remove")
                            },
                            true,
                        )
                        .clicked()
                        {
                            app.actions.push(Action::DeletePlaylist(id.clone()));
                        }
                        if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
                Dialog::ConfirmPlaylistDuplicates {
                    playlist_id,
                    playlist_name,
                    items,
                    position,
                    duplicate_uris,
                } => {
                    let multiple = items.len() > 1;
                    theme::text(
                        ui,
                        if multiple {
                            gettext(locale, "Songs already in this playlist")
                        } else {
                            gettext(locale, "Song already in this playlist")
                        },
                        theme::bold(20.0),
                        palette.text,
                    );
                    ui.add_space(8.0);
                    let body = duplicate_message(
                        locale,
                        &playlist_name,
                        &items,
                        &duplicate_uris,
                        DuplicateAsk::Add,
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(body)
                                .font(theme::regular(14.0))
                                .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(20.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Add anyway"), true).clicked() {
                            app.actions.push(Action::ConfirmAddToPlaylist {
                                playlist_id: playlist_id.clone(),
                                playlist_name: playlist_name.clone(),
                                items: items.clone(),
                                position,
                            });
                        }
                        if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
                Dialog::ConfirmMovePlaylistDuplicates {
                    source_id,
                    target_id,
                    target_name,
                    items,
                    duplicate_uris,
                } => {
                    let multiple = items.len() > 1;
                    theme::text(
                        ui,
                        if multiple {
                            gettext(locale, "Songs already in this playlist")
                        } else {
                            gettext(locale, "Song already in this playlist")
                        },
                        theme::bold(20.0),
                        palette.text,
                    );
                    ui.add_space(8.0);
                    let body = duplicate_message(
                        locale,
                        &target_name,
                        &items,
                        &duplicate_uris,
                        DuplicateAsk::Move,
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(body)
                                .font(theme::regular(14.0))
                                .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(20.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Move anyway"), true)
                            .clicked()
                        {
                            app.actions.push(Action::ConfirmMoveToPlaylist {
                                source_id: source_id.clone(),
                                target_id: target_id.clone(),
                                target_name: target_name.clone(),
                                items: items.clone(),
                            });
                        }
                        if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
                Dialog::ConfirmClearPlayHistory => {
                    let total = app.plays.total_plays();
                    theme::text(
                        ui,
                        gettext(locale, "Clear play history?"),
                        theme::bold(20.0),
                        palette.text,
                    );
                    ui.add_space(8.0);
                    let body = ngettext(
                        locale,
                        // Translators: {count} is a formatted number of plays.
                        "This removes the {count} play recorded on this computer. Statistics, streaks and the History page start over. Exported files are not affected.",
                        "This removes all {count} plays recorded on this computer. Statistics, streaks and the History page start over. Exported files are not affected.",
                        u32::try_from(total).unwrap_or(u32::MAX),
                    )
                    .replace("{count}", &crate::util::format_count(total));
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(body)
                                .font(theme::regular(14.0))
                                .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(20.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(
                            ui,
                            &palette,
                            &gettext(locale, "Clear history"),
                            true,
                        )
                        .clicked()
                        {
                            app.actions.push(Action::ClearPlayHistory);
                        }
                        if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
                Dialog::Shortcuts => {
                    theme::text(ui, gettext(locale, "Keyboard shortcuts"), theme::bold(20.0), palette.text);
                    ui.add_space(12.0);
                    // `theme::text` truncates, which in a grid makes each cell
                    // claim almost no width and turns "Ctrl+Shift+A" into
                    // "Ctrl…". A shortcut is unusable when abbreviated, so
                    // these cells are sized to their content.
                    let cell = |ui: &mut egui::Ui, text: &str, font: egui::FontId, color| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(text).font(font).color(color))
                                .extend()
                                .selectable(false),
                        );
                    };
                    // The list scrolls in the room the dialog's body has
                    // left, above the footer that holds Done.
                    let room = ui.clip_rect().bottom() - ui.cursor().top() - 1.0;
                    crate::autoscroll::show(
                        ui,
                        // egui's own salt for a scroll area that names none.
                        "scroll_area",
                        egui::ScrollArea::vertical()
                        .max_height(room.max(120.0))
                        .auto_shrink([false, true]),
                        egui::Vec2b::new(false, true),
                        |ui| {
                            egui::Grid::new("shortcuts")
                                .num_columns(2)
                                .spacing([24.0, 8.0])
                                .show(ui, |ui| {
                                    for (keys, description) in super::keys::shortcuts(locale) {
                                        cell(ui, &keys, theme::semibold(13.0), palette.text);
                                        cell(
                                            ui,
                                            &description,
                                            theme::regular(13.5),
                                            palette.secondary,
                                        );
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(16.0);
                            theme::text(
                                ui,
                                gettext(locale, "Global shortcuts"),
                                theme::semibold(15.0),
                                palette.text,
                            );
                            ui.add_space(2.0);
                            theme::text(
                                ui,
                                gettext(locale, "These work while fastify++ is in the background."),
                                theme::regular(13.0),
                                palette.secondary,
                            );
                            ui.add_space(8.0);
                            egui::Grid::new("global-shortcuts")
                                .num_columns(2)
                                .spacing([24.0, 8.0])
                                .show(ui, |ui| {
                                    for (keys, description) in crate::global_hotkeys::rows(
                                        locale,
                                        &app.prefs.global_bindings,
                                    ) {
                                        cell(ui, &keys, theme::semibold(13.0), palette.text);
                                        cell(
                                            ui,
                                            &description,
                                            theme::regular(13.5),
                                            palette.secondary,
                                        );
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(8.0);
                            if theme::soft_button(
                                ui,
                                &palette,
                                Some(theme::Icon::Pencil),
                                &gettext(locale, "Change shortcuts"),
                                false,
                            )
                            .clicked()
                            {
                                app.actions.push(Action::ShowDialog(Dialog::GlobalShortcuts));
                            }
                        },
                    );
                }
                Dialog::GlobalShortcuts => global_shortcuts_dialog(app, ui),
                Dialog::ListenLaterTags { .. } => listen_later_tags(app, ui),
                Dialog::PremiumNeeded => {
                    theme::text(
                        ui,
                        gettext(locale, "This account cannot play music here"),
                        theme::bold(20.0),
                        palette.text,
                    );
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(gettext(
                                locale,
                                "Playback needs Spotify Premium. Free accounts can browse and search, but cannot play music through fastify++.",
                            ))
                            .font(theme::regular(14.0))
                            .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(20.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "OK"), true).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
            }
        });
    if let Some(surface) = &response.response {
        app.dialog_rect = Some(surface.rect);
    }
    if reset.get() {
        app.actions.push(Action::ResetGlobalBindings);
    }
    if response.closed || !open || done.get() {
        app.actions.push(Action::CloseDialog);
    }
}

// Keep button rows content-sized when the shared modal area last held a taller dialog.
fn buttons(ui: &mut egui::Ui, add_buttons: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        Layout::right_to_left(Align::Center),
        add_buttons,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DuplicateAsk {
    Add,
    Move,
}

fn duplicate_message(
    locale: Locale,
    playlist_name: &str,
    items: &[crate::api::models::PlayableItem],
    duplicate_uris: &[String],
    ask: DuplicateAsk,
) -> String {
    let mut seen = std::collections::HashSet::new();
    let names: Vec<&str> = items
        .iter()
        .filter(|item| duplicate_uris.iter().any(|uri| uri == item.uri()))
        .map(crate::api::models::PlayableItem::name)
        .filter(|name| seen.insert(*name))
        .collect();
    let one_item = items.len() == 1;
    let message = match names.as_slice() {
        [] if one_item => match ask {
            DuplicateAsk::Add => {
                // Translators: {playlist} is a playlist name.
                gettext(
                    locale,
                    "This song is already in “{playlist}”. Add it again?",
                )
            }
            DuplicateAsk::Move => {
                // Translators: {playlist} is a playlist name.
                gettext(
                    locale,
                    "This song is already in “{playlist}”. Move it anyway?",
                )
            }
        },
        [] => match ask {
            DuplicateAsk::Add => {
                // Translators: {playlist} is a playlist name.
                gettext(
                    locale,
                    "This song is already in “{playlist}”. Add them anyway?",
                )
            }
            DuplicateAsk::Move => {
                // Translators: {playlist} is a playlist name.
                gettext(
                    locale,
                    "This song is already in “{playlist}”. Move them anyway?",
                )
            }
        },
        [name] if one_item => match ask {
            DuplicateAsk::Add => {
                // Translators: {name} is a song name and {playlist} a playlist name.
                gettext(locale, "“{name}” is already in “{playlist}”. Add it again?")
                    .replace("{name}", name)
                    .into()
            }
            DuplicateAsk::Move => {
                // Translators: {name} is a song name and {playlist} a playlist name.
                gettext(
                    locale,
                    "“{name}” is already in “{playlist}”. Move it anyway?",
                )
                .replace("{name}", name)
                .into()
            }
        },
        [name] => match ask {
            DuplicateAsk::Add => {
                // Translators: {name} is a song name and {playlist} a playlist name.
                gettext(
                    locale,
                    "“{name}” is already in “{playlist}”. Add them anyway?",
                )
                .replace("{name}", name)
                .into()
            }
            DuplicateAsk::Move => {
                // Translators: {name} is a song name and {playlist} a playlist name.
                gettext(
                    locale,
                    "“{name}” is already in “{playlist}”. Move them anyway?",
                )
                .replace("{name}", name)
                .into()
            }
        },
        [first, second] => match ask {
            DuplicateAsk::Add => {
                // Translators: {first} and {second} are song names, {playlist} a playlist name.
                gettext(
                    locale,
                    "“{first}” and “{second}” are already in “{playlist}”. Add them anyway?",
                )
                .replace("{first}", first)
                .replace("{second}", second)
                .into()
            }
            DuplicateAsk::Move => {
                // Translators: {first} and {second} are song names, {playlist} a playlist name.
                gettext(
                    locale,
                    "“{first}” and “{second}” are already in “{playlist}”. Move them anyway?",
                )
                .replace("{first}", first)
                .replace("{second}", second)
                .into()
            }
        },
        [first, second, rest @ ..] => match ask {
            DuplicateAsk::Add => ngettext(
                locale,
                // Translators: {first} and {second} are song names, {count} is how many more songs are already in the playlist, and {playlist} is a playlist name.
                "“{first}”, “{second}”, and {count} more are already in “{playlist}”. Add them anyway?",
                "“{first}”, “{second}”, and {count} more are already in “{playlist}”. Add them anyway?",
                rest.len() as u32,
            )
            .replace("{first}", first)
            .replace("{second}", second)
            .replace("{count}", &rest.len().to_string())
            .into(),
            DuplicateAsk::Move => ngettext(
                locale,
                // Translators: {first} and {second} are song names, {count} is how many more songs are already in the playlist, and {playlist} is a playlist name.
                "“{first}”, “{second}”, and {count} more are already in “{playlist}”. Move them anyway?",
                "“{first}”, “{second}”, and {count} more are already in “{playlist}”. Move them anyway?",
                rest.len() as u32,
            )
            .replace("{first}", first)
            .replace("{second}", second)
            .replace("{count}", &rest.len().to_string())
            .into(),
        },
    };
    message.replace("{playlist}", playlist_name)
}

fn text_field(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    locale: crate::i18n::Locale,
    id: &str,
    text: &mut String,
    hint: &str,
    focus: bool,
) -> egui::Response {
    let response = Frame::new()
        .fill(palette.surface)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            super::widgets::text_edit(
                ui,
                locale,
                egui::TextEdit::singleline(text)
                    .id(egui::Id::unique(id))
                    .hint_text(egui::RichText::new(hint).color(palette.dim))
                    .font(theme::regular(14.0))
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    if focus && ui.memory(|memory| memory.focused().is_none()) {
        response.request_focus();
    }
    response
}

fn create_playlist(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let busy = app.playlist_busy;
    let Some(Dialog::CreatePlaylist {
        name,
        public,
        add_uris,
    }) = &mut app.dialog
    else {
        return;
    };
    theme::text(
        ui,
        gettext(locale, "New playlist"),
        theme::bold(20.0),
        palette.text,
    );
    ui.add_space(12.0);
    theme::text(
        ui,
        gettext(locale, "Name"),
        theme::medium(13.0),
        palette.secondary,
    );
    let field = text_field(
        ui,
        &palette,
        locale,
        "playlist-name",
        name,
        &gettext(locale, "My playlist"),
        true,
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        super::widgets::switch(ui, &palette, &gettext(locale, "Public playlist"), public);
        theme::text(
            ui,
            gettext(locale, "Public playlist"),
            theme::regular(14.0),
            palette.text,
        );
    });
    if !add_uris.is_empty() {
        ui.add_space(6.0);
        let count = add_uris.len();
        theme::text(
            ui,
            ngettext(
                locale,
                // Translators: {count} is the number of songs.
                "{count} song will be added.",
                "{count} songs will be added.",
                count as u32,
            )
            .replace("{count}", &count.to_string()),
            theme::regular(13.0),
            palette.secondary,
        );
    }
    ui.add_space(20.0);
    let submit = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let name_value = name.trim().to_string();
    let public_value = *public;
    let uris = add_uris.clone();
    buttons(ui, |ui| {
        if busy {
            theme::spinner(ui, 18.0, palette.accent);
        } else {
            let create = theme::pill_button(ui, &palette, &gettext(locale, "Create"), true)
                .clicked()
                || submit;
            if create && !name_value.is_empty() {
                app.actions.push(Action::CreatePlaylist {
                    name: name_value.clone(),
                    public: public_value,
                    add_uris: uris.clone(),
                });
            }
            if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                app.actions.push(Action::CloseDialog);
            }
        }
    });
}

fn global_shortcuts_dialog(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    theme::text(
        ui,
        gettext(locale, "Global shortcuts"),
        theme::bold(20.0),
        palette.text,
    );
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(gettext(
                locale,
                "Choose the keys each global shortcut uses.",
            ))
            .font(theme::regular(13.0))
            .color(palette.secondary),
        )
        .wrap(),
    );
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(gettext(
                locale,
                "These work while fastify++ is in the background.",
            ))
            .font(theme::regular(13.0))
            .color(palette.secondary),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    if let Some(capturing) = app.global_hotkeys.capturing() {
        // Translators: {action} is what the shortcut being changed does, such as Play or pause.
        let prompt = gettext(
            locale,
            "Press the new shortcut for {action}, or Esc to cancel.",
        )
        .replace("{action}", &capturing.label(locale));
        ui.add(
            egui::Label::new(
                egui::RichText::new(prompt)
                    .font(theme::medium(13.5))
                    .color(palette.accent),
            )
            .wrap(),
        );
        ui.add_space(4.0);
    }
    if let Some(error) = app.global_hotkeys.capture_error() {
        ui.add(
            egui::Label::new(
                egui::RichText::new(error)
                    .font(theme::regular(13.0))
                    .color(palette.danger),
            )
            .wrap(),
        );
        ui.add_space(4.0);
    }
    let room = ui.clip_rect().bottom() - ui.cursor().top() - 1.0;
    crate::autoscroll::show(
        ui,
        "scroll_area",
        egui::ScrollArea::vertical()
            .max_height(room.max(120.0))
            .auto_shrink([false, true]),
        egui::Vec2b::new(false, true),
        |ui| {
            egui::Grid::new("global-shortcut-bindings")
                .num_columns(3)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    for action in crate::global_hotkeys::GlobalAction::ALL {
                        let label = action.label(locale);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(label.as_ref())
                                    .font(theme::regular(13.5))
                                    .color(palette.text),
                            )
                            .extend()
                            .selectable(false),
                        );
                        let failed = app.global_hotkeys.failed().contains(&action);
                        let capturing = app.global_hotkeys.capturing() == Some(action);
                        let keys = if capturing {
                            gettext(locale, "Press keys…").into_owned()
                        } else {
                            crate::global_hotkeys::binding_keys(crate::global_hotkeys::binding_for(
                                action,
                                &app.prefs.global_bindings,
                            ))
                        };
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(keys).font(theme::semibold(13.0)).color(
                                        if capturing {
                                            palette.accent
                                        } else {
                                            palette.text
                                        },
                                    ),
                                )
                                .extend()
                                .selectable(false),
                            );
                            if failed && !capturing {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(gettext(
                                            locale,
                                            "In use by another app",
                                        ))
                                        .font(theme::regular(12.0))
                                        .color(palette.danger),
                                    )
                                    .extend()
                                    .selectable(false),
                                );
                            }
                        });
                        // Translators: {action} is what the global shortcut does, such as Play or pause.
                        let change = gettext(locale, "Change {action}").replace("{action}", &label);
                        if theme::icon_button(
                            ui,
                            theme::Icon::Pencil,
                            15.0,
                            palette.secondary,
                            palette.text,
                            &change,
                        )
                        .clicked()
                        {
                            app.global_hotkeys.start_capture(action);
                        }
                        ui.end_row();
                    }
                });
        },
    );
}

fn listen_later_tags(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let Some(Dialog::ListenLaterTags { uri, name, tags }) = &mut app.dialog else {
        return;
    };
    theme::text(
        ui,
        gettext(locale, "Edit tags"),
        theme::bold(20.0),
        palette.text,
    );
    ui.add_space(4.0);
    theme::text(ui, name.clone(), theme::regular(13.5), palette.secondary);
    ui.add_space(12.0);
    theme::text(
        ui,
        gettext(locale, "Tags"),
        theme::medium(13.0),
        palette.secondary,
    );
    let field = text_field(
        ui,
        &palette,
        locale,
        "listen-later-tags",
        tags,
        &gettext(locale, "Separate tags with commas."),
        true,
    );
    ui.add_space(20.0);
    let submit = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let uri_value = uri.clone();
    let parsed: Vec<String> = tags.split(',').map(str::to_string).collect();
    buttons(ui, |ui| {
        let save =
            theme::pill_button(ui, &palette, &gettext(locale, "Save"), true).clicked() || submit;
        if save {
            app.actions.push(Action::SetListenLaterTags {
                uri: uri_value.clone(),
                tags: parsed.clone(),
            });
            app.actions.push(Action::CloseDialog);
        }
        if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
            app.actions.push(Action::CloseDialog);
        }
    });
}

fn edit_playlist(app: &mut App, ui: &mut egui::Ui) {
    let existing_image = if let Some(Dialog::EditPlaylist { id, .. }) = &app.dialog {
        app.library
            .playlists
            .get()
            .and_then(|playlists| playlists.iter().find(|playlist| &playlist.id == id))
            .and_then(|playlist| crate::api::models::pick_image(&playlist.images, 100))
            .map(str::to_owned)
    } else {
        None
    };
    let palette = app.palette;
    let locale = app.locale;
    let busy = app.playlist_busy;
    let Some(Dialog::EditPlaylist {
        cover,
        id,
        name,
        description,
        public,
    }) = &mut app.dialog
    else {
        return;
    };
    theme::text(
        ui,
        gettext(locale, "Edit details"),
        theme::bold(20.0),
        palette.text,
    );
    ui.add_space(12.0);
    egui::ScrollArea::vertical()
        .max_height((ui.ctx().content_rect().height() - 210.0).max(100.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(selected) = &cover.selection {
                    ui.ctx()
                        .include_bytes(selected.uri.clone(), selected.jpeg.clone());
                    ui.add(
                        egui::Image::new(selected.uri.clone())
                            .texture_options(crate::images::COVER_TEXTURE)
                            .fit_to_exact_size(egui::vec2(72.0, 72.0))
                            .alt_text(gettext(locale, "Selected playlist cover")),
                    );
                } else if let Some(url) = &existing_image {
                    ui.add(
                        egui::Image::new(url)
                            .texture_options(crate::images::COVER_TEXTURE)
                            .fit_to_exact_size(egui::vec2(72.0, 72.0))
                            .alt_text(gettext(locale, "Current playlist cover")),
                    );
                }
                ui.vertical(|ui| {
                    if cover.request.is_some() || cover.uploading.is_some() {
                        theme::spinner(ui, 18.0, palette.accent);
                        theme::text(
                            ui,
                            if cover.uploading.is_some() {
                                gettext(locale, "Uploading cover…")
                            } else {
                                gettext(locale, "Choosing cover…")
                            },
                            theme::regular(13.0),
                            palette.secondary,
                        );
                    } else {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Change cover"), false)
                            .clicked()
                        {
                            app.actions.push(Action::ChoosePlaylistCover(id.clone()));
                        }
                        if cover.selection.is_some()
                            && theme::pill_button(
                                ui,
                                &palette,
                                &gettext(locale, "Upload cover"),
                                true,
                            )
                            .clicked()
                        {
                            app.actions.push(Action::UploadPlaylistCover(id.clone()));
                        }
                    }
                });
            });
            if let Some(error) = &cover.error {
                ui.add(egui::Label::new(egui::RichText::new(error).color(palette.text)).wrap());
            }
            ui.add_space(10.0);
            theme::text(
                ui,
                gettext(locale, "Name"),
                theme::medium(13.0),
                palette.secondary,
            );
            text_field(
                ui,
                &palette,
                locale,
                "edit-name",
                name,
                &gettext(locale, "Playlist name"),
                true,
            );
            ui.add_space(10.0);
            theme::text(
                ui,
                gettext(locale, "Description"),
                theme::medium(13.0),
                palette.secondary,
            );
            Frame::new()
                .fill(palette.surface)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    super::widgets::text_edit(
                        ui,
                        locale,
                        egui::TextEdit::multiline(description)
                            .id(egui::Id::unique("edit-description"))
                            .hint_text(
                                egui::RichText::new(gettext(locale, "Optional description"))
                                    .color(palette.dim),
                            )
                            .font(theme::regular(14.0))
                            .frame(egui::Frame::NONE)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                // Unknown shows as off; only a change of the switch is sent, so
                // a playlist nothing has described keeps whatever it was.
                let mut shown = public.unwrap_or(false);
                if super::widgets::switch(
                    ui,
                    &palette,
                    &gettext(locale, "Public playlist"),
                    &mut shown,
                )
                .changed()
                {
                    *public = Some(shown);
                }
                theme::text(
                    ui,
                    gettext(locale, "Public playlist"),
                    theme::regular(14.0),
                    palette.text,
                );
            });
        });
    ui.add_space(20.0);
    let id = id.clone();
    let busy = busy || cover.uploading.is_some() || cover.request.is_some();
    let name_value = name.trim().to_string();
    let description_value = description.trim().to_string();
    let public_value = *public;
    buttons(ui, |ui| {
        if busy {
            theme::spinner(ui, 18.0, palette.accent);
        } else {
            if theme::pill_button(ui, &palette, &gettext(locale, "Save"), true).clicked()
                && !name_value.is_empty()
            {
                app.actions.push(Action::UpdatePlaylist {
                    id: id.clone(),
                    name: name_value.clone(),
                    description: description_value.clone(),
                    public: public_value,
                });
            }
            if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                app.actions.push(Action::CloseDialog);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{DuplicateAsk, duplicate_message};
    use crate::api::models::{PlayableItem, Track};
    use crate::i18n::Locale;

    fn song(uri: &str, name: &str) -> PlayableItem {
        PlayableItem::Track(Track {
            uri: uri.into(),
            name: name.into(),
            ..Default::default()
        })
    }

    #[test]
    fn duplicate_dialog_names_the_song() {
        let items = vec![song("spotify:track:honey", "Honey")];
        let message = duplicate_message(
            Locale::English,
            "The best music ever",
            &items,
            &["spotify:track:honey".into()],
            DuplicateAsk::Add,
        );

        assert_eq!(
            message,
            "“Honey” is already in “The best music ever”. Add it again?"
        );
    }

    #[test]
    fn duplicate_dialog_names_only_the_duplicates_in_a_selection() {
        let items = vec![
            song("spotify:track:honey", "Honey"),
            song("spotify:track:new", "New song"),
        ];
        let message = duplicate_message(
            Locale::English,
            "The best music ever",
            &items,
            &["spotify:track:honey".into()],
            DuplicateAsk::Add,
        );

        assert_eq!(
            message,
            "“Honey” is already in “The best music ever”. Add them anyway?"
        );
    }

    #[test]
    fn move_dialog_names_the_duplicate_song_and_asks_to_move_it() {
        let items = vec![
            song("spotify:track:honey", "Honey"),
            song("spotify:track:new", "New song"),
        ];
        let message = duplicate_message(
            Locale::English,
            "Night drive",
            &items,
            &["spotify:track:honey".into()],
            DuplicateAsk::Move,
        );

        assert_eq!(
            message,
            "“Honey” is already in “Night drive”. Move them anyway?"
        );
    }
}

/// A page's header cover, as large as the window allows, over the dimmed
/// page. A click anywhere, on the cover or around it, or Esc closes it.
fn cover_art(app: &mut App, ctx: &egui::Context, url: &str, shown: Option<&str>, title: &str) {
    let palette = app.palette;
    let side = cover_art_side(ctx.content_rect().size());
    let response = egui::Modal::new(egui::Id::unique("cover-art"))
        .frame(Frame::new().shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 40,
            spread: 0,
            color: palette.shadow,
        }))
        .backdrop_color(egui::Color32::from_black_alpha(if palette.dark {
            190
        } else {
            150
        }))
        .show(ctx, |ui| {
            let (rect, cover) =
                ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
            cover.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, title));
            super::widgets::paint_cover_with_thumbnail(
                ui,
                &palette,
                super::widgets::CoverSources {
                    requested: Some(url),
                    previous: shown,
                    ..Default::default()
                },
                rect,
                8.0,
                theme::Icon::Music,
                Some(app.backend.art()),
            );
            cover.clicked()
        });
    app.dialog_rect = Some(response.response.rect);
    if response.inner || response.should_close() {
        app.actions.push(Action::CloseDialog);
    }
}

/// The enlarged cover's side: as much of the window as leaves a margin
/// around it, and no larger than Spotify's largest artwork, 640 pixels wide.
fn cover_art_side(window: egui::Vec2) -> f32 {
    (window.x.min(window.y) - 96.0).clamp(120.0, 640.0)
}

#[cfg(test)]
mod cover_art_tests {
    use super::cover_art_side;

    #[test]
    fn the_enlarged_cover_fits_the_window_up_to_spotifys_largest_artwork() {
        assert_eq!(cover_art_side(egui::vec2(1240.0, 800.0)), 640.0);
        assert_eq!(cover_art_side(egui::vec2(760.0, 620.0)), 524.0);
        assert_eq!(cover_art_side(egui::vec2(100.0, 100.0)), 120.0);
    }
}

#[cfg(test)]
mod shortcuts_tests {
    use crate::app::{App, AppOptions};
    use crate::backend::Waker;
    use crate::model::Dialog;
    use crate::paths::AppDirs;
    use crate::settings::Settings;
    use crate::theme;

    /// The shortcuts list is taller than a laptop window, so it scrolls,
    /// and Done stays inside the dialog where it can be clicked.
    #[test]
    fn the_shortcuts_dialog_keeps_done_in_view_in_a_short_window() {
        for height in [800.0, 600.0, 480.0] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            theme::install(&ctx);
            let root = std::env::temp_dir().join(format!(
                "spotifast-shortcuts-done-{}-{height}",
                std::process::id()
            ));
            let mut app = App::new(
                &Waker::default(),
                AppDirs {
                    config: root.join("config"),
                    state: root.join("state"),
                    cache: root.join("cache"),
                },
                Settings::default(),
                AppOptions {
                    media_controls: false,
                    restore_sign_in: false,
                    tray: false,
                    autostart: false,
                },
            );
            app.dialog = Some(Dialog::Shortcuts);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, height));
            let mut tree = None;
            // Let the dialog fade in and settle on its measured height.
            for _ in 0..40 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| super::show(&mut app, ui.ctx()),
                );
                output.textures_delta.clear();
                tree = output.platform_output.accesskit_update;
            }
            let tree = tree.expect("an accessibility tree");
            let done = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.label() == Some("Done") && node.role() == egui::accesskit::Role::Button
                })
                .expect("the Done button")
                .1
                .bounds()
                .unwrap();
            let surface = app.dialog_rect.expect("the dialog's surface");
            assert!(
                done.y0 >= f64::from(surface.top()) && done.y1 <= f64::from(surface.bottom()),
                "Done at {done:?} lies outside the dialog {surface:?} in a window {height} tall"
            );
            assert!(
                done.y1 <= f64::from(height),
                "Done at {done:?} lies below a window {height} tall"
            );
        }
    }

    #[test]
    fn the_global_shortcuts_dialog_keeps_its_buttons_in_view_in_a_short_window() {
        use crate::global_hotkeys::GlobalAction;

        for height in [800.0, 600.0, 480.0] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            theme::install(&ctx);
            let root = std::env::temp_dir().join(format!(
                "spotifast-global-shortcuts-done-{}-{height}",
                std::process::id()
            ));
            let mut app = App::new(
                &Waker::default(),
                AppDirs {
                    config: root.join("config"),
                    state: root.join("state"),
                    cache: root.join("cache"),
                },
                Settings::default(),
                AppOptions {
                    media_controls: false,
                    restore_sign_in: false,
                    tray: false,
                    autostart: false,
                },
            );
            assert!(
                app.prefs
                    .set_global_binding(GlobalAction::PlayPause, "control+alt+KeyP",)
            );
            app.dialog = Some(Dialog::GlobalShortcuts);
            app.global_hotkeys.start_capture(GlobalAction::Like);
            app.global_hotkeys
                .set_capture_error("That key cannot be used in a global shortcut.".into());
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, height));
            let mut tree = None;
            for _ in 0..12 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| super::show(&mut app, ui.ctx()),
                );
                output.textures_delta.clear();
                tree = output.platform_output.accesskit_update;
            }
            let tree = tree.expect("an accessibility tree");
            let surface = app.dialog_rect.expect("the dialog's surface");
            for label in ["Done", "Reset to defaults"] {
                let bounds = tree
                    .nodes
                    .iter()
                    .find(|(_, node)| {
                        node.label() == Some(label) && node.role() == egui::accesskit::Role::Button
                    })
                    .unwrap_or_else(|| panic!("the {label} button"))
                    .1
                    .bounds()
                    .unwrap();
                assert!(
                    bounds.y0 >= f64::from(surface.top())
                        && bounds.y1 <= f64::from(surface.bottom()),
                    "{label} at {bounds:?} lies outside the dialog {surface:?} in a window {height} tall"
                );
                assert!(
                    bounds.y1 <= f64::from(height),
                    "{label} at {bounds:?} lies below a window {height} tall"
                );
            }
            app.backend.shutdown();
            let _ = std::fs::remove_dir_all(root);
        }
    }
}
