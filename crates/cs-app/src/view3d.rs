use std::f32::consts::PI;

use circuitscope_core::board::via_uses_layer;
use circuitscope_core::geometry::{Point, distance};
use circuitscope_core::{Board, ItemRef};
use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, PointerButton, Pos2,
    Rect as EguiRect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use eframe::egui_wgpu;
use glam::camera::rh::{proj::directx, view};
use glam::{Mat3, Mat4, Quat, Vec3};

use crate::document::{Document, LayerView};
use crate::renderer3d::{RenderCamera, ViewportCallback};
use crate::scene::{
    SceneBounds, SceneFrame, SceneMode, estimate_package_height_mm, footprint_world_bounds,
};
use crate::shapes::{pad_contains, pad_outline};
use crate::theme;

pub const FOV_Y: f32 = 0.558_505_4; // 32 degrees

#[derive(Clone, Copy, Debug)]
struct OrbitCamera {
    target: Vec3,
    orientation: Quat,
    distance: f32,
}

fn orientation_from_yaw_pitch(yaw: f32, pitch: f32) -> Quat {
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    let back = Vec3::new(cos_pitch * sin_yaw, cos_pitch * cos_yaw, sin_pitch).normalize_or_zero();
    let right = Vec3::Z.cross(back).normalize_or_zero();
    let up = back.cross(right).normalize_or_zero();
    Quat::from_mat3(&Mat3::from_cols(right, up, back))
}

impl OrbitCamera {
    fn eye(self) -> Vec3 {
        self.target + self.orientation * Vec3::Z * self.distance
    }

    fn view(self) -> Mat4 {
        view::look_at_mat4(self.eye(), self.target, self.orientation * Vec3::Y)
    }

    fn projection(self, aspect: f32) -> Mat4 {
        let near = (self.distance * 0.002).clamp(0.05, 100.0);
        let far = (self.distance * 40.0 + 2_000.0).max(5_000.0);
        directx::perspective(FOV_Y, aspect.max(0.05), near, far)
    }

    fn view_projection(self, aspect: f32) -> Mat4 {
        self.projection(aspect) * self.view()
    }

    fn project(self, point: Vec3, rect: EguiRect) -> Option<Pos2> {
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.05);
        let clip = self.view_projection(aspect) * point.extend(1.0);
        if clip.w <= 1.0e-5 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if ndc.z < 0.0 || ndc.z > 1.0 {
            return None;
        }
        Some(pos2(
            rect.left() + (ndc.x + 1.0) * 0.5 * rect.width(),
            rect.top() + (1.0 - ndc.y) * 0.5 * rect.height(),
        ))
    }

    fn ray(self, pointer: Pos2, rect: EguiRect) -> (Vec3, Vec3) {
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.05);
        let ndc_x = ((pointer.x - rect.left()) / rect.width().max(1.0)) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((pointer.y - rect.top()) / rect.height().max(1.0)) * 2.0;
        let inverse = self.view_projection(aspect).inverse();
        let near = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
        let far = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
        let direction = (far - near).normalize_or_zero();
        (near, direction)
    }

    fn screen_basis(self) -> (Vec3, Vec3) {
        (self.orientation * Vec3::X, self.orientation * Vec3::Y)
    }

    fn pan(self, delta: Vec2, rect: EguiRect) -> Vec3 {
        let (right, up) = self.screen_basis();
        let world_per_pixel = 2.0 * self.distance * (FOV_Y * 0.5).tan() / rect.height().max(1.0);
        -right * (delta.x * world_per_pixel) + up * (delta.y * world_per_pixel)
    }

    fn rotate_by(&mut self, delta: Vec2) {
        // Trackball rotation around the camera's own axes, not a clamped
        // world-Z yaw/pitch. This stays free at the top/bottom poles and can
        // roll naturally during diagonal drags.
        let rotation =
            Quat::from_rotation_y(delta.x * 0.010) * Quat::from_rotation_x(delta.y * 0.010);
        self.orientation = (self.orientation * rotation).normalize();
    }
}

fn fit_distance(radius: f32, aspect: f32) -> f32 {
    let half_vertical = FOV_Y * 0.5;
    let half_horizontal = (half_vertical.tan() * aspect.max(0.05)).atan();
    let half = half_vertical.min(half_horizontal).max(0.08);
    (radius / half.sin()) * 1.03
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewPreset {
    Iso,
    Top,
    Bottom,
}

pub struct View3D {
    camera: OrbitCamera,
    goal: OrbitCamera,
    fit_pending: bool,
    last_mode: Option<SceneMode>,
    preset: Option<ViewPreset>,
    pub cursor_world: Option<Point>,
}

impl Default for View3D {
    fn default() -> Self {
        let camera = OrbitCamera {
            target: Vec3::ZERO,
            orientation: orientation_from_yaw_pitch(2.4, 0.92),
            distance: 120.0,
        };
        Self {
            camera,
            goal: camera,
            fit_pending: true,
            last_mode: None,
            preset: Some(ViewPreset::Iso),
            cursor_world: None,
        }
    }
}

impl View3D {
    pub fn request_fit(&mut self) {
        self.fit_pending = true;
    }

    pub fn set_preset(&mut self, preset: ViewPreset) {
        match preset {
            ViewPreset::Iso => {
                self.goal.orientation = orientation_from_yaw_pitch(2.4, 0.92);
            }
            ViewPreset::Top => {
                self.goal.orientation = orientation_from_yaw_pitch(PI, 1.48);
            }
            ViewPreset::Bottom => {
                self.goal.orientation = orientation_from_yaw_pitch(PI, -1.48);
            }
        }
        self.preset = Some(preset);
        self.fit_pending = true;
    }

    pub fn preset(&self) -> Option<ViewPreset> {
        self.preset
    }

    fn apply_fit(&mut self, rect: EguiRect, bounds: &SceneBounds) {
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.05);
        self.goal.target = bounds.center;
        self.goal.distance = fit_distance(bounds.radius, aspect);
    }

    fn settle(&mut self, dt: f32) -> bool {
        let factor = 1.0 - (-dt.clamp(0.001, 0.1) * 12.0).exp();
        self.camera.orientation = self
            .camera
            .orientation
            .slerp(self.goal.orientation, factor)
            .normalize();
        self.camera.distance += (self.goal.distance - self.camera.distance) * factor;
        self.camera.target = self.camera.target.lerp(self.goal.target, factor);

        let close = self.camera.orientation.angle_between(self.goal.orientation) < 0.0005
            && (self.goal.distance - self.camera.distance).abs() < 0.005
            && self.goal.target.distance(self.camera.target) < 0.005;
        if close {
            self.camera = self.goal;
            false
        } else {
            true
        }
    }
}

pub fn show(ui: &mut Ui, rect: EguiRect, document: &mut Document, gpu_available: bool) {
    document.ensure_scene();

    if !gpu_available {
        ui.painter_at(rect).rect_filled(rect, 0.0, theme::APP_BG);
        draw_centered_message(
            &ui.painter_at(rect),
            rect,
            "3D renderer unavailable",
            "The wgpu backend could not be initialized. 2D inspection and all imported data remain available.",
        );
        return;
    }

    let Document {
        project,
        layers,
        selected,
        hover,
        highlight_net,
        scene_dirty,
        scene,
        scene_mode,
        render_data,
        view3d,
        analysis,
        frame,
        ..
    } = document;
    let board = &project.board;
    let frame = *frame;
    let visible = |name: &str| {
        layers
            .iter()
            .find(|layer| layer.name == name)
            .is_some_and(|layer| layer.visible_3d)
    };

    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let pointer = response.hover_pos();
    let hovered = response.hovered();
    let aspect = (rect.width() / rect.height().max(1.0)).max(0.05);

    if view3d.last_mode != Some(*scene_mode) {
        view3d.last_mode = Some(*scene_mode);
        view3d.fit_pending = true;
    }
    if view3d.fit_pending {
        let bounds = frame.fit_bounds(board, *scene_mode);
        view3d.apply_fit(rect, &bounds);
        view3d.fit_pending = false;
    }

    // Orbit / pan.
    let (primary_drag, secondary_drag, middle_drag) = (
        response.dragged_by(PointerButton::Primary),
        response.dragged_by(PointerButton::Secondary),
        response.dragged_by(PointerButton::Middle),
    );
    let mut dragging = false;
    if primary_drag || secondary_drag || middle_drag {
        dragging = true;
        let delta = response.drag_delta();
        let shift = ui.input(|input| input.modifiers.shift);
        if shift {
            view3d.goal.target += view3d.camera.pan(delta, rect);
            view3d.preset = None;
        } else {
            view3d.goal.rotate_by(delta);
            view3d.preset = None;
        }
    }

    if hovered {
        let (scroll, zoom_delta) =
            ui.input(|input| (input.smooth_scroll_delta.y, input.zoom_delta()));
        if scroll.abs() > 0.01 {
            view3d.goal.distance =
                (view3d.goal.distance * (-scroll * 0.0017).exp()).clamp(0.5, 8_000.0);
        }
        if (zoom_delta - 1.0).abs() > 0.001 {
            view3d.goal.distance = (view3d.goal.distance / zoom_delta).clamp(0.5, 8_000.0);
        }
    }

    if response.double_clicked() {
        view3d.request_fit();
    }

    let dt = ui.input(|input| input.stable_dt);
    let mut needs_repaint = if dragging {
        // CAD-style direct manipulation: the camera follows the pointer without
        // a smoothing tail. Preset changes still use the eased settle path.
        view3d.camera = view3d.goal;
        false
    } else {
        view3d.settle(dt)
    };
    if view3d.last_mode != Some(*scene_mode) || view3d.fit_pending {
        needs_repaint = true;
    }
    let camera = view3d.camera;

    let surface_is_top = camera.eye().z >= frame.top().min(frame.bottom());
    let surface_z = if surface_is_top {
        frame.top() + 0.06
    } else {
        frame.bottom() - 0.06
    };

    view3d.cursor_world = pointer.and_then(|pointer| {
        let (origin, direction) = camera.ray(pointer, rect);
        let t = ray_plane(origin, direction, surface_z)?;
        if t <= 0.0 {
            return None;
        }
        let hit = origin + direction * t;
        Some(frame.board_point(hit.x, hit.y))
    });

    if hovered && !response.dragged() {
        *hover = pointer
            .and_then(|position| pick(board, layers, &frame, *scene_mode, camera, rect, position));
    } else if !hovered {
        *hover = None;
    }

    if response.clicked()
        && !response.double_clicked()
        && let Some(position) = response.interact_pointer_pos()
    {
        let picked = pick(board, layers, &frame, *scene_mode, camera, rect, position);
        if highlight_net.is_some() {
            *scene_dirty = true;
            needs_repaint = true;
        }
        *highlight_net = None;
        *selected = picked.clone();
        *hover = picked;
    }

    let painter = ui.painter_at(rect);
    let eye = camera.eye();
    let render_camera = RenderCamera {
        view_proj: camera.view_projection(aspect).to_cols_array_2d(),
        eye: [eye.x, eye.y, eye.z, 1.0],
    };
    painter.add(egui_wgpu::Callback::new_paint_callback(
        rect,
        ViewportCallback {
            scene: scene.clone(),
            camera: render_camera,
            viewport: rect,
        },
    ));

    if scene.vertices.is_empty() {
        draw_centered_message(
            &painter,
            rect,
            "No board geometry to render",
            "The project has no usable board outline or footprint geometry yet.",
        );
    } else if *scene_mode == SceneMode::Board {
        draw_component_labels(
            &painter, board, &frame, camera, rect, selected, hover, &visible,
        );
        draw_selection_overlays(
            &painter, board, layers, &frame, camera, rect, selected, hover,
        );
    }

    if render_data.board_shape.fallback {
        draw_hud_chip(
            &painter,
            pos2(rect.left() + 14.0, rect.top() + 14.0),
            "OUTLINE FALLBACK",
            theme::WARNING,
        );
    }
    if frame.used_thickness_fallback && !scene.vertices.is_empty() {
        draw_hud_chip(
            &painter,
            pos2(rect.left() + 14.0, rect.top() + 44.0),
            "DISPLAY THICKNESS 1.6 MM",
            theme::WARNING,
        );
    }
    if let Some(net) = highlight_net.as_deref() {
        draw_hud_chip(
            &painter,
            pos2(rect.right() - 18.0, rect.top() + 14.0),
            &format!("NET {net}"),
            theme::ACCENT,
        );
    }
    if *scene_mode == SceneMode::Board
        && let Some(result) = analysis.visible_thermal()
    {
        let y = if highlight_net.is_some() {
            rect.top() + 44.0
        } else {
            rect.top() + 14.0
        };
        draw_hud_chip(
            &painter,
            pos2(rect.right() - 18.0, y),
            &format!("THERMAL {:.1}–{:.1} °C", result.min_c, result.max_c),
            theme::WARNING,
        );
    }

    draw_help(&painter, rect, *scene_mode, board, &frame);
    draw_axis_gizmo(&painter, rect, camera);

    if needs_repaint {
        ui.ctx().request_repaint();
    }
    if hovered {
        ui.ctx().set_cursor_icon(if response.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Grab
        });
    }
}

fn footprint_visible_3d(
    footprint: &circuitscope_core::Footprint,
    visible: &impl Fn(&str) -> bool,
) -> bool {
    if footprint.is_back {
        visible("B.Cu") || visible("B.SilkS") || visible("B.Silkscreen")
    } else {
        visible("F.Cu") || visible("F.SilkS") || visible("F.Silkscreen")
    }
}

fn project_bounds(camera: OrbitCamera, rect: EguiRect, min: Vec3, max: Vec3) -> Option<EguiRect> {
    let mut result: Option<EguiRect> = None;
    for index in 0..8 {
        let corner = Vec3::new(
            if index & 1 == 0 { min.x } else { max.x },
            if index & 2 == 0 { min.y } else { max.y },
            if index & 4 == 0 { min.z } else { max.z },
        );
        let screen = camera.project(corner, rect)?;
        result = Some(match result {
            Some(existing) => existing.union(EguiRect::from_pos(screen)),
            None => EguiRect::from_pos(screen),
        });
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn draw_component_labels(
    painter: &Painter,
    board: &Board,
    frame: &SceneFrame,
    camera: OrbitCamera,
    rect: EguiRect,
    selected: &Option<ItemRef>,
    hover: &Option<ItemRef>,
    visible: &impl Fn(&str) -> bool,
) {
    for (index, footprint) in board.footprints.iter().enumerate() {
        if footprint.pads.is_empty()
            || footprint.reference.trim().is_empty()
            || footprint
                .attributes
                .iter()
                .any(|attribute| attribute == "board_only")
            || !footprint_visible_3d(footprint, visible)
        {
            continue;
        }
        let Some(bounds) = footprint_world_bounds(board, frame, SceneMode::Board, footprint) else {
            continue;
        };
        let item = ItemRef::Footprint(index);
        let is_selected = selected.as_ref() == Some(&item);
        let is_hovered = hover.as_ref() == Some(&item);
        let screen_bounds = project_bounds(camera, rect, bounds.0, bounds.1);
        let large_enough =
            screen_bounds.is_some_and(|bounds| bounds.width() >= 34.0 && bounds.height() >= 12.0);
        if !large_enough && !is_selected && !is_hovered {
            continue;
        }
        let body = footprint.body_bounds.or(footprint.bounds);
        let Some(body) = body else {
            continue;
        };
        let height = estimate_package_height_mm(footprint);
        let center = body.center();
        let z = if footprint.is_back {
            frame.bottom() - height - 0.18
        } else {
            frame.top() + height + 0.18
        };
        let Some(position) = camera.project(frame.world(center, z), rect) else {
            continue;
        };
        if !rect.expand(80.0).contains(position) {
            continue;
        }
        let color = if is_selected {
            theme::ACCENT_BRIGHT
        } else if is_hovered {
            theme::ACCENT
        } else {
            Color32::from_rgba_unmultiplied(235, 242, 250, 220)
        };
        draw_label_chip(painter, position, &footprint.reference, color, is_selected);
    }
}

fn draw_label_chip(painter: &Painter, position: Pos2, text: &str, color: Color32, selected: bool) {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::new(10.5, theme::semibold(10.5).family),
        color,
    );
    let size = galley.size() + vec2(10.0, 4.0);
    let center = position - vec2(0.0, size.y * 0.5 + 4.0);
    let chip = EguiRect::from_center_size(center, size);
    painter.rect_filled(
        chip,
        CornerRadius::same(5),
        Color32::from_rgba_unmultiplied(7, 13, 20, if selected { 220 } else { 170 }),
    );
    if selected {
        painter.rect_stroke(
            chip,
            CornerRadius::same(5),
            Stroke::new(1.0, theme::ACCENT_DEEP),
            StrokeKind::Inside,
        );
    }
    painter.galley(chip.min + vec2(5.0, 2.0), galley, color);
}

#[allow(clippy::too_many_arguments)]
fn draw_selection_overlays(
    painter: &Painter,
    board: &Board,
    layers: &[LayerView],
    frame: &SceneFrame,
    camera: OrbitCamera,
    rect: EguiRect,
    selected: &Option<ItemRef>,
    hover: &Option<ItemRef>,
) {
    if let Some(item) = hover {
        draw_item_3d_highlight(
            painter,
            board,
            layers,
            frame,
            camera,
            rect,
            item,
            theme::SIGNAL,
            1.2,
        );
    }
    if let Some(item) = selected {
        draw_item_3d_highlight(
            painter,
            board,
            layers,
            frame,
            camera,
            rect,
            item,
            theme::ACCENT,
            2.0,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_item_3d_highlight(
    painter: &Painter,
    board: &Board,
    layers: &[LayerView],
    frame: &SceneFrame,
    camera: OrbitCamera,
    rect: EguiRect,
    item: &ItemRef,
    color: Color32,
    width: f32,
) {
    let stroke = Stroke::new(width, color);
    let visible = |name: &str| {
        layers
            .iter()
            .find(|layer| layer.name == name)
            .is_some_and(|layer| layer.visible_3d)
    };
    match item {
        ItemRef::Footprint(index) => {
            let Some(footprint) = board.footprints.get(*index) else {
                return;
            };
            let Some((min, max, _)) =
                footprint_world_bounds(board, frame, SceneMode::Board, footprint)
            else {
                return;
            };
            let corners = [
                Vec3::new(min.x, min.y, min.z),
                Vec3::new(max.x, min.y, min.z),
                Vec3::new(max.x, max.y, min.z),
                Vec3::new(min.x, max.y, min.z),
                Vec3::new(min.x, min.y, max.z),
                Vec3::new(max.x, min.y, max.z),
                Vec3::new(max.x, max.y, max.z),
                Vec3::new(min.x, max.y, max.z),
            ];
            let projected: Option<Vec<Pos2>> = corners
                .iter()
                .map(|point| camera.project(*point, rect))
                .collect();
            let Some(projected) = projected else {
                return;
            };
            for (a, b) in [
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 0),
                (4, 5),
                (5, 6),
                (6, 7),
                (7, 4),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ] {
                painter.line_segment([projected[a], projected[b]], stroke);
            }
        }
        ItemRef::Pad(footprint_index, pad_index) => {
            let Some(pad) = board
                .footprints
                .get(*footprint_index)
                .and_then(|footprint| footprint.pads.get(*pad_index))
            else {
                return;
            };
            let top = board.top_copper();
            let bottom = board.bottom_copper();
            let use_top = top
                .is_some_and(|layer| pad.layers.iter().any(|name| name == layer) && visible(layer));
            let use_bottom = !use_top
                && bottom.is_some_and(|layer| {
                    pad.layers.iter().any(|name| name == layer) && visible(layer)
                });
            if !use_top && !use_bottom {
                return;
            }
            let z = if use_top {
                frame.top() + 0.04
            } else {
                frame.bottom() - 0.04
            };
            let points: Option<Vec<Pos2>> = pad_outline(pad)
                .iter()
                .map(|point| camera.project(frame.world(*point, z), rect))
                .collect();
            if let Some(points) = points
                && points.len() >= 3
            {
                painter.add(Shape::closed_line(points, stroke));
            }
        }
        ItemRef::Track(index) => {
            let Some(track) = board.tracks.get(*index) else {
                return;
            };
            if !visible(&track.layer) {
                return;
            }
            let z = match track.layer.as_str() {
                name if Some(name) == board.top_copper() => frame.top() + 0.04,
                name if Some(name) == board.bottom_copper() => frame.bottom() - 0.04,
                _ => return,
            };
            let points: Option<Vec<Pos2>> = track
                .points
                .iter()
                .map(|point| camera.project(frame.world(*point, z), rect))
                .collect();
            if let Some(points) = points
                && points.len() >= 2
            {
                painter.add(Shape::line(points, stroke));
            }
        }
        ItemRef::Via(index) => {
            let Some(via) = board.vias.get(*index) else {
                return;
            };
            let top = frame.top() + 0.05;
            let bottom = frame.bottom() - 0.05;
            let center = if camera.eye().z >= 0.0 {
                frame.world(via.position, top)
            } else {
                frame.world(via.position, bottom)
            };
            let Some(screen_center) = camera.project(center, rect) else {
                return;
            };
            let radius_axis = Vec3::X * (via.diameter_mm * 0.5) as f32;
            let Some(edge) = camera.project(center + radius_axis, rect) else {
                return;
            };
            let radius = screen_center.distance(edge).max(4.0) + 3.0;
            painter.circle_stroke(screen_center, radius, stroke);
        }
        ItemRef::Zone(_) | ItemRef::Net(_) | ItemRef::Board | ItemRef::Layer(_) => {}
    }
}

fn pick(
    board: &Board,
    layers: &[LayerView],
    frame: &SceneFrame,
    mode: SceneMode,
    camera: OrbitCamera,
    rect: EguiRect,
    pointer: Pos2,
) -> Option<ItemRef> {
    if mode != SceneMode::Board {
        return None;
    }
    let visible = |name: &str| {
        layers
            .iter()
            .find(|layer| layer.name == name)
            .is_some_and(|layer| layer.visible_3d)
    };
    let (origin, direction) = camera.ray(pointer, rect);
    let surface_is_top = camera.eye().z >= 0.0;
    let surface_z = if surface_is_top {
        frame.top() + 0.07
    } else {
        frame.bottom() - 0.07
    };
    let plane_t = ray_plane(origin, direction, surface_z).filter(|t| *t > 0.0);

    let mut nearest_component: Option<(f32, usize)> = None;
    for (index, footprint) in board.footprints.iter().enumerate() {
        if !footprint_visible_3d(footprint, &visible) {
            continue;
        }
        let Some((min, max, _)) = footprint_world_bounds(board, frame, SceneMode::Board, footprint)
        else {
            continue;
        };
        if let Some(t) = ray_aabb(origin, direction, min, max)
            && nearest_component.is_none_or(|(best, _)| t < best)
        {
            nearest_component = Some((t, index));
        }
    }
    if let Some((t, index)) = nearest_component
        && plane_t.is_none_or(|plane| t <= plane)
    {
        return Some(ItemRef::Footprint(index));
    }

    let plane = plane_t?;
    let hit = origin + direction * plane;
    let board_point = frame.board_point(hit.x, hit.y);
    let surface_layer = if surface_is_top {
        board.top_copper()
    } else {
        board.bottom_copper()
    }?;
    if !visible(surface_layer) {
        return None;
    }

    for (via_index, via) in board.vias.iter().enumerate() {
        if via_uses_layer(board, via, surface_layer)
            && distance(board_point, via.position) <= via.diameter_mm * 0.5 + 0.08
        {
            return Some(ItemRef::Via(via_index));
        }
    }
    for (footprint_index, footprint) in board.footprints.iter().enumerate() {
        for (pad_index, pad) in footprint.pads.iter().enumerate() {
            if pad.layers.iter().any(|name| name == surface_layer)
                && pad.bounds.expanded(0.08).contains(board_point)
                && pad_contains(pad, board_point)
            {
                return Some(ItemRef::Pad(footprint_index, pad_index));
            }
        }
    }
    let mut nearest_track: Option<(usize, f64)> = None;
    for (index, track) in board.tracks.iter().enumerate() {
        if track.layer != surface_layer {
            continue;
        }
        let distance = track
            .points
            .windows(2)
            .map(|pair| {
                circuitscope_core::geometry::distance_to_segment(board_point, pair[0], pair[1])
            })
            .fold(f64::INFINITY, f64::min)
            - track.width_mm * 0.5;
        if distance <= 0.08 && nearest_track.is_none_or(|(_, best)| distance < best) {
            nearest_track = Some((index, distance));
        }
    }
    if let Some((index, _)) = nearest_track {
        return Some(ItemRef::Track(index));
    }
    None
}

fn ray_plane(origin: Vec3, direction: Vec3, z: f32) -> Option<f32> {
    if direction.z.abs() < 1.0e-6 {
        return None;
    }
    let t = (z - origin.z) / direction.z;
    if t.is_finite() { Some(t) } else { None }
}

fn ray_aabb(origin: Vec3, direction: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let mut t_min = 0.0_f32;
    let mut t_max = f32::INFINITY;
    for axis in 0..3 {
        let origin_value = origin[axis];
        let direction_value = direction[axis];
        let min_value = min[axis];
        let max_value = max[axis];
        if direction_value.abs() < 1.0e-8 {
            if origin_value < min_value || origin_value > max_value {
                return None;
            }
        } else {
            let a = (min_value - origin_value) / direction_value;
            let b = (max_value - origin_value) / direction_value;
            let near = a.min(b);
            let far = a.max(b);
            t_min = t_min.max(near);
            t_max = t_max.min(far);
            if t_min > t_max {
                return None;
            }
        }
    }
    if t_max < 0.0 {
        return None;
    }
    Some(if t_min > 0.0 { t_min } else { t_max })
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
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
    fn camera_ray_hits_an_axis_aligned_box() {
        let hit = ray_aabb(
            Vec3::new(0.0, 0.0, 10.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(-1.0, -1.0, -1.0),
            Vec3::new(1.0, 1.0, 1.0),
        );
        assert!((hit.unwrap() - 9.0).abs() < 1.0e-4);
        assert!(
            ray_aabb(
                Vec3::new(3.0, 0.0, 10.0),
                Vec3::new(0.0, 0.0, -1.0),
                Vec3::new(-1.0, -1.0, -1.0),
                Vec3::new(1.0, 1.0, 1.0),
            )
            .is_none()
        );
    }

    #[test]
    fn trackball_can_tilt_away_from_the_bottom_pole() {
        let mut camera = OrbitCamera {
            target: Vec3::ZERO,
            orientation: orientation_from_yaw_pitch(PI, -1.48),
            distance: 70.0,
        };
        let before = camera.eye().normalize();
        camera.rotate_by(vec2(100.0, 0.0));
        let after = camera.eye().normalize();
        assert!(before.distance(after) > 0.5);
        assert!(after.z.abs() < 0.99, "bottom view did not tilt: {after:?}");
    }

    #[test]
    fn projected_component_centre_is_pickable() {
        let document = fixture_document();
        let board = document.board();
        let frame = SceneFrame::new(board);
        let rect = EguiRect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0));
        let camera = OrbitCamera {
            target: Vec3::ZERO,
            orientation: orientation_from_yaw_pitch(2.4, 0.92),
            distance: 70.0,
        };
        let footprint = &board.footprints[0];
        let (min, max, _) =
            footprint_world_bounds(board, &frame, SceneMode::Board, footprint).unwrap();
        let centre = (min + max) * 0.5;
        let pointer = camera.project(centre, rect).expect("component visible");
        let picked = pick(
            board,
            &document.layers,
            &frame,
            SceneMode::Board,
            camera,
            rect,
            pointer,
        );
        assert_eq!(picked, Some(ItemRef::Footprint(0)));
    }
}

fn draw_centered_message(painter: &Painter, rect: EguiRect, title: &str, detail: &str) {
    let center = rect.center();
    painter.text(
        center - vec2(0.0, 14.0),
        Align2::CENTER_CENTER,
        title,
        FontId::new(18.0, theme::semibold(18.0).family),
        theme::TEXT,
    );
    painter.text(
        center + vec2(0.0, 14.0),
        Align2::CENTER_CENTER,
        detail,
        FontId::new(12.0, theme::regular(12.0).family),
        theme::TEXT_DIM,
    );
}

fn draw_hud_chip(painter: &Painter, position: Pos2, text: &str, color: Color32) {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::new(10.0, theme::semibold(10.0).family),
        color,
    );
    let size = galley.size() + vec2(14.0, 6.0);
    let rect = EguiRect::from_min_size(
        if text.starts_with("NET ") || text.starts_with("THERMAL ") {
            position - vec2(size.x, 0.0)
        } else {
            position
        },
        size,
    );
    painter.rect_filled(
        rect,
        CornerRadius::same(5),
        Color32::from_rgba_unmultiplied(8, 14, 21, 205),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0, color.gamma_multiply(0.32)),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + vec2(7.0, 3.0), galley, color);
}

fn draw_help(
    painter: &Painter,
    rect: EguiRect,
    mode: SceneMode,
    board: &Board,
    frame: &SceneFrame,
) {
    let help = match mode {
        SceneMode::Board => {
            "Free orbit: drag / middle-drag / right-drag  ·  Shift-drag pan  ·  Scroll zoom  ·  Double-click fit"
        }
        SceneMode::Stack => {
            "Copper layers separated  ·  Free orbit: drag/middle/right-drag  ·  Shift-drag pan  ·  Scroll zoom"
        }
    };
    let _ = (board, frame);
    painter.text(
        pos2(rect.left() + 16.0, rect.bottom() - 14.0),
        Align2::LEFT_BOTTOM,
        help,
        FontId::new(10.5, theme::regular(10.5).family),
        Color32::from_rgba_unmultiplied(180, 196, 214, 190),
    );
}

fn draw_axis_gizmo(painter: &Painter, rect: EguiRect, camera: OrbitCamera) {
    let (right, up) = camera.screen_basis();
    if right.length_squared() < 1.0e-6 || up.length_squared() < 1.0e-6 {
        return;
    }
    let origin = pos2(rect.right() - 52.0, rect.bottom() - 52.0);
    painter.circle_filled(
        origin,
        32.0,
        Color32::from_rgba_unmultiplied(8, 14, 21, 180),
    );
    painter.circle_stroke(
        origin,
        32.0,
        Stroke::new(1.0, Color32::from_rgb(31, 48, 65)),
    );
    let axes = [
        (Vec3::X, "X", Color32::from_rgb(246, 112, 112)),
        (Vec3::Y, "Y", Color32::from_rgb(132, 221, 147)),
        (Vec3::Z, "Z", Color32::from_rgb(111, 166, 255)),
    ];
    for (axis, label, color) in axes {
        let screen_x = axis.dot(right);
        let screen_y = -axis.dot(up);
        let direction = Vec2::new(screen_x, screen_y);
        if direction.length_sq() < 1.0e-6 {
            continue;
        }
        let end = origin + direction * 22.0;
        painter.line_segment([origin, end], Stroke::new(1.8, color));
        painter.circle_filled(end, 2.2, color);
        painter.text(
            end + direction.normalized() * 8.0,
            Align2::CENTER_CENTER,
            label,
            FontId::new(9.0, theme::semibold(9.0).family),
            color,
        );
    }
}
