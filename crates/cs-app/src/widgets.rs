use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Layout, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};

use crate::theme::{
    self, ACCENT, ACCENT_BG, ACCENT_BRIGHT, ACCENT_DEEP, BORDER, BORDER_STRONG, CARD, CARD_HOVER,
    ERROR, PANEL_RAISED, TEXT, TEXT_DIM, TEXT_MUTED, WARNING, family_semibold, regular, semibold,
};

pub fn text_strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(semibold(size)).color(TEXT)
}

pub fn text_regular(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(regular(size)).color(TEXT)
}

pub fn text_dim(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(regular(size)).color(TEXT_DIM)
}

pub fn text_mono(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(theme::mono(size)).color(TEXT_DIM)
}

pub fn section_label(ui: &mut Ui, label: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(label.to_ascii_uppercase())
            .font(FontId::new(10.0, family_semibold()))
            .color(TEXT_MUTED),
    );
}

pub fn accent_button(ui: &mut Ui, label: impl Into<String>) -> Response {
    let response = ui.add(
        Button::new(
            RichText::new(label)
                .font(FontId::new(12.5, family_semibold()))
                .color(Color32::from_rgb(4, 24, 22)),
        )
        .fill(ACCENT)
        .stroke(Stroke::new(1.0, Color32::from_rgb(120, 246, 222)))
        .corner_radius(8)
        .min_size(vec2(0.0, 32.0)),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn secondary_button(ui: &mut Ui, label: impl Into<String>) -> Response {
    let response = ui.add(
        Button::new(
            RichText::new(label)
                .font(FontId::new(12.5, family_semibold()))
                .color(TEXT),
        )
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(8)
        .min_size(vec2(0.0, 32.0)),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn ghost_button(ui: &mut Ui, label: impl Into<String>) -> Response {
    let response = ui.add(
        Button::new(
            RichText::new(label)
                .font(FontId::new(12.5, family_semibold()))
                .color(TEXT_DIM),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(8)
        .min_size(vec2(0.0, 30.0)),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn toggle_button(ui: &mut Ui, label: impl Into<String>, selected: bool) -> Response {
    let (fill, stroke, text) = if selected {
        (ACCENT_BG, Stroke::new(1.0, ACCENT_DEEP), ACCENT_BRIGHT)
    } else {
        (Color32::TRANSPARENT, Stroke::NONE, TEXT_DIM)
    };
    let response = ui.add(
        Button::new(
            RichText::new(label)
                .font(FontId::new(12.0, family_semibold()))
                .color(text),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(7)
        .min_size(vec2(0.0, 28.0)),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    Frame::new()
        .fill(color.gamma_multiply(0.14))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.35)))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(FontId::new(10.0, family_semibold()))
                    .color(color),
            );
        })
        .response
}

pub fn card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) -> egui::InnerResponse<()> {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, add_contents)
}

pub fn hairline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BORDER);
}

pub fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), size * 0.32, color);
}

/// The CircuitScope mark: a partial scope ring with two circuit terminals and a
/// via at its centre. It is drawn procedurally so it stays crisp at every scale.
pub fn logo(ui: &mut Ui, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = size * 0.42;
    painter.rect_filled(
        rect.shrink(1.0),
        CornerRadius::same((size * 0.28) as u8),
        Color32::from_rgb(8, 27, 28),
    );
    painter.rect_stroke(
        rect.shrink(0.7),
        CornerRadius::same((size * 0.28) as u8),
        Stroke::new(1.0, Color32::from_rgb(25, 74, 70)),
        StrokeKind::Inside,
    );

    let steps = 28;
    let start = -0.35 * std::f32::consts::TAU;
    let end = 0.45 * std::f32::consts::TAU;
    let mut points = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let t = index as f32 / steps as f32;
        let angle = start + (end - start) * t;
        points.push(center + Vec2::angled(angle) * radius);
    }
    painter.add(Shape::line(
        points.clone(),
        Stroke::new(size * 0.075, ACCENT),
    ));

    let terminal_radius = size * 0.065;
    painter.circle_filled(points[0], terminal_radius, ACCENT_BRIGHT);
    painter.circle_stroke(
        points[0],
        terminal_radius * 2.0,
        Stroke::new(1.0, ACCENT_DEEP),
    );
    painter.circle_filled(points[points.len() - 1], terminal_radius, theme::COPPER);
    painter.circle_filled(center, terminal_radius * 0.85, theme::PANEL);
    painter.circle_filled(center, terminal_radius * 0.42, ACCENT_BRIGHT);

    let trace_y = center.y + radius * 0.62;
    let trace_points = [
        pos2(rect.left() + size * 0.22, trace_y),
        pos2(rect.left() + size * 0.42, trace_y),
        pos2(rect.left() + size * 0.56, trace_y + size * 0.08),
    ];
    painter.add(Shape::line(
        trace_points.to_vec(),
        Stroke::new(1.4, ACCENT_DEEP),
    ));
    painter.circle_filled(trace_points[0], 1.6, theme::COPPER);

    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn brand(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        logo(ui, 32.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = -1.0;
            ui.label(
                RichText::new("N A V E L E C T")
                    .font(FontId::new(8.5, family_semibold()))
                    .color(TEXT_MUTED),
            );
            ui.label(
                RichText::new("CircuitScope")
                    .font(semibold(17.0))
                    .color(TEXT),
            );
        });
    });
}

pub fn tooltip(response: Response, text: &str) -> Response {
    response.on_hover_text(text)
}

pub fn empty_state(ui: &mut Ui, title: &str, detail: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(30.0);
        ui.label(RichText::new(title).font(semibold(16.0)).color(TEXT));
        ui.add_space(4.0);
        ui.label(RichText::new(detail).font(regular(12.0)).color(TEXT_MUTED));
        ui.add_space(30.0);
    });
}

pub fn severity_color(severity: circuitscope_core::Severity) -> Color32 {
    match severity {
        circuitscope_core::Severity::Info => theme::SIGNAL,
        circuitscope_core::Severity::Warning => WARNING,
        circuitscope_core::Severity::Error => ERROR,
    }
}

/// A compact, non-interactive tag used in the inspection panel.
pub fn metric_row(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).font(regular(12.0)).color(TEXT_MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).font(theme::mono(11.5)).color(TEXT));
        });
    });
}

/// Draw a small label/value pair inside an existing rectangle for custom panels.
pub fn paint_chip(painter: &egui::Painter, rect: Rect, text: &str, color: Color32) {
    painter.rect_filled(rect, CornerRadius::same(5), color.gamma_multiply(0.14));
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0, color.gamma_multiply(0.3)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::new(10.0, family_semibold()),
        color,
    );
}

pub fn full_row_button(ui: &mut Ui, text: RichText, selected: bool) -> Response {
    let width = ui.available_width();
    let response = ui.add_sized(
        [width, 30.0],
        Button::new(text).selected(selected).fill(if selected {
            ACCENT_BG
        } else {
            Color32::TRANSPARENT
        }),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn scroll_area(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, add_contents);
}

pub fn panel_frame(fill: Color32) -> Frame {
    Frame::new().fill(fill)
}

pub fn subtle_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BORDER);
}

pub fn top_stroke(ui: &mut Ui) {
    let width = ui.available_width();
    ui.painter().line_segment(
        [
            ui.cursor().left_top(),
            ui.cursor().left_top() + vec2(width, 0.0),
        ],
        Stroke::new(1.0, BORDER),
    );
}

pub fn icon_cross(ui: &mut Ui, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let center = rect.center();
    let arm = size * 0.22;
    let stroke = Stroke::new(1.5, if response.hovered() { TEXT } else { TEXT_MUTED });
    ui.painter()
        .line_segment([center - vec2(arm, arm), center + vec2(arm, arm)], stroke);
    ui.painter()
        .line_segment([center + vec2(arm, -arm), center - vec2(arm, -arm)], stroke);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn make_text_style(ui: &mut Ui) -> &mut egui::Style {
    ui.style_mut()
}

pub fn card_tint(ui: &mut Ui, tint: Color32, add_contents: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(tint)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, add_contents);
}

pub fn hover_card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(CARD_HOVER)
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, add_contents);
}

pub fn panel_raised() -> Color32 {
    PANEL_RAISED
}

pub fn primary_ghost(ui: &mut Ui, label: impl Into<String>) -> Response {
    ghost_button(ui, label)
}

pub fn monospace_style() -> TextStyle {
    TextStyle::Monospace
}
