use circuitscope_core::board::via_uses_layer;
use circuitscope_core::geometry::{Point, Rect, distance_to_segment, point_in_polygon};
use circuitscope_core::{Board, Footprint, ItemRef, Pad, Track, Via};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect as EguiRect, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::document::{Document, LayerView};
use crate::polygon::triangulate_simple;
use crate::shapes::pad_outline;
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardSide {
    Top,
    Bottom,
}

impl BoardSide {
    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Bottom => "Bottom",
        }
    }
}

pub struct View2D {
    pub center: Point,
    pub zoom: f32,
    pub side: BoardSide,
    pub fit_pending: bool,
    pub cursor_world: Option<Point>,
}

impl Default for View2D {
    fn default() -> Self {
        Self {
            center: Point::ZERO,
            zoom: 12.0,
            side: BoardSide::Top,
            fit_pending: true,
            cursor_world: None,
        }
    }
}

impl View2D {
    pub fn request_fit(&mut self) {
        self.fit_pending = true;
    }

    pub fn fit_bounds(&mut self, bounds: Rect, rect: EguiRect) {
        let padding = 56.0_f32;
        let available_width = (rect.width() - padding * 2.0).max(40.0);
        let available_height = (rect.height() - padding * 2.0).max(40.0);
        let width = bounds.width().max(1.0e-4) as f32;
        let height = bounds.height().max(1.0e-4) as f32;
        self.zoom = (available_width / width)
            .min(available_height / height)
            .clamp(0.02, 50_000.0);
        self.center = bounds.center();
    }

    pub fn focus_point(&mut self, point: Point) {
        self.center = point;
    }
}

pub struct View2DOutput {
    pub cursor_world: Option<Point>,
}

struct CanvasTransform {
    rect: EguiRect,
    center: Point,
    zoom: f32,
    side: BoardSide,
}

impl CanvasTransform {
    fn to_screen(&self, point: Point) -> Pos2 {
        let x_sign = if self.side == BoardSide::Top {
            1.0
        } else {
            -1.0
        };
        let dx = (point.x - self.center.x) as f32 * self.zoom * x_sign;
        let dy = (point.y - self.center.y) as f32 * self.zoom;
        pos2(self.rect.center().x + dx, self.rect.center().y + dy)
    }

    fn to_world(&self, position: Pos2) -> Point {
        let x_sign = if self.side == BoardSide::Top {
            1.0
        } else {
            -1.0
        };
        let dx = (position.x - self.rect.center().x) / self.zoom * x_sign;
        let dy = (position.y - self.rect.center().y) / self.zoom;
        Point::new(self.center.x + dx as f64, self.center.y + dy as f64)
    }

    fn screen_rect(&self, bounds: Rect) -> EguiRect {
        let a = self.to_screen(bounds.min);
        let b = self.to_screen(bounds.max);
        EguiRect::from_two_pos(a, b)
    }
}

pub fn show(ui: &mut Ui, rect: EguiRect, document: &mut Document) -> View2DOutput {
    let Document {
        project,
        layers,
        render_data,
        view2d,
        selected,
        hover,
        highlight_net,
        scene_dirty,
        measure_mode,
        measurement,
        analysis,
        ..
    } = document;
    let board = &project.board;

    let mut canvas = CanvasTransform {
        rect,
        center: view2d.center,
        zoom: view2d.zoom,
        side: view2d.side,
    };
    if view2d.fit_pending {
        if let Some(bounds) = board.bounds() {
            view2d.fit_bounds(bounds, rect);
        } else {
            view2d.center = Point::ZERO;
            view2d.zoom = 10.0;
        }
        view2d.fit_pending = false;
        canvas.center = view2d.center;
        canvas.zoom = view2d.zoom;
    }

    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let pointer = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos());
    let hovered = response.hovered();
    let pick_slop = (6.0 / view2d.zoom as f64).clamp(0.002, 4.0);

    // Wheel zoom anchors the world point under the cursor.
    if hovered {
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        if scroll.abs() > 0.01 {
            let anchor = pointer.unwrap_or(rect.center());
            let before = canvas.to_world(anchor);
            let factor = (scroll * 0.0025).exp();
            view2d.zoom = (view2d.zoom * factor).clamp(0.02, 100_000.0);
            canvas.zoom = view2d.zoom;
            let after = canvas.to_world(anchor);
            view2d.center.x += before.x - after.x;
            view2d.center.y += before.y - after.y;
            canvas.center = view2d.center;
        }
    }

    if response.dragged_by(egui::PointerButton::Primary) {
        let delta = response.drag_delta();
        let x_sign = if view2d.side == BoardSide::Top {
            1.0
        } else {
            -1.0
        };
        view2d.center.x -= delta.x as f64 / view2d.zoom as f64 * x_sign;
        view2d.center.y -= delta.y as f64 / view2d.zoom as f64;
        canvas.center = view2d.center;
    }

    let cursor_world = if hovered {
        pointer.map(|position| canvas.to_world(position))
    } else {
        None
    };
    view2d.cursor_world = cursor_world;

    if hovered && !response.dragged() {
        *hover = cursor_world.and_then(|world| pick_item(board, layers, world, pick_slop));
    } else if !hovered {
        *hover = None;
    }

    if response.clicked()
        && let Some(position) = response.interact_pointer_pos()
    {
        let world = canvas.to_world(position);
        if *measure_mode {
            if measurement.start.is_none() || measurement.end.is_some() {
                measurement.start = Some(world);
                measurement.end = None;
            } else {
                measurement.end = Some(world);
            }
        } else {
            let picked = pick_item(board, layers, world, pick_slop);
            *selected = picked.clone();
            if highlight_net.is_some() {
                *scene_dirty = true;
            }
            *highlight_net = None;
            *hover = picked;
        }
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::APP_BG);
    draw_grid(&painter, &canvas);

    let board_color = if view2d.side == BoardSide::Top {
        theme::BOARD_TOP
    } else {
        theme::BOARD_BOTTOM
    };

    if !render_data.board_shape.triangles.is_empty() {
        paint_triangles(
            &painter,
            &render_data.board_shape.triangles,
            &canvas,
            Color32::from_black_alpha(80),
            vec2(0.0, 6.0),
        );
        paint_triangles(
            &painter,
            &render_data.board_shape.triangles,
            &canvas,
            board_color,
            Vec2::ZERO,
        );
    }

    draw_copper(
        &painter,
        board,
        layers,
        render_data,
        &canvas,
        highlight_net.as_deref(),
    );
    draw_board_graphics(&painter, board, layers, &canvas);
    draw_edges(&painter, board, layers, &canvas);
    if let Some(result) = analysis.visible_thermal() {
        draw_thermal_map(&painter, &canvas, result);
    }
    if let Some((result, layer)) = analysis.visible_current() {
        draw_current_map(&painter, &canvas, result, layer);
    }
    draw_component_labels(&painter, board, layers, &canvas, selected, hover);

    if let Some(item) = hover {
        draw_item_highlight(&painter, board, layers, &canvas, item, theme::SIGNAL, 1.3);
    }
    if let Some(item) = selected {
        draw_item_highlight(&painter, board, layers, &canvas, item, theme::ACCENT, 2.0);
    }

    draw_measurement(&painter, &canvas, *measure_mode, measurement, cursor_world);

    if render_data.board_shape.fallback {
        paint_chip(
            &painter,
            pos2(rect.left() + 14.0, rect.top() + 14.0),
            "Rectangular outline fallback",
            theme::WARNING,
        );
    }
    if board.outline.loops.is_empty() && board.footprints.is_empty() {
        let center = rect.center();
        painter.text(
            center - vec2(0.0, 16.0),
            Align2::CENTER_CENTER,
            "No board geometry",
            FontId::new(18.0, theme::semibold(18.0).family),
            theme::TEXT_DIM,
        );
        painter.text(
            center + vec2(0.0, 10.0),
            Align2::CENTER_CENTER,
            "This project has no placed footprints or Edge.Cuts geometry yet.",
            FontId::new(12.0, theme::regular(12.0).family),
            theme::TEXT_MUTED,
        );
    }

    if view2d.side == BoardSide::Bottom {
        paint_chip(
            &painter,
            pos2(rect.right() - 92.0, rect.top() + 14.0),
            "BOTTOM VIEW",
            theme::SIGNAL,
        );
    }
    draw_scale_bar(&painter, &canvas);
    if let Some(result) = analysis.visible_thermal() {
        draw_thermal_legend(&painter, rect, &canvas, result);
    }
    if let Some((result, layer)) = analysis.visible_current() {
        draw_current_legend(&painter, rect, &canvas, result, layer);
    }

    View2DOutput { cursor_world }
}

fn draw_thermal_map(
    painter: &Painter,
    canvas: &CanvasTransform,
    result: &circuitscope_analysis::ThermalResult,
) {
    draw_scalar_map(
        painter,
        canvas,
        result.origin_mm,
        result.cell_mm,
        result.cols,
        result.rows,
        &result.active,
        &result.temperatures_c,
        result.min_c,
        result.max_c,
    );
}

fn draw_current_map(
    painter: &Painter,
    canvas: &CanvasTransform,
    result: &circuitscope_analysis::CurrentResult,
    layer_index: usize,
) {
    let Some(values) = result.current_density_a_mm2.get(layer_index) else {
        return;
    };
    let Some(coverage) = result.copper_fraction.get(layer_index) else {
        return;
    };
    let active = coverage
        .iter()
        .map(|coverage| *coverage > 0.0)
        .collect::<Vec<_>>();
    let max = result
        .layer_max_density_a_mm2
        .get(layer_index)
        .copied()
        .unwrap_or(0.0);
    draw_scalar_map(
        painter,
        canvas,
        result.origin_mm,
        result.cell_mm,
        result.cols,
        result.rows,
        &active,
        values,
        0.0,
        max,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_scalar_map(
    painter: &Painter,
    canvas: &CanvasTransform,
    origin_mm: Point,
    cell_mm: f64,
    cols: usize,
    rows: usize,
    active: &[bool],
    values: &[f64],
    min: f64,
    max: f64,
) {
    let mut mesh = Mesh::default();
    let range = (max - min).max(1.0e-9);
    for row in 0..rows {
        for col in 0..cols {
            let index = row * cols + col;
            if !active[index] {
                continue;
            }
            let x0 = origin_mm.x + col as f64 * cell_mm;
            let y0 = origin_mm.y + row as f64 * cell_mm;
            let rect = EguiRect::from_two_pos(
                canvas.to_screen(Point::new(x0, y0)),
                canvas.to_screen(Point::new(x0 + cell_mm, y0 + cell_mm)),
            );
            if !rect.intersects(canvas.rect) {
                continue;
            }
            let normalized = ((values[index] - min) / range) as f32;
            mesh.add_colored_rect(rect, theme::thermal_color(normalized, 150));
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn draw_thermal_legend(
    painter: &Painter,
    rect: EguiRect,
    canvas: &CanvasTransform,
    result: &circuitscope_analysis::ThermalResult,
) {
    if let Some(hotspot) = result.hotspot_mm {
        let screen = canvas.to_screen(hotspot);
        painter.circle_stroke(
            screen,
            5.5,
            Stroke::new(2.0, Color32::from_black_alpha(200)),
        );
        painter.circle_stroke(screen, 4.0, Stroke::new(1.4, theme::TEXT));
        painter.line_segment(
            [screen - vec2(0.0, 7.0), screen + vec2(0.0, -2.0)],
            Stroke::new(1.0, theme::TEXT),
        );
    }

    let bar_width = 12.0;
    let bar_height = 96.0;
    let card = EguiRect::from_min_size(
        pos2(rect.right() - 132.0, rect.bottom() - 154.0),
        vec2(116.0, 138.0),
    );
    painter.rect_filled(
        card,
        CornerRadius::same(8),
        Color32::from_rgba_unmultiplied(7, 12, 18, 224),
    );
    painter.rect_stroke(
        card,
        CornerRadius::same(8),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(95, 124, 146, 120)),
        StrokeKind::Inside,
    );
    painter.text(
        card.left_top() + vec2(10.0, 9.0),
        Align2::LEFT_TOP,
        "BOARD TEMP",
        FontId::new(9.0, theme::semibold(9.0).family),
        theme::TEXT_MUTED,
    );
    let bar_origin = card.left_top() + vec2(14.0, 30.0);
    let steps = 32;
    for step in 0..steps {
        let t = step as f32 / (steps - 1) as f32;
        let top = bar_origin.y + bar_height * (1.0 - t) - bar_height / steps as f32;
        painter.rect_filled(
            EguiRect::from_min_size(
                pos2(bar_origin.x, top),
                vec2(bar_width, bar_height / steps as f32 + 0.5),
            ),
            0.0,
            theme::thermal_color(t, 255),
        );
    }
    painter.text(
        bar_origin + vec2(bar_width + 9.0, -2.0),
        Align2::LEFT_TOP,
        format!("{:.1} °C", result.max_c),
        FontId::new(10.5, theme::family_mono()),
        theme::TEXT,
    );
    painter.text(
        bar_origin + vec2(bar_width + 9.0, bar_height + 1.0),
        Align2::LEFT_BOTTOM,
        format!("{:.1} °C", result.min_c),
        FontId::new(10.5, theme::family_mono()),
        theme::TEXT_DIM,
    );
    painter.text(
        card.left_bottom() + vec2(10.0, -9.0),
        Align2::LEFT_BOTTOM,
        "board plane · not junction",
        FontId::new(9.0, egui::FontFamily::Proportional),
        theme::TEXT_MUTED,
    );
}

fn draw_current_legend(
    painter: &Painter,
    rect: EguiRect,
    canvas: &CanvasTransform,
    result: &circuitscope_analysis::CurrentResult,
    layer_index: usize,
) {
    let Some(layer) = result.layers.get(layer_index) else {
        return;
    };
    let max = result
        .layer_max_density_a_mm2
        .get(layer_index)
        .copied()
        .unwrap_or(0.0);
    if max > 0.0
        && let Some(Some(hotspot)) = result.layer_max_density_point_mm.get(layer_index)
    {
        let screen = canvas.to_screen(*hotspot);
        painter.circle_stroke(
            screen,
            5.5,
            Stroke::new(2.0, Color32::from_black_alpha(200)),
        );
        painter.circle_stroke(screen, 4.0, Stroke::new(1.4, theme::TEXT));
        painter.line_segment(
            [screen - vec2(0.0, 7.0), screen + vec2(0.0, -2.0)],
            Stroke::new(1.0, theme::TEXT),
        );
    }

    let bar_width = 12.0;
    let bar_height = 84.0;
    let card = EguiRect::from_min_size(
        pos2(rect.right() - 132.0, rect.bottom() - 154.0),
        vec2(116.0, 138.0),
    );
    painter.rect_filled(
        card,
        CornerRadius::same(8),
        Color32::from_rgba_unmultiplied(7, 12, 18, 224),
    );
    painter.rect_stroke(
        card,
        CornerRadius::same(8),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(95, 124, 146, 120)),
        StrokeKind::Inside,
    );
    painter.text(
        card.left_top() + vec2(10.0, 9.0),
        Align2::LEFT_TOP,
        "CURRENT DENSITY",
        FontId::new(9.0, theme::semibold(9.0).family),
        theme::TEXT_MUTED,
    );
    let bar_origin = card.left_top() + vec2(14.0, 30.0);
    let steps = 32;
    for step in 0..steps {
        let t = step as f32 / (steps - 1) as f32;
        let top = bar_origin.y + bar_height * (1.0 - t) - bar_height / steps as f32;
        painter.rect_filled(
            EguiRect::from_min_size(
                pos2(bar_origin.x, top),
                vec2(bar_width, bar_height / steps as f32 + 0.5),
            ),
            0.0,
            theme::thermal_color(t, 255),
        );
    }
    painter.text(
        bar_origin + vec2(bar_width + 9.0, -2.0),
        Align2::LEFT_TOP,
        format!("{max:.2} A/mm²"),
        FontId::new(10.5, theme::family_mono()),
        theme::TEXT,
    );
    painter.text(
        bar_origin + vec2(bar_width + 9.0, bar_height + 1.0),
        Align2::LEFT_BOTTOM,
        "0.00 A/mm²",
        FontId::new(10.5, theme::family_mono()),
        theme::TEXT_DIM,
    );
    painter.text(
        card.left_bottom() + vec2(10.0, -9.0),
        Align2::LEFT_BOTTOM,
        format!("{layer} · DC layer"),
        FontId::new(9.0, egui::FontFamily::Proportional),
        theme::TEXT_MUTED,
    );
}

fn draw_grid(painter: &Painter, canvas: &CanvasTransform) {
    let raw_step = 34.0 / canvas.zoom as f64;
    let step = nice_step(raw_step);
    if !step.is_finite() || step <= 0.0 {
        return;
    }
    let top_left = canvas.to_world(canvas.rect.left_top());
    let bottom_right = canvas.to_world(canvas.rect.right_bottom());
    let min_x = top_left.x.min(bottom_right.x);
    let max_x = top_left.x.max(bottom_right.x);
    let min_y = top_left.y.min(bottom_right.y);
    let max_y = top_left.y.max(bottom_right.y);
    let start_x = (min_x / step).floor() as i64;
    let end_x = (max_x / step).ceil() as i64;
    let start_y = (min_y / step).floor() as i64;
    let end_y = (max_y / step).ceil() as i64;
    if (end_x - start_x) > 400 || (end_y - start_y) > 400 {
        return;
    }
    let minor = Color32::from_rgb(18, 31, 44);
    let major = Color32::from_rgb(29, 48, 65);
    for ix in start_x..=end_x {
        for iy in start_y..=end_y {
            let point = Point::new(ix as f64 * step, iy as f64 * step);
            let screen = canvas.to_screen(point);
            if !canvas.rect.contains(screen) {
                continue;
            }
            let is_major = ix.rem_euclid(5) == 0 && iy.rem_euclid(5) == 0;
            painter.circle_filled(
                screen,
                if is_major { 1.15 } else { 0.72 },
                if is_major { major } else { minor },
            );
        }
    }
}

fn nice_step(raw: f64) -> f64 {
    if raw <= 0.0 || !raw.is_finite() {
        return 1.0;
    }
    let power = 10.0_f64.powf(raw.log10().floor());
    let normalized = raw / power;
    let multiplier = if normalized <= 1.0 {
        1.0
    } else if normalized <= 2.0 {
        2.0
    } else if normalized <= 5.0 {
        5.0
    } else {
        10.0
    };
    multiplier * power
}

fn paint_triangles(
    painter: &Painter,
    triangles: &[[Point; 3]],
    canvas: &CanvasTransform,
    color: Color32,
    offset: Vec2,
) {
    if triangles.is_empty() {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.reserve_triangles(triangles.len());
    mesh.reserve_vertices(triangles.len() * 3);
    for triangle in triangles {
        let base = mesh.vertices.len() as u32;
        for point in triangle {
            let screen = canvas.to_screen(*point) + offset;
            mesh.colored_vertex(screen, color);
        }
        mesh.add_triangle(base, base + 1, base + 2);
    }
    painter.add(Shape::mesh(mesh));
}

fn draw_copper(
    painter: &Painter,
    board: &Board,
    layers: &[LayerView],
    render_data: &crate::polygon::BoardRenderData,
    canvas: &CanvasTransform,
    highlight: Option<&str>,
) {
    let visible = |name: &str| {
        layers
            .iter()
            .find(|layer| layer.name == name)
            .is_some_and(|layer| layer.visible_2d)
    };
    let ordered_layers: Vec<&String> = match canvas.side {
        BoardSide::Top => board.copper_layers.iter().rev().collect(),
        BoardSide::Bottom => board.copper_layers.iter().collect(),
    };

    for layer_name in ordered_layers {
        if !visible(layer_name) {
            continue;
        }
        let layer_index = board
            .copper_layers
            .iter()
            .position(|name| name == layer_name);
        let base = theme::layer_color(layer_name, layer_index, board.copper_layers.len());
        let substrate = if canvas.side == BoardSide::Top {
            theme::BOARD_TOP
        } else {
            theme::BOARD_BOTTOM
        };
        let pour_color = theme::mix(base, substrate, 0.68);

        for zone in &render_data.zone_fills {
            if zone.layer.as_str() != layer_name.as_str() {
                continue;
            }
            let color = if highlight.is_some() && zone.net.as_deref() == highlight {
                Color32::from_rgba_unmultiplied(86, 228, 202, 92)
            } else {
                theme::net_color(pour_color, zone.net.as_deref(), highlight)
            };
            if color.a() > 0 {
                paint_triangles(painter, &zone.triangles, canvas, color, Vec2::ZERO);
            }
        }

        for track in &board.tracks {
            if track.layer.as_str() != layer_name.as_str() {
                continue;
            }
            let color = theme::net_color(base, track.net.as_deref(), highlight);
            calligraphy_track(painter, track, canvas, color, highlight);
        }
    }

    for footprint in &board.footprints {
        for pad in &footprint.pads {
            let Some(layer_name) = choose_pad_layer(board, pad, &visible) else {
                continue;
            };
            let layer_index = board
                .copper_layers
                .iter()
                .position(|name| name == &layer_name);
            let base = theme::layer_color(&layer_name, layer_index, board.copper_layers.len());
            let color = theme::net_color(base, pad.net.as_deref(), highlight);
            paint_pad(painter, pad, canvas, color);
        }
    }

    for via in &board.vias {
        let Some(layer_name) = choose_via_layer(board, via, &visible) else {
            continue;
        };
        let layer_index = board
            .copper_layers
            .iter()
            .position(|name| name == &layer_name);
        let base = theme::layer_color(&layer_name, layer_index, board.copper_layers.len());
        let color = theme::net_color(base, via.net.as_deref(), highlight);
        let center = canvas.to_screen(via.position);
        let radius = ((via.diameter_mm * 0.5) as f32 * canvas.zoom).max(2.0);
        painter.circle_filled(center, radius, color);
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(0.8, Color32::from_black_alpha(80)),
        );
        let hole = ((via.drill_mm * 0.5) as f32 * canvas.zoom).max(0.8);
        painter.circle_filled(center, hole, Color32::from_rgb(4, 7, 10));
    }
}

fn calligraphy_track(
    painter: &Painter,
    track: &Track,
    canvas: &CanvasTransform,
    color: Color32,
    highlight: Option<&str>,
) {
    let width = ((track.width_mm as f32) * canvas.zoom).max(1.1);
    let points: Vec<Pos2> = track
        .points
        .iter()
        .map(|point| canvas.to_screen(*point))
        .collect();
    if points.len() < 2 {
        return;
    }
    if highlight.is_some() && color == theme::ACCENT_BRIGHT {
        painter.add(Shape::line(
            points.clone(),
            Stroke::new(
                width + 6.0,
                Color32::from_rgba_unmultiplied(86, 228, 202, 42),
            ),
        ));
        let radius = (width + 6.0) * 0.5;
        for point in &points {
            painter.circle_filled(
                *point,
                radius,
                Color32::from_rgba_unmultiplied(86, 228, 202, 42),
            );
        }
    }
    painter.add(Shape::line(points.clone(), Stroke::new(width, color)));
    // Egui's polyline miter only helps inside one track; routes are commonly
    // split across several track records. Round caps at every vertex close
    // those inter-track corner gaps in the 2D view too.
    for point in &points {
        painter.circle_filled(*point, width * 0.5, color);
    }
}

fn paint_pad(painter: &Painter, pad: &Pad, canvas: &CanvasTransform, color: Color32) {
    let outline: Vec<Pos2> = pad_outline(pad)
        .into_iter()
        .map(|point| canvas.to_screen(point))
        .collect();
    if outline.len() < 3 {
        return;
    }
    painter.add(Shape::convex_polygon(
        outline,
        color,
        Stroke::new(0.7, Color32::from_black_alpha(80)),
    ));
    if let Some(drill) = &pad.drill {
        let center = canvas.to_screen(pad.position);
        let radius = ((drill.x_mm.min(drill.y_mm) * 0.5) as f32 * canvas.zoom).max(0.8);
        painter.circle_filled(center, radius, Color32::from_rgb(4, 7, 10));
    }
}

fn draw_board_graphics(
    painter: &Painter,
    board: &Board,
    layers: &[LayerView],
    canvas: &CanvasTransform,
) {
    for layer in layers.iter().rev() {
        if layer.is_copper || !layer.visible_2d || layer.name == "Edge.Cuts" {
            continue;
        }
        let color = layer.color;
        for graphic in board
            .graphics
            .iter()
            .filter(|graphic| graphic.layer == layer.name)
        {
            draw_graphic(painter, graphic, canvas, color);
        }
        for footprint in &board.footprints {
            for graphic in footprint
                .graphics
                .iter()
                .filter(|graphic| graphic.layer == layer.name)
            {
                draw_graphic(painter, graphic, canvas, color);
            }
        }
    }
}

fn draw_graphic(
    painter: &Painter,
    graphic: &circuitscope_core::Graphic,
    canvas: &CanvasTransform,
    color: Color32,
) {
    if graphic.points.len() < 2 {
        return;
    }
    if graphic.filled && graphic.points.len() >= 3 {
        for triangle in triangulate_simple(&graphic.points) {
            paint_triangle(painter, &triangle, canvas, color);
        }
        return;
    }
    let mut points: Vec<Pos2> = graphic
        .points
        .iter()
        .map(|point| canvas.to_screen(*point))
        .collect();
    if graphic.closed
        && let Some(first) = points.first().copied()
    {
        points.push(first);
    }
    let width = ((graphic.width_mm as f32) * canvas.zoom).clamp(0.55, 9.0);
    painter.add(Shape::line(points, Stroke::new(width, color)));
}

fn paint_triangle(
    painter: &Painter,
    triangle: &[Point; 3],
    canvas: &CanvasTransform,
    color: Color32,
) {
    let points = [
        canvas.to_screen(triangle[0]),
        canvas.to_screen(triangle[1]),
        canvas.to_screen(triangle[2]),
    ];
    let mut mesh = egui::Mesh::default();
    for point in points {
        mesh.colored_vertex(point, color);
    }
    mesh.add_triangle(0, 1, 2);
    painter.add(Shape::mesh(mesh));
}

fn draw_edges(painter: &Painter, board: &Board, layers: &[LayerView], canvas: &CanvasTransform) {
    let edge_visible = layers
        .iter()
        .find(|layer| layer.name == "Edge.Cuts")
        .is_none_or(|layer| layer.visible_2d);
    if !edge_visible {
        return;
    }
    let stroke = Stroke::new(1.25, theme::layer_color("Edge.Cuts", None, 0));
    for boundary in &board.outline.loops {
        let mut points: Vec<Pos2> = boundary
            .iter()
            .map(|point| canvas.to_screen(*point))
            .collect();
        if let Some(first) = points.first().copied() {
            points.push(first);
        }
        if points.len() >= 2 {
            painter.add(Shape::line(points, stroke));
        }
    }
    let open_stroke = Stroke::new(1.1, theme::WARNING.gamma_multiply(0.8));
    for chain in &board.outline.open_chains {
        let points: Vec<Pos2> = chain.iter().map(|point| canvas.to_screen(*point)).collect();
        if points.len() >= 2 {
            painter.add(Shape::line(points, open_stroke));
        }
    }
}

fn draw_component_labels(
    painter: &Painter,
    board: &Board,
    layers: &[LayerView],
    canvas: &CanvasTransform,
    selected: &Option<ItemRef>,
    hover: &Option<ItemRef>,
) {
    if canvas.zoom < 1.6 {
        return;
    }
    struct Candidate {
        reference: String,
        anchor: Pos2,
        size: Vec2,
        area: f64,
        selected: bool,
        hovered: bool,
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    for (index, footprint) in board.footprints.iter().enumerate() {
        if footprint.pads.is_empty()
            || footprint.reference.trim().is_empty()
            || footprint
                .attributes
                .iter()
                .any(|attribute| attribute == "board_only")
        {
            continue;
        }
        if !footprint_visible_2d(board, footprint, layers) {
            continue;
        }
        let bounds = footprint
            .bounds
            .unwrap_or_else(|| Rect::from_points(footprint.position, footprint.position));
        let top_center = Point::new(bounds.center().x, bounds.min.y);
        let screen = canvas.to_screen(top_center);
        if !canvas.rect.expand(40.0).contains(screen) {
            continue;
        }
        let item = ItemRef::Footprint(index);
        let is_selected = selected.as_ref() == Some(&item);
        let is_hovered = hover.as_ref() == Some(&item);
        let galley = painter.layout_no_wrap(
            footprint.reference.clone(),
            FontId::new(10.5, theme::semibold(10.5).family),
            theme::TEXT,
        );
        candidates.push(Candidate {
            reference: footprint.reference.clone(),
            anchor: screen - vec2(0.0, 3.0),
            size: galley.size(),
            area: bounds.width() * bounds.height(),
            selected: is_selected,
            hovered: is_hovered,
        });
    }
    candidates.sort_by(|a, b| {
        b.selected
            .cmp(&a.selected)
            .then_with(|| b.hovered.cmp(&a.hovered))
            .then_with(|| b.area.total_cmp(&a.area))
    });
    let mut occupied: Vec<EguiRect> = Vec::new();
    for candidate in candidates {
        let center = pos2(
            candidate.anchor.x,
            candidate.anchor.y - candidate.size.y * 0.5,
        );
        let label_rect = EguiRect::from_center_size(center, candidate.size).expand2(vec2(3.0, 2.0));
        if !candidate.selected
            && !candidate.hovered
            && occupied
                .iter()
                .any(|existing| existing.intersects(label_rect))
        {
            continue;
        }
        occupied.push(label_rect);
        let color = if candidate.selected {
            theme::ACCENT_BRIGHT
        } else if candidate.hovered {
            theme::ACCENT
        } else {
            Color32::from_rgba_unmultiplied(239, 245, 252, 215)
        };
        let font = FontId::new(10.5, theme::semibold(10.5).family);
        painter.text(
            candidate.anchor + vec2(0.0, 1.2),
            Align2::CENTER_BOTTOM,
            &candidate.reference,
            font.clone(),
            Color32::from_black_alpha(190),
        );
        painter.text(
            candidate.anchor,
            Align2::CENTER_BOTTOM,
            &candidate.reference,
            font,
            color,
        );
    }
}

fn draw_item_highlight(
    painter: &Painter,
    board: &Board,
    layers: &[LayerView],
    canvas: &CanvasTransform,
    item: &ItemRef,
    color: Color32,
    width: f32,
) {
    let stroke = Stroke::new(width, color);
    match item {
        ItemRef::Footprint(index) => {
            if let Some(bounds) = board.footprints.get(*index).and_then(|fp| fp.bounds) {
                painter.rect_stroke(
                    canvas.screen_rect(bounds).expand(3.0),
                    CornerRadius::same(3),
                    stroke,
                    StrokeKind::Outside,
                );
            }
        }
        ItemRef::Pad(footprint, pad) => {
            if let Some(pad) = board
                .footprints
                .get(*footprint)
                .and_then(|footprint| footprint.pads.get(*pad))
            {
                let points: Vec<Pos2> = pad_outline(pad)
                    .into_iter()
                    .map(|point| canvas.to_screen(point))
                    .collect();
                if points.len() >= 3 {
                    painter.add(Shape::closed_line(points, stroke));
                }
            }
        }
        ItemRef::Track(index) => {
            if let Some(track) = board.tracks.get(*index) {
                let points: Vec<Pos2> = track
                    .points
                    .iter()
                    .map(|point| canvas.to_screen(*point))
                    .collect();
                if points.len() >= 2 {
                    painter.add(Shape::line(points.clone(), stroke));
                    for point in &points {
                        painter.circle_filled(*point, width * 0.5, color);
                    }
                }
            }
        }
        ItemRef::Via(index) => {
            if let Some(via) = board.vias.get(*index) {
                let center = canvas.to_screen(via.position);
                let radius = ((via.diameter_mm * 0.5) as f32 * canvas.zoom).max(5.0) + 3.0;
                painter.circle_stroke(center, radius, stroke);
            }
        }
        ItemRef::Zone(index) => {
            if let Some(zone) = board.zones.get(*index) {
                for polygon in &zone.outline {
                    let mut points: Vec<Pos2> = polygon
                        .iter()
                        .map(|point| canvas.to_screen(*point))
                        .collect();
                    if let Some(first) = points.first().copied() {
                        points.push(first);
                    }
                    if points.len() >= 2 {
                        painter.add(Shape::line(points, stroke));
                    }
                }
                for fill in &zone.filled {
                    let mut points: Vec<Pos2> = fill
                        .points
                        .iter()
                        .map(|point| canvas.to_screen(*point))
                        .collect();
                    if let Some(first) = points.first().copied() {
                        points.push(first);
                    }
                    if points.len() >= 2 {
                        painter.add(Shape::line(points, Stroke::new(width * 0.6, color)));
                    }
                }
            }
        }
        ItemRef::Board => {
            for boundary in &board.outline.loops {
                let mut points: Vec<Pos2> = boundary
                    .iter()
                    .map(|point| canvas.to_screen(*point))
                    .collect();
                if let Some(first) = points.first().copied() {
                    points.push(first);
                }
                if points.len() >= 2 {
                    painter.add(Shape::line(points, stroke));
                }
            }
        }
        ItemRef::Net(_) | ItemRef::Layer(_) => {}
    }
    let _ = layers;
}

fn draw_measurement(
    painter: &Painter,
    canvas: &CanvasTransform,
    measure_mode: bool,
    measurement: &crate::document::Measurement,
    cursor_world: Option<Point>,
) {
    if !measure_mode {
        return;
    }
    let start = measurement.start;
    let end = measurement.end.or(cursor_world);
    if let (Some(start), Some(end)) = (start, end) {
        let a = canvas.to_screen(start);
        let b = canvas.to_screen(end);
        let color = theme::ACCENT;
        painter.line_segment([a, b], Stroke::new(1.5, color));
        for point in [a, b] {
            painter.circle_filled(point, 3.0, theme::PANEL);
            painter.circle_stroke(point, 4.0, Stroke::new(1.5, color));
        }
        let length = start.distance(end);
        let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
        let text = format_measurement(length);
        let size = painter
            .layout_no_wrap(
                text.clone(),
                FontId::new(11.0, theme::mono(11.0).family),
                theme::TEXT,
            )
            .size();
        let rect = EguiRect::from_center_size(mid - vec2(0.0, 4.0), size + vec2(14.0, 6.0));
        painter.rect_filled(
            rect,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(6, 11, 17, 225),
        );
        painter.text(
            mid - vec2(0.0, 4.0),
            Align2::CENTER_CENTER,
            text,
            FontId::new(11.0, theme::mono(11.0).family),
            theme::ACCENT_BRIGHT,
        );
    } else if let Some(start) = start {
        let a = canvas.to_screen(start);
        painter.circle_filled(a, 3.0, theme::ACCENT);
    }
}

fn draw_scale_bar(painter: &Painter, canvas: &CanvasTransform) {
    let target_pixels = 80.0_f32;
    let raw = target_pixels / canvas.zoom;
    let length = nice_step(raw as f64);
    let pixels = (length * canvas.zoom as f64) as f32;
    let origin = pos2(canvas.rect.left() + 20.0, canvas.rect.bottom() - 22.0);
    let end = origin + vec2(pixels, 0.0);
    let color = Color32::from_rgb(132, 152, 174);
    let stroke = Stroke::new(1.3, color);
    painter.line_segment([origin, end], stroke);
    painter.line_segment([origin - vec2(0.0, 4.0), origin + vec2(0.0, 4.0)], stroke);
    painter.line_segment([end - vec2(0.0, 4.0), end + vec2(0.0, 4.0)], stroke);
    let label = format_scale(length);
    painter.text(
        origin - vec2(0.0, 9.0),
        Align2::LEFT_BOTTOM,
        label,
        FontId::new(10.0, theme::mono(10.0).family),
        color,
    );
}

fn paint_chip(painter: &Painter, position: Pos2, text: &str, color: Color32) {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::new(10.5, theme::semibold(10.5).family),
        color,
    );
    let rect = EguiRect::from_min_size(position, galley.size() + vec2(16.0, 8.0));
    painter.rect_filled(
        rect,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(11, 18, 26, 210),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, color.gamma_multiply(0.35)),
        StrokeKind::Inside,
    );
    painter.galley(position + vec2(8.0, 4.0), galley, color);
}

fn format_measurement(length_mm: f64) -> String {
    if length_mm >= 100.0 {
        format!("{length_mm:.1} mm")
    } else if length_mm >= 10.0 {
        format!("{length_mm:.2} mm")
    } else {
        format!("{length_mm:.3} mm")
    }
}

fn format_scale(value: f64) -> String {
    if value >= 1.0 {
        format!("{value:.0} mm")
    } else if value >= 0.1 {
        format!("{value:.1} mm")
    } else {
        format!("{value:.2} mm")
    }
}

fn choose_pad_layer(board: &Board, pad: &Pad, visible: &impl Fn(&str) -> bool) -> Option<String> {
    board
        .copper_layers
        .iter()
        .find(|layer| pad.layers.iter().any(|name| name == *layer) && visible(layer))
        .cloned()
}

fn choose_via_layer(board: &Board, via: &Via, visible: &impl Fn(&str) -> bool) -> Option<String> {
    board
        .copper_layers
        .iter()
        .find(|layer| via_uses_layer(board, via, layer) && visible(layer))
        .cloned()
}

fn footprint_visible_2d(board: &Board, footprint: &Footprint, layers: &[LayerView]) -> bool {
    let visible = |name: &str| {
        layers
            .iter()
            .find(|layer| layer.name == name)
            .is_some_and(|layer| layer.visible_2d)
    };
    if visible(&footprint.layer)
        || footprint
            .graphics
            .iter()
            .any(|graphic| visible(&graphic.layer))
    {
        return true;
    }
    footprint.pads.iter().any(|pad| {
        board
            .copper_layers
            .iter()
            .any(|layer| pad.layers.contains(layer) && visible(layer))
    })
}

fn pick_item(board: &Board, layers: &[LayerView], point: Point, slop: f64) -> Option<ItemRef> {
    let visible = |name: &str| {
        layers
            .iter()
            .find(|layer| layer.name == name)
            .is_some_and(|layer| layer.visible_2d)
    };

    for (footprint_index, footprint) in board.footprints.iter().enumerate() {
        for (pad_index, pad) in footprint.pads.iter().enumerate() {
            if !pad.layers.iter().any(|layer| {
                board.copper_layers.iter().any(|copper| copper == layer) && visible(layer)
            }) {
                continue;
            }
            let outline = pad_outline(pad);
            if point_in_polygon(point, &outline) || point_near_polyline(point, &outline, slop, true)
            {
                return Some(ItemRef::Pad(footprint_index, pad_index));
            }
        }
    }

    let mut nearest_via: Option<(usize, f64)> = None;
    for (index, via) in board.vias.iter().enumerate() {
        if choose_via_layer(board, via, &visible).is_none() {
            continue;
        }
        let distance = point.distance(via.position) - via.diameter_mm * 0.5;
        if distance <= slop && nearest_via.is_none_or(|(_, best)| distance < best) {
            nearest_via = Some((index, distance));
        }
    }
    if let Some((index, _)) = nearest_via {
        return Some(ItemRef::Via(index));
    }

    let mut smallest_footprint: Option<(usize, f64)> = None;
    for (index, footprint) in board.footprints.iter().enumerate() {
        if !footprint_visible_2d(board, footprint, layers) {
            continue;
        }
        let Some(bounds) = footprint.bounds else {
            continue;
        };
        if bounds.expanded(slop).contains(point) {
            let area = bounds.width() * bounds.height();
            if smallest_footprint.is_none_or(|(_, best)| area < best) {
                smallest_footprint = Some((index, area));
            }
        }
    }
    if let Some((index, _)) = smallest_footprint {
        return Some(ItemRef::Footprint(index));
    }

    let mut nearest_track: Option<(usize, f64)> = None;
    for (index, track) in board.tracks.iter().enumerate() {
        if !visible(&track.layer) {
            continue;
        }
        let distance = track
            .points
            .windows(2)
            .map(|pair| distance_to_segment(point, pair[0], pair[1]))
            .fold(f64::INFINITY, f64::min)
            - track.width_mm * 0.5;
        if distance <= slop && nearest_track.is_none_or(|(_, best)| distance < best) {
            nearest_track = Some((index, distance));
        }
    }
    if let Some((index, _)) = nearest_track {
        return Some(ItemRef::Track(index));
    }

    None
}

fn point_near_polyline(point: Point, points: &[Point], slop: f64, closed: bool) -> bool {
    if points.len() < 2 {
        return false;
    }
    for index in 0..points.len() - 1 {
        if distance_to_segment(point, points[index], points[index + 1]) <= slop {
            return true;
        }
    }
    closed && distance_to_segment(point, points[points.len() - 1], points[0]) <= slop
}

/// Public helper used by tests and the inspector to estimate board extents.
pub fn board_outline_bounds(board: &Board) -> Option<Rect> {
    board.bounds()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::document::Document;

    fn fixture_document() -> Document {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        Document::new(circuitscope_kicad::import_project(path).unwrap())
    }

    #[test]
    fn picks_pads_tracks_and_vias_in_board_coordinates() {
        let document = fixture_document();
        let board = document.board();

        assert_eq!(
            pick_item(board, &document.layers, Point::new(10.0, 11.0), 0.2),
            Some(ItemRef::Pad(0, 0))
        );
        assert_eq!(
            pick_item(board, &document.layers, Point::new(10.0, 8.0), 0.08),
            Some(ItemRef::Track(0))
        );
        assert_eq!(
            pick_item(board, &document.layers, Point::new(20.0, 5.0), 0.08),
            Some(ItemRef::Via(0))
        );
        assert_eq!(
            pick_item(board, &document.layers, Point::new(36.0, 26.0), 0.08),
            None
        );
    }

    #[test]
    fn mirrored_bottom_view_maps_screen_points_back_to_board_space() {
        let rect = EguiRect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let canvas = CanvasTransform {
            rect,
            center: Point::new(20.0, 15.0),
            zoom: 10.0,
            side: BoardSide::Bottom,
        };
        let point = Point::new(12.0, 7.0);
        let screen = canvas.to_screen(point);
        let round_trip = canvas.to_world(screen);
        assert!((round_trip.x - point.x).abs() < 1.0e-4);
        assert!((round_trip.y - point.y).abs() < 1.0e-4);
    }
}
