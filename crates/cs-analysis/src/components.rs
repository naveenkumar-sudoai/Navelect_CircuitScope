//! Automatic component inventory derived from the board, schematic and BOM.
//!
//! The importer preserves each source separately; this module reconciles them
//! into one component record per reference. Every retained field carries a
//! source. Schematic connectivity from KiCad's netlist export is attached to
//! each component record when available. Topology hints are still separately
//! labelled hypotheses; connectivity-backed recognition must not silently
//! replace the component-mix fallback.

use std::collections::{BTreeMap, BTreeSet};

use circuitscope_core::LoadedProject;
use serde::{Deserialize, Serialize};

use crate::power_stage::{
    PowerStageAnalysis, PowerTopology, TopologySource, recognize_power_stage,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ComponentClass {
    Mosfet,
    Igbt,
    Transistor,
    Diode,
    Led,
    Inductor,
    Transformer,
    FerriteBead,
    Capacitor,
    Resistor,
    GateDriver,
    Controller,
    Regulator,
    CurrentSense,
    Protection,
    Thermistor,
    Switch,
    Connector,
    IntegratedCircuit,
    Other,
}

impl ComponentClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mosfet => "MOSFET",
            Self::Igbt => "IGBT",
            Self::Transistor => "Transistor / BJT",
            Self::Diode => "Diode",
            Self::Led => "LED",
            Self::Inductor => "Inductor",
            Self::Transformer => "Transformer",
            Self::FerriteBead => "Ferrite bead",
            Self::Capacitor => "Capacitor",
            Self::Resistor => "Resistor",
            Self::GateDriver => "Gate driver",
            Self::Controller => "Power controller",
            Self::Regulator => "Regulator",
            Self::CurrentSense => "Current-sense IC",
            Self::Protection => "Protection device",
            Self::Thermistor => "Thermistor",
            Self::Switch => "Switch",
            Self::Connector => "Connector",
            Self::IntegratedCircuit => "Integrated circuit",
            Self::Other => "Other",
        }
    }

    pub fn is_power_candidate(self) -> bool {
        matches!(
            self,
            Self::Mosfet
                | Self::Igbt
                | Self::Transistor
                | Self::Diode
                | Self::Inductor
                | Self::Transformer
                | Self::FerriteBead
                | Self::Capacitor
                | Self::Resistor
                | Self::GateDriver
                | Self::Controller
                | Self::Regulator
                | Self::CurrentSense
                | Self::Protection
                | Self::Thermistor
        )
    }

    pub fn is_switch(self) -> bool {
        matches!(self, Self::Mosfet | Self::Igbt | Self::Transistor)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Confidence {
    High,
    Medium,
    #[default]
    Low,
}

impl Confidence {
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataSource {
    Board,
    Schematic,
    Bom,
    Derived,
    User,
    Missing,
}

impl DataSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::Schematic => "schematic",
            Self::Bom => "BOM",
            Self::Derived => "derived",
            Self::User => "user",
            Self::Missing => "missing",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvenancedText {
    pub value: String,
    pub source: DataSource,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentRecord {
    pub reference: String,
    pub class: ComponentClass,
    pub classification_confidence: Confidence,
    pub classification_basis: String,
    pub value: Option<ProvenancedText>,
    pub footprint: Option<ProvenancedText>,
    pub mpn: Option<ProvenancedText>,
    pub manufacturer: Option<ProvenancedText>,
    pub datasheet: Option<ProvenancedText>,
    pub description: Option<ProvenancedText>,
    pub lcsc: Option<ProvenancedText>,
    pub has_board_footprint: bool,
    pub has_schematic_symbol: bool,
    pub has_bom_row: bool,
    pub in_bom: bool,
    pub on_board: bool,
    pub dnp: bool,
    pub properties: BTreeMap<String, ProvenancedText>,
    /// Pin-to-net connectivity from KiCad's netlist export, when available.
    #[serde(default)]
    pub connections: Vec<ComponentConnection>,
    pub missing: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ComponentConnection {
    pub pin: String,
    pub pin_function: Option<String>,
    pub pin_type: Option<String>,
    pub net: String,
}

impl ComponentRecord {
    pub fn needs_classification_confirmation(&self) -> bool {
        self.classification_confidence != Confidence::High
    }

    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        for field in [
            &self.value,
            &self.footprint,
            &self.mpn,
            &self.manufacturer,
            &self.datasheet,
            &self.description,
            &self.lcsc,
        ]
        .into_iter()
        .flatten()
        {
            parts.push(field.value.as_str());
        }
        for property in self.properties.values() {
            parts.push(property.value.as_str());
        }
        parts.join(" ")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InventoryStats {
    pub total: usize,
    pub board_footprints: usize,
    pub schematic_symbols: usize,
    pub bom_components: usize,
    pub with_mpn: usize,
    pub with_manufacturer: usize,
    pub with_datasheet: usize,
    pub power_candidates: usize,
    pub by_class: BTreeMap<String, usize>,
    #[serde(default)]
    pub netlist_nets: usize,
    #[serde(default)]
    pub netlist_connections: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopologyHypothesis {
    pub topology: String,
    pub confidence: Confidence,
    pub evidence: Vec<String>,
    pub needs_confirmation: bool,
    #[serde(default)]
    pub source: TopologySource,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ComponentInventory {
    pub components: Vec<ComponentRecord>,
    pub topology_hints: Vec<TopologyHypothesis>,
    #[serde(default)]
    pub power_stage: Option<PowerStageAnalysis>,
    pub warnings: Vec<String>,
    pub limitations: Vec<String>,
    pub stats: InventoryStats,
}

impl ComponentInventory {
    pub fn component(&self, reference: &str) -> Option<&ComponentRecord> {
        let reference = reference.trim();
        self.components
            .iter()
            .find(|component| component.reference.eq_ignore_ascii_case(reference))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum FieldKind {
    Value,
    Footprint,
    Mpn,
    Manufacturer,
    Datasheet,
    Description,
    Lcsc,
}

impl FieldKind {
    fn label(self) -> &'static str {
        match self {
            Self::Value => "Value",
            Self::Footprint => "Footprint",
            Self::Mpn => "MPN",
            Self::Manufacturer => "Manufacturer",
            Self::Datasheet => "Datasheet",
            Self::Description => "Description",
            Self::Lcsc => "LCSC part",
        }
    }
}

#[derive(Debug, Clone)]
struct Candidate {
    kind: Option<FieldKind>,
    key: String,
    value: String,
    source: DataSource,
    detail: String,
}

#[derive(Debug, Clone)]
struct Builder {
    reference: String,
    has_board_footprint: bool,
    has_schematic_symbol: bool,
    has_bom_row: bool,
    schematic_in_bom: bool,
    schematic_on_board: bool,
    dnp: bool,
    candidates: Vec<Candidate>,
}

impl Builder {
    fn new(reference: String) -> Self {
        Self {
            reference,
            has_board_footprint: false,
            has_schematic_symbol: false,
            has_bom_row: false,
            schematic_in_bom: false,
            schematic_on_board: false,
            dnp: false,
            candidates: Vec::new(),
        }
    }
}

/// Reconcile board footprints, schematic symbols and BOM rows into one
/// component record per designator.
pub fn build_component_inventory(project: &LoadedProject) -> ComponentInventory {
    let mut builders: BTreeMap<String, Builder> = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut seen_board_references = BTreeSet::new();
    let board_path = project.board.source.path.display().to_string();

    for footprint in &project.board.footprints {
        let reference = footprint.reference.trim();
        if reference.is_empty() || reference.starts_with('#') {
            continue;
        }
        let builder = builder_for(&mut builders, reference);
        if !seen_board_references.insert(reference.to_ascii_uppercase()) {
            warnings.push(format!(
                "Multiple board footprints use the reference `{reference}`; their evidence was merged into one component record."
            ));
        }
        builder.has_board_footprint = true;
        let detail = format!("{board_path} footprint");
        add_candidate(
            builder,
            Some(FieldKind::Value),
            "Value",
            &footprint.value,
            DataSource::Board,
            &detail,
        );
        if !footprint.library_id.trim().is_empty() {
            add_candidate(
                builder,
                Some(FieldKind::Footprint),
                "Footprint",
                &footprint.library_id,
                DataSource::Board,
                &detail,
            );
            add_candidate(
                builder,
                None,
                "Library ID",
                &footprint.library_id,
                DataSource::Board,
                &detail,
            );
        }
        add_candidate(
            builder,
            Some(FieldKind::Description),
            "Description",
            &footprint.description,
            DataSource::Board,
            &detail,
        );
        for (key, value) in &footprint.properties {
            add_property(builder, key, value, DataSource::Board, &detail);
        }
    }

    if let Some(schematic) = &project.schematic {
        for component in &schematic.components {
            let reference = component.reference.trim();
            if reference.is_empty() || reference.starts_with('#') {
                continue;
            }
            let builder = builder_for(&mut builders, reference);
            builder.has_schematic_symbol = true;
            builder.schematic_in_bom |= component.in_bom;
            builder.schematic_on_board |= component.on_board;
            builder.dnp |= component.dnp;
            let detail = component.source_file.display().to_string();
            if let Some(library_id) = component
                .library_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                add_candidate(
                    builder,
                    None,
                    "Library ID",
                    library_id,
                    DataSource::Schematic,
                    &detail,
                );
            }
            for (key, value) in &component.properties {
                add_property(builder, key, value, DataSource::Schematic, &detail);
            }
        }
    }

    if let Some(bom) = &project.bom {
        for table in &bom.tables {
            for row in &table.rows {
                if row.references.is_empty() {
                    warnings.push(format!(
                        "`{}` line {} has no designator and was skipped",
                        table.path.display(),
                        row.line
                    ));
                    continue;
                }
                for reference in &row.references {
                    let builder = builder_for(&mut builders, reference);
                    builder.has_bom_row = true;
                    let detail = match &table.sheet {
                        Some(sheet) => {
                            format!("`{}` [{}] line {}", table.path.display(), sheet, row.line)
                        }
                        None => format!("`{}` line {}", table.path.display(), row.line),
                    };
                    for (key, value) in &row.fields {
                        add_property(builder, key, value, DataSource::Bom, &detail);
                    }
                    if row
                        .fields
                        .iter()
                        .any(|(key, value)| is_dnp_column(key) && is_true(value))
                    {
                        builder.dnp = true;
                    }
                }
            }
        }
    }

    let mut components = Vec::new();
    for (_, builder) in builders {
        let mut component_warnings = Vec::new();
        let value = choose_field(
            FieldKind::Value,
            &builder.candidates,
            &mut component_warnings,
        );
        let footprint = choose_field(
            FieldKind::Footprint,
            &builder.candidates,
            &mut component_warnings,
        );
        let mpn = choose_field(FieldKind::Mpn, &builder.candidates, &mut component_warnings);
        let manufacturer = choose_field(
            FieldKind::Manufacturer,
            &builder.candidates,
            &mut component_warnings,
        );
        let datasheet = choose_field(
            FieldKind::Datasheet,
            &builder.candidates,
            &mut component_warnings,
        );
        let description = choose_field(
            FieldKind::Description,
            &builder.candidates,
            &mut component_warnings,
        );
        let lcsc = choose_field(
            FieldKind::Lcsc,
            &builder.candidates,
            &mut component_warnings,
        );
        let properties = merge_properties(&builder.candidates);
        let missing = ["MPN", "Manufacturer", "Datasheet", "Description"]
            .into_iter()
            .filter(|field| match *field {
                "MPN" => mpn.is_none(),
                "Manufacturer" => manufacturer.is_none(),
                "Datasheet" => datasheet.is_none(),
                "Description" => description.is_none(),
                _ => false,
            })
            .map(str::to_owned)
            .collect();
        let (class, confidence, basis) = classify_component(
            &builder.reference,
            value.as_ref(),
            mpn.as_ref(),
            description.as_ref(),
            footprint.as_ref(),
            &properties,
        );
        let connections = project
            .netlist
            .as_ref()
            .map(|netlist| {
                netlist
                    .connections(&builder.reference)
                    .into_iter()
                    .map(|connection| ComponentConnection {
                        pin: connection.pin,
                        pin_function: connection.pin_function,
                        pin_type: connection.pin_type,
                        net: connection.net,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let in_bom =
            builder.has_bom_row || (builder.has_schematic_symbol && builder.schematic_in_bom);
        let on_board = builder.has_board_footprint
            || (builder.has_schematic_symbol && builder.schematic_on_board);
        components.push(ComponentRecord {
            reference: builder.reference,
            class,
            classification_confidence: confidence,
            classification_basis: basis,
            value,
            footprint,
            mpn,
            manufacturer,
            datasheet,
            description,
            lcsc,
            has_board_footprint: builder.has_board_footprint,
            has_schematic_symbol: builder.has_schematic_symbol,
            has_bom_row: builder.has_bom_row,
            in_bom,
            on_board,
            dnp: builder.dnp,
            properties,
            connections,
            missing,
            warnings: component_warnings,
        });
    }
    components.sort_by_key(|component| reference_sort_key(&component.reference));
    let mut stats = inventory_stats(&components);
    if let Some(netlist) = &project.netlist {
        stats.netlist_nets = netlist.nets.len();
        stats.netlist_connections = netlist.nets.iter().map(|net| net.nodes.len()).sum();
    }
    let power_stage = project
        .netlist
        .as_ref()
        .map(|_| recognize_power_stage(&components));
    let topology_hints = match power_stage.as_ref() {
        Some(stage) if stage.topology != PowerTopology::Unknown => {
            vec![TopologyHypothesis {
                topology: stage.topology.label().to_owned(),
                confidence: stage.confidence,
                evidence: stage.evidence.clone(),
                needs_confirmation: stage.needs_confirmation,
                source: TopologySource::Netlist,
            }]
        }
        _ => topology_hints(&components),
    };
    let mut limitations = Vec::new();
    if power_stage
        .as_ref()
        .is_some_and(|stage| stage.topology != PowerTopology::Unknown)
    {
        limitations.push(
            "Power-stage topology was recognized from KiCad netlist connectivity; operating-point calculations remain first-order and declare their assumptions separately."
                .to_owned(),
        );
    } else if project.netlist.is_some() {
        limitations.push(
            "KiCad connectivity was extracted, but no supported power-stage topology was recognized; the displayed topology hints are component-mix fallbacks."
                .to_owned(),
        );
    } else {
        limitations.push(match &project.netlist_error {
            Some(error) => format!(
                "Schematic connectivity was not extracted: {error}. Topology hints are component-mix hypotheses and require confirmation."
            ),
            None => "No schematic connectivity was available; topology hints are component-mix hypotheses and require confirmation."
                .to_owned(),
        });
    }
    limitations.push(
        "Datasheet contents and electrical parameters are not fetched or parsed; MPN, manufacturer, datasheet URL and other properties come from the KiCad schematic/BOM when present."
            .to_owned(),
    );
    if project.schematic.is_none() {
        limitations.push(
            "No parsed schematic symbols were available; component classes and provenance rely on board/BOM data."
                .to_owned(),
        );
    }
    if project.bom.is_none() {
        limitations.push(
            "No parsed BOM was available; MPN/manufacturer/datasheet fields may be missing."
                .to_owned(),
        );
    }
    if let Some(schematic) = &project.schematic {
        warnings.extend(schematic.warnings.iter().cloned());
    }
    if let Some(bom) = &project.bom {
        warnings.extend(bom.warnings.iter().cloned());
    }
    if let Some(netlist) = &project.netlist {
        warnings.extend(netlist.warnings.iter().cloned());
    }
    if let Some(stage) = &power_stage {
        warnings.extend(stage.warnings.iter().cloned());
    }
    ComponentInventory {
        components,
        topology_hints,
        power_stage,
        warnings,
        limitations,
        stats,
    }
}

fn builder_for<'a>(
    builders: &'a mut BTreeMap<String, Builder>,
    reference: &str,
) -> &'a mut Builder {
    let key = reference.trim().to_ascii_uppercase();
    builders
        .entry(key)
        .or_insert_with(|| Builder::new(reference.trim().to_ascii_uppercase()))
}

fn add_candidate(
    builder: &mut Builder,
    kind: Option<FieldKind>,
    key: &str,
    value: &str,
    source: DataSource,
    detail: &str,
) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    builder.candidates.push(Candidate {
        kind,
        key: key.to_owned(),
        value: value.to_owned(),
        source,
        detail: detail.to_owned(),
    });
}

fn add_property(builder: &mut Builder, key: &str, value: &str, source: DataSource, detail: &str) {
    if is_reference_key(key) {
        return;
    }
    let kind = field_kind(key);
    add_candidate(
        builder,
        kind,
        key,
        value,
        source,
        &format!("{detail} column/property `{key}`"),
    );
}

fn choose_field(
    kind: FieldKind,
    candidates: &[Candidate],
    warnings: &mut Vec<String>,
) -> Option<ProvenancedText> {
    let matching: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.kind == Some(kind))
        .collect();
    if matching.is_empty() {
        return None;
    }
    let best = matching
        .iter()
        .max_by_key(|candidate| field_priority(kind, candidate.source))
        .expect("matching is not empty");
    let distinct: BTreeSet<String> = matching
        .iter()
        .map(|candidate| candidate.value.trim().to_ascii_lowercase())
        .collect();
    if distinct.len() > 1 {
        let values = matching
            .iter()
            .map(|candidate| {
                format!(
                    "{}={}",
                    candidate.source.label(),
                    truncate_for_message(candidate.value.trim())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        warnings.push(format!(
            "{} differs between sources ({values}); using the {} value",
            kind.label(),
            best.source.label()
        ));
    }
    Some(ProvenancedText {
        value: best.value.clone(),
        source: best.source,
        detail: best.detail.clone(),
    })
}

fn merge_properties(candidates: &[Candidate]) -> BTreeMap<String, ProvenancedText> {
    let mut best: BTreeMap<String, &Candidate> = BTreeMap::new();
    for candidate in candidates
        .iter()
        .filter(|candidate| candidate.kind.is_none())
    {
        let key = normalize_header(&candidate.key);
        if key.is_empty() {
            continue;
        }
        let replace = best.get(&key).is_none_or(|current| {
            generic_priority(candidate.source) > generic_priority(current.source)
        });
        if replace {
            best.insert(key, candidate);
        }
    }
    let mut properties = BTreeMap::new();
    for candidate in best.values() {
        properties.insert(
            candidate.key.clone(),
            ProvenancedText {
                value: candidate.value.clone(),
                source: candidate.source,
                detail: candidate.detail.clone(),
            },
        );
    }
    properties
}

fn field_priority(kind: FieldKind, source: DataSource) -> u8 {
    let board = 1;
    let schematic = 2;
    let bom = 3;
    match kind {
        FieldKind::Value => match source {
            DataSource::Schematic => 3,
            DataSource::Board => 2,
            DataSource::Bom => 1,
            _ => 0,
        },
        FieldKind::Footprint => match source {
            DataSource::Board => 3,
            DataSource::Schematic => 2,
            DataSource::Bom => 1,
            _ => 0,
        },
        FieldKind::Mpn | FieldKind::Manufacturer | FieldKind::Datasheet | FieldKind::Lcsc => {
            match source {
                DataSource::Bom => bom + 1,
                DataSource::Schematic => schematic + 1,
                DataSource::Board => board + 1,
                _ => 0,
            }
        }
        FieldKind::Description => match source {
            DataSource::Bom => bom,
            DataSource::Board => board,
            DataSource::Schematic => schematic,
            _ => 0,
        },
    }
}

fn generic_priority(source: DataSource) -> u8 {
    match source {
        DataSource::Bom => 3,
        DataSource::Schematic => 2,
        DataSource::Board => 1,
        DataSource::Derived | DataSource::User => 4,
        DataSource::Missing => 0,
    }
}

fn truncate_for_message(value: &str) -> String {
    const LIMIT: usize = 96;
    if value.chars().count() <= LIMIT {
        value.to_owned()
    } else {
        format!("{}…", value.chars().take(LIMIT).collect::<String>())
    }
}

fn normalize_header(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_reference_key(key: &str) -> bool {
    matches!(
        normalize_header(key).as_str(),
        "reference"
            | "references"
            | "ref"
            | "refs"
            | "refdes"
            | "designator"
            | "designators"
            | "designator s"
            | "reference designator"
            | "reference designators"
            | "part reference"
            | "component"
            | "components"
    )
}

fn field_kind(key: &str) -> Option<FieldKind> {
    match normalize_header(key).as_str() {
        "value" | "val" | "comment" | "comments" => Some(FieldKind::Value),
        "footprint" | "package" => Some(FieldKind::Footprint),
        "mpn"
        | "manufacturer part number"
        | "manufacturer part"
        | "mfr part number"
        | "mfr part"
        | "mfr part no"
        | "mfr part #"
        | "mfg part number"
        | "mfg part"
        | "mfg part no"
        | "mfg part #"
        | "manufacturer part no"
        | "manufacturer part #"
        | "part number"
        | "part no"
        | "part #" => Some(FieldKind::Mpn),
        "manufacturer" | "mfr" | "mfg" | "manufacturer name" | "brand" => {
            Some(FieldKind::Manufacturer)
        }
        "datasheet" | "data sheet" | "datasheet url" | "datasheet link" | "datasheet uri" => {
            Some(FieldKind::Datasheet)
        }
        "description" | "description en" | "part description" => Some(FieldKind::Description),
        "lcsc"
        | "lcsc part"
        | "lcsc part number"
        | "lcsc part no"
        | "lcsc part #"
        | "jlcpcb part"
        | "jlcpcb part number"
        | "jlcpcb part #"
        | "supplier part"
        | "supplier part number"
        | "supplier part #" => Some(FieldKind::Lcsc),
        _ => None,
    }
}

fn is_dnp_column(key: &str) -> bool {
    matches!(
        normalize_header(key).as_str(),
        "dnp" | "do not populate" | "do not install" | "dni" | "excluded"
    )
}

fn is_true(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "yes" | "true" | "y" | "dnp" | "excluded"
    )
}

fn classify_component(
    reference: &str,
    value: Option<&ProvenancedText>,
    mpn: Option<&ProvenancedText>,
    description: Option<&ProvenancedText>,
    footprint: Option<&ProvenancedText>,
    properties: &BTreeMap<String, ProvenancedText>,
) -> (ComponentClass, Confidence, String) {
    let prefix = reference
        .chars()
        .take_while(|character| character.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_uppercase();
    let value_text = value.map(|field| field.value.as_str()).unwrap_or_default();
    let mpn_text = mpn.map(|field| field.value.as_str()).unwrap_or_default();
    let description_text = description
        .map(|field| field.value.as_str())
        .unwrap_or_default();
    let footprint_text = footprint
        .map(|field| field.value.as_str())
        .unwrap_or_default();
    let mut text_parts = vec![value_text, mpn_text, description_text, footprint_text];
    for property in properties.values() {
        text_parts.push(property.value.as_str());
    }
    let haystack = text_parts.join(" ").to_ascii_lowercase();
    let context = |basis: &str| format!("{basis}; ref={reference}");

    let from_text = |class: ComponentClass, basis: &str| (class, Confidence::High, context(basis));
    if haystack.contains("igbt") {
        return from_text(ComponentClass::Igbt, "device text mentions IGBT");
    }
    if haystack.contains("mosfet")
        || haystack.contains("nmos")
        || haystack.contains("pmos")
        || haystack.contains("dmos")
        || haystack.contains("n-channel")
        || haystack.contains("p-channel")
    {
        return from_text(ComponentClass::Mosfet, "device text mentions MOSFET");
    }
    if haystack.contains("npn") || haystack.contains("pnp") || haystack.contains("bjt") {
        return from_text(ComponentClass::Transistor, "device text mentions BJT");
    }
    if haystack.contains("gate driver") || haystack.contains("gate-driver") {
        return from_text(
            ComponentClass::GateDriver,
            "device text mentions gate driver",
        );
    }
    if haystack.contains("current sense")
        || haystack.contains("current-sense")
        || haystack.contains("shunt monitor")
        || haystack.contains("sense amplifier")
    {
        return from_text(
            ComponentClass::CurrentSense,
            "device text mentions current sensing",
        );
    }
    if haystack.contains("pwm controller") || haystack.contains("power controller") {
        return from_text(
            ComponentClass::Controller,
            "device text mentions power controller",
        );
    }
    if haystack.contains("ldo")
        || haystack.contains("voltage regulator")
        || haystack.contains("linear regulator")
    {
        return from_text(
            ComponentClass::Regulator,
            "device text mentions voltage regulator",
        );
    }
    if haystack.contains("e-fuse")
        || haystack.contains("efuse")
        || haystack.contains("hot swap")
        || haystack.contains("hot-swap")
        || haystack.contains("ideal diode")
    {
        return from_text(
            ComponentClass::Protection,
            "device text mentions a protection function",
        );
    }

    match prefix.as_str() {
        "Q" | "M" => {
            let device_text = if mpn_text.is_empty() {
                value_text
            } else {
                mpn_text
            };
            if mpn_suggests_mosfet(device_text) {
                (
                    ComponentClass::Mosfet,
                    Confidence::Medium,
                    context("MPN prefix heuristic suggests MOSFET; confirm against datasheet"),
                )
            } else {
                (
                    ComponentClass::Transistor,
                    Confidence::Low,
                    context("Q/M reference with no MOSFET evidence; confirm transistor type"),
                )
            }
        }
        "D" => {
            if haystack.contains("led") || reference.to_ascii_uppercase().starts_with("LED") {
                from_text(ComponentClass::Led, "D reference and LED evidence")
            } else {
                from_text(ComponentClass::Diode, "D reference prefix")
            }
        }
        "L" => {
            if haystack.contains("ferrite") {
                from_text(
                    ComponentClass::FerriteBead,
                    "L reference with ferrite evidence",
                )
            } else {
                from_text(ComponentClass::Inductor, "L reference prefix")
            }
        }
        "T" => (
            ComponentClass::Transformer,
            Confidence::Medium,
            context("T reference prefix; confirm transformer role"),
        ),
        "FB" => from_text(ComponentClass::FerriteBead, "FB reference prefix"),
        "C" => from_text(ComponentClass::Capacitor, "C reference prefix"),
        "R" => from_text(ComponentClass::Resistor, "R reference prefix"),
        "U" | "IC" => {
            if haystack.contains("driver") {
                from_text(ComponentClass::GateDriver, "U reference and driver text")
            } else if haystack.contains("controller")
                || haystack.contains("pwm")
                || haystack.contains("buck")
                || haystack.contains("boost")
                || haystack.contains("flyback")
            {
                from_text(
                    ComponentClass::Controller,
                    "U reference and power-controller text",
                )
            } else if haystack.contains("regulator") || haystack.contains("ldo") {
                from_text(ComponentClass::Regulator, "U reference and regulator text")
            } else if haystack.contains("protection")
                || haystack.contains("e-fuse")
                || haystack.contains("efuse")
            {
                from_text(
                    ComponentClass::Protection,
                    "U reference and protection text",
                )
            } else {
                from_text(ComponentClass::IntegratedCircuit, "U reference prefix")
            }
        }
        "VR" => from_text(ComponentClass::Regulator, "VR reference prefix"),
        "RT" | "TH" | "NTC" | "PTC" => {
            from_text(ComponentClass::Thermistor, "thermistor reference prefix")
        }
        "F" => from_text(ComponentClass::Protection, "F reference prefix"),
        "SW" => from_text(ComponentClass::Switch, "SW reference prefix"),
        "J" | "P" | "CN" | "CON" | "USB" | "USBC" => {
            from_text(ComponentClass::Connector, "connector reference prefix")
        }
        "LED" => from_text(ComponentClass::Led, "LED reference prefix"),
        _ => {
            if haystack.contains("mosfet") {
                from_text(ComponentClass::Mosfet, "device text mentions MOSFET")
            } else if haystack.contains("diode") {
                from_text(ComponentClass::Diode, "device text mentions diode")
            } else if haystack.contains("inductor") {
                from_text(ComponentClass::Inductor, "device text mentions inductor")
            } else if haystack.contains("capacitor") {
                from_text(ComponentClass::Capacitor, "device text mentions capacitor")
            } else if haystack.contains("resistor") {
                from_text(ComponentClass::Resistor, "device text mentions resistor")
            } else {
                (
                    ComponentClass::Other,
                    Confidence::Low,
                    context("reference prefix not mapped to a known device class"),
                )
            }
        }
    }
}

fn mpn_suggests_mosfet(mpn: &str) -> bool {
    let mpn = mpn.trim().to_ascii_uppercase();
    [
        "AO3", "AO4", "AOD", "AON", "AOT", "BSC", "BSO", "BSZ", "CJAC", "CJQ", "CSD", "DMN", "DMP",
        "FDS", "IPB", "IPD", "IPW", "IRF", "IRL", "NVMFS", "PMV", "PSMN", "SI4", "SI7", "STD",
        "STL",
    ]
    .iter()
    .any(|prefix| mpn.starts_with(prefix))
}

fn topology_hints(components: &[ComponentRecord]) -> Vec<TopologyHypothesis> {
    let switches = components
        .iter()
        .filter(|component| component.class.is_switch())
        .count();
    let inductors = components
        .iter()
        .filter(|component| component.class == ComponentClass::Inductor)
        .count();
    let transformers = components
        .iter()
        .filter(|component| component.class == ComponentClass::Transformer)
        .count();
    let diodes = components
        .iter()
        .filter(|component| component.class == ComponentClass::Diode)
        .count();
    let controllers = components
        .iter()
        .filter(|component| component.class == ComponentClass::Controller)
        .count();
    let drivers = components
        .iter()
        .filter(|component| component.class == ComponentClass::GateDriver)
        .count();
    let haystack = components
        .iter()
        .map(|component| component.text().to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let mut hints = Vec::new();
    let push = |topology: &str,
                confidence: Confidence,
                evidence: Vec<String>,
                hints: &mut Vec<TopologyHypothesis>| {
        if hints.iter().any(|hint| hint.topology == topology) {
            return;
        }
        hints.push(TopologyHypothesis {
            topology: topology.to_owned(),
            confidence,
            evidence,
            needs_confirmation: true,
            source: TopologySource::ComponentMix,
        });
    };

    if haystack.contains("four-switch")
        || haystack.contains("four switch")
        || haystack.contains("4-switch")
        || haystack.contains("4 switch")
    {
        push(
            "Four-switch power stage (likely buck-boost; confirm nets)",
            Confidence::Medium,
            vec!["component metadata mentions a four-switch topology".to_owned()],
            &mut hints,
        );
    }
    if haystack.contains("buck-boost") || haystack.contains("buck boost") {
        push(
            "Buck-boost power stage (confirm nets)",
            Confidence::Medium,
            vec!["component metadata mentions buck-boost".to_owned()],
            &mut hints,
        );
    }
    if switches >= 4 && inductors >= 1 {
        push(
            "Four-switch buck-boost / full-bridge power stage (possible)",
            Confidence::Low,
            vec![format!(
                "{switches} switching devices and {inductors} inductor(s) are present"
            )],
            &mut hints,
        );
    } else if switches >= 2 && inductors >= 1 {
        push(
            "Synchronous buck or boost power stage (possible)",
            Confidence::Low,
            vec![format!(
                "{switches} switching devices and {inductors} inductor(s) are present"
            )],
            &mut hints,
        );
    } else if switches >= 1 && diodes >= 1 && inductors >= 1 {
        push(
            "Non-synchronous buck, boost or buck-boost stage (possible)",
            Confidence::Low,
            vec![format!(
                "{switches} switching device(s), {diodes} diode(s), {inductors} inductor(s)"
            )],
            &mut hints,
        );
    }
    if transformers >= 1 {
        push(
            "Isolated converter stage (possible)",
            Confidence::Low,
            vec![format!("{transformers} transformer(s) are present")],
            &mut hints,
        );
    }
    if switches >= 1 && (controllers >= 1 || drivers >= 1) {
        push(
            "Switched-mode power stage (possible)",
            Confidence::Low,
            vec![format!(
                "{controllers} controller(s), {drivers} gate driver(s), {switches} switching device(s)"
            )],
            &mut hints,
        );
    }
    hints.sort_by_key(|hint| match hint.confidence {
        Confidence::High => 0,
        Confidence::Medium => 1,
        Confidence::Low => 2,
    });
    hints
}

fn inventory_stats(components: &[ComponentRecord]) -> InventoryStats {
    let mut stats = InventoryStats {
        total: components.len(),
        ..InventoryStats::default()
    };
    for component in components {
        stats.board_footprints += usize::from(component.has_board_footprint);
        stats.schematic_symbols += usize::from(component.has_schematic_symbol);
        stats.bom_components += usize::from(component.has_bom_row);
        stats.with_mpn += usize::from(component.mpn.is_some());
        stats.with_manufacturer += usize::from(component.manufacturer.is_some());
        stats.with_datasheet += usize::from(component.datasheet.is_some());
        stats.power_candidates += usize::from(component.class.is_power_candidate());
        *stats
            .by_class
            .entry(component.class.label().to_owned())
            .or_insert(0) += 1;
    }
    stats
}

fn reference_sort_key(reference: &str) -> (String, u32, String) {
    let reference = reference.trim().to_ascii_uppercase();
    let digit_index = reference
        .char_indices()
        .find(|(_, character)| character.is_ascii_digit())
        .map(|(index, _)| index)
        .unwrap_or(reference.len());
    let prefix = reference[..digit_index].to_owned();
    let digits = reference[digit_index..]
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect::<String>();
    let suffix = reference[digit_index + digits.len()..].to_owned();
    let number = digits.parse().unwrap_or(u32::MAX);
    (prefix, number, suffix)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use circuitscope_kicad::{import_project, parse_netlist};

    use super::*;

    fn schematic_symbol(reference: &str, value: &str, extra: &str) -> String {
        format!(
            r#"(symbol
                (lib_id "Test:{reference}")
                (at 0 0 0)
                (unit 1)
                (in_bom yes)
                (on_board yes)
                (dnp no)
                (property "Reference" "{reference}")
                (property "Value" "{value}")
                {extra}
            )"#
        )
    }

    fn fixture_project() -> LoadedProject {
        let directory = tempfile::tempdir().unwrap();
        let board_fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        let board_path = directory.path().join("demo.kicad_pcb");
        fs::copy(board_fixture, &board_path).unwrap();
        let symbols = [
            schematic_symbol(
                "R1",
                "10k",
                r#"(property "Footprint" "Resistor_SMD:R_0603_1608Metric")"#,
            ),
            schematic_symbol(
                "Q1",
                "IPB042N10N3G",
                r#"(property "Footprint" "Navelect_Board:TO-263-2")"#,
            ),
            schematic_symbol(
                "Q2",
                "IPB042N10N3G",
                r#"(property "MPN" "IPB042N10N3G")
                   (property "Manufacturer" "Infineon")
                   (property "Datasheet" "https://example.invalid/q2")"#,
            ),
            schematic_symbol("Q3", "IPB042N10N3G", ""),
            schematic_symbol("Q4", "IPB042N10N3G", ""),
            schematic_symbol("L1", "22uH", r#"(property "Description" "Power inductor")"#),
        ]
        .join("\n");
        fs::write(
            directory.path().join("demo.kicad_sch"),
            format!("(kicad_sch (version 20260306) (generator \"eeschema\") {symbols})"),
        )
        .unwrap();
        fs::write(
            directory.path().join("bom.csv"),
            "Reference,Value,MPN,Manufacturer,Datasheet\n\
             R1,10k,RC0603FR-0710KL,Yageo,https://example.invalid/r1\n\
             Q1,IPB042N10N3G,IPB042N10N3G,Infineon,https://example.invalid/q1\n",
        )
        .unwrap();
        import_project(&board_path).unwrap()
    }

    #[test]
    fn inventory_merges_sources_and_records_provenance() {
        let project = fixture_project();
        assert!(project.schematic.is_some());
        assert!(project.bom.is_some());
        let inventory = build_component_inventory(&project);
        assert_eq!(inventory.stats.total, 7);
        assert_eq!(inventory.stats.board_footprints, 2);
        assert_eq!(inventory.stats.schematic_symbols, 6);
        assert_eq!(inventory.stats.bom_components, 2);
        assert!(!inventory.limitations.is_empty());

        let resistor = inventory.component("R1").unwrap();
        assert_eq!(resistor.value.as_ref().unwrap().value, "10k");
        assert_eq!(
            resistor.value.as_ref().unwrap().source,
            DataSource::Schematic
        );
        assert_eq!(
            resistor.footprint.as_ref().unwrap().source,
            DataSource::Board
        );
        assert_eq!(resistor.mpn.as_ref().unwrap().source, DataSource::Bom);
        assert_eq!(resistor.lcsc.as_ref().unwrap().value, "C25804");
        assert_eq!(resistor.lcsc.as_ref().unwrap().source, DataSource::Board);

        let mosfet = inventory.component("Q1").unwrap();
        assert_eq!(mosfet.class, ComponentClass::Mosfet);
        assert!(!mosfet.has_board_footprint);
        assert!(mosfet.has_schematic_symbol);
        assert!(mosfet.has_bom_row);
        assert_eq!(mosfet.mpn.as_ref().unwrap().source, DataSource::Bom);

        let schematic_mpn = inventory.component("Q2").unwrap();
        assert_eq!(
            schematic_mpn.mpn.as_ref().unwrap().source,
            DataSource::Schematic
        );

        let capacitor = inventory.component("C1").unwrap();
        assert_eq!(capacitor.class, ComponentClass::Capacitor);
        assert!(capacitor.has_board_footprint);
        assert!(!capacitor.has_schematic_symbol);
        assert!(!capacitor.has_bom_row);

        let inductor = inventory.component("L1").unwrap();
        assert_eq!(inductor.class, ComponentClass::Inductor);
    }

    #[test]
    fn topology_hint_uses_component_mix_but_requires_confirmation() {
        let inventory = build_component_inventory(&fixture_project());
        assert!(
            inventory
                .topology_hints
                .iter()
                .any(|hint| hint.topology.contains("Four-switch"))
        );
        assert!(
            inventory
                .topology_hints
                .iter()
                .all(|hint| hint.needs_confirmation)
        );
    }

    #[test]
    fn netlist_connections_are_attached_to_component_records() {
        let mut project = fixture_project();
        let netlist = parse_netlist(
            r#"
            (export
              (version "E")
              (design (source "/tmp/demo.kicad_sch"))
              (components (comp (ref "Q1") (value "IPB042N10N3G")))
              (nets
                (net (code "1") (name "SW")
                  (node (ref "Q1") (pin "2") (pinfunction "D_2") (pintype "passive"))
                  (node (ref "L1") (pin "1") (pinfunction "1_1") (pintype "passive")))
                (net (code "2") (name "GND")
                  (node (ref "Q1") (pin "3") (pinfunction "S_3") (pintype "passive"))))
            )"#,
            None,
        )
        .unwrap();
        project.netlist = Some(netlist);
        project.netlist_error = None;
        let inventory = build_component_inventory(&project);
        let q1 = inventory.component("Q1").unwrap();
        assert_eq!(q1.connections.len(), 2);
        assert_eq!(q1.connections[0].net, "SW");
        assert_eq!(q1.connections[0].pin, "2");
        assert_eq!(inventory.stats.netlist_nets, 2);
        assert_eq!(inventory.stats.netlist_connections, 3);
        assert!(inventory.power_stage.is_some());
        assert!(
            inventory
                .limitations
                .iter()
                .any(|limitation| limitation.contains("KiCad connectivity was extracted"))
        );
    }
}
