//! fastify++'s look for fastframe-ui's components: fastframe's own look
//! customised to fastify++'s shapes, drawn in fastify++'s palette, and the
//! button styles fastify++'s controls draw with.
//!
//! The palette fills fastframe-ui's colours through the sixteen base
//! names every fastframe palette shares, so a theme file, Omarchy's palette
//! or the album-art tint reach the components the same way they reach
//! fastify++'s own views.

use egui::{Color32, Rect, StrokeKind, Vec2};
use fastframe_ui::{
    BaseColors, ButtonConfiguration, ButtonStyle, Colors, ControlSizes, Elevation, Look, PerSize,
    ShadowColors, ShadowShape, Size, Theme, Tokens,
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

/// A play triangle's frameless icon: fastframe-ui's
/// [`FramelessIcon`](fastframe_ui::button_styles::FramelessIcon), moved by
/// the triangle's optical offset ([`crate::theme::play_glyph_offset`]),
/// which fastframe-ui's style has no room for. Every other icon button
/// draws with fastframe-ui's own.
pub struct PlayIconStyle {
    pub icon: Icon,
    pub size: f32,
    pub color: Color32,
    pub hover: Color32,
}

impl ButtonStyle for PlayIconStyle {
    fn paint(&self, ui: &egui::Ui, button: &ButtonConfiguration<'_>) {
        let state = button.state;
        let tint = if !state.enabled {
            self.color.gamma_multiply(0.5)
        } else if state.hovered || state.focused {
            self.hover
        } else {
            self.color
        };
        let size = if state.pressed {
            self.size * 0.92
        } else {
            self.size
        };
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
    fn paint(&self, ui: &egui::Ui, button: &ButtonConfiguration<'_>) {
        let theme = button.tokens();
        let state = button.state;
        let fill = if state.selected {
            theme.foreground
        } else if state.hovered {
            theme.secondary.hover
        } else {
            theme.secondary.background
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
}
