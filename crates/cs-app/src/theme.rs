//! Visual language for Navelect CircuitScope.
//!
//! The application stays dark by design: engineering data is the brightest
//! thing on screen. Teal marks interaction and current selection, amber marks
//! caution, and copper-derived hues are reserved for actual board layers.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    Shadow, Stroke, TextStyle, ThemePreference, Vec2, Visuals,
};

pub const APP_BG: Color32 = Color32::from_rgb(6, 9, 14);
pub const PANEL: Color32 = Color32::from_rgb(10, 16, 24);
pub const PANEL_RAISED: Color32 = Color32::from_rgb(13, 21, 31);
pub const CARD: Color32 = Color32::from_rgb(16, 26, 38);
pub const CARD_HOVER: Color32 = Color32::from_rgb(21, 34, 49);
pub const BORDER: Color32 = Color32::from_rgb(25, 40, 57);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(39, 60, 82);
pub const TEXT: Color32 = Color32::from_rgb(232, 239, 248);
pub const TEXT_DIM: Color32 = Color32::from_rgb(150, 166, 186);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(94, 113, 135);
pub const ACCENT: Color32 = Color32::from_rgb(86, 228, 202);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(135, 249, 225);
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(24, 99, 91);
pub const ACCENT_BG: Color32 = Color32::from_rgb(13, 42, 41);
pub const SIGNAL: Color32 = Color32::from_rgb(112, 168, 255);
pub const COPPER: Color32 = Color32::from_rgb(240, 160, 92);
pub const SUCCESS: Color32 = Color32::from_rgb(92, 220, 164);
pub const WARNING: Color32 = Color32::from_rgb(244, 187, 93);
pub const ERROR: Color32 = Color32::from_rgb(255, 113, 113);
// Neutral default solder-mask/base colour. The old green default was visible
// as a green halo in the pour clearances around every copper trace on boards
// that do not specify a mask colour in their stackup.
pub const BOARD_TOP: Color32 = Color32::from_rgb(20, 22, 26);
pub const BOARD_BOTTOM: Color32 = Color32::from_rgb(14, 18, 24);
pub const FR4_SIDE: Color32 = Color32::from_rgb(102, 85, 54);

pub const FAMILY_SEMIBOLD: &str = "Inter SemiBold";
pub const FAMILY_REGULAR: &str = "Inter";
pub const FAMILY_MONO: &str = "JetBrains Mono";

pub fn family_semibold() -> FontFamily {
    FontFamily::Name(Arc::from(FAMILY_SEMIBOLD))
}

pub fn family_mono() -> FontFamily {
    FontFamily::Name(Arc::from(FAMILY_MONO))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, family_semibold())
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, family_mono())
}

pub fn install(ctx: &Context) {
    install_fonts(ctx);
    ctx.options_mut(|options| {
        options.theme_preference = ThemePreference::Dark;
    });

    let mut style = (*ctx.global_style()).clone();
    style.visuals = visuals();
    style.spacing = spacing();
    style.text_styles.insert(TextStyle::Heading, semibold(24.0));
    style.text_styles.insert(TextStyle::Body, regular(13.5));
    style.text_styles.insert(TextStyle::Button, semibold(12.5));
    style.text_styles.insert(TextStyle::Small, regular(11.0));
    style.text_styles.insert(TextStyle::Monospace, mono(12.0));
    ctx.set_global_style(style);
}

fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "InterSemiBold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "JetBrainsMono".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );

    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".to_owned());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "JetBrainsMono".to_owned());

    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut semibold_family = vec!["InterSemiBold".to_owned()];
    semibold_family.extend(fallback.iter().cloned());
    fonts.families.insert(
        FontFamily::Name(Arc::from(FAMILY_SEMIBOLD)),
        semibold_family,
    );

    let mono_fallback = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mut mono_family = vec!["JetBrainsMono".to_owned()];
    mono_family.extend(mono_fallback.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(Arc::from(FAMILY_MONO)), mono_family);

    ctx.set_fonts(fonts);
}

fn visuals() -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.override_text_color = Some(TEXT);
    visuals.weak_text_color = Some(TEXT_DIM);
    visuals.panel_fill = PANEL;
    visuals.window_fill = PANEL_RAISED;
    visuals.window_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.faint_bg_color = PANEL_RAISED;
    visuals.extreme_bg_color = APP_BG;
    visuals.text_edit_bg_color = Some(APP_BG);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = ERROR;
    visuals.selection.bg_fill = ACCENT_DEEP;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };

    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_DEEP);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, ACCENT_BRIGHT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = ACCENT_DEEP;
    visuals.widgets.active.weak_bg_fill = ACCENT_DEEP;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, ACCENT_BRIGHT);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = CARD_HOVER;
    visuals.widgets.open.weak_bg_fill = CARD_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    visuals
}

fn spacing() -> egui::Spacing {
    let mut spacing = egui::Spacing {
        item_spacing: Vec2::new(8.0, 6.0),
        button_padding: Vec2::new(12.0, 6.0),
        interact_size: Vec2::new(40.0, 30.0),
        window_margin: Margin::same(12),
        menu_margin: Margin::same(10),
        indent: 18.0,
        ..Default::default()
    };
    spacing.scroll.bar_width = 7.0;
    spacing.scroll.floating = true;
    spacing.scroll.floating_width = 3.0;
    spacing.scroll.floating_allocated_width = 0.0;
    spacing.tooltip_width = 340.0;
    spacing
}

pub fn layer_color(name: &str, copper_index: Option<usize>, copper_count: usize) -> Color32 {
    if name == "F.Cu" {
        return Color32::from_rgb(240, 152, 84);
    }
    if name == "B.Cu" {
        return Color32::from_rgb(92, 135, 235);
    }
    if let Some(index) = copper_index {
        const INNER: [Color32; 8] = [
            Color32::from_rgb(226, 190, 92),
            Color32::from_rgb(84, 205, 172),
            Color32::from_rgb(176, 130, 242),
            Color32::from_rgb(236, 118, 160),
            Color32::from_rgb(128, 198, 238),
            Color32::from_rgb(206, 167, 121),
            Color32::from_rgb(159, 217, 112),
            Color32::from_rgb(210, 137, 222),
        ];
        let _ = copper_count;
        let palette_index = index.saturating_sub(1) % INNER.len();
        return INNER[palette_index];
    }
    match name {
        "Edge.Cuts" => Color32::from_rgb(188, 207, 226),
        "F.SilkS" | "F.Silkscreen" => Color32::from_rgb(230, 237, 246),
        "B.SilkS" | "B.Silkscreen" => Color32::from_rgb(184, 197, 215),
        "F.Fab" => Color32::from_rgb(156, 136, 108),
        "B.Fab" => Color32::from_rgb(128, 113, 92),
        "F.CrtYd" | "B.CrtYd" => Color32::from_rgb(99, 123, 143),
        "F.Mask" => Color32::from_rgb(76, 135, 108),
        "B.Mask" => Color32::from_rgb(61, 111, 96),
        "F.Paste" | "B.Paste" => Color32::from_rgb(152, 155, 162),
        "F.Adhes" | "B.Adhes" => Color32::from_rgb(109, 117, 131),
        layer if layer.starts_with("User.") => Color32::from_rgb(119, 136, 166),
        _ => Color32::from_rgb(129, 147, 169),
    }
}

/// Apply the shared net-highlight rule used by both renderers.
///
/// When no net is highlighted, the layer colour is returned unchanged. A
/// highlighted net is drawn in the interface accent; unrelated copper is
/// darkened rather than made transparent so overlapping shapes remain stable.
pub fn net_color(base: Color32, net: Option<&str>, highlight: Option<&str>) -> Color32 {
    let Some(highlight) = highlight else {
        return base;
    };
    if net == Some(highlight) {
        return ACCENT_BRIGHT;
    }
    let dim = |channel: u8| ((channel as f32) * 0.23) as u8;
    Color32::from_rgb(dim(base.r()), dim(base.g()), dim(base.b()))
}

/// Linear mix of two interface colours, used to sink copper pours into the
/// substrate without losing the layer's identity.
pub fn mix(a: Color32, b: Color32, amount: f32) -> Color32 {
    let amount = amount.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * amount) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * amount) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * amount) as u8,
    )
}

/// Engineering heat-map palette. The input is normalised over the result's
/// observed range (0 = coolest board cell, 1 = hottest).
pub fn thermal_color(normalized: f32, alpha: u8) -> Color32 {
    const STOPS: [(f32, [u8; 3]); 7] = [
        (0.00, [20, 32, 92]),
        (0.20, [26, 104, 190]),
        (0.40, [28, 170, 190]),
        (0.58, [82, 200, 120]),
        (0.74, [235, 210, 66]),
        (0.88, [242, 126, 38]),
        (1.00, [208, 34, 52]),
    ];
    let value = normalized.clamp(0.0, 1.0);
    let pair = STOPS
        .windows(2)
        .find(|pair| value >= pair[0].0 && value <= pair[1].0);
    let (a, b, t) = match pair {
        Some(pair) => {
            let t = if (pair[1].0 - pair[0].0).abs() < 1.0e-6 {
                0.0
            } else {
                (value - pair[0].0) / (pair[1].0 - pair[0].0)
            };
            (pair[0].1, pair[1].1, t)
        }
        None => (STOPS[STOPS.len() - 1].1, STOPS[STOPS.len() - 1].1, 0.0),
    };
    let channel = |index: usize| (a[index] as f32 + (b[index] as f32 - a[index] as f32) * t) as u8;
    Color32::from_rgba_unmultiplied(channel(0), channel(1), channel(2), alpha)
}
