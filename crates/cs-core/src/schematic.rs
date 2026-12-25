//! Raw schematic component data imported from KiCad `.kicad_sch` files.
//!
//! This is intentionally a symbol/property inventory, not a schematic
//! connectivity model. Physical and electrical connectivity are separate
//! concerns; schematic net extraction is a future layer that can build on this
//! data.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SchematicData {
    /// Schematic files that were parsed for this project.
    pub files: Vec<PathBuf>,
    pub components: Vec<SchematicComponent>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchematicComponent {
    pub reference: String,
    pub value: String,
    pub footprint: Option<String>,
    pub library_id: Option<String>,
    pub properties: BTreeMap<String, String>,
    pub in_bom: bool,
    pub on_board: bool,
    pub dnp: bool,
    pub source_file: PathBuf,
}
