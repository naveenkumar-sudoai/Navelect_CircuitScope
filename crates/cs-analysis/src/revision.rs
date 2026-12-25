//! Deterministic board revision summaries and structural diffs.
//!
//! The fingerprint is an FNV-1a digest of a canonical revision summary, not a
//! cryptographic signature. Geometry and network metadata are summarized rather
//! than compared segment-by-segment; electrical analysis results are not part
//! of a board revision.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use circuitscope_core::{Board, Point, Severity};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionComponent {
    pub key: String,
    pub reference: String,
    pub value: String,
    pub library_id: String,
    pub layer: String,
    pub position: Point,
    pub rotation_deg: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionNet {
    pub name: String,
    pub pads: usize,
    pub components: Vec<String>,
    pub track_segments: usize,
    pub track_length_mm: f64,
    pub vias: usize,
    pub zones: usize,
    pub copper_layers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionStackupLayer {
    pub name: String,
    pub kind: String,
    pub thickness_mm: Option<f64>,
    pub material: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardRevision {
    pub fingerprint: String,
    pub file_name: String,
    pub generator: Option<String>,
    pub generator_version: Option<String>,
    pub format_version: Option<String>,
    pub board_thickness_mm: f64,
    pub copper_layers: Vec<String>,
    pub stackup: Vec<RevisionStackupLayer>,
    pub components: Vec<RevisionComponent>,
    pub nets: Vec<RevisionNet>,
    pub track_count: usize,
    pub track_length_mm: f64,
    pub via_count: usize,
    pub zone_count: usize,
    pub filled_zone_polygons: usize,
    pub footprint_count: usize,
    pub pad_count: usize,
    pub finding_count: usize,
    pub error_finding_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionFieldChange {
    pub field: String,
    pub baseline: String,
    pub current: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionComponentChange {
    pub key: String,
    pub reference: String,
    pub changes: Vec<RevisionFieldChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionNetChange {
    pub net: String,
    pub changes: Vec<RevisionFieldChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionDiff {
    pub baseline_fingerprint: String,
    pub current_fingerprint: String,
    pub identical: bool,
    pub added_components: Vec<RevisionComponent>,
    pub removed_components: Vec<RevisionComponent>,
    pub changed_components: Vec<RevisionComponentChange>,
    pub added_nets: Vec<RevisionNet>,
    pub removed_nets: Vec<RevisionNet>,
    pub changed_nets: Vec<RevisionNetChange>,
    pub metadata_changes: Vec<RevisionFieldChange>,
    pub stackup_changes: Vec<RevisionFieldChange>,
    pub count_changes: Vec<RevisionFieldChange>,
}

pub fn summarize_board(board: &Board) -> BoardRevision {
    let mut revision = BoardRevision {
        fingerprint: String::new(),
        file_name: board
            .source
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("(unknown)")
            .to_owned(),
        generator: board.source.generator.clone(),
        generator_version: board.source.generator_version.clone(),
        format_version: board.source.format_version.clone(),
        board_thickness_mm: board.thickness_mm,
        copper_layers: board.copper_layers.clone(),
        stackup: board
            .stackup
            .iter()
            .map(|layer| RevisionStackupLayer {
                name: layer.name.clone(),
                kind: format!("{:?}", layer.kind),
                thickness_mm: layer.thickness_mm,
                material: layer.material.clone(),
            })
            .collect(),
        components: summarize_components(board),
        nets: summarize_nets(board),
        track_count: board.tracks.len(),
        track_length_mm: board.tracks.iter().map(|track| track.length_mm).sum(),
        via_count: board.vias.len(),
        zone_count: board.zones.len(),
        filled_zone_polygons: board.zones.iter().map(|zone| zone.filled.len()).sum(),
        footprint_count: board.footprints.len(),
        pad_count: board
            .footprints
            .iter()
            .map(|footprint| footprint.pads.len())
            .sum(),
        finding_count: board.findings.len(),
        error_finding_count: board
            .findings
            .iter()
            .filter(|finding| finding.severity == Severity::Error)
            .count(),
    };
    revision.fingerprint = revision_fingerprint(&revision);
    revision
}

fn summarize_components(board: &Board) -> Vec<RevisionComponent> {
    let mut groups: BTreeMap<String, Vec<&circuitscope_core::Footprint>> = BTreeMap::new();
    for footprint in &board.footprints {
        groups
            .entry(footprint.reference.clone())
            .or_default()
            .push(footprint);
    }
    let mut components = Vec::new();
    for (reference, mut footprints) in groups {
        footprints.sort_by(|a, b| {
            a.library_id
                .cmp(&b.library_id)
                .then_with(|| a.position.x.total_cmp(&b.position.x))
                .then_with(|| a.position.y.total_cmp(&b.position.y))
                .then_with(|| a.layer.cmp(&b.layer))
        });
        let duplicate = footprints.len() > 1;
        for (index, footprint) in footprints.into_iter().enumerate() {
            let key = if duplicate {
                format!("{reference}#{}", index + 1)
            } else {
                reference.clone()
            };
            components.push(RevisionComponent {
                key,
                reference: footprint.reference.clone(),
                value: footprint.value.clone(),
                library_id: footprint.library_id.clone(),
                layer: footprint.layer.clone(),
                position: footprint.position,
                rotation_deg: footprint.rotation_deg,
            });
        }
    }
    components
}

fn summarize_nets(board: &Board) -> Vec<RevisionNet> {
    board
        .nets
        .values()
        .map(|net| {
            let mut components = net.components.clone();
            components.sort();
            components.dedup();
            let mut copper_layers = net.copper_layers.clone();
            copper_layers.sort();
            copper_layers.dedup();
            RevisionNet {
                name: net.name.clone(),
                pads: net.pads,
                components,
                track_segments: net.track_segments,
                track_length_mm: net.track_length_mm,
                vias: net.vias,
                zones: net.zones,
                copper_layers,
            }
        })
        .collect()
}

fn revision_fingerprint(revision: &BoardRevision) -> String {
    let mut text = String::new();
    let _ = writeln!(
        text,
        "generator={:?}|version={:?}|format={:?}|thickness={:.6}",
        revision.generator,
        revision.generator_version,
        revision.format_version,
        revision.board_thickness_mm
    );
    let _ = writeln!(text, "copper={:?}", revision.copper_layers);
    for layer in &revision.stackup {
        let _ = writeln!(
            text,
            "stack={}|{}|{:?}|{:?}",
            layer.name, layer.kind, layer.thickness_mm, layer.material
        );
    }
    for component in &revision.components {
        let _ = writeln!(
            text,
            "component={}|{}|{}|{}|{}|{:.4},{:.4}|{:.4}",
            component.key,
            component.reference,
            component.value,
            component.library_id,
            component.layer,
            component.position.x,
            component.position.y,
            component.rotation_deg
        );
    }
    for net in &revision.nets {
        let _ = writeln!(
            text,
            "net={}|pads={}|components={:?}|segments={}|length={:.6}|vias={}|zones={}|layers={:?}",
            net.name,
            net.pads,
            net.components,
            net.track_segments,
            net.track_length_mm,
            net.vias,
            net.zones,
            net.copper_layers
        );
    }
    let _ = writeln!(
        text,
        "counts={}|{:.6}|{}|{}|{}|{}|{}|{}|{}",
        revision.track_count,
        revision.track_length_mm,
        revision.via_count,
        revision.zone_count,
        revision.filled_zone_polygons,
        revision.footprint_count,
        revision.pad_count,
        revision.finding_count,
        revision.error_finding_count
    );
    fnv1a64(text.as_bytes())
}

fn fnv1a64(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn compare_revisions(baseline: &BoardRevision, current: &BoardRevision) -> RevisionDiff {
    let baseline_components = baseline
        .components
        .iter()
        .map(|component| (component.key.as_str(), component))
        .collect::<BTreeMap<_, _>>();
    let current_components = current
        .components
        .iter()
        .map(|component| (component.key.as_str(), component))
        .collect::<BTreeMap<_, _>>();
    let mut added_components = Vec::new();
    let mut removed_components = Vec::new();
    let mut changed_components = Vec::new();
    for (key, current_component) in &current_components {
        match baseline_components.get(key) {
            Some(baseline_component) => {
                let changes = component_changes(baseline_component, current_component);
                if !changes.is_empty() {
                    changed_components.push(RevisionComponentChange {
                        key: (*key).to_owned(),
                        reference: current_component.reference.clone(),
                        changes,
                    });
                }
            }
            None => added_components.push((*current_component).clone()),
        }
    }
    for (key, baseline_component) in &baseline_components {
        if !current_components.contains_key(key) {
            removed_components.push((*baseline_component).clone());
        }
    }
    added_components.sort_by(|a, b| a.key.cmp(&b.key));
    removed_components.sort_by(|a, b| a.key.cmp(&b.key));

    let baseline_nets = baseline
        .nets
        .iter()
        .map(|net| (net.name.as_str(), net))
        .collect::<BTreeMap<_, _>>();
    let current_nets = current
        .nets
        .iter()
        .map(|net| (net.name.as_str(), net))
        .collect::<BTreeMap<_, _>>();
    let mut added_nets = Vec::new();
    let mut removed_nets = Vec::new();
    let mut changed_nets = Vec::new();
    for (name, current_net) in &current_nets {
        match baseline_nets.get(name) {
            Some(baseline_net) => {
                let changes = net_changes(baseline_net, current_net);
                if !changes.is_empty() {
                    changed_nets.push(RevisionNetChange {
                        net: (*name).to_owned(),
                        changes,
                    });
                }
            }
            None => added_nets.push((*current_net).clone()),
        }
    }
    for (name, baseline_net) in &baseline_nets {
        if !current_nets.contains_key(name) {
            removed_nets.push((*baseline_net).clone());
        }
    }
    added_nets.sort_by(|a, b| a.name.cmp(&b.name));
    removed_nets.sort_by(|a, b| a.name.cmp(&b.name));
    changed_nets.sort_by(|a, b| a.net.cmp(&b.net));

    let mut metadata_changes = Vec::new();
    field_change(
        &mut metadata_changes,
        "generator",
        &format!("{:?}", baseline.generator),
        &format!("{:?}", current.generator),
    );
    field_change(
        &mut metadata_changes,
        "generator version",
        &format!("{:?}", baseline.generator_version),
        &format!("{:?}", current.generator_version),
    );
    field_change(
        &mut metadata_changes,
        "format version",
        &format!("{:?}", baseline.format_version),
        &format!("{:?}", current.format_version),
    );
    field_change(
        &mut metadata_changes,
        "board thickness mm",
        &format!("{:.4}", baseline.board_thickness_mm),
        &format!("{:.4}", current.board_thickness_mm),
    );
    field_change(
        &mut metadata_changes,
        "copper layers",
        &format!("{:?}", baseline.copper_layers),
        &format!("{:?}", current.copper_layers),
    );

    let mut stackup_changes = Vec::new();
    let baseline_stackup = baseline
        .stackup
        .iter()
        .map(|layer| (layer.name.as_str(), layer))
        .collect::<BTreeMap<_, _>>();
    let current_stackup = current
        .stackup
        .iter()
        .map(|layer| (layer.name.as_str(), layer))
        .collect::<BTreeMap<_, _>>();
    let stackup_names = baseline_stackup
        .keys()
        .chain(current_stackup.keys())
        .copied()
        .collect::<BTreeSet<_>>();
    for name in stackup_names {
        let baseline_value = baseline_stackup
            .get(name)
            .map(|layer| format_stackup(layer))
            .unwrap_or_else(|| "<absent>".to_owned());
        let current_value = current_stackup
            .get(name)
            .map(|layer| format_stackup(layer))
            .unwrap_or_else(|| "<absent>".to_owned());
        field_change(
            &mut stackup_changes,
            &format!("stackup[{name}]"),
            &baseline_value,
            &current_value,
        );
    }
    let baseline_order = baseline
        .stackup
        .iter()
        .map(|layer| layer.name.as_str())
        .collect::<Vec<_>>()
        .join(" > ");
    let current_order = current
        .stackup
        .iter()
        .map(|layer| layer.name.as_str())
        .collect::<Vec<_>>()
        .join(" > ");
    field_change(
        &mut stackup_changes,
        "stackup order",
        &baseline_order,
        &current_order,
    );

    let mut count_changes = Vec::new();
    count_change(
        &mut count_changes,
        "nets",
        baseline.nets.len(),
        current.nets.len(),
    );
    count_change(
        &mut count_changes,
        "tracks",
        baseline.track_count,
        current.track_count,
    );
    count_f64_change(
        &mut count_changes,
        "track length mm",
        baseline.track_length_mm,
        current.track_length_mm,
    );
    count_change(
        &mut count_changes,
        "vias",
        baseline.via_count,
        current.via_count,
    );
    count_change(
        &mut count_changes,
        "zones",
        baseline.zone_count,
        current.zone_count,
    );
    count_change(
        &mut count_changes,
        "filled zone polygons",
        baseline.filled_zone_polygons,
        current.filled_zone_polygons,
    );
    count_change(
        &mut count_changes,
        "footprints",
        baseline.footprint_count,
        current.footprint_count,
    );
    count_change(
        &mut count_changes,
        "pads",
        baseline.pad_count,
        current.pad_count,
    );
    count_change(
        &mut count_changes,
        "findings",
        baseline.finding_count,
        current.finding_count,
    );
    count_change(
        &mut count_changes,
        "error findings",
        baseline.error_finding_count,
        current.error_finding_count,
    );

    let identical = added_components.is_empty()
        && removed_components.is_empty()
        && changed_components.is_empty()
        && added_nets.is_empty()
        && removed_nets.is_empty()
        && changed_nets.is_empty()
        && metadata_changes.is_empty()
        && stackup_changes.is_empty()
        && count_changes.is_empty();
    RevisionDiff {
        baseline_fingerprint: baseline.fingerprint.clone(),
        current_fingerprint: current.fingerprint.clone(),
        identical,
        added_components,
        removed_components,
        changed_components,
        added_nets,
        removed_nets,
        changed_nets,
        metadata_changes,
        stackup_changes,
        count_changes,
    }
}

fn component_changes(
    baseline: &RevisionComponent,
    current: &RevisionComponent,
) -> Vec<RevisionFieldChange> {
    let mut changes = Vec::new();
    field_change(&mut changes, "value", &baseline.value, &current.value);
    field_change(
        &mut changes,
        "library",
        &baseline.library_id,
        &current.library_id,
    );
    field_change(&mut changes, "layer", &baseline.layer, &current.layer);
    field_change(
        &mut changes,
        "position mm",
        &format!("({:.3}, {:.3})", baseline.position.x, baseline.position.y),
        &format!("({:.3}, {:.3})", current.position.x, current.position.y),
    );
    field_change(
        &mut changes,
        "rotation",
        &format!("{:.3}", baseline.rotation_deg),
        &format!("{:.3}", current.rotation_deg),
    );
    changes
}

fn net_changes(baseline: &RevisionNet, current: &RevisionNet) -> Vec<RevisionFieldChange> {
    let mut changes = Vec::new();
    count_change(&mut changes, "pads", baseline.pads, current.pads);
    field_change(
        &mut changes,
        "components",
        &format!("{:?}", baseline.components),
        &format!("{:?}", current.components),
    );
    count_change(
        &mut changes,
        "track segments",
        baseline.track_segments,
        current.track_segments,
    );
    count_f64_change(
        &mut changes,
        "track length mm",
        baseline.track_length_mm,
        current.track_length_mm,
    );
    count_change(&mut changes, "vias", baseline.vias, current.vias);
    count_change(&mut changes, "zones", baseline.zones, current.zones);
    field_change(
        &mut changes,
        "copper layers",
        &format!("{:?}", baseline.copper_layers),
        &format!("{:?}", current.copper_layers),
    );
    changes
}

fn format_stackup(layer: &RevisionStackupLayer) -> String {
    format!(
        "{} {:?} {:?}",
        layer.kind, layer.thickness_mm, layer.material
    )
}

fn field_change(
    changes: &mut Vec<RevisionFieldChange>,
    field: &str,
    baseline: &str,
    current: &str,
) {
    if baseline != current {
        changes.push(RevisionFieldChange {
            field: field.to_owned(),
            baseline: baseline.to_owned(),
            current: current.to_owned(),
        });
    }
}

fn count_change(
    changes: &mut Vec<RevisionFieldChange>,
    field: &str,
    baseline: usize,
    current: usize,
) {
    if baseline != current {
        changes.push(RevisionFieldChange {
            field: field.to_owned(),
            baseline: baseline.to_string(),
            current: current.to_string(),
        });
    }
}

fn count_f64_change(
    changes: &mut Vec<RevisionFieldChange>,
    field: &str,
    baseline: f64,
    current: f64,
) {
    if (baseline - current).abs() > 1.0e-9 {
        changes.push(RevisionFieldChange {
            field: field.to_owned(),
            baseline: format!("{baseline:.6}"),
            current: format!("{current:.6}"),
        });
    }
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

    #[test]
    fn summarizes_a_board_and_is_deterministic() {
        let board = fixture_board();
        let first = summarize_board(&board);
        let second = summarize_board(&board);
        assert_eq!(first.fingerprint, second.fingerprint);
        assert_eq!(first.fingerprint.len(), 16);
        assert_eq!(first.components.len(), board.footprints.len());
        assert_eq!(first.nets.len(), board.nets.len());
        assert_eq!(first.footprint_count, 2);
        assert_eq!(first.copper_layers, vec!["F.Cu", "B.Cu"]);
        assert!(!first.stackup.is_empty());
    }

    #[test]
    fn identical_revisions_have_no_diff() {
        let baseline = summarize_board(&fixture_board());
        let current = summarize_board(&fixture_board());
        let diff = compare_revisions(&baseline, &current);
        assert!(diff.identical);
        assert!(diff.added_components.is_empty());
        assert!(diff.removed_nets.is_empty());
    }

    #[test]
    fn reports_changed_component_and_added_net() {
        let mut board = fixture_board();
        let baseline = summarize_board(&board);
        board.footprints[0].value = "12k".to_owned();
        board.nets.insert(
            "SIGNAL".to_owned(),
            circuitscope_core::board::NetSummary {
                name: "SIGNAL".to_owned(),
                pads: 1,
                components: vec!["R1".to_owned()],
                track_segments: 0,
                track_length_mm: 0.0,
                vias: 0,
                zones: 0,
                copper_layers: vec!["F.Cu".to_owned()],
            },
        );
        let current = summarize_board(&board);
        assert_ne!(baseline.fingerprint, current.fingerprint);
        let diff = compare_revisions(&baseline, &current);
        assert!(!diff.identical);
        assert_eq!(diff.changed_components.len(), 1);
        assert!(
            diff.changed_components[0]
                .changes
                .iter()
                .any(|change| change.field == "value")
        );
        assert_eq!(diff.added_nets.len(), 1);
        assert_eq!(diff.added_nets[0].name, "SIGNAL");
        assert!(
            diff.count_changes
                .iter()
                .any(|change| change.field == "nets")
        );
    }

    #[test]
    fn reports_moved_and_removed_components() {
        let mut board = fixture_board();
        let baseline = summarize_board(&board);
        board.footprints[0].position.x += 2.0;
        let removed = board.footprints.remove(1);
        let current = summarize_board(&board);
        let diff = compare_revisions(&baseline, &current);
        assert!(diff.changed_components.iter().any(|component| {
            component
                .changes
                .iter()
                .any(|change| change.field == "position mm")
        }));
        assert_eq!(diff.removed_components.len(), 1);
        assert_eq!(diff.removed_components[0].reference, removed.reference);
    }
}
