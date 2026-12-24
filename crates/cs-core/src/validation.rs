use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::board::{Board, PadShape};
use crate::geometry::Point;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

/// A stable handle for selecting or locating something in an imported board.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemRef {
    Board,
    Footprint(usize),
    Pad(usize, usize),
    Track(usize),
    Via(usize),
    Zone(usize),
    Net(String),
    Layer(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub code: String,
    pub severity: Severity,
    pub title: String,
    pub detail: String,
    pub item: ItemRef,
}

impl Finding {
    pub fn error(
        code: impl Into<String>,
        title: impl Into<String>,
        detail: impl Into<String>,
        item: ItemRef,
    ) -> Self {
        Self {
            code: code.into(),
            severity: Severity::Error,
            title: title.into(),
            detail: detail.into(),
            item,
        }
    }

    pub fn warning(
        code: impl Into<String>,
        title: impl Into<String>,
        detail: impl Into<String>,
        item: ItemRef,
    ) -> Self {
        Self {
            code: code.into(),
            severity: Severity::Warning,
            title: title.into(),
            detail: detail.into(),
            item,
        }
    }

    pub fn info(
        code: impl Into<String>,
        title: impl Into<String>,
        detail: impl Into<String>,
        item: ItemRef,
    ) -> Self {
        Self {
            code: code.into(),
            severity: Severity::Info,
            title: title.into(),
            detail: detail.into(),
            item,
        }
    }
}

/// Perform import-independent structural checks.
///
/// These checks deliberately cover facts that are unambiguous in a KiCad board
/// file. Electrical rule checking, clearance checking and electromagnetic
/// validity are separate, solver-backed analyses and are not claimed here.
pub fn audit_board(board: &mut Board) {
    let mut findings = std::mem::take(&mut board.findings);

    if board.thickness_mm <= 0.0 {
        findings.push(Finding::warning(
            "board.thickness",
            "Board thickness is missing",
            "No usable thickness was found in the board header. Thermal and 3D results require a stackup.",
            ItemRef::Board,
        ));
    }
    if board.copper_layers.is_empty() {
        findings.push(Finding::error(
            "board.copper_layers",
            "No copper layers found",
            "The `layers` section did not contain any copper layer definitions.",
            ItemRef::Board,
        ));
    } else if board.copper_layers.len() == 1 {
        findings.push(Finding::warning(
            "board.single_copper_layer",
            "Only one copper layer found",
            "Single-layer boards are supported geometrically, but most field solvers expect at least two conductive layers.",
            ItemRef::Board,
        ));
    }
    if board.stackup.is_empty() {
        findings.push(Finding::warning(
            "board.stackup",
            "No stackup information provided",
            "Copper thickness, dielectric material and layer spacing are unavailable. Geometry viewing remains possible; thermal and electromagnetic analyses will need assumptions or user input.",
            ItemRef::Board,
        ));
    }

    if board.outline.bounds.is_none() {
        findings.push(Finding::error(
            "outline.missing",
            "No board outline found",
            "The `Edge.Cuts` layer contains no usable geometry. 2D and 3D views fall back to the bounds of placed items.",
            ItemRef::Board,
        ));
    } else if !board.outline.closed {
        findings.push(Finding::warning(
            "outline.open",
            "Board outline is not closed",
            format!(
                "Board outline reconstruction found {} closed loop(s) and {} open edge chain(s). 3D rendering uses a fallback rectangular substrate until all edge chains close.",
                board.outline.loops.len(),
                board.outline.open_chains.len()
            ),
            ItemRef::Board,
        ));
    }

    let mut references: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, footprint) in board.footprints.iter().enumerate() {
        let board_only = footprint
            .attributes
            .iter()
            .any(|attribute| attribute == "board_only");
        if !footprint.reference.is_empty() {
            references
                .entry(footprint.reference.as_str())
                .or_default()
                .push(index);
        }
        if !board_only && footprint.reference.trim().is_empty() {
            findings.push(Finding::warning(
                "footprint.reference",
                "Footprint has no reference designator",
                format!(
                    "Footprint `{}` has no reference. Component intelligence and reports need a stable identifier.",
                    footprint.library_id
                ),
                ItemRef::Footprint(index),
            ));
        }
        if !board_only && footprint.value.trim().is_empty() && !footprint.pads.is_empty() {
            findings.push(Finding::info(
                "footprint.value",
                "Component value is empty",
                format!(
                    "{} (`{}`) has no value. Identification may need the BOM or a manufacturer part number.",
                    display_reference(&footprint.reference),
                    footprint.library_id
                ),
                ItemRef::Footprint(index),
            ));
        }
    }

    for (reference, indices) in references {
        if indices.len() > 1
            && !board.footprints[indices[0]]
                .attributes
                .iter()
                .any(|attribute| attribute == "board_only")
        {
            findings.push(Finding::warning(
                "footprint.duplicate_reference",
                "Duplicate reference designator",
                format!(
                    "Reference `{reference}` is used by {} footprints. Selection by reference would be ambiguous.",
                    indices.len()
                ),
                ItemRef::Footprint(indices[0]),
            ));
        }
    }

    let mut invalid_tracks = 0;
    for track in &board.tracks {
        if !track.width_mm.is_finite() || track.width_mm <= 0.0 {
            invalid_tracks += 1;
        }
        if !track.length_mm.is_finite() || track.length_mm <= 0.0 {
            invalid_tracks += 1;
        }
    }
    if invalid_tracks > 0 {
        findings.push(Finding::warning(
            "track.degenerate",
            "Degenerate track geometry",
            format!(
                "{invalid_tracks} track width or length values are zero or non-finite. These tracks are excluded from length totals where possible."
            ),
            ItemRef::Board,
        ));
    }

    let mut invalid_vias = 0;
    for via in &board.vias {
        if !via.diameter_mm.is_finite()
            || via.diameter_mm <= 0.0
            || !via.drill_mm.is_finite()
            || via.drill_mm <= 0.0
            || via.drill_mm >= via.diameter_mm
        {
            invalid_vias += 1;
        }
    }
    if invalid_vias > 0 {
        findings.push(Finding::warning(
            "via.dimensions",
            "Implausible via dimensions",
            format!(
                "{invalid_vias} vias have non-positive dimensions or a drill that is not smaller than the pad diameter."
            ),
            ItemRef::Board,
        ));
    }

    let custom_pads = board
        .footprints
        .iter()
        .flat_map(|footprint| footprint.pads.iter())
        .filter(|pad| pad.shape == PadShape::Custom)
        .count();
    if custom_pads > 0 {
        findings.push(Finding::info(
            "pad.custom_approximation",
            "Custom pads are approximated",
            format!(
                "{custom_pads} custom pads were imported using their bounding envelope. Copper-aware electrical results must use exact pad geometry once the geometry engine supports custom primitives."
            ),
            ItemRef::Board,
        ));
    }

    if board.stats.pads_without_net > 0 {
        findings.push(Finding::info(
            "pad.unconnected",
            "Pads without a net",
            format!(
                "{} pads have no net assignment. Mechanical pads and unconnected copper are common, but these pads cannot participate in connectivity-based analysis.",
                board.stats.pads_without_net
            ),
            ItemRef::Board,
        ));
    }

    if board.stats.footprints_with_pads > 0
        && board.stats.footprints_with_3d_models < board.stats.footprints_with_pads
    {
        findings.push(Finding::info(
            "model.coverage",
            "Partial 3D model coverage",
            format!(
                "{} of {} footprints with pads reference a 3D model. The first renderer milestone uses a documented package envelope when no model is available and does not yet tessellate STEP/VRML files.",
                board.stats.footprints_with_3d_models, board.stats.footprints_with_pads
            ),
            ItemRef::Board,
        ));
    }

    findings.push(Finding::info(
        "check.scope",
        "Import checks are structural, not electrical DRC",
        "CircuitScope validated file structure and geometric consistency during import. It has not run KiCad design-rule checking, clearance analysis or electrical sign-off.",
        ItemRef::Board,
    ));

    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.code.cmp(&b.code))
    });
    findings.dedup_by(|a, b| a.code == b.code && a.title == b.title && a.item == b.item);
    board.findings = findings;
}

fn display_reference(reference: &str) -> String {
    if reference.trim().is_empty() {
        "<unreferenced>".to_owned()
    } else {
        reference.to_owned()
    }
}

pub fn item_label(board: &Board, item: &ItemRef) -> String {
    match item {
        ItemRef::Board => "Board".to_owned(),
        ItemRef::Footprint(index) => board
            .footprints
            .get(*index)
            .map(|footprint| format!("{} ({})", footprint.reference, footprint.library_id))
            .unwrap_or_else(|| format!("Footprint #{index}")),
        ItemRef::Pad(footprint, pad) => board
            .footprints
            .get(*footprint)
            .and_then(|footprint| footprint.pads.get(*pad))
            .map(|pad| format!("Pad {}", pad.number))
            .unwrap_or_else(|| "Pad".to_owned()),
        ItemRef::Track(index) => format!("Track #{}", index + 1),
        ItemRef::Via(index) => format!("Via #{}", index + 1),
        ItemRef::Zone(index) => format!("Zone #{}", index + 1),
        ItemRef::Net(name) => format!("Net {name}"),
        ItemRef::Layer(name) => format!("Layer {name}"),
    }
}

pub fn point_in_outline(board: &Board, point: Point) -> bool {
    board
        .outline
        .loops
        .iter()
        .any(|polygon| crate::geometry::point_in_polygon(point, polygon))
}
