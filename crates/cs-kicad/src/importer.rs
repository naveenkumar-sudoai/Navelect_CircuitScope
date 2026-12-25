use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use circuitscope_core::geometry::{Point, Rect, arc_through_points};
use circuitscope_core::validation::audit_board;
use circuitscope_core::{
    Board, BoardOutline, BoardSource, Drill, FilledPolygon, Finding, Footprint, Graphic, ItemRef,
    Layer, LayerKind, LoadedProject, Model3D, Pad, PadKind, PadShape, StackupKind, StackupLayer,
    Track, TrackKind, Via, ViaKind, Zone,
};
use thiserror::Error;

use crate::bom::import_boms;
use crate::netlist::{export_netlist, resolve_root_schematic};
use crate::outline::derive_outline;
use crate::schematic::import_schematics;
use crate::sexpr::{SExpr, SList, parse};

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot parse {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: crate::sexpr::ParseError,
    },
    #[error("unsupported file: {0}")]
    UnsupportedFile(String),
    #[error("invalid project: {0}")]
    InvalidProject(String),
    #[error("not a KiCad board file: {0}")]
    NotBoard(PathBuf),
}

/// Import a `.kicad_pcb` file on its own.
pub fn import_board(path: impl AsRef<Path>) -> Result<Board, ImportError> {
    let path = path.as_ref();
    let source = fs::read_to_string(path).map_err(|source| ImportError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let root = parse(&source).map_err(|source| ImportError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    if root.head() != Some("kicad_pcb") {
        return Err(ImportError::NotBoard(path.to_path_buf()));
    }
    import_parsed_board(&root, path)
}

/// Resolve a project directory or any primary KiCad file and import its board.
pub fn import_project(path: impl AsRef<Path>) -> Result<LoadedProject, ImportError> {
    let input = path.as_ref();
    let metadata = fs::metadata(input).map_err(|source| ImportError::Io {
        path: input.to_path_buf(),
        source,
    })?;

    let (root, board_path, project_path) = if metadata.is_dir() {
        resolve_directory(input)?
    } else {
        resolve_file(input)?
    };

    let board = import_board(&board_path)?;
    let name = project_path
        .as_ref()
        .and_then(|path| path.file_stem())
        .or_else(|| board_path.file_stem())
        .and_then(|name| name.to_str())
        .unwrap_or("Untitled project")
        .to_owned();

    let schematic_paths = files_with_extension(&root, "kicad_sch");
    let bom_files = find_bom_files(&root);
    let schematic = import_schematics(&schematic_paths);
    let bom = import_boms(&bom_files);
    let (netlist, netlist_error) = if schematic_paths.is_empty() {
        (None, None)
    } else {
        match resolve_root_schematic(&schematic_paths, &board_path, project_path.as_deref()) {
            Ok(root_schematic) => match export_netlist(&root_schematic) {
                Ok(netlist) => (Some(netlist), None),
                Err(error) => (None, Some(error)),
            },
            Err(error) => (None, Some(error)),
        }
    };

    let mut project = LoadedProject {
        root,
        name,
        board_path,
        project_path,
        schematic_paths,
        bom_files,
        schematic,
        bom,
        netlist,
        netlist_error,
        board,
    };

    if project.project_path.is_none() {
        project.board.findings.push(Finding::info(
            "project.missing_project_file",
            "Board-only import",
            "No `.kicad_pro` file was found. Board geometry was imported; project rules, net classes and saved configuration were not available.",
            ItemRef::Board,
        ));
    } else if let Some(project_path) = &project.project_path {
        match fs::read_to_string(project_path) {
            Ok(json) if serde_json::from_str::<serde_json::Value>(&json).is_err() => {
                project.board.findings.push(Finding::warning(
                    "project.malformed",
                    "Project settings could not be read",
                    format!(
                        "`{}` is not valid JSON. The board itself was imported, but project settings are unavailable.",
                        project_path.display()
                    ),
                    ItemRef::Board,
                ));
            }
            Err(error) => {
                project.board.findings.push(Finding::warning(
                    "project.unreadable",
                    "Project file could not be read",
                    format!(
                        "`{}` could not be read: {error}. The board itself was imported.",
                        project_path.display()
                    ),
                    ItemRef::Board,
                ));
            }
            _ => {}
        }
    }
    if project.schematic_paths.is_empty() {
        project.board.findings.push(Finding::info(
            "project.missing_schematic",
            "No schematic files found",
            "Schematic relationships, circuit topology and BOM cross-checks are unavailable for this import.",
            ItemRef::Board,
        ));
    }
    if let Some(schematic) = &project.schematic {
        for warning in &schematic.warnings {
            project.board.findings.push(Finding::warning(
                "schematic.import",
                "Schematic inventory was partially imported",
                warning.clone(),
                ItemRef::Board,
            ));
        }
    }
    if let Some(bom) = &project.bom {
        for warning in &bom.warnings {
            project.board.findings.push(Finding::warning(
                "bom.import",
                "BOM inventory was partially imported",
                warning.clone(),
                ItemRef::Board,
            ));
        }
    }
    if let Some(error) = &project.netlist_error {
        project.board.findings.push(Finding::warning(
            "netlist.export",
            "Schematic connectivity was not extracted",
            error.clone(),
            ItemRef::Board,
        ));
    }
    if let Some(netlist) = &project.netlist {
        for warning in &netlist.warnings {
            project.board.findings.push(Finding::warning(
                "netlist.import",
                "KiCad netlist export reported a schematic issue",
                warning.clone(),
                ItemRef::Board,
            ));
        }
    }
    sort_findings(&mut project.board);
    Ok(project)
}

fn sort_findings(board: &mut Board) {
    board.findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.code.cmp(&b.code))
    });
}

fn resolve_directory(root: &Path) -> Result<(PathBuf, PathBuf, Option<PathBuf>), ImportError> {
    let projects = files_with_extension(root, "kicad_pro");
    let boards = files_with_extension(root, "kicad_pcb");
    if boards.is_empty() {
        return Err(ImportError::InvalidProject(format!(
            "`{}` contains no `.kicad_pcb` board file",
            root.display()
        )));
    }

    let matching: Vec<(PathBuf, Option<PathBuf>)> = boards
        .iter()
        .map(|board| {
            let stem = board.file_stem();
            let project = projects
                .iter()
                .find(|project| project.file_stem() == stem)
                .cloned();
            (board.clone(), project)
        })
        .collect();

    let (board, project) = if matching.len() == 1 {
        matching[0].clone()
    } else if let Some(found) = matching.iter().find(|(_, project)| project.is_some()) {
        let matches = matching
            .iter()
            .filter(|(_, project)| project.is_some())
            .count();
        if matches > 1 {
            return Err(ImportError::InvalidProject(format!(
                "`{}` contains several projects. Open the specific `.kicad_pro` or `.kicad_pcb` file instead.",
                root.display()
            )));
        }
        found.clone()
    } else {
        return Err(ImportError::InvalidProject(format!(
            "`{}` contains several boards and no unambiguous project file. Open the board directly.",
            root.display()
        )));
    };
    Ok((root.to_path_buf(), board, project))
}

fn resolve_file(path: &Path) -> Result<(PathBuf, PathBuf, Option<PathBuf>), ImportError> {
    let root = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);

    match extension.as_deref() {
        Some("kicad_pcb") => {
            let stem = path.file_stem();
            let project = files_with_extension(&root, "kicad_pro")
                .into_iter()
                .find(|project| project.file_stem() == stem)
                .or_else(|| {
                    let projects = files_with_extension(&root, "kicad_pro");
                    if projects.len() == 1 {
                        projects.into_iter().next()
                    } else {
                        None
                    }
                });
            Ok((root, path.to_path_buf(), project))
        }
        Some("kicad_pro") => {
            let stem = path.file_stem();
            let boards = files_with_extension(&root, "kicad_pcb");
            let board = boards
                .iter()
                .find(|board| board.file_stem() == stem)
                .cloned()
                .or_else(|| {
                    if boards.len() == 1 {
                        boards.first().cloned()
                    } else {
                        None
                    }
                })
                .ok_or_else(|| {
                    ImportError::InvalidProject(format!(
                        "no unambiguous `.kicad_pcb` board was found for `{}`",
                        path.display()
                    ))
                })?;
            Ok((root, board, Some(path.to_path_buf())))
        }
        Some(other) => Err(ImportError::UnsupportedFile(format!(
            "`.{other}` is not a supported project entry point. Choose a `.kicad_pro`, `.kicad_pcb` or project folder."
        ))),
        None => Err(ImportError::UnsupportedFile(format!(
            "`{}` has no file extension",
            path.display()
        ))),
    }
}

fn files_with_extension(root: &Path, extension: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case(extension))
        })
        .collect();
    files.sort();
    files
}

fn find_bom_files(root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let spreadsheet = matches!(extension.as_str(), "xlsx" | "xlsm" | "xls" | "ods");
            extension == "csv"
                || extension == "tsv"
                || ((name.contains("bom") || name.contains("component") || name.contains("parts"))
                    && (extension == "txt" || spreadsheet))
                || name == "components.txt"
        })
        .collect();
    files.sort();
    files
}

const GRAPHIC_TAGS: &[&str] = &[
    "gr_line",
    "gr_arc",
    "gr_rect",
    "gr_circle",
    "gr_poly",
    "gr_curve",
    "fp_line",
    "fp_arc",
    "fp_rect",
    "fp_circle",
    "fp_poly",
    "fp_curve",
];

struct ImportState {
    board: Board,
    net_names: HashMap<i64, String>,
    unresolved_net_codes: BTreeSet<i64>,
    layer_names: Vec<String>,
    copper_layers: Vec<String>,
    skipped_tracks: usize,
    invalid_pads: usize,
    unfilled_zones: usize,
    footprint_zones: usize,
    board_copper_graphics: usize,
}

fn import_parsed_board(root: &SList, path: &Path) -> Result<Board, ImportError> {
    let mut state = ImportState::new(path);
    state.read_header(root);
    state.read_layers(root);
    state.read_setup(root);
    state.read_net_table(root);
    state.read_board_graphics(root);
    state.read_tracks(root);
    state.read_vias(root);
    state.read_zones(root);
    state.read_footprints(root);

    let mut edge_graphics: Vec<&Graphic> = state
        .board
        .graphics
        .iter()
        .filter(|graphic| graphic.layer == "Edge.Cuts")
        .collect();
    for footprint in &state.board.footprints {
        edge_graphics.extend(
            footprint
                .graphics
                .iter()
                .filter(|graphic| graphic.layer == "Edge.Cuts"),
        );
    }
    state.board.outline = derive_outline(edge_graphics);
    if state.board.outline.bounds.is_some()
        && state.board.outline.loops.is_empty()
        && state.board.outline.open_chains.is_empty()
    {
        state.board.outline.source = Some(circuitscope_core::OutlineSource::EdgeCuts);
    }

    state.finish()
}

impl ImportState {
    fn new(path: &Path) -> Self {
        Self {
            board: Board {
                source: BoardSource {
                    path: path.to_path_buf(),
                    format_version: None,
                    generator: None,
                    generator_version: None,
                },
                thickness_mm: 0.0,
                layers: Vec::new(),
                copper_layers: Vec::new(),
                stackup: Vec::new(),
                footprints: Vec::new(),
                tracks: Vec::new(),
                vias: Vec::new(),
                zones: Vec::new(),
                graphics: Vec::new(),
                outline: BoardOutline::default(),
                nets: Default::default(),
                findings: Vec::new(),
                stats: Default::default(),
            },
            net_names: HashMap::new(),
            unresolved_net_codes: BTreeSet::new(),
            layer_names: Vec::new(),
            copper_layers: Vec::new(),
            skipped_tracks: 0,
            invalid_pads: 0,
            unfilled_zones: 0,
            footprint_zones: 0,
            board_copper_graphics: 0,
        }
    }

    fn read_header(&mut self, root: &SList) {
        self.board.source.format_version = root
            .child("version")
            .and_then(|node| node.arg_str(0))
            .map(str::to_owned);
        self.board.source.generator = root
            .child("generator")
            .and_then(|node| node.arg_str(0))
            .map(str::to_owned);
        self.board.source.generator_version = root
            .child("generator_version")
            .and_then(|node| node.arg_str(0))
            .map(str::to_owned);
        self.board.thickness_mm = root
            .child("general")
            .and_then(|general| general.child("thickness"))
            .and_then(|thickness| thickness.arg_f64(0))
            .unwrap_or(0.0)
            .max(0.0);
    }

    fn read_layers(&mut self, root: &SList) {
        let Some(layers) = root.child("layers") else {
            return;
        };
        for item in layers.args().iter().filter_map(SExpr::as_list) {
            let Some(name) = item.arg_str(0).map(str::to_owned) else {
                continue;
            };
            let ordinal = item.head().and_then(|value| value.parse::<i32>().ok());
            let kind = item
                .arg_str(1)
                .map(LayerKind::from_kicad)
                .unwrap_or(LayerKind::Other);
            let user_name = item.arg_str(2).map(str::to_owned);
            if let Some(ordinal) = ordinal {
                self.board.layers.push(Layer {
                    ordinal,
                    name: name.clone(),
                    kind,
                    user_name,
                });
                if name.ends_with(".Cu") && !self.copper_layers.contains(&name) {
                    self.copper_layers.push(name);
                }
            }
        }
        self.layer_names = self
            .board
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect();
    }

    fn read_setup(&mut self, root: &SList) {
        let Some(setup) = root.child("setup") else {
            self.board.copper_layers = self.copper_layers.clone();
            return;
        };

        if let Some(stackup) = setup.child("stackup") {
            for layer in stackup.children_with_tag("layer") {
                let Some(name) = layer.arg_str(0).map(str::to_owned) else {
                    continue;
                };
                let type_name = layer
                    .child("type")
                    .and_then(|node| node.arg_str(0))
                    .map(str::to_owned);
                let kind = stackup_kind(&name, type_name.as_deref());
                let thickness = layer
                    .child("thickness")
                    .and_then(|node| node.arg_f64(0))
                    .filter(|value| *value >= 0.0);
                let material = layer
                    .child("material")
                    .and_then(|node| node.arg_str(0))
                    .map(str::to_owned);
                let epsilon_r = layer.child("epsilon_r").and_then(|node| node.arg_f64(0));
                let loss_tangent = layer.child("loss_tangent").and_then(|node| node.arg_f64(0));
                let color = layer
                    .child("color")
                    .and_then(|node| node.arg_str(0))
                    .map(str::to_owned);
                self.board.stackup.push(StackupLayer {
                    name,
                    kind,
                    type_name,
                    thickness_mm: thickness,
                    material,
                    epsilon_r,
                    loss_tangent,
                    color,
                });
            }
        }

        // The physical stack order is authoritative when a stackup exists.
        let mut ordered = Vec::new();
        for layer in &self.board.stackup {
            if self.copper_layers.iter().any(|name| name == &layer.name)
                && !ordered.contains(&layer.name)
            {
                ordered.push(layer.name.clone());
            }
        }
        for layer in &self.copper_layers {
            if !ordered.contains(layer) {
                ordered.push(layer.clone());
            }
        }
        self.board.copper_layers = ordered;

        if self.board.thickness_mm <= 0.0 {
            let derived: f64 = self
                .board
                .stackup
                .iter()
                .filter(|layer| matches!(layer.kind, StackupKind::Copper | StackupKind::Dielectric))
                .filter_map(|layer| layer.thickness_mm)
                .sum();
            if derived > 0.0 {
                self.board.thickness_mm = derived;
            }
        }
    }

    fn read_net_table(&mut self, root: &SList) {
        for declaration in root.children_with_tag("net") {
            let Some(code) = declaration.arg_i64(0) else {
                continue;
            };
            let Some(name) = declaration.arg_str(1) else {
                continue;
            };
            if !name.is_empty() {
                self.net_names.insert(code, name.to_owned());
            }
        }
    }

    fn resolve_net(&mut self, node: &SList) -> Option<String> {
        let net = node.child("net")?;
        let mut code = None;
        let mut name = None;
        for atom in net.args().iter().filter_map(SExpr::as_atom) {
            if !atom.quoted
                && let Ok(parsed) = atom.text.parse::<i64>()
            {
                code = Some(parsed);
                continue;
            }
            if !atom.text.is_empty() {
                name = Some(atom.text.clone());
            }
        }
        if name.is_some() {
            return name;
        }
        let code = code?;
        if code == 0 {
            return None;
        }
        match self.net_names.get(&code) {
            Some(name) => Some(name.clone()),
            None => {
                self.unresolved_net_codes.insert(code);
                None
            }
        }
    }

    fn read_board_graphics(&mut self, root: &SList) {
        for child in root.children() {
            let Some(tag) = child.head() else {
                continue;
            };
            if !GRAPHIC_TAGS.contains(&tag) || !tag.starts_with("gr_") {
                continue;
            }
            let Some(graphic) = parse_graphic(child, None, 0.15) else {
                continue;
            };
            if graphic.layer == "Edge.Cuts" {
                // Edge graphics are kept even when they are filled.
            } else if self
                .board
                .copper_layers
                .iter()
                .any(|layer| layer == &graphic.layer)
            {
                self.board_copper_graphics += 1;
            }
            self.board.graphics.push(graphic);
        }
    }

    fn read_tracks(&mut self, root: &SList) {
        for node in root.children() {
            match node.head() {
                Some("segment") => {
                    if let Some(track) = self.parse_segment(node) {
                        self.board.tracks.push(track);
                    } else {
                        self.skipped_tracks += 1;
                    }
                }
                Some("arc") => {
                    if let Some(track) = self.parse_track_arc(node) {
                        self.board.tracks.push(track);
                    } else {
                        self.skipped_tracks += 1;
                    }
                }
                _ => {}
            }
        }
    }

    fn parse_segment(&mut self, node: &SList) -> Option<Track> {
        let start = xy(node.child("start")?)?;
        let end = xy(node.child("end")?)?;
        let width = node.child("width")?.arg_f64(0)?;
        let layer = node.child("layer")?.arg_str(0)?.to_owned();
        if !width.is_finite() || width <= 0.0 {
            return None;
        }
        let length = start.distance(end);
        if length <= 1.0e-9 {
            return None;
        }
        let net = self.resolve_net(node);
        Some(Track {
            kind: TrackKind::Segment,
            start,
            end,
            mid: None,
            layer,
            width_mm: width,
            net,
            points: vec![start, end],
            length_mm: length,
        })
    }

    fn parse_track_arc(&mut self, node: &SList) -> Option<Track> {
        let start = xy(node.child("start")?)?;
        let mid = xy(node.child("mid")?)?;
        let end = xy(node.child("end")?)?;
        let width = node.child("width")?.arg_f64(0)?;
        let layer = node.child("layer")?.arg_str(0)?.to_owned();
        if !width.is_finite() || width <= 0.0 {
            return None;
        }
        let arc = arc_through_points(start, mid, end)?;
        let points = arc.sample(2.0);
        let length = arc.radius * arc.sweep.abs();
        if !length.is_finite() || length <= 1.0e-9 {
            return None;
        }
        let net = self.resolve_net(node);
        Some(Track {
            kind: TrackKind::Arc,
            start,
            end,
            mid: Some(mid),
            layer,
            width_mm: width,
            net,
            points,
            length_mm: length,
        })
    }

    fn read_vias(&mut self, root: &SList) {
        for node in root.children_with_tag("via") {
            let Some(position) = node.child("at").and_then(xy) else {
                continue;
            };
            let Some(diameter_mm) = node.child("size").and_then(|node| node.arg_f64(0)) else {
                continue;
            };
            let Some(drill_mm) = node.child("drill").and_then(|node| node.arg_f64(0)) else {
                continue;
            };
            let kind = if node.has_atom("blind") {
                ViaKind::Blind
            } else if node.has_atom("micro") {
                ViaKind::Micro
            } else {
                ViaKind::Through
            };
            let mut layer_names: Vec<String> =
                node.child("layers").map(layer_atoms).unwrap_or_default();
            for name in &mut layer_names {
                if name == "*.Cu" {
                    *name = self
                        .board
                        .copper_layers
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "F.Cu".to_owned());
                }
            }
            let start_layer = layer_names
                .first()
                .cloned()
                .or_else(|| self.board.copper_layers.first().cloned())
                .unwrap_or_else(|| "F.Cu".to_owned());
            let end_layer = layer_names
                .last()
                .cloned()
                .or_else(|| self.board.copper_layers.last().cloned())
                .unwrap_or_else(|| "B.Cu".to_owned());
            let net = self.resolve_net(node);
            self.board.vias.push(Via {
                position,
                diameter_mm,
                drill_mm,
                start_layer,
                end_layer,
                kind,
                net,
            });
        }
    }

    fn read_zones(&mut self, root: &SList) {
        for node in root.children_with_tag("zone") {
            let mut layers: Vec<String> = Vec::new();
            if let Some(layer) = node.child("layer").and_then(|node| node.arg_str(0)) {
                layers.push(layer.to_owned());
            }
            if let Some(layer_list) = node.child("layers") {
                for entry in layer_atoms(layer_list) {
                    for expanded in self.expand_layers(&[entry]) {
                        if !layers.contains(&expanded) {
                            layers.push(expanded);
                        }
                    }
                }
            }
            let layers: Vec<String> = layers
                .into_iter()
                .flat_map(|layer| {
                    if layer.contains('*') || layer.contains('&') {
                        self.expand_layers(&[layer])
                    } else {
                        vec![layer]
                    }
                })
                .collect();

            let mut filled = Vec::new();
            for fill in node.children_with_tag("filled_polygon") {
                let Some(points) = points_of(fill) else {
                    continue;
                };
                if points.len() < 3 {
                    continue;
                }
                let layer = fill
                    .child("layer")
                    .and_then(|node| node.arg_str(0))
                    .map(str::to_owned)
                    .or_else(|| layers.first().cloned());
                let Some(layer) = layer else {
                    continue;
                };
                filled.push(FilledPolygon {
                    layer,
                    points,
                    island: fill.child("island").is_some(),
                });
            }

            let fill_flag = node
                .child("fill")
                .and_then(|fill| fill.arg_str(0))
                .is_some_and(|value| matches!(value, "yes" | "solid" | "true"));
            let has_fill_data = !filled.is_empty();
            let fill_enabled = fill_flag || (node.child("fill").is_none() && has_fill_data);
            if fill_enabled && !has_fill_data {
                self.unfilled_zones += 1;
            }

            let mut outline = Vec::new();
            for polygon in node.children_with_tag("polygon") {
                if let Some(points) = points_of(polygon)
                    && points.len() >= 3
                {
                    outline.push(points);
                }
            }
            if layers.is_empty() {
                continue;
            }

            let net = self.resolve_net(node);
            let name = node
                .child("name")
                .and_then(|name| name.arg_str(0))
                .map(str::to_owned);
            let priority = node
                .child("priority")
                .and_then(|priority| priority.arg_i64(0))
                .unwrap_or(0) as i32;
            self.board.zones.push(Zone {
                net,
                name,
                layers,
                priority,
                fill_enabled,
                outline,
                filled,
            });
        }
    }

    fn read_footprints(&mut self, root: &SList) {
        for node in root.children() {
            if !matches!(node.head(), Some("footprint" | "module")) {
                continue;
            }
            if let Some(footprint) = self.parse_footprint(node) {
                self.board.footprints.push(footprint);
            }
        }
    }

    fn parse_footprint(&mut self, node: &SList) -> Option<Footprint> {
        let library_id = node.arg_str(0)?.to_owned();
        let at = node.child("at");
        let position = at
            .and_then(|at| Some(Point::new(at.arg_f64(0)?, at.arg_f64(1)?)))
            .unwrap_or(Point::ZERO);
        let rotation_deg = at.and_then(|at| at.arg_f64(2)).unwrap_or(0.0);
        let placement = Placement {
            position,
            rotation_deg,
        };
        let layer = node
            .child("layer")
            .and_then(|layer| layer.arg_str(0))
            .unwrap_or("F.Cu")
            .to_owned();
        let is_back = layer == "B.Cu";

        let mut properties = std::collections::BTreeMap::new();
        for property in node.children_with_tag("property") {
            if let (Some(key), Some(value)) = (property.arg_str(0), property.arg_str(1)) {
                properties.insert(key.to_owned(), value.to_owned());
            }
        }

        let mut reference = properties.get("Reference").cloned().unwrap_or_default();
        let mut value = properties.get("Value").cloned().unwrap_or_default();
        for text in node.children_with_tag("fp_text") {
            let kind = text.arg_str(0);
            let text_value = text.arg_str(1);
            match (kind, text_value) {
                (Some("reference"), Some(text)) if reference.is_empty() => {
                    reference = text.to_owned();
                }
                (Some("value"), Some(text)) if value.is_empty() => {
                    value = text.to_owned();
                }
                _ => {}
            }
        }

        let description = node
            .child("descr")
            .and_then(|descr| descr.arg_str(0))
            .unwrap_or_default()
            .to_owned();
        let tags = node
            .child("tags")
            .and_then(|tags| tags.arg_str(0))
            .map(|tags| tags.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default();
        let sheet_path = node
            .child("path")
            .and_then(|path| path.arg_str(0))
            .map(str::to_owned);
        let sheet_name = node
            .child("sheetname")
            .and_then(|name| name.arg_str(0))
            .map(str::to_owned);
        let sheet_file = node
            .child("sheetfile")
            .and_then(|name| name.arg_str(0))
            .map(str::to_owned);
        let attributes = node
            .child("attr")
            .map(|attr| {
                attr.args()
                    .iter()
                    .filter_map(SExpr::as_atom)
                    .map(|atom| atom.text.clone())
                    .collect()
            })
            .unwrap_or_default();

        let mut pads = Vec::new();
        for pad in node.children_with_tag("pad") {
            match self.parse_pad(pad, placement, rotation_deg) {
                Some(pad) => pads.push(pad),
                None => self.invalid_pads += 1,
            }
        }

        let mut graphics = Vec::new();
        let mut body_bounds: Option<Rect> = None;
        for child in node.children() {
            let Some(tag) = child.head() else {
                continue;
            };
            if !GRAPHIC_TAGS.contains(&tag) || !tag.starts_with("fp_") {
                continue;
            }
            if let Some(graphic) = parse_graphic(child, Some(placement), 0.12) {
                if (graphic.layer == "F.Fab" || graphic.layer == "B.Fab")
                    && let Some(bounds) = points_bounds(&graphic.points)
                {
                    body_bounds = Some(match body_bounds {
                        Some(existing) => existing.union(&bounds),
                        None => bounds,
                    });
                }
                graphics.push(graphic);
            }
        }
        self.footprint_zones += node.children_with_tag("zone").count();

        let models = parse_models(node);
        let mut bounds: Option<Rect> = None;
        for pad in &pads {
            bounds = Some(match bounds {
                Some(existing) => existing.union(&pad.bounds),
                None => pad.bounds,
            });
        }
        for graphic in &graphics {
            if let Some(rect) = points_bounds(&graphic.points) {
                bounds = Some(match bounds {
                    Some(existing) => existing.union(&rect),
                    None => rect,
                });
            }
        }

        Some(Footprint {
            library_id,
            reference,
            value,
            position,
            rotation_deg,
            layer,
            is_back,
            description,
            tags,
            properties,
            sheet_path,
            sheet_name,
            sheet_file,
            attributes,
            pads,
            graphics,
            models,
            bounds,
            body_bounds,
        })
    }

    fn parse_pad(
        &mut self,
        node: &SList,
        placement: Placement,
        footprint_rotation_deg: f64,
    ) -> Option<Pad> {
        let number = node.arg_str(0)?.to_owned();
        let kind = match node.arg_str(1)? {
            "thru_hole" => PadKind::ThroughHole,
            "smd" => PadKind::Smd,
            "connect" => PadKind::Connector,
            "np_thru_hole" => PadKind::NpThroughHole,
            _ => PadKind::Other,
        };
        let shape = match node.arg_str(2)? {
            "circle" => PadShape::Circle,
            "rect" => PadShape::Rect,
            "oval" => PadShape::Oval,
            "roundrect" => PadShape::RoundRect,
            "trapezoid" => PadShape::Trapezoid,
            "custom" => PadShape::Custom,
            _ => PadShape::Custom,
        };
        let at = node.child("at")?;
        let local = Point::new(at.arg_f64(0)?, at.arg_f64(1)?);
        let rotation_deg = at.arg_f64(2).unwrap_or(footprint_rotation_deg);
        let position = placement.point(local);
        let size_node = node.child("size")?;
        let width = size_node.arg_f64(0)?;
        let height = size_node.arg_f64(1).unwrap_or(width);
        if !width.is_finite() || !height.is_finite() || width < 0.0 || height < 0.0 {
            return None;
        }

        let layers = node
            .child("layers")
            .map(layer_atoms)
            .map(|entries| self.expand_layers(&entries))
            .unwrap_or_default();
        let net = self.resolve_net(node);
        let drill = node.child("drill").and_then(|drill| {
            let oval = drill.has_atom("oval");
            let sizes: Vec<f64> = drill
                .args()
                .iter()
                .filter_map(SExpr::as_atom)
                .filter_map(|atom| atom.text.parse::<f64>().ok())
                .collect();
            let x_mm = *sizes.first()?;
            let y_mm = sizes.get(1).copied().unwrap_or(x_mm);
            Some(Drill { x_mm, y_mm, oval })
        });
        let roundrect_ratio = node
            .child("roundrect_rratio")
            .and_then(|node| node.arg_f64(0));
        let chamfer_ratio = node.child("chamfer_ratio").and_then(|node| node.arg_f64(0));
        let bounds = pad_bounds(position, [width, height], rotation_deg);

        Some(Pad {
            number,
            kind,
            shape,
            position,
            size: [width, height],
            rotation_deg,
            drill,
            layers,
            net,
            roundrect_ratio,
            chamfer_ratio,
            bounds,
            plated: kind != PadKind::NpThroughHole,
        })
    }

    fn expand_layers(&self, entries: &[String]) -> Vec<String> {
        let mut expanded = Vec::new();
        for entry in entries {
            if entry.starts_with("*.") {
                let suffix = &entry[1..];
                for layer in &self.layer_names {
                    if layer.ends_with(suffix) {
                        push_unique(&mut expanded, layer.clone());
                    }
                }
                if suffix == ".Cu" {
                    for layer in &self.copper_layers {
                        push_unique(&mut expanded, layer.clone());
                    }
                }
            } else if entry.contains('&') && entry.contains('.') {
                let (prefix, suffix) = entry.split_once('.').unwrap_or((entry, ""));
                for side in prefix.split('&') {
                    let candidate = format!("{side}.{suffix}");
                    if self.layer_names.iter().any(|layer| layer == &candidate) {
                        push_unique(&mut expanded, candidate);
                    }
                }
            } else if !entry.is_empty() {
                push_unique(&mut expanded, entry.clone());
            }
        }
        expanded
    }

    fn finish(mut self) -> Result<Board, ImportError> {
        if self.skipped_tracks > 0 {
            self.board.findings.push(Finding::warning(
                "track.unimportable",
                "Some tracks could not be imported",
                format!(
                    "{} track segments or arcs had missing or degenerate geometry and were skipped.",
                    self.skipped_tracks
                ),
                ItemRef::Board,
            ));
        }
        if self.invalid_pads > 0 {
            self.board.findings.push(Finding::warning(
                "pad.invalid",
                "Some pads could not be imported",
                format!(
                    "{} pads were missing a position or size and were skipped.",
                    self.invalid_pads
                ),
                ItemRef::Board,
            ));
        }
        if !self.unresolved_net_codes.is_empty() {
            let codes = self
                .unresolved_net_codes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            self.board.findings.push(Finding::warning(
                "net.unresolved_codes",
                "Unresolved numeric net codes",
                format!(
                    "The board references net code(s) {codes} that are not defined in the net table. Those pads and tracks were left unconnected."
                ),
                ItemRef::Board,
            ));
        }
        if self.unfilled_zones > 0 {
            self.board.findings.push(Finding::warning(
                "zone.not_filled",
                "Zone fills are missing",
                format!(
                    "{} copper zone(s) request a fill but contain no `filled_polygon` data. Geometry views show the zone outline without inventing copper; refill zones in KiCad and re-import for current-density work.",
                    self.unfilled_zones
                ),
                ItemRef::Board,
            ));
        }
        if self.footprint_zones > 0 {
            self.board.findings.push(Finding::info(
                "zone.footprint_embedded",
                "Footprint-embedded zones are not imported",
                format!(
                    "{} zone object(s) inside footprints were skipped. Ordinary board-level zones and their fills were imported.",
                    self.footprint_zones
                ),
                ItemRef::Board,
            ));
        }
        if self.board_copper_graphics > 0 {
            self.board.findings.push(Finding::info(
                "graphic.copper_unconnected",
                "Copper graphic items are not part of connectivity",
                format!(
                    "{} board-level copper graphic item(s) were imported for display but have no net association in the source representation. They are not counted in net summaries.",
                    self.board_copper_graphics
                ),
                ItemRef::Board,
            ));
        }

        self.board.outline.source = self.board.outline.source.or_else(|| {
            self.board
                .outline
                .bounds
                .map(|_| circuitscope_core::OutlineSource::EdgeCuts)
        });
        self.board.rebuild_derived();
        audit_board(&mut self.board);
        Ok(self.board)
    }
}

#[derive(Clone, Copy)]
struct Placement {
    position: Point,
    rotation_deg: f64,
}

impl Placement {
    fn point(self, local: Point) -> Point {
        self.position + local.rotate_kicad_degrees(self.rotation_deg)
    }
}

fn stackup_kind(name: &str, type_name: Option<&str>) -> StackupKind {
    let type_lower = type_name.unwrap_or_default().to_ascii_lowercase();
    if name.ends_with(".Cu") || type_lower.contains("copper") {
        StackupKind::Copper
    } else if type_lower.contains("mask") {
        StackupKind::SolderMask
    } else if type_lower.contains("paste") {
        StackupKind::Paste
    } else if type_lower.contains("silk") {
        StackupKind::Silkscreen
    } else if name.starts_with("dielectric")
        || type_lower.contains("core")
        || type_lower.contains("prepreg")
        || type_lower.contains("dielectric")
    {
        StackupKind::Dielectric
    } else {
        StackupKind::Other
    }
}

fn layer_atoms(node: &SList) -> Vec<String> {
    node.args()
        .iter()
        .filter_map(SExpr::as_atom)
        .map(|atom| atom.text.clone())
        .collect()
}

fn push_unique(target: &mut Vec<String>, value: String) {
    if !target.contains(&value) {
        target.push(value);
    }
}

fn xy(node: &SList) -> Option<Point> {
    Some(Point::new(node.arg_f64(0)?, node.arg_f64(1)?))
}

fn points_of(node: &SList) -> Option<Vec<Point>> {
    let pts = node.child("pts")?;
    let points: Vec<Point> = pts
        .children()
        .filter(|child| child.head() == Some("xy"))
        .filter_map(xy)
        .collect();
    if points.is_empty() {
        None
    } else {
        Some(points)
    }
}

fn points_bounds(points: &[Point]) -> Option<Rect> {
    let first = *points.first()?;
    let mut bounds = Rect::from_points(first, first);
    for point in &points[1..] {
        bounds.min.x = bounds.min.x.min(point.x);
        bounds.min.y = bounds.min.y.min(point.y);
        bounds.max.x = bounds.max.x.max(point.x);
        bounds.max.y = bounds.max.y.max(point.y);
    }
    Some(bounds)
}

fn stroke_width(node: &SList) -> Option<f64> {
    node.child("stroke")
        .and_then(|stroke| stroke.child("width"))
        .and_then(|width| width.arg_f64(0))
        .or_else(|| node.child("width").and_then(|width| width.arg_f64(0)))
}

fn fill_flag(node: &SList) -> bool {
    node.child("fill")
        .and_then(|fill| fill.arg_str(0))
        .is_some_and(|value| matches!(value, "yes" | "solid" | "true"))
}

fn parse_graphic(
    node: &SList,
    placement: Option<Placement>,
    default_width: f64,
) -> Option<Graphic> {
    let tag = node.head()?;
    let layer = node.child("layer")?.arg_str(0)?.to_owned();
    let width = stroke_width(node).unwrap_or(default_width).max(0.0);
    let filled = fill_flag(node);
    let transform = |points: Vec<Point>| -> Vec<Point> {
        match placement {
            Some(placement) => points
                .into_iter()
                .map(|point| placement.point(point))
                .collect(),
            None => points,
        }
    };

    let (points, closed) = match tag {
        "gr_line" | "fp_line" => {
            let points = vec![xy(node.child("start")?)?, xy(node.child("end")?)?];
            (transform(points), false)
        }
        "gr_rect" | "fp_rect" => {
            let start = xy(node.child("start")?)?;
            let end = xy(node.child("end")?)?;
            let points = vec![
                start,
                Point::new(end.x, start.y),
                end,
                Point::new(start.x, end.y),
            ];
            (transform(points), true)
        }
        "gr_circle" | "fp_circle" => {
            let center = xy(node.child("center")?)?;
            let edge = xy(node.child("end")?)?;
            let radius = center.distance(edge);
            if radius <= 1.0e-9 {
                return None;
            }
            let points = sample_circle(center, radius);
            (transform(points), true)
        }
        "gr_arc" | "fp_arc" => {
            let start = xy(node.child("start")?)?;
            let mid = xy(node.child("mid")?)?;
            let end = xy(node.child("end")?)?;
            let arc = arc_through_points(start, mid, end)?;
            (transform(arc.sample(2.0)), false)
        }
        "gr_poly" | "fp_poly" => {
            let points = points_of(node)?;
            (transform(points), true)
        }
        "gr_curve" | "fp_curve" => {
            let control = points_of(node)?;
            let points = if control.len() == 4 {
                sample_cubic_bezier(control[0], control[1], control[2], control[3])
            } else {
                control
            };
            (transform(points), false)
        }
        _ => return None,
    };
    if points.len() < 2 {
        return None;
    }
    Some(Graphic {
        layer,
        width_mm: width,
        filled,
        closed,
        points,
    })
}

fn sample_circle(center: Point, radius: f64) -> Vec<Point> {
    let segments = 64;
    (0..segments)
        .map(|index| {
            let angle = std::f64::consts::TAU * index as f64 / segments as f64;
            Point::new(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            )
        })
        .collect()
}

fn sample_cubic_bezier(p0: Point, p1: Point, p2: Point, p3: Point) -> Vec<Point> {
    let steps = 32;
    (0..=steps)
        .map(|index| {
            let t = index as f64 / steps as f64;
            let one_minus_t = 1.0 - t;
            let a = one_minus_t * one_minus_t * one_minus_t;
            let b = 3.0 * one_minus_t * one_minus_t * t;
            let c = 3.0 * one_minus_t * t * t;
            let d = t * t * t;
            Point::new(
                a * p0.x + b * p1.x + c * p2.x + d * p3.x,
                a * p0.y + b * p1.y + c * p2.y + d * p3.y,
            )
        })
        .collect()
}

fn pad_bounds(center: Point, size: [f64; 2], rotation_deg: f64) -> Rect {
    let half_x = size[0] * 0.5;
    let half_y = size[1] * 0.5;
    let corners = [
        Point::new(-half_x, -half_y),
        Point::new(half_x, -half_y),
        Point::new(half_x, half_y),
        Point::new(-half_x, half_y),
    ];
    let mut rotated = corners
        .into_iter()
        .map(|corner| center + corner.rotate_kicad_degrees(rotation_deg));
    let first = rotated.next().unwrap();
    let mut bounds = Rect::from_points(first, first);
    for corner in rotated {
        bounds.min.x = bounds.min.x.min(corner.x);
        bounds.min.y = bounds.min.y.min(corner.y);
        bounds.max.x = bounds.max.x.max(corner.x);
        bounds.max.y = bounds.max.y.max(corner.y);
    }
    bounds
}

fn parse_models(node: &SList) -> Vec<Model3D> {
    node.children_with_tag("model")
        .filter_map(|model| {
            let path = model.arg_str(0).map(str::to_owned).or_else(|| {
                model
                    .child("path")
                    .and_then(|path| path.arg_str(0))
                    .map(str::to_owned)
            })?;
            let offset_mm = xyz(model.child("offset")).unwrap_or([0.0; 3]);
            let scale = xyz(model.child("scale")).unwrap_or([1.0; 3]);
            let rotation_deg = xyz(model.child("rotate")).unwrap_or([0.0; 3]);
            Some(Model3D {
                path,
                offset_mm,
                scale,
                rotation_deg,
            })
        })
        .collect()
}

fn xyz(node: Option<&SList>) -> Option<[f64; 3]> {
    let xyz = node?.child("xyz")?;
    Some([xyz.arg_f64(0)?, xyz.arg_f64(1)?, xyz.arg_f64(2)?])
}

/// Used by tests and UI to check whether an imported feature has a named layer.
pub fn layer_names(board: &Board) -> HashSet<String> {
    board
        .layers
        .iter()
        .map(|layer| layer.name.clone())
        .collect()
}
