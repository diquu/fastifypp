//! fastify++'s look for fastframe-ui's components: fastframe's own look
//! customised to fastify++'s shapes, drawn in fastify++'s palette, and the
//! button styles fastify++'s controls draw with.
//!
//! The palette fills fastframe-ui's colours through the sixteen base
//! names every fastframe palette shares, so a theme file, Omarchy's palette
//! or the album-art tint reach the components the same way they reach
//! fastify++'s own views.

use egui::{Color32, Frame, Rect, Stroke, StrokeKind, Ui, Vec2};
use fastframe_ui::{
    BaseColors, ButtonConfiguration, ButtonRole, ButtonStyle, Colors, ControlSizes, Elevation,
    Look, MenuItemColors, MenuItemConfiguration, MenuStyle, PerSize, ShadowColors, ShadowShape,
    Size, Theme, Tint, Tokens, TypeStyle, Weight,
};

use crate::theme::{Icon, Palette, RADIUS, RADIUS_SMALL};

/// fastframe-ui's colours from a fastify++ palette.
pub fn colors(palette: &Palette) -> Colors {
    let mut colors = Colors::from_base(
        "fastify++",
        palette.dark,
        &BaseColors {
            window: palette.window,
            panel: palette.panel,
            surface: palette.surface,
            surface_hover: palette.surface_hover,
            surface_active: palette.surface_active,
            outline: palette.outline,
            text: palette.text,
            secondary: palette.secondary,
            accent: palette.accent,
            accent_hover: palette.accent_hover,
            on_accent: palette.on_accent,
            danger: palette.danger,
            warning: palette.warning,
            popover: palette.overlay,
            // egui::Modal's backdrop, which the dialogs always had.
            scrim: Color32::from_black_alpha(if palette.dark { 150 } else { 80 }),
        },
    );
    colors.shadows = ShadowColors::uniform(palette.shadow, palette.shadow, palette.shadow);
    // The song table sits on the page as the song lists always did: no
    // background, header band or line under the header. Its rows and
    // headings are its style's (`ui::collection::SongTableStyle`).
    colors.table.background = Color32::TRANSPARENT;
    colors.table.head = Color32::TRANSPARENT;
    colors.table.row_border = Color32::TRANSPARENT;
    colors
}

/// The heights fastify++'s controls come in, by fastframe-ui size: the
/// 28-point icon button, the 30-point soft button and 30-point toolbar
/// icons, the 32-point pill, and the player's 38-point controls.
const HEIGHTS: [f32; 4] = [28.0, 30.0, 32.0, 38.0];

/// fastify++'s look: fastframe's, with fastify++'s corners, control
/// heights, menu rows and shadows, in `palette`.
pub fn look(palette: &Palette) -> Look {
    let colors = colors(palette);
    Look::fastframe()
        .named("fastify++")
        .with_theme(Theme::uniform("fastify++", colors))
        .with_shape(|shape| {
            // Controls round at 6, cards and menus at 8 (theme.rs RADIUS).
            shape.radius = f32::from(RADIUS_SMALL + 2);
            shape.radius_lg = f32::from(RADIUS);
            let [xsmall, small, medium, large] = HEIGHTS;
            shape.controls = ControlSizes {
                heights: PerSize::new(xsmall, small, medium, large),
                paddings: PerSize::new(8.0, 12.0, 18.0, 20.0),
                text_sizes: PerSize::new(12.0, 13.0, 13.0, 14.0),
                icon_sizes: PerSize::new(16.0, 15.0, 19.0, 26.0),
                gaps: PerSize::new(4.0, 6.0, 6.0, 8.0),
            };
            shape.elevation = Elevation::uniform(
                ShadowShape::down(1, 3),
                ShadowShape::down(6, 20),
                ShadowShape::down(6, 24),
            );
            // Descriptions under a setting's title, at 12.5.
            shape.type_scale.subheadline.size = 12.5;
            let metrics = &mut shape.metrics;
            // Menus: 28-point rows, text 10 in, the icon's 16 and 10 to the
            // label, 6 around the rows (widgets.rs before fastframe-ui).
            metrics.menu.row_height = 28.0;
            metrics.menu.padding = 6.0;
            metrics.menu.inset = 10.0;
            metrics.menu.icon = 16.0;
            metrics.menu.icon_gap = 10.0;
            metrics.menu.separator = 9.0;
            metrics.popover.radius = fastframe_ui::metrics::Corner::Points(f32::from(RADIUS));
            metrics.dialog.radius = fastframe_ui::metrics::Corner::Points(f32::from(RADIUS + 2));
            // Settings rows sit back to back with their text at the top, as
            // fastify++'s did; the space between them is the caller's.
            metrics.settings.row_height = 0.0;
            metrics.settings.row_padding = 0.0;
        })
        .replace(fastframe_ui::menu_styles::Standard, AnimatedMenu)
}

/// Draws fastframe-ui's components in fastify++'s look and `palette`,
/// keeping the egui style [`crate::theme::apply`] builds.
pub fn apply(ctx: &egui::Context, palette: &Palette) {
    fastframe_ui::set_look(ctx, look(palette));
}

/// The size whose height is nearest `edge` points, for a control that
/// used to take its own size.
pub fn size_for(edge: f32) -> Size {
    let index = HEIGHTS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - edge).abs().total_cmp(&(*b - edge).abs()))
        .map_or(1, |(index, _)| index);
    [Size::XSmall, Size::Small, Size::Medium, Size::Large][index]
}

/// A frameless icon button whose tint eases between its resting and hovered
/// colours, and whose glyph eases down a little while pressed, like
/// fastframe-ui's [`FramelessIcon`](fastframe_ui::button_styles::FramelessIcon).
/// Keyboard focus shows the hovered colour at once.
pub struct IconStyle {
    pub icon: Icon,
    pub size: f32,
    pub color: Color32,
    pub hover: Color32,
}

impl ButtonStyle for IconStyle {
    fn paint(&self, ui: &Ui, button: &ButtonConfiguration<'_>) {
        let state = button.state;
        let hovered = crate::motion::hover(
            ui.ctx(),
            button.id.with("hover"),
            state.enabled && state.hovered,
        );
        let lit = if state.enabled && state.focused {
            1.0
        } else {
            hovered
        };
        let tint = if state.enabled {
            crate::motion::mix(self.color, self.hover, lit)
        } else {
            crate::motion::fade(self.color, 0.5)
        };
        let pressed = crate::motion::state(
            ui.ctx(),
            button.id.with("pressed"),
            state.enabled && state.pressed,
            crate::motion::ANIMATION_TIME,
        );
        let size = self.size * (1.0 - 0.08 * pressed);
        let rect = Rect::from_center_size(button.rect.center(), Vec2::splat(size));
        self.icon.image(tint, size).paint_at(ui, rect);
        button.paint_focus_ring(button.tokens(), button.corner_radius);
    }

    fn fits_icon(&self) -> bool {
        true
    }
}

/// A play triangle's frameless icon: fastframe-ui's
/// [`FramelessIcon`](fastframe_ui::button_styles::FramelessIcon), moved by
/// the triangle's optical offset ([`crate::theme::play_glyph_offset`]),
/// which fastframe-ui's style has no room for, and eased like [`IconStyle`].
/// Every other icon button draws with [`IconStyle`].
pub struct PlayIconStyle {
    pub icon: Icon,
    pub size: f32,
    pub color: Color32,
    pub hover: Color32,
}

impl ButtonStyle for PlayIconStyle {
    fn paint(&self, ui: &Ui, button: &ButtonConfiguration<'_>) {
        let state = button.state;
        let hovered = crate::motion::hover(
            ui.ctx(),
            button.id.with("hover"),
            state.enabled && state.hovered,
        );
        let lit = if state.enabled && state.focused {
            1.0
        } else {
            hovered
        };
        let tint = if !state.enabled {
            self.color.gamma_multiply(0.5)
        } else {
            crate::motion::mix(self.color, self.hover, lit)
        };
        let pressed = crate::motion::state(
            ui.ctx(),
            button.id.with("pressed"),
            state.pressed,
            crate::motion::ANIMATION_TIME,
        );
        let size = self.size * (1.0 - 0.08 * pressed);
        let icon_rect = Rect::from_center_size(
            button.rect.center() + crate::theme::play_glyph_offset(self.icon, size),
            Vec2::splat(size),
        );
        self.icon.image(tint, size).paint_at(ui, icon_rect);
        focus_ring(ui, button);
    }
}

/// The muted rounded button of row and header actions: a surface fill
/// that lifts on hover, inverted while selected.
pub struct SoftStyle;

impl ButtonStyle for SoftStyle {
    fn paint(&self, ui: &Ui, button: &ButtonConfiguration<'_>) {
        let theme = button.tokens();
        let state = button.state;
        let hover = crate::motion::hover(ui.ctx(), button.id.with("hover"), state.hovered);
        let fill = if state.selected {
            theme.foreground
        } else {
            crate::motion::mix(theme.secondary.background, theme.secondary.hover, hover)
        };
        let text = if state.selected {
            // `background` is translucent glass: raw, its text washes out on
            // the selected (text-coloured) fill. Opaque and unmultiplied, the
            // page's own colour stays legible on both dark and light themes.
            let [r, g, b, _] = theme.background.to_srgba_unmultiplied();
            Color32::from_rgb(r, g, b)
        } else {
            theme.foreground
        };
        button.paint_frame(button.rect.height() / 2.0, fill, None);
        button.paint_content(ui, text, false);
        focus_ring(ui, button);
    }

    fn font(
        &self,
        _ctx: &egui::Context,
        _theme: &Tokens,
        _size: Size,
        _tint: Option<fastframe_ui::Tint>,
    ) -> egui::FontId {
        crate::theme::medium(13.0)
    }
}

/// fastify++'s pill button: fastframe-ui's [`Pill`](fastframe_ui::button_styles::Pill),
/// with its fill and outline easing to the hovered colours under the pointer.
pub struct PillStyle;

impl ButtonStyle for PillStyle {
    fn paint(&self, ui: &Ui, button: &ButtonConfiguration<'_>) {
        let theme = button.tokens();
        let radius = button.rect.height() / 2.0;
        if button.paint_colors(ui, theme, radius) {
            return;
        }
        let state = button.state;
        let hover = crate::motion::hover(
            ui.ctx(),
            button.id.with("hover"),
            state.enabled && state.hovered,
        );
        let primary = button.tint == Some(Tint::Primary) || button.role == ButtonRole::Primary;
        let text = if primary {
            let fill = crate::motion::mix(theme.primary.background, theme.primary.hover, hover);
            button.paint_frame(radius, fill, None);
            theme.primary.foreground
        } else {
            let edge = crate::motion::mix(theme.muted_foreground, theme.foreground, hover);
            button.painter().rect_stroke(
                button.rect,
                radius,
                Stroke::new(1.0, edge),
                StrokeKind::Inside,
            );
            theme.foreground
        };
        let text = if state.enabled {
            text
        } else {
            crate::motion::fade(text, 0.5)
        };
        button.paint_focus_ring(theme, radius);
        button.paint_content(ui, text, false);
    }

    fn font(
        &self,
        ctx: &egui::Context,
        theme: &Tokens,
        size: Size,
        _tint: Option<Tint>,
    ) -> egui::FontId {
        TypeStyle::new(theme.shape.controls.text_sizes[size], Weight::SemiBold).font_id(ctx)
    }
}

/// fastframe-ui's fastframe menu style, with each row's highlight easing in
/// and out under the pointer or keyboard focus instead of snapping.
pub struct AnimatedMenu;

impl MenuStyle for AnimatedMenu {
    fn paint(&self, ui: &Ui, item: &MenuItemConfiguration<'_>) {
        let ctx = ui.ctx();
        let theme = fastframe_ui::tokens(ctx);
        let state = item.state;
        let row_id = egui::Id::unique((
            "fastifypp-menu-row",
            item.rect.left().round() as i32,
            item.rect.top().round() as i32,
        ));
        let lit = state.enabled && (item.highlighted || item.open);
        // A row that was not on screen last pass starts at its target: a
        // reopened menu must not replay the highlight it closed with.
        let seen_id = row_id.with("seen");
        let pass = ctx.cumulative_pass_nr();
        let fresh = ctx
            .data(|data| data.get_temp::<u64>(seen_id))
            .is_none_or(|seen| seen + 1 < pass);
        ctx.data_mut(|data| data.insert_temp(seen_id, pass));
        let reveal = if fresh {
            crate::motion::state(ctx, row_id, lit, 0.0)
        } else {
            crate::motion::hover(ctx, row_id, lit)
        };
        if reveal > 0.001 {
            let base = if item.role == ButtonRole::Destructive {
                let alpha: f32 = if theme.dark { 0.18 } else { 0.1 };
                crate::motion::fade(theme.danger.background, alpha)
            } else if theme.dark {
                theme.secondary.hover
            } else {
                theme.secondary.background
            };
            item.paint_highlight(crate::motion::fade(base, reveal));
        }
        let secondary = if state.enabled {
            theme.muted_foreground
        } else {
            crate::motion::fade(theme.muted_foreground, 0.5)
        };
        let ink = self.foreground(&theme, item);
        item.paint_content(ui, MenuItemColors::new(ink, secondary));
    }

    fn foreground(&self, theme: &Tokens, item: &MenuItemConfiguration<'_>) -> Color32 {
        <fastframe_ui::fastframe_styles::Menu as MenuStyle>::foreground(
            &fastframe_ui::fastframe_styles::Menu,
            theme,
            item,
        )
    }

    fn frame(&self, theme: &Tokens) -> Frame {
        <fastframe_ui::fastframe_styles::Menu as MenuStyle>::frame(
            &fastframe_ui::fastframe_styles::Menu,
            theme,
        )
    }
}

/// The styles, shared so a `Button::style` can borrow them for `'static`.
pub static PILL: PillStyle = PillStyle;

/// fastify++'s focus ring: the accent, two points out, on any button.
fn focus_ring(ui: &egui::Ui, button: &ButtonConfiguration<'_>) {
    if button.state.focused {
        button.painter().rect_stroke(
            button.rect.expand(2.0),
            4.0,
            ui.visuals().selection.stroke,
            StrokeKind::Outside,
        );
    }
}

/// The styles, shared so a `Button::style` can borrow them for `'static`.
pub static SOFT: SoftStyle = SoftStyle;

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG relative luminance of an opaque colour.
    fn luminance(color: Color32) -> f32 {
        let channel = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The old selected label: the translucent window colour blended over the
    /// selected fill, as egui painted it.
    fn washed_out(background: Color32, fill: Color32) -> Color32 {
        let cover = 255 - u32::from(background.a());
        let blend =
            |src: u8, dst: u8| ((u32::from(src) * 255 + u32::from(dst) * cover) / 255) as u8;
        Color32::from_rgb(
            blend(background.r(), fill.r()),
            blend(background.g(), fill.g()),
            blend(background.b(), fill.b()),
        )
    }

    #[test]
    fn selected_soft_button_ink_is_opaque_and_readable_on_both_palettes() {
        for palette in [Palette::dark(), Palette::light()] {
            let theme = colors(&palette);
            let fill = theme.foreground;
            let [r, g, b, _] = theme.background.to_srgba_unmultiplied();
            let ink = Color32::from_rgb(r, g, b);
            assert_eq!(ink.a(), 255, "selected ink must be opaque");
            let ratio = contrast(fill, ink);
            assert!(
                ratio >= 4.5,
                "selected soft button text must be readable (dark={}): {ratio:.2}",
                palette.dark
            );
            let old = contrast(fill, washed_out(theme.background, fill));
            assert!(
                old < 3.0,
                "the raw translucent window colour was the washed-out case (dark={}): {old:.2}",
                palette.dark
            );
        }
    }

    #[test]
    fn on_text_is_opaque_page_ink_for_each_palette() {
        for palette in [Palette::dark(), Palette::light()] {
            let ink = palette.on_text();
            assert_eq!(ink.a(), 255);
            let ratio = contrast(palette.text, ink);
            assert!(
                ratio >= 4.5,
                "on_text must read on a text-filled disc (dark={}): {ratio:.2}",
                palette.dark
            );
        }
    }

    /// Draws a button in a small window, returning the frame and its rect.
    fn draw_button(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        button: &dyn Fn(&mut Ui) -> egui::Response,
    ) -> (egui::FullOutput, Rect) {
        let mut rect = Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(320.0, 120.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                rect = button(ui).rect;
            },
        );
        output.textures_delta.clear();
        (output, rect)
    }

    fn filled_rect(output: &egui::FullOutput, rect: Rect) -> Option<Color32> {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Rect(shape) if shape.rect == rect => Some(shape.fill),
                _ => None,
            })
    }

    /// Soft and primary pill buttons ease their fill to the hovered colour
    /// under the pointer, and show it at once when less motion is asked for.
    #[test]
    fn button_fills_ease_to_hover_and_snap_under_reduced_motion() {
        for reduced in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let palette = Palette::dark();
            crate::theme::apply(&ctx, &palette);
            crate::motion::apply(&ctx, reduced);
            let tokens = fastframe_ui::tokens(&ctx);
            let cases: [(&str, Color32, Color32); 2] = [
                ("soft", tokens.secondary.background, tokens.secondary.hover),
                ("pill", tokens.primary.background, tokens.primary.hover),
            ];
            for (kind, rest, hovered) in cases {
                let button = |ui: &mut Ui| match kind {
                    "soft" => ui.add(
                        fastframe_ui::Button::new("Save")
                            .size(Size::Small)
                            .style(&SOFT),
                    ),
                    _ => ui.add(
                        fastframe_ui::Button::new("Play")
                            .role(ButtonRole::Primary)
                            .size(Size::Medium)
                            .style(&PILL),
                    ),
                };
                let draw = |events| draw_button(&ctx, events, &button);
                let (_, rect) = draw(vec![egui::Event::PointerGone]);
                let center = rect.center();
                let (first, _) = draw(vec![egui::Event::PointerMoved(center)]);
                if reduced {
                    assert_eq!(
                        filled_rect(&first, rect),
                        Some(hovered),
                        "{kind}: reduced motion shows the hovered fill at once"
                    );
                    // egui keeps the pointer's place for one more frame after
                    // PointerGone, so the second frame is the one that sees
                    // the pointer gone from the button.
                    let _ = draw(vec![egui::Event::PointerGone]);
                    let (gone, _) = draw(vec![egui::Event::PointerGone]);
                    assert_eq!(
                        filled_rect(&gone, rect),
                        Some(rest),
                        "{kind}: reduced motion snaps back at once"
                    );
                    continue;
                }
                let start = filled_rect(&first, rect).expect("the fill eases in");
                assert_ne!(start, rest, "{kind}: the first frame is still easing in");
                assert_ne!(start, hovered, "{kind}: the first frame is not settled");
                let mut settled = first;
                for _ in 0..20 {
                    settled = draw(vec![egui::Event::PointerMoved(center)]).0;
                }
                assert_eq!(
                    filled_rect(&settled, rect),
                    Some(hovered),
                    "{kind}: the fill settles on the hovered colour"
                );
                // egui keeps the pointer's place for one more frame after
                // PointerGone; the next frame is the first one leaving, and
                // the one after is already easing back.
                let _ = draw(vec![egui::Event::PointerGone]);
                let _ = draw(vec![egui::Event::PointerGone]);
                let (gone, _) = draw(vec![egui::Event::PointerGone]);
                let leaving = filled_rect(&gone, rect).expect("the fill eases out");
                assert_ne!(leaving, hovered, "{kind}: leaving eases back");
                assert_ne!(leaving, rest, "{kind}: leaving does not snap");
                let mut back = gone;
                for _ in 0..20 {
                    back = draw(vec![egui::Event::PointerGone]).0;
                }
                assert_eq!(
                    filled_rect(&back, rect),
                    Some(rest),
                    "{kind}: the fill settles back at rest"
                );
            }
        }
    }

    /// Icon buttons and play discs ease their tint between the resting and
    /// hovered colours and snap straight to it under reduced motion.
    #[test]
    fn icon_tints_ease_to_hover_and_snap_under_reduced_motion() {
        for reduced in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let palette = Palette::dark();
            crate::theme::apply(&ctx, &palette);
            crate::motion::apply(&ctx, reduced);
            let cases: [(&str, Icon, f32); 2] = [
                ("icon", Icon::Heart, 17.0),
                ("play", Icon::PlayFilled, 26.0),
            ];
            for (kind, icon, size) in cases {
                let button = |ui: &mut Ui| {
                    ui.push_id(kind, |ui| {
                        crate::theme::icon_button(
                            ui,
                            icon,
                            size,
                            palette.secondary,
                            palette.text,
                            "Toggle",
                        )
                    })
                    .inner
                };
                let draw = |events| draw_button(&ctx, events, &button);
                let (_, rect) = draw(vec![egui::Event::PointerGone]);
                let center = rect.center();
                let (first, _) = draw(vec![egui::Event::PointerMoved(center)]);
                let tint = |output: &egui::FullOutput| {
                    output
                        .shapes
                        .iter()
                        .find_map(|clipped| match &clipped.shape {
                            egui::epaint::Shape::Rect(shape)
                                if shape.brush.is_some() && rect.contains(shape.rect.center()) =>
                            {
                                Some(shape.fill)
                            }
                            _ => None,
                        })
                };
                if reduced {
                    assert_eq!(
                        tint(&first),
                        Some(palette.text),
                        "{kind}: reduced motion shows the hovered tint at once"
                    );
                    continue;
                }
                let start = tint(&first).expect("the tint eases in");
                assert_ne!(start, palette.secondary, "{kind}: still easing in");
                assert_ne!(start, palette.text, "{kind}: not settled yet");
                let mut settled = first;
                for _ in 0..20 {
                    settled = draw(vec![egui::Event::PointerMoved(center)]).0;
                }
                assert_eq!(
                    tint(&settled),
                    Some(palette.text),
                    "{kind}: the tint settles on the hovered colour"
                );
            }
        }
    }
}
