//! LTspice text/CSV waveform import and time-window metrics.
//!
//! LTspice can export plot data as delimited text. This parser reads the
//! exported numeric columns, finds the time axis and exposes average/RMS
//! quantities. It does not implement a SPICE simulator or parse binary `.raw`
//! files.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::PowerError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveformSignal {
    pub name: String,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LtspiceWaveform {
    pub path: PathBuf,
    pub time_s: Vec<f64>,
    pub signals: Vec<WaveformSignal>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalMetrics {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub rms: f64,
    pub duration_s: f64,
    pub samples: usize,
}

impl LtspiceWaveform {
    pub fn time_range(&self) -> Option<(f64, f64)> {
        Some((*self.time_s.first()?, *self.time_s.last()?))
    }

    pub fn signal(&self, index: usize) -> Option<&WaveformSignal> {
        self.signals.get(index)
    }

    pub fn signal_metrics(&self, index: usize) -> Option<SignalMetrics> {
        let signal = self.signals.get(index)?;
        let duration = self.duration()?;
        let mean = average(self, &signal.values, false)?;
        let rms = average(self, &signal.values, true)?.sqrt();
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for value in &signal.values {
            min = min.min(*value);
            max = max.max(*value);
        }
        Some(SignalMetrics {
            min,
            max,
            mean,
            rms,
            duration_s: duration,
            samples: signal.values.len(),
        })
    }

    /// Signed average of `v(t) * i(t)` using trapezoidal integration over the
    /// imported time window. A negative result means the voltage/current sign
    /// convention is reversed for a dissipating device.
    pub fn average_power(
        &self,
        voltage_index: usize,
        current_index: usize,
    ) -> Result<f64, PowerError> {
        if voltage_index == current_index {
            return Err(PowerError::Waveform(
                "voltage and current must be different signals".to_owned(),
            ));
        }
        let voltage = self.signals.get(voltage_index).ok_or_else(|| {
            PowerError::Waveform("voltage signal index is out of range".to_owned())
        })?;
        let current = self.signals.get(current_index).ok_or_else(|| {
            PowerError::Waveform("current signal index is out of range".to_owned())
        })?;
        let duration = self.duration().ok_or_else(|| {
            PowerError::Waveform("waveform time window has zero duration".to_owned())
        })?;
        if voltage.values.len() != self.time_s.len() || current.values.len() != self.time_s.len() {
            return Err(PowerError::Waveform(
                "signal lengths do not match the time axis".to_owned(),
            ));
        }
        let mut energy = 0.0;
        for index in 1..self.time_s.len() {
            let dt = self.time_s[index] - self.time_s[index - 1];
            let before = voltage.values[index - 1] * current.values[index - 1];
            let after = voltage.values[index] * current.values[index];
            energy += 0.5 * (before + after) * dt;
        }
        Ok(energy / duration)
    }

    fn duration(&self) -> Option<f64> {
        let start = *self.time_s.first()?;
        let end = *self.time_s.last()?;
        let duration = end - start;
        (duration > 0.0).then_some(duration)
    }
}

fn average(waveform: &LtspiceWaveform, values: &[f64], squared: bool) -> Option<f64> {
    let duration = waveform.duration()?;
    if values.len() != waveform.time_s.len() {
        return None;
    }
    let mut integral = 0.0;
    for index in 1..waveform.time_s.len() {
        let dt = waveform.time_s[index] - waveform.time_s[index - 1];
        let before = if squared {
            values[index - 1].powi(2)
        } else {
            values[index - 1]
        };
        let after = if squared {
            values[index].powi(2)
        } else {
            values[index]
        };
        integral += 0.5 * (before + after) * dt;
    }
    Some(integral / duration)
}

/// Import an LTspice text export or CSV. The first non-empty row must be a
/// signal-name header and one column must be the time axis.
pub fn import_ltspice_csv(path: impl AsRef<Path>) -> Result<LtspiceWaveform, PowerError> {
    let path = path.as_ref();
    let content = fs::read_to_string(path).map_err(|error| {
        PowerError::Waveform(format!("cannot read `{}`: {error}", path.display()))
    })?;
    import_ltspice_text(path, &content)
}

fn import_ltspice_text(path: &Path, content: &str) -> Result<LtspiceWaveform, PowerError> {
    let delimiter = detect_delimiter(content, path);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::All)
        .delimiter(delimiter)
        .from_reader(content.as_bytes());
    let mut header: Option<Vec<String>> = None;
    let mut time_index = None;
    let mut signal_indices: Vec<(usize, String)> = Vec::new();
    let mut time_s = Vec::new();
    let mut signal_values: Vec<Vec<f64>> = Vec::new();
    let mut warnings = Vec::new();
    let mut data_rows = 0usize;

    for record in reader.records() {
        let record =
            record.map_err(|error| PowerError::Waveform(format!("CSV parse error: {error}")))?;
        let row: Vec<String> = record.iter().map(|value| value.trim().to_owned()).collect();
        if row.iter().all(|value| value.is_empty()) {
            continue;
        }
        if header.is_none() {
            let columns = row;
            let found_time = columns
                .iter()
                .position(|name| is_time_header(name))
                .ok_or_else(|| {
                    PowerError::Waveform("no time column was found in the header".to_owned())
                })?;
            time_index = Some(found_time);
            for (index, name) in columns.iter().enumerate() {
                if index != found_time && !name.is_empty() {
                    signal_indices.push((index, name.clone()));
                }
            }
            if signal_indices.is_empty() {
                return Err(PowerError::Waveform(
                    "the file has a time column but no signal columns".to_owned(),
                ));
            }
            signal_values = vec![Vec::new(); signal_indices.len()];
            header = Some(columns);
            continue;
        }
        let Some(time_index) = time_index else {
            return Err(PowerError::Waveform(
                "internal error: missing time column".to_owned(),
            ));
        };
        let required_length = signal_indices
            .iter()
            .map(|(index, _)| *index)
            .chain(std::iter::once(time_index))
            .max()
            .unwrap_or(0)
            + 1;
        if row.len() < required_length {
            warnings.push(format!(
                "data row {} has {} columns but the header describes {required_length}; row skipped",
                data_rows + 2,
                row.len()
            ));
            data_rows += 1;
            continue;
        }
        let time = match parse_finite(&row[time_index]) {
            Some(value) => value,
            None => {
                warnings.push(format!(
                    "data row {} has an invalid time value `{}`; row skipped",
                    data_rows + 2,
                    row[time_index]
                ));
                data_rows += 1;
                continue;
            }
        };
        let mut parsed = Vec::with_capacity(signal_indices.len());
        let mut valid = true;
        for (index, name) in &signal_indices {
            match parse_finite(&row[*index]) {
                Some(value) => parsed.push(value),
                None => {
                    warnings.push(format!(
                        "data row {} has an invalid value for `{name}`; row skipped",
                        data_rows + 2
                    ));
                    valid = false;
                    break;
                }
            }
        }
        data_rows += 1;
        if !valid {
            continue;
        }
        if let Some(previous) = time_s.last()
            && time <= *previous
        {
            return Err(PowerError::Waveform(format!(
                "time is not strictly increasing at data row {} ({time} follows {previous})",
                data_rows + 1
            )));
        }
        time_s.push(time);
        for (values, value) in signal_values.iter_mut().zip(parsed) {
            values.push(value);
        }
    }

    if header.is_none() {
        return Err(PowerError::Waveform(
            "file contains no header row".to_owned(),
        ));
    }
    if time_s.len() < 2 {
        return Err(PowerError::Waveform(
            "waveform needs at least two valid data samples".to_owned(),
        ));
    }
    Ok(LtspiceWaveform {
        path: path.to_path_buf(),
        time_s,
        signals: signal_indices
            .into_iter()
            .zip(signal_values)
            .map(|((_, name), values)| WaveformSignal { name, values })
            .collect(),
        warnings,
    })
}

fn parse_finite(value: &str) -> Option<f64> {
    let value = value.trim().parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn is_time_header(value: &str) -> bool {
    let normalized = normalize(value);
    normalized == "time"
        || normalized.starts_with("time ")
        || normalized == "t"
        || normalized.starts_with("t ")
}

fn normalize(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn detect_delimiter(content: &str, path: &Path) -> u8 {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension == "tsv" {
        return b'\t';
    }
    let first = content
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    let candidates = [
        (b'\t', first.matches('\t').count()),
        (b';', first.matches(';').count()),
        (b',', first.matches(',').count()),
    ];
    candidates
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .filter(|(_, count)| *count > 0)
        .map(|(delimiter, _)| delimiter)
        .unwrap_or(b',')
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn import_text(text: &str) -> Result<LtspiceWaveform, PowerError> {
        import_ltspice_text(Path::new("export.csv"), text)
    }

    #[test]
    fn imports_time_domain_csv_and_calculates_power() {
        let waveform = import_text("time,V, I\n0,0,0\n1,1,2\n2,2,4\n").unwrap();
        assert_eq!(waveform.time_s, vec![0.0, 1.0, 2.0]);
        assert_eq!(waveform.signals[0].name, "V");
        assert_eq!(waveform.signals[1].name, "I");
        let power = waveform.average_power(0, 1).unwrap();
        assert!((power - 3.0).abs() < 1.0e-9);
        let metrics = waveform.signal_metrics(1).unwrap();
        assert!((metrics.rms - 2.449489742783178).abs() < 1.0e-9);
        assert!((metrics.mean - 2.0).abs() < 1.0e-9);
    }

    #[test]
    fn rejects_missing_time_or_non_monotonic_time() {
        assert!(matches!(
            import_text("sample,V\n0,1\n1,2\n"),
            Err(PowerError::Waveform(_))
        ));
        assert!(matches!(
            import_text("time,V\n0,1\n0,2\n"),
            Err(PowerError::Waveform(message)) if message.contains("strictly increasing")
        ));
    }

    #[test]
    fn semicolon_separated_export_is_supported() {
        let waveform = import_text("time;I\n0;0\n1;1\n2;2\n").unwrap();
        assert_eq!(waveform.signals[0].values, vec![0.0, 1.0, 2.0]);
    }

    #[test]
    fn imported_file_round_trip() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "time,V,I").unwrap();
        writeln!(file, "0,0,0").unwrap();
        writeln!(file, "1,1,1").unwrap();
        writeln!(file, "2,2,2").unwrap();
        let waveform = import_ltspice_csv(file.path()).unwrap();
        assert_eq!(waveform.signals.len(), 2);
        assert!((waveform.average_power(0, 1).unwrap() - 1.5).abs() < 1.0e-9);
    }

    #[test]
    fn negative_power_is_preserved_for_sign_diagnostics() {
        let waveform = import_text("time,V,I\n0,1,-1\n1,1,-1\n").unwrap();
        assert!((waveform.average_power(0, 1).unwrap() + 1.0).abs() < 1.0e-9);
    }

    #[test]
    fn synthetic_demo_fixture_imports_and_yields_positive_loss() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ltspice_demo.csv");
        let waveform = import_ltspice_csv(path).unwrap();
        assert_eq!(waveform.signals.len(), 2);
        assert_eq!(waveform.signals[0].name, "Vds_Q1");
        assert!(waveform.average_power(0, 1).unwrap() > 0.0);
        assert!(waveform.warnings.is_empty());
    }
}
