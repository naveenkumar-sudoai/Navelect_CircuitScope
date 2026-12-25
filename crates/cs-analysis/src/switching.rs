//! First-order switching-loop ringing and overshoot.
//!
//! This is a lumped series R-L-C step-response model. It does not simulate the
//! switch, a nonlinear diode/MOSFET, a distributed winding or a field solver.
//! It exists so a switching-loop inductance/resistance result (for example
//! from the FastHenry loop adapter) can be turned into transparent ringing
//! metrics once the user supplies the loop capacitance and bus step.

use thiserror::Error;

#[derive(Debug, Error, Clone)]
pub enum RlcError {
    #[error("invalid RLC input: {0}")]
    InvalidInput(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RlcStepSettings {
    pub inductance_h: f64,
    pub resistance_ohm: f64,
    pub capacitance_f: f64,
    /// Ideal series-source voltage step; the output is capacitor voltage.
    pub step_voltage_v: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RlcResponseKind {
    Underdamped,
    CriticallyDamped,
    Overdamped,
}

impl RlcResponseKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Underdamped => "underdamped",
            Self::CriticallyDamped => "critically damped",
            Self::Overdamped => "overdamped",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RlcStepResponse {
    pub kind: RlcResponseKind,
    pub damping_ratio: f64,
    pub natural_frequency_hz: f64,
    pub damped_frequency_hz: f64,
    pub overshoot_percent: f64,
    pub peak_voltage_v: f64,
    pub settling_time_s: Option<f64>,
    pub assumptions: Vec<String>,
}

/// Solve the series R-L-C capacitor-voltage step response metrics.
pub fn series_rlc_step_response(settings: &RlcStepSettings) -> Result<RlcStepResponse, RlcError> {
    if !settings.inductance_h.is_finite() || settings.inductance_h <= 0.0 {
        return Err(RlcError::InvalidInput(
            "inductance must be finite and greater than zero".to_owned(),
        ));
    }
    if !settings.resistance_ohm.is_finite() || settings.resistance_ohm < 0.0 {
        return Err(RlcError::InvalidInput(
            "resistance must be finite and non-negative".to_owned(),
        ));
    }
    if !settings.capacitance_f.is_finite() || settings.capacitance_f <= 0.0 {
        return Err(RlcError::InvalidInput(
            "capacitance must be finite and greater than zero".to_owned(),
        ));
    }
    if !settings.step_voltage_v.is_finite() || settings.step_voltage_v < 0.0 {
        return Err(RlcError::InvalidInput(
            "step voltage must be finite and non-negative".to_owned(),
        ));
    }

    let alpha = settings.resistance_ohm / (2.0 * settings.inductance_h);
    let omega0 = 1.0 / (settings.inductance_h * settings.capacitance_f).sqrt();
    let damping_ratio = alpha / omega0;
    let natural_frequency_hz = omega0 / (2.0 * std::f64::consts::PI);
    let step = settings.step_voltage_v;
    let kind;
    let damped_frequency_hz;
    let overshoot_fraction;
    let peak_voltage_v;
    let settling_time_s;

    if damping_ratio < 1.0 - 1.0e-12 {
        kind = RlcResponseKind::Underdamped;
        let omega_d = omega0 * (1.0 - damping_ratio * damping_ratio).sqrt();
        damped_frequency_hz = omega_d / (2.0 * std::f64::consts::PI);
        overshoot_fraction = (-std::f64::consts::PI * damping_ratio
            / (1.0 - damping_ratio * damping_ratio).sqrt())
        .exp();
        peak_voltage_v = step * (1.0 + overshoot_fraction);
        settling_time_s = Some(4.0 / (damping_ratio * omega0));
    } else if damping_ratio <= 1.0 + 1.0e-12 {
        kind = RlcResponseKind::CriticallyDamped;
        damped_frequency_hz = 0.0;
        overshoot_fraction = 0.0;
        peak_voltage_v = step;
        settling_time_s = solve_settling_time(|t| (1.0 + omega0 * t) * (-omega0 * t).exp(), omega0);
    } else {
        kind = RlcResponseKind::Overdamped;
        damped_frequency_hz = 0.0;
        overshoot_fraction = 0.0;
        peak_voltage_v = step;
        let root = (alpha * alpha - omega0 * omega0).sqrt();
        let slow = alpha - root;
        settling_time_s = solve_settling_time(
            |t| {
                let s1 = -alpha + root;
                let s2 = -alpha - root;
                ((s2 * (s1 * t).exp()) - (s1 * (s2 * t).exp())) / (s2 - s1)
            },
            slow.max(omega0),
        );
    }
    if !damping_ratio.is_finite()
        || !natural_frequency_hz.is_finite()
        || !overshoot_fraction.is_finite()
        || !peak_voltage_v.is_finite()
    {
        return Err(RlcError::InvalidInput(
            "the RLC response is not finite for these inputs".to_owned(),
        ));
    }
    Ok(RlcStepResponse {
        kind,
        damping_ratio,
        natural_frequency_hz,
        damped_frequency_hz,
        overshoot_percent: overshoot_fraction * 100.0,
        peak_voltage_v,
        settling_time_s,
        assumptions: vec![
            "Series R-L-C network driven by an ideal voltage step; the output is capacitor voltage."
                .to_owned(),
            "Zero initial inductor current and zero initial capacitor voltage; no source impedance beyond R."
                .to_owned(),
            "Lumped model only: no switch nonlinearity, diode/MOSFET detail, component frequency dependence or distributed field effects."
                .to_owned(),
            "The 2% settling time is the 4/(ζω0) envelope estimate for underdamped cases and a numerical 2% crossing for critical/overdamped cases."
                .to_owned(),
        ],
    })
}

fn solve_settling_time<F>(response_fraction: F, rate: f64) -> Option<f64>
where
    F: Fn(f64) -> f64,
{
    if !rate.is_finite() || rate <= 0.0 {
        return None;
    }
    let mut high = 20.0 / rate;
    for _ in 0..80 {
        if response_fraction(high).abs() <= 0.02 {
            break;
        }
        high *= 2.0;
    }
    if response_fraction(high).abs() > 0.02 {
        return None;
    }
    let mut low = 0.0;
    for _ in 0..80 {
        let middle = 0.5 * (low + high);
        if response_fraction(middle).abs() > 0.02 {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(high)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(resistance_ohm: f64) -> RlcStepSettings {
        RlcStepSettings {
            inductance_h: 100.0e-9,
            resistance_ohm,
            capacitance_f: 1.0e-9,
            step_voltage_v: 1.0,
        }
    }

    #[test]
    fn underdamped_ringing_matches_closed_form_metrics() {
        let response = series_rlc_step_response(&settings(1.0)).unwrap();
        assert_eq!(response.kind, RlcResponseKind::Underdamped);
        assert!((response.damping_ratio - 0.05).abs() < 1.0e-12);
        assert!((response.natural_frequency_hz - 15_915_494.3091895).abs() < 1.0e-6);
        assert!((response.damped_frequency_hz - 15_895_587.491756).abs() < 1.0e-5);
        assert!((response.overshoot_percent - 85.4467893).abs() < 0.001);
        assert!((response.peak_voltage_v - 1.854467893).abs() < 1.0e-6);
        assert!(response.settling_time_s.unwrap() > 0.0);
    }

    #[test]
    fn critical_damping_has_no_overshoot() {
        let response = series_rlc_step_response(&settings(20.0)).unwrap();
        assert_eq!(response.kind, RlcResponseKind::CriticallyDamped);
        assert!((response.damping_ratio - 1.0).abs() < 1.0e-12);
        assert_eq!(response.overshoot_percent, 0.0);
        assert_eq!(response.damped_frequency_hz, 0.0);
        assert_eq!(response.peak_voltage_v, 1.0);
        assert!(response.settling_time_s.unwrap() > 0.0);
    }

    #[test]
    fn overdamped_has_no_ringing_and_rejects_invalid_inputs() {
        let response = series_rlc_step_response(&settings(100.0)).unwrap();
        assert_eq!(response.kind, RlcResponseKind::Overdamped);
        assert_eq!(response.overshoot_percent, 0.0);
        assert!(response.settling_time_s.unwrap() > 0.0);
        let mut invalid = settings(1.0);
        invalid.capacitance_f = 0.0;
        assert!(series_rlc_step_response(&invalid).is_err());
    }
}
