//! Explicit, recorded data cleaning (Layer 1 → Layer 2).

use crate::assess::{check_plausibility, find_duplicates};
use crate::rules::PlausibilityRule;
use rustclinica_core::{Column, Dataset, Result, Value};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord, ValueChange};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const SOURCE: &str = include_str!("clean.rs");

/// What to do with a value that violates a plausibility rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImplausibleAction {
    /// Replace the value with an explicit missing value (it can then be imputed).
    SetMissing,
    /// Exclude the whole row.
    ExcludeRow,
    /// Keep the value unchanged (the assessment still reports it).
    Keep,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CleaningConfig {
    pub drop_duplicates: bool,
    pub ignore_for_duplicates: Vec<String>,
    pub plausibility_rules: Vec<PlausibilityRule>,
    pub implausible_action: ImplausibleAction,
    /// Rows with a missing value in this column are excluded (an outcome cannot be imputed).
    pub require_present: Vec<String>,
}

/// Apply the configured cleaning. Returns a new dataset; the input is untouched.
pub fn clean(d: &Dataset, cfg: &CleaningConfig) -> Result<(Dataset, StepRecord)> {
    let mut step = StepBuilder::begin("clean", "cleaning", "Clean dataset by explicit rules")
        .purpose("Remove exact duplicate records, handle physiologically implausible values and exclude rows without an outcome, recording every change and exclusion.")
        .method("Rows are processed in source order. Duplicate rows (identical on all non-identifier columns) after the first occurrence are excluded. Values violating a plausibility rule are set to missing, cause row exclusion, or are kept, as configured. Rows missing a required column are excluded.")
        .implementation(Implementation::new("rustclinica_quality::clean::apply_cleaning", "crates/rustclinica-quality/src/clean.rs", SOURCE))
        .parameters(serde_json::to_value(cfg).unwrap_or_default())
        .input(d.n_rows(), d.n_cols(), "Original dataset (Layer 1)")
        .limitation("Setting implausible values to missing assumes they are errors; true extreme values would be lost. Review the list of changes.");
    let out = apply_cleaning(d, cfg, &mut step)?;
    step.artifacts(serde_json::json!({ "rows_in": d.n_rows(), "rows_out": out.n_rows(), "rows_excluded": d.n_rows() - out.n_rows() }));
    step.output(out.n_rows(), out.n_cols(), "Cleaned dataset (Layer 2)");
    Ok((out, step.finish()))
}

// @glassbox:begin apply_cleaning
#[allow(clippy::needless_range_loop)]
fn apply_cleaning(d: &Dataset, cfg: &CleaningConfig, step: &mut StepBuilder) -> Result<Dataset> {
    let mut excluded = vec![false; d.n_rows()];
    if cfg.drop_duplicates {
        for (i, first) in find_duplicates(d, &cfg.ignore_for_duplicates) {
            excluded[i] = true;
            step.exclude(
                d.row_ids()[i],
                format!("exact duplicate of source row {}", d.row_ids()[first]),
            );
        }
    }
    let mut work = d.clone();
    for rule in &cfg.plausibility_rules {
        let bad_ids: HashSet<usize> = check_plausibility(d, rule)?.into_iter().collect();
        if bad_ids.is_empty() || cfg.implausible_action == ImplausibleAction::Keep {
            continue;
        }
        let j = d.index_of(&rule.column)?;
        let mut values = work.columns()[j].as_numeric().unwrap_or_default().to_vec();
        for (i, rid) in d.row_ids().iter().enumerate() {
            if !bad_ids.contains(rid) || excluded[i] {
                continue;
            }
            let reason = format!(
                "{} outside plausible range [{}, {}] {}",
                rule.column, rule.min, rule.max, rule.unit
            );
            match cfg.implausible_action {
                ImplausibleAction::ExcludeRow => {
                    excluded[i] = true;
                    step.exclude(*rid, reason);
                }
                ImplausibleAction::SetMissing => {
                    step.change(ValueChange {
                        row_id: *rid,
                        column: rule.column.clone(),
                        original: Value::Number(values[i].unwrap_or(f64::NAN)),
                        new: Value::Missing,
                        reason,
                    });
                    values[i] = None;
                }
                ImplausibleAction::Keep => {}
            }
        }
        work = work.with_column(&rule.column, Column::Numeric(values))?;
    }
    for col in &cfg.require_present {
        let c = work.column(col)?;
        for i in 0..work.n_rows() {
            if !excluded[i] && c.is_missing(i) {
                excluded[i] = true;
                step.exclude(
                    work.row_ids()[i],
                    format!("required column '{col}' is missing"),
                );
            }
        }
    }
    let keep: Vec<usize> = (0..work.n_rows()).filter(|&i| !excluded[i]).collect();
    Ok(work.take_rows(&keep))
}
// @glassbox:end apply_cleaning

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_data::{read_csv, IngestOptions};

    fn cfg(action: ImplausibleAction) -> CleaningConfig {
        CleaningConfig {
            drop_duplicates: true,
            ignore_for_duplicates: vec!["id".into()],
            plausibility_rules: vec![PlausibilityRule {
                column: "age".into(),
                min: 0.0,
                max: 120.0,
                unit: "y".into(),
                rationale: String::new(),
            }],
            implausible_action: action,
            require_present: vec!["y".into()],
        }
    }

    fn data() -> Dataset {
        read_csv(
            "id,age,y\n1,50,1\n2,50,1\n3,200,0\n4,40,\n5,30,0\n",
            &IngestOptions::default(),
        )
        .unwrap()
        .0
    }

    #[test]
    fn set_missing_records_changes() {
        let (out, step) = clean(&data(), &cfg(ImplausibleAction::SetMissing)).unwrap();
        assert_eq!(out.row_ids(), &[1, 3, 5]);
        assert_eq!(out.column("age").unwrap().value(1), Value::Missing);
        assert_eq!(step.value_changes.len(), 1);
        assert_eq!(step.value_changes[0].original, Value::Number(200.0));
        assert_eq!(step.excluded_rows.len(), 2);
    }

    #[test]
    fn exclude_row_action() {
        let (out, step) = clean(&data(), &cfg(ImplausibleAction::ExcludeRow)).unwrap();
        assert_eq!(out.row_ids(), &[1, 5]);
        assert_eq!(step.excluded_rows.len(), 3);
        assert!(step.value_changes.is_empty());
    }

    #[test]
    fn input_untouched() {
        let d = data();
        let before = d.clone();
        let _ = clean(&d, &cfg(ImplausibleAction::SetMissing)).unwrap();
        assert_eq!(d, before);
    }
}
