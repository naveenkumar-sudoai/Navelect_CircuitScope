//! KiTherm 3D thermal solver adapter.
//!
//! KiTherm is an external GPL tool. CircuitScope invokes its headless CLI on a
//! private temporary copy of the board, maps the current thermal heat sources,
//! ambient and convection assumptions, and parses its result JSON. No KiTherm
//! files are written into the user's project, and the adapter never fabricates
//! a result when the tool or its solver/mesher is unavailable.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::tool::resolve_tool;

const EXECUTABLE_ENV: &str = "CIRCUITSCOPE_KITHERM";
const NO_UPDATE_ENV: &str = "KT_NO_UPDATE_CHECK";

#[derive(Debug, Error, Clone)]
pub enum KithermError {
    #[error("KiTherm could not be started: {0}")]
    Environment(String),
    #[error("KiTherm is installed but not ready: {0}")]
    NotReady(String),
    #[error("invalid KiTherm request: {0}")]
    InvalidRequest(String),
    #[error("KiTherm initialization failed: {0}")]
    Initialization(String),
    #[error("KiTherm project configuration failed: {0}")]
    Project(String),
    #[error("KiTherm heat-source setup failed: {0}")]
    Sources(String),
    #[error("KiTherm run failed: {0}")]
    Run(String),
    #[error("KiTherm returned invalid results: {0}")]
    Results(String),
    #[error("KiTherm I/O failed: {0}")]
    Io(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KithermEnvironment {
    pub executable: PathBuf,
    pub version: String,
    pub python: Option<String>,
    pub gmsh: Option<String>,
    pub solver: Option<String>,
    pub gpu: Option<String>,
    pub elmer: Option<String>,
    pub kicad_cli: Option<String>,
    pub available: bool,
    pub blockers: Vec<String>,
}

impl KithermEnvironment {
    pub fn summary(&self) -> String {
        let mut parts = vec![self.version.clone()];
        if let Some(gmsh) = &self.gmsh {
            parts.push(format!("Gmsh {gmsh}"));
        }
        if let Some(solver) = &self.solver {
            parts.push(solver.clone());
        }
        if let Some(gpu) = &self.gpu {
            parts.push(gpu.clone());
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KithermRequest {
    pub board_path: PathBuf,
    pub powers_w: Vec<(String, f64)>,
    pub ambient_c: f64,
    pub convection_w_m2k: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KithermSource {
    pub reference: String,
    pub power_w: f64,
    pub t_max_c: f64,
    pub t_mean_c: Option<f64>,
    pub rise_k: Option<f64>,
    pub rth_k_per_w: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KithermBoundary {
    pub name: String,
    pub kind: String,
    pub heat_out_w: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KithermResult {
    pub tool: String,
    pub version: String,
    pub gmsh: Option<String>,
    pub python: Option<String>,
    pub solver_stack: Option<String>,
    pub elmer: Option<String>,
    pub kicad_cli: Option<String>,
    pub solver: Option<String>,
    pub backend: Option<String>,
    pub nodes: Option<u64>,
    pub tets: Option<u64>,
    pub ambient_c: f64,
    pub convection_w_m2k: f64,
    pub power_in_w: f64,
    pub heat_out_w: f64,
    pub energy_error_pct: f64,
    pub t_max_c: f64,
    pub t_min_c: f64,
    pub sources: Vec<KithermSource>,
    pub boundaries: Vec<KithermBoundary>,
    pub assumptions: Vec<String>,
    pub warnings: Vec<String>,
    pub log_tail: Vec<String>,
    pub elapsed_seconds: f64,
    pub raw_summary: Value,
    pub raw_results: Value,
}

impl KithermResult {
    pub fn source(&self, reference: &str) -> Option<&KithermSource> {
        self.sources
            .iter()
            .find(|source| source.reference.eq_ignore_ascii_case(reference.trim()))
    }
}

/// Probe the installed KiTherm environment without starting a thermal solve.
pub fn kitherm_environment() -> Result<KithermEnvironment, KithermError> {
    let candidates = executable_candidates().map_err(KithermError::Environment)?;
    let mut failures = Vec::new();
    for candidate in candidates {
        let output = match Command::new(&candidate)
            .arg("env")
            .arg("--json")
            .env(NO_UPDATE_ENV, "1")
            .stdin(Stdio::null())
            .output()
        {
            Ok(output) => output,
            Err(error) => {
                failures.push(format!("{}: {error}", candidate.display()));
                continue;
            }
        };
        if !output.status.success() {
            failures.push(format!(
                "{}: {}",
                candidate.display(),
                failure_tail(&output)
            ));
            continue;
        }
        let value: Value = match serde_json::from_slice(&output.stdout) {
            Ok(value) => value,
            Err(error) => {
                failures.push(format!(
                    "{}: environment JSON was invalid ({error})",
                    candidate.display()
                ));
                continue;
            }
        };
        let version = value
            .get("version_text")
            .and_then(Value::as_str)
            .or_else(|| value.pointer("/build/version").and_then(Value::as_str))
            .unwrap_or("KiTherm (version unknown)")
            .to_owned();
        let python = value
            .get("python")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let gmsh = value.get("gmsh").and_then(Value::as_str).map(str::to_owned);
        let sparta = value
            .pointer("/own/sparta")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let scipy = value
            .pointer("/own/scipy")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let solver = if let Some(sparta) = &sparta {
            Some(format!("SPARTA {sparta}"))
        } else if scipy {
            Some("SciPy direct".to_owned())
        } else {
            None
        };
        let gpu = value
            .pointer("/own/gpu_available")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            .then(|| {
                value
                    .pointer("/own/gpu_status")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .flatten();
        let elmer = value
            .pointer("/elmer/version")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let kicad_cli = value
            .pointer("/kicad_cli/found")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            .then(|| {
                value
                    .pointer("/kicad_cli/version")
                    .and_then(Value::as_str)
                    .map(|version| format!("kicad-cli {version}"))
            })
            .flatten();
        let mut blockers = Vec::new();
        if gmsh.is_none() {
            blockers.push("Gmsh was not found by KiTherm".to_owned());
        }
        if solver.is_none() {
            blockers.push("no supported KiTherm solver (SPARTA or SciPy) was found".to_owned());
        }
        let available = blockers.is_empty();
        return Ok(KithermEnvironment {
            executable: candidate,
            version,
            python,
            gmsh,
            solver,
            gpu,
            elmer,
            kicad_cli,
            available,
            blockers,
        });
    }
    Err(KithermError::Environment(failures.join("; ")))
}

/// Run a complete headless KiTherm case on a private copy of the board.
pub fn run_kitherm(request: &KithermRequest) -> Result<KithermResult, KithermError> {
    if !request.board_path.is_file() {
        return Err(KithermError::InvalidRequest(format!(
            "board file `{}` does not exist",
            request.board_path.display()
        )));
    }
    if !request.ambient_c.is_finite() {
        return Err(KithermError::InvalidRequest(
            "ambient temperature must be finite".to_owned(),
        ));
    }
    if !request.convection_w_m2k.is_finite() || request.convection_w_m2k <= 0.0 {
        return Err(KithermError::InvalidRequest(
            "convection coefficient must be finite and greater than zero".to_owned(),
        ));
    }
    let mut warnings = Vec::new();
    let powers = normalized_powers(&request.powers_w, &mut warnings)?;
    if powers.is_empty() {
        return Err(KithermError::InvalidRequest(
            "at least one component with a positive heat power is required".to_owned(),
        ));
    }

    let environment = kitherm_environment()?;
    if !environment.available {
        return Err(KithermError::NotReady(environment.blockers.join("; ")));
    }

    let directory = tempfile::Builder::new()
        .prefix("circuitscope-kitherm-")
        .tempdir()
        .map_err(|error| {
            KithermError::Io(format!("could not create a temporary directory: {error}"))
        })?;
    let workdir = directory.path();
    let board_name = request
        .board_path
        .file_name()
        .ok_or_else(|| KithermError::InvalidRequest("board path has no file name".to_owned()))?;
    let copied_board = workdir.join(board_name);
    fs::copy(&request.board_path, &copied_board).map_err(|error| {
        KithermError::Io(format!(
            "could not copy `{}` into the temporary KiTherm workspace: {error}",
            request.board_path.display()
        ))
    })?;
    let project_file = request.board_path.with_extension("kicad_pro");
    if project_file.is_file() {
        let copied_project = workdir.join(
            project_file
                .file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new("project.kicad_pro")),
        );
        fs::copy(&project_file, &copied_project).map_err(|error| {
            KithermError::Io(format!(
                "could not copy `{}` into the temporary KiTherm workspace: {error}",
                project_file.display()
            ))
        })?;
    }

    let init = invoke(
        &environment.executable,
        vec![
            OsString::from("init"),
            copied_board.as_os_str().to_os_string(),
        ],
        workdir,
    )?;
    if !init.status.success() {
        return Err(KithermError::Initialization(failure_tail(&init)));
    }
    let init_stdout = String::from_utf8_lossy(&init.stdout);
    let project_path = init_stdout
        .lines()
        .find_map(|line| line.trim().strip_prefix("wrote ").map(PathBuf::from))
        .unwrap_or_else(|| copied_board.with_extension("thermal.json"));
    if !project_path.is_file() {
        return Err(KithermError::Initialization(format!(
            "KiTherm did not write the expected project file `{}`",
            project_path.display()
        )));
    }

    let project_text = fs::read_to_string(&project_path)
        .map_err(|error| KithermError::Project(format!("could not read project JSON: {error}")))?;
    let mut project: Value = serde_json::from_str(&project_text)
        .map_err(|error| KithermError::Project(format!("invalid project JSON: {error}")))?;
    configure_project(&mut project, request.ambient_c, request.convection_w_m2k)?;
    fs::write(
        &project_path,
        serde_json::to_vec_pretty(&project)
            .map_err(|error| KithermError::Project(error.to_string()))?,
    )
    .map_err(|error| KithermError::Project(format!("could not write project JSON: {error}")))?;

    for (reference, power) in &powers {
        let output = invoke(
            &environment.executable,
            vec![
                OsString::from("sources"),
                project_path.as_os_str().to_os_string(),
                OsString::from("add"),
                OsString::from(reference),
                OsString::from("--power"),
                OsString::from(format!("{power:.12}")),
            ],
            workdir,
        )?;
        if !output.status.success() {
            return Err(KithermError::Sources(format!(
                "{reference}: {}",
                failure_tail(&output)
            )));
        }
    }

    let start = Instant::now();
    let output = invoke(
        &environment.executable,
        vec![
            OsString::from("run"),
            project_path.as_os_str().to_os_string(),
            OsString::from("--case"),
            OsString::from("baseline"),
            OsString::from("--json"),
            OsString::from("-q"),
        ],
        workdir,
    )?;
    let elapsed_seconds = start.elapsed().as_secs_f64();
    if !output.status.success() {
        return Err(KithermError::Run(failure_tail(&output)));
    }
    let summary: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| KithermError::Results(format!("invalid run summary JSON: {error}")))?;
    let results_path = summary
        .get("results")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            workdir
                .join("thermal_sim")
                .join("baseline")
                .join("results.json")
        });
    let results_text = fs::read_to_string(&results_path).map_err(|error| {
        KithermError::Results(format!(
            "could not read `{}`: {error}",
            results_path.display()
        ))
    })?;
    let results: Value = serde_json::from_str(&results_text)
        .map_err(|error| KithermError::Results(format!("invalid result JSON: {error}")))?;
    let fem_stats_path = results_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("fem_stats.json");
    let fem_stats = fs::read_to_string(&fem_stats_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    parse_result(ParseInput {
        environment: &environment,
        request,
        summary: &summary,
        results: &results,
        fem_stats: fem_stats.as_ref(),
        elapsed_seconds,
        warnings,
        output: &output,
    })
}

fn configure_project(
    project: &mut Value,
    ambient_c: f64,
    convection_w_m2k: f64,
) -> Result<(), KithermError> {
    let object = project
        .as_object_mut()
        .ok_or_else(|| KithermError::Project("project JSON is not an object".to_owned()))?;
    object.insert("ambient_C".to_owned(), json!(ambient_c));
    object.insert(
        "boundaries".to_owned(),
        json!([{
            "name": "CircuitScope top/bottom convection",
            "type": "convection",
            "h": convection_w_m2k,
            "h_mode": "fixed",
            "emissivity": 0.0,
            "surfaces": ["top_cu", "top_bare", "bottom_cu", "bottom_bare"]
        }]),
    );
    Ok(())
}

fn normalized_powers(
    powers: &[(String, f64)],
    warnings: &mut Vec<String>,
) -> Result<Vec<(String, f64)>, KithermError> {
    let mut aggregated: BTreeMap<String, (String, f64)> = BTreeMap::new();
    for (reference, power) in powers {
        let reference = reference.trim();
        if reference.is_empty() {
            return Err(KithermError::InvalidRequest(
                "heat-source reference is empty".to_owned(),
            ));
        }
        if !power.is_finite() || *power < 0.0 {
            return Err(KithermError::InvalidRequest(format!(
                "heat power for `{reference}` must be finite and non-negative"
            )));
        }
        if *power == 0.0 {
            continue;
        }
        let key = reference.to_ascii_uppercase();
        let entry = aggregated
            .entry(key)
            .or_insert_with(|| (reference.to_owned(), 0.0));
        if entry.1 != 0.0 {
            warnings.push(format!(
                "Multiple board entries share reference `{}`; their heat powers were summed for KiTherm.",
                entry.0
            ));
        }
        entry.1 += *power;
    }
    Ok(aggregated.into_values().collect())
}

struct ParseInput<'a> {
    environment: &'a KithermEnvironment,
    request: &'a KithermRequest,
    summary: &'a Value,
    results: &'a Value,
    fem_stats: Option<&'a Value>,
    elapsed_seconds: f64,
    warnings: Vec<String>,
    output: &'a Output,
}

fn parse_result(input: ParseInput<'_>) -> Result<KithermResult, KithermError> {
    let ParseInput {
        environment,
        request,
        summary,
        results,
        fem_stats,
        elapsed_seconds,
        mut warnings,
        output,
    } = input;
    let number = |value: &Value, key: &str| -> Result<f64, KithermError> {
        value.get(key).and_then(Value::as_f64).ok_or_else(|| {
            KithermError::Results(format!("missing or non-numeric `{key}` in KiTherm results"))
        })
    };
    let t_max_c = number(results, "T_max_C")?;
    let t_min_c = number(results, "T_min_C")?;
    let power_in_w = number(results, "power_in_W")?;
    let heat_out_w = number(results, "heat_out_W")?;
    let energy_error_pct = number(results, "energy_error_pct")?;
    let mut sources = Vec::new();
    for source in results
        .get("sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(reference) = source.get("ref").and_then(Value::as_str) else {
            continue;
        };
        sources.push(KithermSource {
            reference: reference.to_owned(),
            power_w: number(source, "power_W")?,
            t_max_c: number(source, "T_max_C")?,
            t_mean_c: source.get("T_mean_C").and_then(Value::as_f64),
            rise_k: source.get("rise_K").and_then(Value::as_f64),
            rth_k_per_w: source.get("rth_K_per_W").and_then(Value::as_f64),
        });
    }
    let boundaries = results
        .get("boundaries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|boundary| {
            let name = boundary.get("name")?.as_str()?.to_owned();
            let kind = boundary.get("type")?.as_str()?.to_owned();
            let heat_out_w = boundary.get("heat_out_W").and_then(Value::as_f64)?;
            Some(KithermBoundary {
                name,
                kind,
                heat_out_w,
            })
        })
        .collect();

    for note in string_array(results.get("notes")) {
        warnings.push(note);
    }
    for problem in string_array(results.get("problems")) {
        warnings.push(problem);
    }
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        let line = line.trim();
        if line.to_ascii_lowercase().contains("warning") {
            warnings.push(line.to_owned());
        }
    }
    warnings.sort();
    warnings.dedup();
    let log_tail = String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(str::to_owned)
        .collect();

    let solver = fem_stats
        .and_then(|stats| stats.get("solver"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            results
                .get("engine")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let backend = fem_stats
        .and_then(|stats| stats.get("backend"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            results
                .get("own_backend")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let nodes = fem_stats
        .and_then(|stats| stats.get("nodes"))
        .and_then(Value::as_u64);
    let tets = fem_stats
        .and_then(|stats| stats.get("tets"))
        .and_then(Value::as_u64);

    Ok(KithermResult {
        tool: "KiTherm".to_owned(),
        version: environment.version.clone(),
        gmsh: environment.gmsh.clone(),
        python: environment.python.clone(),
        solver_stack: environment.solver.clone(),
        elmer: environment.elmer.clone(),
        kicad_cli: environment.kicad_cli.clone(),
        solver,
        backend,
        nodes,
        tets,
        ambient_c: request.ambient_c,
        convection_w_m2k: request.convection_w_m2k,
        power_in_w,
        heat_out_w,
        energy_error_pct,
        t_max_c,
        t_min_c,
        sources,
        boundaries,
        assumptions: vec![
            "KiTherm 3D board/package model with its own mesh, material, via and package assumptions."
                .to_owned(),
            "CircuitScope applied its ambient temperature and a fixed top/bottom convection coefficient; it did not map the 2D board-plane solver's material/model settings into KiTherm."
                .to_owned(),
            "Heat powers were mapped from the current Thermal board-part sources; KiTherm body/source geometry and thermal interfaces come from its own model."
                .to_owned(),
            "The temporary KiTherm workspace and mesh were discarded after parsing the result JSON."
                .to_owned(),
        ],
        warnings,
        log_tail,
        elapsed_seconds,
        raw_summary: summary.clone(),
        raw_results: results.clone(),
    })
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn invoke(executable: &Path, args: Vec<OsString>, cwd: &Path) -> Result<Output, KithermError> {
    Command::new(executable)
        .args(args)
        .current_dir(cwd)
        .env(NO_UPDATE_ENV, "1")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            KithermError::Environment(format!("could not run `{}`: {error}", executable.display()))
        })
}

fn executable_candidates() -> Result<Vec<PathBuf>, String> {
    if env::var_os(EXECUTABLE_ENV).is_some() {
        return Ok(vec![resolve_tool("kicad-thermal", Some(EXECUTABLE_ENV))?]);
    }
    let mut candidates = Vec::new();
    for name in ["kicad-thermal", "kitherm"] {
        if let Ok(path) = resolve_tool(name, None)
            && !candidates.contains(&path)
        {
            candidates.push(path);
        }
    }
    if candidates.is_empty() {
        return Err(
            "neither `kicad-thermal` nor `kitherm` was found in PATH or common local tool locations"
                .to_owned(),
        );
    }
    Ok(candidates)
}

fn failure_tail(output: &Output) -> String {
    let status = output
        .status
        .code()
        .map(|code| format!("exit code {code}"))
        .unwrap_or_else(|| "terminated by signal".to_owned());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let details = if !stderr.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    let tail = details
        .lines()
        .filter(|line| !line.trim().is_empty())
        .rev()
        .take(12)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" | ");
    if tail.is_empty() {
        status
    } else {
        format!("{status}: {tail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_duplicate_power_references() {
        let mut warnings = Vec::new();
        let powers = normalized_powers(
            &[
                ("U1".to_owned(), 0.2),
                ("u1".to_owned(), 0.3),
                ("R1".to_owned(), 0.0),
            ],
            &mut warnings,
        )
        .unwrap();
        assert_eq!(powers, vec![("U1".to_owned(), 0.5)]);
        assert!(warnings.iter().any(|warning| warning.contains("U1")));
    }

    #[test]
    fn replaces_default_boundaries_with_mapped_convection() {
        let mut project = json!({
            "ambient_C": 25.0,
            "boundaries": [{"type": "fixed", "T": 25.0}],
            "sources": []
        });
        configure_project(&mut project, 30.0, 12.0).unwrap();
        assert_eq!(project["ambient_C"].as_f64(), Some(30.0));
        let boundaries = project["boundaries"].as_array().unwrap();
        assert_eq!(boundaries.len(), 1);
        assert_eq!(boundaries[0]["type"], "convection");
        assert_eq!(boundaries[0]["h"].as_f64(), Some(12.0));
        assert_eq!(boundaries[0]["h_mode"], "fixed");
    }

    #[test]
    fn optional_external_kitherm_run() {
        let Ok(board) = env::var("CIRCUITSCOPE_KITHERM_TEST_BOARD") else {
            return;
        };
        let reference =
            env::var("CIRCUITSCOPE_KITHERM_TEST_REF").unwrap_or_else(|_| "U1".to_owned());
        let power = env::var("CIRCUITSCOPE_KITHERM_TEST_POWER")
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.5);
        let result = run_kitherm(&KithermRequest {
            board_path: PathBuf::from(board),
            powers_w: vec![(reference, power)],
            ambient_c: 25.0,
            convection_w_m2k: 10.0,
        })
        .unwrap();
        assert!(result.power_in_w > 0.0);
        assert!(result.t_max_c > result.t_min_c);
        assert_eq!(result.sources.len(), 1);
        println!(
            "KiTherm {}: Tmax {:.2} C, solver {:?}/{:?}, {:?} nodes/{:?} tets, {:.2} s",
            result.version,
            result.t_max_c,
            result.solver_stack,
            result.backend,
            result.nodes,
            result.tets,
            result.elapsed_seconds
        );
    }
}
