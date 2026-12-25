//! Connectivity-backed recognition of common non-isolated power stages.
//!
//! The recognizer only uses component classes and pin-to-net connectivity
//! from KiCad's netlist. It recognizes complementary high/low MOSFET legs,
//! inductors attached to switch nodes and fully bridged two-leg power stages.
//! It deliberately does not infer a topology from reference prefixes alone;
//! component-mix hints remain a separate fallback in `components`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::components::{ComponentClass, ComponentRecord, Confidence};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TopologySource {
    #[default]
    ComponentMix,
    Netlist,
}

impl TopologySource {
    pub fn label(self) -> &'static str {
        match self {
            Self::ComponentMix => "component mix",
            Self::Netlist => "KiCad netlist",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerTopology {
    FourSwitchBuckBoost,
    SynchronousBuck,
    SynchronousBoost,
    HalfBridgeInductor,
    HalfBridge,
    DualHalfBridge,
    #[default]
    Unknown,
}

impl PowerTopology {
    pub fn label(self) -> &'static str {
        match self {
            Self::FourSwitchBuckBoost => "Four-switch buck-boost",
            Self::SynchronousBuck => "Synchronous buck",
            Self::SynchronousBoost => "Synchronous boost",
            Self::HalfBridgeInductor => "Half-bridge with inductor (direction unresolved)",
            Self::HalfBridge => "Half-bridge",
            Self::DualHalfBridge => "Full-bridge / dual half-bridge",
            Self::Unknown => "Unrecognized power stage",
        }
    }

    pub fn is_recognized(self) -> bool {
        self != Self::Unknown
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HalfBridge {
    pub switch_node: String,
    pub high_side: String,
    pub low_side: String,
    pub high_rail: String,
    pub low_rail: String,
    pub high_gate: Option<String>,
    pub low_gate: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StageInductor {
    pub reference: String,
    pub nets: Vec<String>,
    pub bridges_switch_nodes: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PowerStageAnalysis {
    pub topology: PowerTopology,
    pub confidence: Confidence,
    pub needs_confirmation: bool,
    pub evidence: Vec<String>,
    pub warnings: Vec<String>,
    pub half_bridges: Vec<HalfBridge>,
    pub inductors: Vec<StageInductor>,
    pub input_nets: Vec<String>,
    pub output_nets: Vec<String>,
    pub ground_nets: Vec<String>,
    pub netlist_used: bool,
}

#[derive(Debug, Clone)]
struct MosfetNode {
    reference: String,
    gate_net: Option<String>,
    drain_net: String,
    source_net: String,
}

#[derive(Debug, Clone)]
struct RawInductor {
    reference: String,
    nets: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TerminalRole {
    Gate,
    Drain,
    Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RailRole {
    Input,
    Output,
    Ground,
    Unknown,
}

/// Recognize a supported power stage from netlist-derived component
/// connections. The function never falls back to component-mix guesses.
pub fn recognize_power_stage(components: &[ComponentRecord]) -> PowerStageAnalysis {
    let mut analysis = PowerStageAnalysis {
        topology: PowerTopology::Unknown,
        confidence: Confidence::Low,
        needs_confirmation: true,
        netlist_used: components
            .iter()
            .any(|component| !component.connections.is_empty()),
        ..PowerStageAnalysis::default()
    };
    if !analysis.netlist_used {
        analysis.warnings.push(
            "No schematic net connectivity was available; the power stage was not recognized."
                .to_owned(),
        );
        return analysis;
    }

    let mosfets = collect_mosfets(components, &mut analysis.warnings);
    let mut groups: BTreeMap<String, (Vec<&MosfetNode>, Vec<&MosfetNode>)> = BTreeMap::new();
    for mosfet in &mosfets {
        groups
            .entry(mosfet.source_net.clone())
            .or_default()
            .0
            .push(mosfet);
        groups
            .entry(mosfet.drain_net.clone())
            .or_default()
            .1
            .push(mosfet);
    }
    let mut half_bridges = Vec::new();
    for (switch_node, (high_side, low_side)) in &groups {
        if high_side.is_empty() || low_side.is_empty() {
            continue;
        }
        if high_side.len() != 1 || low_side.len() != 1 {
            analysis.warnings.push(format!(
                "Switch node `{switch_node}` has {} high-side and {} low-side candidates; parallel or ambiguous devices were not reduced to a single leg.",
                high_side.len(),
                low_side.len()
            ));
            continue;
        }
        let high = high_side[0];
        let low = low_side[0];
        if high.reference == low.reference {
            continue;
        }
        analysis.evidence.push(format!(
            "{} (high-side) and {} (low-side) form a half-bridge at `{switch_node}` (high rail `{}`, low rail `{}`)",
            high.reference, low.reference, high.drain_net, low.source_net
        ));
        half_bridges.push(HalfBridge {
            switch_node: switch_node.clone(),
            high_side: high.reference.clone(),
            low_side: low.reference.clone(),
            high_rail: high.drain_net.clone(),
            low_rail: low.source_net.clone(),
            high_gate: high.gate_net.clone(),
            low_gate: low.gate_net.clone(),
        });
    }
    half_bridges.sort_by(|left, right| left.switch_node.cmp(&right.switch_node));
    analysis.half_bridges = half_bridges;

    let switch_nodes: BTreeSet<String> = analysis
        .half_bridges
        .iter()
        .map(|bridge| bridge.switch_node.clone())
        .collect();
    analysis.inductors = collect_stage_inductors(components, &switch_nodes, &mut analysis.warnings);

    if analysis.half_bridges.len() == 2
        && analysis
            .inductors
            .iter()
            .any(|inductor| inductor.bridges_switch_nodes)
    {
        analyze_four_switch(components, &mut analysis);
    } else if analysis.half_bridges.len() == 1 {
        analyze_single_leg(&mut analysis);
    } else if analysis.half_bridges.len() >= 2 {
        analyze_dual_half_bridge(&mut analysis);
    } else {
        analysis.warnings.push(
            "No complementary high-side/low-side switch pair was found on the netlist; this slice does not recognize diode-rectified or transformer stages."
                .to_owned(),
        );
    }

    analysis.input_nets.sort();
    analysis.input_nets.dedup();
    analysis.output_nets.sort();
    analysis.output_nets.dedup();
    analysis.ground_nets.sort();
    analysis.ground_nets.dedup();
    if analysis.topology != PowerTopology::Unknown {
        analysis.needs_confirmation = analysis.confidence != Confidence::High;
    }
    analysis
}

fn collect_mosfets(components: &[ComponentRecord], warnings: &mut Vec<String>) -> Vec<MosfetNode> {
    let mut nodes = Vec::new();
    for component in components {
        if !matches!(
            component.class,
            ComponentClass::Mosfet | ComponentClass::Igbt
        ) {
            continue;
        }
        let mut gate = None;
        let mut drains = BTreeSet::new();
        let mut sources = BTreeSet::new();
        for connection in &component.connections {
            if connection.net.trim().is_empty() {
                continue;
            }
            let Some(role) = terminal_role(component.class, connection.pin_function.as_deref())
            else {
                continue;
            };
            match role {
                TerminalRole::Gate => {
                    if gate.is_none() {
                        gate = Some(connection.net.clone());
                    }
                }
                TerminalRole::Drain => {
                    drains.insert(connection.net.clone());
                }
                TerminalRole::Source => {
                    sources.insert(connection.net.clone());
                }
            }
        }
        if drains.len() > 1 || sources.len() > 1 {
            warnings.push(format!(
                "{} has multiple drain or source nets; it was not used for topology recognition.",
                component.reference
            ));
            continue;
        }
        let (Some(drain_net), Some(source_net)) =
            (drains.into_iter().next(), sources.into_iter().next())
        else {
            warnings.push(format!(
                "{} does not expose recognizable gate/drain/source connections; it was not used for topology recognition.",
                component.reference
            ));
            continue;
        };
        if drain_net == source_net {
            warnings.push(format!(
                "{} has the same drain and source net (`{drain_net}`); it was skipped.",
                component.reference
            ));
            continue;
        }
        nodes.push(MosfetNode {
            reference: component.reference.clone(),
            gate_net: gate,
            drain_net,
            source_net,
        });
    }
    nodes
}

fn terminal_role(class: ComponentClass, pin_function: Option<&str>) -> Option<TerminalRole> {
    let token = pin_function?
        .trim()
        .split(['_', ' '])
        .next()?
        .to_ascii_uppercase();
    match class {
        ComponentClass::Mosfet => match token.as_str() {
            "G" | "GATE" => Some(TerminalRole::Gate),
            "D" | "DRAIN" => Some(TerminalRole::Drain),
            "S" | "SOURCE" => Some(TerminalRole::Source),
            _ => None,
        },
        ComponentClass::Igbt => match token.as_str() {
            "G" | "GATE" => Some(TerminalRole::Gate),
            "C" | "COLLECTOR" => Some(TerminalRole::Drain),
            "E" | "EMITTER" => Some(TerminalRole::Source),
            _ => None,
        },
        _ => None,
    }
}

fn collect_stage_inductors(
    components: &[ComponentRecord],
    switch_nodes: &BTreeSet<String>,
    warnings: &mut Vec<String>,
) -> Vec<StageInductor> {
    let mut all = Vec::new();
    for component in components {
        if component.class != ComponentClass::Inductor {
            continue;
        }
        let nets: BTreeSet<String> = component
            .connections
            .iter()
            .filter(|connection| !connection.net.trim().is_empty())
            .map(|connection| connection.net.clone())
            .collect();
        if nets.len() != 2 {
            warnings.push(format!(
                "{} has {} distinct inductor nets; it was not used for topology recognition.",
                component.reference,
                nets.len()
            ));
            continue;
        }
        let nets: Vec<String> = nets.into_iter().collect();
        all.push(RawInductor {
            reference: component.reference.clone(),
            nets,
        });
    }
    all.into_iter()
        .filter_map(|inductor| {
            let switch_nets = inductor
                .nets
                .iter()
                .filter(|net| switch_nodes.contains(*net))
                .count();
            if switch_nets == 0 {
                return None;
            }
            Some(StageInductor {
                reference: inductor.reference,
                bridges_switch_nodes: switch_nets == 2
                    && inductor.nets[0] != inductor.nets[1]
                    && switch_nodes.contains(&inductor.nets[0])
                    && switch_nodes.contains(&inductor.nets[1]),
                nets: inductor.nets,
            })
        })
        .collect()
}

fn analyze_four_switch(components: &[ComponentRecord], analysis: &mut PowerStageAnalysis) {
    let bridge_inductors: Vec<&StageInductor> = analysis
        .inductors
        .iter()
        .filter(|inductor| inductor.bridges_switch_nodes)
        .collect();
    if bridge_inductors.is_empty() {
        return;
    }
    analysis.topology = PowerTopology::FourSwitchBuckBoost;
    analysis.evidence.push(format!(
        "{} inductor(s) bridge the two switch nodes: {}",
        bridge_inductors.len(),
        bridge_inductors
            .iter()
            .map(|inductor| inductor.reference.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    ));

    let rails: BTreeSet<String> = analysis
        .half_bridges
        .iter()
        .map(|bridge| bridge.high_rail.clone())
        .collect();
    analysis.ground_nets = analysis
        .half_bridges
        .iter()
        .map(|bridge| bridge.low_rail.clone())
        .collect();
    let (input_nets, output_nets, confidence) = resolve_two_rail_roles(&rails, components);
    analysis.input_nets = input_nets;
    analysis.output_nets = output_nets;
    analysis.confidence = confidence;
    if analysis.input_nets.len() != 1 || analysis.output_nets.len() != 1 {
        analysis.warnings.push(
            "The four-switch structure was recognized, but the input/output rail direction could not be resolved from net names/connectors."
                .to_owned(),
        );
    }
    if analysis.confidence == Confidence::High {
        analysis.evidence.push(format!(
            "Input rail `{}` and output rail `{}` were resolved from net/connector roles.",
            analysis
                .input_nets
                .first()
                .cloned()
                .unwrap_or_else(|| "unknown".to_owned()),
            analysis
                .output_nets
                .first()
                .cloned()
                .unwrap_or_else(|| "unknown".to_owned())
        ));
    }
}

fn analyze_single_leg(analysis: &mut PowerStageAnalysis) {
    let Some(leg) = analysis.half_bridges.first().cloned() else {
        return;
    };
    analysis.ground_nets.push(leg.low_rail.clone());
    let attached: Vec<&StageInductor> = analysis
        .inductors
        .iter()
        .filter(|inductor| {
            !inductor.bridges_switch_nodes && inductor.nets.contains(&leg.switch_node)
        })
        .collect();
    if attached.is_empty() {
        analysis.topology = PowerTopology::HalfBridge;
        analysis.confidence = Confidence::Medium;
        analysis.evidence.push(
            "One complementary half-bridge was recognized without an attached power inductor."
                .to_owned(),
        );
        return;
    }
    let other_nets: BTreeSet<String> = attached
        .iter()
        .flat_map(|inductor| inductor.nets.iter().cloned())
        .filter(|net| *net != leg.switch_node)
        .collect();
    if other_nets.len() != 1 {
        analysis.topology = PowerTopology::HalfBridgeInductor;
        analysis.confidence = Confidence::Low;
        analysis.warnings.push(format!(
            "{} attached inductor(s) lead to multiple non-switch nets; buck/boost direction is unresolved.",
            attached.len()
        ));
        return;
    }
    let other_net = other_nets.into_iter().next().expect("one object net");
    let high_role = classify_rail(&leg.high_rail);
    let other_role = classify_rail(&other_net);
    let (topology, input, output, confidence) = match (high_role, other_role) {
        (RailRole::Input, RailRole::Output) => (
            PowerTopology::SynchronousBuck,
            Some(leg.high_rail.clone()),
            Some(other_net.clone()),
            Confidence::High,
        ),
        (RailRole::Output, RailRole::Input) => (
            PowerTopology::SynchronousBoost,
            Some(other_net.clone()),
            Some(leg.high_rail.clone()),
            Confidence::High,
        ),
        (RailRole::Input, _) => (
            PowerTopology::SynchronousBuck,
            Some(leg.high_rail.clone()),
            Some(other_net.clone()),
            Confidence::Medium,
        ),
        (_, RailRole::Input) => (
            PowerTopology::SynchronousBoost,
            Some(other_net.clone()),
            Some(leg.high_rail.clone()),
            Confidence::Medium,
        ),
        (RailRole::Output, _) => (
            PowerTopology::SynchronousBoost,
            Some(other_net.clone()),
            Some(leg.high_rail.clone()),
            Confidence::Medium,
        ),
        (_, RailRole::Output) => (
            PowerTopology::SynchronousBuck,
            Some(leg.high_rail.clone()),
            Some(other_net.clone()),
            Confidence::Medium,
        ),
        _ => (
            PowerTopology::HalfBridgeInductor,
            None,
            None,
            Confidence::Low,
        ),
    };
    analysis.topology = topology;
    analysis.confidence = confidence;
    if let Some(input) = input {
        analysis.input_nets.push(input);
    }
    if let Some(output) = output {
        analysis.output_nets.push(output);
    }
    if topology == PowerTopology::HalfBridgeInductor {
        analysis.warnings.push(format!(
            "The half-bridge and its inductor are clear, but `{}` vs `{}` could not be assigned as input/output.",
            leg.high_rail, other_net
        ));
    } else {
        analysis.evidence.push(format!(
            "{} connect(s) switch node `{}` to `{other_net}` through {}",
            attached.len(),
            leg.switch_node,
            attached
                .iter()
                .map(|inductor| inductor.reference.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
}

fn analyze_dual_half_bridge(analysis: &mut PowerStageAnalysis) {
    analysis.topology = PowerTopology::DualHalfBridge;
    analysis.confidence = Confidence::Medium;
    analysis.warnings.push(
        "Multiple half-bridges were recognized without a bridging inductor; this may be a full bridge, motor stage or independent half-bridge stages."
            .to_owned(),
    );
    analysis.ground_nets = analysis
        .half_bridges
        .iter()
        .map(|bridge| bridge.low_rail.clone())
        .collect();
}

fn resolve_two_rail_roles(
    rails: &BTreeSet<String>,
    components: &[ComponentRecord],
) -> (Vec<String>, Vec<String>, Confidence) {
    let mut input = Vec::new();
    let mut output = Vec::new();
    let mut recognized = 0usize;
    for rail in rails {
        match classify_rail_with_connectors(rail, components) {
            RailRole::Input => {
                input.push(rail.clone());
                recognized += 1;
            }
            RailRole::Output => {
                output.push(rail.clone());
                recognized += 1;
            }
            RailRole::Ground | RailRole::Unknown => {}
        }
    }
    if rails.len() == 2 {
        let rail_list: Vec<&String> = rails.iter().collect();
        if input.is_empty() && output.is_empty() {
            return (input, output, Confidence::Low);
        }
        if input.is_empty() {
            let other = rail_list
                .iter()
                .find(|rail| !output.contains(rail))
                .map(|rail| (*rail).clone());
            if let Some(other) = other {
                input.push(other);
            }
        }
        if output.is_empty() {
            let other = rail_list
                .iter()
                .find(|rail| !input.contains(rail))
                .map(|rail| (*rail).clone());
            if let Some(other) = other {
                output.push(other);
            }
        }
        let confidence = if recognized == 2 {
            Confidence::High
        } else if input.len() == 1 && output.len() == 1 {
            Confidence::Medium
        } else {
            Confidence::Low
        };
        return (input, output, confidence);
    }
    (
        input,
        output,
        if recognized == 0 {
            Confidence::Low
        } else {
            Confidence::Medium
        },
    )
}

fn classify_rail(net: &str) -> RailRole {
    let compact: String = net
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact.is_empty() {
        return RailRole::Unknown;
    }
    if compact.contains("gnd")
        || compact.contains("ground")
        || compact.contains("vss")
        || compact.contains("earth")
        || compact.contains("pgnd")
        || compact.contains("agnd")
        || compact == "0v"
    {
        return RailRole::Ground;
    }
    let input = compact.contains("vin")
        || compact.contains("vbus")
        || compact.contains("vbat")
        || compact.contains("dcin")
        || compact.contains("usb")
        || compact.contains("adapter")
        || compact.contains("input")
        || compact.contains("source");
    let output = compact.contains("vout")
        || compact.contains("output")
        || compact.contains("load")
        || compact.contains("pwrout");
    match (input, output) {
        (true, false) => RailRole::Input,
        (false, true) => RailRole::Output,
        _ => RailRole::Unknown,
    }
}

fn classify_rail_with_connectors(net: &str, components: &[ComponentRecord]) -> RailRole {
    let role = classify_rail(net);
    if role != RailRole::Unknown {
        return role;
    }
    for component in components {
        if component.class != ComponentClass::Connector {
            continue;
        }
        if component
            .connections
            .iter()
            .any(|connection| connection.net == net)
        {
            let label = component.text().to_ascii_lowercase();
            if label.contains("input")
                || label.contains("vin")
                || label.contains("source")
                || label.contains("adapter")
            {
                return RailRole::Input;
            }
            if label.contains("output") || label.contains("vout") || label.contains("load") {
                return RailRole::Output;
            }
        }
    }
    RailRole::Unknown
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::components::{ComponentConnection, DataSource, ProvenancedText};

    fn component(
        reference: &str,
        class: ComponentClass,
        connections: &[(&str, &str, &str)],
    ) -> ComponentRecord {
        ComponentRecord {
            reference: reference.to_owned(),
            class,
            classification_confidence: Confidence::High,
            classification_basis: "test".to_owned(),
            value: Some(ProvenancedText {
                value: "test".to_owned(),
                source: DataSource::Schematic,
                detail: "test".to_owned(),
            }),
            footprint: None,
            mpn: None,
            manufacturer: None,
            datasheet: None,
            description: None,
            lcsc: None,
            has_board_footprint: false,
            has_schematic_symbol: true,
            has_bom_row: false,
            in_bom: true,
            on_board: true,
            dnp: false,
            properties: BTreeMap::new(),
            connections: connections
                .iter()
                .map(|(pin, function, net)| ComponentConnection {
                    pin: (*pin).to_owned(),
                    pin_function: Some((*function).to_owned()),
                    pin_type: Some("passive".to_owned()),
                    net: (*net).to_owned(),
                })
                .collect(),
            missing: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn four_switch_components() -> Vec<ComponentRecord> {
        vec![
            component(
                "Q1",
                ComponentClass::Mosfet,
                &[("1", "G_1", "G1"), ("2", "D_2", "VIN"), ("3", "S_3", "SW1")],
            ),
            component(
                "Q2",
                ComponentClass::Mosfet,
                &[("1", "G_1", "G2"), ("2", "D_2", "SW1"), ("3", "S_3", "GND")],
            ),
            component(
                "Q3",
                ComponentClass::Mosfet,
                &[("1", "G_1", "G3"), ("2", "D_2", "SW2"), ("3", "S_3", "GND")],
            ),
            component(
                "Q4",
                ComponentClass::Mosfet,
                &[
                    ("1", "G_1", "G4"),
                    ("2", "D_2", "VOUT"),
                    ("3", "S_3", "SW2"),
                ],
            ),
            component(
                "L1",
                ComponentClass::Inductor,
                &[("1", "1_1", "SW1"), ("2", "2_2", "SW2")],
            ),
        ]
    }

    #[test]
    fn recognizes_a_four_switch_buck_boost_from_connectivity() {
        let analysis = recognize_power_stage(&four_switch_components());
        assert_eq!(analysis.topology, PowerTopology::FourSwitchBuckBoost);
        assert_eq!(analysis.half_bridges.len(), 2);
        assert_eq!(analysis.input_nets, vec!["VIN"]);
        assert_eq!(analysis.output_nets, vec!["VOUT"]);
        assert_eq!(analysis.confidence, Confidence::High);
        assert!(!analysis.needs_confirmation);
        assert!(analysis.evidence.iter().any(|line| line.contains("Q1")));
    }

    #[test]
    fn recognizes_synchronous_buck_and_boost_directions() {
        let buck = recognize_power_stage(&[
            component(
                "Q1",
                ComponentClass::Mosfet,
                &[("1", "G_1", "G"), ("2", "D_2", "VIN"), ("3", "S_3", "SW")],
            ),
            component(
                "Q2",
                ComponentClass::Mosfet,
                &[("1", "G_1", "G"), ("2", "D_2", "SW"), ("3", "S_3", "GND")],
            ),
            component(
                "L1",
                ComponentClass::Inductor,
                &[("1", "1_1", "SW"), ("2", "2_2", "VOUT")],
            ),
        ]);
        assert_eq!(buck.topology, PowerTopology::SynchronousBuck);
        assert_eq!(buck.input_nets, vec!["VIN"]);
        assert_eq!(buck.output_nets, vec!["VOUT"]);

        let boost = recognize_power_stage(&[
            component(
                "Q1",
                ComponentClass::Mosfet,
                &[("1", "G_1", "G"), ("2", "D_2", "VOUT"), ("3", "S_3", "SW")],
            ),
            component(
                "Q2",
                ComponentClass::Mosfet,
                &[("1", "G_1", "G"), ("2", "D_2", "SW"), ("3", "S_3", "GND")],
            ),
            component(
                "L1",
                ComponentClass::Inductor,
                &[("1", "1_1", "SW"), ("2", "2_2", "VIN")],
            ),
        ]);
        assert_eq!(boost.topology, PowerTopology::SynchronousBoost);
        assert_eq!(boost.input_nets, vec!["VIN"]);
        assert_eq!(boost.output_nets, vec!["VOUT"]);
    }

    #[test]
    fn does_not_guess_without_netlist_connections() {
        let analysis = recognize_power_stage(&[
            component("Q1", ComponentClass::Mosfet, &[]),
            component("L1", ComponentClass::Inductor, &[]),
        ]);
        assert_eq!(analysis.topology, PowerTopology::Unknown);
        assert!(analysis.needs_confirmation);
    }
}
