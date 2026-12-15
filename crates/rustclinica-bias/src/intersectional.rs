//! Intersectional subgroup bias audit (ADR 0022): evaluate clinical model
//! discrimination, calibration, equalized odds, and disparate impact across
//! single sensitive axes and their pairwise intersections (for example,
//! `sex = F & age = >=70`).
//!
//! Intersectional screening catches hidden failures that cancel out in marginal
//! subgroup analyses. As with marginal fairness screening, flagged disparities
//! are prompts for clinical and data investigation rather than automated
//! pass/fail decisions.

use crate::MISSING_GROUP;
use rustclinica_core::{Column, Dataset};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_ml::evaluate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Source of this module, embedded for GlassBox provenance inspection.
pub const INTERSECTIONAL_SOURCE: &str = include_str!("intersectional.rs");

const FILE: &str = "crates/rustclinica-bias/src/intersectional.rs";

/// Performance and calibration metrics for one single-axis or intersectional stratum.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntersectionalStratum {
    /// Sensitive attribute axis names defining this stratum (1 for marginal, 2 for pairwise).
    pub axes: Vec<String>,
    /// Human-readable stratum label (e.g. `"sex=F & age=>=70"`).
    pub label: String,
    /// Number of patients in this stratum.
    pub n: usize,
    /// Number of positive outcome events (`y == 1.0`).
    pub events: usize,
    /// Observed event prevalence (`events / n`).
    pub prevalence: f64,
    /// Mean predicted probability in this stratum.
    pub mean_predicted: f64,
    /// Observed-to-expected event ratio (`events / sum(y_prob)`), when expected > 0.
    pub calibration_oe: Option<f64>,
    /// Area under the ROC curve in this stratum, when both classes are present.
    pub auroc: Option<f64>,
    /// Brier score (mean squared probability error) in this stratum.
    pub brier: f64,
    /// True positive rate (sensitivity) at the audit threshold, when events > 0.
    pub tpr: Option<f64>,
    /// False positive rate (`1 - specificity`) at the audit threshold, when non-events > 0.
    pub fpr: Option<f64>,
    /// Fraction of patients in this stratum flagged positive (`y_prob >= threshold`).
    pub selection_rate: f64,
}

/// Summary of an intersectional subgroup bias audit across sensitive attributes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntersectionalAudit {
    /// Classification threshold used for TPR, FPR, and selection rate.
    pub threshold: f64,
    /// Minimum stratum size required to enter disparity gap calculations.
    pub min_group_size: usize,
    /// Sensitive attribute columns actually present and audited.
    pub axes: Vec<String>,
    /// All single-axis and pairwise intersectional strata observed.
    pub strata: Vec<IntersectionalStratum>,
    /// Lowest AUROC across assessable strata (`n >= min_group_size`).
    pub worst_group_auroc: Option<f64>,
    /// Largest AUROC difference (`max - min`) across assessable strata.
    pub auroc_gap: Option<f64>,
    /// Equalized odds gap: `max(TPR gap, FPR gap)` across assessable strata.
    pub equalized_odds_gap: Option<f64>,
    /// Disparate impact ratio: `min(selection_rate) / max(selection_rate)` across assessable strata.
    pub disparate_impact_ratio: Option<f64>,
    /// Maximum absolute deviation of calibration O:E from `1.0` across assessable strata.
    pub max_calibration_oe_dev: Option<f64>,
    /// Advisory clinical and statistical fairness warnings.
    pub warnings: Vec<String>,
}

// @glassbox:begin compute_intersectional_audit
fn bin_numeric_column(name: &str, values: &[Option<f64>], row_indices: &[usize]) -> Vec<String> {
    let is_age = name.to_ascii_lowercase().contains("age");
    if is_age {
        return row_indices
            .iter()
            .map(|&idx| match values.get(idx).copied().flatten() {
                None => MISSING_GROUP.to_string(),
                Some(v) if v < 50.0 => "<50".to_string(),
                Some(v) if v < 70.0 => "50-69".to_string(),
                Some(_) => ">=70".to_string(),
            })
            .collect();
    }

    let mut finite: Vec<f64> = row_indices
        .iter()
        .filter_map(|&idx| values.get(idx).copied().flatten())
        .filter(|v| v.is_finite())
        .collect();
    finite.sort_by(|a, b| a.total_cmp(b));

    if finite.len() < 3 {
        return row_indices
            .iter()
            .map(|&idx| match values.get(idx).copied().flatten() {
                None => MISSING_GROUP.to_string(),
                Some(v) => format!("{v:.1}"),
            })
            .collect();
    }

    let q1 = finite[finite.len() / 3];
    let q2 = finite[(2 * finite.len()) / 3];
    let fmt = |x: f64| {
        let s = format!("{x:.1}");
        s.strip_suffix(".0").map(String::from).unwrap_or(s)
    };
    let q1_s = fmt(q1);
    let q2_s = fmt(q2);

    row_indices
        .iter()
        .map(|&idx| match values.get(idx).copied().flatten() {
            None => MISSING_GROUP.to_string(),
            Some(v) if v < q1 => format!("<{q1_s}"),
            Some(v) if v < q2 => format!("{q1_s}-{q2_s}"),
            Some(_) => format!(">={q2_s}"),
        })
        .collect()
}

fn axis_labels(dataset: &Dataset, col_name: &str, row_indices: &[usize]) -> Option<Vec<String>> {
    let col = dataset.column(col_name).ok()?;
    let labels = match col {
        Column::Numeric(vals) => bin_numeric_column(col_name, vals, row_indices),
        Column::Categorical(vals) => row_indices
            .iter()
            .map(|&idx| {
                vals.get(idx)
                    .and_then(|v| v.clone())
                    .unwrap_or_else(|| MISSING_GROUP.to_string())
            })
            .collect(),
    };
    Some(labels)
}

fn evaluate_stratum(
    axes: Vec<String>,
    label: String,
    members: &[usize],
    y_true: &[f64],
    y_prob: &[f64],
    threshold: f64,
) -> IntersectionalStratum {
    let n = members.len();
    let gp: Vec<f64> = members.iter().map(|&i| y_prob[i]).collect();
    let gy: Vec<f64> = members.iter().map(|&i| y_true[i]).collect();
    let events = gy.iter().filter(|&&v| v == 1.0).count();
    let prevalence = events as f64 / n.max(1) as f64;
    let sum_pred: f64 = gp.iter().sum();
    let mean_predicted = sum_pred / n.max(1) as f64;
    let calibration_oe = if sum_pred > 1e-12 {
        Some(events as f64 / sum_pred)
    } else {
        None
    };
    let (eval, _) = evaluate(&gp, &gy, threshold, "intersectional_stratum");
    let tpr = eval.sensitivity.value;
    let fpr = eval.specificity.value.map(|sp| 1.0 - sp);
    let selected = gp.iter().filter(|&&p| p >= threshold).count();
    let selection_rate = selected as f64 / n.max(1) as f64;

    IntersectionalStratum {
        axes,
        label,
        n,
        events,
        prevalence,
        mean_predicted,
        calibration_oe,
        auroc: eval.auroc,
        brier: eval.brier,
        tpr,
        fpr,
        selection_rate,
    }
}

fn compute_intersectional_audit(
    dataset: &Dataset,
    row_indices: &[usize],
    y_true: &[f64],
    y_prob: &[f64],
    sensitive_columns: &[String],
    threshold: f64,
    min_group_size: usize,
) -> IntersectionalAudit {
    let n_rows = row_indices.len().min(y_true.len()).min(y_prob.len());
    let valid_positions: Vec<usize> = (0..n_rows)
        .filter(|&i| row_indices[i] < dataset.n_rows())
        .collect();
    let valid_row_indices: Vec<usize> = valid_positions.iter().map(|&i| row_indices[i]).collect();
    let y_t: Vec<f64> = valid_positions.iter().map(|&i| y_true[i]).collect();
    let y_p: Vec<f64> = valid_positions.iter().map(|&i| y_prob[i]).collect();

    let mut axes = Vec::new();
    let mut labels_by_axis: Vec<(String, Vec<String>)> = Vec::new();
    for col in sensitive_columns {
        if axes.contains(col) {
            continue;
        }
        if let Some(labels) = axis_labels(dataset, col, &valid_row_indices) {
            axes.push(col.clone());
            labels_by_axis.push((col.clone(), labels));
        }
    }

    let mut strata = Vec::new();

    // Single-axis strata.
    for (col_name, labels) in &labels_by_axis {
        let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (pos, lbl) in labels.iter().enumerate() {
            grouped.entry(lbl.clone()).or_default().push(pos);
        }
        for (val, members) in grouped {
            strata.push(evaluate_stratum(
                vec![col_name.clone()],
                format!("{col_name}={val}"),
                &members,
                &y_t,
                &y_p,
                threshold,
            ));
        }
    }

    // Pairwise intersectional strata.
    for i in 0..labels_by_axis.len() {
        for j in (i + 1)..labels_by_axis.len() {
            let (col_a, labels_a) = &labels_by_axis[i];
            let (col_b, labels_b) = &labels_by_axis[j];
            let mut grouped: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
            for pos in 0..valid_row_indices.len() {
                grouped
                    .entry((labels_a[pos].clone(), labels_b[pos].clone()))
                    .or_default()
                    .push(pos);
            }
            for ((va, vb), members) in grouped {
                strata.push(evaluate_stratum(
                    vec![col_a.clone(), col_b.clone()],
                    format!("{col_a}={va} & {col_b}={vb}"),
                    &members,
                    &y_t,
                    &y_p,
                    threshold,
                ));
            }
        }
    }

    let assessable: Vec<&IntersectionalStratum> =
        strata.iter().filter(|s| s.n >= min_group_size).collect();

    let aurocs: Vec<f64> = assessable.iter().filter_map(|s| s.auroc).collect();
    let worst_group_auroc = aurocs.iter().copied().reduce(f64::min);
    let auroc_gap = if aurocs.len() >= 2 {
        let lo = aurocs.iter().copied().reduce(f64::min).unwrap_or(0.0);
        let hi = aurocs.iter().copied().reduce(f64::max).unwrap_or(0.0);
        Some(hi - lo)
    } else {
        None
    };

    let tprs: Vec<f64> = assessable.iter().filter_map(|s| s.tpr).collect();
    let fprs: Vec<f64> = assessable.iter().filter_map(|s| s.fpr).collect();
    let tpr_gap = if tprs.len() >= 2 {
        let lo = tprs.iter().copied().reduce(f64::min).unwrap_or(0.0);
        let hi = tprs.iter().copied().reduce(f64::max).unwrap_or(0.0);
        Some(hi - lo)
    } else {
        None
    };
    let fpr_gap = if fprs.len() >= 2 {
        let lo = fprs.iter().copied().reduce(f64::min).unwrap_or(0.0);
        let hi = fprs.iter().copied().reduce(f64::max).unwrap_or(0.0);
        Some(hi - lo)
    } else {
        None
    };
    let equalized_odds_gap = match (tpr_gap, fpr_gap) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };

    let sel_rates: Vec<f64> = assessable.iter().map(|s| s.selection_rate).collect();
    let disparate_impact_ratio = if sel_rates.len() >= 2 {
        let lo = sel_rates.iter().copied().reduce(f64::min).unwrap_or(0.0);
        let hi = sel_rates.iter().copied().reduce(f64::max).unwrap_or(0.0);
        if hi > 1e-12 {
            Some(lo / hi)
        } else {
            None
        }
    } else {
        None
    };

    let max_calibration_oe_dev = assessable
        .iter()
        .filter_map(|s| s.calibration_oe.map(|oe| (oe - 1.0).abs()))
        .reduce(f64::max);

    let mut warnings = Vec::new();
    let small_count = strata.len().saturating_sub(assessable.len());
    if small_count > 0 {
        warnings.push(format!(
            "{small_count} stratum(s) had fewer than {min_group_size} patients and were excluded from disparity gap calculations."
        ));
    }
    if let Some(gap) = auroc_gap {
        if gap > 0.10 {
            warnings.push(format!(
                "Intersectional AUROC gap is {gap:.3} (> 0.10); review worst-performing stratum."
            ));
        }
    }
    if let Some(eod) = equalized_odds_gap {
        if eod > 0.10 {
            warnings.push(format!(
                "Intersectional equalized odds gap is {eod:.3} (> 0.10) at threshold {threshold:.2}."
            ));
        }
    }
    if let Some(di) = disparate_impact_ratio {
        if di < 0.80 {
            warnings.push(format!(
                "Disparate impact ratio is {di:.3} (< 0.80 four-fifths screening guideline)."
            ));
        }
    }
    if let Some(oe_dev) = max_calibration_oe_dev {
        if oe_dev > 0.20 {
            warnings.push(format!(
                "Stratum calibration O:E deviates from 1.0 by up to {oe_dev:.3} (> 0.20)."
            ));
        }
    }

    IntersectionalAudit {
        threshold,
        min_group_size,
        axes,
        strata,
        worst_group_auroc,
        auroc_gap,
        equalized_odds_gap,
        disparate_impact_ratio,
        max_calibration_oe_dev,
        warnings,
    }
}
// @glassbox:end compute_intersectional_audit

/// Run an intersectional subgroup bias audit over `sensitive_columns` (single
/// and pairwise strata), returning the [`IntersectionalAudit`] and a GlassBox
/// [`StepRecord`].
///
/// Numeric columns whose names contain `"age"` are automatically binned into
/// `<50`, `50-69`, and `>=70`; other numeric columns are split at empirical
/// tertiles. Categorical columns are stratified directly by their observed
/// levels.
pub fn intersectional_audit(
    dataset: &Dataset,
    row_indices: &[usize],
    y_true: &[f64],
    y_prob: &[f64],
    sensitive_columns: &[String],
    threshold: f64,
    min_group_size: usize,
) -> (IntersectionalAudit, StepRecord) {
    let mut step = StepBuilder::begin(
        "intersectional_bias_audit",
        "fairness",
        "Intersectional subgroup bias audit",
    )
    .purpose(
        "Screen discrimination, calibration, equalized odds, and disparate impact across both \
         single sensitive attributes and pairwise intersections so hidden subgroup failures are surfaced.",
    )
    .method(&format!(
        "Stratify predictions by each sensitive attribute and by every pairwise combination of \
         attributes (numeric age columns binned into <50, 50-69, >=70; other numeric columns into \
         tertiles; categorical columns by level). Compute AUROC, Brier score, observed-to-expected \
         calibration ratio, TPR, FPR, and selection rate at threshold {threshold:.2}. Compute \
         worst-group AUROC, AUROC gap, equalized odds gap, disparate impact ratio, and max O:E \
         deviation across strata with at least {min_group_size} patients."
    ))
    .implementation(Implementation::new(
        "rustclinica_bias::intersectional::compute_intersectional_audit",
        FILE,
        INTERSECTIONAL_SOURCE,
    ))
    .parameters(serde_json::json!({
        "sensitive_columns": sensitive_columns,
        "threshold": threshold,
        "min_group_size": min_group_size,
    }))
    .input(
        row_indices.len().min(y_true.len()).min(y_prob.len()),
        sensitive_columns.len(),
        "Cohort predictions, outcomes, and sensitive attribute columns",
    )
    .limitation(
        "Pairwise strata have smaller sample sizes than marginal groups; point estimates can be \
         noisy and must be interpreted with clinical context.",
    )
    .limitation(
        "Fairness screening is strictly advisory and does not establish causal bias or automate \
         model modification.",
    );

    let audit = compute_intersectional_audit(
        dataset,
        row_indices,
        y_true,
        y_prob,
        sensitive_columns,
        threshold,
        min_group_size,
    );

    for w in &audit.warnings {
        step.warn(w.clone());
    }
    step.artifacts(serde_json::to_value(&audit).unwrap_or_default());
    step.output(
        audit.strata.len(),
        10,
        "Single-axis and pairwise intersectional subgroup metrics",
    );
    (audit, step.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersectional_audit_detects_pairwise_disparity_and_records_glassbox() {
        // 4 intersectional groups: (F, <50), (F, >=70), (M, <50), (M, >=70).
        // Make (F, >=70) perform poorly while other strata perform well.
        let mut sex = Vec::new();
        let mut age = Vec::new();
        let mut y_true = Vec::new();
        let mut y_prob = Vec::new();

        for i in 0..40 {
            let pos = i % 2 == 0;
            // F, <50: well separated
            sex.push(Some("F".to_string()));
            age.push(Some(35.0));
            y_true.push(if pos { 1.0 } else { 0.0 });
            y_prob.push(if pos { 0.85 } else { 0.15 });

            // F, >=70: poor separation (AUROC ~0.50) and low selection rate
            sex.push(Some("F".to_string()));
            age.push(Some(78.0));
            y_true.push(if pos { 1.0 } else { 0.0 });
            y_prob.push(if i % 8 < 2 { 0.55 } else { 0.20 });

            // M, <50: well separated
            sex.push(Some("M".to_string()));
            age.push(Some(40.0));
            y_true.push(if pos { 1.0 } else { 0.0 });
            y_prob.push(if pos { 0.88 } else { 0.12 });

            // M, >=70: well separated
            sex.push(Some("M".to_string()));
            age.push(Some(75.0));
            y_true.push(if pos { 1.0 } else { 0.0 });
            y_prob.push(if pos { 0.86 } else { 0.14 });
        }

        let n = sex.len();
        let ds = Dataset::new(
            vec!["sex".into(), "age".into()],
            vec![Column::Categorical(sex), Column::Numeric(age)],
            (1..=n).collect(),
        )
        .unwrap();
        let indices: Vec<usize> = (0..n).collect();
        let cols = vec!["sex".into(), "age".into()];

        let (audit, step) = intersectional_audit(&ds, &indices, &y_true, &y_prob, &cols, 0.5, 15);

        assert_eq!(audit.axes, vec!["sex", "age"]);
        // 2 sex strata + 2 age strata + 4 pairwise strata = 8 strata.
        assert_eq!(audit.strata.len(), 8);
        assert!(audit
            .strata
            .iter()
            .any(|s| s.label == "sex=F & age=>=70" && s.axes == vec!["sex", "age"]));
        assert!(audit.auroc_gap.unwrap() > 0.25, "{:?}", audit.auroc_gap);
        assert!(
            audit.equalized_odds_gap.unwrap() > 0.25,
            "{:?}",
            audit.equalized_odds_gap
        );
        assert!(
            audit.disparate_impact_ratio.unwrap() < 0.80,
            "{:?}",
            audit.disparate_impact_ratio
        );
        assert!(audit.worst_group_auroc.unwrap() < 0.75);
        assert!(!audit.warnings.is_empty());

        // Verify GlassBox step metadata and extracted source markers.
        assert_eq!(step.id, "intersectional_bias_audit");
        assert_eq!(step.stage, "fairness");
        assert_eq!(step.implementation.len(), 1);
        assert!(step.implementation[0]
            .source
            .contains("fn compute_intersectional_audit"));
        assert!(!step.implementation[0].source.contains("source markers for"));
    }
}
