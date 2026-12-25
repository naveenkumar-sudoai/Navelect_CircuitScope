//! Connectivity extracted from a KiCad schematic netlist.
//!
//! The netlist is produced by KiCad's own schematic exporter so that the
//! connectivity (hierarchical sheets, power symbols, pin swaps and repeated
//! units) is interpreted by the CAD engine rather than guessed from drawing
//! geometry. The importer stores both the raw component metadata and the
//! pin-to-net graph; later analysis layers use the graph without re-running
//! KiCad.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SchematicNetlist {
    /// Root schematic reported by the netlist export, when available.
    pub source: Option<PathBuf>,
    pub format_version: Option<String>,
    pub tool: Option<String>,
    pub components: Vec<NetlistComponent>,
    pub nets: Vec<NetlistNet>,
    pub warnings: Vec<String>,
}

impl SchematicNetlist {
    pub fn net(&self, name: &str) -> Option<&NetlistNet> {
        self.nets
            .iter()
            .find(|net| net.name.eq_ignore_ascii_case(name.trim()))
    }

    pub fn net_by_code(&self, code: &str) -> Option<&NetlistNet> {
        self.nets
            .iter()
            .find(|net| net.code.as_deref() == Some(code))
    }

    pub fn component(&self, reference: &str) -> Option<&NetlistComponent> {
        self.components
            .iter()
            .find(|component| component.reference.eq_ignore_ascii_case(reference.trim()))
    }

    /// All pin/net connections for one reference designator.
    pub fn connections(&self, reference: &str) -> Vec<NetlistConnection> {
        let reference = reference.trim();
        let mut connections = Vec::new();
        for net in &self.nets {
            for node in &net.nodes {
                if node.reference.eq_ignore_ascii_case(reference) {
                    connections.push(NetlistConnection {
                        reference: node.reference.clone(),
                        pin: node.pin.clone(),
                        pin_function: node.pin_function.clone(),
                        pin_type: node.pin_type.clone(),
                        net: net.name.clone(),
                    });
                }
            }
        }
        connections.sort_by(|a, b| {
            natural_pin_key(&a.pin)
                .cmp(&natural_pin_key(&b.pin))
                .then_with(|| a.net.cmp(&b.net))
        });
        connections
    }
}

fn natural_pin_key(pin: &str) -> (u32, String) {
    let prefix_len = pin
        .char_indices()
        .find(|(_, character)| character.is_ascii_digit())
        .map(|(index, _)| index)
        .unwrap_or(pin.len());
    let prefix = pin[..prefix_len].to_ascii_lowercase();
    let suffix = pin[prefix_len..].to_owned();
    let number = suffix
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect::<String>();
    let rest = suffix[number.len()..].to_owned();
    let number = number.parse::<u32>().unwrap_or(u32::MAX);
    (number, format!("{prefix}{rest}"))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetlistComponent {
    pub reference: String,
    pub value: Option<String>,
    pub footprint: Option<String>,
    pub datasheet: Option<String>,
    pub library: Option<String>,
    pub part: Option<String>,
    pub library_description: Option<String>,
    pub fields: BTreeMap<String, String>,
    pub properties: BTreeMap<String, String>,
    pub pin_numbers: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetlistNet {
    pub code: Option<String>,
    pub name: String,
    pub class: Option<String>,
    pub nodes: Vec<NetlistNode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetlistNode {
    pub reference: String,
    pub pin: String,
    pub pin_function: Option<String>,
    pub pin_type: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetlistConnection {
    pub reference: String,
    pub pin: String,
    pub pin_function: Option<String>,
    pub pin_type: Option<String>,
    pub net: String,
}
