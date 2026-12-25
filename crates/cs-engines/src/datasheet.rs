//! Local PDF datasheet text extraction through Poppler's `pdftotext`.
//!
//! This is a document-reading adapter, not a part-selection or rating engine.
//! Extracted text is reference material for the user (or optional AI text
//! assistance) and is never consumed by CircuitScope's numerical solvers.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::tool::resolve_tool;

const EXECUTABLE_ENV: &str = "CIRCUITSCOPE_PDFTOTEXT";

#[derive(Debug, Error, Clone)]
pub enum DatasheetError {
    #[error("pdftotext could not be started: {0}")]
    Environment(String),
    #[error("invalid datasheet request: {0}")]
    InvalidRequest(String),
    #[error("datasheet extraction failed: {0}")]
    Extraction(String),
    #[error("datasheet I/O failed: {0}")]
    Io(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasheetEnvironment {
    pub executable: PathBuf,
    pub version: String,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasheetText {
    pub tool: String,
    pub version: String,
    pub path: PathBuf,
    /// Extracted text after truncation to the requested character limit.
    pub text: String,
    pub extracted_chars: usize,
    pub truncated: bool,
    pub elapsed_seconds: f64,
    pub warnings: Vec<String>,
}

/// Probe the installed `pdftotext` CLI through its version output.
pub fn pdftotext_environment() -> Result<DatasheetEnvironment, DatasheetError> {
    let candidate =
        resolve_tool("pdftotext", Some(EXECUTABLE_ENV)).map_err(DatasheetError::Environment)?;
    let output = Command::new(&candidate)
        .arg("-v")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            DatasheetError::Environment(format!("could not run `{}`: {error}", candidate.display()))
        })?;
    if !output.status.success() {
        return Err(DatasheetError::Environment(format!(
            "`{} -v` exited with {}",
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
                .strip_prefix("pdftotext version ")
                .and_then(|rest| rest.split_whitespace().next())
                .map(|version| format!("pdftotext {version}"))
        })
        .unwrap_or_else(|| "pdftotext (version unknown)".to_owned());
    Ok(DatasheetEnvironment {
        executable: candidate,
        version,
        available: true,
    })
}

/// Extract selectable text from a local PDF up to `max_chars` Unicode scalars.
///
/// The output is a user-reference excerpt. Page layout is approximated with
/// `pdftotext -layout`; scanned/image-only PDFs return empty text with a
/// warning rather than OCR.
pub fn extract_pdf_text(path: &Path, max_chars: usize) -> Result<DatasheetText, DatasheetError> {
    if max_chars == 0 {
        return Err(DatasheetError::InvalidRequest(
            "max_chars must be greater than zero".to_owned(),
        ));
    }
    if !path.is_file() {
        return Err(DatasheetError::InvalidRequest(format!(
            "datasheet file does not exist or is not a regular file: `{}`",
            path.display()
        )));
    }
    let environment = pdftotext_environment()?;
    let started = Instant::now();
    let output = Command::new(&environment.executable)
        .args(["-layout", "-enc", "UTF-8", "-nopgbrk"])
        .arg(path)
        .arg("-")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            DatasheetError::Environment(format!(
                "could not run `{}`: {error}",
                environment.executable.display()
            ))
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(DatasheetError::Extraction(format!(
            "`{}` exited with {}: {}",
            environment.executable.display(),
            output.status,
            stderr.trim()
        )));
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let extracted_chars = normalized.chars().count();
    let mut warnings = Vec::new();
    let text = if extracted_chars > max_chars {
        warnings.push(format!(
            "Datasheet text was truncated from {extracted_chars} to {max_chars} characters."
        ));
        normalized.chars().take(max_chars).collect()
    } else {
        normalized
    };
    if text.trim().is_empty() {
        warnings.push(
            "pdftotext returned no selectable text; the PDF may be image-only/scanned and OCR is not implemented."
                .to_owned(),
        );
    }
    Ok(DatasheetText {
        tool: "pdftotext".to_owned(),
        version: environment.version,
        path: path.to_path_buf(),
        text,
        extracted_chars,
        truncated: extracted_chars > max_chars,
        elapsed_seconds: started.elapsed().as_secs_f64(),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_pdf() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/datasheet_sample.pdf")
    }

    #[test]
    fn probes_the_installed_pdftotext_version() {
        let Ok(environment) = pdftotext_environment() else {
            return;
        };
        assert!(environment.available);
        assert!(environment.version.starts_with("pdftotext"));
    }

    #[test]
    fn rejects_a_missing_pdf() {
        let path = std::env::temp_dir().join("circuitscope_missing_datasheet.pdf");
        let error = extract_pdf_text(&path, 1000).unwrap_err();
        assert!(matches!(error, DatasheetError::InvalidRequest(_)));
    }

    #[test]
    fn extracts_selectable_text_from_a_pdf() {
        if pdftotext_environment().is_err() {
            return;
        }
        let result = extract_pdf_text(&fixture_pdf(), 100_000).unwrap();
        assert!(result.text.contains("SGP40 Test Datasheet"));
        assert!(result.text.contains("Supply voltage: 3.3 V"));
        assert!(!result.truncated);
        assert!(result.extracted_chars >= result.text.chars().count());
    }

    #[test]
    fn truncates_extracted_text_at_a_character_boundary() {
        if pdftotext_environment().is_err() {
            return;
        }
        let result = extract_pdf_text(&fixture_pdf(), 10).unwrap();
        assert!(result.truncated);
        assert_eq!(result.text.chars().count(), 10);
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("truncated"))
        );
    }
}
