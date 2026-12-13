//! Diagnostic accuracy and agreement.
//!
//! * **Diagnostic accuracy** of a binary (or thresholded numeric) index test against a
//!   reference standard: sensitivity, specificity, predictive values, accuracy and
//!   prevalence with Clopper–Pearson intervals; likelihood ratios and the diagnostic
//!   odds ratio with log-method intervals; Youden's J; predictive values at a stated
//!   prevalence.
//! * **ROC analysis** of one or more numeric markers: the empirical ROC curve, AUC with
//!   DeLong standard error and interval, the Youden-optimal threshold, and DeLong's test
//!   comparing correlated AUCs (same patients).
//! * **Cohen's kappa**, unweighted or with linear or quadratic weights, with the
//!   Fleiss–Cohen–Everitt standard errors (non-null for the interval, null for the test).
//! * **Bland–Altman** agreement of two methods: bias and 95% limits of agreement with
//!   their intervals, a test of proportional bias and the normality of the differences.
//! * **Intraclass correlation**: the six Shrout–Fleiss / McGraw–Wong forms with F-tests and
//!   intervals.
//!
//! Rows with a missing value in any column an analysis uses are left out and counted.

use crate::dist::{f_quantile, f_sf, normal_cdf, normal_quantile, t_quantile, t_two_sided};
use crate::regression::{fmt_num, fmt_p};
use crate::table_one::{labels, ordered_levels, render_grid, TableFormat};
use crate::tests::{clopper_pearson, shapiro_wilk, Estimate, TestResult};
use rustclinica_core::math::{exp, ln};
use rustclinica_core::{Column, Dataset};
use serde::{Deserialize, Serialize};

type Res<T> = std::result::Result<T, String>;

/// Which values of a numeric marker point to disease.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Higher values are more likely in the diseased (e.g. troponin, lactate).
    #[default]
    Higher,
    /// Lower values are more likely in the diseased (e.g. oxygen saturation).
    Lower,
}

// ---------------------------------------------------------------- inputs

/// A binary column as 1/0 for one chosen level (default: the last level, e.g. `1` or `yes`).
fn binary(
    d: &Dataset,
    col: &str,
    level: &Option<String>,
    role: &str,
) -> Res<(Vec<Option<f64>>, String)> {
    let lab = labels(d.column(col).map_err(|e| e.to_string())?);
    let lv = ordered_levels(&lab);
    if lv.len() != 2 {
        return Err(format!(
            "the {role} '{col}' must have exactly two values; it has {}",
            lv.len()
        ));
    }
    let pos = level.clone().unwrap_or_else(|| lv[1].clone());
    if !lv.contains(&pos) {
        return Err(format!("'{pos}' is not a value of '{col}'"));
    }
    Ok((
        lab.iter()
            .map(|l| l.as_ref().map(|v| if *v == pos { 1.0 } else { 0.0 }))
            .collect(),
        pos,
    ))
}

fn numeric(d: &Dataset, col: &str) -> Res<Vec<Option<f64>>> {
    match d.column(col).map_err(|e| e.to_string())? {
        Column::Numeric(v) => Ok(v.clone()),
        Column::Categorical(_) => Err(format!(
            "'{col}' is categorical; this analysis needs a numeric column"
        )),
    }
}

/// A threshold or count as written: up to 4 decimals, trailing zeros removed.
fn short(v: f64) -> String {
    if !v.is_finite() {
        return fmt_num(v);
    }
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" {
        "0".into()
    } else {
        t.into()
    }
}

fn z975() -> f64 {
    normal_quantile(0.975)
}

fn est(name: &str, value: f64, ci: (f64, f64)) -> Estimate {
    Estimate {
        name: name.into(),
        value,
        ci: Some(ci),
    }
}

// ---------------------------------------------------------------- diagnostic accuracy

/// A 2×2 diagnostic accuracy study.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticSpec {
    /// The index test: binary, or numeric with a `threshold`.
    pub test: String,
    /// The reference standard (binary).
    pub reference: String,
    /// The test value meaning positive (binary tests; default the last level).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_positive: Option<String>,
    /// For a numeric test: positive at or above (or, with `direction: lower`, at or below) this value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
    #[serde(default)]
    pub direction: Direction,
    /// The reference value meaning diseased (default the last level).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_positive: Option<String>,
    /// Also report predictive values at this prevalence (e.g. the target population's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prevalence: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticResult {
    pub test: String,
    pub reference: String,
    /// How the test was read, e.g. "troponin ≥ 14" or "rapid_test = positive".
    pub rule: String,
    pub reference_positive: String,
    pub true_positive: usize,
    pub false_positive: usize,
    pub false_negative: usize,
    pub true_negative: usize,
    pub n: usize,
    pub n_excluded: usize,
    /// Sensitivity, specificity, PPV, NPV, accuracy, prevalence, LR+, LR−, DOR, Youden's J.
    pub measures: Vec<Estimate>,
    /// Predictive values at the stated prevalence (point estimates).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub at_prevalence: Vec<Estimate>,
    pub notes: Vec<String>,
}

// @glassbox:begin diagnostic_accuracy
/// Accuracy of an index test against a reference standard, from the 2×2 table.
pub fn diagnostic_accuracy(d: &Dataset, spec: &DiagnosticSpec) -> Res<DiagnosticResult> {
    let (refv, ref_pos) = binary(
        d,
        &spec.reference,
        &spec.reference_positive,
        "reference standard",
    )?;
    let (testv, rule): (Vec<Option<f64>>, String) = match (
        d.column(&spec.test).map_err(|e| e.to_string())?,
        spec.threshold,
    ) {
        (Column::Numeric(v), Some(th)) => {
            let hi = spec.direction == Direction::Higher;
            (
                v.iter()
                    .map(|x| {
                        x.map(|x| {
                            if (hi && x >= th) || (!hi && x <= th) {
                                1.0
                            } else {
                                0.0
                            }
                        })
                    })
                    .collect(),
                format!("{} {} {}", spec.test, if hi { "≥" } else { "≤" }, short(th)),
            )
        }
        (Column::Numeric(v), None) if v.iter().flatten().any(|x| *x != 0.0 && *x != 1.0) => {
            return Err(format!(
                "'{}' is numeric: give a threshold, or use a ROC analysis to study thresholds",
                spec.test
            ))
        }
        _ => {
            let (v, pos) = binary(d, &spec.test, &spec.test_positive, "index test")?;
            (v, format!("{} = {pos}", spec.test))
        }
    };
    let (mut tp, mut fp, mut fn_, mut tn) = (0usize, 0usize, 0usize, 0usize);
    let mut n = 0;
    for (t, r) in testv.iter().zip(&refv) {
        let (Some(t), Some(r)) = (t, r) else { continue };
        n += 1;
        match (*t == 1.0, *r == 1.0) {
            (true, true) => tp += 1,
            (true, false) => fp += 1,
            (false, true) => fn_ += 1,
            (false, false) => tn += 1,
        }
    }
    if n == 0 {
        return Err("no rows with both a test result and a reference result".into());
    }
    if tp + fn_ == 0 || fp + tn == 0 {
        return Err("the reference standard needs both diseased and non-diseased patients".into());
    }
    let mut notes = Vec::new();
    let n_excluded = d.n_rows() - n;
    if n_excluded > 0 {
        notes.push(format!(
            "{n_excluded} row(s) with a missing test or reference result were left out."
        ));
    }
    let prop = |name: &str, k: usize, m: usize| {
        let v = if m == 0 {
            f64::NAN
        } else {
            k as f64 / m as f64
        };
        est(
            name,
            v,
            if m == 0 {
                (f64::NAN, f64::NAN)
            } else {
                clopper_pearson(k as u64, m as u64)
            },
        )
    };
    let sens = prop("Sensitivity", tp, tp + fn_);
    let spec_ = prop("Specificity", tn, tn + fp);
    let mut measures = vec![
        sens.clone(),
        spec_.clone(),
        prop("Positive predictive value", tp, tp + fp),
        prop("Negative predictive value", tn, tn + fn_),
        prop("Accuracy", tp + tn, n),
        prop("Prevalence", tp + fn_, n),
    ];
    // Ratios: log-method intervals, with 0.5 added to every cell when one is zero.
    let zero = tp == 0 || fp == 0 || fn_ == 0 || tn == 0;
    let c = if zero { 0.5 } else { 0.0 };
    let (a, b, cc, dd) = (tp as f64 + c, fp as f64 + c, fn_ as f64 + c, tn as f64 + c);
    let z = z975();
    let ratio =
        |name: &str, v: f64, se: f64| est(name, v, (exp(ln(v) - z * se), exp(ln(v) + z * se)));
    let se_s = a / (a + cc);
    let sp_s = dd / (b + dd);
    measures.push(ratio(
        "Positive likelihood ratio",
        se_s / (1.0 - sp_s),
        (1.0 / a - 1.0 / (a + cc) + 1.0 / b - 1.0 / (b + dd)).sqrt(),
    ));
    measures.push(ratio(
        "Negative likelihood ratio",
        (1.0 - se_s) / sp_s,
        (1.0 / cc - 1.0 / (a + cc) + 1.0 / dd - 1.0 / (b + dd)).sqrt(),
    ));
    measures.push(ratio(
        "Diagnostic odds ratio",
        a * dd / (b * cc),
        (1.0 / a + 1.0 / b + 1.0 / cc + 1.0 / dd).sqrt(),
    ));
    if zero {
        notes.push("A cell of the 2×2 table is zero: 0.5 was added to every cell for the likelihood ratios and the diagnostic odds ratio.".into());
    }
    measures.push(Estimate {
        name: "Youden's J".into(),
        value: sens.value + spec_.value - 1.0,
        ci: None,
    });
    let mut at_prevalence = Vec::new();
    if let Some(p) = spec.prevalence {
        if !(0.0..1.0).contains(&p) || p == 0.0 {
            return Err("the prevalence must be between 0 and 1".into());
        }
        let (se, sp) = (sens.value, spec_.value);
        at_prevalence.push(Estimate {
            name: format!("Positive predictive value at prevalence {}", short(p)),
            value: se * p / (se * p + (1.0 - sp) * (1.0 - p)),
            ci: None,
        });
        at_prevalence.push(Estimate {
            name: format!("Negative predictive value at prevalence {}", short(p)),
            value: sp * (1.0 - p) / (sp * (1.0 - p) + (1.0 - se) * p),
            ci: None,
        });
    }
    let prev = (tp + fn_) as f64 / n as f64;
    notes.push(format!(
        "Predictive values depend on prevalence ({:.1}% here). In a case–control sample they do not apply to the clinical population.",
        100.0 * prev
    ));
    if tp + fn_ < 30 || fp + tn < 30 {
        notes.push("Fewer than 30 diseased or non-diseased patients: sensitivity or specificity is imprecise.".into());
    }
    Ok(DiagnosticResult {
        test: spec.test.clone(),
        reference: spec.reference.clone(),
        rule,
        reference_positive: ref_pos,
        true_positive: tp,
        false_positive: fp,
        false_negative: fn_,
        true_negative: tn,
        n,
        n_excluded,
        measures,
        at_prevalence,
        notes,
    })
}
// @glassbox:end diagnostic_accuracy

// ---------------------------------------------------------------- ROC

/// ROC analysis of one or more numeric markers against a binary reference standard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RocSpec {
    pub reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_positive: Option<String>,
    pub markers: Vec<String>,
    /// One direction per marker (default: higher values point to disease).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directions: Vec<Direction>,
}

/// One point of an ROC curve: false-positive rate, true-positive rate and the threshold.
pub type RocPoint = (f64, f64, f64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RocMarker {
    pub name: String,
    pub direction: Direction,
    pub auc: f64,
    pub se: f64,
    pub ci: (f64, f64),
    /// (1 − specificity, sensitivity, threshold), from the strictest threshold down
    /// (at most about 1,000 points).
    pub points: Vec<RocPoint>,
    /// The threshold that maximises sensitivity + specificity − 1 (data-driven, optimistic).
    pub youden_threshold: f64,
    pub youden_sensitivity: f64,
    pub youden_specificity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RocComparison {
    pub a: String,
    pub b: String,
    /// AUC(a) − AUC(b) with its DeLong interval.
    pub difference: Estimate,
    pub test: TestResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RocResult {
    pub reference: String,
    pub reference_positive: String,
    pub n: usize,
    pub n_positive: usize,
    pub n_negative: usize,
    pub n_excluded: usize,
    pub markers: Vec<RocMarker>,
    pub comparisons: Vec<RocComparison>,
    pub notes: Vec<String>,
}

/// Midranks of `x` (1-based; ties share their average rank).
fn midranks(x: &[f64]) -> Vec<f64> {
    let mut idx: Vec<usize> = (0..x.len()).collect();
    idx.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut r = vec![0.0; x.len()];
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && x[idx[j + 1]] == x[idx[i]] {
            j += 1;
        }
        let avg = (i + j) as f64 / 2.0 + 1.0;
        for k in i..=j {
            r[idx[k]] = avg;
        }
        i = j + 1;
    }
    r
}

/// DeLong placement values: V10 for each diseased, V01 for each non-diseased patient.
fn placements(pos: &[f64], neg: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let (m, n) = (pos.len() as f64, neg.len() as f64);
    let all: Vec<f64> = pos.iter().chain(neg).copied().collect();
    let r = midranks(&all);
    let rp = midranks(pos);
    let rn = midranks(neg);
    let v10 = (0..pos.len()).map(|i| (r[i] - rp[i]) / n).collect();
    let v01 = (0..neg.len())
        .map(|j| 1.0 - (r[pos.len() + j] - rn[j]) / m)
        .collect();
    (v10, v01)
}

fn covariance(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let ma = a.iter().sum::<f64>() / n;
    let mb = b.iter().sum::<f64>() / n;
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - ma) * (y - mb))
        .sum::<f64>()
        / (n - 1.0)
}

fn roc_points(pos: &[f64], neg: &[f64]) -> Vec<RocPoint> {
    let mut th: Vec<f64> = pos.iter().chain(neg).copied().collect();
    th.sort_by(|a, b| b.total_cmp(a));
    th.dedup();
    let (m, n) = (pos.len() as f64, neg.len() as f64);
    let mut out = vec![(0.0, 0.0, f64::INFINITY)];
    let mut sp: Vec<f64> = pos.to_vec();
    let mut sn: Vec<f64> = neg.to_vec();
    sp.sort_by(|a, b| b.total_cmp(a));
    sn.sort_by(|a, b| b.total_cmp(a));
    let (mut i, mut j) = (0, 0);
    for t in th {
        while i < sp.len() && sp[i] >= t {
            i += 1;
        }
        while j < sn.len() && sn[j] >= t {
            j += 1;
        }
        out.push((j as f64 / n, i as f64 / m, t));
    }
    out
}

// @glassbox:begin roc
/// Empirical ROC curves, AUCs with DeLong intervals, and DeLong tests between markers.
pub fn roc(d: &Dataset, spec: &RocSpec) -> Res<RocResult> {
    if spec.markers.is_empty() {
        return Err("choose at least one marker".into());
    }
    let (refv, ref_pos) = binary(
        d,
        &spec.reference,
        &spec.reference_positive,
        "reference standard",
    )?;
    let cols: Vec<Vec<Option<f64>>> = spec
        .markers
        .iter()
        .map(|m| numeric(d, m))
        .collect::<Res<_>>()?;
    let dirs: Vec<Direction> = (0..spec.markers.len())
        .map(|k| spec.directions.get(k).copied().unwrap_or_default())
        .collect();
    // Only patients with every marker, so that the AUCs are paired.
    let rows: Vec<usize> = (0..d.n_rows())
        .filter(|&i| refv[i].is_some() && cols.iter().all(|c| c[i].is_some()))
        .collect();
    let val = |k: usize, i: usize| {
        let v = cols[k][i].unwrap_or(f64::NAN);
        if dirs[k] == Direction::Lower {
            -v
        } else {
            v
        }
    };
    let pos_rows: Vec<usize> = rows
        .iter()
        .copied()
        .filter(|&i| refv[i] == Some(1.0))
        .collect();
    let neg_rows: Vec<usize> = rows
        .iter()
        .copied()
        .filter(|&i| refv[i] == Some(0.0))
        .collect();
    let (m, n) = (pos_rows.len(), neg_rows.len());
    if m < 2 || n < 2 {
        return Err("the ROC analysis needs at least 2 diseased and 2 non-diseased patients with every marker".into());
    }
    let z = z975();
    let mut markers = Vec::new();
    let mut v10s = Vec::new();
    let mut v01s = Vec::new();
    for (k, name) in spec.markers.iter().enumerate() {
        let pos: Vec<f64> = pos_rows.iter().map(|&i| val(k, i)).collect();
        let neg: Vec<f64> = neg_rows.iter().map(|&i| val(k, i)).collect();
        let (v10, v01) = placements(&pos, &neg);
        let auc = v10.iter().sum::<f64>() / m as f64;
        let var = covariance(&v10, &v10) / m as f64 + covariance(&v01, &v01) / n as f64;
        let se = var.sqrt();
        let mut points = roc_points(&pos, &neg);
        let best = points
            .iter()
            .skip(1)
            .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
            .copied()
            .unwrap_or((0.0, 0.0, f64::NAN));
        if dirs[k] == Direction::Lower {
            for p in points.iter_mut() {
                p.2 = -p.2;
            }
        }
        if points.len() > 1000 {
            let step = points.len().div_ceil(1000);
            let last = *points.last().unwrap_or(&(1.0, 1.0, f64::NAN));
            points = points.into_iter().step_by(step).collect();
            if points.last() != Some(&last) {
                points.push(last);
            }
        }
        markers.push(RocMarker {
            name: name.clone(),
            direction: dirs[k],
            auc,
            se,
            ci: ((auc - z * se).max(0.0), (auc + z * se).min(1.0)),
            points,
            youden_threshold: if dirs[k] == Direction::Lower {
                -best.2
            } else {
                best.2
            },
            youden_sensitivity: best.1,
            youden_specificity: 1.0 - best.0,
        });
        v10s.push(v10);
        v01s.push(v01);
    }
    let mut comparisons = Vec::new();
    for a in 0..markers.len() {
        for b in a + 1..markers.len() {
            let var = covariance(&v10s[a], &v10s[a]) / m as f64
                + covariance(&v01s[a], &v01s[a]) / n as f64
                + covariance(&v10s[b], &v10s[b]) / m as f64
                + covariance(&v01s[b], &v01s[b]) / n as f64
                - 2.0
                    * (covariance(&v10s[a], &v10s[b]) / m as f64
                        + covariance(&v01s[a], &v01s[b]) / n as f64);
            let diff = markers[a].auc - markers[b].auc;
            let se = var.max(0.0).sqrt();
            let zs = if se > 0.0 { diff / se } else { 0.0 };
            comparisons.push(RocComparison {
                a: markers[a].name.clone(),
                b: markers[b].name.clone(),
                difference: est("difference in AUC", diff, (diff - z * se, diff + z * se)),
                test: TestResult {
                    test: "DeLong test for two correlated ROC curves".into(),
                    statistic_name: "z".into(),
                    statistic: zs,
                    df: None,
                    df2: None,
                    p_value: (2.0 * normal_cdf(-zs.abs())).min(1.0),
                    null_hypothesis: format!(
                        "{} and {} have the same AUC",
                        markers[a].name, markers[b].name
                    ),
                    estimate: Some(est(
                        "difference in AUC",
                        diff,
                        (diff - z * se, diff + z * se),
                    )),
                    effect_size: None,
                    n: vec![m, n],
                    notes: vec!["Paired: both markers measured on the same patients.".into()],
                    p_adjusted: None,
                },
            });
        }
    }
    let mut notes = Vec::new();
    let n_excluded = d.n_rows() - rows.len();
    if n_excluded > 0 {
        notes.push(format!("{n_excluded} row(s) missing the reference or a marker were left out, so every AUC uses the same patients."));
    }
    for mk in &markers {
        if mk.auc < 0.5 {
            notes.push(format!("'{}' has an AUC below 0.5: check its direction (lower values may point to disease).", mk.name));
        }
    }
    notes.push("The Youden threshold is chosen from these data and overstates performance in new patients; validate it externally.".into());
    Ok(RocResult {
        reference: spec.reference.clone(),
        reference_positive: ref_pos,
        n: rows.len(),
        n_positive: m,
        n_negative: n,
        n_excluded,
        markers,
        comparisons,
        notes,
    })
}
// @glassbox:end roc

// ---------------------------------------------------------------- kappa

/// Weights for Cohen's kappa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KappaWeights {
    /// Unweighted: any disagreement counts fully.
    #[default]
    None,
    /// Linear weights 1 − |i − j| / (k − 1), for ordered categories.
    Linear,
    /// Quadratic weights 1 − (i − j)² / (k − 1)², for ordered categories.
    Quadratic,
}

/// Agreement of two raters (or two methods) on a categorical scale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KappaSpec {
    pub a: String,
    pub b: String,
    #[serde(default)]
    pub weights: KappaWeights,
    /// The category order for weighted kappa (default: sorted values).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KappaResult {
    pub a: String,
    pub b: String,
    pub weights: KappaWeights,
    pub levels: Vec<String>,
    /// Rows: rater a; columns: rater b.
    pub table: Vec<Vec<usize>>,
    pub n: usize,
    pub n_excluded: usize,
    /// Observed and chance-expected (weighted) agreement.
    pub observed: f64,
    pub expected: f64,
    pub kappa: Estimate,
    pub se: f64,
    /// z-test of κ = 0 (null standard error).
    pub test: TestResult,
    pub notes: Vec<String>,
}

// @glassbox:begin cohen_kappa
/// Cohen's kappa with Fleiss–Cohen–Everitt standard errors.
pub fn cohen_kappa(d: &Dataset, spec: &KappaSpec) -> Res<KappaResult> {
    let la = labels(d.column(&spec.a).map_err(|e| e.to_string())?);
    let lb = labels(d.column(&spec.b).map_err(|e| e.to_string())?);
    let mut levels = if spec.levels.is_empty() {
        ordered_levels(&la.iter().chain(&lb).cloned().collect::<Vec<_>>())
    } else {
        spec.levels.clone()
    };
    levels.dedup();
    let k = levels.len();
    if k < 2 {
        return Err("kappa needs at least two categories".into());
    }
    if k > 20 {
        return Err(format!(
            "{k} categories: kappa is for categorical ratings (at most 20)"
        ));
    }
    let mut table = vec![vec![0usize; k]; k];
    let mut n = 0;
    for (x, y) in la.iter().zip(&lb) {
        let (Some(x), Some(y)) = (x, y) else { continue };
        let (Some(i), Some(j)) = (
            levels.iter().position(|l| l == x),
            levels.iter().position(|l| l == y),
        ) else {
            return Err(format!(
                "'{x}' or '{y}' is not one of the listed categories"
            ));
        };
        table[i][j] += 1;
        n += 1;
    }
    if n == 0 {
        return Err("no rows rated by both".into());
    }
    let nf = n as f64;
    let p: Vec<Vec<f64>> = table
        .iter()
        .map(|r| r.iter().map(|&v| v as f64 / nf).collect())
        .collect();
    let row: Vec<f64> = p.iter().map(|r| r.iter().sum()).collect();
    let col: Vec<f64> = (0..k).map(|j| p.iter().map(|r| r[j]).sum()).collect();
    let km1 = (k - 1) as f64;
    let w = |i: usize, j: usize| -> f64 {
        let dd = (i as f64 - j as f64).abs();
        match spec.weights {
            KappaWeights::None => (i == j) as u8 as f64,
            KappaWeights::Linear => 1.0 - dd / km1,
            KappaWeights::Quadratic => 1.0 - dd * dd / (km1 * km1),
        }
    };
    let mut po = 0.0;
    let mut pe = 0.0;
    for i in 0..k {
        for j in 0..k {
            po += w(i, j) * p[i][j];
            pe += w(i, j) * row[i] * col[j];
        }
    }
    if pe >= 1.0 {
        return Err("both raters used a single category: kappa is undefined".into());
    }
    let kappa = (po - pe) / (1.0 - pe);
    // Mean weights of each row and column category.
    let wr: Vec<f64> = (0..k)
        .map(|i| (0..k).map(|j| col[j] * w(i, j)).sum())
        .collect();
    let wc: Vec<f64> = (0..k)
        .map(|j| (0..k).map(|i| row[i] * w(i, j)).sum())
        .collect();
    let mut s = 0.0;
    let mut s0 = 0.0;
    for i in 0..k {
        for j in 0..k {
            s += p[i][j] * (w(i, j) - (wr[i] + wc[j]) * (1.0 - kappa)).powi(2);
            s0 += row[i] * col[j] * (w(i, j) - (wr[i] + wc[j])).powi(2);
        }
    }
    let den = (1.0 - pe).powi(2) * nf;
    let var = ((s - (kappa - pe * (1.0 - kappa)).powi(2)) / den).max(0.0);
    let var0 = ((s0 - pe * pe) / den).max(0.0);
    let se = var.sqrt();
    let z = z975();
    let zs = if var0 > 0.0 {
        kappa / var0.sqrt()
    } else {
        f64::NAN
    };
    let name = match spec.weights {
        KappaWeights::None => "Cohen's kappa",
        KappaWeights::Linear => "Linearly weighted kappa",
        KappaWeights::Quadratic => "Quadratically weighted kappa",
    };
    let kest = est(name, kappa, (kappa - z * se, kappa + z * se));
    let mut notes = vec![format!(
        "Landis and Koch: {} agreement (a convention, not a test).",
        match kappa {
            k if k < 0.0 => "poor",
            k if k <= 0.2 => "slight",
            k if k <= 0.4 => "fair",
            k if k <= 0.6 => "moderate",
            k if k <= 0.8 => "substantial",
            _ => "almost perfect",
        }
    )];
    let n_excluded = d.n_rows() - n;
    if n_excluded > 0 {
        notes.push(format!(
            "{n_excluded} row(s) not rated by both were left out."
        ));
    }
    if spec.weights != KappaWeights::None && spec.levels.is_empty() {
        notes.push(format!(
            "Weights use the category order {}; set the levels if that order is wrong.",
            levels.join(" < ")
        ));
    }
    Ok(KappaResult {
        a: spec.a.clone(),
        b: spec.b.clone(),
        weights: spec.weights,
        levels,
        table,
        n,
        n_excluded,
        observed: po,
        expected: pe,
        kappa: kest.clone(),
        se,
        test: TestResult {
            test: format!("{name} (z-test)"),
            statistic_name: "z".into(),
            statistic: zs,
            df: None,
            df2: None,
            p_value: (2.0 * normal_cdf(-zs.abs())).min(1.0),
            null_hypothesis: "agreement is no better than chance (κ = 0)".into(),
            estimate: Some(kest),
            effect_size: None,
            n: vec![n],
            notes: vec![],
            p_adjusted: None,
        },
        notes,
    })
}
// @glassbox:end cohen_kappa

// ---------------------------------------------------------------- Bland–Altman

/// Agreement of two measurement methods on the same patients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlandAltmanSpec {
    /// The new method (differences are a − b).
    pub a: String,
    /// The comparison or reference method.
    pub b: String,
    /// Differences as a percentage of the mean of the two methods.
    #[serde(default)]
    pub relative: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlandAltmanResult {
    pub a: String,
    pub b: String,
    pub relative: bool,
    pub n: usize,
    pub n_excluded: usize,
    /// Mean difference (a − b) with its 95% interval.
    pub bias: Estimate,
    pub sd: f64,
    pub lower: Estimate,
    pub upper: Estimate,
    /// Regression of the difference on the mean: slope and its t-test.
    pub proportional_bias: TestResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normality: Option<TestResult>,
    /// (mean of the two methods, difference), at most 5,000 points.
    pub points: Vec<(f64, f64)>,
    pub notes: Vec<String>,
}

// @glassbox:begin bland_altman
/// Bland–Altman bias and limits of agreement with exact-t intervals (Bland and Altman 1999).
pub fn bland_altman(d: &Dataset, spec: &BlandAltmanSpec) -> Res<BlandAltmanResult> {
    let a = numeric(d, &spec.a)?;
    let b = numeric(d, &spec.b)?;
    let mut pts = Vec::new();
    for (x, y) in a.iter().zip(&b) {
        let (Some(x), Some(y)) = (x, y) else { continue };
        let m = (x + y) / 2.0;
        let diff = if spec.relative {
            if m == 0.0 {
                continue;
            }
            100.0 * (x - y) / m
        } else {
            x - y
        };
        pts.push((m, diff));
    }
    let n = pts.len();
    if n < 3 {
        return Err("Bland–Altman needs at least 3 patients measured by both methods".into());
    }
    let nf = n as f64;
    let bias = pts.iter().map(|p| p.1).sum::<f64>() / nf;
    let sd = (pts.iter().map(|p| (p.1 - bias).powi(2)).sum::<f64>() / (nf - 1.0)).sqrt();
    let z = z975();
    let t = t_quantile(0.975, nf - 1.0);
    let se_b = sd / nf.sqrt();
    let se_l = sd * (3.0 / nf).sqrt();
    let (lo, hi) = (bias - z * sd, bias + z * sd);
    // Slope of the difference on the mean.
    let mm = pts.iter().map(|p| p.0).sum::<f64>() / nf;
    let sxx: f64 = pts.iter().map(|p| (p.0 - mm).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - mm) * (p.1 - bias)).sum();
    let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    let resid: f64 = pts
        .iter()
        .map(|p| (p.1 - bias - slope * (p.0 - mm)).powi(2))
        .sum();
    let se_slope = (resid / (nf - 2.0) / sxx).sqrt();
    let ts = if se_slope > 0.0 {
        slope / se_slope
    } else {
        0.0
    };
    let tq = t_quantile(0.975, nf - 2.0);
    let unit = if spec.relative { "%" } else { "" };
    let mut notes = Vec::new();
    let pv = t_two_sided(ts, nf - 2.0);
    if pv < 0.05 {
        notes.push("The difference changes with the size of the measurement (proportional bias): the limits of agreement do not hold across the range. Consider relative (%) differences or a regression-based approach.".into());
    }
    let normality = if (3..=5000).contains(&n) {
        let diffs: Vec<f64> = pts.iter().map(|p| p.1).collect();
        shapiro_wilk(&diffs).ok()
    } else {
        None
    };
    if normality.as_ref().is_some_and(|t| t.p_value < 0.05) {
        notes.push("The differences do not look normally distributed (Shapiro–Wilk p < 0.05); the limits of agreement may be inaccurate.".into());
    }
    notes.push(format!(
        "Whether limits of {}{unit} to {}{unit} are acceptable is a clinical decision, made before looking at the data.",
        fmt_num(lo),
        fmt_num(hi)
    ));
    let n_excluded = d.n_rows() - n;
    if n_excluded > 0 {
        notes.push(format!(
            "{n_excluded} row(s) without both measurements were left out."
        ));
    }
    let step = n.div_ceil(5000).max(1);
    Ok(BlandAltmanResult {
        a: spec.a.clone(),
        b: spec.b.clone(),
        relative: spec.relative,
        n,
        n_excluded,
        bias: est(
            "Bias (mean difference)",
            bias,
            (bias - t * se_b, bias + t * se_b),
        ),
        sd,
        lower: est(
            "Lower limit of agreement",
            lo,
            (lo - t * se_l, lo + t * se_l),
        ),
        upper: est(
            "Upper limit of agreement",
            hi,
            (hi - t * se_l, hi + t * se_l),
        ),
        proportional_bias: TestResult {
            test: "Proportional bias (regression of the difference on the mean)".into(),
            statistic_name: "t".into(),
            statistic: ts,
            df: Some(nf - 2.0),
            df2: None,
            p_value: pv,
            null_hypothesis: "the difference does not change with the mean (slope 0)".into(),
            estimate: Some(est(
                "slope",
                slope,
                (slope - tq * se_slope, slope + tq * se_slope),
            )),
            effect_size: None,
            n: vec![n],
            notes: vec![],
            p_adjusted: None,
        },
        normality,
        points: pts.into_iter().step_by(step).collect(),
        notes,
    })
}
// @glassbox:end bland_altman

// ---------------------------------------------------------------- ICC

/// Reliability of ratings: one row per subject, one column per rater (or occasion).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IccSpec {
    pub raters: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IccRow {
    /// ICC1, ICC2, ICC3, ICC1k, ICC2k or ICC3k (Shrout and Fleiss).
    pub kind: String,
    pub description: String,
    pub value: f64,
    pub ci: (f64, f64),
    pub f: f64,
    pub df1: f64,
    pub df2: f64,
    pub p_value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IccResult {
    pub raters: Vec<String>,
    pub n: usize,
    pub k: usize,
    pub n_excluded: usize,
    pub rows: Vec<IccRow>,
    pub notes: Vec<String>,
}

// @glassbox:begin icc
/// The six intraclass correlation coefficients from a two-way ANOVA, with F-tests and
/// 95% intervals (Shrout and Fleiss 1979; McGraw and Wong 1996).
pub fn icc(d: &Dataset, spec: &IccSpec) -> Res<IccResult> {
    let k = spec.raters.len();
    if k < 2 {
        return Err("the ICC needs at least two rater columns".into());
    }
    let cols: Vec<Vec<Option<f64>>> = spec
        .raters
        .iter()
        .map(|c| numeric(d, c))
        .collect::<Res<_>>()?;
    let rows: Vec<Vec<f64>> = (0..d.n_rows())
        .filter_map(|i| cols.iter().map(|c| c[i]).collect::<Option<Vec<f64>>>())
        .collect();
    let n = rows.len();
    if n < 3 {
        return Err("the ICC needs at least 3 subjects rated by every rater".into());
    }
    let (nf, kf) = (n as f64, k as f64);
    let grand = rows.iter().flatten().sum::<f64>() / (nf * kf);
    let ss_r: f64 = rows
        .iter()
        .map(|r| kf * (r.iter().sum::<f64>() / kf - grand).powi(2))
        .sum();
    let ss_c: f64 = (0..k)
        .map(|j| nf * (rows.iter().map(|r| r[j]).sum::<f64>() / nf - grand).powi(2))
        .sum();
    let ss_t: f64 = rows.iter().flatten().map(|v| (v - grand).powi(2)).sum();
    let ss_e = ss_t - ss_r - ss_c;
    let msb = ss_r / (nf - 1.0);
    let msj = ss_c / (kf - 1.0);
    let mse = ss_e / ((nf - 1.0) * (kf - 1.0));
    let msw = (ss_c + ss_e) / (nf * (kf - 1.0));
    let q = |p: f64, a: f64, b: f64| f_quantile(p, a, b);
    let (df1, dfw, dfe) = (nf - 1.0, nf * (kf - 1.0), (nf - 1.0) * (kf - 1.0));
    // One-way random.
    let icc1 = (msb - msw) / (msb + (kf - 1.0) * msw);
    let f1 = msb / msw;
    let f1l = f1 / q(0.975, df1, dfw);
    let f1u = f1 * q(0.975, dfw, df1);
    let (l1, u1) = (
        (f1l - 1.0) / (f1l + kf - 1.0),
        (f1u - 1.0) / (f1u + kf - 1.0),
    );
    // Two-way random, absolute agreement.
    let icc2 = (msb - mse) / (msb + (kf - 1.0) * mse + kf * (msj - mse) / nf);
    let f2 = msb / mse;
    let fj = msj / mse;
    let vn = dfe * (kf * icc2 * fj + nf * (1.0 + (kf - 1.0) * icc2) - kf * icc2).powi(2);
    let vd = df1 * kf * kf * icc2 * icc2 * fj * fj
        + (nf * (1.0 + (kf - 1.0) * icc2) - kf * icc2).powi(2);
    let v = vn / vd;
    let f2u = q(0.975, df1, v);
    let f2l = q(0.975, v, df1);
    let l2 = nf * (msb - f2u * mse) / (f2u * (kf * msj + (kf * nf - kf - nf) * mse) + nf * msb);
    let u2 = nf * (f2l * msb - mse) / (kf * msj + (kf * nf - kf - nf) * mse + nf * f2l * msb);
    // Two-way mixed, consistency.
    let icc3 = (msb - mse) / (msb + (kf - 1.0) * mse);
    let f3l = f2 / q(0.975, df1, dfe);
    let f3u = f2 * q(0.975, dfe, df1);
    let (l3, u3) = (
        (f3l - 1.0) / (f3l + kf - 1.0),
        (f3u - 1.0) / (f3u + kf - 1.0),
    );
    let avg = |x: f64| x * kf / (1.0 + x * (kf - 1.0));
    let p1 = f_sf(f1, df1, dfw);
    let p2 = f_sf(f2, df1, dfe);
    let row =
        |kind: &str, description: &str, value: f64, ci: (f64, f64), f: f64, d2: f64, p: f64| {
            IccRow {
                kind: kind.into(),
                description: description.into(),
                value,
                ci,
                f,
                df1,
                df2: d2,
                p_value: p,
            }
        };
    let rows_out = vec![
        row(
            "ICC1",
            "Single rater, one-way random (raters differ per subject)",
            icc1,
            (l1, u1),
            f1,
            dfw,
            p1,
        ),
        row(
            "ICC2",
            "Single rater, two-way random, absolute agreement",
            icc2,
            (l2, u2),
            f2,
            dfe,
            p2,
        ),
        row(
            "ICC3",
            "Single rater, two-way mixed, consistency",
            icc3,
            (l3, u3),
            f2,
            dfe,
            p2,
        ),
        row(
            "ICC1k",
            "Mean of k raters, one-way random",
            (msb - msw) / msb,
            (1.0 - 1.0 / f1l, 1.0 - 1.0 / f1u),
            f1,
            dfw,
            p1,
        ),
        row(
            "ICC2k",
            "Mean of k raters, two-way random, absolute agreement",
            (msb - mse) / (msb + (msj - mse) / nf),
            (avg(l2), avg(u2)),
            f2,
            dfe,
            p2,
        ),
        row(
            "ICC3k",
            "Mean of k raters, two-way mixed, consistency",
            (msb - mse) / msb,
            (1.0 - 1.0 / f3l, 1.0 - 1.0 / f3u),
            f2,
            dfe,
            p2,
        ),
    ];
    let mut notes = vec![
        "Choose the form before analysis: ICC2 (absolute agreement) when raters are a sample and their levels matter; ICC3 (consistency) when only the ranking matters; the k forms when the mean of the raters will be used.".into(),
        format!(
            "Koo and Li (2016): ICC2 of {:.2} is {} reliability.",
            icc2,
            match icc2 {
                x if x < 0.5 => "poor",
                x if x < 0.75 => "moderate",
                x if x < 0.9 => "good",
                _ => "excellent",
            }
        ),
    ];
    let n_excluded = d.n_rows() - n;
    if n_excluded > 0 {
        notes.push(format!(
            "{n_excluded} subject(s) not rated by every rater were left out."
        ));
    }
    Ok(IccResult {
        raters: spec.raters.clone(),
        n,
        k,
        n_excluded,
        rows: rows_out,
        notes,
    })
}
// @glassbox:end icc

// ---------------------------------------------------------------- rendering

fn ci_text(e: &Estimate, pct: bool) -> String {
    let f = |v: f64| {
        if pct {
            format!("{:.1}", 100.0 * v)
        } else {
            fmt_num(v)
        }
    };
    match e.ci {
        Some((lo, hi)) => format!("{} ({} to {})", f(e.value), f(lo), f(hi)),
        None => f(e.value),
    }
}

fn is_pct(e: &Estimate) -> bool {
    !e.name.contains("ratio") && !e.name.contains("Youden")
}

fn p_eq(p: f64) -> String {
    if p < 0.001 {
        "p < 0.001".into()
    } else {
        format!("p = {}", fmt_p(p))
    }
}

/// Diagnostic accuracy as Markdown: the 2×2 table and every measure with its interval.
pub fn diagnostic_markdown(r: &DiagnosticResult) -> String {
    let mut out = format!(
        "Test positive: {}; reference positive: {} = {}; n = {} ({} excluded)\n\n| | Reference + | Reference − | Total |\n|---|---|---|---|\n| Test + | {} | {} | {} |\n| Test − | {} | {} | {} |\n| Total | {} | {} | {} |\n\n| Measure | Estimate (95% CI) |\n|---|---|\n",
        r.rule,
        r.reference,
        r.reference_positive,
        r.n,
        r.n_excluded,
        r.true_positive,
        r.false_positive,
        r.true_positive + r.false_positive,
        r.false_negative,
        r.true_negative,
        r.false_negative + r.true_negative,
        r.true_positive + r.false_negative,
        r.false_positive + r.true_negative,
        r.n
    );
    for m in r.measures.iter().chain(&r.at_prevalence) {
        out.push_str(&format!(
            "| {}{} | {} |\n",
            m.name,
            if is_pct(m) { " (%)" } else { "" },
            ci_text(m, is_pct(m))
        ));
    }
    out.push_str(
        "\nProportions use Clopper–Pearson (exact) intervals; ratios use log-method intervals.\n",
    );
    out
}

/// ROC analysis as Markdown.
pub fn roc_markdown(r: &RocResult) -> String {
    let mut out = format!(
        "Reference: {} = {}; {} diseased, {} non-diseased ({} excluded)\n\n| Marker | AUC (95% CI) | SE | Youden threshold | Sensitivity | Specificity |\n|---|---|---|---|---|---|\n",
        r.reference, r.reference_positive, r.n_positive, r.n_negative, r.n_excluded
    );
    for m in &r.markers {
        out.push_str(&format!(
            "| {} | {:.3} ({:.3} to {:.3}) | {:.4} | {} {} | {:.1}% | {:.1}% |\n",
            m.name,
            m.auc,
            m.ci.0,
            m.ci.1,
            m.se,
            if m.direction == Direction::Higher {
                "≥"
            } else {
                "≤"
            },
            short(m.youden_threshold),
            100.0 * m.youden_sensitivity,
            100.0 * m.youden_specificity
        ));
    }
    if !r.comparisons.is_empty() {
        out.push_str("\nDeLong comparisons (paired):\n\n");
        for c in &r.comparisons {
            out.push_str(&format!(
                "- {} vs {}: difference {}; z = {:.3}, {}{}\n",
                c.a,
                c.b,
                ci_text(&c.difference, false),
                c.test.statistic,
                p_eq(c.test.p_value),
                c.test
                    .p_adjusted
                    .map(|a| format!(" (adjusted {})", p_eq(a)))
                    .unwrap_or_default()
            ));
        }
    }
    out.push_str("\nAUC intervals and tests by DeLong's method.\n");
    out
}

/// Kappa as Markdown: the agreement table, κ and its test.
pub fn kappa_markdown(r: &KappaResult) -> String {
    let mut out = format!(
        "n = {} ({} excluded)\n\n| {} \\ {} | {} | Total |\n|{}|\n",
        r.n,
        r.n_excluded,
        r.a,
        r.b,
        r.levels.join(" | "),
        vec!["---"; r.levels.len() + 2].join("|")
    );
    for (l, row) in r.levels.iter().zip(&r.table) {
        let cells: Vec<String> = row.iter().map(|v| v.to_string()).collect();
        out.push_str(&format!(
            "| {l} | {} | {} |\n",
            cells.join(" | "),
            row.iter().sum::<usize>()
        ));
    }
    out.push_str(&format!(
        "\n- {}: {}; SE {:.4}\n- Observed{} agreement {:.1}%, expected by chance {:.1}%\n- z = {:.3}, {} (null: κ = 0)\n",
        r.kappa.name,
        ci_text(&r.kappa, false),
        r.se,
        if r.weights == KappaWeights::None { "" } else { " (weighted)" },
        100.0 * r.observed,
        100.0 * r.expected,
        r.test.statistic,
        p_eq(r.test.p_value)
    ));
    out
}

/// Bland–Altman as Markdown.
pub fn bland_altman_markdown(r: &BlandAltmanResult) -> String {
    let unit = if r.relative { " (%)" } else { "" };
    let mut out = format!(
        "Difference = {} − {}{unit}; n = {} ({} excluded)\n\n| Quantity | Estimate (95% CI) |\n|---|---|\n",
        r.a, r.b, r.n, r.n_excluded
    );
    for e in [&r.bias, &r.lower, &r.upper] {
        out.push_str(&format!("| {} | {} |\n", e.name, ci_text(e, false)));
    }
    out.push_str(&format!("| SD of differences | {} |\n\n", fmt_num(r.sd)));
    let pb = &r.proportional_bias;
    out.push_str(&format!(
        "- {}: slope {}; t = {:.3}, {}\n",
        pb.test,
        pb.estimate
            .as_ref()
            .map(|e| ci_text(e, false))
            .unwrap_or_default(),
        pb.statistic,
        p_eq(pb.p_value)
    ));
    if let Some(t) = &r.normality {
        out.push_str(&format!(
            "- Shapiro–Wilk of the differences: W = {:.4}, {}\n",
            t.statistic,
            p_eq(t.p_value)
        ));
    }
    out
}

/// ICC as Markdown.
pub fn icc_markdown(r: &IccResult) -> String {
    let mut out = format!(
        "{} subjects × {} raters ({} excluded)\n\n| Form | Description | ICC (95% CI) | F | df | p |\n|---|---|---|---|---|---|\n",
        r.n, r.k, r.n_excluded
    );
    for x in &r.rows {
        out.push_str(&format!(
            "| {} | {} | {:.3} ({:.3} to {:.3}) | {:.3} | {}, {} | {} |\n",
            x.kind,
            x.description,
            x.value,
            x.ci.0,
            x.ci.1,
            x.f,
            short(x.df1),
            short(x.df2),
            fmt_p(x.p_value)
        ));
    }
    out
}

/// The diagnostic accuracy table in a publication format.
pub fn render_diagnostic(r: &DiagnosticResult, format: TableFormat) -> String {
    let head = vec!["Measure".to_string(), "Estimate (95% CI)".into()];
    let mut rows: Vec<(bool, Vec<String>)> = vec![
        (
            false,
            vec![
                "True positive / false positive".into(),
                format!("{} / {}", r.true_positive, r.false_positive),
            ],
        ),
        (
            false,
            vec![
                "False negative / true negative".into(),
                format!("{} / {}", r.false_negative, r.true_negative),
            ],
        ),
    ];
    for m in r.measures.iter().chain(&r.at_prevalence) {
        rows.push((
            false,
            vec![
                format!("{}{}", m.name, if is_pct(m) { ", %" } else { "" }),
                ci_text(m, is_pct(m)),
            ],
        ));
    }
    let notes = vec![format!(
        "Index test positive when {}; reference standard {} = {}. n = {}. Clopper–Pearson intervals for proportions; log-method intervals for ratios.",
        r.rule, r.reference, r.reference_positive, r.n
    )];
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("Diagnostic accuracy of {}", r.test),
        format,
    )
}

/// The AUC table in a publication format.
pub fn render_roc(r: &RocResult, format: TableFormat) -> String {
    let head = vec![
        "Marker".to_string(),
        "AUC (95% CI)".into(),
        "Youden threshold".into(),
        "Sensitivity, %".into(),
        "Specificity, %".into(),
    ];
    let rows: Vec<(bool, Vec<String>)> = r
        .markers
        .iter()
        .map(|m| {
            (
                false,
                vec![
                    m.name.clone(),
                    format!("{:.3} ({:.3} to {:.3})", m.auc, m.ci.0, m.ci.1),
                    format!(
                        "{} {}",
                        if m.direction == Direction::Higher {
                            "≥"
                        } else {
                            "≤"
                        },
                        short(m.youden_threshold)
                    ),
                    format!("{:.1}", 100.0 * m.youden_sensitivity),
                    format!("{:.1}", 100.0 * m.youden_specificity),
                ],
            )
        })
        .collect();
    let mut notes = vec![format!(
        "Reference standard {} = {}: {} diseased, {} non-diseased. AUC intervals by DeLong's method. Youden thresholds are data-driven.",
        r.reference, r.reference_positive, r.n_positive, r.n_negative
    )];
    for c in &r.comparisons {
        notes.push(format!(
            "{} vs {}: difference in AUC {}, {} (DeLong).",
            c.a,
            c.b,
            ci_text(&c.difference, false),
            p_eq(c.test.p_value)
        ));
    }
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("ROC analysis against {}", r.reference),
        format,
    )
}

/// Agreement statistics (kappa, Bland–Altman or ICC) in a publication format.
pub fn render_kappa(r: &KappaResult, format: TableFormat) -> String {
    let mut head = vec![format!("{} \\ {}", r.a, r.b)];
    head.extend(r.levels.iter().cloned());
    head.push("Total".into());
    let rows: Vec<(bool, Vec<String>)> = r
        .levels
        .iter()
        .zip(&r.table)
        .map(|(l, row)| {
            let mut v = vec![l.clone()];
            v.extend(row.iter().map(|x| x.to_string()));
            v.push(row.iter().sum::<usize>().to_string());
            (false, v)
        })
        .collect();
    let notes = vec![format!(
        "{} = {}; observed agreement {:.1}%, chance-expected {:.1}%; n = {}.",
        r.kappa.name,
        ci_text(&r.kappa, false),
        100.0 * r.observed,
        100.0 * r.expected,
        r.n
    )];
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("Agreement between {} and {}", r.a, r.b),
        format,
    )
}

/// Bland–Altman statistics in a publication format.
pub fn render_bland_altman(r: &BlandAltmanResult, format: TableFormat) -> String {
    let head = vec!["Quantity".to_string(), "Estimate (95% CI)".into()];
    let mut rows: Vec<(bool, Vec<String>)> = [&r.bias, &r.lower, &r.upper]
        .iter()
        .map(|e| (false, vec![e.name.clone(), ci_text(e, false)]))
        .collect();
    rows.push((false, vec!["SD of differences".into(), fmt_num(r.sd)]));
    let notes = vec![format!(
        "Difference = {} − {}{}; n = {}. Limits of agreement are bias ± 1.96 SD, with Bland–Altman (1999) intervals. Proportional bias: {}.",
        r.a,
        r.b,
        if r.relative { ", as % of the mean" } else { "" },
        r.n,
        p_eq(r.proportional_bias.p_value)
    )];
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("Agreement of {} with {}", r.a, r.b),
        format,
    )
}

/// ICCs in a publication format.
pub fn render_icc(r: &IccResult, format: TableFormat) -> String {
    let head = vec![
        "Form".to_string(),
        "Model".into(),
        "ICC (95% CI)".into(),
        "p".into(),
    ];
    let rows: Vec<(bool, Vec<String>)> = r
        .rows
        .iter()
        .map(|x| {
            (
                false,
                vec![
                    x.kind.clone(),
                    x.description.clone(),
                    format!("{:.3} ({:.3} to {:.3})", x.value, x.ci.0, x.ci.1),
                    fmt_p(x.p_value),
                ],
            )
        })
        .collect();
    let notes = vec![format!(
        "{} subjects rated by {} raters ({}). Shrout–Fleiss forms; F-test against ICC = 0.",
        r.n,
        r.k,
        r.raters.join(", ")
    )];
    render_grid(&head, &rows, &notes, "Intraclass correlation", format)
}

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("diagnostic.rs");

#[cfg(test)]
mod tests {
    use super::*;
    mod reference {
        include!("reference_diagnostic.rs");
    }
    use reference::*;

    fn data() -> Dataset {
        let names = [
            "dis", "trop", "crp", "spo2", "rapid", "ra", "rb", "ma", "mb", "r1", "r2", "r3",
        ];
        let cols = [
            &DATA_DIS,
            &DATA_TROP,
            &DATA_CRP,
            &DATA_SPO2,
            &DATA_RAPID,
            &DATA_RA,
            &DATA_RB,
            &DATA_MA,
            &DATA_MB,
            &DATA_R1,
            &DATA_R2,
            &DATA_R3,
        ];
        Dataset::new(
            names.map(String::from).to_vec(),
            cols.iter()
                .map(|v| Column::Numeric(v.iter().map(|&x| Some(x)).collect()))
                .collect(),
            (1..=DATA_DIS.len()).collect(),
        )
        .unwrap()
    }

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol * b.abs().max(1.0), "{a} vs {b}");
    }

    fn accuracy_spec(test: &str, threshold: Option<f64>) -> DiagnosticSpec {
        DiagnosticSpec {
            test: test.into(),
            reference: "dis".into(),
            test_positive: None,
            threshold,
            direction: Direction::Higher,
            reference_positive: None,
            prevalence: None,
        }
    }

    #[test]
    fn diagnostic_accuracy_matches_reference() {
        for (spec, cells, val, lo, hi) in [
            (
                accuracy_spec("rapid", None),
                RAPID_CELLS,
                RAPID_VAL,
                RAPID_LO,
                RAPID_HI,
            ),
            (
                accuracy_spec("trop", Some(20.0)),
                TROP_CELLS,
                TROP_VAL,
                TROP_LO,
                TROP_HI,
            ),
        ] {
            let r = diagnostic_accuracy(&data(), &spec).unwrap();
            assert_eq!(
                [
                    r.true_positive,
                    r.false_positive,
                    r.false_negative,
                    r.true_negative
                ]
                .map(|v| v as f64),
                cells
            );
            for k in 0..9 {
                close(r.measures[k].value, val[k], 1e-12);
                let (l, h) = r.measures[k].ci.unwrap();
                close(l, lo[k], 1e-8);
                close(h, hi[k], 1e-8);
            }
            close(r.measures[9].value, val[0] + val[1] - 1.0, 1e-12);
        }
        let mut s = accuracy_spec("trop", None);
        assert!(
            diagnostic_accuracy(&data(), &s).is_err(),
            "a numeric test needs a threshold"
        );
        s.threshold = Some(20.0);
        s.prevalence = Some(0.1);
        let r = diagnostic_accuracy(&data(), &s).unwrap();
        let (se, sp) = (TROP_VAL[0], TROP_VAL[1]);
        close(
            r.at_prevalence[0].value,
            se * 0.1 / (se * 0.1 + (1.0 - sp) * 0.9),
            1e-12,
        );
    }

    #[test]
    fn roc_and_delong_match_reference() {
        let spec = RocSpec {
            reference: "dis".into(),
            reference_positive: None,
            markers: vec!["trop".into(), "crp".into(), "spo2".into()],
            directions: vec![Direction::Higher, Direction::Higher, Direction::Lower],
        };
        let r = roc(&data(), &spec).unwrap();
        for (m, (auc, se)) in r.markers.iter().zip([
            (AUC_TROP, AUC_SE_TROP),
            (AUC_CRP, AUC_SE_CRP),
            (AUC_SPO2, AUC_SE_SPO2),
        ]) {
            close(m.auc, auc, 1e-12);
            close(m.se, se, 1e-10);
            assert_eq!(m.points.first().map(|p| (p.0, p.1)), Some((0.0, 0.0)));
            assert_eq!(m.points.last().map(|p| (p.0, p.1)), Some((1.0, 1.0)));
        }
        assert_eq!(r.markers[0].youden_threshold, YOUDEN_TROP);
        assert!(
            r.markers[2].youden_threshold > 90.0,
            "thresholds of a 'lower' marker stay in its units"
        );
        let z = [DELONG_Z_TROP_CRP, DELONG_Z_TROP_SPO2, DELONG_Z_CRP_SPO2];
        let p = [DELONG_P_TROP_CRP, DELONG_P_TROP_SPO2, DELONG_P_CRP_SPO2];
        for (k, c) in r.comparisons.iter().enumerate() {
            close(c.test.statistic, z[k], 1e-9);
            close(c.test.p_value, p[k], 1e-8);
        }
    }

    #[test]
    fn kappa_matches_statsmodels() {
        for (w, k, se, se0, z, p) in [
            (
                KappaWeights::None,
                KAPPA,
                KAPPA_SE,
                KAPPA_SE0,
                KAPPA_Z,
                KAPPA_P,
            ),
            (
                KappaWeights::Linear,
                KAPPA_LIN,
                KAPPA_LIN_SE,
                KAPPA_LIN_SE0,
                KAPPA_LIN_Z,
                KAPPA_LIN_P,
            ),
            (
                KappaWeights::Quadratic,
                KAPPA_QUAD,
                KAPPA_QUAD_SE,
                KAPPA_QUAD_SE0,
                KAPPA_QUAD_Z,
                KAPPA_QUAD_P,
            ),
        ] {
            let r = cohen_kappa(
                &data(),
                &KappaSpec {
                    a: "ra".into(),
                    b: "rb".into(),
                    weights: w,
                    levels: vec![],
                },
            )
            .unwrap();
            close(r.kappa.value, k, 1e-12);
            close(r.se, se, 1e-10);
            close(r.kappa.value / r.test.statistic, se0, 1e-10);
            close(r.test.statistic, z, 1e-9);
            close(r.test.p_value, p, 1e-6);
            assert_eq!(r.levels, ["1", "2", "3", "4"]);
        }
    }

    #[test]
    fn bland_altman_matches_reference() {
        let mut s = BlandAltmanSpec {
            a: "ma".into(),
            b: "mb".into(),
            relative: false,
        };
        let r = bland_altman(&data(), &s).unwrap();
        close(r.bias.value, BA_BIAS, 1e-12);
        close(r.sd, BA_SD, 1e-12);
        close(r.bias.ci.unwrap().0, BA_BIAS_LO, 1e-10);
        close(r.lower.value, BA_LOWER, 1e-12);
        close(r.upper.value, BA_UPPER, 1e-12);
        close(r.upper.ci.unwrap().1, BA_UPPER_HI, 1e-10);
        close(
            r.proportional_bias.estimate.as_ref().unwrap().value,
            BA_SLOPE,
            1e-10,
        );
        close(r.proportional_bias.p_value, BA_SLOPE_P, 1e-8);
        let sw = r.normality.unwrap();
        close(sw.statistic, BA_SW_W, 1e-6);
        close(sw.p_value, BA_SW_P, 1e-4);
        s.relative = true;
        let r = bland_altman(&data(), &s).unwrap();
        close(r.bias.value, BA_REL_BIAS, 1e-12);
        close(r.sd, BA_REL_SD, 1e-12);
    }

    #[test]
    fn plans_render_and_adjust() {
        use crate::analysis::{results_markdown, run_plan, AnalysisOutput, AnalysisPlan};
        use crate::tests::Adjustment;
        let plan = AnalysisPlan {
            analyses: vec![
                accuracy_spec("rapid", None).into(),
                RocSpec {
                    reference: "dis".into(),
                    reference_positive: None,
                    markers: vec!["trop".into(), "crp".into()],
                    directions: vec![],
                }
                .into(),
                KappaSpec {
                    a: "ra".into(),
                    b: "rb".into(),
                    weights: KappaWeights::Linear,
                    levels: vec![],
                }
                .into(),
                BlandAltmanSpec {
                    a: "ma".into(),
                    b: "mb".into(),
                    relative: false,
                }
                .into(),
                IccSpec {
                    raters: vec!["r1".into(), "r2".into(), "r3".into()],
                }
                .into(),
            ],
            adjustment: Adjustment::Bonferroni,
        };
        let (results, steps) = run_plan(&data(), &plan);
        assert_eq!(results.len(), 5);
        let AnalysisOutput::Roc(r) = &results[1].output else {
            panic!()
        };
        let c = &r.comparisons[0];
        assert_eq!(
            c.test.p_adjusted,
            Some(c.test.p_value),
            "one comparison: Bonferroni leaves p unchanged"
        );
        assert_eq!(
            steps[4].implementation[0].function,
            "rustclinica_stats::diagnostic::icc"
        );
        assert!(
            steps[4].implementation[0].source.contains("pub fn icc(")
                && !steps[4].implementation[0].source.contains("pub fn roc(")
        );
        let md = results_markdown(&results);
        for needle in [
            "| Sensitivity (%) |",
            "DeLong comparisons",
            "Linearly weighted kappa",
            "Upper limit of agreement",
            "| ICC2 |",
        ] {
            assert!(md.contains(needle), "{needle}");
        }
        let AnalysisOutput::Diagnostic(dg) = &results[0].output else {
            panic!()
        };
        assert!(render_diagnostic(dg, TableFormat::Latex).contains("Sensitivity"));
        assert!(render_roc(r, TableFormat::Csv).contains("trop"));
    }

    #[test]
    fn f_quantile_matches_scipy() {
        close(f_quantile(0.975, 149.0, 298.0), F_Q1, 1e-10);
        close(f_quantile(0.975, 37.6, 149.0), F_Q2, 1e-10);
        close(f_quantile(0.025, 3.0, 12.5), F_Q3, 1e-10);
    }

    #[test]
    fn icc_matches_pingouin() {
        let r = icc(
            &data(),
            &IccSpec {
                raters: vec!["r1".into(), "r2".into(), "r3".into()],
            },
        )
        .unwrap();
        for (k, row) in r.rows.iter().enumerate() {
            close(row.value, ICC_VAL[k], 1e-12);
            close(row.f, ICC_F[k], 1e-10);
            assert_eq!(row.df2, ICC_DF2[k]);
            close(row.p_value, ICC_P[k], 1e-6);
            // pingouin rounds its intervals to two decimals.
            assert!(
                (row.ci.0 - ICC_CI_LO_ROUNDED[k]).abs() <= 0.005 + 1e-9,
                "{} lower {}",
                row.kind,
                row.ci.0
            );
            assert!(
                (row.ci.1 - ICC_CI_HI_ROUNDED[k]).abs() <= 0.005 + 1e-9,
                "{} upper {}",
                row.kind,
                row.ci.1
            );
        }
    }
}
