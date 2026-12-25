//! Steady-state DC current distribution in PCB copper.
//!
//! The model builds one resistive sheet per copper layer from the selected
//! net's actual tracks, pads, filled zones and vias, couples layers through
//! plated barrels, applies explicit current injections at selected terminal
//! pads, and solves the resulting sparse Laplacian for node voltages. It then
//! reports current density, voltage drop and copper loss.
//!
//! This is a DC, sheet-current model. It does not model skin/proximity effect,
//! dielectric loss, solder/component-lead resistance, contact resistance,
//! temperature-dependent conductivity or transient switching currents. Holes
//! are not removed from the in-plane pad/via copper in this version; vertical
//! barrel resistance uses the plated annulus.

use std::collections::HashSet;

use circuitscope_core::board::via_uses_layer;
use circuitscope_core::geometry::{distance_to_segment, point_in_polygon, polygon_bounds};
use circuitscope_core::pad_geometry::pad_outline;
use circuitscope_core::{Board, Pad, PadKind, Point, Rect, StackupKind, ViaKind};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SUBSAMPLES: usize = 4;
const SAMPLE_COUNT: usize = SUBSAMPLES * SUBSAMPLES;
const MAX_GRID_CELLS: usize = 250_000;
const MAX_NODES: usize = 600_000;
const DEFAULT_COPPER_CONDUCTIVITY_S_M: f64 = 5.8e7;
const DEFAULT_VIA_PLATING_MM: f64 = 0.025;
const DEFAULT_FALLBACK_COPPER_THICKNESS_MM: f64 = 0.035;
const CG_TOLERANCE: f64 = 1.0e-9;
const CG_MAX_ITERATIONS: usize = 30_000;
const CURRENT_BALANCE_RELATIVE_TOLERANCE: f64 = 1.0e-6;

#[derive(Debug, Error, Clone)]
pub enum CurrentError {
    #[error("current-distribution grid must be finite and greater than zero")]
    InvalidGrid,
    #[error("copper conductivity must be finite and greater than zero")]
    InvalidConductivity,
    #[error("via plating thickness must be finite and greater than zero")]
    InvalidPlating,
    #[error("fallback copper thickness must be finite and greater than zero")]
    InvalidFallbackThickness,
    #[error("the selected net `{0}` was not found in the imported board")]
    NetNotFound(String),
    #[error("the selected net has no modeled copper inside the board outline")]
    NoNetCopper,
    #[error("at least two current terminals are required")]
    NoTerminals,
    #[error("terminal `{reference}` pad `{pad}` was not found on net `{net}`")]
    TerminalNotFound {
        reference: String,
        pad: String,
        net: String,
    },
    #[error(
        "terminal `{reference}` matches multiple pads on net `{net}` ({pads}); specify the pad number"
    )]
    AmbiguousTerminal {
        reference: String,
        net: String,
        pads: String,
    },
    #[error("terminal `{reference}` pad `{pad}` has no modeled copper layer")]
    TerminalLayerMissing { reference: String, pad: String },
    #[error("terminal `{reference}` pad `{pad}` is outside the board grid")]
    TerminalOutsideGrid { reference: String, pad: String },
    #[error("terminal `{reference}` pad `{pad}` has no modeled copper at its injection cell")]
    TerminalCopperMissing { reference: String, pad: String },
    #[error("terminal current for `{reference}` pad `{pad}` must be finite and non-zero")]
    InvalidTerminalCurrent { reference: String, pad: String },
    #[error("terminal currents must sum to zero; they sum to {sum_a:.6} A")]
    UnbalancedTerminals { sum_a: f64 },
    #[error("at least one terminal must inject current and one must withdraw current")]
    NoCurrentDirection,
    #[error("all terminals resolve to the same copper node")]
    DegenerateTerminals,
    #[error("current terminals are not connected by modeled copper: {terminals}")]
    DisconnectedTerminals { terminals: String },
    #[error("the board has no closed Edge.Cuts outline")]
    MissingOutline,
    #[error("the imported board has no copper layers")]
    NoCopperLayers,
    #[error("the imported board has no valid thickness")]
    MissingThickness,
    #[error(
        "total copper thickness ({copper:.3} mm) is not smaller than the board thickness ({board:.3} mm)"
    )]
    InvalidStackup { copper: f64, board: f64 },
    #[error("a {grid_mm:.2} mm grid would create {cells} cells; limit is {limit}")]
    TooManyCells {
        cells: usize,
        grid_mm: f64,
        limit: usize,
    },
    #[error("the current network would create {nodes} nodes; limit is {limit}")]
    TooManyNodes { nodes: usize, limit: usize },
    #[error("selected-net via/pad vertical link references an unknown copper layer `{0}`")]
    UnknownLayer(String),
    #[error(
        "selected-net via/pad vertical link has no modeled copper node on layer `{layer}` at ({x:.3}, {y:.3}) mm"
    )]
    MissingVerticalCopper { layer: String, x: f64, y: f64 },
    #[error("selected-net vertical link has a non-positive barrel length")]
    InvalidBarrelLength,
    #[error("selected-net vertical link has a non-positive barrel copper area")]
    InvalidBarrelArea,
    #[error("selected-net via/pad at ({x:.3}, {y:.3}) mm is outside the board grid")]
    VerticalOutsideGrid { x: f64, y: f64 },
    #[error(
        "current solver did not converge after {iterations} iterations (relative residual {relative_residual:.3e})"
    )]
    NotConverged {
        iterations: usize,
        relative_residual: f64,
    },
    #[error("internal current-solver error: {0}")]
    Internal(String),
}

/// User-editable DC current-distribution inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurrentSettings {
    /// Finite-volume cell size in millimetres.
    pub grid_mm: f64,
    /// Copper conductivity in S/m.
    pub copper_conductivity_s_m: f64,
    /// Plating thickness used for via and plated-through-hole barrels, in mm.
    pub via_plating_mm: f64,
    /// Copper thickness used when a stackup copper layer has no thickness.
    pub fallback_copper_thickness_mm: f64,
}

impl Default for CurrentSettings {
    fn default() -> Self {
        Self {
            grid_mm: 0.5,
            copper_conductivity_s_m: DEFAULT_COPPER_CONDUCTIVITY_S_M,
            via_plating_mm: DEFAULT_VIA_PLATING_MM,
            fallback_copper_thickness_mm: DEFAULT_FALLBACK_COPPER_THICKNESS_MM,
        }
    }
}

impl CurrentSettings {
    pub fn validate(&self) -> Result<(), CurrentError> {
        if !self.grid_mm.is_finite() || self.grid_mm <= 0.0 {
            return Err(CurrentError::InvalidGrid);
        }
        if !self.copper_conductivity_s_m.is_finite() || self.copper_conductivity_s_m <= 0.0 {
            return Err(CurrentError::InvalidConductivity);
        }
        if !self.via_plating_mm.is_finite() || self.via_plating_mm <= 0.0 {
            return Err(CurrentError::InvalidPlating);
        }
        if !self.fallback_copper_thickness_mm.is_finite()
            || self.fallback_copper_thickness_mm <= 0.0
        {
            return Err(CurrentError::InvalidFallbackThickness);
        }
        Ok(())
    }

    pub fn assumptions(&self) -> Vec<String> {
        vec![
            format!(
                "DC sheet-current finite-volume model; copper conductivity fixed at {:.3e} S/m (no temperature dependence).",
                self.copper_conductivity_s_m
            ),
            format!(
                "Only copper assigned to the selected net is modeled (tracks, pads, filled zones, vias); netless copper graphics are excluded. Cell size {:.2} mm.",
                self.grid_mm
            ),
            "Current enters and leaves at selected terminal pad-center cells on each pad's topmost copper layer. Component pins, solder and contact resistance are not modeled."
                .to_owned(),
            format!(
                "Vertical via/pad barrels use {:.1} µm plating and copper-layer-center distances. Plated through-hole component pins are not included as additional conductors.",
                self.via_plating_mm * 1000.0
            ),
            "Drill holes are not removed from in-plane pad/via copper in this version; current density in those small regions is approximate."
                .to_owned(),
            "Steady-state DC only: no skin/proximity effect, dielectric loss, inductance, switching transients or thermal feedback."
                .to_owned(),
            "Copper islands not connected to any terminal carry no current and are excluded from the solve."
                .to_owned(),
        ]
    }
}

/// One current boundary condition, expressed as a component reference and pad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurrentTerminal {
    pub reference: String,
    pub pad: Option<String>,
    /// Positive injects current into the net; negative withdraws it.
    pub current_a: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurrentRequest {
    pub net: String,
    pub terminals: Vec<CurrentTerminal>,
    pub settings: CurrentSettings,
}

/// A selectable pad on the requested net.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurrentPadOption {
    pub reference: String,
    pub pad: String,
    pub footprint_index: usize,
    pub pad_index: usize,
    pub position_mm: Point,
    pub copper_layers: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CurrentAssessment {
    pub available: bool,
    pub blockers: Vec<String>,
    pub assumptions: Vec<String>,
    pub net: String,
    pub terminal_options: usize,
    pub terminal_count: usize,
    pub total_current_a: f64,
    pub estimated_cells: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrentTerminalResult {
    pub reference: String,
    pub pad: String,
    pub current_a: f64,
    pub voltage_v: f64,
    pub layer: String,
    pub position_mm: Point,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrentResult {
    pub net: String,
    pub settings: CurrentSettings,
    pub origin_mm: Point,
    pub cell_mm: f64,
    pub cols: usize,
    pub rows: usize,
    pub layers: Vec<String>,
    pub copper_thickness_mm: Vec<f64>,
    pub copper_fraction: Vec<Vec<f64>>,
    pub current_density_a_mm2: Vec<Vec<f64>>,
    pub copper_loss_w_per_cell: Vec<Vec<f64>>,
    pub layer_losses_w: Vec<f64>,
    pub vertical_loss_w: f64,
    pub copper_loss_w: f64,
    pub terminal_power_w: f64,
    pub power_balance_error_w: f64,
    pub total_current_a: f64,
    pub voltage_span_v: f64,
    pub two_terminal_voltage_drop_v: Option<f64>,
    pub equivalent_resistance_ohm: f64,
    pub two_terminal_resistance_ohm: Option<f64>,
    pub terminals: Vec<CurrentTerminalResult>,
    pub layer_max_density_a_mm2: Vec<f64>,
    pub layer_max_density_point_mm: Vec<Option<Point>>,
    pub max_density_a_mm2: f64,
    pub max_density_layer: Option<String>,
    pub max_density_point_mm: Option<Point>,
    pub max_vertical_density_a_mm2: f64,
    pub max_vertical_density_layer: Option<String>,
    pub max_vertical_density_point_mm: Option<Point>,
    pub iterations: usize,
    pub relative_residual: f64,
    pub active_nodes: usize,
    pub excluded_nodes: usize,
    pub excluded_components: usize,
    pub warnings: Vec<String>,
    pub assumptions: Vec<String>,
}

impl CurrentResult {
    pub fn layer_index(&self, layer: &str) -> Option<usize> {
        self.layers.iter().position(|name| name == layer)
    }

    pub fn current_density_at(&self, point: Point, layer: &str) -> Option<f64> {
        let layer = self.layer_index(layer)?;
        if point.x < self.origin_mm.x || point.y < self.origin_mm.y {
            return None;
        }
        let col = ((point.x - self.origin_mm.x) / self.cell_mm).floor() as isize;
        let row = ((point.y - self.origin_mm.y) / self.cell_mm).floor() as isize;
        if col < 0 || row < 0 || col as usize >= self.cols || row as usize >= self.rows {
            return None;
        }
        Some(self.current_density_a_mm2[layer][row as usize * self.cols + col as usize])
    }

    pub fn active_cell_count(&self) -> usize {
        self.copper_fraction
            .iter()
            .map(|layer| layer.iter().filter(|coverage| **coverage > 0.0).count())
            .sum()
    }
}

#[derive(Debug, Clone, Copy)]
struct Grid {
    origin: Point,
    cell_mm: f64,
    cols: usize,
    rows: usize,
}

impl Grid {
    fn cell_count(&self) -> usize {
        self.cols * self.rows
    }

    fn center(&self, col: usize, row: usize) -> Point {
        Point::new(
            self.origin.x + (col as f64 + 0.5) * self.cell_mm,
            self.origin.y + (row as f64 + 0.5) * self.cell_mm,
        )
    }

    fn cell_index(&self, point: Point) -> Option<usize> {
        if point.x < self.origin.x
            || point.y < self.origin.y
            || point.x >= self.origin.x + self.cols as f64 * self.cell_mm
            || point.y >= self.origin.y + self.rows as f64 * self.cell_mm
        {
            return None;
        }
        let col = ((point.x - self.origin.x) / self.cell_mm).floor() as usize;
        let row = ((point.y - self.origin.y) / self.cell_mm).floor() as usize;
        Some(row * self.cols + col)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EdgeKind {
    Horizontal,
    VerticalInPlane,
    Through,
}

#[derive(Debug, Clone, Copy)]
struct Edge {
    a: u32,
    b: u32,
    conductance: f64,
    kind: EdgeKind,
    vertical_area_mm2: f64,
}

#[derive(Debug, Clone)]
struct ResolvedTerminal {
    reference: String,
    pad: String,
    footprint_index: usize,
    pad_index: usize,
    layer_index: usize,
    current_a: f64,
}

#[derive(Debug, Clone)]
struct VerticalLink {
    cell: usize,
    layers: Vec<usize>,
    area_mm2: f64,
}

/// List the pads on a net that can be used as current terminals.
pub fn current_net_pads(board: &Board, net: &str) -> Vec<CurrentPadOption> {
    let mut pads = Vec::new();
    for (footprint_index, footprint) in board.footprints.iter().enumerate() {
        for (pad_index, pad) in footprint.pads.iter().enumerate() {
            if pad.net.as_deref() != Some(net) {
                continue;
            }
            let copper_layers = pad
                .layers
                .iter()
                .filter(|layer| board.copper_layers.iter().any(|copper| copper == *layer))
                .cloned()
                .collect::<Vec<_>>();
            if copper_layers.is_empty() {
                continue;
            }
            pads.push(CurrentPadOption {
                reference: footprint.reference.clone(),
                pad: pad.number.clone(),
                footprint_index,
                pad_index,
                position_mm: pad.position,
                copper_layers,
            });
        }
    }
    pads.sort_by(|a, b| {
        a.reference
            .to_ascii_uppercase()
            .cmp(&b.reference.to_ascii_uppercase())
            .then_with(|| a.pad.cmp(&b.pad))
    });
    pads
}

/// Cheap pre-flight checks for the current-distribution UI.
pub fn assess_current(board: &Board, request: &CurrentRequest) -> CurrentAssessment {
    let mut blockers = Vec::new();
    if let Err(error) = request.settings.validate() {
        blockers.push(error.to_string());
    }
    let mut total_current_a = 0.0;
    if request.net.trim().is_empty() {
        blockers.push("Choose a net to analyze.".to_owned());
    } else if !board.nets.contains_key(&request.net) {
        blockers.push(format!(
            "Net `{}` is not present in the imported board.",
            request.net
        ));
    }
    if request.terminals.len() < 2 {
        blockers.push("Provide at least one source and one sink terminal.".to_owned());
    }
    if let Err(error) = validate_terminal_currents(&request.terminals, &mut total_current_a) {
        blockers.push(error.to_string());
    }
    if let Err(error) = resolve_terminals(board, &request.net, &request.terminals) {
        blockers.push(error.to_string());
    }
    if board.outline.loops.is_empty() || board.outline.bounds.is_none() {
        blockers.push("A closed Edge.Cuts outline is required.".to_owned());
    }
    if board.thickness_mm <= 0.0 || !board.thickness_mm.is_finite() {
        blockers.push("The board needs a valid thickness.".to_owned());
    }
    if board.copper_layers.is_empty() {
        blockers.push("The imported board has no copper layers.".to_owned());
    }
    let options = if request.net.trim().is_empty() {
        0
    } else {
        current_net_pads(board, &request.net).len()
    };
    if !request.net.trim().is_empty() && options < 2 {
        blockers.push(format!(
            "Net `{}` has fewer than two pads with copper.",
            request.net
        ));
    }
    let estimated_cells = board
        .outline
        .bounds
        .and_then(|bounds| grid_cell_count(bounds, request.settings.grid_mm));
    if let Some(cells) = estimated_cells {
        if cells > MAX_GRID_CELLS {
            blockers.push(format!(
                "A {:.2} mm grid would create {cells} cells; choose a coarser grid (limit {MAX_GRID_CELLS}).",
                request.settings.grid_mm
            ));
        }
        if cells.saturating_mul(board.copper_layers.len()) > MAX_NODES {
            blockers.push(format!(
                "A {:.2} mm grid could create {} copper nodes across {} layers; choose a coarser grid (limit {MAX_NODES}).",
                request.settings.grid_mm,
                cells.saturating_mul(board.copper_layers.len()),
                board.copper_layers.len()
            ));
        }
    }
    CurrentAssessment {
        available: blockers.is_empty(),
        blockers,
        assumptions: request.settings.assumptions(),
        net: request.net.clone(),
        terminal_options: options,
        terminal_count: request.terminals.len(),
        total_current_a,
        estimated_cells,
    }
}

fn validate_terminal_currents(
    terminals: &[CurrentTerminal],
    total_current_a: &mut f64,
) -> Result<(), CurrentError> {
    if terminals.len() < 2 {
        return Err(CurrentError::NoTerminals);
    }
    let mut sum = 0.0;
    let mut positive = 0.0;
    let mut negative = 0.0;
    for terminal in terminals {
        if !terminal.current_a.is_finite() || terminal.current_a == 0.0 {
            return Err(CurrentError::InvalidTerminalCurrent {
                reference: terminal.reference.clone(),
                pad: terminal
                    .pad
                    .clone()
                    .unwrap_or_else(|| "(unspecified)".to_owned()),
            });
        }
        sum += terminal.current_a;
        if terminal.current_a > 0.0 {
            positive += terminal.current_a;
        } else {
            negative += terminal.current_a;
        }
    }
    if positive == 0.0 || negative == 0.0 {
        return Err(CurrentError::NoCurrentDirection);
    }
    let absolute = positive + negative.abs();
    if sum.abs() > (absolute * CURRENT_BALANCE_RELATIVE_TOLERANCE).max(1.0e-12) {
        return Err(CurrentError::UnbalancedTerminals { sum_a: sum });
    }
    *total_current_a = positive;
    Ok(())
}

fn resolve_terminals(
    board: &Board,
    net: &str,
    terminals: &[CurrentTerminal],
) -> Result<Vec<ResolvedTerminal>, CurrentError> {
    let mut resolved = Vec::with_capacity(terminals.len());
    for terminal in terminals {
        let mut matches = Vec::new();
        for (footprint_index, footprint) in board.footprints.iter().enumerate() {
            if !footprint
                .reference
                .eq_ignore_ascii_case(terminal.reference.trim())
            {
                continue;
            }
            for (pad_index, pad) in footprint.pads.iter().enumerate() {
                if pad.net.as_deref() != Some(net) {
                    continue;
                }
                if let Some(requested_pad) = &terminal.pad
                    && pad.number != *requested_pad
                {
                    continue;
                }
                matches.push((footprint_index, pad_index));
            }
        }
        if matches.is_empty() {
            return Err(CurrentError::TerminalNotFound {
                reference: terminal.reference.clone(),
                pad: terminal
                    .pad
                    .clone()
                    .unwrap_or_else(|| "(unspecified)".to_owned()),
                net: net.to_owned(),
            });
        }
        if matches.len() > 1 {
            let mut pads = matches
                .iter()
                .map(|(footprint_index, pad_index)| {
                    format!(
                        "{}.{}",
                        board.footprints[*footprint_index].reference,
                        board.footprints[*footprint_index].pads[*pad_index].number
                    )
                })
                .collect::<Vec<_>>();
            pads.sort();
            pads.dedup();
            return Err(CurrentError::AmbiguousTerminal {
                reference: terminal.reference.clone(),
                net: net.to_owned(),
                pads: pads.join(", "),
            });
        }
        let (footprint_index, pad_index) = matches[0];
        let pad = &board.footprints[footprint_index].pads[pad_index];
        let layer_index = board
            .copper_layers
            .iter()
            .position(|layer| pad.layers.iter().any(|pad_layer| pad_layer == layer))
            .ok_or_else(|| CurrentError::TerminalLayerMissing {
                reference: terminal.reference.clone(),
                pad: pad.number.clone(),
            })?;
        resolved.push(ResolvedTerminal {
            reference: board.footprints[footprint_index].reference.clone(),
            pad: pad.number.clone(),
            footprint_index,
            pad_index,
            layer_index,
            current_a: terminal.current_a,
        });
    }
    Ok(resolved)
}

fn grid_cell_count(bounds: Rect, grid_mm: f64) -> Option<usize> {
    let cols = (bounds.width() / grid_mm).ceil().max(1.0);
    let rows = (bounds.height() / grid_mm).ceil().max(1.0);
    if !cols.is_finite()
        || !rows.is_finite()
        || cols > usize::MAX as f64
        || rows > usize::MAX as f64
    {
        return None;
    }
    (cols as usize).checked_mul(rows as usize)
}

fn grid_for(bounds: Rect, grid_mm: f64) -> Result<Grid, CurrentError> {
    let cells = grid_cell_count(bounds, grid_mm).ok_or(CurrentError::TooManyCells {
        cells: usize::MAX,
        grid_mm,
        limit: MAX_GRID_CELLS,
    })?;
    if cells > MAX_GRID_CELLS {
        return Err(CurrentError::TooManyCells {
            cells,
            grid_mm,
            limit: MAX_GRID_CELLS,
        });
    }
    let cols = (bounds.width() / grid_mm).ceil().max(1.0) as usize;
    let rows = (bounds.height() / grid_mm).ceil().max(1.0) as usize;
    Ok(Grid {
        origin: bounds.min,
        cell_mm: grid_mm,
        cols,
        rows,
    })
}

fn active_cells(board: &Board, grid: &Grid) -> Vec<bool> {
    let mut active = vec![false; grid.cell_count()];
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            let point = grid.center(col, row);
            active[row * grid.cols + col] = board
                .outline
                .loops
                .iter()
                .filter(|polygon| point_in_polygon(point, polygon))
                .count()
                % 2
                == 1;
        }
    }
    active
}

fn copper_layer_thickness_mm(
    board: &Board,
    settings: &CurrentSettings,
    warnings: &mut Vec<String>,
) -> Result<Vec<f64>, CurrentError> {
    let mut thicknesses = Vec::with_capacity(board.copper_layers.len());
    let mut missing = Vec::new();
    for layer_name in &board.copper_layers {
        let thickness = board
            .stackup
            .iter()
            .find(|layer| matches!(layer.kind, StackupKind::Copper) && layer.name == *layer_name)
            .and_then(|layer| layer.thickness_mm)
            .filter(|thickness| thickness.is_finite() && *thickness > 0.0);
        match thickness {
            Some(thickness) => thicknesses.push(thickness),
            None => {
                missing.push(layer_name.clone());
                thicknesses.push(settings.fallback_copper_thickness_mm);
            }
        }
    }
    if !missing.is_empty() {
        warnings.push(format!(
            "Copper thickness missing for {}; used the fallback {:.3} mm.",
            missing.join(", "),
            settings.fallback_copper_thickness_mm
        ));
    }
    if board.stackup.is_empty() {
        warnings.push(
            "No stackup was defined; copper thicknesses use the fallback and the imported board thickness."
                .to_owned(),
        );
    }
    let total: f64 = thicknesses.iter().sum();
    if total >= board.thickness_mm {
        return Err(CurrentError::InvalidStackup {
            copper: total,
            board: board.thickness_mm,
        });
    }
    Ok(thicknesses)
}

fn copper_layer_z_mm(board: &Board, thicknesses: &[f64], warnings: &mut Vec<String>) -> Vec<f64> {
    let n = board.copper_layers.len();
    if n <= 1 {
        return vec![0.0];
    }
    let mut centers = vec![f64::NAN; n];
    let mut z = 0.0;
    let mut valid = !board.stackup.is_empty();
    for stackup_layer in &board.stackup {
        match stackup_layer.kind {
            StackupKind::Copper => {
                let Some(index) = board.copper_index(&stackup_layer.name) else {
                    valid = false;
                    continue;
                };
                let thickness = stackup_layer
                    .thickness_mm
                    .filter(|thickness| thickness.is_finite() && *thickness > 0.0)
                    .unwrap_or(thicknesses[index]);
                centers[index] = z + thickness * 0.5;
                z += thickness;
            }
            StackupKind::Dielectric => {
                let Some(thickness) = stackup_layer
                    .thickness_mm
                    .filter(|thickness| thickness.is_finite() && *thickness > 0.0)
                else {
                    valid = false;
                    continue;
                };
                z += thickness;
            }
            _ => {}
        }
    }
    if valid
        && centers.iter().all(|center| center.is_finite())
        && centers.windows(2).all(|pair| pair[0] < pair[1])
    {
        return centers;
    }
    warnings.push(
        "Stackup copper/dielectric thickness data is incomplete; via/pad segment lengths use evenly spaced copper planes across the board thickness."
            .to_owned(),
    );
    (0..n)
        .map(|index| board.thickness_mm * index as f64 / (n - 1) as f64)
        .collect()
}

fn net_layer_coverage(
    board: &Board,
    net: &str,
    layer: &str,
    grid: &Grid,
    active: &[bool],
) -> Vec<f64> {
    let mut samples = vec![0u16; grid.cell_count()];
    for zone in &board.zones {
        if zone.net.as_deref() != Some(net) {
            continue;
        }
        for fill in &zone.filled {
            if fill.layer == layer && fill.points.len() >= 3 {
                rasterize_polygon(&fill.points, grid, active, &mut samples);
            }
        }
    }
    for footprint in &board.footprints {
        for pad in &footprint.pads {
            if pad.net.as_deref() == Some(net)
                && pad.layers.iter().any(|pad_layer| pad_layer == layer)
            {
                rasterize_pad(pad, grid, active, &mut samples);
            }
        }
    }
    for track in &board.tracks {
        if track.net.as_deref() == Some(net) && track.layer == layer && !track.points.is_empty() {
            rasterize_stroke(
                &track.points,
                track.width_mm,
                false,
                grid,
                active,
                &mut samples,
            );
        }
    }
    for via in &board.vias {
        if via.net.as_deref() == Some(net) && via_uses_layer(board, via, layer) {
            rasterize_circle(
                via.position,
                via.diameter_mm * 0.5,
                grid,
                active,
                &mut samples,
            );
        }
    }
    samples
        .iter()
        .map(|bits| bits.count_ones() as f64 / SAMPLE_COUNT as f64)
        .collect()
}

fn rasterize_pad(pad: &Pad, grid: &Grid, active: &[bool], samples: &mut [u16]) {
    if pad.kind == PadKind::NpThroughHole {
        return;
    }
    let outline = pad_outline(pad);
    if outline.len() >= 3 {
        rasterize_polygon(&outline, grid, active, samples);
    } else {
        rasterize_circle(
            pad.position,
            pad.size[0].min(pad.size[1]) * 0.5,
            grid,
            active,
            samples,
        );
    }
}

fn cell_range(bounds: Rect, grid: &Grid) -> Option<(usize, usize, usize, usize)> {
    if bounds.max.x < grid.origin.x
        || bounds.max.y < grid.origin.y
        || bounds.min.x > grid.origin.x + grid.cols as f64 * grid.cell_mm
        || bounds.min.y > grid.origin.y + grid.rows as f64 * grid.cell_mm
    {
        return None;
    }
    let col_start = ((bounds.min.x - grid.origin.x) / grid.cell_mm)
        .floor()
        .clamp(0.0, grid.cols as f64) as usize;
    let row_start = ((bounds.min.y - grid.origin.y) / grid.cell_mm)
        .floor()
        .clamp(0.0, grid.rows as f64) as usize;
    let col_end = ((bounds.max.x - grid.origin.x) / grid.cell_mm)
        .ceil()
        .clamp(0.0, grid.cols as f64) as usize;
    let row_end = ((bounds.max.y - grid.origin.y) / grid.cell_mm)
        .ceil()
        .clamp(0.0, grid.rows as f64) as usize;
    if col_start >= col_end || row_start >= row_end {
        return None;
    }
    Some((col_start, col_end, row_start, row_end))
}

fn sample_point(grid: &Grid, col: usize, row: usize, sx: usize, sy: usize) -> Point {
    Point::new(
        grid.origin.x + (col as f64 + (sx as f64 + 0.5) / SUBSAMPLES as f64) * grid.cell_mm,
        grid.origin.y + (row as f64 + (sy as f64 + 0.5) / SUBSAMPLES as f64) * grid.cell_mm,
    )
}

fn rasterize_polygon(polygon: &[Point], grid: &Grid, active: &[bool], samples: &mut [u16]) {
    let Some(bounds) = polygon_bounds(polygon) else {
        return;
    };
    let Some((col_start, col_end, row_start, row_end)) = cell_range(bounds, grid) else {
        return;
    };
    for row in row_start..row_end {
        for col in col_start..col_end {
            let index = row * grid.cols + col;
            if !active[index] {
                continue;
            }
            let mut bits = 0u16;
            for sy in 0..SUBSAMPLES {
                for sx in 0..SUBSAMPLES {
                    let point = sample_point(grid, col, row, sx, sy);
                    if point_in_polygon(point, polygon) {
                        bits |= 1u16 << (sy * SUBSAMPLES + sx);
                    }
                }
            }
            samples[index] |= bits;
        }
    }
}

fn rasterize_stroke(
    points: &[Point],
    width_mm: f64,
    closed: bool,
    grid: &Grid,
    active: &[bool],
    samples: &mut [u16],
) {
    if points.is_empty() || width_mm <= 0.0 {
        return;
    }
    let radius = width_mm * 0.5;
    let Some((col_start, col_end, row_start, row_end)) = polygon_bounds(points)
        .map(|bounds| bounds.expanded(radius))
        .and_then(|bounds| cell_range(bounds, grid))
    else {
        return;
    };
    let segment_count = if closed {
        points.len()
    } else {
        points.len().saturating_sub(1)
    };
    for row in row_start..row_end {
        for col in col_start..col_end {
            let index = row * grid.cols + col;
            if !active[index] {
                continue;
            }
            let mut bits = 0u16;
            for sy in 0..SUBSAMPLES {
                for sx in 0..SUBSAMPLES {
                    let point = sample_point(grid, col, row, sx, sy);
                    let inside = if segment_count == 0 {
                        points[0].distance(point) <= radius
                    } else {
                        (0..segment_count).any(|segment| {
                            let a = points[segment];
                            let b = if segment + 1 < points.len() {
                                points[segment + 1]
                            } else {
                                points[0]
                            };
                            distance_to_segment(point, a, b) <= radius
                        })
                    };
                    if inside {
                        bits |= 1u16 << (sy * SUBSAMPLES + sx);
                    }
                }
            }
            samples[index] |= bits;
        }
    }
}

fn rasterize_circle(
    center: Point,
    radius_mm: f64,
    grid: &Grid,
    active: &[bool],
    samples: &mut [u16],
) {
    if radius_mm <= 0.0 {
        return;
    }
    let bounds = Rect::from_points(
        Point::new(center.x - radius_mm, center.y - radius_mm),
        Point::new(center.x + radius_mm, center.y + radius_mm),
    );
    let Some((col_start, col_end, row_start, row_end)) = cell_range(bounds, grid) else {
        return;
    };
    let radius_sq = radius_mm * radius_mm;
    for row in row_start..row_end {
        for col in col_start..col_end {
            let index = row * grid.cols + col;
            if !active[index] {
                continue;
            }
            let mut bits = 0u16;
            for sy in 0..SUBSAMPLES {
                for sx in 0..SUBSAMPLES {
                    let point = sample_point(grid, col, row, sx, sy);
                    let dx = point.x - center.x;
                    let dy = point.y - center.y;
                    if dx * dx + dy * dy <= radius_sq {
                        bits |= 1u16 << (sy * SUBSAMPLES + sx);
                    }
                }
            }
            samples[index] |= bits;
        }
    }
}

/// Solve the steady-state DC current distribution for one net.
pub fn solve_current(
    board: &Board,
    request: &CurrentRequest,
) -> Result<CurrentResult, CurrentError> {
    request.settings.validate()?;
    if request.net.trim().is_empty() || !board.nets.contains_key(&request.net) {
        return Err(CurrentError::NetNotFound(request.net.clone()));
    }
    let bounds = board.outline.bounds.ok_or(CurrentError::MissingOutline)?;
    if board.outline.loops.is_empty() {
        return Err(CurrentError::MissingOutline);
    }
    if board.thickness_mm <= 0.0 || !board.thickness_mm.is_finite() {
        return Err(CurrentError::MissingThickness);
    }
    if board.copper_layers.is_empty() {
        return Err(CurrentError::NoCopperLayers);
    }
    let mut total_current_a = 0.0;
    validate_terminal_currents(&request.terminals, &mut total_current_a)?;
    let resolved = resolve_terminals(board, &request.net, &request.terminals)?;
    let layer_count = board.copper_layers.len();
    let grid = grid_for(bounds, request.settings.grid_mm)?;
    let active = active_cells(board, &grid);
    if !active.iter().any(|active| *active) {
        return Err(CurrentError::NoNetCopper);
    }
    let cells = grid.cell_count();
    let mut warnings = Vec::new();
    if !board.outline.open_chains.is_empty() {
        warnings.push(format!(
            "Edge.Cuts has {} open chain(s); current analysis used only the closed outline loops.",
            board.outline.open_chains.len()
        ));
    }
    if board
        .zones
        .iter()
        .any(|zone| zone.net.as_deref() == Some(request.net.as_str()) && zone.filled.is_empty())
    {
        warnings.push(
            "The selected net has zone outline(s) with no filled copper; those areas are not modeled."
                .to_owned(),
        );
    }
    let thicknesses = copper_layer_thickness_mm(board, &request.settings, &mut warnings)?;
    let conductivity = request.settings.copper_conductivity_s_m;

    let mut copper_fraction = Vec::with_capacity(layer_count);
    let mut node_map = vec![u32::MAX; layer_count * cells];
    let mut node_flat = Vec::new();
    for (layer_index, layer) in board.copper_layers.iter().enumerate() {
        let coverage = net_layer_coverage(board, &request.net, layer, &grid, &active);
        for cell in 0..cells {
            if active[cell] && coverage[cell] > 0.0 {
                if node_flat.len() >= MAX_NODES {
                    return Err(CurrentError::TooManyNodes {
                        nodes: node_flat.len() + 1,
                        limit: MAX_NODES,
                    });
                }
                let node = node_flat.len() as u32;
                node_map[layer_index * cells + cell] = node;
                node_flat.push(layer_index * cells + cell);
            }
        }
        copper_fraction.push(coverage);
    }
    if node_flat.is_empty() {
        return Err(CurrentError::NoNetCopper);
    }
    let node_count = node_flat.len();

    let mut sheet_conductance = vec![vec![0.0; cells]; layer_count];
    for layer_index in 0..layer_count {
        let thickness_m = thicknesses[layer_index] * 1.0e-3;
        for cell in 0..cells {
            let coverage = copper_fraction[layer_index][cell];
            if coverage > 0.0 {
                sheet_conductance[layer_index][cell] = conductivity * thickness_m * coverage;
            }
        }
    }

    let mut edges = Vec::new();
    for layer_index in 0..layer_count {
        for row in 0..grid.rows {
            for col in 0..grid.cols {
                let cell = row * grid.cols + col;
                let node_a = node_map[layer_index * cells + cell];
                if node_a == u32::MAX {
                    continue;
                }
                if col + 1 < grid.cols {
                    let right_cell = cell + 1;
                    let node_b = node_map[layer_index * cells + right_cell];
                    if node_b != u32::MAX {
                        let conductance = series_conductance(
                            sheet_conductance[layer_index][cell],
                            sheet_conductance[layer_index][right_cell],
                        );
                        if conductance > 0.0 {
                            edges.push(Edge {
                                a: node_a,
                                b: node_b,
                                conductance,
                                kind: EdgeKind::Horizontal,
                                vertical_area_mm2: 0.0,
                            });
                        }
                    }
                }
                if row + 1 < grid.rows {
                    let down_cell = cell + grid.cols;
                    let node_b = node_map[layer_index * cells + down_cell];
                    if node_b != u32::MAX {
                        let conductance = series_conductance(
                            sheet_conductance[layer_index][cell],
                            sheet_conductance[layer_index][down_cell],
                        );
                        if conductance > 0.0 {
                            edges.push(Edge {
                                a: node_a,
                                b: node_b,
                                conductance,
                                kind: EdgeKind::VerticalInPlane,
                                vertical_area_mm2: 0.0,
                            });
                        }
                    }
                }
            }
        }
    }

    let mut vertical_links = Vec::new();
    for via in &board.vias {
        if via.net.as_deref() != Some(request.net.as_str()) {
            continue;
        }
        let layers = if via.kind == ViaKind::Through {
            (0..layer_count).collect::<Vec<_>>()
        } else {
            let start = board
                .copper_index(&via.start_layer)
                .ok_or_else(|| CurrentError::UnknownLayer(via.start_layer.clone()))?;
            let end = board
                .copper_index(&via.end_layer)
                .ok_or_else(|| CurrentError::UnknownLayer(via.end_layer.clone()))?;
            let low = start.min(end);
            let high = start.max(end);
            (low..=high).collect::<Vec<_>>()
        };
        if layers.len() < 2 {
            continue;
        }
        let cell = grid
            .cell_index(via.position)
            .ok_or(CurrentError::VerticalOutsideGrid {
                x: via.position.x,
                y: via.position.y,
            })?;
        let area_mm2 =
            barrel_area_mm2(via.drill_mm, via.drill_mm, request.settings.via_plating_mm)?;
        vertical_links.push(VerticalLink {
            cell,
            layers,
            area_mm2,
        });
    }
    for footprint in &board.footprints {
        for pad in &footprint.pads {
            if pad.net.as_deref() != Some(request.net.as_str()) || !pad.plated {
                continue;
            }
            let Some(drill) = &pad.drill else {
                continue;
            };
            let layers = board
                .copper_layers
                .iter()
                .enumerate()
                .filter(|(_, layer)| pad.layers.iter().any(|pad_layer| pad_layer == *layer))
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            if layers.len() < 2 {
                continue;
            }
            let cell = grid
                .cell_index(pad.position)
                .ok_or(CurrentError::VerticalOutsideGrid {
                    x: pad.position.x,
                    y: pad.position.y,
                })?;
            let area_mm2 =
                barrel_area_mm2(drill.x_mm, drill.y_mm, request.settings.via_plating_mm)?;
            vertical_links.push(VerticalLink {
                cell,
                layers,
                area_mm2,
            });
        }
    }

    if !vertical_links.is_empty() {
        let z_mm = copper_layer_z_mm(board, &thicknesses, &mut warnings);
        for link in &vertical_links {
            for pair in link.layers.windows(2) {
                let top = pair[0];
                let bottom = pair[1];
                let node_top = node_map[top * cells + link.cell];
                let node_bottom = node_map[bottom * cells + link.cell];
                let point = grid.center(link.cell % grid.cols, link.cell / grid.cols);
                if node_top == u32::MAX {
                    return Err(CurrentError::MissingVerticalCopper {
                        layer: board.copper_layers[top].clone(),
                        x: point.x,
                        y: point.y,
                    });
                }
                if node_bottom == u32::MAX {
                    return Err(CurrentError::MissingVerticalCopper {
                        layer: board.copper_layers[bottom].clone(),
                        x: point.x,
                        y: point.y,
                    });
                }
                let length_mm = (z_mm[bottom] - z_mm[top]).abs();
                if length_mm <= 0.0 {
                    return Err(CurrentError::InvalidBarrelLength);
                }
                let area_m2 = link.area_mm2 * 1.0e-6;
                let length_m = length_mm * 1.0e-3;
                let conductance = conductivity * area_m2 / length_m;
                if !conductance.is_finite() || conductance <= 0.0 {
                    return Err(CurrentError::InvalidBarrelArea);
                }
                edges.push(Edge {
                    a: node_top,
                    b: node_bottom,
                    conductance,
                    kind: EdgeKind::Through,
                    vertical_area_mm2: link.area_mm2,
                });
            }
        }
    }

    let mut terminal_nodes = Vec::with_capacity(resolved.len());
    for terminal in &resolved {
        let pad = &board.footprints[terminal.footprint_index].pads[terminal.pad_index];
        let cell = grid
            .cell_index(pad.position)
            .ok_or(CurrentError::TerminalOutsideGrid {
                reference: terminal.reference.clone(),
                pad: terminal.pad.clone(),
            })?;
        let node = node_map[terminal.layer_index * cells + cell];
        if node == u32::MAX {
            return Err(CurrentError::TerminalCopperMissing {
                reference: terminal.reference.clone(),
                pad: terminal.pad.clone(),
            });
        }
        terminal_nodes.push(node as usize);
    }
    if terminal_nodes.iter().copied().collect::<HashSet<_>>().len() < 2 {
        return Err(CurrentError::DegenerateTerminals);
    }

    let mut dsu = Dsu::new(node_count);
    for edge in &edges {
        dsu.union(edge.a as usize, edge.b as usize);
    }
    let root = dsu.find(terminal_nodes[0]);
    let disconnected = resolved
        .iter()
        .zip(&terminal_nodes)
        .filter(|(_, node)| dsu.find(**node) != root)
        .map(|(terminal, _)| format!("{} pad {}", terminal.reference, terminal.pad))
        .collect::<Vec<_>>();
    if !disconnected.is_empty() {
        return Err(CurrentError::DisconnectedTerminals {
            terminals: disconnected.join(", "),
        });
    }
    let mut roots = HashSet::new();
    for node in 0..node_count {
        roots.insert(dsu.find(node));
    }
    let excluded_components = roots.len().saturating_sub(1);
    let mut map = vec![usize::MAX; node_count];
    let mut active_flat = Vec::new();
    for node in 0..node_count {
        if dsu.find(node) == root {
            map[node] = active_flat.len();
            active_flat.push(node_flat[node]);
        }
    }
    let active_nodes = active_flat.len();
    if active_nodes == 0 {
        return Err(CurrentError::Internal(
            "the terminal component contains no nodes".to_owned(),
        ));
    }
    let excluded_nodes = node_count - active_nodes;
    if excluded_nodes > 0 {
        warnings.push(format!(
            "{excluded_nodes} copper node(s) in {excluded_components} island(s) are not connected to the selected terminals and carry no current."
        ));
    }

    let mut rhs = vec![0.0; active_nodes];
    let mut reference = None;
    for (terminal, node) in resolved.iter().zip(&terminal_nodes) {
        let mapped = map[*node];
        if mapped == usize::MAX {
            return Err(CurrentError::DisconnectedTerminals {
                terminals: format!("{} pad {}", terminal.reference, terminal.pad),
            });
        }
        rhs[mapped] += terminal.current_a;
        if terminal.current_a < 0.0 && reference.is_none() {
            reference = Some(mapped);
        }
    }
    let reference = reference.ok_or(CurrentError::NoCurrentDirection)?;
    rhs[reference] = 0.0;

    let mut reduced_edges = Vec::with_capacity(edges.len());
    for edge in &edges {
        let a = map[edge.a as usize];
        let b = map[edge.b as usize];
        if a == usize::MAX || b == usize::MAX {
            continue;
        }
        reduced_edges.push(Edge {
            a: a as u32,
            b: b as u32,
            conductance: edge.conductance,
            kind: edge.kind,
            vertical_area_mm2: edge.vertical_area_mm2,
        });
    }

    let solution = solve_resistance_network(active_nodes, &reduced_edges, &rhs, reference)?;
    let voltages = &solution.voltages;
    let mut right = vec![0.0; active_nodes];
    let mut left = vec![0.0; active_nodes];
    let mut down = vec![0.0; active_nodes];
    let mut up = vec![0.0; active_nodes];
    let mut current_density = vec![vec![0.0; cells]; layer_count];
    let mut copper_loss_per_cell = vec![vec![0.0; cells]; layer_count];
    let mut layer_losses = vec![0.0; layer_count];
    let mut vertical_loss = 0.0;
    let mut total_loss = 0.0;
    let mut max_vertical_density = 0.0;
    let mut max_vertical_layer = None;
    let mut max_vertical_point = None;

    for edge in &reduced_edges {
        let a = edge.a as usize;
        let b = edge.b as usize;
        let voltage_drop = voltages[a] - voltages[b];
        let current = edge.conductance * voltage_drop;
        let loss = current * voltage_drop;
        total_loss += loss;
        let flat_a = active_flat[a];
        let flat_b = active_flat[b];
        let layer_a = flat_a / cells;
        let cell_a = flat_a % cells;
        let layer_b = flat_b / cells;
        let cell_b = flat_b % cells;
        copper_loss_per_cell[layer_a][cell_a] += loss * 0.5;
        copper_loss_per_cell[layer_b][cell_b] += loss * 0.5;
        match edge.kind {
            EdgeKind::Horizontal => {
                layer_losses[layer_a] += loss;
                right[a] += current;
                left[b] -= current;
            }
            EdgeKind::VerticalInPlane => {
                layer_losses[layer_a] += loss;
                down[a] += current;
                up[b] -= current;
            }
            EdgeKind::Through => {
                vertical_loss += loss;
                if edge.vertical_area_mm2 > 0.0 {
                    let density = current.abs() / edge.vertical_area_mm2;
                    if density > max_vertical_density {
                        max_vertical_density = density;
                        max_vertical_layer = Some(board.copper_layers[layer_a].clone());
                        max_vertical_point =
                            Some(grid.center(cell_a % grid.cols, cell_a / grid.cols));
                    }
                }
            }
        }
    }

    let cell_m = grid.cell_mm * 1.0e-3;
    let mut layer_max_density = vec![0.0; layer_count];
    let mut layer_max_point = vec![None; layer_count];
    let mut max_density = 0.0;
    let mut max_density_layer = None;
    let mut max_density_point = None;
    for (node, flat) in active_flat.iter().enumerate() {
        let layer = *flat / cells;
        let cell = *flat % cells;
        let coverage = copper_fraction[layer][cell];
        if coverage <= 0.0 {
            continue;
        }
        let thickness_m = thicknesses[layer] * 1.0e-3 * coverage;
        if thickness_m <= 0.0 {
            continue;
        }
        let kx = (right[node] - left[node]) / (2.0 * cell_m);
        let ky = (down[node] - up[node]) / (2.0 * cell_m);
        let density = (kx * kx + ky * ky).sqrt() / thickness_m * 1.0e-6;
        current_density[layer][cell] = density;
        let point = grid.center(cell % grid.cols, cell / grid.cols);
        if density > layer_max_density[layer] {
            layer_max_density[layer] = density;
            layer_max_point[layer] = Some(point);
        }
        if density > max_density {
            max_density = density;
            max_density_layer = Some(board.copper_layers[layer].clone());
            max_density_point = Some(point);
        }
    }

    let mut terminal_results = Vec::with_capacity(resolved.len());
    let mut terminal_power = 0.0;
    let mut terminal_voltage_min = f64::INFINITY;
    let mut terminal_voltage_max = f64::NEG_INFINITY;
    for (terminal, node) in resolved.iter().zip(&terminal_nodes) {
        let mapped = map[*node];
        let voltage = voltages[mapped];
        terminal_power += terminal.current_a * voltage;
        terminal_voltage_min = terminal_voltage_min.min(voltage);
        terminal_voltage_max = terminal_voltage_max.max(voltage);
        terminal_results.push(CurrentTerminalResult {
            reference: terminal.reference.clone(),
            pad: terminal.pad.clone(),
            current_a: terminal.current_a,
            voltage_v: voltage,
            layer: board.copper_layers[terminal.layer_index].clone(),
            position_mm: board.footprints[terminal.footprint_index].pads[terminal.pad_index]
                .position,
        });
    }
    let voltage_span = terminal_voltage_max - terminal_voltage_min;
    let equivalent_resistance = total_loss / (total_current_a * total_current_a);
    let (two_terminal_voltage_drop, two_terminal_resistance) = if terminal_results.len() == 2 {
        let positive = terminal_results
            .iter()
            .find(|terminal| terminal.current_a > 0.0);
        let negative = terminal_results
            .iter()
            .find(|terminal| terminal.current_a < 0.0);
        match (positive, negative) {
            (Some(positive), Some(negative)) => {
                let drop = (positive.voltage_v - negative.voltage_v).abs();
                (Some(drop), Some(drop / total_current_a))
            }
            _ => (None, None),
        }
    } else {
        (None, None)
    };

    let mut assumptions = request.settings.assumptions();
    if warnings
        .iter()
        .any(|warning| warning.contains("Copper thickness missing"))
    {
        assumptions.push(format!(
            "Missing stackup copper thickness used the fallback {:.0} µm.",
            request.settings.fallback_copper_thickness_mm * 1000.0
        ));
    }

    Ok(CurrentResult {
        net: request.net.clone(),
        settings: request.settings.clone(),
        origin_mm: grid.origin,
        cell_mm: grid.cell_mm,
        cols: grid.cols,
        rows: grid.rows,
        layers: board.copper_layers.clone(),
        copper_thickness_mm: thicknesses,
        copper_fraction,
        current_density_a_mm2: current_density,
        copper_loss_w_per_cell: copper_loss_per_cell,
        layer_losses_w: layer_losses,
        vertical_loss_w: vertical_loss,
        copper_loss_w: total_loss,
        terminal_power_w: terminal_power,
        power_balance_error_w: terminal_power - total_loss,
        total_current_a,
        voltage_span_v: voltage_span,
        two_terminal_voltage_drop_v: two_terminal_voltage_drop,
        equivalent_resistance_ohm: equivalent_resistance,
        two_terminal_resistance_ohm: two_terminal_resistance,
        terminals: terminal_results,
        layer_max_density_a_mm2: layer_max_density,
        layer_max_density_point_mm: layer_max_point,
        max_density_a_mm2: max_density,
        max_density_layer,
        max_density_point_mm: max_density_point,
        max_vertical_density_a_mm2: max_vertical_density,
        max_vertical_density_layer: max_vertical_layer,
        max_vertical_density_point_mm: max_vertical_point,
        iterations: solution.iterations,
        relative_residual: solution.relative_residual,
        active_nodes,
        excluded_nodes,
        excluded_components,
        warnings,
        assumptions,
    })
}

fn barrel_area_mm2(drill_x_mm: f64, drill_y_mm: f64, plating_mm: f64) -> Result<f64, CurrentError> {
    if !drill_x_mm.is_finite()
        || !drill_y_mm.is_finite()
        || drill_x_mm <= 0.0
        || drill_y_mm <= 0.0
        || plating_mm <= 0.0
    {
        return Err(CurrentError::InvalidBarrelArea);
    }
    let outer_x = drill_x_mm + 2.0 * plating_mm;
    let outer_y = drill_y_mm + 2.0 * plating_mm;
    let area = std::f64::consts::FRAC_PI_4 * (outer_x * outer_y - drill_x_mm * drill_y_mm);
    if !area.is_finite() || area <= 0.0 {
        return Err(CurrentError::InvalidBarrelArea);
    }
    Ok(area)
}

fn series_conductance(a: f64, b: f64) -> f64 {
    if a <= 0.0 || b <= 0.0 {
        0.0
    } else {
        2.0 * a * b / (a + b)
    }
}

#[derive(Debug, Clone)]
struct NetworkSolution {
    voltages: Vec<f64>,
    iterations: usize,
    relative_residual: f64,
}

fn solve_resistance_network(
    node_count: usize,
    edges: &[Edge],
    rhs: &[f64],
    reference: usize,
) -> Result<NetworkSolution, CurrentError> {
    if rhs.len() != node_count || reference >= node_count {
        return Err(CurrentError::Internal(
            "resistance-network arrays have inconsistent lengths".to_owned(),
        ));
    }
    let mut diagonal = vec![0.0; node_count];
    for edge in edges {
        let a = edge.a as usize;
        let b = edge.b as usize;
        if a >= node_count || b >= node_count {
            return Err(CurrentError::Internal(
                "resistance-network edge references an unknown node".to_owned(),
            ));
        }
        diagonal[a] += edge.conductance;
        diagonal[b] += edge.conductance;
    }
    for (index, value) in diagonal.iter().enumerate() {
        if index != reference && (!value.is_finite() || *value <= 0.0) {
            return Err(CurrentError::Internal(
                "an active current-network node has no conductance".to_owned(),
            ));
        }
    }

    let mut voltages = vec![0.0; node_count];
    let mut residual = rhs.to_vec();
    residual[reference] = 0.0;
    let rhs_norm = dot(&residual, &residual).sqrt();
    if !rhs_norm.is_finite() || rhs_norm <= f64::MIN_POSITIVE {
        return Err(CurrentError::Internal(
            "the current network has no non-zero terminal injection".to_owned(),
        ));
    }
    let mut preconditioned = vec![0.0; node_count];
    for index in 0..node_count {
        if index != reference {
            preconditioned[index] = residual[index] / diagonal[index];
        }
    }
    let mut direction = preconditioned.clone();
    if reference < direction.len() {
        direction[reference] = 0.0;
    }
    let mut rz = dot(&residual, &preconditioned);
    let mut product = vec![0.0; node_count];
    let mut iterations = 0;
    let mut relative_residual = 1.0;

    for iteration in 1..=CG_MAX_ITERATIONS {
        iterations = iteration;
        product.fill(0.0);
        for edge in edges {
            let a = edge.a as usize;
            let b = edge.b as usize;
            let current = edge.conductance * (direction[a] - direction[b]);
            product[a] += current;
            product[b] -= current;
        }
        let direction_product = dot(&direction, &product);
        if !direction_product.is_finite() || direction_product <= 0.0 {
            return Err(CurrentError::Internal(
                "current CG encountered a non-positive search direction".to_owned(),
            ));
        }
        let alpha = rz / direction_product;
        for index in 0..node_count {
            voltages[index] += alpha * direction[index];
            residual[index] -= alpha * product[index];
        }
        residual[reference] = 0.0;
        relative_residual = dot(&residual, &residual).sqrt() / rhs_norm;
        if relative_residual <= CG_TOLERANCE {
            break;
        }
        for index in 0..node_count {
            preconditioned[index] = if index == reference {
                0.0
            } else {
                residual[index] / diagonal[index]
            };
        }
        let rz_new = dot(&residual, &preconditioned);
        if !rz_new.is_finite() || rz_new <= 0.0 {
            return Err(CurrentError::Internal(
                "current CG produced an invalid residual".to_owned(),
            ));
        }
        let beta = rz_new / rz;
        for index in 0..node_count {
            direction[index] = preconditioned[index] + beta * direction[index];
        }
        direction[reference] = 0.0;
        rz = rz_new;
    }
    if relative_residual > CG_TOLERANCE {
        return Err(CurrentError::NotConverged {
            iterations,
            relative_residual,
        });
    }
    if voltages.iter().any(|voltage| !voltage.is_finite()) {
        return Err(CurrentError::Internal(
            "the current solution contains a non-finite voltage".to_owned(),
        ));
    }
    Ok(NetworkSolution {
        voltages,
        iterations,
        relative_residual,
    })
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

#[derive(Debug, Clone)]
struct Dsu {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl Dsu {
    fn new(size: usize) -> Self {
        Self {
            parent: (0..size).collect(),
            rank: vec![0; size],
        }
    }

    fn find(&mut self, node: usize) -> usize {
        let mut root = node;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        let mut current = node;
        while self.parent[current] != root {
            let next = self.parent[current];
            self.parent[current] = root;
            current = next;
        }
        root
    }

    fn union(&mut self, a: usize, b: usize) {
        let mut root_a = self.find(a);
        let mut root_b = self.find(b);
        if root_a == root_b {
            return;
        }
        if self.rank[root_a] < self.rank[root_b] {
            std::mem::swap(&mut root_a, &mut root_b);
        }
        self.parent[root_b] = root_a;
        if self.rank[root_a] == self.rank[root_b] {
            self.rank[root_a] += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use circuitscope_core::{Footprint, NetSummary, PadShape, Track, TrackKind, Via};

    use super::*;

    fn fixture_board() -> Board {
        circuitscope_kicad::import_project(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb"),
        )
        .unwrap()
        .board
    }

    fn synthetic_board() -> Board {
        let mut board = fixture_board();
        board.footprints.clear();
        board.tracks.clear();
        board.vias.clear();
        board.zones.clear();
        board.nets.clear();
        board
    }

    fn test_pad(number: &str, position: Point, layer: &str, net: &str, size: f64) -> Pad {
        Pad {
            number: number.to_owned(),
            kind: PadKind::Smd,
            shape: PadShape::Rect,
            position,
            size: [size, size],
            rotation_deg: 0.0,
            drill: None,
            layers: vec![layer.to_owned()],
            net: Some(net.to_owned()),
            roundrect_ratio: None,
            chamfer_ratio: None,
            bounds: Rect::from_center_size(position, size, size),
            plated: false,
        }
    }

    fn test_footprint(reference: &str, pad: Pad) -> Footprint {
        Footprint {
            library_id: "Test:Current".to_owned(),
            reference: reference.to_owned(),
            value: "CURRENT_TEST".to_owned(),
            position: pad.position,
            rotation_deg: 0.0,
            layer: pad
                .layers
                .first()
                .cloned()
                .unwrap_or_else(|| "F.Cu".to_owned()),
            is_back: pad.layers.iter().any(|layer| layer == "B.Cu"),
            description: String::new(),
            tags: Vec::new(),
            properties: BTreeMap::new(),
            sheet_path: None,
            sheet_name: None,
            sheet_file: None,
            attributes: Vec::new(),
            bounds: Some(pad.bounds),
            body_bounds: None,
            pads: vec![pad],
            graphics: Vec::new(),
            models: Vec::new(),
        }
    }

    fn register_net(board: &mut Board, net: &str, pads: usize) {
        board.nets.insert(
            net.to_owned(),
            NetSummary {
                name: net.to_owned(),
                pads,
                components: vec!["A".to_owned(), "B".to_owned()],
                track_segments: 0,
                track_length_mm: 0.0,
                vias: 0,
                zones: 0,
                copper_layers: board.copper_layers.clone(),
            },
        );
    }

    fn straight_trace_board() -> (Board, Point, Point) {
        let mut board = synthetic_board();
        let grid = 0.25;
        let origin = board.outline.bounds.unwrap().min;
        let start = Point::new(
            origin.x + (40.0 + 0.5) * grid,
            origin.y + (80.0 + 0.5) * grid,
        );
        let end = Point::new(
            origin.x + (120.0 + 0.5) * grid,
            origin.y + (80.0 + 0.5) * grid,
        );
        let source = test_pad("1", start, "F.Cu", "TEST", grid);
        let sink = test_pad("1", end, "F.Cu", "TEST", grid);
        board.footprints = vec![test_footprint("TP1", source), test_footprint("TP2", sink)];
        board.tracks.push(Track {
            kind: TrackKind::Segment,
            start,
            end,
            mid: None,
            layer: "F.Cu".to_owned(),
            width_mm: grid,
            net: Some("TEST".to_owned()),
            points: vec![start, end],
            length_mm: start.distance(end),
        });
        register_net(&mut board, "TEST", 2);
        (board, start, end)
    }

    fn straight_trace_request() -> CurrentRequest {
        CurrentRequest {
            net: "TEST".to_owned(),
            terminals: vec![
                CurrentTerminal {
                    reference: "TP1".to_owned(),
                    pad: Some("1".to_owned()),
                    current_a: 1.0,
                },
                CurrentTerminal {
                    reference: "TP2".to_owned(),
                    pad: Some("1".to_owned()),
                    current_a: -1.0,
                },
            ],
            settings: CurrentSettings {
                grid_mm: 0.25,
                ..CurrentSettings::default()
            },
        }
    }

    #[test]
    fn straight_trace_matches_analytic_resistance_loss_and_density() {
        let (board, start, end) = straight_trace_board();
        let request = straight_trace_request();
        let result = solve_current(&board, &request).unwrap();
        let sigma = request.settings.copper_conductivity_s_m;
        let thickness_m = 0.035 * 1.0e-3;
        let width_m = 0.25 * 1.0e-3;
        let length_m = 20.0 * 1.0e-3;
        let expected_resistance = length_m / (sigma * width_m * thickness_m);
        let expected_density = 1.0 / (width_m * thickness_m) * 1.0e-6;
        let actual_resistance = result.two_terminal_resistance_ohm.unwrap();
        assert!(
            (actual_resistance - expected_resistance).abs() / expected_resistance < 1.0e-6,
            "{actual_resistance} vs {expected_resistance}"
        );
        assert!(
            (result.two_terminal_voltage_drop_v.unwrap() - expected_resistance).abs()
                / expected_resistance
                < 1.0e-6
        );
        assert!((result.copper_loss_w - expected_resistance).abs() / expected_resistance < 1.0e-6);
        assert!(result.power_balance_error_w.abs() < 1.0e-9);
        assert!(
            (result.max_density_a_mm2 - expected_density).abs() / expected_density < 1.0e-6,
            "{} vs {expected_density}",
            result.max_density_a_mm2
        );
        assert_eq!(result.max_density_layer.as_deref(), Some("F.Cu"));
        assert_eq!(result.layer_index("F.Cu"), Some(0));
        assert_eq!(result.layer_index("B.Cu"), Some(1));
        assert_eq!(result.active_nodes, 81);
        assert_eq!(result.excluded_nodes, 0);
        let midpoint = Point::new((start.x + end.x) * 0.5, start.y);
        assert!(
            (result.current_density_at(start, "F.Cu").unwrap() - expected_density * 0.5).abs()
                / expected_density
                < 1.0e-6
        );
        assert!(
            (result.current_density_at(midpoint, "F.Cu").unwrap() - expected_density).abs()
                / expected_density
                < 1.0e-6
        );
        assert!(result.layer_losses_w[0] > 0.0);
        assert_eq!(result.layer_losses_w[1], 0.0);
        assert_eq!(result.vertical_loss_w, 0.0);
    }

    #[test]
    fn through_via_matches_analytic_barrel_resistance_and_connects_layers() {
        let mut board = synthetic_board();
        let origin = board.outline.bounds.unwrap().min;
        let position = Point::new(
            origin.x + (80.0 + 0.5) * 0.25,
            origin.y + (80.0 + 0.5) * 0.25,
        );
        let top = test_pad("1", position, "F.Cu", "TEST", 0.25);
        let bottom = test_pad("1", position, "B.Cu", "TEST", 0.25);
        board.footprints = vec![test_footprint("F1", top), test_footprint("F2", bottom)];
        board.vias.push(Via {
            position,
            diameter_mm: 0.6,
            drill_mm: 0.3,
            start_layer: "F.Cu".to_owned(),
            end_layer: "B.Cu".to_owned(),
            kind: ViaKind::Through,
            net: Some("TEST".to_owned()),
        });
        register_net(&mut board, "TEST", 2);
        let request = CurrentRequest {
            net: "TEST".to_owned(),
            terminals: vec![
                CurrentTerminal {
                    reference: "F1".to_owned(),
                    pad: Some("1".to_owned()),
                    current_a: 1.0,
                },
                CurrentTerminal {
                    reference: "F2".to_owned(),
                    pad: Some("1".to_owned()),
                    current_a: -1.0,
                },
            ],
            settings: CurrentSettings {
                grid_mm: 0.25,
                via_plating_mm: 0.025,
                ..CurrentSettings::default()
            },
        };
        let result = solve_current(&board, &request).unwrap();
        let barrel_area =
            std::f64::consts::PI * ((0.3_f64 * 0.5 + 0.025).powi(2) - (0.3_f64 * 0.5).powi(2));
        let length_m = (0.035 + 1.51 + 0.035 * 0.5 - 0.035 * 0.5) * 1.0e-3;
        let sigma = request.settings.copper_conductivity_s_m;
        let expected_resistance = length_m / (sigma * barrel_area * 1.0e-6);
        let actual = result.two_terminal_resistance_ohm.unwrap();
        assert!(
            (actual - expected_resistance).abs() / expected_resistance < 1.0e-9,
            "{actual} vs {expected_resistance}"
        );
        assert!((result.vertical_loss_w - result.copper_loss_w).abs() < 1.0e-12);
        assert!(result.vertical_loss_w > 0.0);
        assert!(result.layer_losses_w.iter().sum::<f64>() < result.vertical_loss_w * 1.0e-8);
        assert!(result.max_density_a_mm2 < 1.0e-6);
        assert!(
            (result.max_vertical_density_a_mm2 - 1.0 / barrel_area).abs() / (1.0 / barrel_area)
                < 1.0e-9
        );
        assert!(result.power_balance_error_w.abs() < 1.0e-12);
        assert!(result.active_nodes > 2);
    }

    #[test]
    fn rejects_unbalanced_terminals() {
        let (board, _, _) = straight_trace_board();
        let mut request = straight_trace_request();
        request.terminals[1].current_a = -0.9;
        let error = solve_current(&board, &request).unwrap_err();
        assert!(matches!(error, CurrentError::UnbalancedTerminals { .. }));
    }

    #[test]
    fn reports_disconnected_terminals() {
        let mut board = synthetic_board();
        let origin = board.outline.bounds.unwrap().min;
        let position = Point::new(
            origin.x + (80.0 + 0.5) * 0.25,
            origin.y + (80.0 + 0.5) * 0.25,
        );
        let top = test_pad("1", position, "F.Cu", "TEST", 0.25);
        let bottom = test_pad("1", position, "B.Cu", "TEST", 0.25);
        board.footprints = vec![test_footprint("F1", top), test_footprint("F2", bottom)];
        register_net(&mut board, "TEST", 2);
        let request = CurrentRequest {
            net: "TEST".to_owned(),
            terminals: vec![
                CurrentTerminal {
                    reference: "F1".to_owned(),
                    pad: Some("1".to_owned()),
                    current_a: 1.0,
                },
                CurrentTerminal {
                    reference: "F2".to_owned(),
                    pad: Some("1".to_owned()),
                    current_a: -1.0,
                },
            ],
            settings: CurrentSettings {
                grid_mm: 0.25,
                ..CurrentSettings::default()
            },
        };
        let error = solve_current(&board, &request).unwrap_err();
        assert!(matches!(error, CurrentError::DisconnectedTerminals { .. }));
    }

    #[test]
    fn lists_net_terminal_pads() {
        let (board, start, _) = straight_trace_board();
        let pads = current_net_pads(&board, "TEST");
        assert_eq!(pads.len(), 2);
        assert_eq!(pads[0].reference, "TP1");
        assert_eq!(pads[0].position_mm, start);
        assert_eq!(pads[0].copper_layers, vec!["F.Cu".to_owned()]);
    }

    #[test]
    fn optional_external_current_board() {
        let Ok(path) = std::env::var("CIRCUITSCOPE_CURRENT_TEST_BOARD") else {
            return;
        };
        let net =
            std::env::var("CIRCUITSCOPE_CURRENT_TEST_NET").unwrap_or_else(|_| "/VCC".to_owned());
        let grid_mm = std::env::var("CIRCUITSCOPE_CURRENT_TEST_GRID_MM")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0.5);
        let current_a = std::env::var("CIRCUITSCOPE_CURRENT_TEST_CURRENT_A")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0.1);
        let board = circuitscope_kicad::import_project(&path).unwrap().board;
        let pads = current_net_pads(&board, &net);
        if pads.len() < 2 {
            println!("{net}: only {} copper pads; nothing to analyze", pads.len());
            return;
        }
        let source = (
            std::env::var("CIRCUITSCOPE_CURRENT_TEST_SOURCE_REF").ok(),
            std::env::var("CIRCUITSCOPE_CURRENT_TEST_SOURCE_PAD").ok(),
        );
        let sink = (
            std::env::var("CIRCUITSCOPE_CURRENT_TEST_SINK_REF").ok(),
            std::env::var("CIRCUITSCOPE_CURRENT_TEST_SINK_PAD").ok(),
        );
        let (source_ref, source_pad) = source;
        let (sink_ref, sink_pad) = sink;
        let request = CurrentRequest {
            net: net.clone(),
            terminals: vec![
                CurrentTerminal {
                    reference: source_ref.unwrap_or_else(|| pads[0].reference.clone()),
                    pad: source_pad.or_else(|| Some(pads[0].pad.clone())),
                    current_a,
                },
                CurrentTerminal {
                    reference: sink_ref.unwrap_or_else(|| pads[1].reference.clone()),
                    pad: sink_pad.or_else(|| Some(pads[1].pad.clone())),
                    current_a: -current_a,
                },
            ],
            settings: CurrentSettings {
                grid_mm,
                ..CurrentSettings::default()
            },
        };
        let result = solve_current(&board, &request).unwrap();
        println!(
            "{net}: {} pads; R={:.6} ohm, drop={:.6} V, loss={:.6} W, vertical loss={:.6} W; max J={:.2} A/mm2 {:?}, max via J={:.2} A/mm2; {} nodes, {} iterations, residual {:.3e}",
            pads.len(),
            result
                .two_terminal_resistance_ohm
                .unwrap_or(result.equivalent_resistance_ohm),
            result
                .two_terminal_voltage_drop_v
                .unwrap_or(result.voltage_span_v),
            result.copper_loss_w,
            result.vertical_loss_w,
            result.max_density_a_mm2,
            result.max_density_layer,
            result.max_vertical_density_a_mm2,
            result.active_nodes,
            result.iterations,
            result.relative_residual
        );
        for warning in &result.warnings {
            println!("warning: {warning}");
        }
        assert!(
            result.power_balance_error_w.abs() < result.copper_loss_w.abs().max(1.0e-12) * 1.0e-6
        );
    }
}
