use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::board::Board;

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
    pub board: Board,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectFileSummary {
    pub path: PathBuf,
    pub kind: String,
    pub bytes: u64,
}
