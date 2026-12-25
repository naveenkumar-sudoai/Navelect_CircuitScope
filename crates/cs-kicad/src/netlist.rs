//! KiCad netlist export and parsing.
//!
//! The most accurate way to get schematic connectivity is to let KiCad's own
//! schematic exporter interpret hierarchical sheets, buses, power symbols,
//! repeated units and pin swaps. CircuitScope keeps that extraction optional:
//! if `kicad-cli` is unavailable the board/schematic/BOM import still works,
//! and the missing connectivity is reported explicitly.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use circuitscope_core::{NetlistComponent, NetlistNet, NetlistNode, SchematicNetlist};

use crate::sexpr::parse;

/// Resolve the schematic that represents the whole board design.
///
/// Preference order:
/// 1. a schematic with the same stem as the board file,
/// 2. a schematic with the same stem as the project file,
/// 3. the only schematic file,
/// 4. the single schematic not referenced as a sub-sheet by another file.
pub fn resolve_root_schematic(
    schematics: &[PathBuf],
    board_path: &Path,
    project_path: Option<&Path>,
) -> Result<PathBuf, String> {
    if schematics.is_empty() {
        return Err("no schematic files were found for this project".to_owned());
    }
    if let Some(stem) = board_path.file_stem()
        && let Some(matching) = unique_by_stem(schematics, stem)
    {
        return Ok(matching);
    }
    if let Some(project_path) = project_path
        && let Some(stem) = project_path.file_stem()
        && let Some(matching) = unique_by_stem(schematics, stem)
    {
        return Ok(matching);
    }
    if schematics.len() == 1 {
        return Ok(schematics[0].clone());
    }

    let referenced = referenced_subsheets(schematics);
    let unreferenced: Vec<&PathBuf> = schematics
        .iter()
        .filter(|path| !referenced.contains(&normalized_path(path)))
        .collect();
    if unreferenced.len() == 1 {
        return Ok(unreferenced[0].clone());
    }

    Err(format!(
        "could not determine a unique root schematic among {} schematic files; open the specific `.kicad_pro` or board file",
        schematics.len()
    ))
}

fn unique_by_stem(schematics: &[PathBuf], stem: &std::ffi::OsStr) -> Option<PathBuf> {
    let mut matching = schematics
        .iter()
        .filter(|path| path.file_stem() == Some(stem));
    let first = matching.next()?.clone();
    if matching.next().is_some() {
        None
    } else {
        Some(first)
    }
}

fn referenced_subsheets(schematics: &[PathBuf]) -> BTreeSet<PathBuf> {
    let mut referenced = BTreeSet::new();
    for schematic in schematics {
        let Ok(source) = fs::read_to_string(schematic) else {
            continue;
        };
        let Ok(root) = parse(&source) else {
            continue;
        };
        if root.head() != Some("kicad_sch") {
            continue;
        }
        for sheet in root.children_with_tag("sheet") {
            for property in sheet.children_with_tag("property") {
                if property.arg_str(0) != Some("Sheetfile") {
                    continue;
                }
                let Some(file) = property.arg_str(1) else {
                    continue;
                };
                let resolved = schematic
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(file);
                referenced.insert(normalized_path(&resolved));
            }
        }
    }
    referenced
}

fn normalized_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Ask KiCad's schematic exporter for a connectivity graph and parse it.
pub fn export_netlist(root_schematic: &Path) -> Result<SchematicNetlist, String> {
    let executable = std::env::var_os("CIRCUITSCOPE_KICAD_CLI")
        .unwrap_or_else(|| std::ffi::OsString::from("kicad-cli"));
    let directory = tempfile::Builder::new()
        .prefix("circuitscope-netlist-")
        .tempdir()
        .map_err(|error| format!("could not create a temporary netlist directory: {error}"))?;
    let output_path = directory.path().join("netlist.net");
    let output = Command::new(&executable)
        .arg("sch")
        .arg("export")
        .arg("netlist")
        .arg("--format")
        .arg("kicadsexpr")
        .arg("-o")
        .arg(&output_path)
        .arg(root_schematic)
        .current_dir(root_schematic.parent().unwrap_or_else(|| Path::new(".")))
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("could not run `{}`: {error}", executable.to_string_lossy()))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let details = stderr.trim();
        return Err(if details.is_empty() {
            format!(
                "`{}` exited with status {} while exporting the netlist",
                executable.to_string_lossy(),
                output.status
            )
        } else {
            format!(
                "`{}` failed while exporting the netlist: {}",
                executable.to_string_lossy(),
                details.lines().collect::<Vec<_>>().join(" | ")
            )
        });
    }
    let source = fs::read_to_string(&output_path).map_err(|error| {
        format!(
            "KiCad reported success but no readable netlist was written ({}): {error}",
            output_path.display()
        )
    })?;
    if source.trim().is_empty() {
        return Err("KiCad reported success but wrote an empty netlist".to_owned());
    }
    let mut netlist = parse_netlist(&source, Some(root_schematic))?;
    for line in stderr.lines() {
        let line = line.trim();
        if !line.is_empty() && !netlist.warnings.iter().any(|existing| existing == line) {
            netlist.warnings.push(line.to_owned());
        }
    }
    Ok(netlist)
}

/// Parse the S-expression netlist format emitted by `kicad-cli sch export
/// netlist --format kicadsexpr`.
pub fn parse_netlist(
    source: &str,
    fallback_source: Option<&Path>,
) -> Result<SchematicNetlist, String> {
    let root = parse(source).map_err(|error| format!("invalid netlist: {error}"))?;
    if root.head() != Some("export") {
        return Err("not a KiCad netlist export".to_owned());
    }
    let design = root.child("design");
    let mut netlist = SchematicNetlist {
        source: design
            .and_then(|design| design.child("source"))
            .and_then(|source| source.arg_str(0))
            .map(PathBuf::from)
            .or_else(|| fallback_source.map(Path::to_path_buf)),
        format_version: root
            .child("version")
            .and_then(|version| version.arg_str(0))
            .map(str::to_owned),
        tool: design
            .and_then(|design| design.child("tool"))
            .and_then(|tool| tool.arg_str(0))
            .map(str::to_owned),
        ..SchematicNetlist::default()
    };

    if let Some(components) = root.child("components") {
        for component in components.children_with_tag("comp") {
            let Some(reference) = component
                .child("ref")
                .and_then(|ref_node| ref_node.arg_str(0))
            else {
                netlist
                    .warnings
                    .push("netlist component has no reference and was skipped".to_owned());
                continue;
            };
            let libsource = component.child("libsource");
            let mut fields = std::collections::BTreeMap::new();
            if let Some(fields_node) = component.child("fields") {
                for field in fields_node.children_with_tag("field") {
                    let Some(name) = field.child("name").and_then(|name| name.arg_str(0)) else {
                        continue;
                    };
                    let value = field.arg_str(1).unwrap_or_default().trim();
                    if !value.is_empty() {
                        fields.insert(name.to_owned(), value.to_owned());
                    }
                }
            }
            let mut properties = std::collections::BTreeMap::new();
            for property in component.children_with_tag("property") {
                let Some(name) = property.child("name").and_then(|name| name.arg_str(0)) else {
                    continue;
                };
                let value = property
                    .child("value")
                    .and_then(|value| value.arg_str(0))
                    .unwrap_or_default()
                    .trim();
                if !value.is_empty() {
                    properties.insert(name.to_owned(), value.to_owned());
                }
            }
            let mut pin_numbers = Vec::new();
            if let Some(units) = component.child("units") {
                for unit in units.children_with_tag("unit") {
                    if let Some(pins) = unit.child("pins") {
                        for pin in pins.children_with_tag("pin") {
                            let number = pin
                                .child("num")
                                .and_then(|number| number.arg_str(0))
                                .or_else(|| pin.arg_str(0));
                            if let Some(number) = number
                                && !pin_numbers.iter().any(|existing| existing == number)
                            {
                                pin_numbers.push(number.to_owned());
                            }
                        }
                    }
                }
            }
            netlist.components.push(NetlistComponent {
                reference: reference.to_owned(),
                value: component
                    .child("value")
                    .and_then(|value| value.arg_str(0))
                    .map(str::to_owned),
                footprint: component
                    .child("footprint")
                    .and_then(|value| value.arg_str(0))
                    .map(str::to_owned),
                datasheet: component
                    .child("datasheet")
                    .and_then(|value| value.arg_str(0))
                    .map(str::to_owned),
                library: libsource
                    .and_then(|source| source.child("lib"))
                    .and_then(|value| value.arg_str(0))
                    .map(str::to_owned),
                part: libsource
                    .and_then(|source| source.child("part"))
                    .and_then(|value| value.arg_str(0))
                    .map(str::to_owned),
                library_description: libsource
                    .and_then(|source| source.child("description"))
                    .and_then(|value| value.arg_str(0))
                    .map(str::to_owned),
                fields,
                properties,
                pin_numbers,
            });
        }
    }

    if let Some(nets) = root.child("nets") {
        for net in nets.children_with_tag("net") {
            let code = net
                .child("code")
                .and_then(|value| value.arg_str(0))
                .map(str::to_owned);
            let name = net
                .child("name")
                .and_then(|value| value.arg_str(0))
                .map(str::to_owned)
                .or_else(|| code.as_ref().map(|code| format!("Net-{code}")));
            let Some(name) = name else {
                netlist
                    .warnings
                    .push("netlist net has neither a name nor a code and was skipped".to_owned());
                continue;
            };
            let mut nodes = Vec::new();
            for node in net.children_with_tag("node") {
                let Some(reference) = node.child("ref").and_then(|value| value.arg_str(0)) else {
                    continue;
                };
                let Some(pin) = node.child("pin").and_then(|value| value.arg_str(0)) else {
                    continue;
                };
                nodes.push(NetlistNode {
                    reference: reference.to_owned(),
                    pin: pin.to_owned(),
                    pin_function: node
                        .child("pinfunction")
                        .and_then(|value| value.arg_str(0))
                        .map(str::to_owned),
                    pin_type: node
                        .child("pintype")
                        .and_then(|value| value.arg_str(0))
                        .map(str::to_owned),
                });
            }
            netlist.nets.push(NetlistNet {
                code,
                name,
                class: net
                    .child("class")
                    .and_then(|value| value.arg_str(0))
                    .map(str::to_owned),
                nodes,
            });
        }
    }

    Ok(netlist)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
        (export
          (version "E")
          (design (source "/tmp/demo.kicad_sch") (tool "Eeschema 10.0.9"))
          (components
            (comp
              (ref "Q1")
              (value "IPB042N10N3G")
              (footprint "Package:TO-263")
              (datasheet "https://example.invalid/q1")
              (fields (field (name "MPN") "IPB042N10N3G"))
              (libsource (lib "Device") (part "Q_NMOS")))
            (comp
              (ref "L1")
              (value "22uH")
              (units (unit (name "A") (pins (pin (num "1")) (pin (num "2")))))))
          (nets
            (net (code "1") (name "SW")
              (node (ref "Q1") (pin "2") (pinfunction "S_2") (pintype "passive"))
              (node (ref "L1") (pin "1") (pinfunction "1_1") (pintype "passive")))
            (net (code "2") (name "GND")
              (node (ref "Q1") (pin "3") (pinfunction "S_3"))))
        )"#;

    #[test]
    fn parses_components_nets_pins_and_provenance() {
        let netlist = parse_netlist(SAMPLE, None).unwrap();
        assert_eq!(netlist.tool.as_deref(), Some("Eeschema 10.0.9"));
        assert_eq!(
            netlist.source.as_deref(),
            Some(Path::new("/tmp/demo.kicad_sch"))
        );
        assert_eq!(netlist.components.len(), 2);
        assert_eq!(
            netlist.components[1].pin_numbers,
            vec!["1".to_owned(), "2".to_owned()]
        );
        assert_eq!(
            netlist
                .component("Q1")
                .unwrap()
                .fields
                .get("MPN")
                .map(String::as_str),
            Some("IPB042N10N3G")
        );
        assert_eq!(netlist.nets.len(), 2);
        assert_eq!(netlist.net("SW").unwrap().nodes.len(), 2);
        let connections = netlist.connections("Q1");
        assert_eq!(connections.len(), 2);
        assert_eq!(connections[0].net, "SW");
        assert_eq!(connections[0].pin, "2");
        assert_eq!(connections[0].pin_function.as_deref(), Some("S_2"));
    }

    #[test]
    fn rejects_non_netlist_documents() {
        assert!(parse_netlist("(kicad_pcb (version 1))", None).is_err());
    }

    #[test]
    fn prefers_the_board_stem_for_root_schematic() {
        let temp = tempfile::tempdir().unwrap();
        let board = temp.path().join("power.kicad_pcb");
        let root = temp.path().join("power.kicad_sch");
        let child = temp.path().join("child.kicad_sch");
        fs::write(&board, "").unwrap();
        fs::write(&root, "").unwrap();
        fs::write(&child, "").unwrap();
        let selected =
            resolve_root_schematic(&[child.clone(), root.clone()], &board, None).unwrap();
        assert_eq!(selected, root);
    }

    #[test]
    fn finds_the_only_schematic_not_referenced_as_a_sheet() {
        let temp = tempfile::tempdir().unwrap();
        let board = temp.path().join("unrelated.kicad_pcb");
        let root = temp.path().join("main.kicad_sch");
        let child = temp.path().join("control.kicad_sch");
        fs::write(&board, "").unwrap();
        fs::write(
            &root,
            r#"(kicad_sch (sheet (property "Sheetname" "Control") (property "Sheetfile" "control.kicad_sch")))"#,
        )
        .unwrap();
        fs::write(&child, r#"(kicad_sch)"#).unwrap();
        let selected =
            resolve_root_schematic(&[child.clone(), root.clone()], &board, None).unwrap();
        assert_eq!(selected, root);
    }
}
