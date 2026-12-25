use serde::{Deserialize, Serialize};

use super::PowerError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperatingProfile {
    pub name: String,
    pub input_voltage_v: Option<f64>,
    pub output_voltage_v: Option<f64>,
    pub output_current_a: Option<f64>,
    pub output_power_w: Option<f64>,
    pub switching_frequency_hz: Option<f64>,
    pub duty_cycle: Option<f64>,
    pub ambient_c: f64,
    pub cooling: Option<String>,
    pub operating_mode: Option<String>,
}

impl OperatingProfile {
    pub fn nominal() -> Self {
        Self {
            name: "Nominal".to_owned(),
            input_voltage_v: None,
            output_voltage_v: None,
            output_current_a: None,
            output_power_w: None,
            switching_frequency_hz: None,
            duty_cycle: None,
            ambient_c: 25.0,
            cooling: None,
            operating_mode: None,
        }
    }

    pub fn validate(&self) -> Result<(), PowerError> {
        for (label, value) in [
            ("input voltage", self.input_voltage_v),
            ("output voltage", self.output_voltage_v),
            ("output current", self.output_current_a),
            ("output power", self.output_power_w),
            ("switching frequency", self.switching_frequency_hz),
        ] {
            if let Some(value) = value {
                if !value.is_finite() {
                    return Err(PowerError::InvalidProfile(format!(
                        "{label} must be finite"
                    )));
                }
                if value < 0.0 {
                    return Err(PowerError::InvalidProfile(format!(
                        "{label} cannot be negative"
                    )));
                }
            }
        }
        if self.switching_frequency_hz == Some(0.0) {
            return Err(PowerError::InvalidProfile(
                "switching frequency must be greater than zero".to_owned(),
            ));
        }
        if let Some(duty) = self.duty_cycle
            && (!duty.is_finite() || !(0.0..=1.0).contains(&duty))
        {
            return Err(PowerError::InvalidProfile(
                "duty cycle must be between 0 and 1".to_owned(),
            ));
        }
        if !self.ambient_c.is_finite() {
            return Err(PowerError::InvalidProfile(
                "ambient temperature must be finite".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Suggested profile names. They intentionally contain no invented operating
/// values; the user fills the electrical conditions for the board being
/// analyzed.
pub fn profile_presets() -> Vec<OperatingProfile> {
    [
        "Nominal",
        "Light load",
        "Full load",
        "Startup",
        "Worst case",
    ]
    .into_iter()
    .map(|name| OperatingProfile {
        name: name.to_owned(),
        ..OperatingProfile::nominal()
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_operating_values() {
        let mut profile = OperatingProfile::nominal();
        profile.input_voltage_v = Some(-1.0);
        assert!(profile.validate().is_err());
        profile.input_voltage_v = Some(12.0);
        profile.duty_cycle = Some(1.2);
        assert!(profile.validate().is_err());
        profile.duty_cycle = Some(0.4);
        assert!(profile.validate().is_ok());
        profile.switching_frequency_hz = Some(0.0);
        assert!(profile.validate().is_err());
    }

    #[test]
    fn suggests_profiles_without_inventing_conditions() {
        let presets = profile_presets();
        assert_eq!(presets.len(), 5);
        assert!(
            presets
                .iter()
                .all(|profile| profile.output_current_a.is_none())
        );
    }
}
