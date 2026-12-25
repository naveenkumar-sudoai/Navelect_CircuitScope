//! CPU geometry builder for the GPU PCB view.
//!
//! The first release renders the imported board, its top and bottom copper and
//! silkscreen, and documented package envelopes. STEP/VRML tessellation and
//! simulation fields are deliberately separate follow-up work; the renderer is
//! built for those later layers without pretending they already exist.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable};
use circuitscope_analysis::ThermalResult;
use circuitscope_core::board::via_uses_layer;
use circuitscope_core::geometry::{Point, Rect};
use circuitscope_core::{Board, Footprint, Graphic, Pad, PadKind};
use glam::{Vec2, Vec3};

use crate::polygon::{BoardRenderData, triangulate_simple};
use crate::shapes::pad_outline;
use crate::theme;

pub const STACK_SPACING_MM: f32 = 7.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneMode {
    Board,
    Stack,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
    pub material: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct GpuScene {
    pub revision: u64,
    pub vertices: Vec<Vertex>,
}

#[derive(Clone)]
pub struct SceneRequest<'a> {
    pub revision: u64,
    pub board: &'a Board,
    pub render_data: &'a BoardRenderData,
    pub frame: SceneFrame,
    pub mode: SceneMode,
    pub is_visible: &'a dyn Fn(&str) -> bool,
    pub highlight_net: Option<&'a str>,
    pub thermal: Option<&'a ThermalResult>,
}

#[derive(Clone, Debug)]
pub struct SceneBounds {
    pub center: Vec3,
    pub radius: f32,
}

impl Default for SceneBounds {
    fn default() -> Self {
        Self {
            center: Vec3::ZERO,
            radius: 80.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SceneFrame {
    pub center: Point,
    pub width_mm: f32,
    pub height_mm: f32,
    pub thickness_mm: f32,
    pub used_thickness_fallback: bool,
    pub has_bounds: bool,
}

impl SceneFrame {
    pub fn new(board: &Board) -> Self {
        let bounds = board.bounds();
        let (center, width_mm, height_mm, has_bounds) = match bounds {
            Some(bounds) => (
                bounds.center(),
                bounds.width().max(0.1) as f32,
                bounds.height().max(0.1) as f32,
                true,
            ),
            None => (Point::ZERO, 80.0, 56.0, false),
        };
        let used_thickness_fallback = board.thickness_mm <= 0.05;
        let thickness_mm = if used_thickness_fallback {
            1.6
        } else {
            board.thickness_mm as f32
        };
        Self {
            center,
            width_mm,
            height_mm,
            thickness_mm,
            used_thickness_fallback,
            has_bounds,
        }
    }

    pub fn top(&self) -> f32 {
        self.thickness_mm * 0.5
    }

    pub fn bottom(&self) -> f32 {
        -self.top()
    }

    /// Convert a board-space point and a Z relative to the board's mid-plane.
    pub fn world(&self, point: Point, z: f32) -> Vec3 {
        Vec3::new(
            (point.x - self.center.x) as f32,
            -(point.y - self.center.y) as f32,
            z,
        )
    }

    pub fn world_xy(&self, point: Point) -> [f32; 2] {
        [
            (point.x - self.center.x) as f32,
            -(point.y - self.center.y) as f32,
        ]
    }

    pub fn board_point(&self, x: f32, y: f32) -> Point {
        Point::new(self.center.x + x as f64, self.center.y - y as f64)
    }

    pub fn fit_bounds(&self, board: &Board, mode: SceneMode) -> SceneBounds {
        let half_xy = ((self.width_mm * 0.5).powi(2) + (self.height_mm * 0.5).powi(2)).sqrt();
        let z_extent = match mode {
            SceneMode::Board => {
                let mut top = self.top();
                let mut bottom = -self.bottom();
                for footprint in &board.footprints {
                    if footprint.pads.is_empty() {
                        continue;
                    }
                    let height = estimate_package_height_mm(footprint);
                    if footprint.is_back {
                        bottom = bottom.max(-self.bottom() + height);
                    } else {
                        top = top.max(self.top() + height);
                    }
                }
                top.max(bottom)
            }
            SceneMode::Stack => {
                let count = board.copper_layers.len() as f32;
                if count > 1.0 {
                    (count - 1.0) * STACK_SPACING_MM * 0.5 + 1.0
                } else {
                    self.thickness_mm * 0.5
                }
            }
        };
        SceneBounds {
            center: Vec3::ZERO,
            radius: (half_xy * half_xy + z_extent * z_extent).sqrt() + 1.5,
        }
    }
}

/// A deliberately coarse package height used only for the visual envelope.
/// The inspector marks this as an estimate and never reuses it as a thermal or
/// mechanical datasheet value.
pub fn estimate_package_height_mm(footprint: &Footprint) -> f32 {
    let library = footprint.library_id.to_ascii_lowercase();
    let value = footprint.value.to_ascii_lowercase();
    let combined = format!("{library} {value}");
    let contains = |needle: &str| combined.contains(needle);

    if library.contains("electrolytic") || library.contains("cp_") || library.contains("radial") {
        return 5.5;
    }
    if library.contains("relay") {
        return 10.0;
    }
    if library.contains("inductor") || library.contains("ferrite") || library.contains("l_") {
        return 3.0;
    }
    if contains("2512") {
        return 1.2;
    }
    if contains("1210") {
        return 1.0;
    }
    if contains("1206") {
        return 0.9;
    }
    if contains("0805") {
        return 0.8;
    }
    if contains("0603") {
        return 0.65;
    }
    if contains("0402") {
        return 0.55;
    }
    if contains("0201") {
        return 0.4;
    }
    if library.contains("qfn") || library.contains("dfn") {
        return 1.0;
    }
    if library.contains("tqfp") || library.contains("lqfp") {
        return 1.5;
    }
    if library.contains("soic") || library.contains("sop") {
        return 1.7;
    }
    if library.contains("sot-23") || library.contains("sot23") {
        return 1.1;
    }
    if library.contains("sot-223") {
        return 1.7;
    }
    if library.contains("dip") {
        return 3.4;
    }
    if library.contains("crystal") || library.contains("oscillator") {
        return 0.9;
    }
    if library.contains("pinheader") || library.contains("pin_header") {
        return 2.6;
    }
    if library.contains("jst") {
        return 2.0;
    }
    if library.contains("usb") {
        return 3.2;
    }
    if library.contains("connector") || library.contains("terminal") {
        return 3.0;
    }
    if library.contains("button") || library.contains("switch") || library.contains("sw_") {
        return 2.4;
    }
    if library.contains("fuse") {
        return 2.0;
    }
    if library.contains("led") {
        return 0.7;
    }
    if library.contains("sensor") || library.contains("sgp40") {
        return 1.2;
    }
    if footprint.pads.len() >= 8 {
        return 1.4;
    }
    1.0
}

pub fn footprint_world_bounds(
    board: &Board,
    frame: &SceneFrame,
    mode: SceneMode,
    footprint: &Footprint,
) -> Option<(Vec3, Vec3, bool)> {
    if footprint.pads.is_empty() {
        return None;
    }
    let body = footprint.body_bounds.or(footprint.bounds)?;
    let height = estimate_package_height_mm(footprint);
    let p0 = frame.world(
        Point::new(body.min.x, body.min.y),
        if footprint.is_back {
            frame.bottom() - height
        } else {
            frame.bottom()
        },
    );
    let p1 = frame.world(
        Point::new(body.max.x, body.max.y),
        if footprint.is_back {
            frame.bottom()
        } else {
            frame.top() + height
        },
    );
    let min = Vec3::new(p0.x.min(p1.x), p0.y.min(p1.y), p0.z.min(p1.z));
    let max = Vec3::new(p0.x.max(p1.x), p0.y.max(p1.y), p0.z.max(p1.z));
    let _ = (board, mode);
    Some((min, max, footprint.is_back))
}

pub fn build_scene(request: &SceneRequest<'_>) -> GpuScene {
    let mut builder = MeshBuilder::default();
    match request.mode {
        SceneMode::Board => {
            builder.add_board(request);
            builder.add_board_components(request);
            builder.add_board_copper(request);
            builder.add_silkscreen(request);
            builder.add_board_thermal(request);
        }
        SceneMode::Stack => {
            builder.add_stack(request);
        }
    }
    GpuScene {
        revision: request.revision,
        vertices: builder.vertices,
    }
}

impl MeshBuilder {
    fn add_board_thermal(&mut self, request: &SceneRequest<'_>) {
        let Some(result) = request.thermal else {
            return;
        };
        let range = (result.max_c - result.min_c).max(1.0e-9);
        let z = request.frame.top() + 0.060;
        for row in 0..result.rows {
            for col in 0..result.cols {
                let index = row * result.cols + col;
                if !result.active[index] {
                    continue;
                }
                let normalized = ((result.temperatures_c[index] - result.min_c) / range) as f32;
                let material = Material::emissive(theme::thermal_color(normalized, 255));
                let x0 = result.origin_mm.x + col as f64 * result.cell_mm;
                let y0 = result.origin_mm.y + row as f64 * result.cell_mm;
                let a = request.frame.world(Point::new(x0, y0), z);
                let b = request.frame.world(Point::new(x0 + result.cell_mm, y0), z);
                let c = request
                    .frame
                    .world(Point::new(x0 + result.cell_mm, y0 + result.cell_mm), z);
                let d = request.frame.world(Point::new(x0, y0 + result.cell_mm), z);
                self.quad_oriented(a, b, c, d, Vec3::Z, material);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Material {
    color: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive: f32,
}

impl Material {
    fn new(color: eframe::egui::Color32, metallic: f32, roughness: f32) -> Self {
        Self {
            color: srgb_linear_rgba(color),
            metallic,
            roughness,
            emissive: 0.0,
        }
    }

    fn emissive(color: eframe::egui::Color32) -> Self {
        Self {
            color: srgb_linear_rgba(color),
            metallic: 0.0,
            roughness: 1.0,
            emissive: 1.0,
        }
    }
}

#[derive(Default)]
struct MeshBuilder {
    vertices: Vec<Vertex>,
}

impl MeshBuilder {
    fn push(&mut self, position: Vec3, normal: Vec3, material: Material) {
        self.vertices.push(Vertex {
            position: position.to_array(),
            normal: normal.normalize_or_zero().to_array(),
            color: material.color,
            material: [
                material.metallic,
                material.roughness,
                material.emissive,
                1.0,
            ],
        });
    }

    fn triangle_raw(&mut self, a: Vec3, b: Vec3, c: Vec3, material: Material) {
        let normal = (b - a).cross(c - a);
        if normal.length_squared() < 1.0e-20 {
            return;
        }
        let normal = normal.normalize();
        self.push(a, normal, material);
        self.push(b, normal, material);
        self.push(c, normal, material);
    }

    fn triangle_oriented(&mut self, a: Vec3, b: Vec3, c: Vec3, desired: Vec3, material: Material) {
        let normal = (b - a).cross(c - a);
        if normal.length_squared() < 1.0e-20 {
            return;
        }
        if normal.dot(desired) < 0.0 {
            self.triangle_raw(a, c, b, material);
        } else {
            self.triangle_raw(a, b, c, material);
        }
    }

    fn quad_oriented(
        &mut self,
        a: Vec3,
        b: Vec3,
        c: Vec3,
        d: Vec3,
        desired: Vec3,
        material: Material,
    ) {
        self.triangle_oriented(a, b, c, desired, material);
        self.triangle_oriented(a, c, d, desired, material);
    }

    fn disk(
        &mut self,
        center: Vec3,
        radius: f32,
        segments: usize,
        desired_normal: Vec3,
        material: Material,
    ) {
        if radius <= 0.0 {
            return;
        }
        let mut previous = center + Vec3::new(radius, 0.0, 0.0);
        for index in 1..=segments {
            let angle = TAU * index as f32 / segments as f32;
            let next = center + Vec3::new(radius * angle.cos(), radius * angle.sin(), 0.0);
            self.triangle_oriented(center, previous, next, desired_normal, material);
            previous = next;
        }
    }

    fn annulus(
        &mut self,
        center: Vec3,
        inner_radius: f32,
        outer_radius: f32,
        segments: usize,
        desired_normal: Vec3,
        material: Material,
    ) {
        if outer_radius <= inner_radius || outer_radius <= 0.0 {
            return;
        }
        for index in 0..segments {
            let a0 = TAU * index as f32 / segments as f32;
            let a1 = TAU * (index + 1) as f32 / segments as f32;
            let inner0 = center + Vec3::new(inner_radius * a0.cos(), inner_radius * a0.sin(), 0.0);
            let inner1 = center + Vec3::new(inner_radius * a1.cos(), inner_radius * a1.sin(), 0.0);
            let outer0 = center + Vec3::new(outer_radius * a0.cos(), outer_radius * a0.sin(), 0.0);
            let outer1 = center + Vec3::new(outer_radius * a1.cos(), outer_radius * a1.sin(), 0.0);
            self.triangle_oriented(inner0, outer0, outer1, desired_normal, material);
            self.triangle_oriented(inner0, outer1, inner1, desired_normal, material);
        }
    }

    fn ribbon(
        &mut self,
        points: &[Point],
        half_width: f32,
        frame: &SceneFrame,
        z: f32,
        normal_z: f32,
        material: Material,
    ) {
        if half_width <= 0.0 {
            return;
        }
        let desired = Vec3::new(0.0, 0.0, normal_z);
        for pair in points.windows(2) {
            for point in pair {
                let _ = point;
            }
            let a = frame.world(pair[0], z);
            let b = frame.world(pair[1], z);
            let direction = Vec2::new(b.x - a.x, b.y - a.y);
            if direction.length_squared() < 1.0e-12 {
                continue;
            }
            let perpendicular = Vec2::new(-direction.y, direction.x).normalize() * half_width;
            let offset = Vec3::new(perpendicular.x, perpendicular.y, 0.0);
            self.quad_oriented(
                a + offset,
                b + offset,
                b - offset,
                a - offset,
                desired,
                material,
            );
        }
        // Segment quads are butt-jointed, which leaves wedge-shaped gaps at
        // bends, square ends on free track ends and tiny seams on sampled arcs.
        // A small disk at every vertex fills those joins so the copper is
        // visually continuous. This is rendering only; analysis uses the
        // imported track points and lengths.
        for point in points {
            self.disk(frame.world(*point, z), half_width, 12, desired, material);
        }
    }

    fn add_board(&mut self, request: &SceneRequest<'_>) {
        let frame = &request.frame;
        let top = frame.top();
        let bottom = frame.bottom();
        let top_color =
            mask_color(request.board, "F.Mask").unwrap_or(egui::Color32::from_rgb(48, 52, 60));
        let bottom_color =
            mask_color(request.board, "B.Mask").unwrap_or(egui::Color32::from_rgb(40, 46, 58));
        let top_material = Material::new(top_color, 0.0, 0.58);
        let bottom_material = Material::new(bottom_color, 0.0, 0.58);
        let side_material = Material::new(theme::FR4_SIDE, 0.0, 0.8);

        for triangle in &request.render_data.board_shape.triangles {
            let a = frame.world(triangle[0], top);
            let b = frame.world(triangle[1], top);
            let c = frame.world(triangle[2], top);
            self.triangle_oriented(a, b, c, Vec3::Z, top_material);

            let a = frame.world(triangle[0], bottom);
            let b = frame.world(triangle[1], bottom);
            let c = frame.world(triangle[2], bottom);
            self.triangle_oriented(a, b, c, -Vec3::Z, bottom_material);
        }

        // Extrude every closed boundary, including cutouts and nested islands.
        let loops = &request.render_data.board_shape.hierarchy.loops;
        for points in loops {
            for index in 0..points.len() {
                let start = points[index];
                let end = points[(index + 1) % points.len()];
                let delta = end - start;
                if delta.length() < 1.0e-5 {
                    continue;
                }
                let left = Point::new(-delta.y, delta.x) * 0.5;
                let test = 0.002;
                let midpoint = (start + end) * 0.5;
                let left_inside = request
                    .render_data
                    .board_shape
                    .hierarchy
                    .contains(midpoint + left * (test / left.length().max(1.0e-9)));
                let right_inside = request
                    .render_data
                    .board_shape
                    .hierarchy
                    .contains(midpoint - left * (test / left.length().max(1.0e-9)));
                let outward = if left_inside && !right_inside {
                    -left * 2.0
                } else if right_inside && !left_inside {
                    left * 2.0
                } else {
                    continue;
                };
                let outward = Vec3::new(outward.x as f32, -outward.y as f32, 0.0);
                let a = frame.world(start, top);
                let b = frame.world(end, top);
                let c = frame.world(end, bottom);
                let d = frame.world(start, bottom);
                self.quad_oriented(a, b, c, d, outward, side_material);
            }
        }
    }

    fn add_board_components(&mut self, request: &SceneRequest<'_>) {
        let frame = &request.frame;
        let top_visible = (request.is_visible)("F.Cu") || (request.is_visible)("F.SilkS");
        let bottom_visible = (request.is_visible)("B.Cu") || (request.is_visible)("B.SilkS");
        for footprint in &request.board.footprints {
            if footprint.pads.is_empty() {
                continue;
            }
            let visible = if footprint.is_back {
                bottom_visible
            } else {
                top_visible
            };
            if !visible {
                continue;
            }
            let Some(body) = footprint.body_bounds.or(footprint.bounds) else {
                continue;
            };
            let height = estimate_package_height_mm(footprint);
            let inset = 0.02;
            let body = Rect {
                min: Point::new(body.min.x + inset, body.min.y + inset),
                max: Point::new(body.max.x - inset, body.max.y - inset),
            };
            if body.width() <= 0.0 || body.height() <= 0.0 {
                continue;
            }
            let style = package_style(footprint);
            let material = Material::new(style.color, style.metallic, style.roughness);
            let base = if footprint.is_back {
                frame.bottom() - 0.03
            } else {
                frame.top() + 0.03
            };
            let (z0, z1) = if footprint.is_back {
                (base - height, base)
            } else {
                (base, base + height)
            };
            let p0 = frame.world(body.min, z0);
            let p1 = frame.world(body.max, z0);
            let min = Vec3::new(p0.x.min(p1.x), p0.y.min(p1.y), z0.min(z1));
            let max = Vec3::new(p0.x.max(p1.x), p0.y.max(p1.y), z0.max(z1));
            self.box_mesh(min, max, material);
        }
    }

    fn add_board_copper(&mut self, request: &SceneRequest<'_>) {
        let frame = &request.frame;
        let Some(top_layer) = request.board.top_copper() else {
            return;
        };
        let Some(bottom_layer) = request.board.bottom_copper() else {
            return;
        };
        let top_visible = (request.is_visible)(top_layer);
        let bottom_visible = (request.is_visible)(bottom_layer);
        let gold = egui::Color32::from_rgb(234, 190, 111);
        let hole = Material::new(egui::Color32::from_rgb(3, 5, 8), 0.0, 0.9);

        let layers: Vec<(&str, f32, f32, bool)> = vec![
            (top_layer, frame.top() + 0.030, 1.0, top_visible),
            (bottom_layer, frame.bottom() - 0.030, -1.0, bottom_visible),
        ];

        for &(layer_name, z, normal_z, visible) in &layers {
            if !visible {
                continue;
            }
            self.add_zone_layer(request, layer_name, z, normal_z);
            self.add_track_layer(request, layer_name, z + normal_z * 0.030, normal_z);
            self.add_pad_layer(request, layer_name, z + normal_z * 0.060, normal_z, gold);
            self.add_via_layer(request, layer_name, z + normal_z * 0.090, normal_z, hole);
        }

        // Non-plated holes are not copper pads and may have no copper layers at
        // all. They still need an opening on both board surfaces.
        for footprint in &request.board.footprints {
            for pad in &footprint.pads {
                if pad.kind != PadKind::NpThroughHole {
                    continue;
                }
                let Some(drill) = &pad.drill else {
                    continue;
                };
                for (z, normal_z) in [(frame.top() + 0.040, 1.0), (frame.bottom() - 0.040, -1.0)] {
                    self.disk(
                        frame.world(pad.position, z),
                        (drill.x_mm.min(drill.y_mm) * 0.5) as f32,
                        20,
                        Vec3::new(0.0, 0.0, normal_z),
                        hole,
                    );
                }
            }
        }
    }

    fn add_zone_layer(&mut self, request: &SceneRequest<'_>, layer: &str, z: f32, normal_z: f32) {
        let layer_index = request
            .board
            .copper_layers
            .iter()
            .position(|name| name == layer);
        let base = theme::layer_color(layer, layer_index, request.board.copper_layers.len());
        for zone in &request.render_data.zone_fills {
            if zone.layer != layer {
                continue;
            }
            let color = if request.mode == SceneMode::Board {
                // The underside is dominated by its pour, so the default B.Cu
                // 0.42 tint reads almost black under the camera headlight.
                // Keep F.Cu's restrained tint but let B.Cu show its copper.
                let tint = if layer == "B.Cu" { 0.78 } else { 0.42 };
                theme::net_color(
                    base.gamma_multiply(tint),
                    zone.net.as_deref(),
                    request.highlight_net,
                )
            } else {
                theme::net_color(base, zone.net.as_deref(), request.highlight_net)
            };
            let material = Material::new(color, 0.52, 0.52);
            let desired = Vec3::new(0.0, 0.0, normal_z);
            for triangle in &zone.triangles {
                let a = request.frame.world(triangle[0], z);
                let b = request.frame.world(triangle[1], z);
                let c = request.frame.world(triangle[2], z);
                self.triangle_oriented(a, b, c, desired, material);
            }
        }
    }

    fn add_track_layer(&mut self, request: &SceneRequest<'_>, layer: &str, z: f32, normal_z: f32) {
        let layer_index = request
            .board
            .copper_layers
            .iter()
            .position(|name| name == layer);
        let base = theme::layer_color(layer, layer_index, request.board.copper_layers.len());
        for track in &request.board.tracks {
            if track.layer != layer {
                continue;
            }
            let color = theme::net_color(base, track.net.as_deref(), request.highlight_net);
            let material = Material::new(color, 0.65, 0.3);
            self.ribbon(
                &track.points,
                track.width_mm as f32 * 0.5,
                &request.frame,
                z,
                normal_z,
                material,
            );
        }
    }

    fn add_pad_layer(
        &mut self,
        request: &SceneRequest<'_>,
        layer: &str,
        z: f32,
        normal_z: f32,
        gold: egui::Color32,
    ) {
        let desired = Vec3::new(0.0, 0.0, normal_z);
        let layer_index = request
            .board
            .copper_layers
            .iter()
            .position(|name| name == layer);
        let base = theme::layer_color(layer, layer_index, request.board.copper_layers.len());
        for footprint in &request.board.footprints {
            for pad in &footprint.pads {
                if pad.kind == PadKind::NpThroughHole {
                    continue;
                }
                if !pad.layers.iter().any(|name| name == layer) {
                    continue;
                }
                let material = if request.mode == SceneMode::Stack {
                    Material::new(
                        theme::net_color(base, pad.net.as_deref(), request.highlight_net),
                        0.72,
                        0.38,
                    )
                } else {
                    let color = theme::net_color(gold, pad.net.as_deref(), request.highlight_net);
                    Material::new(color, 0.78, 0.28)
                };
                self.add_pad_polygon(request, pad, z, desired, material);
                if let Some(drill) = &pad.drill {
                    self.disk(
                        request.frame.world(pad.position, z + normal_z * 0.012),
                        (drill.x_mm.min(drill.y_mm) * 0.5) as f32,
                        20,
                        desired,
                        Material::new(egui::Color32::from_rgb(3, 5, 8), 0.0, 0.9),
                    );
                }
            }
        }
    }

    fn add_pad_polygon(
        &mut self,
        request: &SceneRequest<'_>,
        pad: &Pad,
        z: f32,
        desired: Vec3,
        material: Material,
    ) {
        let outline = pad_outline(pad);
        for triangle in triangulate_simple(&outline) {
            let a = request.frame.world(triangle[0], z);
            let b = request.frame.world(triangle[1], z);
            let c = request.frame.world(triangle[2], z);
            self.triangle_oriented(a, b, c, desired, material);
        }
    }

    fn add_via_layer(
        &mut self,
        request: &SceneRequest<'_>,
        layer: &str,
        z: f32,
        normal_z: f32,
        hole: Material,
    ) {
        let layer_index = request
            .board
            .copper_layers
            .iter()
            .position(|name| name == layer);
        let base = theme::layer_color(layer, layer_index, request.board.copper_layers.len());
        let desired = Vec3::new(0.0, 0.0, normal_z);
        for via in &request.board.vias {
            if !via_uses_layer(request.board, via, layer) {
                continue;
            }
            let color = if request.mode == SceneMode::Stack {
                theme::net_color(base, via.net.as_deref(), request.highlight_net)
            } else {
                theme::net_color(
                    egui::Color32::from_rgb(201, 190, 159),
                    via.net.as_deref(),
                    request.highlight_net,
                )
            };
            let material = Material::new(color, 0.82, 0.28);
            let center = request.frame.world(via.position, z);
            self.annulus(
                center,
                (via.drill_mm * 0.5) as f32,
                (via.diameter_mm * 0.5) as f32,
                20,
                desired,
                material,
            );
            let hole_material = if request.highlight_net.is_some() {
                Material::new(egui::Color32::from_rgb(3, 5, 8), 0.0, 0.9)
            } else {
                hole
            };
            self.disk(
                center + Vec3::new(0.0, 0.0, normal_z * 0.01),
                (via.drill_mm * 0.5) as f32,
                20,
                desired,
                hole_material,
            );
        }
    }

    fn add_silkscreen(&mut self, request: &SceneRequest<'_>) {
        let frame = &request.frame;
        let silk_color = egui::Color32::from_rgb(213, 221, 229);
        for (layer, z, normal_z) in [
            ("F.SilkS", frame.top() + 0.045, 1.0),
            ("B.SilkS", frame.bottom() - 0.045, -1.0),
        ] {
            if !(request.is_visible)(layer) {
                continue;
            }
            let material = Material::new(silk_color, 0.0, 0.78);
            let graphics = request
                .board
                .graphics
                .iter()
                .chain(
                    request
                        .board
                        .footprints
                        .iter()
                        .flat_map(|footprint| footprint.graphics.iter()),
                )
                .filter(|graphic| graphic.layer == layer);
            for graphic in graphics {
                self.add_graphic(graphic, frame, z, normal_z, material);
            }
        }
    }

    fn add_graphic(
        &mut self,
        graphic: &Graphic,
        frame: &SceneFrame,
        z: f32,
        normal_z: f32,
        material: Material,
    ) {
        if graphic.filled && graphic.points.len() >= 3 {
            let desired = Vec3::new(0.0, 0.0, normal_z);
            for triangle in triangulate_simple(&graphic.points) {
                let a = frame.world(triangle[0], z);
                let b = frame.world(triangle[1], z);
                let c = frame.world(triangle[2], z);
                self.triangle_oriented(a, b, c, desired, material);
            }
            return;
        }
        if graphic.points.len() < 2 {
            return;
        }
        let mut points = graphic.points.clone();
        if graphic.closed {
            points.push(graphic.points[0]);
        }
        self.ribbon(
            &points,
            (graphic.width_mm * 0.5).max(0.015) as f32,
            frame,
            z,
            normal_z,
            material,
        );
    }

    fn add_stack(&mut self, request: &SceneRequest<'_>) {
        let frame = &request.frame;
        let copper_layers = &request.board.copper_layers;
        let count = copper_layers.len() as f32;
        let layer_z = |index: usize| -> f32 {
            if count > 1.0 {
                (count - 1.0) * 0.5 * STACK_SPACING_MM - index as f32 * STACK_SPACING_MM
            } else {
                0.0
            }
        };
        for (index, layer) in copper_layers.iter().enumerate() {
            if !(request.is_visible)(layer) {
                continue;
            }
            let z = layer_z(index);
            let normal_z = 1.0;
            self.add_zone_layer(request, layer, z, normal_z);
            self.add_track_layer(request, layer, z + 0.015, normal_z);
            self.add_pad_layer(
                request,
                layer,
                z + 0.03,
                normal_z,
                egui::Color32::from_rgb(234, 190, 111),
            );
            self.add_via_layer(
                request,
                layer,
                z + 0.04,
                normal_z,
                Material::new(egui::Color32::from_rgb(3, 5, 8), 0.0, 0.9),
            );
            let color = theme::layer_color(layer, Some(index), copper_layers.len());
            let perimeter = Material::new(
                crate::theme::net_color(color, None, request.highlight_net),
                0.25,
                0.6,
            );
            for points in &request.render_data.board_shape.hierarchy.loops {
                let mut closed = points.clone();
                if let Some(first) = points.first() {
                    closed.push(*first);
                }
                self.ribbon(&closed, 0.03, frame, z - 0.03, normal_z, perimeter);
            }
        }
    }

    fn box_mesh(&mut self, min: Vec3, max: Vec3, material: Material) {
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
        let faces = [
            ([0, 1, 2, 3], -Vec3::Z),
            ([4, 5, 6, 7], Vec3::Z),
            ([0, 1, 5, 4], -Vec3::Y),
            ([2, 3, 7, 6], Vec3::Y),
            ([1, 2, 6, 5], Vec3::X),
            ([0, 3, 7, 4], -Vec3::X),
        ];
        for (indices, normal) in faces {
            self.quad_oriented(
                corners[indices[0]],
                corners[indices[1]],
                corners[indices[2]],
                corners[indices[3]],
                normal,
                material,
            );
        }
    }
}

use eframe::egui;

fn mask_color(board: &Board, layer: &str) -> Option<egui::Color32> {
    let entry = board.stackup.iter().find(|entry| entry.name == layer)?;
    let color = entry.color.as_deref()?.to_ascii_lowercase();
    if color.contains("black") {
        Some(egui::Color32::from_rgb(108, 120, 140))
    } else if color.contains("blue") {
        Some(egui::Color32::from_rgb(50, 114, 174))
    } else if color.contains("red") {
        Some(egui::Color32::from_rgb(118, 40, 40))
    } else if color.contains("purple") {
        Some(egui::Color32::from_rgb(82, 50, 110))
    } else if color.contains("white") {
        Some(egui::Color32::from_rgb(196, 204, 212))
    } else if color.contains("yellow") {
        Some(egui::Color32::from_rgb(152, 122, 46))
    } else if color.contains("green") {
        Some(egui::Color32::from_rgb(50, 126, 106))
    } else if color.contains("fr4") {
        Some(egui::Color32::from_rgb(50, 108, 96))
    } else {
        None
    }
}

struct PackageStyle {
    color: egui::Color32,
    metallic: f32,
    roughness: f32,
}

fn package_style(footprint: &Footprint) -> PackageStyle {
    let library = footprint.library_id.to_ascii_lowercase();
    let value = footprint.value.to_ascii_lowercase();
    let combined = format!("{library} {value}");
    if library.contains("crystal") {
        PackageStyle {
            color: egui::Color32::from_rgb(170, 175, 180),
            metallic: 0.65,
            roughness: 0.35,
        }
    } else if library.contains("inductor") || library.contains("l_") {
        PackageStyle {
            color: egui::Color32::from_rgb(37, 31, 27),
            metallic: 0.05,
            roughness: 0.65,
        }
    } else if library.contains("capacitor") || library.contains("c_") {
        if library.contains("cp_") || library.contains("electrolytic") {
            PackageStyle {
                color: egui::Color32::from_rgb(25, 37, 52),
                metallic: 0.15,
                roughness: 0.5,
            }
        } else {
            PackageStyle {
                color: egui::Color32::from_rgb(174, 158, 126),
                metallic: 0.0,
                roughness: 0.75,
            }
        }
    } else if library.contains("pinheader") || library.contains("pin_header") {
        PackageStyle {
            color: egui::Color32::from_rgb(25, 29, 35),
            metallic: 0.05,
            roughness: 0.62,
        }
    } else if combined.contains("usb") {
        PackageStyle {
            color: egui::Color32::from_rgb(96, 104, 113),
            metallic: 0.55,
            roughness: 0.38,
        }
    } else if library.contains("jst") {
        PackageStyle {
            color: egui::Color32::from_rgb(128, 132, 127),
            metallic: 0.0,
            roughness: 0.58,
        }
    } else if library.contains("connector") {
        PackageStyle {
            color: egui::Color32::from_rgb(63, 71, 80),
            metallic: 0.2,
            roughness: 0.52,
        }
    } else if library.contains("button") || library.contains("switch") || library.contains("sw_") {
        PackageStyle {
            color: egui::Color32::from_rgb(24, 28, 34),
            metallic: 0.1,
            roughness: 0.6,
        }
    } else if combined.contains("sgp40") || library.contains("sensor") {
        PackageStyle {
            color: egui::Color32::from_rgb(21, 30, 39),
            metallic: 0.05,
            roughness: 0.55,
        }
    } else {
        PackageStyle {
            color: egui::Color32::from_rgb(25, 28, 34),
            metallic: 0.05,
            roughness: 0.62,
        }
    }
}

fn srgb_linear_rgba(color: egui::Color32) -> [f32; 4] {
    fn convert(channel: u8) -> f32 {
        let value = channel as f32 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    [
        convert(color.r()),
        convert(color.g()),
        convert(color.b()),
        1.0,
    ]
}
