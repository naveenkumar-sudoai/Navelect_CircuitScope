//! First-order component loss models.
//!
//! These models turn device/operating data into heat for the thermal solver.
//! They never infer a component's operating current from its rating or from a
//! net name. Missing switching/recovery/core-loss data is reported as a
//! warning and marks the estimate as incomplete.

use serde::{Deserialize, Serialize};

use crate::components::ComponentClass;

use super::PowerError;
use super::operating::OperatingProfile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LossModelKind {
    Manual,
    Mosfet,
    Diode,
    Inductor,
    Capacitor,
    Resistor,
}

impl LossModelKind {
    pub fn all() -> &'static [Self] {
        &[
            Self::Manual,
            Self::Mosfet,
            Self::Diode,
            Self::Inductor,
            Self::Capacitor,
            Self::Resistor,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual total",
            Self::Mosfet => "MOSFET conduction + switching",
            Self::Diode => "Diode forward",
            Self::Inductor => "Inductor DCR",
            Self::Capacitor => "Capacitor ESR",
            Self::Resistor => "Resistor I²R",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LossModel {
    Manual {
        watts: f64,
    },
    Mosfet {
        rds_on_ohm: f64,
        rms_current_a: f64,
        eon_j: Option<f64>,
        eoff_j: Option<f64>,
        gate_charge_c: Option<f64>,
        gate_drive_voltage_v: Option<f64>,
    },
    Diode {
        forward_voltage_v: f64,
        average_current_a: f64,
        reverse_recovery_energy_j: Option<f64>,
    },
    Inductor {
        dcr_ohm: f64,
        rms_current_a: f64,
    },
    Capacitor {
        esr_ohm: f64,
        rms_current_a: f64,
    },
    Resistor {
        resistance_ohm: f64,
        rms_current_a: f64,
    },
}

impl LossModel {
    pub fn kind(&self) -> LossModelKind {
        match self {
            Self::Manual { .. } => LossModelKind::Manual,
            Self::Mosfet { .. } => LossModelKind::Mosfet,
            Self::Diode { .. } => LossModelKind::Diode,
            Self::Inductor { .. } => LossModelKind::Inductor,
            Self::Capacitor { .. } => LossModelKind::Capacitor,
            Self::Resistor { .. } => LossModelKind::Resistor,
        }
    }

    pub fn default_for(kind: LossModelKind) -> Self {
        match kind {
            LossModelKind::Manual => Self::Manual { watts: 0.0 },
            LossModelKind::Mosfet => Self::Mosfet {
                rds_on_ohm: 0.0,
                rms_current_a: 0.0,
                eon_j: None,
                eoff_j: None,
                gate_charge_c: None,
                gate_drive_voltage_v: None,
            },
            LossModelKind::Diode => Self::Diode {
                forward_voltage_v: 0.0,
                average_current_a: 0.0,
                reverse_recovery_energy_j: None,
            },
            LossModelKind::Inductor => Self::Inductor {
                dcr_ohm: 0.0,
                rms_current_a: 0.0,
            },
            LossModelKind::Capacitor => Self::Capacitor {
                esr_ohm: 0.0,
                rms_current_a: 0.0,
            },
            LossModelKind::Resistor => Self::Resistor {
                resistance_ohm: 0.0,
                rms_current_a: 0.0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LossSource {
    Manual,
    ModelEstimate,
    LtspiceWaveform,
}

impl LossSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::ModelEstimate => "model estimate",
            Self::LtspiceWaveform => "LTspice waveform",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LossEntry {
    pub model: LossModel,
    pub source: LossSource,
    pub note: Option<String>,
}

impl LossEntry {
    pub fn default_for_class(class: ComponentClass) -> Self {
        let (model, source) = match class {
            ComponentClass::Mosfet | ComponentClass::Igbt => (
                LossModel::default_for(LossModelKind::Mosfet),
                LossSource::ModelEstimate,
            ),
            ComponentClass::Diode => (
                LossModel::default_for(LossModelKind::Diode),
                LossSource::ModelEstimate,
            ),
            ComponentClass::Inductor => (
                LossModel::default_for(LossModelKind::Inductor),
                LossSource::ModelEstimate,
            ),
            ComponentClass::Capacitor => (
                LossModel::default_for(LossModelKind::Capacitor),
                LossSource::ModelEstimate,
            ),
            ComponentClass::Resistor => (
                LossModel::default_for(LossModelKind::Resistor),
                LossSource::ModelEstimate,
            ),
            _ => (
                LossModel::default_for(LossModelKind::Manual),
                LossSource::Manual,
            ),
        };
        Self {
            model,
            source,
            note: None,
        }
    }

    pub fn manual(watts: f64) -> Self {
        Self {
            model: LossModel::Manual { watts },
            source: LossSource::Manual,
            note: None,
        }
    }

    pub fn from_waveform(watts: f64, note: String) -> Self {
        Self {
            model: LossModel::Manual { watts },
            source: LossSource::LtspiceWaveform,
            note: Some(note),
        }
    }

    /// A default model with no entered values is not considered configured;
    /// it is ignored by profile-to-thermal application and loss summaries.
    pub fn is_configured(&self) -> bool {
        match &self.model {
            LossModel::Manual { watts } => {
                self.source == LossSource::LtspiceWaveform || *watts != 0.0
            }
            LossModel::Mosfet {
                rds_on_ohm,
                rms_current_a,
                eon_j,
                eoff_j,
                gate_charge_c,
                gate_drive_voltage_v,
            } => {
                *rds_on_ohm != 0.0
                    || *rms_current_a != 0.0
                    || eon_j.is_some()
                    || eoff_j.is_some()
                    || gate_charge_c.is_some()
                    || gate_drive_voltage_v.is_some()
            }
            LossModel::Diode {
                forward_voltage_v,
                average_current_a,
                reverse_recovery_energy_j,
            } => {
                *forward_voltage_v != 0.0
                    || *average_current_a != 0.0
                    || reverse_recovery_energy_j.is_some()
            }
            LossModel::Inductor {
                dcr_ohm,
                rms_current_a,
            } => *dcr_ohm != 0.0 || *rms_current_a != 0.0,
            LossModel::Capacitor {
                esr_ohm,
                rms_current_a,
            } => *esr_ohm != 0.0 || *rms_current_a != 0.0,
            LossModel::Resistor {
                resistance_ohm,
                rms_current_a,
            } => *resistance_ohm != 0.0 || *rms_current_a != 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LossPart {
    pub label: String,
    pub watts: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LossEstimate {
    pub total_w: f64,
    pub parts: Vec<LossPart>,
    pub warnings: Vec<String>,
    /// True only when every loss term required by the selected model and the
    /// available inputs has been evaluated. Warnings describe what is missing.
    pub complete: bool,
}

/// Evaluate a component loss entry against the active operating profile.
pub fn estimate_loss(
    entry: &LossEntry,
    profile: &OperatingProfile,
) -> Result<LossEstimate, PowerError> {
    profile.validate()?;
    let model = &entry.model;
    let mut parts = Vec::new();
    let mut warnings = Vec::new();
    let mut complete = true;
    match model {
        LossModel::Manual { watts } => {
            check_non_negative("manual power", *watts)?;
            parts.push(LossPart {
                label: "Manual total".to_owned(),
                watts: *watts,
            });
        }
        LossModel::Mosfet {
            rds_on_ohm,
            rms_current_a,
            eon_j,
            eoff_j,
            gate_charge_c,
            gate_drive_voltage_v,
        } => {
            check_non_negative("RDS(on)", *rds_on_ohm)?;
            check_non_negative("MOSFET RMS current", *rms_current_a)?;
            let conduction = rms_current_a.powi(2) * rds_on_ohm;
            parts.push(LossPart {
                label: "Conduction".to_owned(),
                watts: conduction,
            });
            match (eon_j, eoff_j) {
                (Some(eon), Some(eoff)) => {
                    check_non_negative("Eon", *eon)?;
                    check_non_negative("Eoff", *eoff)?;
                    if let Some(frequency) = profile.switching_frequency_hz {
                        parts.push(LossPart {
                            label: "Switching".to_owned(),
                            watts: frequency * (eon + eoff),
                        });
                    } else {
                        warnings.push(
                            "Eon/Eoff are present but the operating profile has no switching frequency; switching loss was not included."
                                .to_owned(),
                        );
                    }
                }
                (Some(_), None) | (None, Some(_)) => {
                    warnings.push(
                        "Both Eon and Eoff are required for switching loss; switching loss was not included."
                            .to_owned(),
                    );
                }
                (None, None) => {
                    warnings.push(
                        "Switching loss was not included (Eon/Eoff not provided).".to_owned(),
                    );
                }
            }
            if let (Some(gate_charge), Some(gate_voltage)) = (gate_charge_c, gate_drive_voltage_v) {
                check_non_negative("gate charge", *gate_charge)?;
                check_non_negative("gate-drive voltage", *gate_voltage)?;
                if let Some(frequency) = profile.switching_frequency_hz {
                    parts.push(LossPart {
                        label: "Gate drive".to_owned(),
                        watts: gate_charge * gate_voltage * frequency,
                    });
                } else {
                    warnings.push(
                        "Gate charge/voltage are present but the operating profile has no switching frequency; gate-drive loss was not included."
                            .to_owned(),
                    );
                }
            } else if gate_charge_c.is_some() || gate_drive_voltage_v.is_some() {
                warnings.push(
                    "Both gate charge and gate-drive voltage are required for gate-drive loss."
                        .to_owned(),
                );
            }
            complete = false;
            warnings.push(
                "Body-diode conduction and reverse recovery are not included in this MOSFET loss model."
                    .to_owned(),
            );
        }
        LossModel::Diode {
            forward_voltage_v,
            average_current_a,
            reverse_recovery_energy_j,
        } => {
            check_non_negative("diode forward voltage", *forward_voltage_v)?;
            check_non_negative("diode average current", *average_current_a)?;
            parts.push(LossPart {
                label: "Forward conduction".to_owned(),
                watts: forward_voltage_v * average_current_a,
            });
            if let Some(energy) = reverse_recovery_energy_j {
                check_non_negative("reverse-recovery energy", *energy)?;
                if let Some(frequency) = profile.switching_frequency_hz {
                    parts.push(LossPart {
                        label: "Reverse recovery".to_owned(),
                        watts: frequency * energy,
                    });
                } else {
                    complete = false;
                    warnings.push(
                        "Reverse-recovery energy is present but the operating profile has no switching frequency; recovery loss was not included."
                            .to_owned(),
                    );
                }
            }
        }
        LossModel::Inductor {
            dcr_ohm,
            rms_current_a,
        } => {
            check_non_negative("inductor DCR", *dcr_ohm)?;
            check_non_negative("inductor RMS current", *rms_current_a)?;
            parts.push(LossPart {
                label: "DC winding".to_owned(),
                watts: dcr_ohm * rms_current_a.powi(2),
            });
            complete = false;
            warnings.push(
                "AC winding and core loss are not included (core material, flux and frequency-dependent core data are required)."
                    .to_owned(),
            );
        }
        LossModel::Capacitor {
            esr_ohm,
            rms_current_a,
        } => {
            check_non_negative("capacitor ESR", *esr_ohm)?;
            check_non_negative("capacitor RMS current", *rms_current_a)?;
            parts.push(LossPart {
                label: "ESR".to_owned(),
                watts: esr_ohm * rms_current_a.powi(2),
            });
            warnings.push(
                "ESR is treated as constant; frequency and temperature dependence are not included."
                    .to_owned(),
            );
        }
        LossModel::Resistor {
            resistance_ohm,
            rms_current_a,
        } => {
            check_non_negative("resistance", *resistance_ohm)?;
            check_non_negative("resistor RMS current", *rms_current_a)?;
            parts.push(LossPart {
                label: "I²R".to_owned(),
                watts: resistance_ohm * rms_current_a.powi(2),
            });
        }
    }
    let total_w: f64 = parts.iter().map(|part| part.watts).sum();
    if !total_w.is_finite() {
        return Err(PowerError::InvalidLossModel(
            "loss estimate is not finite".to_owned(),
        ));
    }
    Ok(LossEstimate {
        total_w,
        parts,
        warnings,
        complete,
    })
}

fn check_non_negative(label: &str, value: f64) -> Result<(), PowerError> {
    if !value.is_finite() || value < 0.0 {
        Err(PowerError::InvalidLossModel(format!(
            "{label} must be finite and non-negative"
        )))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile_with_frequency(frequency: f64) -> OperatingProfile {
        let mut profile = OperatingProfile::nominal();
        profile.switching_frequency_hz = Some(frequency);
        profile
    }

    #[test]
    fn mosfet_loss_combines_conduction_switching_and_gate_drive() {
        let entry = LossEntry {
            model: LossModel::Mosfet {
                rds_on_ohm: 0.01,
                rms_current_a: 10.0,
                eon_j: Some(10.0e-6),
                eoff_j: Some(20.0e-6),
                gate_charge_c: Some(30.0e-9),
                gate_drive_voltage_v: Some(10.0),
            },
            source: LossSource::ModelEstimate,
            note: None,
        };
        let estimate = estimate_loss(&entry, &profile_with_frequency(100_000.0)).unwrap();
        assert!((estimate.total_w - 4.03).abs() < 1.0e-9);
        assert!(!estimate.complete);
        assert!(estimate.parts.len() == 3);
    }

    #[test]
    fn missing_switching_data_is_reported() {
        let entry = LossEntry {
            model: LossModel::Mosfet {
                rds_on_ohm: 0.02,
                rms_current_a: 5.0,
                eon_j: None,
                eoff_j: None,
                gate_charge_c: None,
                gate_drive_voltage_v: None,
            },
            source: LossSource::ModelEstimate,
            note: None,
        };
        let estimate = estimate_loss(&entry, &OperatingProfile::nominal()).unwrap();
        assert!((estimate.total_w - 0.5).abs() < 1.0e-9);
        assert!(!estimate.complete);
        assert!(
            estimate
                .warnings
                .iter()
                .any(|warning| warning.contains("Switching loss"))
        );
    }

    #[test]
    fn passive_losses_use_rms_current() {
        let profile = OperatingProfile::nominal();
        let inductor = LossEntry {
            model: LossModel::Inductor {
                dcr_ohm: 0.02,
                rms_current_a: 4.0,
            },
            source: LossSource::ModelEstimate,
            note: None,
        };
        assert!((estimate_loss(&inductor, &profile).unwrap().total_w - 0.32).abs() < 1.0e-9);
        let capacitor = LossEntry {
            model: LossModel::Capacitor {
                esr_ohm: 0.05,
                rms_current_a: 2.0,
            },
            source: LossSource::ModelEstimate,
            note: None,
        };
        assert!((estimate_loss(&capacitor, &profile).unwrap().total_w - 0.2).abs() < 1.0e-9);
        let resistor = LossEntry {
            model: LossModel::Resistor {
                resistance_ohm: 0.01,
                rms_current_a: 10.0,
            },
            source: LossSource::ModelEstimate,
            note: None,
        };
        assert!((estimate_loss(&resistor, &profile).unwrap().total_w - 1.0).abs() < 1.0e-9);
    }

    #[test]
    fn negative_model_values_are_rejected() {
        let entry = LossEntry {
            model: LossModel::Capacitor {
                esr_ohm: -0.1,
                rms_current_a: 1.0,
            },
            source: LossSource::ModelEstimate,
            note: None,
        };
        assert!(estimate_loss(&entry, &OperatingProfile::nominal()).is_err());
    }
}
