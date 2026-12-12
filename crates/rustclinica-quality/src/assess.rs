//! Read-only data-quality assessment.

use crate::rules::PlausibilityRule;
use rustclinica_core::{Column, Dataset, Value};
use rustclinica_data::stats::{present_sorted, quantile_sorted};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const SOURCE: &str = include_str!("assess.rs");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// One data-quality finding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub check: String,
    pub severity: Severity,
    pub column: Option<String>,
    pub message: String,
    /// Original row ids affected (capped at 200; `affected_count` is exact).
    pub rows: Vec<usize>,
    pub affected_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityReport {
    pub rows: usize,
    pub columns: usize,
    pub issues: Vec<Issue>,
    pub score: f64,
}

fn issue(
    check: &str,
    severity: Severity,
    column: Option<&str>,
    message: String,
    rows: Vec<usize>,
) -> Issue {
    let affected_count = rows.len();
    Issue {
        check: check.into(),
        severity,
        column: column.map(String::from),
        message,
        rows: rows.into_iter().take(200).collect(),
        affected_count,
    }
}

/// Assess data quality. Never modifies `d`.
///
/// `ignore_for_duplicates` lists columns (typically record identifiers) left out
/// when comparing rows for duplication.
pub fn assess(
    d: &Dataset,
    rules: &[PlausibilityRule],
    ignore_for_duplicates: &[String],
) -> (QualityReport, StepRecord) {
    let mut step = StepBuilder::begin("quality", "quality", "Assess data quality")
        .purpose("Detect missing data, duplicate records, physiologically implausible values and statistical outliers before any modelling. Assessment only: no data is changed here.")
        .method("Missingness: count of explicit missing cells per column. Duplicates: rows identical on all non-identifier columns (first occurrence kept as reference). Plausibility: value < min or value > max of a configured rule. Outliers: Tukey's fences, value < Q1 − 3·IQR or > Q3 + 3·IQR (\"far out\" values; flagged, not removed).")
        .implementation(Implementation::new("rustclinica_quality::assess::find_duplicates", "crates/rustclinica-quality/src/assess.rs", SOURCE))
        .implementation(Implementation::new("rustclinica_quality::assess::check_plausibility", "crates/rustclinica-quality/src/assess.rs", SOURCE))
        .implementation(Implementation::new("rustclinica_quality::assess::tukey_far_out", "crates/rustclinica-quality/src/assess.rs", SOURCE))
        .parameters(serde_json::json!({ "plausibility_rules": rules, "ignore_for_duplicates": ignore_for_duplicates, "tukey_k": 3.0 }))
        .input(d.n_rows(), d.n_cols(), "Original dataset")
        .limitation("Plausibility rules are configurable heuristics; a value inside the bounds can still be wrong.")
        .limitation("Tukey outliers are statistical flags, not errors: extreme values can be clinically real.");
    let mut issues = vec![];
    for (name, col) in d.names().iter().zip(d.columns()) {
        let miss: Vec<usize> = (0..col.len())
            .filter(|&i| col.is_missing(i))
            .map(|i| d.row_ids()[i])
            .collect();
        if !miss.is_empty() {
            let pct = 100.0 * miss.len() as f64 / d.n_rows() as f64;
            let sev = if pct > 30.0 {
                Severity::Error
            } else if pct > 5.0 {
                Severity::Warning
            } else {
                Severity::Info
            };
            issues.push(issue(
                "missingness",
                sev,
                Some(name),
                format!("{} missing values ({pct:.1}%)", miss.len()),
                miss,
            ));
        }
        if let Column::Numeric(v) = col {
            if let Some(rows) = tukey_far_out(v, 3.0) {
                if !rows.is_empty() {
                    let ids: Vec<usize> = rows.iter().map(|&i| d.row_ids()[i]).collect();
                    issues.push(issue(
                        "outlier",
                        Severity::Info,
                        Some(name),
                        format!("{} far-out values beyond Tukey fences (k = 3)", ids.len()),
                        ids,
                    ));
                }
            }
        }
        let present: Vec<Value> = (0..col.len())
            .map(|i| col.value(i))
            .filter(|v| *v != Value::Missing)
            .collect();
        if !present.is_empty() && present.iter().all(|v| *v == present[0]) {
            issues.push(issue(
                "constant",
                Severity::Warning,
                Some(name),
                "column has a single distinct value and carries no information".into(),
                vec![],
            ));
        }
    }
    for rule in rules {
        match check_plausibility(d, rule) {
            Ok(rows) if !rows.is_empty() => {
                issues.push(issue(
                    "plausibility",
                    Severity::Error,
                    Some(&rule.column),
                    format!(
                        "{} values outside plausible range [{}, {}] {}",
                        rows.len(),
                        rule.min,
                        rule.max,
                        rule.unit
                    ),
                    rows,
                ));
            }
            Ok(_) => {}
            Err(e) => step.warn(format!("rule for '{}' skipped: {e}", rule.column)),
        }
    }
    let dups = find_duplicates(d, ignore_for_duplicates);
    if !dups.is_empty() {
        let ids: Vec<usize> = dups.iter().map(|(i, _)| d.row_ids()[*i]).collect();
        issues.push(issue(
            "duplicates",
            Severity::Warning,
            None,
            format!("{} rows duplicate an earlier row", ids.len()),
            ids,
        ));
    }
    let penalty: f64 = issues
        .iter()
        .map(|i| match i.severity {
            Severity::Error => 10.0,
            Severity::Warning => 4.0,
            Severity::Info => 1.0,
        })
        .sum();
    let report = QualityReport {
        rows: d.n_rows(),
        columns: d.n_cols(),
        issues,
        score: (100.0 - penalty).max(0.0),
    };
    step.artifacts(
        serde_json::json!({ "issue_count": report.issues.len(), "score": report.score }),
    );
    step.output(d.n_rows(), d.n_cols(), "Unchanged dataset + quality report");
    (report, step.finish())
}

// @glassbox:begin find_duplicates
/// Returns (duplicate row position, position of the earlier identical row).
pub fn find_duplicates(d: &Dataset, ignore: &[String]) -> Vec<(usize, usize)> {
    let keep: Vec<usize> = (0..d.n_cols())
        .filter(|&j| !ignore.contains(&d.names()[j]))
        .collect();
    let mut first_seen: HashMap<String, usize> = HashMap::new();
    let mut dups = vec![];
    for i in 0..d.n_rows() {
        let key = keep
            .iter()
            .map(|&j| format!("{:?}", d.columns()[j].value(i)))
            .collect::<Vec<_>>()
            .join("\u{1f}");
        match first_seen.get(&key) {
            Some(&first) => dups.push((i, first)),
            None => {
                first_seen.insert(key, i);
            }
        }
    }
    dups
}
// @glassbox:end find_duplicates

// @glassbox:begin check_plausibility
/// Original row ids whose value lies outside `[rule.min, rule.max]`.
pub fn check_plausibility(
    d: &Dataset,
    rule: &PlausibilityRule,
) -> rustclinica_core::Result<Vec<usize>> {
    let col = d.column(&rule.column)?;
    let v = col.as_numeric().ok_or_else(|| {
        rustclinica_core::Error::Config(format!("'{}' is not numeric", rule.column))
    })?;
    Ok(v.iter()
        .enumerate()
        .filter(|(_, x)| matches!(x, Some(x) if *x < rule.min || *x > rule.max))
        .map(|(i, _)| d.row_ids()[i])
        .collect())
}
// @glassbox:end check_plausibility

// @glassbox:begin tukey_far_out
/// Positions of values outside [Q1 − k·IQR, Q3 + k·IQR]. `None` with < 4 values.
pub fn tukey_far_out(v: &[Option<f64>], k: f64) -> Option<Vec<usize>> {
    let s = present_sorted(v);
    if s.len() < 4 {
        return None;
    }
    let q1 = quantile_sorted(&s, 0.25)?;
    let q3 = quantile_sorted(&s, 0.75)?;
    let iqr = q3 - q1;
    let (lo, hi) = (q1 - k * iqr, q3 + k * iqr);
    Some(
        v.iter()
            .enumerate()
            .filter(|(_, x)| matches!(x, Some(x) if *x < lo || *x > hi))
            .map(|(i, _)| i)
            .collect(),
    )
}
// @glassbox:end tukey_far_out

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_data::{read_csv, IngestOptions};

    fn data() -> Dataset {
        read_csv(
            "id,age,hr\n1,50,80\n2,50,80\n3,200,70\n4,40,\n5,41,72\n6,42,74\n",
            &IngestOptions::default(),
        )
        .unwrap()
        .0
    }

    #[test]
    fn finds_duplicates_ignoring_id() {
        let d = data();
        assert_eq!(find_duplicates(&d, &["id".into()]), vec![(1, 0)]);
        assert!(find_duplicates(&d, &[]).is_empty());
    }

    #[test]
    fn plausibility_reports_original_row_ids() {
        let d = data();
        let r = PlausibilityRule {
            column: "age".into(),
            min: 0.0,
            max: 120.0,
            unit: "y".into(),
            rationale: String::new(),
        };
        assert_eq!(check_plausibility(&d, &r).unwrap(), vec![3]);
    }

    #[test]
    fn assess_does_not_modify() {
        let d = data();
        let before = d.clone();
        let rules = crate::default_rules_for(&d);
        let (rep, step) = assess(&d, &rules, &["id".into()]);
        assert_eq!(d, before);
        assert!(rep.issues.iter().any(|i| i.check == "plausibility"));
        assert!(rep.issues.iter().any(|i| i.check == "missingness"));
        assert!(rep.issues.iter().any(|i| i.check == "duplicates"));
        assert!(step
            .implementation
            .iter()
            .all(|i| !i.source.contains("not found")));
    }

    #[test]
    fn tukey_flags_extreme() {
        let v: Vec<Option<f64>> = [1.0, 2.0, 2.0, 3.0, 2.5, 100.0]
            .iter()
            .map(|x| Some(*x))
            .collect();
        assert_eq!(tukey_far_out(&v, 3.0).unwrap(), vec![5]);
    }
}
