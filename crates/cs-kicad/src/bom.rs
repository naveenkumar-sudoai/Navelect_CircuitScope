//! BOM import for CSV, TSV and spreadsheet files.
//!
//! The importer preserves the original columns and rows and separately exposes
//! the references parsed from the detected designator column. It is a raw
//! source layer; component matching and source precedence are handled by
//! `cs-analysis`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use calamine::{Data, Reader, open_workbook_auto};
use circuitscope_core::{BomData, BomRow, BomTable};

/// Import all discovered BOM files. Unsupported or malformed files become
/// warnings and never block board import.
pub fn import_boms(paths: &[PathBuf]) -> Option<BomData> {
    if paths.is_empty() {
        return None;
    }
    let mut data = BomData::default();
    for path in paths {
        let result = match path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "csv" | "tsv" | "txt" => import_delimited(path),
            "xlsx" | "xlsm" | "xls" | "ods" => import_spreadsheet(path),
            _ => Err(format!("`{}`: unsupported BOM file type", path.display())),
        };
        match result {
            Ok(table) => {
                for warning in &table.warnings {
                    data.warnings
                        .push(format!("`{}`: {warning}", path.display()));
                }
                data.tables.push(table);
            }
            Err(error) => data.warnings.push(format!("`{}`: {error}", path.display())),
        }
    }
    Some(data)
}

fn import_delimited(path: &Path) -> Result<BomTable, String> {
    let content = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let delimiter = detect_delimiter(&content, &extension);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(content.as_bytes());
    let mut rows = Vec::new();
    for result in reader.records() {
        let record = result.map_err(|error| error.to_string())?;
        let row: Vec<String> = record.iter().map(|value| value.trim().to_owned()).collect();
        if row.iter().any(|value| !value.is_empty()) {
            rows.push(row);
        }
    }
    build_table(path, None, rows)
}

fn import_spreadsheet(path: &Path) -> Result<BomTable, String> {
    let mut workbook = open_workbook_auto(path).map_err(|error| error.to_string())?;
    let sheets = workbook.sheet_names();
    if sheets.is_empty() {
        return Err("workbook contains no worksheets".to_owned());
    }
    let mut fallback = None;
    let mut errors = Vec::new();
    for sheet in sheets {
        let range = match workbook.worksheet_range(&sheet) {
            Ok(range) => range,
            Err(error) => {
                errors.push(format!("sheet `{sheet}`: {error}"));
                continue;
            }
        };
        let rows: Vec<Vec<String>> = range
            .rows()
            .map(|row| {
                row.iter()
                    .map(cell_text)
                    .map(|value| value.trim().to_owned())
                    .collect::<Vec<_>>()
            })
            .filter(|row| row.iter().any(|value| !value.is_empty()))
            .collect();
        if rows.is_empty() {
            continue;
        }
        let has_reference_header = rows
            .iter()
            .any(|row| row.iter().any(|value| is_reference_header(value)));
        let table = build_table(path, Some(sheet.clone()), rows)?;
        if has_reference_header {
            return Ok(table);
        }
        if fallback.is_none() {
            fallback = Some(table);
        }
    }
    if let Some(table) = fallback {
        return Ok(table);
    }
    if errors.is_empty() {
        Err("workbook contains no non-empty worksheets".to_owned())
    } else {
        Err(errors.join("; "))
    }
}

fn build_table(
    path: &Path,
    sheet: Option<String>,
    rows: Vec<Vec<String>>,
) -> Result<BomTable, String> {
    if rows.is_empty() {
        return Err("file contains no rows".to_owned());
    }
    let header_index = rows
        .iter()
        .position(|row| row.iter().any(|value| is_reference_header(value)))
        .unwrap_or(0);
    let columns: Vec<String> = rows[header_index].clone();
    let reference_index = columns.iter().position(|value| is_reference_header(value));
    let reference_field = reference_index.map(|index| columns[index].clone());
    let mut warnings = Vec::new();
    if reference_index.is_none() {
        warnings.push(
            "no designator/reference column was found; rows are preserved but cannot be matched to parts"
                .to_owned(),
        );
    }
    let mut table_rows = Vec::new();
    for (offset, row) in rows.iter().enumerate().skip(header_index + 1) {
        if row.iter().all(|value| value.trim().is_empty()) {
            continue;
        }
        let mut fields = BTreeMap::new();
        for (column_index, column) in columns.iter().enumerate() {
            let value = row
                .get(column_index)
                .map(String::as_str)
                .unwrap_or_default();
            if !value.is_empty() && !column.is_empty() {
                fields.insert(column.clone(), value.to_owned());
            }
        }
        let references = reference_index
            .and_then(|index| row.get(index))
            .map(|value| parse_references(value))
            .unwrap_or_default();
        table_rows.push(BomRow {
            line: offset + 1,
            references,
            fields,
        });
    }
    if table_rows.is_empty() {
        warnings.push("the table has a header but no data rows".to_owned());
    }
    Ok(BomTable {
        path: path.to_path_buf(),
        sheet,
        columns,
        reference_field,
        rows: table_rows,
        warnings,
    })
}

fn detect_delimiter(content: &str, extension: &str) -> u8 {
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

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        _ => cell.to_string(),
    }
}

fn normalize_header(value: &str) -> String {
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

fn is_reference_header(value: &str) -> bool {
    matches!(
        normalize_header(value).as_str(),
        "reference"
            | "references"
            | "ref"
            | "refs"
            | "refdes"
            | "designator"
            | "designators"
            | "designator s"
            | "reference designator"
            | "reference designators"
            | "part reference"
            | "component"
            | "components"
    )
}

/// Split a BOM designator cell and expand common ranges such as `R1-R3`.
pub fn parse_references(value: &str) -> Vec<String> {
    let mut references = Vec::new();
    for raw in value
        .split(|character: char| character == ',' || character == ';' || character.is_whitespace())
    {
        let token = raw.trim();
        if token.is_empty() || token.starts_with('#') {
            continue;
        }
        let expanded =
            expand_reference_token(token).unwrap_or_else(|| vec![token.to_ascii_uppercase()]);
        for reference in expanded {
            if !references.contains(&reference) {
                references.push(reference);
            }
        }
    }
    references
}

fn expand_reference_token(token: &str) -> Option<Vec<String>> {
    let normalized = token.replace(['–', '—'], "-").trim().to_owned();
    let (left, right) = normalized.split_once('-')?;
    let (left_prefix, left_number) = split_reference(left)?;
    let (right_prefix, right_number) = if let Some((prefix, number)) = split_reference(right) {
        (prefix.to_owned(), number)
    } else {
        (left_prefix.to_owned(), right.parse::<u32>().ok()?)
    };
    if left_prefix != right_prefix || right_number < left_number || right_number - left_number > 500
    {
        return None;
    }
    Some(
        (left_number..=right_number)
            .map(|number| format!("{left_prefix}{number}"))
            .collect(),
    )
}

fn split_reference(value: &str) -> Option<(&str, u32)> {
    let value = value.trim();
    let digits_start = value
        .char_indices()
        .rev()
        .take_while(|(_, character)| character.is_ascii_digit())
        .last()
        .map(|(index, _)| index)?;
    let prefix = value[..digits_start].trim();
    if prefix.is_empty() {
        return None;
    }
    let number = value[digits_start..].parse().ok()?;
    Some((prefix, number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_reference_lists_and_ranges() {
        assert_eq!(
            parse_references("R1, R2, C1-C3"),
            vec!["R1", "R2", "C1", "C2", "C3"]
        );
        assert_eq!(parse_references("L1-3"), vec!["L1", "L2", "L3"]);
        assert_eq!(parse_references("#PWR01, Q1"), vec!["Q1"]);
    }

    #[test]
    fn detects_common_reference_headers() {
        assert!(is_reference_header("Reference"));
        assert!(is_reference_header("Designator"));
        assert!(is_reference_header("Ref."));
        assert!(is_reference_header("Reference Designators"));
        assert!(!is_reference_header("Value"));
    }

    #[test]
    fn reads_xlsx_bom_and_its_first_matching_sheet() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/bom_demo.xlsx");
        let data = import_boms(&[path]).unwrap();
        assert_eq!(data.tables.len(), 1);
        let table = &data.tables[0];
        assert_eq!(table.sheet.as_deref(), Some("BOM"));
        assert_eq!(table.reference_field.as_deref(), Some("Reference"));
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].references, vec!["R1"]);
        assert_eq!(
            table.rows[0].fields.get("MPN").map(String::as_str),
            Some("RC0603FR-0710KL")
        );
        assert_eq!(table.rows[1].references, vec!["C1"]);
        assert!(table.warnings.is_empty());
    }

    #[test]
    fn reads_csv_bom_with_reference_ranges() {
        let mut file = tempfile::Builder::new().suffix(".csv").tempfile().unwrap();
        use std::io::Write;
        writeln!(file, "Designator,Value,MPN").unwrap();
        writeln!(file, "R1-R2,10k,RC0603").unwrap();
        let data = import_boms(&[file.path().to_path_buf()]).unwrap();
        let table = &data.tables[0];
        assert_eq!(table.reference_field.as_deref(), Some("Designator"));
        assert_eq!(table.rows[0].references, vec!["R1", "R2"]);
        assert_eq!(
            table.rows[0].fields.get("Value").map(String::as_str),
            Some("10k")
        );
    }
}
