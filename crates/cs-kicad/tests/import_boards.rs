use std::path::{Path, PathBuf};

use circuitscope_core::{LayerKind, PadKind, StackupKind, TrackKind};
use circuitscope_kicad::{import_board, import_project};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

#[test]
fn imports_kicad10_board_with_names_only_nets() {
    let board = import_board(fixture("board_kicad10.kicad_pcb")).unwrap();

    assert_eq!(board.copper_layers, ["F.Cu", "B.Cu"]);
    assert_eq!(board.thickness_mm, 1.6);
    assert_eq!(board.stackup.len(), 5);
    assert_eq!(board.stackup[1].kind, StackupKind::Copper);
    assert_eq!(board.stackup[2].kind, StackupKind::Dielectric);
    assert_eq!(board.stackup[2].material.as_deref(), Some("FR4"));
    assert_eq!(board.stackup[2].epsilon_r, Some(4.5));

    assert_eq!(board.footprints.len(), 2);
    let resistor = &board.footprints[0];
    assert_eq!(resistor.reference, "R1");
    assert_eq!(resistor.value, "10k");
    assert_eq!(
        resistor.properties.get("LCSC").map(String::as_str),
        Some("C25804")
    );
    assert_eq!(resistor.pads.len(), 2);
    assert_eq!(resistor.pads[0].position.x, 10.0);
    assert_eq!(resistor.pads[0].position.y, 11.0);
    assert_eq!(resistor.pads[1].position.x, 10.0);
    assert_eq!(resistor.pads[1].position.y, 9.0);
    assert_eq!(resistor.pads[0].net.as_deref(), Some("VCC"));
    assert_eq!(resistor.pads[0].kind, PadKind::Smd);
    assert_eq!(resistor.pads[0].layers, ["F.Cu", "F.Mask", "F.Paste"]);
    assert!(!resistor.models.is_empty());
    assert!(resistor.body_bounds.is_some());

    let capacitor = &board.footprints[1];
    assert_eq!(capacitor.reference, "C1");
    assert!(capacitor.is_back);
    assert_eq!(capacitor.pads[0].position.x, 18.5);
    assert_eq!(capacitor.pads[1].position.x, 21.5);
    assert_eq!(capacitor.pads[0].position.y, 15.0);
    assert_eq!(capacitor.pads[0].layers, ["B.Cu", "B.Mask", "B.Paste"]);

    assert_eq!(board.tracks.len(), 3);
    assert_eq!(board.tracks[0].kind, TrackKind::Segment);
    assert_eq!(board.tracks[0].length_mm, 6.0);
    assert_eq!(board.vias.len(), 1);
    assert_eq!(board.vias[0].net.as_deref(), Some("VCC"));
    assert_eq!(board.vias[0].start_layer, "F.Cu");
    assert_eq!(board.vias[0].end_layer, "B.Cu");
    assert_eq!(board.zones.len(), 1);
    assert_eq!(board.zones[0].filled.len(), 1);
    assert!(board.zones[0].fill_enabled);

    assert!(board.outline.closed);
    assert_eq!(board.outline.loops.len(), 1);
    assert_eq!(board.outline.open_chains.len(), 0);
    let bounds = board.outline.bounds.unwrap();
    assert_eq!(bounds.width(), 40.0);
    assert_eq!(bounds.height(), 30.0);

    let vcc = board.nets.get("VCC").unwrap();
    assert_eq!(vcc.pads, 2);
    assert_eq!(vcc.track_segments, 3);
    assert_eq!(vcc.vias, 1);
    assert_eq!(vcc.components, ["C1", "R1"]);
    let gnd = board.nets.get("GND").unwrap();
    assert_eq!(gnd.pads, 2);
    assert_eq!(gnd.zones, 1);

    assert_eq!(board.stats.copper_layers, 2);
    assert_eq!(board.stats.footprints, 2);
    assert_eq!(board.stats.pads, 4);
    assert_eq!(board.stats.footprints_with_3d_models, 1);
    assert!(
        board
            .findings
            .iter()
            .all(|finding| finding.code != "outline.missing")
    );
    assert_eq!(
        board.layers[0].kind,
        LayerKind::Signal,
        "F.Cu must remain a signal layer"
    );
}

#[test]
fn resolves_legacy_numeric_net_codes() {
    let board = import_board(fixture("board_kicad7.kicad_pcb")).unwrap();
    assert_eq!(board.copper_layers, ["F.Cu", "B.Cu"]);
    assert_eq!(board.footprints.len(), 1);
    let resistor = &board.footprints[0];
    assert_eq!(resistor.reference, "R1");
    assert_eq!(resistor.pads[0].position.x, 6.0);
    assert_eq!(resistor.pads[1].position.x, 4.0);
    assert_eq!(resistor.pads[0].net.as_deref(), Some("VCC"));
    assert_eq!(resistor.pads[1].net.as_deref(), Some("GND"));

    assert_eq!(board.tracks.len(), 2);
    assert_eq!(board.tracks[0].net.as_deref(), Some("VCC"));
    assert_eq!(board.vias.len(), 1);
    assert_eq!(board.vias[0].net.as_deref(), Some("GND"));
    assert!(board.nets.contains_key("VCC"));
    assert!(board.nets.contains_key("GND"));
    assert!(board.outline.closed);
    assert_eq!(board.outline.bounds.unwrap().height(), 10.0);
}

#[test]
fn resolves_project_directory_and_supporting_files() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::copy(
        fixture("board_kicad10.kicad_pcb"),
        directory.path().join("demo.kicad_pcb"),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("demo.kicad_pro"),
        r#"{"board":{"design_settings":{}},"meta":{"filename":"demo.kicad_pro"}}"#,
    )
    .unwrap();
    std::fs::write(directory.path().join("demo.kicad_sch"), "(kicad_sch)").unwrap();
    std::fs::write(
        directory.path().join("bom.csv"),
        "Reference,Value\nR1,10k\n",
    )
    .unwrap();

    let project = import_project(directory.path()).unwrap();
    assert_eq!(project.name, "demo");
    assert_eq!(project.board.footprints.len(), 2);
    assert_eq!(project.schematic_paths.len(), 1);
    assert_eq!(project.bom_files.len(), 1);
    assert!(project.project_path.is_some());
}

#[test]
fn malformed_project_json_does_not_block_board_import() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::copy(
        fixture("board_kicad10.kicad_pcb"),
        directory.path().join("demo.kicad_pcb"),
    )
    .unwrap();
    std::fs::write(directory.path().join("demo.kicad_pro"), "{not valid json").unwrap();

    let project = import_project(directory.path()).unwrap();
    assert_eq!(project.board.footprints.len(), 2);
    assert!(
        project
            .board
            .findings
            .iter()
            .any(|finding| finding.code == "project.malformed")
    );
}

#[test]
fn rejects_files_that_are_not_boards() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("not-a-board.kicad_pcb");
    std::fs::write(&path, "(not_a_board)").unwrap();
    let error = import_board(&path).unwrap_err();
    assert!(error.to_string().contains("not a KiCad board"));
}

/// Optional smoke test against a real board supplied by a developer or CI job.
/// The repository test suite remains deterministic without external files.
#[test]
fn imports_optional_real_board() {
    let Ok(path) = std::env::var("CIRCUITSCOPE_REFERENCE_PCB") else {
        return;
    };
    let board = import_board(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    if board.stats.footprints == 0 {
        eprintln!("Imported {path}: valid but empty placeholder board");
        return;
    }
    assert!(board.stats.tracks > 0, "reference board has no tracks");
    assert!(
        board.outline.bounds.is_some(),
        "reference board has no outline bounds"
    );
    eprintln!(
        "Imported {path}: {} footprints, {} pads, {} tracks, {} vias, {} nets, {} layers",
        board.stats.footprints,
        board.stats.pads,
        board.stats.tracks,
        board.stats.vias,
        board.stats.nets,
        board.stats.copper_layers
    );

    // Geometry regression check: footprint orientation and translation are
    // easy to get subtly wrong. A correctly imported SMD pad should usually
    // have a same-net track endpoint or via at its centre.
    let mut connected = 0usize;
    let mut checked = 0usize;
    let mut failures = Vec::new();
    for footprint in &board.footprints {
        for pad in &footprint.pads {
            let Some(net) = pad.net.as_deref() else {
                continue;
            };
            let mut nearest = f64::INFINITY;
            for track in board
                .tracks
                .iter()
                .filter(|track| track.net.as_deref() == Some(net))
            {
                if !pad.layers.iter().any(|layer| layer == &track.layer) {
                    continue;
                }
                for point in [track.start, track.end] {
                    nearest = nearest.min(point.distance(pad.position));
                }
            }
            for via in board
                .vias
                .iter()
                .filter(|via| via.net.as_deref() == Some(net))
            {
                nearest = nearest.min(pad.position.distance(via.position));
            }
            if nearest.is_finite() {
                checked += 1;
                if nearest <= 0.6 {
                    connected += 1;
                } else if failures.len() < 5 {
                    failures.push(format!(
                        "{}:{} -> {:.3} mm",
                        footprint.reference, pad.number, nearest
                    ));
                }
            }
        }
    }
    if checked > 0 {
        let fraction = connected as f64 / checked as f64;
        eprintln!(
            "Pad/track connectivity sample: {connected}/{checked} within 0.6 mm ({:.1}%)",
            fraction * 100.0
        );
        assert!(
            fraction >= 0.55,
            "footprint transform regression: only {connected}/{checked} pad centres are near a same-net endpoint or via. Examples: {}",
            failures.join(", ")
        );
    }
}
