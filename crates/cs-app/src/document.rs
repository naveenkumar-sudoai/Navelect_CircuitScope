use std::collections::BTreeSet;
use std::sync::Arc;

use circuitscope_core::{ItemRef, LoadedProject, Point};
use eframe::egui::Color32;

use crate::analysis::AnalysisState;
use crate::polygon::{BoardRenderData, build_render_data};
use crate::scene::{GpuScene, SceneFrame, SceneMode, SceneRequest, build_scene};
use crate::theme;
use crate::view2d::{BoardSide, View2D};
use crate::view3d::{View3D, ViewPreset};
use crate::workspace::ViewMode;

#[derive(Debug, Clone, Copy, Default)]
pub struct Measurement {
    pub start: Option<Point>,
    pub end: Option<Point>,
}

impl Measurement {
    pub fn reset(&mut self) {
        self.start = None;
        self.end = None;
    }

    pub fn length_mm(&self) -> Option<f64> {
        Some(self.start?.distance(self.end?))
    }
}

#[derive(Debug, Clone)]
pub struct LayerView {
    pub name: String,
    pub user_name: Option<String>,
    pub color: Color32,
    pub is_copper: bool,
    pub copper_index: Option<usize>,
    pub visible_2d: bool,
    pub visible_3d: bool,
    pub content: usize,
}

impl LayerView {
    pub fn label(&self) -> &str {
        &self.name
    }
}

pub struct Document {
    pub project: LoadedProject,
    pub layers: Vec<LayerView>,
    pub render_data: BoardRenderData,
    pub view2d: View2D,
    pub view3d: View3D,
    pub selected: Option<ItemRef>,
    pub hover: Option<ItemRef>,
    pub highlight_net: Option<String>,
    pub measure_mode: bool,
    pub measurement: Measurement,
    pub scene_mode: SceneMode,
    pub scene: Arc<GpuScene>,
    pub scene_dirty: bool,
    pub analysis: AnalysisState,
    scene_revision: u64,
    pub frame: SceneFrame,
}

impl Document {
    pub fn new(project: LoadedProject) -> Self {
        let render_data = build_render_data(&project.board);
        let frame = SceneFrame::new(&project.board);
        let layers = build_layers(&project);
        let mut view2d = View2D::default();
        view2d.request_fit();
        let mut view3d = View3D::default();
        view3d.request_fit();
        let analysis = AnalysisState::new(&project.board);
        Self {
            project,
            layers,
            render_data,
            view2d,
            view3d,
            selected: None,
            hover: None,
            highlight_net: None,
            measure_mode: false,
            measurement: Measurement::default(),
            scene_mode: SceneMode::Board,
            scene: Arc::new(GpuScene::default()),
            scene_dirty: true,
            analysis,
            scene_revision: 0,
            frame,
        }
    }

    pub fn board(&self) -> &circuitscope_core::Board {
        &self.project.board
    }

    pub fn request_fit(&mut self) {
        self.view2d.request_fit();
        self.view3d.request_fit();
    }

    pub fn set_side(&mut self, side: BoardSide) {
        self.view2d.side = side;
        let top = self.project.board.top_copper().map(str::to_owned);
        let bottom = self.project.board.bottom_copper().map(str::to_owned);
        for layer in &mut self.layers {
            if layer.is_copper {
                if top.as_deref() == Some(layer.name.as_str()) {
                    layer.visible_2d = side == BoardSide::Top;
                } else if bottom.as_deref() == Some(layer.name.as_str()) {
                    layer.visible_2d = side == BoardSide::Bottom;
                }
            } else if layer.name == "F.SilkS" || layer.name == "F.Silkscreen" {
                layer.visible_2d = side == BoardSide::Top;
            } else if layer.name == "B.SilkS" || layer.name == "B.Silkscreen" {
                layer.visible_2d = side == BoardSide::Bottom;
            } else if layer.name == "Edge.Cuts" {
                layer.visible_2d = true;
            }
        }
    }

    pub fn toggle_visibility_2d(&mut self, index: usize) {
        if let Some(layer) = self.layers.get_mut(index) {
            layer.visible_2d = !layer.visible_2d;
        }
    }

    pub fn toggle_visibility_3d(&mut self, index: usize) {
        if let Some(layer) = self.layers.get_mut(index) {
            layer.visible_3d = !layer.visible_3d;
            self.scene_dirty = true;
        }
    }

    pub fn set_scene_mode(&mut self, mode: SceneMode) {
        if self.scene_mode != mode {
            self.scene_mode = mode;
            self.scene_dirty = true;
            if mode == SceneMode::Stack {
                self.view3d.set_preset(ViewPreset::Iso);
            } else {
                self.view3d.request_fit();
            }
        }
    }

    pub fn isolate_layer(&mut self, index: usize, view_mode: ViewMode) {
        let Some(selected_name) = self.layers.get(index).map(|layer| layer.name.clone()) else {
            return;
        };
        match view_mode {
            ViewMode::TwoD => {
                for layer in &mut self.layers {
                    layer.visible_2d = layer.name == selected_name;
                }
            }
            ViewMode::ThreeD => {
                for layer in &mut self.layers {
                    layer.visible_3d = layer.name == selected_name;
                }
                self.scene_dirty = true;
            }
        }
    }

    pub fn select(&mut self, item: Option<ItemRef>) {
        let new_highlight = match &item {
            Some(ItemRef::Net(name)) => Some(name.clone()),
            _ => None,
        };
        if self.highlight_net != new_highlight {
            self.highlight_net = new_highlight;
            self.scene_dirty = true;
        }
        self.selected = item;
    }

    pub fn select_net(&mut self, name: &str) {
        let already_selected = matches!(
            &self.selected,
            Some(ItemRef::Net(selected)) if selected == name
        );
        if already_selected && self.highlight_net.as_deref() == Some(name) {
            self.clear_selection();
        } else {
            self.selected = Some(ItemRef::Net(name.to_owned()));
            self.highlight_net = Some(name.to_owned());
            self.scene_dirty = true;
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.hover = None;
        if self.highlight_net.is_some() {
            self.highlight_net = None;
            self.scene_dirty = true;
        }
    }

    pub fn set_measure_mode(&mut self, enabled: bool) {
        if self.measure_mode != enabled {
            self.measure_mode = enabled;
            self.measurement.reset();
        }
    }

    pub fn layer_visible_2d(&self, name: &str) -> bool {
        self.layers
            .iter()
            .find(|layer| layer.name == name)
            .is_some_and(|layer| layer.visible_2d)
    }

    pub fn layer_visible_3d(&self, name: &str) -> bool {
        self.layers
            .iter()
            .find(|layer| layer.name == name)
            .is_some_and(|layer| layer.visible_3d)
    }

    pub fn ensure_scene(&mut self) {
        if !self.scene_dirty {
            return;
        }
        let revision = self.scene_revision + 1;
        let scene = {
            let visible: BTreeSet<&str> = self
                .layers
                .iter()
                .filter(|layer| layer.visible_3d)
                .map(|layer| layer.name.as_str())
                .collect();
            let is_visible = |name: &str| visible.contains(name);
            let request = SceneRequest {
                revision,
                board: &self.project.board,
                render_data: &self.render_data,
                frame: self.frame,
                mode: self.scene_mode,
                is_visible: &is_visible,
                highlight_net: self.highlight_net.as_deref(),
                thermal: self.analysis.visible_thermal(),
            };
            build_scene(&request)
        };
        self.scene = Arc::new(scene);
        self.scene_revision = revision;
        self.scene_dirty = false;
    }

    pub fn scene_bounds(&self) -> crate::scene::SceneBounds {
        self.frame.fit_bounds(&self.project.board, self.scene_mode)
    }

    pub fn layer_index(&self, name: &str) -> Option<usize> {
        self.layers.iter().position(|layer| layer.name == name)
    }
}

fn build_layers(project: &LoadedProject) -> Vec<LayerView> {
    let board = &project.board;
    let copper_count = board.copper_layers.len();
    let top = board.top_copper();
    let bottom = board.bottom_copper();
    let mut layers = Vec::new();

    for (index, name) in board.copper_layers.iter().enumerate() {
        let usage = board.copper_usage_on_layer(name);
        let content = usage.pads + usage.tracks + usage.vias + usage.zone_fills + usage.graphics;
        layers.push(LayerView {
            name: name.clone(),
            user_name: board.layer(name).and_then(|layer| layer.user_name.clone()),
            color: theme::layer_color(name, Some(index), copper_count),
            is_copper: true,
            copper_index: Some(index),
            visible_2d: top == Some(name.as_str()),
            visible_3d: true,
            content,
        });
    }

    let mut technical: Vec<&circuitscope_core::Layer> = board
        .layers
        .iter()
        .filter(|layer| !layer.name.ends_with(".Cu"))
        .collect();
    technical.sort_by_key(|layer| {
        let priority = match layer.name.as_str() {
            "Edge.Cuts" => 0,
            "F.SilkS" | "F.Silkscreen" => 1,
            "B.SilkS" | "B.Silkscreen" => 2,
            "F.Mask" => 3,
            "B.Mask" => 4,
            "F.CrtYd" => 5,
            "B.CrtYd" => 6,
            "F.Fab" => 7,
            "B.Fab" => 8,
            "F.Paste" => 9,
            "B.Paste" => 10,
            name if name.starts_with("User.") => 20,
            _ => 30,
        };
        (priority, layer.ordinal)
    });

    for layer in technical {
        let content = layer_content(board, &layer.name);
        let pinned = matches!(
            layer.name.as_str(),
            "Edge.Cuts" | "F.SilkS" | "B.SilkS" | "F.Silkscreen" | "B.Silkscreen"
        );
        if content == 0 && !pinned {
            continue;
        }
        let is_silk = matches!(
            layer.name.as_str(),
            "F.SilkS" | "B.SilkS" | "F.Silkscreen" | "B.Silkscreen"
        );
        layers.push(LayerView {
            name: layer.name.clone(),
            user_name: layer.user_name.clone(),
            color: theme::layer_color(&layer.name, None, copper_count),
            is_copper: false,
            copper_index: None,
            visible_2d: matches!(
                layer.name.as_str(),
                "Edge.Cuts" | "F.SilkS" | "F.Silkscreen"
            ),
            visible_3d: is_silk,
            content,
        });
    }

    let _ = bottom;
    layers
}

fn layer_content(board: &circuitscope_core::Board, name: &str) -> usize {
    let mut count = board
        .graphics
        .iter()
        .filter(|graphic| graphic.layer == name)
        .count();
    for footprint in &board.footprints {
        count += footprint
            .graphics
            .iter()
            .filter(|graphic| graphic.layer == name)
            .count();
    }
    if name == "Edge.Cuts" {
        count += board.outline.loops.len() + board.outline.open_chains.len();
    }
    count
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn fixture_document() -> Document {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        Document::new(circuitscope_kicad::import_project(path).unwrap())
    }

    #[test]
    fn side_switch_updates_visible_2d_layers() {
        let mut document = fixture_document();
        assert!(document.layer_visible_2d("F.Cu"));
        assert!(!document.layer_visible_2d("B.Cu"));
        document.set_side(BoardSide::Bottom);
        assert!(!document.layer_visible_2d("F.Cu"));
        assert!(document.layer_visible_2d("B.Cu"));
    }

    #[test]
    fn entering_layer_stack_uses_an_oblique_preset() {
        let mut document = fixture_document();
        document.set_scene_mode(SceneMode::Stack);
        assert_eq!(document.scene_mode, SceneMode::Stack);
        assert_eq!(
            document.view3d.preset(),
            Some(ViewPreset::Iso),
            "layer stacks need a 3D angle to be readable"
        );
    }

    #[test]
    fn builds_board_and_stack_meshes() {
        let mut document = fixture_document();
        document.ensure_scene();
        assert!(
            !document.scene.vertices.is_empty(),
            "assembled scene should contain board and component geometry"
        );
        document.set_scene_mode(SceneMode::Stack);
        document.ensure_scene();
        assert!(
            !document.scene.vertices.is_empty(),
            "stack scene should contain copper geometry"
        );
    }

    #[test]
    fn selecting_a_net_sets_the_net_highlight() {
        let mut document = fixture_document();
        document.select_net("VCC");
        assert_eq!(document.highlight_net.as_deref(), Some("VCC"));
        assert!(matches!(document.selected, Some(ItemRef::Net(_))));
        document.select_net("VCC");
        assert!(document.highlight_net.is_none());
    }
}
