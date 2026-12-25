//! First-order signal-integrity calculations.
//!
//! The geometry side uses simple quasi-static microstrip design equations
//! commonly attributed to Hammerstad and Jensen for an outer-layer net, and a
//! centered-stripline approximation for an inner-layer net between two
//! reference planes. The waveform side is an ideal lossless transmission-line
//! step response with source and load impedances. This is intentionally
//! narrower than a full-wave electromagnetic solver: coplanar coupling,
//! aggressive/victim crosstalk, dielectric/conductor loss, dispersion and
//! radiation are not included yet.

use std::f64::consts::PI;

use circuitscope_core::geometry::point_in_polygon;
use circuitscope_core::{Board, Point, StackupKind, Track};
use thiserror::Error;

pub(crate) const C_NS_PER_MM: f64 = 1.0e6 / 299_792_458.0;
const MAX_BOUNCES: usize = 2048;
const WAVEFORM_SAMPLES: usize = 1024;
const MAX_ELECTRICAL_LENGTH_RATIO: f64 = 200.0;
const MU0_H_PER_M: f64 = 4.0e-7 * PI;
const C_M_PER_S: f64 = 299_792_458.0;
/// Below this fraction the continuous-reference microstrip model is not
/// meaningful enough to report even as a first-order estimate.
const REFERENCE_COVERAGE_MIN: f64 = 0.50;
const REFERENCE_COVERAGE_WARN: f64 = 0.995;
const COVERAGE_SAMPLE_MM: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Microstrip,
    Stripline,
}

impl LineKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Microstrip => "Microstrip",
            Self::Stripline => "Stripline",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MicrostripParameters {
    pub z0_ohm: f64,
    pub eps_eff: f64,
    pub delay_ns_per_mm: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StriplineParameters {
    pub z0_ohm: f64,
    pub eps_eff: f64,
    pub delay_ns_per_mm: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct SignalLossSettings {
    pub frequency_hz: f64,
    pub copper_conductivity_s_m: f64,
    pub dielectric_loss_tangent: f64,
}

impl Default for SignalLossSettings {
    fn default() -> Self {
        Self {
            frequency_hz: 100.0e6,
            copper_conductivity_s_m: 5.8e7,
            dielectric_loss_tangent: 0.02,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SignalLossResult {
    pub settings: SignalLossSettings,
    pub skin_depth_um: f64,
    pub surface_resistance_ohm_sq: f64,
    pub conductor_resistance_ohm_per_m: f64,
    pub conductor_attenuation_db_per_mm: f64,
    pub dielectric_attenuation_db_per_mm: f64,
    pub total_attenuation_db_per_mm: f64,
    pub conductor_attenuation_db: f64,
    pub dielectric_attenuation_db: f64,
    pub total_attenuation_db: f64,
    pub warnings: Vec<String>,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SignalLine {
    pub net: String,
    pub layer: String,
    pub line_kind: LineKind,
    pub reference_layers: Vec<String>,
    pub length_mm: f64,
    pub width_mm: f64,
    pub width_options_mm: Vec<f64>,
    pub dielectric_height_mm: f64,
    pub dielectric_er: f64,
    pub copper_thickness_mm: Option<f64>,
    pub reference_coverage: f64,
    pub z0_ohm: f64,
    pub eps_eff: f64,
    pub delay_ns_per_mm: f64,
    pub one_way_delay_ns: f64,
    pub warnings: Vec<String>,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Termination {
    pub source_voltage_v: f64,
    pub source_impedance_ohm: f64,
    pub load_impedance_ohm: f64,
    pub rise_time_ns: f64,
}

impl Default for Termination {
    fn default() -> Self {
        Self {
            source_voltage_v: 3.3,
            source_impedance_ohm: 50.0,
            load_impedance_ohm: 1.0e6,
            rise_time_ns: 0.5,
        }
    }
}

impl Termination {
    pub fn validate(&self) -> Result<(), SignalError> {
        if !self.source_voltage_v.is_finite() {
            return Err(SignalError::InvalidVoltage);
        }
        if !self.source_impedance_ohm.is_finite()
            || self.source_impedance_ohm < 0.0
            || !self.load_impedance_ohm.is_finite()
            || self.load_impedance_ohm < 0.0
            || self.source_impedance_ohm + self.load_impedance_ohm <= 0.0
        {
            return Err(SignalError::InvalidTermination);
        }
        if !self.rise_time_ns.is_finite() || self.rise_time_ns <= 0.0 {
            return Err(SignalError::InvalidRiseTime);
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct StepResponse {
    pub line: SignalLine,
    pub termination: Termination,
    pub gamma_source: f64,
    pub gamma_load: f64,
    pub steady_state_v: f64,
    pub min_v: f64,
    pub max_v: f64,
    pub duration_ns: f64,
    pub times_ns: Vec<f64>,
    pub source_v: Vec<f64>,
    pub load_v: Vec<f64>,
    pub warnings: Vec<String>,
}

impl StepResponse {
    fn sample(values: &[f64], duration_ns: f64, time_ns: f64) -> f64 {
        if values.is_empty() || duration_ns <= 0.0 {
            return 0.0;
        }
        let fraction = (time_ns.clamp(0.0, duration_ns) / duration_ns) * (values.len() - 1) as f64;
        let low = fraction.floor() as usize;
        let high = (low + 1).min(values.len() - 1);
        let weight = fraction - low as f64;
        values[low] * (1.0 - weight) + values[high] * weight
    }

    pub fn source_at(&self, time_ns: f64) -> f64 {
        Self::sample(&self.source_v, self.duration_ns, time_ns)
    }

    pub fn load_at(&self, time_ns: f64) -> f64 {
        Self::sample(&self.load_v, self.duration_ns, time_ns)
    }

    /// Instantaneous voltage at a fractional position (`0` = source, `1` = load).
    pub fn voltage_at_position(&self, x_fraction: f64, time_ns: f64) -> f64 {
        let max_bounces = max_bounces_for(&self.line, self.duration_ns);
        series_voltage(
            &self.line,
            &self.termination,
            self.gamma_source,
            self.gamma_load,
            x_fraction.clamp(0.0, 1.0),
            time_ns.max(0.0),
            max_bounces,
        )
    }
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum SignalError {
    #[error("No signal net is selected. Select a net in the Nets tab or click a track.")]
    NoNetSelected,
    #[error("Net `{0}` was not found in the imported board.")]
    UnknownNet(String),
    #[error("Layer `{0}` is not present in the stackup.")]
    MissingStackupLayer(String),
    #[error("Layer `{0}` is not a copper layer in this board.")]
    UnsupportedLayer(String),
    #[error("Microstrip extraction requires an outer copper layer; `{0}` is an inner layer.")]
    NotOuterLayer(String),
    #[error("Stripline extraction requires an inner copper layer; `{0}` is an outer layer.")]
    NotInnerLayer(String),
    #[error("Net `{net}` has no routed tracks on layer `{layer}`.")]
    NoTracksOnLayer { net: String, layer: String },
    #[error("Signal analysis needs a stackup with copper and dielectric layers.")]
    MissingStackup,
    #[error("No inner copper reference layer was found for `{0}`.")]
    MissingReferenceLayer(String),
    #[error("Dielectric data is missing for `{0}`; thickness and epsilon_r are required.")]
    MissingDielectricData(String),
    #[error("No filled reference plane exists on `{0}`.")]
    NoReferencePlane(String),
    #[error(
        "Reference plane `{layer}` covers only {coverage:.1}% of the routed net; \
         a continuous reference plane is required for this model."
    )]
    ReferencePlaneCoverage { layer: String, coverage: f64 },
    #[error("Signal geometry is invalid: {0}")]
    InvalidGeometry(String),
    #[error("Rise time must be finite and greater than zero.")]
    InvalidRiseTime,
    #[error(
        "Impedances must be finite and non-negative, and source plus load impedance must be positive."
    )]
    InvalidTermination,
    #[error("Source voltage must be finite.")]
    InvalidVoltage,
    #[error("Loss settings are invalid: {0}")]
    InvalidLossSettings(String),
    #[error(
        "Rise time is more than 200× the line delay; this is an electrically short interconnect. \
         Use a lumped model or a shorter rise time."
    )]
    ElectricallyShort,
    #[error("Internal signal analysis error: {0}")]
    Internal(String),
}

/// Compute zero-thickness Hammerstad–Jensen microstrip parameters.
///
/// These are the simple quasi-static design equations commonly attributed to
/// E. Hammerstad and Ø. Jensen, "Accurate Models for Microstrip Computer-Aided
/// Design" (IEEE MTT-S, 1980), not the full dispersion-aware model. Conductor
/// thickness is deliberately not included.
pub fn microstrip_parameters(
    width_mm: f64,
    dielectric_height_mm: f64,
    er: f64,
) -> Result<MicrostripParameters, SignalError> {
    if !width_mm.is_finite()
        || width_mm <= 0.0
        || !dielectric_height_mm.is_finite()
        || dielectric_height_mm <= 0.0
        || !er.is_finite()
        || er < 1.0
    {
        return Err(SignalError::InvalidGeometry(
            "width, dielectric height and epsilon_r must be finite; \
             width/height must be positive and epsilon_r at least 1"
                .to_owned(),
        ));
    }
    let ratio = width_mm / dielectric_height_mm;
    let eps_eff = if ratio <= 1.0 {
        (er + 1.0) * 0.5
            + (er - 1.0) * 0.5 * ((1.0 + 12.0 / ratio).powf(-0.5) + 0.04 * (1.0 - ratio).powi(2))
    } else {
        (er + 1.0) * 0.5 + (er - 1.0) * 0.5 * (1.0 + 12.0 / ratio).powf(-0.5)
    };
    let z0 = if ratio <= 1.0 {
        (60.0 / eps_eff.sqrt()) * (8.0 / ratio + 0.25 * ratio).ln()
    } else {
        120.0 * PI / (eps_eff.sqrt() * (ratio + 1.393 + 0.667 * (ratio + 1.444).ln()))
    };
    if !z0.is_finite() || !eps_eff.is_finite() || eps_eff <= 0.0 {
        return Err(SignalError::InvalidGeometry(
            "microstrip parameters are not finite for these dimensions".to_owned(),
        ));
    }
    let delay_ns_per_mm = eps_eff.sqrt() * C_NS_PER_MM;
    Ok(MicrostripParameters {
        z0_ohm: z0,
        eps_eff,
        delay_ns_per_mm,
    })
}

/// Compute a first-order centered-stripline impedance.
///
/// The expression used is the common IPC/NI centered-stripline approximation
/// `Z0 = 60 ln(4b / (0.67π(0.8W + T))) / sqrt(εr)`, where `b` is the total
/// separation between the two reference planes and `T` is the signal copper
/// thickness. It assumes a centered strip in a homogeneous dielectric.
pub fn stripline_parameters(
    width_mm: f64,
    reference_separation_mm: f64,
    copper_thickness_mm: f64,
    er: f64,
) -> Result<StriplineParameters, SignalError> {
    if !width_mm.is_finite()
        || width_mm <= 0.0
        || !reference_separation_mm.is_finite()
        || reference_separation_mm <= 0.0
        || !copper_thickness_mm.is_finite()
        || copper_thickness_mm < 0.0
        || !er.is_finite()
        || er < 1.0
    {
        return Err(SignalError::InvalidGeometry(
            "width, reference separation and epsilon_r must be finite; width/separation \
             must be positive, copper thickness non-negative and epsilon_r at least 1"
                .to_owned(),
        ));
    }
    let effective_width = 0.8 * width_mm + copper_thickness_mm;
    let z0 =
        60.0 * (4.0 * reference_separation_mm / (0.67 * PI * effective_width)).ln() / er.sqrt();
    if !z0.is_finite() || z0 <= 0.0 {
        return Err(SignalError::InvalidGeometry(
            "stripline impedance is not finite for these dimensions".to_owned(),
        ));
    }
    let eps_eff = er;
    let delay_ns_per_mm = eps_eff.sqrt() * C_NS_PER_MM;
    Ok(StriplineParameters {
        z0_ohm: z0,
        eps_eff,
        delay_ns_per_mm,
    })
}

/// First-order conductor/dielectric attenuation at one frequency.
///
/// Conductor loss uses the skin-depth surface resistance and the TEM relation
/// `alpha_c = R'/(2 Z0)`, with a simple current-perimeter approximation:
/// microstrip `R' = Rs(1/W + 1/(W + 2h))`; stripline `R' = 1.5 Rs/W` for one
/// strip and two return planes. Dielectric loss uses the usual microstrip
/// filling-factor expression or the homogeneous stripline expression. This is
/// an order-of-magnitude design estimate, not a field-solver or eye model.
pub fn signal_loss(
    line: &SignalLine,
    settings: SignalLossSettings,
) -> Result<SignalLossResult, SignalError> {
    if !settings.frequency_hz.is_finite()
        || settings.frequency_hz <= 0.0
        || !settings.copper_conductivity_s_m.is_finite()
        || settings.copper_conductivity_s_m <= 0.0
        || !settings.dielectric_loss_tangent.is_finite()
        || settings.dielectric_loss_tangent < 0.0
    {
        return Err(SignalError::InvalidLossSettings(
            "frequency and conductivity must be finite/positive and the dielectric loss tangent must be finite/non-negative"
                .to_owned(),
        ));
    }
    if !line.width_mm.is_finite()
        || line.width_mm <= 0.0
        || !line.dielectric_height_mm.is_finite()
        || line.dielectric_height_mm <= 0.0
        || !line.eps_eff.is_finite()
        || line.eps_eff <= 0.0
        || !line.z0_ohm.is_finite()
        || line.z0_ohm <= 0.0
    {
        return Err(SignalError::InvalidGeometry(
            "loss model needs finite positive width, dielectric height, effective permittivity and impedance"
                .to_owned(),
        ));
    }
    let frequency = settings.frequency_hz;
    let conductivity = settings.copper_conductivity_s_m;
    let tan_delta = settings.dielectric_loss_tangent;
    let skin_depth_m = (1.0 / (PI * frequency * MU0_H_PER_M * conductivity)).sqrt();
    let surface_resistance = 1.0 / (conductivity * skin_depth_m);
    let width_m = line.width_mm * 1.0e-3;
    let height_m = line.dielectric_height_mm * 1.0e-3;
    let resistance_per_m = match line.line_kind {
        LineKind::Microstrip => {
            surface_resistance * (1.0 / width_m + 1.0 / (width_m + 2.0 * height_m))
        }
        LineKind::Stripline => surface_resistance * 1.5 / width_m,
    };
    let conductor_np_per_m = resistance_per_m / (2.0 * line.z0_ohm);
    let conductor_db_per_mm = conductor_np_per_m * 8.686 / 1000.0;
    let dielectric_np_per_m = match line.line_kind {
        LineKind::Microstrip => {
            if line.dielectric_er <= 1.0 + 1.0e-12 || line.eps_eff <= 1.0 + 1.0e-12 {
                0.0
            } else {
                (PI * frequency / C_M_PER_S)
                    * (line.dielectric_er / line.eps_eff.sqrt())
                    * ((line.eps_eff - 1.0) / (line.dielectric_er - 1.0))
                    * tan_delta
            }
        }
        LineKind::Stripline => (PI * frequency / C_M_PER_S) * line.eps_eff.sqrt() * tan_delta,
    };
    let dielectric_db_per_mm = dielectric_np_per_m * 8.686 / 1000.0;
    let total_db_per_mm = conductor_db_per_mm + dielectric_db_per_mm;
    let conductor_attenuation_db = conductor_db_per_mm * line.length_mm;
    let dielectric_attenuation_db = dielectric_db_per_mm * line.length_mm;
    let total_attenuation_db = total_db_per_mm * line.length_mm;
    let mut warnings = Vec::new();
    match line.copper_thickness_mm {
        Some(thickness) if thickness > 0.0 => {
            if thickness * 1.0e-3 < 2.0 * skin_depth_m {
                warnings.push(format!(
                    "Copper thickness {:.3} mm is below two skin depths ({:.3} mm at this frequency); \
                     the surface-resistance conductor estimate may overstate loss.",
                    thickness,
                    2.0 * skin_depth_m * 1000.0
                ));
            }
        }
        _ => warnings.push(
            "Signal copper thickness is unknown; the surface-resistance conductor estimate assumes a \
             thick conductor."
                .to_owned(),
        ),
    }
    if line.line_kind == LineKind::Stripline && line.reference_layers.len() > 1 {
        warnings.push(
            "The stripline conductor estimate treats both return planes as identical and in parallel."
                .to_owned(),
        );
    }
    Ok(SignalLossResult {
        settings,
        skin_depth_um: skin_depth_m * 1.0e6,
        surface_resistance_ohm_sq: surface_resistance,
        conductor_resistance_ohm_per_m: resistance_per_m,
        conductor_attenuation_db_per_mm: conductor_db_per_mm,
        dielectric_attenuation_db_per_mm: dielectric_db_per_mm,
        total_attenuation_db_per_mm: total_db_per_mm,
        conductor_attenuation_db,
        dielectric_attenuation_db,
        total_attenuation_db,
        warnings,
        assumptions: vec![
            "First-order attenuation at the user-set frequency, conductivity and dielectric loss tangent; conductivity/tanδ are user assumptions, not extracted stackup data."
                .to_owned(),
            "Conductor loss uses αc = R'/(2Z0) with skin-depth surface resistance; microstrip R' = Rs(1/W + 1/(W+2h)), stripline R' = 1.5 Rs/W."
                .to_owned(),
            "Dielectric loss uses the standard microstrip filling-factor formula or the homogeneous TEM stripline expression."
                .to_owned(),
            "No surface roughness, finite-thickness correction, edge-current concentration, dispersion, solder mask, radiation, vias/connectors, NEXT/FEXT or eye-diagram analysis is included."
                .to_owned(),
        ],
    })
}

/// Track length per copper layer for a net, in physical top-to-bottom order.
pub fn net_layer_lengths(board: &Board, net: &str) -> Vec<(String, f64)> {
    board
        .copper_layers
        .iter()
        .filter_map(|layer| {
            let length: f64 = board
                .tracks
                .iter()
                .filter(|track| track.layer == *layer && track.net.as_deref() == Some(net))
                .map(|track| track.length_mm)
                .sum();
            (length > 0.0).then(|| (layer.clone(), length))
        })
        .collect()
}

/// Extract a first-order outer-layer microstrip line for a net.
pub fn extract_microstrip(
    board: &Board,
    net: &str,
    signal_layer: &str,
) -> Result<SignalLine, SignalError> {
    if !board.nets.contains_key(net)
        && !board
            .tracks
            .iter()
            .any(|track| track.net.as_deref() == Some(net))
    {
        return Err(SignalError::UnknownNet(net.to_owned()));
    }
    let copper_count = board.copper_layers.len();
    let Some(signal_index) = board.copper_index(signal_layer) else {
        return Err(SignalError::UnsupportedLayer(signal_layer.to_owned()));
    };
    let is_top = signal_index == 0;
    let is_bottom = copper_count > 1 && signal_index + 1 == copper_count;
    if !is_top && !is_bottom {
        return Err(SignalError::NotOuterLayer(signal_layer.to_owned()));
    }

    let reference_layer = if is_top {
        board.copper_layers.get(1).cloned()
    } else {
        board.copper_layers.get(copper_count - 2).cloned()
    }
    .ok_or_else(|| SignalError::MissingReferenceLayer(signal_layer.to_owned()))?;

    let tracks: Vec<&Track> = board
        .tracks
        .iter()
        .filter(|track| track.layer == signal_layer && track.net.as_deref() == Some(net))
        .collect();
    if tracks.is_empty() {
        return Err(SignalError::NoTracksOnLayer {
            net: net.to_owned(),
            layer: signal_layer.to_owned(),
        });
    }
    let length_mm: f64 = tracks.iter().map(|track| track.length_mm).sum();
    if length_mm <= 0.0 || !length_mm.is_finite() {
        return Err(SignalError::InvalidGeometry(
            "the selected net has no positive copper length".to_owned(),
        ));
    }

    let mut widths: Vec<(f64, f64)> = Vec::new();
    for track in &tracks {
        if !track.width_mm.is_finite() || track.width_mm <= 0.0 {
            return Err(SignalError::InvalidGeometry(format!(
                "track on {signal_layer} has invalid width {} mm",
                track.width_mm
            )));
        }
        if let Some((_, width_length)) = widths
            .iter_mut()
            .find(|(width, _)| (*width - track.width_mm).abs() < 1.0e-5)
        {
            *width_length += track.length_mm;
        } else {
            widths.push((track.width_mm, track.length_mm));
        }
    }
    widths.sort_by(|a, b| b.1.total_cmp(&a.1));
    let width_mm = widths[0].0;
    let width_options_mm = widths.iter().map(|(width, _)| *width).collect();
    let mut warnings = Vec::new();
    if widths.len() > 1 {
        warnings.push(format!(
            "This net has multiple widths on {signal_layer}. The first-order model uses \
             the dominant width {width_mm:.3} mm for the full routed length."
        ));
    }

    let (dielectric_height_mm, dielectric_er) =
        dielectric_between(board, signal_layer, &reference_layer)?;
    let copper_thickness_mm = board
        .stackup
        .iter()
        .find(|layer| matches!(layer.kind, StackupKind::Copper) && layer.name == signal_layer)
        .and_then(|layer| layer.thickness_mm);

    let reference_coverage = reference_plane_coverage(board, &tracks, &reference_layer);
    if reference_coverage <= 0.0 {
        return Err(SignalError::NoReferencePlane(reference_layer));
    }
    if reference_coverage < REFERENCE_COVERAGE_MIN {
        return Err(SignalError::ReferencePlaneCoverage {
            layer: reference_layer,
            coverage: reference_coverage * 100.0,
        });
    }
    if reference_coverage < REFERENCE_COVERAGE_WARN {
        warnings.push(format!(
            "Reference plane {reference_layer} covers only {:.1}% of the routed net. This is a \
             first-order estimate; impedance and delay may be very different where the reference \
             is interrupted.",
            reference_coverage * 100.0
        ));
    }

    let parameters = microstrip_parameters(width_mm, dielectric_height_mm, dielectric_er)?;
    if let Some(thickness) = copper_thickness_mm
        && thickness > 0.0
    {
        warnings.push(format!(
            "The closed-form microstrip model assumes zero conductor thickness; the stackup \
             copper thickness ({thickness:.3} mm) is not included."
        ));
    }
    let one_way_delay_ns = length_mm * parameters.delay_ns_per_mm;
    let assumptions = vec![
        "Quasi-static zero-thickness Hammerstad–Jensen microstrip model.".to_owned(),
        "Length is the total routed copper length of this net on the selected layer; \
         branches, stubs, vias and other layers are not resolved."
            .to_owned(),
        "The reference is the nearest inward copper layer and is assumed continuous across \
         the routed net; coplanar copper, solder mask, surface finish, dispersion and radiation \
         are not modeled."
            .to_owned(),
        "Reflection waveforms use an ideal lossless TEM line with the user-specified source/load \
         impedances and rise time."
            .to_owned(),
    ];

    Ok(SignalLine {
        net: net.to_owned(),
        layer: signal_layer.to_owned(),
        line_kind: LineKind::Microstrip,
        reference_layers: vec![reference_layer],
        length_mm,
        width_mm,
        width_options_mm,
        dielectric_height_mm,
        dielectric_er,
        copper_thickness_mm,
        reference_coverage,
        z0_ohm: parameters.z0_ohm,
        eps_eff: parameters.eps_eff,
        delay_ns_per_mm: parameters.delay_ns_per_mm,
        one_way_delay_ns,
        warnings,
        assumptions,
    })
}

/// Extract a first-order inner-layer stripline between the two nearest copper
/// reference layers.
pub fn extract_stripline(
    board: &Board,
    net: &str,
    signal_layer: &str,
) -> Result<SignalLine, SignalError> {
    if !board.nets.contains_key(net)
        && !board
            .tracks
            .iter()
            .any(|track| track.net.as_deref() == Some(net))
    {
        return Err(SignalError::UnknownNet(net.to_owned()));
    }
    let copper_count = board.copper_layers.len();
    let Some(signal_index) = board.copper_index(signal_layer) else {
        return Err(SignalError::UnsupportedLayer(signal_layer.to_owned()));
    };
    if signal_index == 0 || signal_index + 1 == copper_count {
        return Err(SignalError::NotInnerLayer(signal_layer.to_owned()));
    }
    let above = board.copper_layers[signal_index - 1].clone();
    let below = board.copper_layers[signal_index + 1].clone();

    let tracks: Vec<&Track> = board
        .tracks
        .iter()
        .filter(|track| track.layer == signal_layer && track.net.as_deref() == Some(net))
        .collect();
    if tracks.is_empty() {
        return Err(SignalError::NoTracksOnLayer {
            net: net.to_owned(),
            layer: signal_layer.to_owned(),
        });
    }
    let length_mm: f64 = tracks.iter().map(|track| track.length_mm).sum();
    if length_mm <= 0.0 || !length_mm.is_finite() {
        return Err(SignalError::InvalidGeometry(
            "the selected net has no positive copper length".to_owned(),
        ));
    }

    let mut widths: Vec<(f64, f64)> = Vec::new();
    for track in &tracks {
        if !track.width_mm.is_finite() || track.width_mm <= 0.0 {
            return Err(SignalError::InvalidGeometry(format!(
                "track on {signal_layer} has invalid width {} mm",
                track.width_mm
            )));
        }
        if let Some((_, width_length)) = widths
            .iter_mut()
            .find(|(width, _)| (*width - track.width_mm).abs() < 1.0e-5)
        {
            *width_length += track.length_mm;
        } else {
            widths.push((track.width_mm, track.length_mm));
        }
    }
    widths.sort_by(|a, b| b.1.total_cmp(&a.1));
    let width_mm = widths[0].0;
    let width_options_mm = widths.iter().map(|(width, _)| *width).collect();
    let mut warnings = Vec::new();
    if widths.len() > 1 {
        warnings.push(format!(
            "This net has multiple widths on {signal_layer}. The first-order model uses \
             the dominant width {width_mm:.3} mm for the full routed length."
        ));
    }

    let (height_above_mm, er_above) = dielectric_between(board, signal_layer, &above)?;
    let (height_below_mm, er_below) = dielectric_between(board, signal_layer, &below)?;
    let copper_thickness_mm = board
        .stackup
        .iter()
        .find(|layer| matches!(layer.kind, StackupKind::Copper) && layer.name == signal_layer)
        .and_then(|layer| layer.thickness_mm);
    let trace_thickness_mm = match copper_thickness_mm {
        Some(thickness) if thickness > 0.0 => thickness,
        _ => {
            warnings.push(
                "Signal-layer copper thickness is missing or non-positive; the stripline \
                 approximation uses T = 0 for the strip width and reference separation."
                    .to_owned(),
            );
            0.0
        }
    };
    let separation_mm = height_above_mm + trace_thickness_mm + height_below_mm;
    let dielectric_er = (height_above_mm * er_above + height_below_mm * er_below)
        / (height_above_mm + height_below_mm);
    if (height_above_mm - height_below_mm).abs() > 1.0e-6 || (er_above - er_below).abs() > 1.0e-6 {
        warnings.push(
            "The two reference-plane spacings or permittivities differ. The centered-stripline \
             approximation uses total separation and a thickness-weighted average εr; the real \
             field distribution is not symmetric."
                .to_owned(),
        );
    }

    let coverage_above = reference_plane_coverage(board, &tracks, &above);
    let coverage_below = reference_plane_coverage(board, &tracks, &below);
    if coverage_above <= 0.0 {
        return Err(SignalError::NoReferencePlane(above));
    }
    if coverage_below <= 0.0 {
        return Err(SignalError::NoReferencePlane(below));
    }
    if coverage_above < REFERENCE_COVERAGE_MIN {
        return Err(SignalError::ReferencePlaneCoverage {
            layer: above,
            coverage: coverage_above * 100.0,
        });
    }
    if coverage_below < REFERENCE_COVERAGE_MIN {
        return Err(SignalError::ReferencePlaneCoverage {
            layer: below,
            coverage: coverage_below * 100.0,
        });
    }
    if coverage_above < REFERENCE_COVERAGE_WARN {
        warnings.push(format!(
            "Reference plane {above} covers {:.1}% of the routed net. This stripline result is a \
             first-order estimate; impedance and delay may differ where the reference is interrupted.",
            coverage_above * 100.0
        ));
    }
    if coverage_below < REFERENCE_COVERAGE_WARN {
        warnings.push(format!(
            "Reference plane {below} covers {:.1}% of the routed net. This stripline result is a \
             first-order estimate; impedance and delay may differ where the reference is interrupted.",
            coverage_below * 100.0
        ));
    }

    let parameters =
        stripline_parameters(width_mm, separation_mm, trace_thickness_mm, dielectric_er)?;
    let reference_coverage = coverage_above.min(coverage_below);
    let one_way_delay_ns = length_mm * parameters.delay_ns_per_mm;
    let assumptions = vec![
        "First-order centered-stripline approximation using total reference separation \
         h_above + T + h_below and a thickness-weighted average εr."
            .to_owned(),
        "The nearest copper layers above and below are assumed to be continuous reference \
         planes; asymmetry, coplanar copper, dispersion, radiation and dielectric/conductor \
         loss are not modeled."
            .to_owned(),
        "Length is the total routed copper length of this net on the selected layer; \
         branches, stubs, vias and other layers are not resolved."
            .to_owned(),
        "Reflection waveforms use an ideal lossless TEM line with the user-specified source/load \
         impedances and rise time."
            .to_owned(),
    ];

    Ok(SignalLine {
        net: net.to_owned(),
        layer: signal_layer.to_owned(),
        line_kind: LineKind::Stripline,
        reference_layers: vec![above, below],
        length_mm,
        width_mm,
        width_options_mm,
        dielectric_height_mm: separation_mm,
        dielectric_er,
        copper_thickness_mm,
        reference_coverage,
        z0_ohm: parameters.z0_ohm,
        eps_eff: parameters.eps_eff,
        delay_ns_per_mm: parameters.delay_ns_per_mm,
        one_way_delay_ns,
        warnings,
        assumptions,
    })
}

/// Dispatch a first-order extraction for an outer microstrip or an inner
/// stripline.
pub fn extract_signal_line(
    board: &Board,
    net: &str,
    signal_layer: &str,
) -> Result<SignalLine, SignalError> {
    let Some(index) = board.copper_index(signal_layer) else {
        return Err(SignalError::UnsupportedLayer(signal_layer.to_owned()));
    };
    if index == 0 || index + 1 == board.copper_layers.len() {
        extract_microstrip(board, net, signal_layer)
    } else {
        extract_stripline(board, net, signal_layer)
    }
}

/// Simulate the source and load waveforms of an ideal lossless line driven by
/// a finite-rise-time step.
pub fn simulate_step_response(
    line: &SignalLine,
    termination: Termination,
) -> Result<StepResponse, SignalError> {
    if !line.z0_ohm.is_finite()
        || line.z0_ohm <= 0.0
        || !line.one_way_delay_ns.is_finite()
        || line.one_way_delay_ns <= 0.0
    {
        return Err(SignalError::InvalidGeometry(
            "line impedance and delay must be finite and positive".to_owned(),
        ));
    }
    termination.validate()?;
    let td = line.one_way_delay_ns;
    if termination.rise_time_ns > td * MAX_ELECTRICAL_LENGTH_RATIO {
        return Err(SignalError::ElectricallyShort);
    }
    let gamma_source = (termination.source_impedance_ohm - line.z0_ohm)
        / (termination.source_impedance_ohm + line.z0_ohm);
    let gamma_load = (termination.load_impedance_ohm - line.z0_ohm)
        / (termination.load_impedance_ohm + line.z0_ohm);
    let steady_state_v = termination.source_voltage_v * termination.load_impedance_ohm
        / (termination.source_impedance_ohm + termination.load_impedance_ohm);
    let duration_ns = (td * 12.0).max(termination.rise_time_ns * 6.0);
    let max_bounces = max_bounces_for(line, duration_ns);

    let mut times_ns = Vec::with_capacity(WAVEFORM_SAMPLES);
    let mut source_v = Vec::with_capacity(WAVEFORM_SAMPLES);
    let mut load_v = Vec::with_capacity(WAVEFORM_SAMPLES);
    for index in 0..WAVEFORM_SAMPLES {
        let time = duration_ns * index as f64 / (WAVEFORM_SAMPLES - 1) as f64;
        times_ns.push(time);
        source_v.push(series_voltage(
            line,
            &termination,
            gamma_source,
            gamma_load,
            0.0,
            time,
            max_bounces,
        ));
        load_v.push(series_voltage(
            line,
            &termination,
            gamma_source,
            gamma_load,
            1.0,
            time,
            max_bounces,
        ));
    }
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for value in source_v.iter().chain(load_v.iter()) {
        min_v = min_v.min(*value);
        max_v = max_v.max(*value);
    }
    Ok(StepResponse {
        line: line.clone(),
        termination,
        gamma_source,
        gamma_load,
        steady_state_v,
        min_v: min_v.min(0.0),
        max_v: max_v.max(0.0),
        duration_ns,
        times_ns,
        source_v,
        load_v,
        warnings: Vec::new(),
    })
}

fn dielectric_between(
    board: &Board,
    signal_layer: &str,
    reference_layer: &str,
) -> Result<(f64, f64), SignalError> {
    if board.stackup.is_empty() {
        return Err(SignalError::MissingStackup);
    }
    let signal_position = stackup_copper_position(board, signal_layer)
        .ok_or_else(|| SignalError::MissingStackupLayer(signal_layer.to_owned()))?;
    let reference_position = stackup_copper_position(board, reference_layer)
        .ok_or_else(|| SignalError::MissingStackupLayer(reference_layer.to_owned()))?;
    if signal_position == reference_position {
        return Err(SignalError::InvalidGeometry(
            "signal and reference copper layers are the same layer".to_owned(),
        ));
    }
    let (low, high) = if signal_position < reference_position {
        (signal_position, reference_position)
    } else {
        (reference_position, signal_position)
    };
    let mut thickness_mm = 0.0;
    let mut weighted_er = 0.0;
    let mut found_dielectric = false;
    for layer in &board.stackup[low + 1..high] {
        if !matches!(layer.kind, StackupKind::Dielectric) {
            continue;
        }
        found_dielectric = true;
        let Some(thickness) = layer.thickness_mm.filter(|value| *value > 0.0) else {
            return Err(SignalError::MissingDielectricData(layer.name.clone()));
        };
        let Some(er) = layer
            .epsilon_r
            .filter(|value| value.is_finite() && *value >= 1.0)
        else {
            return Err(SignalError::MissingDielectricData(layer.name.clone()));
        };
        thickness_mm += thickness;
        weighted_er += thickness * er;
    }
    if !found_dielectric || thickness_mm <= 0.0 {
        return Err(SignalError::MissingStackup);
    }
    Ok((thickness_mm, weighted_er / thickness_mm))
}

fn stackup_copper_position(board: &Board, layer_name: &str) -> Option<usize> {
    board
        .stackup
        .iter()
        .position(|layer| matches!(layer.kind, StackupKind::Copper) && layer.name == layer_name)
}

fn reference_plane_coverage(board: &Board, tracks: &[&Track], reference_layer: &str) -> f64 {
    let fills: Vec<&circuitscope_core::FilledPolygon> = board
        .zones
        .iter()
        .flat_map(|zone| zone.filled.iter())
        .filter(|fill| fill.layer == reference_layer)
        .collect();
    if fills.is_empty() {
        return 0.0;
    }
    let mut total = 0usize;
    let mut covered = 0usize;
    for track in tracks {
        if track.points.is_empty() {
            continue;
        }
        if track.points.len() == 1 {
            total += 1;
            if fills
                .iter()
                .any(|fill| point_in_polygon(track.points[0], &fill.points))
            {
                covered += 1;
            }
            continue;
        }
        for pair in track.points.windows(2) {
            let a = pair[0];
            let b = pair[1];
            let length = a.distance(b);
            if length <= 0.0 {
                continue;
            }
            let steps = (length / COVERAGE_SAMPLE_MM).ceil().max(1.0) as usize;
            for step in 0..=steps {
                let t = step as f64 / steps as f64;
                let point = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                total += 1;
                if fills
                    .iter()
                    .any(|fill| point_in_polygon(point, &fill.points))
                {
                    covered += 1;
                }
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        covered as f64 / total as f64
    }
}

fn max_bounces_for(line: &SignalLine, duration_ns: f64) -> usize {
    if line.one_way_delay_ns <= 0.0 {
        return 0;
    }
    (((duration_ns / (2.0 * line.one_way_delay_ns)).ceil() as usize) + 16).min(MAX_BOUNCES)
}

fn edge(time_ns: f64, rise_ns: f64) -> f64 {
    if time_ns <= 0.0 {
        0.0
    } else if time_ns >= rise_ns {
        1.0
    } else {
        0.5 * (1.0 - (PI * time_ns / rise_ns).cos())
    }
}

fn series_voltage(
    line: &SignalLine,
    termination: &Termination,
    gamma_source: f64,
    gamma_load: f64,
    x_fraction: f64,
    time_ns: f64,
    max_bounces: usize,
) -> f64 {
    let td = line.one_way_delay_ns;
    let input_divider = line.z0_ohm / (termination.source_impedance_ohm + line.z0_ohm);
    let launch = termination.source_voltage_v * input_divider;
    let mut voltage = 0.0;
    let mut reflection = 1.0;
    for bounce in 0..max_bounces {
        let forward_arrival = (2.0 * bounce as f64 + x_fraction) * td;
        let backward_arrival = (2.0 * bounce as f64 + 2.0 - x_fraction) * td;
        if forward_arrival > time_ns && backward_arrival > time_ns {
            break;
        }
        if forward_arrival <= time_ns {
            voltage +=
                launch * reflection * edge(time_ns - forward_arrival, termination.rise_time_ns);
        }
        if backward_arrival <= time_ns {
            voltage += launch
                * gamma_load
                * reflection
                * edge(time_ns - backward_arrival, termination.rise_time_ns);
        }
        reflection *= gamma_load * gamma_source;
        if reflection.abs() < 1.0e-18 {
            break;
        }
    }
    voltage
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use circuitscope_core::{FilledPolygon, StackupKind, Track, TrackKind, Zone};

    fn fixture_board() -> Board {
        circuitscope_kicad::import_project(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb"),
        )
        .unwrap()
        .board
    }

    fn fixture_with_bottom_plane() -> Board {
        let mut board = fixture_board();
        board.zones.push(Zone {
            net: Some("GND".to_owned()),
            name: Some("test reference plane".to_owned()),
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
        board
    }

    fn fixture_stripline_board() -> Board {
        let mut board = fixture_board();
        board.copper_layers = vec![
            "F.Cu".to_owned(),
            "In1.Cu".to_owned(),
            "In2.Cu".to_owned(),
            "B.Cu".to_owned(),
        ];
        let layer = |name: &str, kind: StackupKind, thickness: f64, er: Option<f64>| {
            circuitscope_core::StackupLayer {
                name: name.to_owned(),
                kind,
                type_name: match kind {
                    StackupKind::Copper => Some("copper".to_owned()),
                    StackupKind::Dielectric => Some("prepreg".to_owned()),
                    _ => None,
                },
                thickness_mm: Some(thickness),
                material: matches!(kind, StackupKind::Dielectric).then(|| "FR4".to_owned()),
                epsilon_r: er,
                loss_tangent: matches!(kind, StackupKind::Dielectric).then_some(0.02),
                color: None,
            }
        };
        board.stackup = vec![
            layer("F.Cu", StackupKind::Copper, 0.035, None),
            layer("dielectric 1", StackupKind::Dielectric, 0.2, Some(4.3)),
            layer("In1.Cu", StackupKind::Copper, 0.0175, None),
            layer("dielectric 2", StackupKind::Dielectric, 0.2, Some(4.3)),
            layer("In2.Cu", StackupKind::Copper, 0.0175, None),
            layer("dielectric 3", StackupKind::Dielectric, 0.2, Some(4.3)),
            layer("B.Cu", StackupKind::Copper, 0.035, None),
        ];
        board.tracks.push(Track {
            kind: TrackKind::Segment,
            start: Point::new(0.0, 0.0),
            end: Point::new(10.0, 0.0),
            mid: None,
            layer: "In1.Cu".to_owned(),
            width_mm: 0.2,
            net: Some("STRIP".to_owned()),
            points: vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)],
            length_mm: 10.0,
        });
        let plane = |layer: &str| Zone {
            net: Some("GND".to_owned()),
            name: Some("test reference plane".to_owned()),
            layers: vec![layer.to_owned()],
            priority: 0,
            fill_enabled: true,
            outline: vec![vec![
                Point::new(-1.0, -1.0),
                Point::new(11.0, -1.0),
                Point::new(11.0, 1.0),
                Point::new(-1.0, 1.0),
            ]],
            filled: vec![FilledPolygon {
                layer: layer.to_owned(),
                points: vec![
                    Point::new(-1.0, -1.0),
                    Point::new(11.0, -1.0),
                    Point::new(11.0, 1.0),
                    Point::new(-1.0, 1.0),
                ],
                island: false,
            }],
        };
        board.zones = vec![plane("F.Cu"), plane("In2.Cu")];
        board
    }

    fn line() -> SignalLine {
        let parameters = microstrip_parameters(0.392, 0.2, 4.3).unwrap();
        SignalLine {
            net: "TEST".to_owned(),
            layer: "F.Cu".to_owned(),
            line_kind: LineKind::Microstrip,
            reference_layers: vec!["B.Cu".to_owned()],
            length_mm: 10.0,
            width_mm: 0.392,
            width_options_mm: vec![0.392],
            dielectric_height_mm: 0.2,
            dielectric_er: 4.3,
            copper_thickness_mm: Some(0.035),
            reference_coverage: 1.0,
            z0_ohm: parameters.z0_ohm,
            eps_eff: parameters.eps_eff,
            delay_ns_per_mm: parameters.delay_ns_per_mm,
            one_way_delay_ns: 1.0,
            warnings: Vec::new(),
            assumptions: Vec::new(),
        }
    }

    #[test]
    fn microstrip_parameters_match_the_published_example() {
        // Regression anchor from the published FR-4 worked example: εr = 4.3,
        // h = 0.2 mm, W = 0.392 mm -> 50.0 Ω and εeff = 3.27.
        let parameters = microstrip_parameters(0.392, 0.2, 4.3).unwrap();
        assert!(
            (parameters.z0_ohm - 50.0).abs() < 0.3,
            "expected about 50 ohm, got {}",
            parameters.z0_ohm
        );
        assert!(
            (parameters.eps_eff - 3.27).abs() < 0.02,
            "expected effective permittivity near 3.27, got {}",
            parameters.eps_eff
        );
    }

    #[test]
    fn first_order_loss_matches_the_standard_microstrip_equations() {
        let line = line();
        let settings = SignalLossSettings {
            frequency_hz: 1.0e9,
            copper_conductivity_s_m: 5.8e7,
            dielectric_loss_tangent: 0.02,
        };
        let loss = signal_loss(&line, settings).unwrap();
        assert!((loss.skin_depth_um - 2.0898068).abs() < 1.0e-5);
        assert!((loss.surface_resistance_ohm_sq - 0.0082502265).abs() < 1.0e-9);
        assert!((loss.conductor_attenuation_db_per_mm - 0.00273252).abs() < 1.0e-5);
        assert!((loss.dielectric_attenuation_db_per_mm - 0.00297624).abs() < 1.0e-5);
        assert!(loss.total_attenuation_db > 0.0);
        assert!(
            (loss.total_attenuation_db - loss.total_attenuation_db_per_mm * line.length_mm).abs()
                < 1.0e-12
        );
    }

    #[test]
    fn loss_handles_stripline_zero_tangent_and_missing_thickness() {
        let settings = SignalLossSettings {
            frequency_hz: 1.0e9,
            copper_conductivity_s_m: 5.8e7,
            dielectric_loss_tangent: 0.02,
        };
        let mut stripline = line();
        stripline.line_kind = LineKind::Stripline;
        stripline.dielectric_height_mm = 0.4175;
        stripline.width_mm = 0.2;
        stripline.z0_ohm = 43.325350;
        stripline.eps_eff = 4.3;
        stripline.reference_layers = vec!["F.Cu".to_owned(), "In2.Cu".to_owned()];
        let loss = signal_loss(&stripline, settings).unwrap();
        assert!((loss.conductor_attenuation_db_per_mm - 0.00620262).abs() < 1.0e-5);
        assert!((loss.dielectric_attenuation_db_per_mm - 0.00377497).abs() < 1.0e-5);

        let mut no_dielectric_loss = line();
        no_dielectric_loss.copper_thickness_mm = None;
        let loss = signal_loss(
            &no_dielectric_loss,
            SignalLossSettings {
                dielectric_loss_tangent: 0.0,
                ..settings
            },
        )
        .unwrap();
        assert_eq!(loss.dielectric_attenuation_db_per_mm, 0.0);
        assert!(
            loss.warnings
                .iter()
                .any(|warning| warning.contains("thickness is unknown"))
        );
        assert!(matches!(
            signal_loss(
                &no_dielectric_loss,
                SignalLossSettings {
                    frequency_hz: 0.0,
                    ..settings
                }
            ),
            Err(SignalError::InvalidLossSettings(_))
        ));
    }

    #[test]
    fn stripline_parameters_match_the_centered_stripline_approximation() {
        let parameters = stripline_parameters(0.2, 0.4175, 0.0175, 4.3).unwrap();
        assert!(
            (parameters.z0_ohm - 43.325350).abs() < 0.001,
            "expected about 43.325 ohm, got {}",
            parameters.z0_ohm
        );
        assert!((parameters.eps_eff - 4.3).abs() < 1.0e-9);
        assert!((parameters.delay_ns_per_mm - 4.3_f64.sqrt() * C_NS_PER_MM).abs() < 1.0e-12);
    }

    #[test]
    fn extracts_an_inner_stripline_with_two_reference_planes() {
        let board = fixture_stripline_board();
        let line = extract_signal_line(&board, "STRIP", "In1.Cu").unwrap();
        assert_eq!(line.line_kind, LineKind::Stripline);
        assert_eq!(
            line.reference_layers,
            vec!["F.Cu".to_owned(), "In2.Cu".to_owned()]
        );
        assert!((line.length_mm - 10.0).abs() < 1.0e-9);
        assert!((line.width_mm - 0.2).abs() < 1.0e-9);
        assert!((line.dielectric_height_mm - 0.4175).abs() < 1.0e-9);
        assert!((line.dielectric_er - 4.3).abs() < 1.0e-9);
        assert!((line.z0_ohm - 43.325350).abs() < 0.001);
        assert!(line.reference_coverage > 0.999);
    }

    #[test]
    fn asymmetric_stripline_spacing_is_reported() {
        let mut board = fixture_stripline_board();
        board
            .stackup
            .iter_mut()
            .find(|layer| layer.name == "dielectric 2")
            .expect("second dielectric")
            .thickness_mm = Some(0.3);
        let line = extract_stripline(&board, "STRIP", "In1.Cu").unwrap();
        assert!((line.dielectric_height_mm - 0.5175).abs() < 1.0e-9);
        assert!(
            line.warnings
                .iter()
                .any(|warning| warning.contains("differ"))
        );
    }

    #[test]
    fn imports_the_four_layer_fixture_and_extracts_its_stripline() {
        let board = circuitscope_kicad::import_project(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/board_4layer_stripline.kicad_pcb"),
        )
        .unwrap()
        .board;
        let line = extract_signal_line(&board, "STRIP", "In1.Cu").unwrap();
        assert_eq!(line.line_kind, LineKind::Stripline);
        assert_eq!(
            line.reference_layers,
            vec!["F.Cu".to_owned(), "In2.Cu".to_owned()]
        );
        assert!((line.z0_ohm - 43.325350).abs() < 0.001);
        assert!((line.dielectric_height_mm - 0.4175).abs() < 1.0e-9);
        assert!(line.reference_coverage > 0.999);
    }

    #[test]
    fn matched_line_delays_a_step_without_ringing() {
        let line = line();
        let termination = Termination {
            source_voltage_v: 1.0,
            source_impedance_ohm: line.z0_ohm,
            load_impedance_ohm: line.z0_ohm,
            rise_time_ns: 0.2,
        };
        let waveform = simulate_step_response(&line, termination).unwrap();
        assert!(waveform.gamma_source.abs() < 1.0e-9);
        assert!(waveform.gamma_load.abs() < 1.0e-9);
        assert!(waveform.load_at(0.5) < 1.0e-6);
        assert!((waveform.load_at(1.6) - 0.5).abs() < 1.0e-6);
        assert!((waveform.load_at(5.0) - 0.5).abs() < 1.0e-6);
        assert!((waveform.steady_state_v - 0.5).abs() < 1.0e-9);
    }

    #[test]
    fn open_load_and_matched_source_double_the_step() {
        let line = line();
        let termination = Termination {
            source_voltage_v: 1.0,
            source_impedance_ohm: line.z0_ohm,
            load_impedance_ohm: 1.0e12,
            rise_time_ns: 0.2,
        };
        let waveform = simulate_step_response(&line, termination).unwrap();
        assert!((waveform.load_at(5.0) - 1.0).abs() < 1.0e-4);
        assert!((waveform.source_at(1.5) - 0.5).abs() < 1.0e-4);
        assert!((waveform.source_at(5.0) - 1.0).abs() < 1.0e-4);
        assert!(waveform.max_v > 0.999);
    }

    #[test]
    fn mismatched_line_converges_to_the_dc_divider() {
        let line = line();
        let termination = Termination {
            source_voltage_v: 1.0,
            source_impedance_ohm: 10.0,
            load_impedance_ohm: 100.0,
            rise_time_ns: 0.2,
        };
        let waveform = simulate_step_response(&line, termination).unwrap();
        let expected = 100.0 / 110.0;
        assert!(
            (waveform.load_at(11.9) - expected).abs() < 5.0e-3,
            "load settled at {}, expected {expected}",
            waveform.load_at(11.9)
        );
        assert!(
            (waveform.steady_state_v - expected).abs() < 1.0e-9,
            "steady state was {}",
            waveform.steady_state_v
        );
    }

    #[test]
    fn a_slow_edge_on_a_short_line_is_explicitly_rejected() {
        let line = SignalLine {
            one_way_delay_ns: 0.01,
            ..line()
        };
        let termination = Termination {
            rise_time_ns: 10.0,
            ..Termination::default()
        };
        assert!(matches!(
            simulate_step_response(&line, termination),
            Err(SignalError::ElectricallyShort)
        ));
    }

    #[test]
    fn extracts_microstrip_and_bottom_reference_from_a_fixture() {
        let board = fixture_with_bottom_plane();
        let extrated = extract_microstrip(&board, "VCC", "F.Cu").unwrap();
        assert_eq!(extrated.reference_layers, vec!["B.Cu".to_owned()]);
        assert!((extrated.length_mm - 16.0).abs() < 1.0e-9);
        assert!((extrated.width_mm - 0.4).abs() < 1.0e-9);
        assert!((extrated.dielectric_height_mm - 1.51).abs() < 1.0e-9);
        assert!((extrated.dielectric_er - 4.5).abs() < 1.0e-9);
        assert!(extrated.reference_coverage > 0.999);
        assert!(extrated.z0_ohm > 100.0);
    }

    #[test]
    fn missing_reference_plane_is_rejected() {
        let board = fixture_board();
        assert!(matches!(
            extract_microstrip(&board, "VCC", "F.Cu"),
            Err(SignalError::NoReferencePlane(_))
        ));
    }

    #[test]
    fn partial_reference_plane_is_reported_as_a_warning() {
        let mut board = fixture_with_bottom_plane();
        let filled = &mut board.zones.last_mut().expect("test plane").filled[0].points;
        *filled = vec![
            Point::new(0.0, 0.0),
            Point::new(15.0, 0.0),
            Point::new(15.0, 30.0),
            Point::new(0.0, 30.0),
        ];
        let line = extract_microstrip(&board, "VCC", "F.Cu").unwrap();
        assert!(line.reference_coverage > 0.5);
        assert!(line.reference_coverage < 0.995);
        assert!(
            line.warnings
                .iter()
                .any(|warning| warning.contains("Reference plane"))
        );
    }

    #[test]
    fn too_little_reference_coverage_is_rejected() {
        let mut board = fixture_with_bottom_plane();
        let filled = &mut board.zones.last_mut().expect("test plane").filled[0].points;
        *filled = vec![
            Point::new(0.0, 0.0),
            Point::new(11.0, 0.0),
            Point::new(11.0, 30.0),
            Point::new(0.0, 30.0),
        ];
        assert!(matches!(
            extract_microstrip(&board, "VCC", "F.Cu"),
            Err(SignalError::ReferencePlaneCoverage { .. })
        ));
    }

    #[test]
    fn layer_lengths_are_tracked_per_layer() {
        let board = fixture_with_bottom_plane();
        let lengths = net_layer_lengths(&board, "VCC");
        let front = lengths
            .iter()
            .find(|(layer, _)| layer == "F.Cu")
            .expect("front copper");
        assert!((front.1 - 16.0).abs() < 1.0e-9);
        assert!(
            lengths
                .iter()
                .any(|(layer, length)| layer == "B.Cu" && *length > 10.0)
        );
    }
}
