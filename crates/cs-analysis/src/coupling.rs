//! First-order symmetric coupled-microstrip modal analysis.
//!
//! The even/odd-mode formulas are the Hammerstad–Jensen coupled-microstrip
//! approximation. Geometry is extracted from the nearest pair of nearly
//! parallel tracks of an aggressor/victim net pair on one outer microstrip
//! layer. The result is a modal coupling estimate, not a NEXT/FEXT voltage,
//! eye diagram or multi-conductor field solution.

use std::f64::consts::PI;

use circuitscope_core::geometry::distance_to_segment;
use circuitscope_core::{Board, Point, Track};
use thiserror::Error;

use crate::signal::{
    C_NS_PER_MM, LineKind, SignalError, extract_signal_line, microstrip_parameters,
};

const ETA0_OHM: f64 = 376.73;
const PARALLEL_ANGLE_COS: f64 = 0.996_194_698; // 5 degrees
const MIN_PARALLEL_OVERLAP_MM: f64 = 0.25;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum CouplingError {
    #[error("Net `{0}` was not found in the imported board.")]
    UnknownNet(String),
    #[error("Victim and aggressor must be different nets (both are `{0}`).")]
    SameNet(String),
    #[error(
        "Coupling modal analysis currently supports outer-layer microstrip pairs; layer `{0}` is not eligible."
    )]
    UnsupportedLine(String),
    #[error("Signal extraction failed for `{net}`: {error}")]
    SignalExtraction { net: String, error: String },
    #[error(
        "No parallel run at least {min_overlap:.2} mm long was found between `{victim}` and `{aggressor}` on `{layer}`."
    )]
    NoParallelRun {
        victim: String,
        aggressor: String,
        layer: String,
        min_overlap: f64,
    },
    #[error("The two nets overlap or have non-positive edge spacing on `{0}`.")]
    Overlap(String),
    #[error("Coupled microstrip geometry is invalid: {0}")]
    InvalidGeometry(String),
}

#[derive(Debug, Clone)]
pub struct CoupledMicrostripParameters {
    pub z0_even_ohm: f64,
    pub z0_odd_ohm: f64,
    pub eps_eff_even: f64,
    pub eps_eff_odd: f64,
    pub coupling_coefficient: f64,
    pub system_impedance_ohm: f64,
    pub common_mode_impedance_ohm: f64,
    pub differential_impedance_ohm: f64,
    pub even_delay_ns_per_mm: f64,
    pub odd_delay_ns_per_mm: f64,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CoupledPairAnalysis {
    pub victim_net: String,
    pub aggressor_net: String,
    pub layer: String,
    pub victim_width_mm: f64,
    pub width_mm: f64,
    pub aggressor_width_mm: f64,
    pub spacing_mm: f64,
    pub nearest_overlap_mm: f64,
    pub parallel_length_mm: f64,
    pub dielectric_height_mm: f64,
    pub dielectric_er: f64,
    pub victim_reference_coverage: f64,
    pub aggressor_reference_coverage: f64,
    pub parameters: CoupledMicrostripParameters,
    pub warnings: Vec<String>,
    pub assumptions: Vec<String>,
}

/// Evaluate the static symmetric coupled-microstrip even/odd modes.
///
/// The formulas are the Hammerstad–Jensen approximation in normalized
/// quantities `u = w/h` and `g = s/h`, with the zero-thickness single-line
/// microstrip impedance. Validity range stated by the source: `0.1 <= u <= 10`
/// and `g > 0.01`.
pub fn coupled_microstrip_parameters(
    width_mm: f64,
    spacing_mm: f64,
    dielectric_height_mm: f64,
    er: f64,
) -> Result<CoupledMicrostripParameters, SignalError> {
    if !width_mm.is_finite()
        || width_mm <= 0.0
        || !spacing_mm.is_finite()
        || spacing_mm <= 0.0
        || !dielectric_height_mm.is_finite()
        || dielectric_height_mm <= 0.0
        || !er.is_finite()
        || er < 1.0
    {
        return Err(SignalError::InvalidGeometry(
            "coupled microstrip width, spacing and height must be finite/positive; epsilon_r must be at least 1"
                .to_owned(),
        ));
    }
    let u = width_mm / dielectric_height_mm;
    let g = spacing_mm / dielectric_height_mm;
    if !(0.1..=10.0).contains(&u) || g <= 0.01 {
        return Err(SignalError::InvalidGeometry(format!(
            "Hammerstad–Jensen coupled microstrip requires 0.1 ≤ w/h ≤ 10 and s/h > 0.01; got w/h = {u:.4}, s/h = {g:.4}"
        )));
    }
    let free_space_z0 = microstrip_parameters(width_mm, dielectric_height_mm, 1.0)?.z0_ohm;
    let a = 1.0
        + (1.0 / 49.0) * ((u.powi(4) + (u / 52.0).powi(2)) / (u.powi(4) + 0.432)).ln()
        + (1.0 / 18.7) * (1.0 + (u / 18.1).powi(3)).ln();
    let b = 0.564 * ((er - 0.9) / (er + 3.0)).powf(0.053);
    let phi = 0.8645 * u.powf(0.172);
    let psi = 1.0 + g / 1.45 + g.powf(2.09) / 3.95;
    let alpha = 0.5 * (-g).exp();
    let m = 0.2175
        + (4.113 + (20.36 / g).powi(6)).powf(-0.251)
        + (1.0 / 323.0) * (g.powi(10) / (1.0 + (g / 13.8).powi(10))).ln();
    let mu = g * (-g).exp() + u * (20.0 + g * g) / (10.0 + g * g);
    let phi_e = phi / (psi * (alpha * u.powf(m) + (1.0 - alpha) * u.powf(-m)));
    let z01_even = free_space_z0 / (1.0 - free_space_z0 * phi_e / ETA0_OHM);
    let f_e = (1.0 + 10.0 / mu).powf(-a * b);
    let eps_eff_even = (er + 1.0) / 2.0 + (er - 1.0) / 2.0 * f_e;
    let z0_even = z01_even / eps_eff_even.sqrt();

    let theta = 1.729 + 1.175 * (1.0 + 0.627 / (g + 0.327 * g.powf(2.17))).ln();
    let beta = 0.2306
        + (1.0 / 301.8) * (g.powi(10) / (1.0 + (g / 3.73).powi(10))).ln()
        + (1.0 / 5.3) * (1.0 + 0.646 * g.powf(1.175)).ln();
    let n = (1.0 / 17.7 + (-6.424 - 0.76 * g.ln() - (g / 0.23).powi(5)).exp())
        * ((10.0 + 68.3 * g * g) / (1.0 + 32.5 * g.powf(3.093))).ln();
    let phi_o = phi_e - (theta / psi) * (beta * u.powf(n) * u.ln()).exp();
    let z01_odd = free_space_z0 / (1.0 - free_space_z0 * phi_o / ETA0_OHM);
    let p = (-0.745 * g.powf(0.295)).exp() / g.powf(0.68).cosh();
    let r = 1.0 + 0.15 * (1.0 - (1.0 - (er - 1.0).powi(2) / 8.2).exp() / (1.0 + g.powi(-6)));
    let f_o1 = 1.0
        - (-0.179 * g.powf(0.15) - 0.328 * g.powf(r) / (1.0_f64.exp() + (g / 7.0).powf(2.8)).ln())
            .exp();
    let q = (-1.366 - g).exp();
    let f_o = f_o1 * (p * u.ln() + q * (PI * u.ln() / 10.0_f64.ln()).sin()).exp();
    let f_o_mode = f_o * (1.0 + 10.0 / u).powf(-a * b);
    let eps_eff_odd = (er + 1.0) / 2.0 + (er - 1.0) / 2.0 * f_o_mode;
    let z0_odd = z01_odd / eps_eff_odd.sqrt();

    if !z0_even.is_finite()
        || !z0_odd.is_finite()
        || z0_even <= 0.0
        || z0_odd <= 0.0
        || !eps_eff_even.is_finite()
        || !eps_eff_odd.is_finite()
        || eps_eff_even <= 0.0
        || eps_eff_odd <= 0.0
    {
        return Err(SignalError::InvalidGeometry(
            "coupled microstrip modal parameters are not finite for these dimensions".to_owned(),
        ));
    }
    let coupling_coefficient = (z0_even - z0_odd) / (z0_even + z0_odd);
    let assumptions = vec![
        "Hammerstad–Jensen symmetric coupled-microstrip even/odd-mode static formulas; validity range 0.1 ≤ w/h ≤ 10 and s/h > 0.01."
            .to_owned(),
        "Assumes two equal-width zero-thickness strips on a common homogeneous microstrip stackup. Dispersion, conductor thickness, surface finish, vias, nonuniform spacing, other coupled nets and field-solver validation are not included."
            .to_owned(),
        "The coupling coefficient is a modal parameter, not a near-end/far-end crosstalk voltage or an eye/compliance prediction."
            .to_owned(),
    ];
    Ok(CoupledMicrostripParameters {
        z0_even_ohm: z0_even,
        z0_odd_ohm: z0_odd,
        eps_eff_even,
        eps_eff_odd,
        coupling_coefficient,
        system_impedance_ohm: (z0_even * z0_odd).sqrt(),
        common_mode_impedance_ohm: z0_even / 2.0,
        differential_impedance_ohm: 2.0 * z0_odd,
        even_delay_ns_per_mm: eps_eff_even.sqrt() * C_NS_PER_MM,
        odd_delay_ns_per_mm: eps_eff_odd.sqrt() * C_NS_PER_MM,
        assumptions,
    })
}

/// Extract the nearest parallel aggressor/victim pair and its modal parameters.
pub fn analyze_coupled_microstrip(
    board: &Board,
    victim_net: &str,
    aggressor_net: &str,
    layer: &str,
) -> Result<CoupledPairAnalysis, CouplingError> {
    if victim_net.eq_ignore_ascii_case(aggressor_net) {
        return Err(CouplingError::SameNet(victim_net.to_owned()));
    }
    let victim = extract_signal_line(board, victim_net, layer).map_err(|error| {
        CouplingError::SignalExtraction {
            net: victim_net.to_owned(),
            error: error.to_string(),
        }
    })?;
    let aggressor = extract_signal_line(board, aggressor_net, layer).map_err(|error| {
        CouplingError::SignalExtraction {
            net: aggressor_net.to_owned(),
            error: error.to_string(),
        }
    })?;
    if victim.line_kind != LineKind::Microstrip || aggressor.line_kind != LineKind::Microstrip {
        return Err(CouplingError::UnsupportedLine(layer.to_owned()));
    }
    let victim_tracks = tracks_on_layer(board, layer, victim_net);
    let aggressor_tracks = tracks_on_layer(board, layer, aggressor_net);
    if victim_tracks.is_empty() || aggressor_tracks.is_empty() {
        return Err(CouplingError::UnknownNet(if victim_tracks.is_empty() {
            victim_net.to_owned()
        } else {
            aggressor_net.to_owned()
        }));
    }
    let victim_segments = segments(&victim_tracks);
    let aggressor_segments = segments(&aggressor_tracks);
    let width_sum = victim.width_mm + aggressor.width_mm;
    let mut minimum_spacing = f64::INFINITY;
    let mut nearest_overlap = 0.0;
    let mut parallel_length = 0.0;
    for victim_segment in &victim_segments {
        let mut best_overlap_for_segment: f64 = 0.0;
        for aggressor_segment in &aggressor_segments {
            let cos_angle = direction_cosine(victim_segment, aggressor_segment);
            if cos_angle.abs() < PARALLEL_ANGLE_COS {
                continue;
            }
            let overlap = projection_overlap(victim_segment, aggressor_segment);
            if overlap < MIN_PARALLEL_OVERLAP_MM {
                continue;
            }
            best_overlap_for_segment = best_overlap_for_segment.max(overlap);
            let distance = segment_distance(
                victim_segment.start,
                victim_segment.end,
                aggressor_segment.start,
                aggressor_segment.end,
            );
            let edge_spacing = distance - width_sum * 0.5;
            if edge_spacing <= 0.0 {
                return Err(CouplingError::Overlap(layer.to_owned()));
            }
            if edge_spacing < minimum_spacing {
                minimum_spacing = edge_spacing;
                nearest_overlap = overlap;
            }
        }
        parallel_length += best_overlap_for_segment;
    }
    if !minimum_spacing.is_finite() {
        return Err(CouplingError::NoParallelRun {
            victim: victim_net.to_owned(),
            aggressor: aggressor_net.to_owned(),
            layer: layer.to_owned(),
            min_overlap: MIN_PARALLEL_OVERLAP_MM,
        });
    }

    let width_mm = (victim.width_mm + aggressor.width_mm) * 0.5;
    let parameters = coupled_microstrip_parameters(
        width_mm,
        minimum_spacing,
        victim.dielectric_height_mm,
        victim.dielectric_er,
    )
    .map_err(|error| CouplingError::InvalidGeometry(error.to_string()))?;
    let mut warnings = Vec::new();
    for warning in victim.warnings.iter().chain(&aggressor.warnings) {
        if !warnings.contains(warning) {
            warnings.push(warning.clone());
        }
    }
    if (victim.width_mm - aggressor.width_mm).abs() > 0.05 * width_mm {
        warnings.push(format!(
            "Victim and aggressor widths differ ({:.3} mm vs {:.3} mm). The symmetric coupled \
             model uses their average width {:.3} mm.",
            victim.width_mm, aggressor.width_mm, width_mm
        ));
    }
    if victim.width_options_mm.len() > 1 || aggressor.width_options_mm.len() > 1 {
        warnings.push(
            "One or both nets contain multiple track widths; the coupled model uses the dominant \
             width of each net."
                .to_owned(),
        );
    }
    if victim.copper_thickness_mm.is_some() || aggressor.copper_thickness_mm.is_some() {
        warnings.push(
            "The coupled microstrip formulas assume zero conductor thickness; stackup thickness \
             is not included."
                .to_owned(),
        );
    }
    warnings.push(format!(
        "The nearest parallel edge spacing is {:.3} mm (overlap {:.2} mm); the model treats the \
         pair as a uniform coupled section and does not weight the rest of the route.",
        minimum_spacing, nearest_overlap
    ));
    warnings.push(format!(
        "Total near-parallel victim overlap is {:.2} mm; this is informational and is not used \
         to compute a NEXT/FEXT voltage in this modal model.",
        parallel_length
    ));
    let mut assumptions = parameters.assumptions.clone();
    assumptions.push(
        "Parallel spacing/overlap is extracted from the nearest nearly-parallel track segments (within 5°) of the two nets on one outer microstrip layer."
            .to_owned(),
    );
    assumptions.push(
        "The reference coverage of both extracted single-ended lines is checked independently; partial coverage is warned about, not resolved."
            .to_owned(),
    );
    Ok(CoupledPairAnalysis {
        victim_net: victim_net.to_owned(),
        aggressor_net: aggressor_net.to_owned(),
        layer: layer.to_owned(),
        victim_width_mm: victim.width_mm,
        width_mm,
        aggressor_width_mm: aggressor.width_mm,
        spacing_mm: minimum_spacing,
        nearest_overlap_mm: nearest_overlap,
        parallel_length_mm: parallel_length,
        dielectric_height_mm: victim.dielectric_height_mm,
        dielectric_er: victim.dielectric_er,
        victim_reference_coverage: victim.reference_coverage,
        aggressor_reference_coverage: aggressor.reference_coverage,
        parameters,
        warnings,
        assumptions,
    })
}

fn tracks_on_layer<'a>(board: &'a Board, layer: &str, net: &str) -> Vec<&'a Track> {
    board
        .tracks
        .iter()
        .filter(|track| track.layer == layer && track.net.as_deref() == Some(net))
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct Segment {
    start: Point,
    end: Point,
}

fn segments(tracks: &[&Track]) -> Vec<Segment> {
    let mut segments = Vec::new();
    for track in tracks {
        for pair in track.points.windows(2) {
            segments.push(Segment {
                start: pair[0],
                end: pair[1],
            });
        }
    }
    segments
}

fn direction_cosine(a: &Segment, b: &Segment) -> f64 {
    let (ax, ay) = (a.end.x - a.start.x, a.end.y - a.start.y);
    let (bx, by) = (b.end.x - b.start.x, b.end.y - b.start.y);
    let (a_len, b_len) = ((ax * ax + ay * ay).sqrt(), (bx * bx + by * by).sqrt());
    if a_len <= 0.0 || b_len <= 0.0 {
        return 0.0;
    }
    (ax * bx + ay * by) / (a_len * b_len)
}

fn projection_overlap(a: &Segment, b: &Segment) -> f64 {
    let ax = a.end.x - a.start.x;
    let ay = a.end.y - a.start.y;
    let length = (ax * ax + ay * ay).sqrt();
    if length <= 0.0 {
        return 0.0;
    }
    let ux = ax / length;
    let uy = ay / length;
    let b0 = (b.start.x - a.start.x) * ux + (b.start.y - a.start.y) * uy;
    let b1 = (b.end.x - a.start.x) * ux + (b.end.y - a.start.y) * uy;
    let (b_low, b_high) = if b0 <= b1 { (b0, b1) } else { (b1, b0) };
    let overlap = length.min(b_high) - 0.0_f64.max(b_low);
    overlap.max(0.0)
}

fn segment_distance(a0: Point, a1: Point, b0: Point, b1: Point) -> f64 {
    if segments_intersect(a0, a1, b0, b1) {
        return 0.0;
    }
    distance_to_segment(a0, b0, b1)
        .min(distance_to_segment(a1, b0, b1))
        .min(distance_to_segment(b0, a0, a1))
        .min(distance_to_segment(b1, a0, a1))
}

fn segments_intersect(a0: Point, a1: Point, b0: Point, b1: Point) -> bool {
    let d1 = orientation(a0, a1, b0);
    let d2 = orientation(a0, a1, b1);
    let d3 = orientation(b0, b1, a0);
    let d4 = orientation(b0, b1, a1);
    let epsilon = 1.0e-9;
    ((d1 > epsilon && d2 < -epsilon) || (d1 < -epsilon && d2 > epsilon))
        && ((d3 > epsilon && d4 < -epsilon) || (d3 < -epsilon && d4 > epsilon))
}

fn orientation(a: Point, b: Point, c: Point) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use circuitscope_core::{FilledPolygon, Track, TrackKind, Zone};

    #[test]
    fn coupled_microstrip_matches_the_published_example() {
        // Alumina, εr = 10, w/h = 1, s/h = 0.5:
        // Z0e ≈ 59 Ω, Z0o ≈ 37 Ω, ε_eff,e ≈ 7.28, ε_eff,o ≈ 5.82.
        let parameters = coupled_microstrip_parameters(0.5, 0.25, 0.5, 10.0).unwrap();
        assert!((parameters.z0_even_ohm - 59.0).abs() < 0.5);
        assert!((parameters.z0_odd_ohm - 37.0).abs() < 0.5);
        assert!((parameters.eps_eff_even - 7.28).abs() < 0.05);
        assert!((parameters.eps_eff_odd - 5.82).abs() < 0.05);
        assert!(parameters.coupling_coefficient > 0.0);
        assert!(parameters.coupling_coefficient < 1.0);
        assert!(
            (parameters.system_impedance_ohm
                - (parameters.z0_even_ohm * parameters.z0_odd_ohm).sqrt())
            .abs()
                < 1.0e-9
        );
    }

    #[test]
    fn rejects_out_of_range_coupled_geometry() {
        assert!(matches!(
            coupled_microstrip_parameters(0.2, 0.001, 1.0, 4.3),
            Err(SignalError::InvalidGeometry(_))
        ));
        assert!(matches!(
            coupled_microstrip_parameters(11.0, 0.2, 1.0, 4.3),
            Err(SignalError::InvalidGeometry(_))
        ));
    }

    fn fixture_pair_board() -> Board {
        let mut board = circuitscope_kicad::import_project(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb"),
        )
        .unwrap()
        .board;
        board.zones.push(Zone {
            net: Some("GND".to_owned()),
            name: Some("test bottom reference".to_owned()),
            layers: vec!["B.Cu".to_owned()],
            priority: 0,
            fill_enabled: true,
            outline: vec![vec![
                Point::new(0.0, 0.0),
                Point::new(40.0, 0.0),
                Point::new(40.0, 30.0),
                Point::new(0.0, 30.0),
            ]],
            filled: vec![FilledPolygon {
                layer: "B.Cu".to_owned(),
                points: vec![
                    Point::new(0.0, 0.0),
                    Point::new(40.0, 0.0),
                    Point::new(40.0, 30.0),
                    Point::new(0.0, 30.0),
                ],
                island: false,
            }],
        });
        board.tracks.push(Track {
            kind: TrackKind::Segment,
            start: Point::new(10.0, 5.6),
            end: Point::new(20.0, 5.6),
            mid: None,
            layer: "F.Cu".to_owned(),
            width_mm: 0.4,
            net: Some("AGGR".to_owned()),
            points: vec![Point::new(10.0, 5.6), Point::new(20.0, 5.6)],
            length_mm: 10.0,
        });
        board
    }

    #[test]
    fn extracts_the_nearest_parallel_pair_from_the_fixture() {
        let board = fixture_pair_board();
        let analysis = analyze_coupled_microstrip(&board, "VCC", "AGGR", "F.Cu").unwrap();
        assert!((analysis.width_mm - 0.4).abs() < 1.0e-9);
        assert!((analysis.spacing_mm - 0.2).abs() < 1.0e-9);
        assert!((analysis.parallel_length_mm - 10.0).abs() < 1.0e-9);
        assert!((analysis.nearest_overlap_mm - 10.0).abs() < 1.0e-9);
        assert!(analysis.parameters.z0_even_ohm > analysis.parameters.z0_odd_ohm);
        assert!(analysis.parameters.coupling_coefficient > 0.0);
    }

    #[test]
    fn imports_the_coupled_pair_fixture_and_extracts_the_aggressor() {
        let board = circuitscope_kicad::import_project(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/board_coupled_pair.kicad_pcb"),
        )
        .unwrap()
        .board;
        let analysis = analyze_coupled_microstrip(&board, "VCC", "AGGR", "F.Cu").unwrap();
        assert!((analysis.spacing_mm - 0.2).abs() < 1.0e-9);
        assert!((analysis.parallel_length_mm - 10.0).abs() < 1.0e-9);
        assert!(analysis.parameters.z0_even_ohm > analysis.parameters.z0_odd_ohm);
    }

    #[test]
    fn rejects_the_same_net_pair() {
        let board = fixture_pair_board();
        let error = analyze_coupled_microstrip(&board, "VCC", "VCC", "F.Cu").unwrap_err();
        assert!(matches!(error, CouplingError::SameNet(_)));
    }

    #[test]
    fn rejects_a_stripline_pair_for_microstrip_coupling() {
        let mut board = circuitscope_kicad::import_project(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/board_4layer_stripline.kicad_pcb"),
        )
        .unwrap()
        .board;
        board.tracks.push(Track {
            kind: TrackKind::Segment,
            start: Point::new(10.0, 11.0),
            end: Point::new(20.0, 11.0),
            mid: None,
            layer: "In1.Cu".to_owned(),
            width_mm: 0.2,
            net: Some("AGGR".to_owned()),
            points: vec![Point::new(10.0, 11.0), Point::new(20.0, 11.0)],
            length_mm: 10.0,
        });
        let error = analyze_coupled_microstrip(&board, "STRIP", "AGGR", "In1.Cu").unwrap_err();
        assert!(matches!(error, CouplingError::UnsupportedLine(_)));
    }
}
