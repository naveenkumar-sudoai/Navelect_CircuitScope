//! Raw BOM data imported from CSV, TSV or spreadsheet files.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BomData {
    pub tables: Vec<BomTable>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BomTable {
    pub path: PathBuf,
    #[serde(default)]
    pub sheet: Option<String>,
    pub columns: Vec<String>,
    pub reference_field: Option<String>,
    pub rows: Vec<BomRow>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BomRow {
    /// One-based logical row index after the header.
    pub line: usize,
    pub references: Vec<String>,
    pub fields: BTreeMap<String, String>,
}
