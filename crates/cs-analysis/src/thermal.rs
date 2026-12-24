//! Steady-state board-level thermal analysis.
//!
//! This is a deliberately explicit 2D finite-volume model of heat spreading in
//! the board plane. It is not a CFD/package simulator: component junction and
//! case temperatures, 3D air flow, radiation and package thermal resistance are
//! outside this model. The board thermal conductivity is derived from the
//! actual imported copper coverage and the user-supplied board thickness and
//! material conductivities.

use circuitscope_core::board::via_uses_layer;
use circuitscope_core::geometry::{distance_to_segment, point_in_polygon, polygon_bounds};
use circuitscope_core::pad_geometry::pad_outline;
use circuitscope_core::{Board, Graphic, Pad, Point, Rect, StackupKind};
use thiserror::Error;

const SUBSAMPLES: usize = 4;
const SAMPLE_COUNT: usize = SUBSAMPLES * SUBSAMPLES;
const MAX_GRID_CELLS: usize = 250_000;
const MAX_ITERATIONS: usize = 30_000;
const CONVERGENCE_TOLERANCE: f64 = 1.0e-9;

/// User-editable physical inputs for the board thermal model.
#[derive(Debug, Clone, PartialEq)]
pub struct ThermalSettings {
    /// Still-air (or user-supplied effective) ambient temperature in °C.
    pub ambient_c: f64,
    /// Convective coefficient per exposed board surface, in W/(m²·K).
    /// The model applies this to both the top and bottom surfaces.
    pub convection_w_m2k: f64,
    /// Finite-volume cell size in millimetres.
    pub grid_mm: f64,
    /// In-plane thermal conductivity of copper, in W/(m·K).
    pub copper_conductivity_w_mk: f64,
    /// Effective thermal conductivity of the dielectric/resin volume, W/(m·K).
    pub dielectric_conductivity_w_mk: f64,
    /// Copper thickness used when the stackup does not define a layer, in mm.
    pub fallback_copper_thickness_mm: f64,
}

impl Default for ThermalSettings {
    fn default() -> Self {
        Self {
            ambient_c: 25.0,
            convection_w_m2k: 10.0,
            grid_mm: 0.5,
            copper_conductivity_w_mk: 385.0,
            dielectric_conductivity_w_mk: 0.30,
            fallback_copper_thickness_mm: 0.035,
        }
    }
}

impl ThermalSettings {
    pub fn validate(&self) -> Result<(), ThermalError> {
        if !self.ambient_c.is_finite() {
            return Err(ThermalError::InvalidAmbient);
        }
        if !self.grid_mm.is_finite() || self.grid_mm < 0.05 || self.grid_mm > 10.0 {
            return Err(ThermalError::InvalidGrid);
        }
        if !self.convection_w_m2k.is_finite() || self.convection_w_m2k <= 0.0 {
            return Err(ThermalError::InvalidConvection);
        }
        if !self.copper_conductivity_w_mk.is_finite()
            || self.copper_conductivity_w_mk <= 0.0
            || !self.dielectric_conductivity_w_mk.is_finite()
            || self.dielectric_conductivity_w_mk <= 0.0
        {
            return Err(ThermalError::InvalidMaterial);
        }
        if !self.fallback_copper_thickness_mm.is_finite()
            || self.fallback_copper_thickness_mm <= 0.0
        {
            return Err(ThermalError::InvalidCopperThickness);
        }
        Ok(())
    }

    /// Description of the assumptions that accompany this model.
    pub fn assumptions(&self) -> Vec<String> {
        vec![
            "Steady-state 2D board-plane conduction; not a 3D CFD, package or airflow model."
                .to_owned(),
            "Component power is spread over each footprint's F.Fab/B.Fab body bounds (or \
             footprint bounds when no fab drawing exists) in proportion to cell overlap area."
                .to_owned(),
            "The top and bottom board surfaces convect to ambient with the same coefficient."
                .to_owned(),
            "Vias are included as in-plane copper pads on every copper layer they span; \
             vertical thermal-via conduction is not separately modeled."
                .to_owned(),
            "Copper coverage is sampled at 4 × 4 points per grid cell; cells outside the \
             closed Edge.Cuts outline are excluded."
                .to_owned(),
            "Radiative heat transfer, component packages, solder joints, air flow fields and \
             board-edge convection are not modeled."
                .to_owned(),
        ]
    }
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum ThermalError {
    #[error("Grid size must be finite and between 0.05 mm and 10 mm.")]
    InvalidGrid,
    #[error("Ambient temperature must be finite.")]
    InvalidAmbient,
    #[error("Convection coefficient must be finite and greater than zero.")]
    InvalidConvection,
    #[error("Material thermal conductivities must be finite and greater than zero.")]
    InvalidMaterial,
    #[error("The fallback copper thickness must be finite and greater than zero.")]
    InvalidCopperThickness,
    #[error("Thermal analysis needs a closed Edge.Cuts outline with valid bounds.")]
    MissingOutline,
    #[error("Board thickness is not defined; thermal analysis needs a known board thickness.")]
    MissingThickness,
    #[error("The board has no copper layers.")]
    NoCopper,
    #[error(
        "Board copper thickness exceeds the board thickness ({copper:.3} mm vs {board:.3} mm)."
    )]
    InvalidStackup { copper: f64, board: f64 },
    #[error("Thermal grid would have {cells} cells; the limit is {limit}. Increase the grid size.")]
    TooManyCells { cells: usize, limit: usize },
    #[error("The thermal grid contains no cells inside the board outline.")]
    EmptyBoard,
    #[error("Component power list has {actual} entries but the board has {expected} footprints.")]
    PowerCountMismatch { expected: usize, actual: usize },
    #[error("Component power must be finite and non-negative.")]
    InvalidPower,
    #[error(
        "Thermal solver did not converge after {iterations} iterations \
         (relative residual {relative_residual:.3e})."
    )]
    NotConverged {
        iterations: usize,
        relative_residual: f64,
    },
    #[error("Internal thermal system error: {0}")]
    Internal(String),
}

/// Cheap pre-flight check for the UI. It never fabricates missing inputs.
#[derive(Debug, Clone, Default)]
pub struct ThermalAssessment {
    pub available: bool,
    pub blockers: Vec<String>,
    pub assumptions: Vec<String>,
    pub powered_components: usize,
    pub total_power_w: f64,
    pub estimated_cells: Option<usize>,
}

/// Result of a board thermal solve. Temperatures are for the board volume/plane,
/// not component junction or case temperatures.
#[derive(Debug, Clone)]
pub struct ThermalResult {
    pub settings: ThermalSettings,
    pub origin_mm: Point,
    pub cell_mm: f64,
    pub cols: usize,
    pub rows: usize,
    pub active: Vec<bool>,
    pub temperatures_c: Vec<f64>,
    pub copper_fraction: Vec<f32>,
    pub copper_thickness_mm: Vec<f64>,
    pub board_thickness_mm: f64,
    pub ambient_c: f64,
    pub min_c: f64,
    pub max_c: f64,
    pub average_c: f64,
    pub hotspot_mm: Option<Point>,
    pub total_power_w: f64,
    pub applied_power_w: f64,
    pub convective_loss_w: f64,
    pub powered_components: usize,
    pub iterations: usize,
    pub relative_residual: f64,
    pub assumptions: Vec<String>,
    pub warnings: Vec<String>,
}

impl ThermalResult {
    pub fn active_cell_count(&self) -> usize {
        self.active.iter().filter(|active| **active).count()
    }

    pub fn temperature_at(&self, point: Point) -> Option<f64> {
        if point.x < self.origin_mm.x || point.y < self.origin_mm.y {
            return None;
        }
        let col = ((point.x - self.origin_mm.x) / self.cell_mm).floor() as isize;
        let row = ((point.y - self.origin_mm.y) / self.cell_mm).floor() as isize;
        if col < 0 || row < 0 || col as usize >= self.cols || row as usize >= self.rows {
            return None;
        }
        let index = row as usize * self.cols + col as usize;
        if self.active[index] {
            Some(self.temperatures_c[index])
        } else {
            None
        }
    }

    pub fn max_rise_c(&self) -> f64 {
        self.max_c - self.ambient_c
    }
}

#[derive(Debug, Clone, Copy)]
struct GridLayout {
    origin: Point,
    cell_mm: f64,
    cols: usize,
    rows: usize,
}

impl GridLayout {
    fn cell_count(&self) -> usize {
        self.cols * self.rows
    }

    fn center(&self, col: usize, row: usize) -> Point {
        Point::new(
            self.origin.x + (col as f64 + 0.5) * self.cell_mm,
            self.origin.y + (row as f64 + 0.5) * self.cell_mm,
        )
    }
}

/// Pre-flight checks used by the UI before running a solve.
pub fn assess_thermal(
    board: &Board,
    component_powers_w: &[f64],
    settings: &ThermalSettings,
) -> ThermalAssessment {
    let mut blockers = Vec::new();
    let mut powered_components = 0usize;
    let mut total_power_w = 0.0;
    let mut estimated_cells = None;

    if let Err(error) = settings.validate() {
        blockers.push(error.to_string());
    }
    if component_powers_w.len() != board.footprints.len() {
        blockers.push(format!(
            "Power values do not match the board's footprints ({} values for {} footprints).",
            component_powers_w.len(),
            board.footprints.len()
        ));
    }
    for (footprint, power) in board.footprints.iter().zip(component_powers_w) {
        if !power.is_finite() || *power < 0.0 {
            blockers.push(format!(
                "{} has an invalid power value; power must be finite and non-negative.",
                footprint.reference
            ));
            continue;
        }
        if *power > 0.0 {
            powered_components += 1;
            total_power_w += *power;
            if footprint.body_bounds.or(footprint.bounds).is_none() {
                blockers.push(format!(
                    "{} has power but no footprint bounds to apply it to.",
                    footprint.reference
                ));
            }
        }
    }
    if powered_components == 0 {
        blockers.push("Set at least one component power before solving.".to_owned());
    }
    if board.outline.loops.is_empty() || board.outline.bounds.is_none() {
        blockers.push(
            "A closed Edge.Cuts outline is required; the current board has no closed outline."
                .to_owned(),
        );
    }
    if board.thickness_mm <= 0.0 || !board.thickness_mm.is_finite() {
        blockers.push(
            "Board thickness is missing from the file and stackup; provide a valid board file."
                .to_owned(),
        );
    }
    if board.copper_layers.is_empty() {
        blockers.push("The imported board has no copper layers.".to_owned());
    }
    if let Some(bounds) = board.outline.bounds
        && settings.grid_mm.is_finite()
        && settings.grid_mm > 0.0
    {
        let cells = grid_cell_count(bounds, settings.grid_mm);
        estimated_cells = cells;
        if let Some(cells) = cells
            && cells > MAX_GRID_CELLS
        {
            blockers.push(format!(
                "A {:.2} mm grid would create {cells} cells; choose a coarser grid \
                 (limit {MAX_GRID_CELLS} cells).",
                settings.grid_mm
            ));
        }
    }

    ThermalAssessment {
        available: blockers.is_empty(),
        blockers,
        assumptions: settings.assumptions(),
        powered_components,
        total_power_w,
        estimated_cells,
    }
}

/// Solve the steady-state board thermal problem.
///
/// The returned temperatures are volumetric/plane board temperatures. They must
/// not be presented as component junction temperatures.
pub fn solve_thermal(
    board: &Board,
    component_powers_w: &[f64],
    settings: &ThermalSettings,
) -> Result<ThermalResult, ThermalError> {
    settings.validate()?;
    if component_powers_w.len() != board.footprints.len() {
        return Err(ThermalError::PowerCountMismatch {
            expected: board.footprints.len(),
            actual: component_powers_w.len(),
        });
    }
    if component_powers_w
        .iter()
        .any(|power| !power.is_finite() || *power < 0.0)
    {
        return Err(ThermalError::InvalidPower);
    }
    if board.outline.loops.is_empty() {
        return Err(ThermalError::MissingOutline);
    }
    let bounds = board.outline.bounds.ok_or(ThermalError::MissingOutline)?;
    if board.thickness_mm <= 0.0 || !board.thickness_mm.is_finite() {
        return Err(ThermalError::MissingThickness);
    }
    if board.copper_layers.is_empty() {
        return Err(ThermalError::NoCopper);
    }

    let grid = grid_for(bounds, settings.grid_mm)?;
    if grid.cell_count() > MAX_GRID_CELLS {
        return Err(ThermalError::TooManyCells {
            cells: grid.cell_count(),
            limit: MAX_GRID_CELLS,
        });
    }

    let active = active_cells(board, &grid);
    if !active.iter().any(|active| *active) {
        return Err(ThermalError::EmptyBoard);
    }
    let n = grid.cell_count();

    let mut warnings = Vec::new();
    if !board.outline.open_chains.is_empty() {
        warnings.push(format!(
            "Edge.Cuts has {} open chain(s); thermal analysis used only the closed outline loops.",
            board.outline.open_chains.len()
        ));
    }
    let copper_thickness = copper_layer_thickness_mm(board, settings, &mut warnings)?;
    let copper_total: f64 = copper_thickness.iter().sum();
    if copper_total >= board.thickness_mm {
        return Err(ThermalError::InvalidStackup {
            copper: copper_total,
            board: board.thickness_mm,
        });
    }

    let copper_mm = copper_thickness_at_cells(board, &grid, &active, &copper_thickness);
    let board_thickness_m = board.thickness_mm * 1.0e-3;
    let mut sheet_conductance = vec![0.0; n];
    let mut copper_fraction = vec![0.0f32; n];
    for index in 0..n {
        if !active[index] {
            continue;
        }
        let copper = copper_mm[index].clamp(0.0, board.thickness_mm);
        let dielectric = (board.thickness_mm - copper).max(0.0);
        let k_eff = (settings.dielectric_conductivity_w_mk * dielectric
            + settings.copper_conductivity_w_mk * copper)
            / board.thickness_mm;
        sheet_conductance[index] = k_eff * board_thickness_m;
        copper_fraction[index] = (copper / board.thickness_mm) as f32;
    }

    let cell_area_m2 = (settings.grid_mm * 1.0e-3).powi(2);
    let ambient_conductance = 2.0 * settings.convection_w_m2k * cell_area_m2;
    let mut ambient_g = vec![0.0; n];
    for index in 0..n {
        if active[index] {
            ambient_g[index] = ambient_conductance;
        }
    }

    let (source_w, total_power_w, applied_power_w, powered_components) =
        distribute_sources(board, component_powers_w, &grid, &active, &mut warnings);

    if powered_components == 0 {
        warnings.push(
            "No positive component powers were supplied; the solution is ambient everywhere."
                .to_owned(),
        );
    }
    if (total_power_w - applied_power_w).abs() > 1.0e-9 {
        warnings.push(format!(
            "Only {:.3} W of the requested {:.3} W component power was applied to in-board cells.",
            applied_power_w, total_power_w
        ));
    }

    let solution =
        solve_temperature_rise(&grid, &active, &sheet_conductance, &ambient_g, &source_w)?;

    let mut temperatures = vec![settings.ambient_c; n];
    let mut convective_loss_w = 0.0;
    for index in 0..n {
        if active[index] {
            let rise = solution.rise_c[index];
            temperatures[index] = settings.ambient_c + rise;
            convective_loss_w += ambient_g[index] * rise;
        }
    }

    let mut min_c = f64::INFINITY;
    let mut max_c = f64::NEG_INFINITY;
    let mut sum_c = 0.0;
    let mut max_index = None;
    let mut active_count = 0usize;
    for index in 0..n {
        if !active[index] {
            continue;
        }
        let temperature = temperatures[index];
        if temperature < min_c {
            min_c = temperature;
        }
        if temperature > max_c {
            max_c = temperature;
            max_index = Some(index);
        }
        sum_c += temperature;
        active_count += 1;
    }
    let average_c = if active_count > 0 {
        sum_c / active_count as f64
    } else {
        settings.ambient_c
    };
    let hotspot_mm = max_index
        .map(|index| grid.center(index % grid.cols, index / grid.cols))
        .filter(|_| max_c > settings.ambient_c + 1.0e-6);

    let mut assumptions = settings.assumptions();
    if warnings
        .iter()
        .any(|warning| warning.contains("fallback copper thickness"))
        || board.stackup.is_empty()
    {
        assumptions.push(format!(
            "Copper thickness is not fully specified in the stackup; missing layers use \
             the fallback {:.0} µm.",
            settings.fallback_copper_thickness_mm * 1000.0
        ));
    }
    Ok(ThermalResult {
        settings: settings.clone(),
        origin_mm: grid.origin,
        cell_mm: grid.cell_mm,
        cols: grid.cols,
        rows: grid.rows,
        active,
        temperatures_c: temperatures,
        copper_fraction,
        copper_thickness_mm: copper_thickness,
        board_thickness_mm: board.thickness_mm,
        ambient_c: settings.ambient_c,
        min_c,
        max_c,
        average_c,
        hotspot_mm,
        total_power_w,
        applied_power_w,
        convective_loss_w,
        powered_components,
        iterations: solution.iterations,
        relative_residual: solution.relative_residual,
        assumptions,
        warnings,
    })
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

fn grid_for(bounds: Rect, grid_mm: f64) -> Result<GridLayout, ThermalError> {
    let cells = grid_cell_count(bounds, grid_mm).ok_or(ThermalError::TooManyCells {
        cells: usize::MAX,
        limit: MAX_GRID_CELLS,
    })?;
    if cells > MAX_GRID_CELLS {
        return Err(ThermalError::TooManyCells {
            cells,
            limit: MAX_GRID_CELLS,
        });
    }
    let cols = (bounds.width() / grid_mm).ceil().max(1.0) as usize;
    let rows = (bounds.height() / grid_mm).ceil().max(1.0) as usize;
    Ok(GridLayout {
        origin: bounds.min,
        cell_mm: grid_mm,
        cols,
        rows,
    })
}

fn point_in_board(point: Point, loops: &[Vec<Point>]) -> bool {
    loops
        .iter()
        .filter(|polygon| point_in_polygon(point, polygon))
        .count()
        % 2
        == 1
}

fn active_cells(board: &Board, grid: &GridLayout) -> Vec<bool> {
    let mut active = vec![false; grid.cell_count()];
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            let point = grid.center(col, row);
            active[row * grid.cols + col] = point_in_board(point, &board.outline.loops);
        }
    }
    active
}

fn copper_layer_thickness_mm(
    board: &Board,
    settings: &ThermalSettings,
    warnings: &mut Vec<String>,
) -> Result<Vec<f64>, ThermalError> {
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
            "Copper thickness missing for {}; used the fallback {:.3} mm (fallback copper thickness).",
            missing.join(", "),
            settings.fallback_copper_thickness_mm
        ));
    }
    if board.stackup.is_empty() {
        warnings.push(
            "No stackup was defined; thickness values use the imported board thickness and \
             fallback copper thickness."
                .to_owned(),
        );
    }
    Ok(thicknesses)
}

fn copper_thickness_at_cells(
    board: &Board,
    grid: &GridLayout,
    active: &[bool],
    thicknesses: &[f64],
) -> Vec<f64> {
    let mut copper_mm = vec![0.0f64; grid.cell_count()];
    for (layer, thickness) in board.copper_layers.iter().zip(thicknesses) {
        let mut samples = vec![0u16; grid.cell_count()];
        rasterize_layer(board, layer, grid, active, &mut samples);
        for index in 0..samples.len() {
            if active[index] && samples[index] != 0 {
                let coverage = samples[index].count_ones() as f64 / SAMPLE_COUNT as f64;
                copper_mm[index] += *thickness * coverage;
            }
        }
    }
    copper_mm
}

fn rasterize_layer(
    board: &Board,
    layer: &str,
    grid: &GridLayout,
    active: &[bool],
    samples: &mut [u16],
) {
    for zone in &board.zones {
        for fill in &zone.filled {
            if fill.layer == layer && fill.points.len() >= 3 {
                rasterize_polygon(&fill.points, grid, active, samples);
            }
        }
    }
    for graphic in &board.graphics {
        if graphic.layer == layer {
            rasterize_graphic(graphic, grid, active, samples);
        }
    }
    for footprint in &board.footprints {
        for pad in &footprint.pads {
            if pad.layers.iter().any(|pad_layer| pad_layer == layer) {
                rasterize_pad(pad, grid, active, samples);
            }
        }
        for graphic in &footprint.graphics {
            if graphic.layer == layer {
                rasterize_graphic(graphic, grid, active, samples);
            }
        }
    }
    for track in &board.tracks {
        if track.layer == layer && !track.points.is_empty() {
            rasterize_stroke(&track.points, track.width_mm, false, grid, active, samples);
        }
    }
    for via in &board.vias {
        if via_uses_layer(board, via, layer) {
            rasterize_circle(via.position, via.diameter_mm * 0.5, grid, active, samples);
        }
    }
}

fn rasterize_graphic(graphic: &Graphic, grid: &GridLayout, active: &[bool], samples: &mut [u16]) {
    if graphic.points.is_empty() {
        return;
    }
    if graphic.filled && graphic.points.len() >= 3 {
        rasterize_polygon(&graphic.points, grid, active, samples);
    } else if graphic.width_mm > 0.0 {
        rasterize_stroke(
            &graphic.points,
            graphic.width_mm,
            graphic.closed,
            grid,
            active,
            samples,
        );
    }
}

fn rasterize_pad(pad: &Pad, grid: &GridLayout, active: &[bool], samples: &mut [u16]) {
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

fn cell_range(bounds: Rect, grid: &GridLayout) -> Option<(usize, usize, usize, usize)> {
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

fn sample_point(grid: &GridLayout, col: usize, row: usize, sx: usize, sy: usize) -> Point {
    Point::new(
        grid.origin.x + (col as f64 + (sx as f64 + 0.5) / SUBSAMPLES as f64) * grid.cell_mm,
        grid.origin.y + (row as f64 + (sy as f64 + 0.5) / SUBSAMPLES as f64) * grid.cell_mm,
    )
}

fn rasterize_polygon(polygon: &[Point], grid: &GridLayout, active: &[bool], samples: &mut [u16]) {
    let bounds = polygon_bounds(polygon);
    let Some(bounds) = bounds else {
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
    grid: &GridLayout,
    active: &[bool],
    samples: &mut [u16],
) {
    if points.is_empty() || width_mm <= 0.0 {
        return;
    }
    let radius = width_mm * 0.5;
    let (col_start, col_end, row_start, row_end) = if let Some(range) = polygon_bounds(points)
        .map(|bounds| bounds.expanded(radius))
        .and_then(|bounds| cell_range(bounds, grid))
    {
        range
    } else {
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
    grid: &GridLayout,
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

fn distribute_sources(
    board: &Board,
    component_powers_w: &[f64],
    grid: &GridLayout,
    active: &[bool],
    warnings: &mut Vec<String>,
) -> (Vec<f64>, f64, f64, usize) {
    let mut source = vec![0.0f64; grid.cell_count()];
    let mut requested_power = 0.0;
    let mut applied_power = 0.0;
    let mut powered_components = 0usize;
    for (footprint, power) in board.footprints.iter().zip(component_powers_w) {
        if *power <= 0.0 {
            continue;
        }
        powered_components += 1;
        requested_power += *power;
        let Some(bounds) = footprint.body_bounds.or(footprint.bounds) else {
            warnings.push(format!(
                "{} has no footprint bounds; {:.3} W was not applied.",
                footprint.reference, *power
            ));
            continue;
        };
        let cells = source_cells(bounds, grid, active);
        if cells.is_empty() {
            warnings.push(format!(
                "{} does not overlap any active board cell; {:.3} W was not applied.",
                footprint.reference, *power
            ));
            continue;
        }
        let total_weight: f64 = cells.iter().map(|(_, weight)| weight).sum();
        for (cell, weight) in cells {
            source[cell] += *power * weight / total_weight;
        }
        applied_power += *power;
    }
    (source, requested_power, applied_power, powered_components)
}

fn source_cells(bounds: Rect, grid: &GridLayout, active: &[bool]) -> Vec<(usize, f64)> {
    let Some((col_start, col_end, row_start, row_end)) = cell_range(bounds, grid) else {
        return Vec::new();
    };
    let mut cells = Vec::new();
    for row in row_start..row_end {
        for col in col_start..col_end {
            let index = row * grid.cols + col;
            if !active[index] {
                continue;
            }
            let cell_min = Point::new(
                grid.origin.x + col as f64 * grid.cell_mm,
                grid.origin.y + row as f64 * grid.cell_mm,
            );
            let cell_max = Point::new(cell_min.x + grid.cell_mm, cell_min.y + grid.cell_mm);
            let overlap_x = (bounds.max.x.min(cell_max.x) - bounds.min.x.max(cell_min.x)).max(0.0);
            let overlap_y = (bounds.max.y.min(cell_max.y) - bounds.min.y.max(cell_min.y)).max(0.0);
            let weight = overlap_x * overlap_y;
            if weight > 0.0 {
                cells.push((index, weight));
            }
        }
    }
    cells
}

#[derive(Debug, Clone)]
struct ThermalSolution {
    rise_c: Vec<f64>,
    iterations: usize,
    relative_residual: f64,
}

fn solve_temperature_rise(
    grid: &GridLayout,
    active: &[bool],
    sheet_conductance: &[f64],
    ambient_conductance: &[f64],
    source_w: &[f64],
) -> Result<ThermalSolution, ThermalError> {
    let n = grid.cell_count();
    if active.len() != n
        || sheet_conductance.len() != n
        || ambient_conductance.len() != n
        || source_w.len() != n
    {
        return Err(ThermalError::Internal(
            "thermal system arrays have inconsistent lengths".to_owned(),
        ));
    }
    let mut map = vec![usize::MAX; n];
    let mut active_indices = Vec::new();
    for index in 0..n {
        if active[index] {
            map[index] = active_indices.len();
            active_indices.push(index);
        }
    }
    let m = active_indices.len();
    if m == 0 {
        return Err(ThermalError::EmptyBoard);
    }

    let mut edges = vec![0.0f64; n * 4];
    let mut diag = vec![0.0f64; m];
    for (row, col) in active_indices
        .iter()
        .map(|index| (*index / grid.cols, *index % grid.cols))
    {
        let index = row * grid.cols + col;
        let unknown = map[index];
        let mut diagonal = ambient_conductance[index];
        let neighbors = [
            (col + 1 < grid.cols, index.wrapping_add(1)),
            (col > 0, index.wrapping_sub(1)),
            (row + 1 < grid.rows, index.wrapping_add(grid.cols)),
            (row > 0, index.wrapping_sub(grid.cols)),
        ];
        for (direction, (exists, neighbor)) in neighbors.into_iter().enumerate() {
            if !exists || !active[neighbor] {
                continue;
            }
            let g = series_conductance(sheet_conductance[index], sheet_conductance[neighbor]);
            if g > 0.0 {
                edges[index * 4 + direction] = g;
                diagonal += g;
            }
        }
        diag[unknown] = diagonal;
    }

    let mut rhs = vec![0.0f64; m];
    for index in 0..n {
        if active[index] {
            rhs[map[index]] = source_w[index];
        }
    }
    let rhs_norm = norm(&rhs);
    if rhs_norm <= f64::MIN_POSITIVE {
        return Ok(ThermalSolution {
            rise_c: vec![0.0; n],
            iterations: 0,
            relative_residual: 0.0,
        });
    }

    let mut x = vec![0.0f64; m];
    let mut r = rhs.clone();
    let mut z = vec![0.0; m];
    for index in 0..m {
        z[index] = r[index] / diag[index];
    }
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let mut ap = vec![0.0; m];
    let mut iterations = 0;
    let mut relative_residual = rhs_norm;

    for iteration in 1..=MAX_ITERATIONS {
        iterations = iteration;
        matvec(grid, &active_indices, &map, &diag, &edges, &p, &mut ap);
        let p_ap = dot(&p, &ap);
        if !p_ap.is_finite() || p_ap <= 0.0 {
            return Err(ThermalError::Internal(
                "preconditioned conjugate-gradient encountered a non-positive search direction"
                    .to_owned(),
            ));
        }
        let alpha = rz / p_ap;
        for index in 0..m {
            x[index] += alpha * p[index];
            r[index] -= alpha * ap[index];
        }
        relative_residual = norm(&r) / rhs_norm;
        if relative_residual <= CONVERGENCE_TOLERANCE {
            break;
        }
        for index in 0..m {
            z[index] = r[index] / diag[index];
        }
        let rz_new = dot(&r, &z);
        if !rz_new.is_finite() || rz_new <= 0.0 {
            return Err(ThermalError::Internal(
                "preconditioned conjugate-gradient produced an invalid residual".to_owned(),
            ));
        }
        let beta = rz_new / rz;
        for index in 0..m {
            p[index] = z[index] + beta * p[index];
        }
        rz = rz_new;
    }
    if relative_residual > CONVERGENCE_TOLERANCE {
        return Err(ThermalError::NotConverged {
            iterations,
            relative_residual,
        });
    }

    let mut rise_c = vec![0.0; n];
    for (index, unknown) in map.iter().enumerate() {
        if *unknown != usize::MAX {
            rise_c[index] = x[*unknown].max(0.0);
        }
    }
    Ok(ThermalSolution {
        rise_c,
        iterations,
        relative_residual,
    })
}

fn series_conductance(a: f64, b: f64) -> f64 {
    if a <= 0.0 || b <= 0.0 {
        0.0
    } else {
        2.0 * a * b / (a + b)
    }
}

fn matvec(
    grid: &GridLayout,
    active_indices: &[usize],
    map: &[usize],
    diag: &[f64],
    edges: &[f64],
    x: &[f64],
    result: &mut [f64],
) {
    for &index in active_indices {
        let unknown = map[index];
        let mut value = diag[unknown] * x[unknown];
        for direction in 0..4 {
            let g = edges[index * 4 + direction];
            if g == 0.0 {
                continue;
            }
            let neighbor = match direction {
                0 => index + 1,
                1 => index - 1,
                2 => index + grid.cols,
                _ => index - grid.cols,
            };
            value -= g * x[map[neighbor]];
        }
        result[unknown] = value;
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn fixture_board() -> Board {
        circuitscope_kicad::import_project(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb"),
        )
        .unwrap()
        .board
    }

    fn bar_grid(cols: usize) -> GridLayout {
        GridLayout {
            origin: Point::new(0.0, 0.0),
            cell_mm: 1.0,
            cols,
            rows: 1,
        }
    }

    #[test]
    fn conduction_only_bar_matches_the_analytic_linear_profile() {
        let cols = 6;
        let grid = bar_grid(cols);
        let active = vec![true; cols];
        let sheet_conductance = vec![5.0; cols];
        let mut ambient_conductance = vec![0.0; cols];
        ambient_conductance[0] = 1.0e6;
        let mut source = vec![0.0; cols];
        source[cols - 1] = 0.1;

        let solution = solve_temperature_rise(
            &grid,
            &active,
            &sheet_conductance,
            &ambient_conductance,
            &source,
        )
        .unwrap();
        let expected = 0.1 * ((cols - 1) as f64 / 5.0 + 1.0 / 1.0e6);
        assert!(
            (solution.rise_c[cols - 1] - expected).abs() < 1.0e-7,
            "hot end {} vs analytic {expected}",
            solution.rise_c[cols - 1]
        );
        for index in 1..cols - 1 {
            assert!(solution.rise_c[index] < solution.rise_c[cols - 1]);
        }
    }

    #[test]
    fn uniform_generation_matches_convective_balance_exactly() {
        let grid = GridLayout {
            origin: Point::new(0.0, 0.0),
            cell_mm: 1.0,
            cols: 4,
            rows: 3,
        };
        let n = grid.cell_count();
        let active = vec![true; n];
        let sheet_conductance = vec![2.0; n];
        let ambient_conductance = vec![0.01; n];
        let source = vec![0.1; n];
        let solution = solve_temperature_rise(
            &grid,
            &active,
            &sheet_conductance,
            &ambient_conductance,
            &source,
        )
        .unwrap();
        for rise in &solution.rise_c {
            assert!((*rise - 10.0).abs() < 1.0e-6, "rise was {rise}");
        }
        let convective: f64 = solution
            .rise_c
            .iter()
            .zip(&ambient_conductance)
            .map(|(rise, g)| rise * g)
            .sum();
        assert!((convective - 0.1 * n as f64).abs() < 1.0e-6);
    }

    #[test]
    fn real_fixture_solves_and_conserves_heat() {
        let board = fixture_board();
        let mut powers = vec![0.0; board.footprints.len()];
        let target = board
            .footprints
            .iter()
            .position(|footprint| footprint.reference == "R1")
            .expect("fixture has R1");
        powers[target] = 0.25;
        let settings = ThermalSettings {
            grid_mm: 1.0,
            convection_w_m2k: 20.0,
            ..ThermalSettings::default()
        };
        let assessment = assess_thermal(&board, &powers, &settings);
        assert!(assessment.available, "{:?}", assessment.blockers);
        let result = solve_thermal(&board, &powers, &settings).unwrap();
        assert!(result.active_cell_count() > 0);
        assert!(result.max_c > result.ambient_c);
        assert!(result.max_c >= result.average_c);
        assert!(
            (result.convective_loss_w - result.applied_power_w).abs() / result.applied_power_w
                < 1.0e-6
        );
        assert!(result.relative_residual <= CONVERGENCE_TOLERANCE);
        assert!(result.temperatures_c.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn missing_stackup_thickness_blocks_thermal_readiness() {
        let board = fixture_board();
        let mut powers = vec![0.0; board.footprints.len()];
        powers[0] = 0.1;
        let settings = ThermalSettings {
            grid_mm: 1.0,
            ..ThermalSettings::default()
        };
        let mut broken = board.clone();
        broken.thickness_mm = 0.0;
        let assessment = assess_thermal(&broken, &powers, &settings);
        assert!(!assessment.available);
        assert!(
            assessment
                .blockers
                .iter()
                .any(|blocker| blocker.contains("Board thickness"))
        );
        assert!(matches!(
            solve_thermal(&broken, &powers, &settings),
            Err(ThermalError::MissingThickness)
        ));
    }
}
