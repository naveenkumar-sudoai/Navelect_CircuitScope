use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::bom::BomData;
use crate::netlist::SchematicNetlist;
use crate::schematic::SchematicData;

/// A KiCad project resolved to its primary engineering files and imported board.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadedProject {
    /// Directory containing the project, or the file's parent for a lone board.
    pub root: PathBuf,
    pub name: String,
    pub board_path: PathBuf,
    pub project_path: Option<PathBuf>,
    pub schematic_paths: Vec<PathBuf>,
    pub bom_files: Vec<PathBuf>,
    /// Parsed schematic symbol/property inventory, when schematic files exist.
    #[serde(default)]
    pub schematic: Option<SchematicData>,
    /// Parsed BOM tables, when BOM files exist.
    #[serde(default)]
    pub bom: Option<BomData>,
    /// Connectivity extracted by KiCad's own netlister, when KiCad's
    /// `kicad-cli` is available and a root schematic can be resolved.
    #[serde(default)]
    pub netlist: Option<SchematicNetlist>,
    /// Why netlist extraction did not produce connectivity, when applicable.
    #[serde(default)]
    pub netlist_error: Option<String>,
    pub board: Board,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectFileSummary {
    pub path: PathBuf,
    pub kind: String,
    pub bytes: u64,
}
