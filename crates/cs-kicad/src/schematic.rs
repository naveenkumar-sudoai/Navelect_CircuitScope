//! KiCad schematic symbol and property import.
//!
//! This deliberately extracts the component inventory (references, values,
//! footprints, datasheet/manufacturer/MPN properties) without pretending to
//! reconstruct an electrical netlist. Schematic connectivity and physical PCB
//! connectivity are separate models; netlist extraction belongs in a later
//! layer.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use circuitscope_core::{SchematicComponent, SchematicData};

use crate::sexpr::{SList, parse};

/// Import all discoverable schematic files into one component inventory.
///
/// Parse failures are returned as warnings rather than aborting the board
/// import. A project without schematic files returns `None`.
pub fn import_schematics(paths: &[PathBuf]) -> Option<SchematicData> {
    if paths.is_empty() {
        return None;
    }
    let mut data = SchematicData::default();
    for path in paths {
        data.files.push(path.clone());
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                data.warnings
                    .push(format!("cannot read `{}`: {error}", path.display()));
                continue;
            }
        };
        let root = match parse(&source) {
            Ok(root) => root,
            Err(error) => {
                data.warnings
                    .push(format!("cannot parse `{}`: {error}", path.display()));
                continue;
            }
        };
        if root.head() != Some("kicad_sch") {
            data.warnings
                .push(format!("`{}` is not a KiCad schematic", path.display()));
            continue;
        }
        for symbol in root.children_with_tag("symbol") {
            match parse_symbol(symbol, path) {
                Ok(Some(component)) => data.components.push(component),
                Ok(None) => {}
                Err(reason) => data
                    .warnings
                    .push(format!("`{}`: {reason}", path.display())),
            }
        }
    }
    Some(data)
}

fn parse_symbol(symbol: &SList, source_file: &Path) -> Result<Option<SchematicComponent>, String> {
    let mut properties = BTreeMap::new();
    for property in symbol.children_with_tag("property") {
        let Some(name) = property.arg_str(0) else {
            continue;
        };
        let value = property.arg_str(1).unwrap_or_default().trim().to_owned();
        properties.insert(name.to_owned(), value);
    }
    let reference = properties
        .get("Reference")
        .map(|value| value.trim())
        .unwrap_or_default()
        .to_owned();
    if reference.is_empty() {
        return Err("symbol has no reference".to_owned());
    }
    if reference.starts_with('#') {
        return Ok(None);
    }
    if reference.ends_with('?') {
        return Err(format!(
            "symbol `{reference}` is unannotated and cannot be matched reliably"
        ));
    }
    Ok(Some(SchematicComponent {
        reference: reference.clone(),
        value: properties.get("Value").cloned().unwrap_or_default(),
        footprint: non_empty(properties.get("Footprint")),
        library_id: symbol
            .child("lib_id")
            .and_then(|item| item.arg_str(0))
            .map(str::to_owned),
        properties,
        in_bom: flag(symbol, "in_bom", true),
        on_board: flag(symbol, "on_board", true),
        dnp: flag(symbol, "dnp", false),
        source_file: source_file.to_path_buf(),
    }))
}

fn flag(symbol: &SList, name: &str, default: bool) -> bool {
    symbol
        .child(name)
        .and_then(|item| item.arg_str(0))
        .map(|value| value == "yes")
        .unwrap_or(default)
}

fn non_empty(value: Option<&String>) -> Option<String> {
    value
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}
