//! CSV ingestion.

use rustclinica_core::{Column, Dataset, Error, Result};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};

const SOURCE: &str = include_str!("ingest.rs");

/// Options controlling CSV import.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IngestOptions {
    /// Cell values treated as explicitly missing (compared after trimming whitespace).
    pub missing_tokens: Vec<String>,
    pub delimiter: char,
}

impl Default for IngestOptions {
    fn default() -> Self {
        Self {
            missing_tokens: ["", "NA", "N/A", "NaN", "NULL", "null", "?", "."]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            delimiter: ',',
        }
    }
}

/// Parse CSV text into a [`Dataset`] (Layer 1: original observations) plus its GlassBox record.
///
/// A column is numeric when every non-missing cell parses as a finite `f64`;
/// otherwise it is categorical. Source values are never altered except that
/// configured missing tokens become explicit missing values.
pub fn read_csv(text: &str, opts: &IngestOptions) -> Result<(Dataset, StepRecord)> {
    let step = StepBuilder::begin("ingest", "ingestion", "Import CSV dataset")
        .purpose("Load the original observations exactly as supplied, recording how each column was typed and which tokens were read as missing.")
        .method("Each cell is trimmed; cells equal to a configured missing token become explicit missing values. A column is numeric if every non-missing cell parses as a finite IEEE-754 double, otherwise categorical.")
        .implementation(Implementation::new("rustclinica_data::ingest::infer_columns", "crates/rustclinica-data/src/ingest.rs", SOURCE))
        .parameters(serde_json::to_value(opts).unwrap_or_default())
        .input(0, 0, &format!("{} bytes of CSV text", text.len()));
    let mut step = step;
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(opts.delimiter as u8)
        .has_headers(true)
        .flexible(false)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = rdr
        .headers()
        .map_err(|e| Error::Ingestion(e.to_string()))?
        .iter()
        .map(|h| h.trim().to_string())
        .collect();
    if headers.is_empty() || headers.iter().any(|h| h.is_empty()) {
        return Err(Error::Ingestion(
            "header row is missing or has an empty column name".into(),
        ));
    }
    let mut raw: Vec<Vec<Option<String>>> = vec![Vec::new(); headers.len()];
    let mut row_ids = Vec::new();
    for (i, rec) in rdr.records().enumerate() {
        let rec = rec.map_err(|e| Error::Ingestion(format!("row {}: {e}", i + 1)))?;
        for (j, cell) in rec.iter().enumerate() {
            let t = cell.trim();
            raw[j].push(if opts.missing_tokens.iter().any(|m| m == t) {
                None
            } else {
                Some(t.to_string())
            });
        }
        row_ids.push(i + 1);
    }
    if row_ids.is_empty() {
        return Err(Error::Ingestion("dataset has no data rows".into()));
    }
    let columns = infer_columns(raw);
    let types: serde_json::Map<String, serde_json::Value> = headers
        .iter()
        .zip(&columns)
        .map(|(h, c)| {
            (
                h.clone(),
                serde_json::to_value(c.kind()).unwrap_or_default(),
            )
        })
        .collect();
    let missing: usize = columns.iter().map(|c| c.missing_count()).sum();
    if missing > 0 {
        step.warn(format!("{missing} cells were empty or matched a missing-value token and are recorded as missing."));
    }
    step.artifacts(serde_json::json!({ "inferred_types": types, "missing_cells": missing }));
    let ds = Dataset::new(headers, columns, row_ids)?;
    step.output(ds.n_rows(), ds.n_cols(), "Original dataset (Layer 1)");
    Ok((ds, step.finish()))
}

// @glassbox:begin infer_columns
fn infer_columns(raw: Vec<Vec<Option<String>>>) -> Vec<Column> {
    raw.into_iter()
        .map(|cells| {
            let parsed: Vec<Option<Option<f64>>> = cells
                .iter()
                .map(|c| match c {
                    None => Some(None),
                    Some(s) => s.parse::<f64>().ok().filter(|x| x.is_finite()).map(Some),
                })
                .collect();
            if parsed.iter().all(|p| p.is_some()) {
                Column::Numeric(parsed.into_iter().map(|p| p.unwrap()).collect())
            } else {
                Column::Categorical(cells)
            }
        })
        .collect()
}
// @glassbox:end infer_columns

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_core::{ColumnKind, Value};

    #[test]
    fn infers_types_and_missing() {
        let (d, step) = read_csv("age,sex\n50,F\nNA,M\n61,\n", &IngestOptions::default()).unwrap();
        assert_eq!(d.column("age").unwrap().kind(), ColumnKind::Numeric);
        assert_eq!(d.column("sex").unwrap().kind(), ColumnKind::Categorical);
        assert_eq!(d.column("age").unwrap().value(1), Value::Missing);
        assert_eq!(d.column("sex").unwrap().value(2), Value::Missing);
        assert_eq!(d.row_ids(), &[1, 2, 3]);
        assert!(step.implementation[0].source.contains("fn infer_columns"));
    }

    #[test]
    fn mixed_column_is_categorical() {
        let (d, _) = read_csv("x\n1\nabc\n", &IngestOptions::default()).unwrap();
        assert_eq!(d.column("x").unwrap().kind(), ColumnKind::Categorical);
    }

    #[test]
    fn ragged_rows_are_an_error() {
        assert!(read_csv("a,b\n1,2\n3\n", &IngestOptions::default()).is_err());
    }

    #[test]
    fn empty_is_an_error() {
        assert!(read_csv("a,b\n", &IngestOptions::default()).is_err());
    }
}
