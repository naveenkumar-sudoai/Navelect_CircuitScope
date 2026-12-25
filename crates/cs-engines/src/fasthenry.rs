//! FastHenry2 quasi-static loop impedance adapter.
//!
//! The adapter builds a user-defined U-shaped rectangular board loop and runs
//! FastHenry on a private temporary input deck. It is deliberately a loop
//! tool, not a general board-geometry-to-FastHenry extractor: filled zones,
//! component bodies and full board routing are not mapped yet.

use std::f64::consts::PI;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::tool::resolve_tool;

const EXECUTABLE_ENV: &str = "CIRCUITSCOPE_FASTHENRY";

#[derive(Debug, Error, Clone)]
pub enum FastHenryError {
    #[error("FastHenry could not be started: {0}")]
    Environment(String),
    #[error("FastHenry is installed but not ready: {0}")]
    NotReady(String),
    #[error("invalid FastHenry loop request: {0}")]
    InvalidRequest(String),
    #[error("FastHenry run failed: {0}")]
    Run(String),
    #[error("FastHenry output could not be parsed: {0}")]
    Results(String),
    #[error("FastHenry I/O failed: {0}")]
    Io(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastHenryEnvironment {
    pub executable: PathBuf,
    pub version: String,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FastHenryLoopRequest {
    /// Distance from the source/port side to the far end, in mm.
    pub length_mm: f64,
    /// Separation between the two parallel sides, in mm.
    pub width_mm: f64,
    /// Conductor width, in mm.
    pub conductor_width_mm: f64,
    /// Conductor thickness, in mm.
    pub conductor_thickness_mm: f64,
    pub frequency_hz: f64,
    /// Copper conductivity in S/m. FastHenry receives the equivalent S/mm value.
    pub conductivity_s_m: f64,
    /// Filaments across the conductor width (FastHenry `nwinc`).
    pub width_subdivisions: usize,
    /// Filaments across the conductor thickness (FastHenry `nhinc`).
    pub thickness_subdivisions: usize,
}

impl Default for FastHenryLoopRequest {
    fn default() -> Self {
        Self {
            length_mm: 10.0,
            width_mm: 5.0,
            conductor_width_mm: 0.2,
            conductor_thickness_mm: 0.035,
            frequency_hz: 1.0e6,
            conductivity_s_m: 5.8e7,
            width_subdivisions: 4,
            thickness_subdivisions: 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastHenryLoopResult {
    pub tool: String,
    pub version: String,
    pub request: FastHenryLoopRequest,
    pub resistance_ohm: f64,
    pub reactance_ohm: f64,
    pub inductance_h: f64,
    pub filaments: Option<usize>,
    pub elapsed_seconds: f64,
    pub warnings: Vec<String>,
    pub assumptions: Vec<String>,
    pub stdout_tail: Vec<String>,
}

/// Probe the installed FastHenry CLI through its help text.
pub fn fasthenry_environment() -> Result<FastHenryEnvironment, FastHenryError> {
    let candidate =
        resolve_tool("fasthenry", Some(EXECUTABLE_ENV)).map_err(FastHenryError::Environment)?;
    let output = Command::new(&candidate)
        .arg("-h")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            FastHenryError::Environment(format!("could not run `{}`: {error}", candidate.display()))
        })?;
    if !output.status.success() {
        return Err(FastHenryError::Environment(format!(
            "`{} -h` exited with {}",
            candidate.display(),
            output.status
        )));
    }
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version = text
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            trimmed
                .strip_prefix("FastHenry Version ")
                .and_then(|rest| rest.split_whitespace().next())
                .map(|version| format!("FastHenry {version}"))
        })
        .unwrap_or_else(|| "FastHenry (version unknown)".to_owned());
    Ok(FastHenryEnvironment {
        executable: candidate,
        version,
        available: true,
    })
}

/// Run FastHenry on a U-shaped rectangular loop and return its port R/L.
pub fn run_fasthenry_loop(
    request: &FastHenryLoopRequest,
) -> Result<FastHenryLoopResult, FastHenryError> {
    validate_request(request)?;
    let environment = fasthenry_environment()?;
    if !environment.available {
        return Err(FastHenryError::NotReady(
            "FastHenry reported itself unavailable".to_owned(),
        ));
    }
    let directory = tempfile::Builder::new()
        .prefix("circuitscope-fasthenry-")
        .tempdir()
        .map_err(|error| {
            FastHenryError::Io(format!("could not create a temporary directory: {error}"))
        })?;
    let deck = fasthenry_loop_deck(request);
    let deck_path = directory.path().join("loop.inp");
    fs::write(&deck_path, deck)
        .map_err(|error| FastHenryError::Io(format!("could not write the input deck: {error}")))?;
    let start = Instant::now();
    let output = Command::new(&environment.executable)
        .arg("loop.inp")
        .current_dir(directory.path())
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            FastHenryError::Run(format!(
                "could not run `{}`: {error}",
                environment.executable.display()
            ))
        })?;
    let elapsed_seconds = start.elapsed().as_secs_f64();
    if !output.status.success() {
        return Err(FastHenryError::Run(failure_tail(&output)));
    }
    let matrix_path = directory.path().join("Zc.mat");
    let matrix = fs::read_to_string(&matrix_path).map_err(|error| {
        FastHenryError::Results(format!(
            "could not read `{}`: {error}",
            matrix_path.display()
        ))
    })?;
    let (resistance_ohm, reactance_ohm) = parse_impedance(&matrix, request.frequency_hz)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let filaments = parse_filaments(&stdout);
    let inductance_h = reactance_ohm / (2.0 * PI * request.frequency_hz);
    if !inductance_h.is_finite() || inductance_h < 0.0 {
        return Err(FastHenryError::Results(format!(
            "calculated inductance is invalid: {inductance_h}"
        )));
    }
    let mut warnings = Vec::new();
    if request.conductor_width_mm * 2.0 >= request.width_mm {
        warnings.push(
            "The two parallel loop conductors are close to touching; review the U-loop dimensions."
                .to_owned(),
        );
    }
    let stdout_tail = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .rev()
        .take(12)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    Ok(FastHenryLoopResult {
        tool: "FastHenry".to_owned(),
        version: environment.version,
        request: request.clone(),
        resistance_ohm,
        reactance_ohm,
        inductance_h,
        filaments,
        elapsed_seconds,
        warnings,
        assumptions: vec![
            "U-shaped rectangular loop: two parallel sides of length L, one far crossbar of width W, and an open source side of width W."
                .to_owned(),
            "FastHenry solves the board-conductor loop only; source/component bodies, component internal paths, dielectric and solder are not modeled."
                .to_owned(),
            "The loop is user-entered geometry, not extracted from the imported PCB copper. Filled zones and actual board routing are not mapped into this deck."
                .to_owned(),
            format!(
                "Single frequency {:.6} Hz; skin/proximity accuracy depends on the requested filament subdivisions ({} across width, {} across thickness).",
                request.frequency_hz, request.width_subdivisions, request.thickness_subdivisions
            ),
            "Resistance and reactance are the FastHenry port impedance; inductance is X/(2πf)."
                .to_owned(),
        ],
        stdout_tail,
    })
}

fn validate_request(request: &FastHenryLoopRequest) -> Result<(), FastHenryError> {
    let positive = [
        ("length_mm", request.length_mm),
        ("width_mm", request.width_mm),
        ("conductor_width_mm", request.conductor_width_mm),
        ("conductor_thickness_mm", request.conductor_thickness_mm),
        ("frequency_hz", request.frequency_hz),
        ("conductivity_s_m", request.conductivity_s_m),
    ];
    for (name, value) in positive {
        if !value.is_finite() || value <= 0.0 {
            return Err(FastHenryError::InvalidRequest(format!(
                "`{name}` must be finite and greater than zero"
            )));
        }
    }
    if request.width_subdivisions == 0 || request.width_subdivisions > 64 {
        return Err(FastHenryError::InvalidRequest(
            "width_subdivisions must be between 1 and 64".to_owned(),
        ));
    }
    if request.thickness_subdivisions == 0 || request.thickness_subdivisions > 64 {
        return Err(FastHenryError::InvalidRequest(
            "thickness_subdivisions must be between 1 and 64".to_owned(),
        ));
    }
    Ok(())
}

/// Build the FastHenry input deck for a U-shaped loop.
pub fn fasthenry_loop_deck(request: &FastHenryLoopRequest) -> String {
    let sigma_mm = request.conductivity_s_m / 1000.0;
    format!(
        "* CircuitScope FastHenry U-loop\n\
         .units mm\n\
         .default sigma={sigma_mm:.12e} nwinc={winc} nhinc={hinc}\n\
         N1 x=0 y=0 z=0\n\
         N2 x={length:.12e} y=0 z=0\n\
         N3 x={length:.12e} y={width:.12e} z=0\n\
         N4 x=0 y={width:.12e} z=0\n\
         E1 N1 N2 w={conductor:.12e} h={thickness:.12e} sigma={sigma_mm:.12e}\n\
         E2 N2 N3 w={conductor:.12e} h={thickness:.12e} sigma={sigma_mm:.12e}\n\
         E3 N3 N4 w={conductor:.12e} h={thickness:.12e} sigma={sigma_mm:.12e}\n\
         .external N1 N4\n\
         .freq fmin={frequency:.12e} fmax={frequency:.12e} ndec=1\n\
         .end\n",
        winc = request.width_subdivisions,
        hinc = request.thickness_subdivisions,
        length = request.length_mm,
        width = request.width_mm,
        conductor = request.conductor_width_mm,
        thickness = request.conductor_thickness_mm,
        frequency = request.frequency_hz,
    )
}

fn parse_impedance(matrix: &str, expected_frequency: f64) -> Result<(f64, f64), FastHenryError> {
    let lines = matrix.lines().collect::<Vec<_>>();
    for (index, line) in lines.iter().enumerate() {
        let Some(rest) = line.split_once("Impedance matrix for frequency =") else {
            continue;
        };
        let frequency = rest
            .1
            .split_whitespace()
            .next()
            .and_then(|token| token.parse::<f64>().ok())
            .ok_or_else(|| {
                FastHenryError::Results(format!(
                    "could not parse the frequency in `{}`",
                    line.trim()
                ))
            })?;
        let relative_error = (frequency - expected_frequency).abs()
            / expected_frequency.abs().max(f64::MIN_POSITIVE);
        if relative_error > 1.0e-6 {
            return Err(FastHenryError::Results(format!(
                "FastHenry returned {frequency} Hz but {expected_frequency} Hz was requested"
            )));
        }
        let values = lines[index + 1..]
            .iter()
            .find(|line| !line.trim().is_empty())
            .ok_or_else(|| {
                FastHenryError::Results("the impedance value line is missing".to_owned())
            })?;
        let tokens = values.split_whitespace().collect::<Vec<_>>();
        let imaginary_position = tokens
            .iter()
            .position(|token| token.ends_with('j'))
            .ok_or_else(|| {
                FastHenryError::Results(format!(
                    "could not find a complex impedance in `{}`",
                    values.trim()
                ))
            })?;
        let imaginary_token = tokens[imaginary_position];
        let imaginary = imaginary_token
            .trim_end_matches('j')
            .trim_start_matches('+')
            .parse::<f64>()
            .map_err(|error| {
                FastHenryError::Results(format!(
                    "invalid imaginary impedance `{imaginary_token}`: {error}"
                ))
            })?;
        let real = if imaginary_position > 0 {
            tokens[imaginary_position - 1]
                .trim_start_matches('+')
                .parse::<f64>()
                .map_err(|error| {
                    FastHenryError::Results(format!(
                        "invalid real impedance `{}`: {error}",
                        tokens[imaginary_position - 1]
                    ))
                })?
        } else {
            return Err(FastHenryError::Results(
                "the real impedance token is missing".to_owned(),
            ));
        };
        if !real.is_finite() || !imaginary.is_finite() {
            return Err(FastHenryError::Results(
                "the parsed impedance is not finite".to_owned(),
            ));
        }
        return Ok((real, imaginary));
    }
    Err(FastHenryError::Results(
        "no impedance matrix was found in Zc.mat".to_owned(),
    ))
}

fn parse_filaments(stdout: &str) -> Option<usize> {
    stdout.lines().find_map(|line| {
        let rest = line
            .split_once("Total number of filaments after multipole refine:")
            .map(|(_, value)| value)
            .or_else(|| {
                line.split_once("Number of filaments:")
                    .map(|(_, value)| value)
            })?;
        rest.split_whitespace().next()?.parse::<usize>().ok()
    })
}

fn failure_tail(output: &Output) -> String {
    let mut candidate = String::from_utf8_lossy(&output.stderr).into_owned();
    if candidate.trim().is_empty() {
        candidate = String::from_utf8_lossy(&output.stdout).into_owned();
    }
    let tail = candidate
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
        format!("exit status {}", output.status)
    } else {
        format!("exit status {}: {tail}", output.status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_three_segment_u_loop_at_the_requested_frequency() {
        let request = FastHenryLoopRequest::default();
        let deck = fasthenry_loop_deck(&request);
        assert!(deck.contains(".units mm"));
        assert!(deck.contains("N1 x=0 y=0 z=0"));
        assert!(deck.contains("N4 x=0 y=5"));
        assert!(deck.contains("E1 N1 N2"));
        assert!(deck.contains("E2 N2 N3"));
        assert!(deck.contains("E3 N3 N4"));
        assert!(deck.contains(".external N1 N4"));
        assert!(deck.contains(".freq fmin=1.000000000000e6 fmax=1.000000000000e6 ndec=1"));
    }

    #[test]
    fn parses_the_zc_matrix() {
        let matrix = "Row 1:  n1  to  n4\n\
                      Impedance matrix for frequency = 1000 1 x 1\n\
                           0.0726601  +0.000151131j \n";
        let (resistance, reactance) = parse_impedance(matrix, 1000.0).unwrap();
        assert!((resistance - 0.0726601).abs() < 1.0e-12);
        assert!((reactance - 0.000151131).abs() < 1.0e-12);
        assert!(parse_impedance(matrix, 1001.0).is_err());
    }

    #[test]
    fn rejects_invalid_loop_dimensions() {
        let request = FastHenryLoopRequest {
            length_mm: 0.0,
            ..FastHenryLoopRequest::default()
        };
        assert!(matches!(
            validate_request(&request),
            Err(FastHenryError::InvalidRequest(_))
        ));
        let request = FastHenryLoopRequest {
            width_subdivisions: 0,
            ..FastHenryLoopRequest::default()
        };
        assert!(matches!(
            validate_request(&request),
            Err(FastHenryError::InvalidRequest(_))
        ));
    }

    #[test]
    fn optional_external_fasthenry_loop() {
        if std::env::var("CIRCUITSCOPE_FASTHENRY_TEST").ok().as_deref() != Some("1") {
            return;
        }
        let request = FastHenryLoopRequest {
            width_subdivisions: 2,
            thickness_subdivisions: 1,
            ..FastHenryLoopRequest::default()
        };
        let result = run_fasthenry_loop(&request).unwrap();
        let length_mm = 2.0 * request.length_mm + request.width_mm;
        let expected_dc_resistance = length_mm * 1000.0
            / (request.conductivity_s_m
                * request.conductor_width_mm
                * request.conductor_thickness_mm);
        assert!(
            (result.resistance_ohm - expected_dc_resistance).abs() / expected_dc_resistance < 0.01,
            "{} vs {expected_dc_resistance}",
            result.resistance_ohm
        );
        assert!(result.inductance_h > 0.0);
        assert!(result.filaments.unwrap_or_default() > 0);
        println!(
            "{} : R {:.6} ohm, L {:.3} nH, {} filaments, {:.3} s",
            result.version,
            result.resistance_ohm,
            result.inductance_h * 1.0e9,
            result.filaments.unwrap_or_default(),
            result.elapsed_seconds
        );
    }
}
