//! First-order operating-point estimation from a recognized power stage.
//!
//! This is deliberately an ideal CCM calculation. It derives switch RMS/mean
//! currents, inductor current and pulsating-capacitor-bank RMS current from
//! user-supplied terminal conditions and the topology recognized from the
//! KiCad netlist. It does not infer missing voltages/currents, inductor ripple
//! or device parameters. The result is marked with its assumptions and can be
//! used to fill only empty loss-model current fields; manual and LTspice
//! entries are preserved.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::components::{ComponentClass, ComponentRecord};
use crate::power::{LossEntry, LossModel, LossSource, OperatingProfile};
use crate::power_stage::{HalfBridge, PowerStageAnalysis, PowerTopology, StageInductor};

const EPSILON: f64 = 1.0e-9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OperatingMode {
    Buck,
    Boost,
}

impl OperatingMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Buck => "buck mode",
            Self::Boost => "boost mode",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurrentQuantity {
    #[default]
    Rms,
    Average,
}

impl CurrentQuantity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rms => "RMS",
            Self::Average => "average",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentCurrentSuggestion {
    pub reference: String,
    pub role: String,
    pub quantity: CurrentQuantity,
    pub amperes: f64,
    pub formula: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RailCurrentSuggestion {
    pub net: String,
    pub role: String,
    pub quantity: CurrentQuantity,
    pub amperes: f64,
    pub formula: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperatingPointEstimate {
    pub topology: PowerTopology,
    pub mode: OperatingMode,
    pub input_net: String,
    pub output_net: String,
    pub input_voltage_v: f64,
    pub output_voltage_v: f64,
    pub output_current_a: f64,
    pub output_power_w: f64,
    pub input_current_a: f64,
    pub duty_cycle: f64,
    pub ideal_duty_cycle: f64,
    /// Total average current in the main inductor bank.
    pub inductor_current_a: f64,
    pub component_currents: Vec<ComponentCurrentSuggestion>,
    pub rail_currents: Vec<RailCurrentSuggestion>,
    pub assumptions: Vec<String>,
    pub warnings: Vec<String>,
}

impl OperatingPointEstimate {
    pub fn component_rms(&self, reference: &str) -> Option<f64> {
        self.component_currents
            .iter()
            .filter(|suggestion| {
                suggestion.reference.eq_ignore_ascii_case(reference)
                    && suggestion.quantity == CurrentQuantity::Rms
            })
            .map(|suggestion| suggestion.amperes)
            .reduce(f64::max)
    }

    pub fn component_average(&self, reference: &str) -> Option<f64> {
        self.component_currents
            .iter()
            .filter(|suggestion| {
                suggestion.reference.eq_ignore_ascii_case(reference)
                    && suggestion.quantity == CurrentQuantity::Average
            })
            .map(|suggestion| suggestion.amperes)
            .reduce(f64::max)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppliedCurrent {
    pub reference: String,
    pub quantity: CurrentQuantity,
    pub amperes: f64,
    pub role: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SkippedCurrent {
    pub reference: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CurrentApplyReport {
    pub applied: Vec<AppliedCurrent>,
    pub skipped: Vec<SkippedCurrent>,
}

/// Estimate ideal-CCM operating currents for a recognized power stage.
pub fn estimate_operating_point(
    profile: &OperatingProfile,
    stage: &PowerStageAnalysis,
) -> Result<OperatingPointEstimate, String> {
    profile.validate().map_err(|error| error.to_string())?;
    if !matches!(
        stage.topology,
        PowerTopology::FourSwitchBuckBoost
            | PowerTopology::SynchronousBuck
            | PowerTopology::SynchronousBoost
    ) {
        return Err(format!(
            "operating-point estimation supports four-switch buck-boost and synchronous buck/boost stages; recognized topology is `{}`",
            stage.topology.label()
        ));
    }
    let input_net = single_net(&stage.input_nets, "input")?.to_owned();
    let output_net = single_net(&stage.output_nets, "output")?.to_owned();
    if input_net.eq_ignore_ascii_case(&output_net) {
        return Err("the recognized input and output nets are the same".to_owned());
    }
    let input_voltage_v = positive(profile.input_voltage_v, "input voltage")?;
    let output_voltage_v = positive(profile.output_voltage_v, "output voltage")?;
    let mut warnings = Vec::new();
    let output_current_a = output_current(profile, output_voltage_v, &mut warnings)?;
    let output_power_w = output_voltage_v * output_current_a;

    let (mode, ideal_duty_cycle) = match stage.topology {
        PowerTopology::FourSwitchBuckBoost => {
            if output_voltage_v + EPSILON < input_voltage_v {
                (OperatingMode::Buck, output_voltage_v / input_voltage_v)
            } else if output_voltage_v > input_voltage_v + EPSILON {
                (
                    OperatingMode::Boost,
                    1.0 - input_voltage_v / output_voltage_v,
                )
            } else {
                return Err(
                    "four-switch buck-boost transition mode (Vin ≈ Vout) is not modeled; supply distinct input/output voltages"
                        .to_owned(),
                );
            }
        }
        PowerTopology::SynchronousBuck => (OperatingMode::Buck, output_voltage_v / input_voltage_v),
        PowerTopology::SynchronousBoost => (
            OperatingMode::Boost,
            1.0 - input_voltage_v / output_voltage_v,
        ),
        _ => unreachable!("topology checked above"),
    };
    if !(ideal_duty_cycle > 0.0 && ideal_duty_cycle < 1.0) {
        return Err(format!(
            "terminal voltages imply an invalid ideal duty cycle ({ideal_duty_cycle:.4}) for {}",
            stage.topology.label()
        ));
    }
    let duty_cycle = match profile.duty_cycle {
        Some(duty) => {
            if !(duty > 0.0 && duty < 1.0) {
                return Err(
                    "operating-point estimation requires a duty cycle strictly between 0 and 1"
                        .to_owned(),
                );
            }
            if (duty - ideal_duty_cycle).abs() > 0.005 {
                warnings.push(format!(
                    "User-supplied duty cycle {duty:.4} differs from the ideal terminal-voltage duty {ideal_duty_cycle:.4}; the supplied duty was used."
                ));
            }
            duty
        }
        None => ideal_duty_cycle,
    };

    let inductor_current_a = match mode {
        OperatingMode::Buck => output_current_a,
        OperatingMode::Boost => output_current_a / (1.0 - duty_cycle),
    };
    let input_current_a = match mode {
        OperatingMode::Buck => inductor_current_a * duty_cycle,
        OperatingMode::Boost => inductor_current_a,
    };

    let mut component_currents = Vec::new();
    let main_inductors: Vec<&StageInductor> = match stage.topology {
        PowerTopology::FourSwitchBuckBoost => {
            let input_leg = find_leg(&stage.half_bridges, &input_net).ok_or_else(|| {
                format!("recognized four-switch stage has no leg on input rail `{input_net}`")
            })?;
            let output_leg = find_leg(&stage.half_bridges, &output_net).ok_or_else(|| {
                format!("recognized four-switch stage has no leg on output rail `{output_net}`")
            })?;
            match mode {
                OperatingMode::Buck => {
                    push_switch(
                        &mut component_currents,
                        input_leg,
                        true,
                        "input high-side switch",
                        inductor_current_a * duty_cycle,
                        inductor_current_a * duty_cycle.sqrt(),
                        "I_L·D",
                        "I_L·√D",
                    );
                    push_switch(
                        &mut component_currents,
                        input_leg,
                        false,
                        "input low-side switch",
                        inductor_current_a * (1.0 - duty_cycle),
                        inductor_current_a * (1.0 - duty_cycle).sqrt(),
                        "I_L·(1-D)",
                        "I_L·√(1-D)",
                    );
                    push_switch(
                        &mut component_currents,
                        output_leg,
                        true,
                        "output high-side switch (continuous in buck mode)",
                        inductor_current_a,
                        inductor_current_a,
                        "I_L",
                        "I_L",
                    );
                    push_switch(
                        &mut component_currents,
                        output_leg,
                        false,
                        "output low-side switch (off in buck mode)",
                        0.0,
                        0.0,
                        "off",
                        "off",
                    );
                }
                OperatingMode::Boost => {
                    push_switch(
                        &mut component_currents,
                        input_leg,
                        true,
                        "input high-side switch (continuous in boost mode)",
                        inductor_current_a,
                        inductor_current_a,
                        "I_L",
                        "I_L",
                    );
                    push_switch(
                        &mut component_currents,
                        input_leg,
                        false,
                        "input low-side switch (off in boost mode)",
                        0.0,
                        0.0,
                        "off",
                        "off",
                    );
                    push_switch(
                        &mut component_currents,
                        output_leg,
                        false,
                        "output low-side switch",
                        inductor_current_a * duty_cycle,
                        inductor_current_a * duty_cycle.sqrt(),
                        "I_L·D",
                        "I_L·√D",
                    );
                    push_switch(
                        &mut component_currents,
                        output_leg,
                        true,
                        "output high-side switch",
                        inductor_current_a * (1.0 - duty_cycle),
                        inductor_current_a * (1.0 - duty_cycle).sqrt(),
                        "I_L·(1-D)",
                        "I_L·√(1-D)",
                    );
                }
            }
            stage
                .inductors
                .iter()
                .filter(|inductor| inductor.bridges_switch_nodes)
                .collect()
        }
        PowerTopology::SynchronousBuck => {
            let leg = find_leg(&stage.half_bridges, &input_net)
                .ok_or_else(|| "synchronous buck leg was not found on its input rail".to_owned())?;
            push_switch(
                &mut component_currents,
                leg,
                true,
                "high-side switch",
                inductor_current_a * duty_cycle,
                inductor_current_a * duty_cycle.sqrt(),
                "I_L·D",
                "I_L·√D",
            );
            push_switch(
                &mut component_currents,
                leg,
                false,
                "low-side switch",
                inductor_current_a * (1.0 - duty_cycle),
                inductor_current_a * (1.0 - duty_cycle).sqrt(),
                "I_L·(1-D)",
                "I_L·√(1-D)",
            );
            stage
                .inductors
                .iter()
                .filter(|inductor| !inductor.bridges_switch_nodes)
                .collect()
        }
        PowerTopology::SynchronousBoost => {
            let leg = find_leg(&stage.half_bridges, &output_net).ok_or_else(|| {
                "synchronous boost leg was not found on its output rail".to_owned()
            })?;
            push_switch(
                &mut component_currents,
                leg,
                false,
                "low-side switch",
                inductor_current_a * duty_cycle,
                inductor_current_a * duty_cycle.sqrt(),
                "I_L·D",
                "I_L·√D",
            );
            push_switch(
                &mut component_currents,
                leg,
                true,
                "high-side switch",
                inductor_current_a * (1.0 - duty_cycle),
                inductor_current_a * (1.0 - duty_cycle).sqrt(),
                "I_L·(1-D)",
                "I_L·√(1-D)",
            );
            stage
                .inductors
                .iter()
                .filter(|inductor| !inductor.bridges_switch_nodes)
                .collect()
        }
        _ => unreachable!("topology checked above"),
    };
    if main_inductors.is_empty() {
        return Err(format!(
            "the recognized {} stage has no main inductor in the netlist",
            stage.topology.label()
        ));
    }
    if main_inductors.len() > 1 {
        warnings.push(format!(
            "{} main inductors are treated as parallel; per-inductor currents assume equal sharing. Use measured/current-sharing data to refine this.",
            main_inductors.len()
        ));
    }
    let per_inductor = inductor_current_a / main_inductors.len() as f64;
    for inductor in &main_inductors {
        component_currents.push(ComponentCurrentSuggestion {
            reference: inductor.reference.clone(),
            role: if inductor.bridges_switch_nodes {
                "bridging power inductor (equal-share assumption)".to_owned()
            } else {
                "main power inductor".to_owned()
            },
            quantity: CurrentQuantity::Average,
            amperes: per_inductor,
            formula: format!("I_L / {}", main_inductors.len()),
        });
        component_currents.push(ComponentCurrentSuggestion {
            reference: inductor.reference.clone(),
            role: if inductor.bridges_switch_nodes {
                "bridging power inductor (equal-share assumption)".to_owned()
            } else {
                "main power inductor".to_owned()
            },
            quantity: CurrentQuantity::Rms,
            amperes: per_inductor,
            formula: format!("I_L / {} (ripple ignored)", main_inductors.len()),
        });
    }

    let mut rail_currents = Vec::new();
    match mode {
        OperatingMode::Buck => rail_currents.push(RailCurrentSuggestion {
            net: input_net.clone(),
            role: "input capacitor bank (total RMS)".to_owned(),
            quantity: CurrentQuantity::Rms,
            amperes: inductor_current_a * (duty_cycle * (1.0 - duty_cycle)).sqrt(),
            formula: "I_L·√(D·(1-D))".to_owned(),
        }),
        OperatingMode::Boost => rail_currents.push(RailCurrentSuggestion {
            net: output_net.clone(),
            role: "output capacitor bank (total RMS)".to_owned(),
            quantity: CurrentQuantity::Rms,
            amperes: output_current_a * (duty_cycle / (1.0 - duty_cycle)).sqrt(),
            formula: "Iout·√(D/(1-D))".to_owned(),
        }),
    }

    component_currents.sort_by(|left, right| {
        left.reference
            .cmp(&right.reference)
            .then_with(|| quantity_order(left.quantity).cmp(&quantity_order(right.quantity)))
    });

    let mut assumptions = vec![
        "Ideal continuous-conduction-mode (CCM) calculation; inductor current ripple and switching transition times are not modeled."
            .to_owned(),
        "Switch RMS/mean currents and the pulsating capacitor-bank RMS current are derived from terminal conditions and the recognized topology."
            .to_owned(),
        "Switching frequency is not used for these currents without inductance/ripple data; it is still used by switching-loss terms."
            .to_owned(),
    ];
    if stage.topology == PowerTopology::FourSwitchBuckBoost {
        assumptions.push(
            "The four-switch buck/boost mode was selected from whether the specified output voltage is below or above the input voltage; transition mode is not modeled."
                .to_owned(),
        );
    }
    if profile.duty_cycle.is_some() {
        assumptions.push(
            "The user-supplied duty cycle was used; the terminal-derived ideal duty is reported for comparison."
                .to_owned(),
        );
    } else {
        assumptions.push("The ideal duty cycle was derived from the terminal voltages.".to_owned());
    }
    if stage.needs_confirmation {
        warnings.push(
            "The recognized topology or input/output rail roles require confirmation; verify them before using these currents."
                .to_owned(),
        );
    }

    Ok(OperatingPointEstimate {
        topology: stage.topology,
        mode,
        input_net,
        output_net,
        input_voltage_v,
        output_voltage_v,
        output_current_a,
        output_power_w,
        input_current_a,
        duty_cycle,
        ideal_duty_cycle,
        inductor_current_a,
        component_currents,
        rail_currents,
        assumptions,
        warnings,
    })
}

#[allow(clippy::too_many_arguments)]
fn push_switch(
    suggestions: &mut Vec<ComponentCurrentSuggestion>,
    leg: &HalfBridge,
    high_side: bool,
    role: &str,
    average: f64,
    rms: f64,
    average_formula: &str,
    rms_formula: &str,
) {
    let reference = if high_side {
        leg.high_side.clone()
    } else {
        leg.low_side.clone()
    };
    suggestions.push(ComponentCurrentSuggestion {
        reference: reference.clone(),
        role: role.to_owned(),
        quantity: CurrentQuantity::Average,
        amperes: average,
        formula: average_formula.to_owned(),
    });
    suggestions.push(ComponentCurrentSuggestion {
        reference,
        role: role.to_owned(),
        quantity: CurrentQuantity::Rms,
        amperes: rms,
        formula: rms_formula.to_owned(),
    });
}

fn quantity_order(quantity: CurrentQuantity) -> u8 {
    match quantity {
        CurrentQuantity::Average => 0,
        CurrentQuantity::Rms => 1,
    }
}

fn find_leg<'a>(legs: &'a [HalfBridge], high_rail: &str) -> Option<&'a HalfBridge> {
    legs.iter().find(|leg| leg.high_rail == high_rail)
}

fn single_net<'a>(nets: &'a [String], label: &str) -> Result<&'a str, String> {
    if nets.len() == 1 {
        Ok(nets[0].as_str())
    } else {
        Err(format!(
            "the recognized stage has {} {label} rail candidates; a unique {label} rail is required for operating-point estimation",
            nets.len()
        ))
    }
}

fn positive(value: Option<f64>, label: &str) -> Result<f64, String> {
    let value =
        value.ok_or_else(|| format!("{label} is required for operating-point estimation"))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!(
            "{label} must be finite and greater than zero for operating-point estimation"
        ));
    }
    Ok(value)
}

fn output_current(
    profile: &OperatingProfile,
    output_voltage_v: f64,
    warnings: &mut Vec<String>,
) -> Result<f64, String> {
    match (profile.output_current_a, profile.output_power_w) {
        (Some(current), Some(power)) => {
            let implied_power = output_voltage_v * current;
            if (power - implied_power).abs() > implied_power.abs().max(1.0) * 0.02 {
                warnings.push(format!(
                    "Output power {power:.4} W does not match Vout×Iout = {implied_power:.4} W; the specified output current was used."
                ));
            }
            Ok(current)
        }
        (Some(current), None) => Ok(current),
        (None, Some(power)) => Ok(power / output_voltage_v),
        (None, None) => Err(
            "output current or output power is required for operating-point estimation".to_owned(),
        ),
    }
}

/// Fill only empty current fields in model-estimated loss entries. Manual
/// entries, LTspice-derived entries and non-zero existing current fields are
/// preserved. New entries use the class-appropriate default loss model.
pub fn apply_operating_point_currents(
    estimate: &OperatingPointEstimate,
    component_classes: &BTreeMap<String, ComponentClass>,
    losses: &mut BTreeMap<String, LossEntry>,
) -> CurrentApplyReport {
    let mut report = CurrentApplyReport::default();
    let mut grouped: BTreeMap<String, (Option<f64>, Option<f64>)> = BTreeMap::new();
    for suggestion in &estimate.component_currents {
        let entry = grouped
            .entry(suggestion.reference.to_ascii_uppercase())
            .or_default();
        match suggestion.quantity {
            CurrentQuantity::Rms => {
                entry.0 = Some(entry.0.map_or(suggestion.amperes, |current| {
                    current.max(suggestion.amperes)
                }));
            }
            CurrentQuantity::Average => {
                entry.1 = Some(entry.1.map_or(suggestion.amperes, |current| {
                    current.max(suggestion.amperes)
                }));
            }
        }
    }
    for (reference, (rms, average)) in grouped {
        let Some(class) = component_classes.get(&reference).copied() else {
            report.skipped.push(SkippedCurrent {
                reference,
                reason: "unknown component class".to_owned(),
            });
            continue;
        };
        let (quantity, value) = match class {
            ComponentClass::Mosfet
            | ComponentClass::Igbt
            | ComponentClass::Inductor
            | ComponentClass::Capacitor
            | ComponentClass::Resistor => (CurrentQuantity::Rms, rms),
            ComponentClass::Diode => (CurrentQuantity::Average, average),
            _ => {
                report.skipped.push(SkippedCurrent {
                    reference,
                    reason: "class has no automatic current-fed loss model".to_owned(),
                });
                continue;
            }
        };
        let Some(value) = value else {
            report.skipped.push(SkippedCurrent {
                reference,
                reason: format!("no {} current estimate", quantity.label()),
            });
            continue;
        };
        if !value.is_finite() || value <= 0.0 {
            report.skipped.push(SkippedCurrent {
                reference,
                reason: "estimate is zero or not finite".to_owned(),
            });
            continue;
        }
        let entry = losses
            .entry(reference.clone())
            .or_insert_with(|| LossEntry::default_for_class(class));
        if entry.source != LossSource::ModelEstimate {
            report.skipped.push(SkippedCurrent {
                reference,
                reason: format!("{} entry was preserved", entry.source.label()),
            });
            continue;
        }
        let changed = match &mut entry.model {
            LossModel::Mosfet { rms_current_a, .. } if quantity == CurrentQuantity::Rms => {
                assign_if_zero(rms_current_a, value)
            }
            LossModel::Diode {
                average_current_a, ..
            } if quantity == CurrentQuantity::Average => assign_if_zero(average_current_a, value),
            LossModel::Inductor { rms_current_a, .. }
            | LossModel::Capacitor { rms_current_a, .. }
            | LossModel::Resistor { rms_current_a, .. }
                if quantity == CurrentQuantity::Rms =>
            {
                assign_if_zero(rms_current_a, value)
            }
            _ => false,
        };
        if changed {
            report.applied.push(AppliedCurrent {
                reference,
                quantity,
                amperes: value,
                role: format!("{} current", quantity.label()),
            });
        } else {
            report.skipped.push(SkippedCurrent {
                reference,
                reason: "existing current field or model type was preserved".to_owned(),
            });
        }
    }
    report
}

fn assign_if_zero(field: &mut f64, value: f64) -> bool {
    if *field == 0.0 {
        *field = value;
        true
    } else {
        false
    }
}

/// Convenience for UI: the class map used by `apply_operating_point_currents`.
pub fn component_class_map(components: &[ComponentRecord]) -> BTreeMap<String, ComponentClass> {
    components
        .iter()
        .map(|component| (component.reference.to_ascii_uppercase(), component.class))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Confidence, build_component_inventory};
    use crate::power_stage::{PowerStageAnalysis, PowerTopology, StageInductor};

    fn four_switch_stage() -> PowerStageAnalysis {
        PowerStageAnalysis {
            topology: PowerTopology::FourSwitchBuckBoost,
            confidence: Confidence::High,
            needs_confirmation: false,
            evidence: vec!["test".to_owned()],
            warnings: Vec::new(),
            half_bridges: vec![
                HalfBridge {
                    switch_node: "SW1".to_owned(),
                    high_side: "Q1".to_owned(),
                    low_side: "Q2".to_owned(),
                    high_rail: "VIN".to_owned(),
                    low_rail: "GND".to_owned(),
                    high_gate: Some("G1".to_owned()),
                    low_gate: Some("G2".to_owned()),
                },
                HalfBridge {
                    switch_node: "SW2".to_owned(),
                    high_side: "Q4".to_owned(),
                    low_side: "Q3".to_owned(),
                    high_rail: "VOUT".to_owned(),
                    low_rail: "GND".to_owned(),
                    high_gate: Some("G4".to_owned()),
                    low_gate: Some("G3".to_owned()),
                },
            ],
            inductors: vec![
                StageInductor {
                    reference: "L1".to_owned(),
                    nets: vec!["SW1".to_owned(), "SW2".to_owned()],
                    bridges_switch_nodes: true,
                },
                StageInductor {
                    reference: "L2".to_owned(),
                    nets: vec!["SW1".to_owned(), "SW2".to_owned()],
                    bridges_switch_nodes: true,
                },
            ],
            input_nets: vec!["VIN".to_owned()],
            output_nets: vec!["VOUT".to_owned()],
            ground_nets: vec!["GND".to_owned()],
            netlist_used: true,
        }
    }

    fn profile(input: f64, output: f64, current: f64) -> OperatingProfile {
        let mut profile = OperatingProfile::nominal();
        profile.input_voltage_v = Some(input);
        profile.output_voltage_v = Some(output);
        profile.output_current_a = Some(current);
        profile
    }

    fn current(
        estimate: &OperatingPointEstimate,
        reference: &str,
        quantity: CurrentQuantity,
    ) -> f64 {
        estimate
            .component_currents
            .iter()
            .find(|suggestion| suggestion.reference == reference && suggestion.quantity == quantity)
            .map(|suggestion| suggestion.amperes)
            .unwrap()
    }

    #[test]
    fn four_switch_buck_mode_currents_match_the_ideal_ccm_equations() {
        let estimate =
            estimate_operating_point(&profile(48.0, 24.0, 5.0), &four_switch_stage()).unwrap();
        assert_eq!(estimate.mode, OperatingMode::Buck);
        assert!((estimate.duty_cycle - 0.5).abs() < 1.0e-12);
        assert!((estimate.input_current_a - 2.5).abs() < 1.0e-12);
        assert!((estimate.inductor_current_a - 5.0).abs() < 1.0e-12);
        assert!(
            (current(&estimate, "Q1", CurrentQuantity::Rms) - 5.0 * 0.5_f64.sqrt()).abs() < 1.0e-9
        );
        assert!(
            (current(&estimate, "Q2", CurrentQuantity::Rms) - 5.0 * 0.5_f64.sqrt()).abs() < 1.0e-9
        );
        assert!((current(&estimate, "Q4", CurrentQuantity::Rms) - 5.0).abs() < 1.0e-9);
        assert_eq!(current(&estimate, "Q3", CurrentQuantity::Rms), 0.0);
        assert!((current(&estimate, "L1", CurrentQuantity::Rms) - 2.5).abs() < 1.0e-9);
        assert!((estimate.rail_currents[0].amperes - 2.5).abs() < 1.0e-9);
    }

    #[test]
    fn four_switch_boost_mode_currents_match_the_ideal_ccm_equations() {
        let estimate =
            estimate_operating_point(&profile(24.0, 48.0, 2.0), &four_switch_stage()).unwrap();
        assert_eq!(estimate.mode, OperatingMode::Boost);
        assert!((estimate.input_current_a - 4.0).abs() < 1.0e-12);
        assert!((current(&estimate, "Q1", CurrentQuantity::Rms) - 4.0).abs() < 1.0e-9);
        assert_eq!(current(&estimate, "Q2", CurrentQuantity::Rms), 0.0);
        assert!(
            (current(&estimate, "Q3", CurrentQuantity::Rms) - 4.0 * 0.5_f64.sqrt()).abs() < 1.0e-9
        );
        assert!(
            (current(&estimate, "Q4", CurrentQuantity::Rms) - 4.0 * 0.5_f64.sqrt()).abs() < 1.0e-9
        );
        assert!((current(&estimate, "L1", CurrentQuantity::Rms) - 2.0).abs() < 1.0e-9);
        assert!((estimate.rail_currents[0].amperes - 2.0).abs() < 1.0e-9);
    }

    #[test]
    fn output_power_can_supply_output_current_and_manual_duty_is_preserved() {
        let mut profile = profile(48.0, 24.0, 0.0);
        profile.output_current_a = None;
        profile.output_power_w = Some(120.0);
        profile.duty_cycle = Some(0.4);
        let estimate = estimate_operating_point(&profile, &four_switch_stage()).unwrap();
        assert!((estimate.output_current_a - 5.0).abs() < 1.0e-12);
        assert!((estimate.duty_cycle - 0.4).abs() < 1.0e-12);
        assert!(!estimate.warnings.is_empty());
    }

    #[test]
    fn transition_mode_and_missing_conditions_are_rejected() {
        assert!(estimate_operating_point(&profile(24.0, 24.0, 5.0), &four_switch_stage()).is_err());
        let mut profile = profile(48.0, 24.0, 5.0);
        profile.input_voltage_v = None;
        assert!(estimate_operating_point(&profile, &four_switch_stage()).is_err());
    }

    #[test]
    fn applying_currents_preserves_manual_ltspice_and_nonzero_overrides() {
        let estimate =
            estimate_operating_point(&profile(48.0, 24.0, 5.0), &four_switch_stage()).unwrap();
        let classes = BTreeMap::from([
            ("Q1".to_owned(), ComponentClass::Mosfet),
            ("Q2".to_owned(), ComponentClass::Mosfet),
            ("Q3".to_owned(), ComponentClass::Mosfet),
            ("Q4".to_owned(), ComponentClass::Mosfet),
            ("L1".to_owned(), ComponentClass::Inductor),
        ]);
        let mut losses = BTreeMap::new();
        losses.insert("Q2".to_owned(), LossEntry::manual(1.0));
        losses.insert(
            "Q3".to_owned(),
            LossEntry::from_waveform(0.5, "LTspice".to_owned()),
        );
        losses.insert(
            "Q4".to_owned(),
            LossEntry {
                model: LossModel::Mosfet {
                    rds_on_ohm: 0.01,
                    rms_current_a: 2.0,
                    eon_j: None,
                    eoff_j: None,
                    gate_charge_c: None,
                    gate_drive_voltage_v: None,
                },
                source: LossSource::ModelEstimate,
                note: None,
            },
        );
        let report = apply_operating_point_currents(&estimate, &classes, &mut losses);
        assert!(report.applied.iter().any(|entry| entry.reference == "Q1"));
        assert!(report.applied.iter().any(|entry| entry.reference == "L1"));
        assert!(report.skipped.iter().any(|entry| entry.reference == "Q2"));
        assert!(report.skipped.iter().any(|entry| entry.reference == "Q3"));
        assert!(report.skipped.iter().any(|entry| entry.reference == "Q4"));
        assert!(matches!(losses["Q2"].model, LossModel::Manual { .. }));
        assert!(matches!(losses["Q3"].model, LossModel::Manual { .. }));
        let LossModel::Mosfet { rms_current_a, .. } = &losses["Q4"].model else {
            panic!("expected MOSFET model");
        };
        assert!((*rms_current_a - 2.0).abs() < 1.0e-12);
    }

    #[test]
    fn optional_reference_four_switch_project_operating_point() {
        let Ok(board) = std::env::var("CIRCUITSCOPE_REFERENCE_POWER_BOARD") else {
            return;
        };
        let project = circuitscope_kicad::import_project(board).unwrap();
        let inventory = build_component_inventory(&project);
        let stage = inventory
            .power_stage
            .as_ref()
            .expect("power stage analysis");
        assert_eq!(stage.topology, PowerTopology::FourSwitchBuckBoost);
        assert_eq!(stage.input_nets, vec!["VIN+"]);
        assert_eq!(stage.output_nets, vec!["VOUT+"]);
        let mut profile = OperatingProfile::nominal();
        profile.input_voltage_v = Some(24.0);
        profile.output_voltage_v = Some(12.0);
        profile.output_current_a = Some(5.0);
        let estimate = estimate_operating_point(&profile, stage).unwrap();
        assert!((estimate.duty_cycle - 0.5).abs() < 1.0e-9);
        assert!((estimate.inductor_current_a - 5.0).abs() < 1.0e-9);
        println!(
            "{} / {} A / {} references",
            estimate.topology.label(),
            estimate.inductor_current_a,
            estimate.component_currents.len()
        );
    }
}
