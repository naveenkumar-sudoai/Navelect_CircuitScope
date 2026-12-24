use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::geometry::Point;
use crate::validation::Finding;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardSource {
    pub path: PathBuf,
    pub format_version: Option<String>,
    pub generator: Option<String>,
    pub generator_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayerKind {
    Signal,
    Power,
    Mixed,
    Jumper,
    User,
    Other,
}

impl LayerKind {
    pub fn from_kicad(value: &str) -> Self {
        match value {
            "signal" => Self::Signal,
            "power" => Self::Power,
            "mixed" => Self::Mixed,
            "jumper" => Self::Jumper,
            "user" => Self::User,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layer {
    /// KiCad's stable layer ordinal.
    pub ordinal: i32,
    /// Canonical layer name such as `F.Cu` or `Edge.Cuts`.
    pub name: String,
    pub kind: LayerKind,
    /// Optional user-visible name, for example `Top Copper`.
    pub user_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StackupKind {
    Copper,
    Dielectric,
    SolderMask,
    Paste,
    Silkscreen,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackupLayer {
    pub name: String,
    pub kind: StackupKind,
    /// Human-readable type from the KiCad stackup, e.g. `core` or `prepreg`.
    pub type_name: Option<String>,
    pub thickness_mm: Option<f64>,
    pub material: Option<String>,
    pub epsilon_r: Option<f64>,
    pub loss_tangent: Option<f64>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PadKind {
    ThroughHole,
    Smd,
    Connector,
    NpThroughHole,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PadShape {
    Circle,
    Rect,
    Oval,
    RoundRect,
    Trapezoid,
    Custom,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Drill {
    pub x_mm: f64,
    pub y_mm: f64,
    pub oval: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pad {
    pub number: String,
    pub kind: PadKind,
    pub shape: PadShape,
    /// Absolute board position in KiCad coordinates (Y down).
    pub position: Point,
    /// Size along the pad's local X and Y axes, in millimetres.
    pub size: [f64; 2],
    /// Absolute orientation stored by KiCad for the pad.
    pub rotation_deg: f64,
    pub drill: Option<Drill>,
    /// Expanded canonical layer names (`F.Cu`, `F.Mask`, ...).
    pub layers: Vec<String>,
    pub net: Option<String>,
    pub roundrect_ratio: Option<f64>,
    pub chamfer_ratio: Option<f64>,
    pub bounds: crate::geometry::Rect,
    pub plated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Model3D {
    pub path: String,
    pub offset_mm: [f64; 3],
    pub scale: [f64; 3],
    pub rotation_deg: [f64; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Footprint {
    pub library_id: String,
    pub reference: String,
    pub value: String,
    pub position: Point,
    pub rotation_deg: f64,
    pub layer: String,
    pub is_back: bool,
    pub description: String,
    pub tags: Vec<String>,
    pub properties: BTreeMap<String, String>,
    pub sheet_path: Option<String>,
    pub sheet_name: Option<String>,
    pub sheet_file: Option<String>,
    pub attributes: Vec<String>,
    pub pads: Vec<Pad>,
    pub graphics: Vec<Graphic>,
    pub models: Vec<Model3D>,
    pub bounds: Option<crate::geometry::Rect>,
    /// Bounding box of the `F.Fab`/`B.Fab` package drawing, when present.
    pub body_bounds: Option<crate::geometry::Rect>,
}

impl Footprint {
    /// Transform a footprint-local point into board coordinates.
    ///
    /// KiCad 10 stores back-side footprint child coordinates in the already
    /// flipped frame. Empirically (and against pad-to-track connectivity on
    /// several real boards) the local point only needs rotation and translation;
    /// mirroring it again moves every back-side pad away from its copper.
    pub fn to_board(&self, local: Point) -> Point {
        self.position + local.rotate_kicad_degrees(self.rotation_deg)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Segment,
    Arc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub kind: TrackKind,
    pub start: Point,
    pub end: Point,
    pub mid: Option<Point>,
    pub layer: String,
    pub width_mm: f64,
    pub net: Option<String>,
    /// Sampled centre line: two points for a segment, an arc polyline for arcs.
    pub points: Vec<Point>,
    pub length_mm: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViaKind {
    Through,
    Blind,
    Micro,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Via {
    pub position: Point,
    pub diameter_mm: f64,
    pub drill_mm: f64,
    pub start_layer: String,
    pub end_layer: String,
    pub kind: ViaKind,
    pub net: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilledPolygon {
    pub layer: String,
    pub points: Vec<Point>,
    pub island: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Zone {
    pub net: Option<String>,
    pub name: Option<String>,
    pub layers: Vec<String>,
    pub priority: i32,
    /// Whether the file requested filled copper for this zone. A zone can be
    /// filled on one layer and not another; `filled` contains the actual fill
    /// polygons and is authoritative for rendering.
    pub fill_enabled: bool,
    /// Zone outline in board coordinates.
    pub outline: Vec<Vec<Point>>,
    /// Actual filled copper polygons from the KiCad file. A zone outline is not
    /// equivalent to its fill: thermal reliefs, clearances and islands matter.
    pub filled: Vec<FilledPolygon>,
}

/// A render-oriented graphic primitive. Arcs and circles are already sampled.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Graphic {
    pub layer: String,
    pub width_mm: f64,
    pub filled: bool,
    pub closed: bool,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutlineSource {
    EdgeCuts,
    BoundingBoxFallback,
    None,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BoardOutline {
    /// Closed loops derived from `Edge.Cuts`. The first loop is not guaranteed to
    /// be the outer boundary; consumers classify loops by containment and area.
    pub loops: Vec<Vec<Point>>,
    /// Edge chains that could not be closed. They are displayed in 2D for
    /// diagnosis but are not valid board boundaries for 3D or solvers.
    pub open_chains: Vec<Vec<Point>>,
    pub bounds: Option<crate::geometry::Rect>,
    /// True when at least one closed edge loop was reconstructed.
    pub closed: bool,
    pub source: Option<OutlineSource>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetSummary {
    pub name: String,
    pub pads: usize,
    pub components: Vec<String>,
    pub track_segments: usize,
    pub track_length_mm: f64,
    pub vias: usize,
    pub zones: usize,
    pub copper_layers: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BoardStats {
    pub copper_layers: usize,
    pub footprints: usize,
    pub pads: usize,
    pub tracks: usize,
    pub track_length_mm: f64,
    pub vias: usize,
    pub zones: usize,
    pub filled_zone_polygons: usize,
    pub graphics: usize,
    pub nets: usize,
    pub footprints_with_3d_models: usize,
    pub footprints_with_pads: usize,
    pub pads_without_net: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Board {
    pub source: BoardSource,
    pub thickness_mm: f64,
    pub layers: Vec<Layer>,
    /// Copper layers in physical top-to-bottom order.
    pub copper_layers: Vec<String>,
    pub stackup: Vec<StackupLayer>,
    pub footprints: Vec<Footprint>,
    pub tracks: Vec<Track>,
    pub vias: Vec<Via>,
    pub zones: Vec<Zone>,
    /// Board-level graphic items (including `Edge.Cuts`).
    pub graphics: Vec<Graphic>,
    pub outline: BoardOutline,
    pub nets: BTreeMap<String, NetSummary>,
    pub findings: Vec<Finding>,
    pub stats: BoardStats,
}

impl Board {
    pub fn layer(&self, name: &str) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.name == name)
    }

    pub fn copper_index(&self, name: &str) -> Option<usize> {
        self.copper_layers.iter().position(|layer| layer == name)
    }

    pub fn top_copper(&self) -> Option<&str> {
        self.copper_layers.first().map(String::as_str)
    }

    pub fn bottom_copper(&self) -> Option<&str> {
        self.copper_layers.last().map(String::as_str)
    }

    pub fn bounds(&self) -> Option<crate::geometry::Rect> {
        self.outline.bounds.or_else(|| {
            let mut bounds: Option<crate::geometry::Rect> = None;
            for footprint in &self.footprints {
                if let Some(rect) = footprint.bounds {
                    bounds = Some(match bounds {
                        Some(existing) => existing.union(&rect),
                        None => rect,
                    });
                }
            }
            bounds
        })
    }

    /// Return all board geometry that contributes copper on `layer`.
    pub fn copper_usage_on_layer(&self, layer: &str) -> CopperUsage {
        let mut usage = CopperUsage::default();
        for footprint in &self.footprints {
            for pad in &footprint.pads {
                if pad.layers.iter().any(|name| name == layer) {
                    usage.pads += 1;
                }
            }
            for graphic in &footprint.graphics {
                if graphic.layer == layer && !graphic.points.is_empty() {
                    usage.graphics += 1;
                }
            }
        }
        usage.tracks = self
            .tracks
            .iter()
            .filter(|track| track.layer == layer)
            .count();
        usage.vias = self
            .vias
            .iter()
            .filter(|via| via_uses_layer(self, via, layer))
            .count();
        usage.zone_fills = self
            .zones
            .iter()
            .flat_map(|zone| zone.filled.iter())
            .filter(|fill| fill.layer == layer)
            .count();
        usage.track_length_mm = self
            .tracks
            .iter()
            .filter(|track| track.layer == layer)
            .map(|track| track.length_mm)
            .sum::<f64>()
            + 0.0;
        usage
    }

    pub fn rebuild_derived(&mut self) {
        self.rebuild_net_summary();
        self.rebuild_stats();
    }

    fn rebuild_net_summary(&mut self) {
        let mut nets: BTreeMap<String, NetSummary> = BTreeMap::new();

        for footprint in &self.footprints {
            for pad in &footprint.pads {
                let Some(net) = pad.net.as_deref().filter(|name| !name.is_empty()) else {
                    continue;
                };
                let summary = net_entry(&mut nets, net);
                summary.pads += 1;
                if !summary
                    .components
                    .iter()
                    .any(|reference| reference == &footprint.reference)
                {
                    summary.components.push(footprint.reference.clone());
                }
                for layer in &pad.layers {
                    if self.copper_layers.iter().any(|name| name == layer)
                        && !summary.copper_layers.iter().any(|name| name == layer)
                    {
                        summary.copper_layers.push(layer.clone());
                    }
                }
            }
        }

        for track in &self.tracks {
            let Some(net) = track.net.as_deref().filter(|name| !name.is_empty()) else {
                continue;
            };
            let summary = net_entry(&mut nets, net);
            summary.track_segments += 1;
            summary.track_length_mm += track.length_mm;
            if !summary
                .copper_layers
                .iter()
                .any(|name| name == &track.layer)
            {
                summary.copper_layers.push(track.layer.clone());
            }
        }

        for via in &self.vias {
            let Some(net) = via.net.as_deref().filter(|name| !name.is_empty()) else {
                continue;
            };
            let summary = net_entry(&mut nets, net);
            summary.vias += 1;
        }

        for zone in &self.zones {
            let Some(net) = zone.net.as_deref().filter(|name| !name.is_empty()) else {
                continue;
            };
            let summary = net_entry(&mut nets, net);
            summary.zones += 1;
            for layer in zone
                .layers
                .iter()
                .chain(zone.filled.iter().map(|fill| &fill.layer))
            {
                if self.copper_layers.iter().any(|name| name == layer)
                    && !summary.copper_layers.iter().any(|name| name == layer)
                {
                    summary.copper_layers.push(layer.clone());
                }
            }
        }

        for summary in nets.values_mut() {
            summary.components.sort();
            let layer_order = &self.copper_layers;
            summary.copper_layers.sort_by_key(|name| {
                layer_order
                    .iter()
                    .position(|candidate| candidate == name)
                    .unwrap_or(usize::MAX)
            });
        }
        self.nets = nets;
    }

    fn rebuild_stats(&mut self) {
        let mut stats = BoardStats {
            copper_layers: self.copper_layers.len(),
            footprints: self.footprints.len(),
            tracks: self.tracks.len(),
            track_length_mm: self.tracks.iter().map(|track| track.length_mm).sum::<f64>() + 0.0,
            vias: self.vias.len(),
            zones: self.zones.len(),
            filled_zone_polygons: self.zones.iter().map(|zone| zone.filled.len()).sum(),
            graphics: self.graphics.len(),
            nets: self.nets.len(),
            ..Default::default()
        };
        for footprint in &self.footprints {
            stats.pads += footprint.pads.len();
            if !footprint.models.is_empty() {
                stats.footprints_with_3d_models += 1;
            }
            if !footprint.pads.is_empty() {
                stats.footprints_with_pads += 1;
            }
            stats.pads_without_net += footprint
                .pads
                .iter()
                .filter(|pad| pad.net.as_deref().is_none_or(str::is_empty))
                .count();
        }
        self.stats = stats;
    }
}

fn net_entry<'a>(nets: &'a mut BTreeMap<String, NetSummary>, name: &str) -> &'a mut NetSummary {
    nets.entry(name.to_owned()).or_insert_with(|| NetSummary {
        name: name.to_owned(),
        ..Default::default()
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CopperUsage {
    pub pads: usize,
    pub tracks: usize,
    pub vias: usize,
    pub zone_fills: usize,
    pub graphics: usize,
    pub track_length_mm: f64,
}

pub fn via_uses_layer(board: &Board, via: &Via, layer: &str) -> bool {
    match via.kind {
        ViaKind::Through => board.copper_layers.iter().any(|name| name == layer),
        _ => {
            let Some(start) = board.copper_index(&via.start_layer) else {
                return false;
            };
            let Some(end) = board.copper_index(&via.end_layer) else {
                return false;
            };
            let Some(index) = board.copper_index(layer) else {
                return false;
            };
            let low = start.min(end);
            let high = start.max(end);
            (low..=high).contains(&index)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::ItemRef;

    #[test]
    fn net_description_ignores_unconnected_copper() {
        let mut board = Board {
            source: BoardSource {
                path: PathBuf::from("test.kicad_pcb"),
                format_version: None,
                generator: None,
                generator_version: None,
            },
            thickness_mm: 1.6,
            layers: vec![],
            copper_layers: vec!["F.Cu".to_owned(), "B.Cu".to_owned()],
            stackup: vec![],
            footprints: vec![],
            tracks: vec![],
            vias: vec![],
            zones: vec![],
            graphics: vec![],
            outline: BoardOutline::default(),
            nets: BTreeMap::new(),
            findings: vec![Finding::error("X", "x", "x", ItemRef::Board)],
            stats: BoardStats::default(),
        };
        board.rebuild_derived();
        assert!(board.nets.is_empty());
        assert_eq!(board.stats.nets, 0);
    }
}
