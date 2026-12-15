//! # rustclinica-bias
//!
//! Subgroup performance analysis: does the model work equally well for every
//! group of patients? For each configured subgroup column (for example sex, or
//! age in bands) the held-out test predictions are split by group and evaluated
//! with the same metrics as the whole test set, each with its 95% interval.
//! Gaps between groups are reported, and large gaps are flagged.
//!
//! This is a screening tool. A flagged gap is a prompt to investigate (sample
//! size, case mix, measurement differences, label bias), not proof of unfair
//! treatment; an unflagged result is not proof of fairness. Groups that are too
//! small are reported but kept out of the gap calculation.

pub mod intersectional;
pub use intersectional::{
    intersectional_audit, IntersectionalAudit, IntersectionalStratum, INTERSECTIONAL_SOURCE,
};

use rustclinica_core::{Column, Dataset, Error, Result};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_ml::evaluate;
use rustclinica_ml::metrics::Proportion;
use serde::{Deserialize, Serialize};

const SOURCE: &str = include_str!("lib.rs");

/// Smallest group whose metrics enter the gap calculation.
pub const MIN_GROUP_SIZE: usize = 30;
/// Smallest number of positive and of negative outcomes for the same.
pub const MIN_CLASS_COUNT: usize = 5;
/// A gap above this (on a 0–1 scale) is flagged for review.
pub const FLAG_GAP: f64 = 0.10;
/// Label used for rows whose subgroup value is missing.
pub const MISSING_GROUP: &str = "(missing)";

/// One column to analyse by group. Numeric columns need `cut_points`, which
/// split them into bands (`[40, 65]` gives `<40`, `40 to <65` and `≥65`);
/// categorical columns use their levels and must not have cut points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubgroupSpec {
    pub column: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut_points: Vec<f64>,
}

/// Test-set performance for one group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupMetrics {
    pub group: String,
    pub n: usize,
    pub positives: usize,
    pub prevalence: f64,
    pub mean_predicted: f64,
    /// Mean predicted risk minus observed rate (0 is perfect; >0 over-predicts).
    pub calibration_in_the_large: f64,
    pub auroc: Option<f64>,
    pub auroc_ci: Option<(f64, f64)>,
    pub sensitivity: Proportion,
    pub specificity: Proportion,
    pub ppv: Proportion,
    pub brier: f64,
    /// True when the group is large enough to enter the gap calculation.
    pub assessable: bool,
}

/// The largest difference between assessable groups for one metric.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gap {
    pub metric: String,
    pub gap: f64,
    pub lowest_group: String,
    pub highest_group: String,
    /// Whether the 95% intervals of the lowest and highest group overlap (None
    /// when the metric has no interval). Overlap means the gap may be chance.
    pub intervals_overlap: Option<bool>,
    pub flagged: bool,
}

/// All groups of one subgroup column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubgroupAnalysis {
    pub column: String,
    pub groups: Vec<GroupMetrics>,
    pub gaps: Vec<Gap>,
    /// max(sensitivity gap, false-positive-rate gap) across assessable groups.
    pub equalized_odds_difference: Option<f64>,
    pub warnings: Vec<String>,
}

/// Subgroup analysis of the test partition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FairnessReport {
    pub threshold: f64,
    pub min_group_size: usize,
    pub flag_gap: f64,
    pub analyses: Vec<SubgroupAnalysis>,
}

fn fmt_num(x: f64) -> String {
    let s = format!("{x}");
    s.strip_suffix(".0").map(String::from).unwrap_or(s)
}

/// Check a spec against the dataset it will run on.
pub fn validate_spec(spec: &SubgroupSpec, d: &Dataset) -> Result<()> {
    let col = d.column(&spec.column)?;
    match col {
        Column::Numeric(_) if spec.cut_points.is_empty() => Err(Error::Config(format!(
            "subgroup column '{}' is numeric: give cut_points to split it into bands (for example [40, 65, 80])",
            spec.column
        ))),
        Column::Categorical(_) if !spec.cut_points.is_empty() => Err(Error::Config(format!(
            "subgroup column '{}' is categorical: cut_points apply only to numeric columns",
            spec.column
        ))),
        _ if spec.cut_points.windows(2).any(|w| w[0] >= w[1])
            || spec.cut_points.iter().any(|c| !c.is_finite()) =>
        {
            Err(Error::Config(format!(
                "cut_points for '{}' must be finite and strictly increasing",
                spec.column
            )))
        }
        _ => Ok(()),
    }
}

// @glassbox:begin assign_groups
/// The group label of every row, and the labels in display order.
pub fn assign_groups(spec: &SubgroupSpec, col: &Column) -> (Vec<String>, Vec<String>) {
    let labels: Vec<String> = match col {
        Column::Numeric(v) => v
            .iter()
            .map(|x| match x {
                None => MISSING_GROUP.to_string(),
                Some(x) => band_label(&spec.cut_points, *x),
            })
            .collect(),
        Column::Categorical(v) => v
            .iter()
            .map(|x| x.clone().unwrap_or_else(|| MISSING_GROUP.to_string()))
            .collect(),
    };
    let mut order: Vec<String> = match col {
        // Bands in numeric order, then any missing group.
        Column::Numeric(_) => (0..=spec.cut_points.len())
            .map(|i| band_name(&spec.cut_points, i))
            .filter(|b| labels.contains(b))
            .collect(),
        Column::Categorical(_) => {
            let mut l: Vec<String> = labels
                .iter()
                .filter(|l| *l != MISSING_GROUP)
                .cloned()
                .collect();
            l.sort();
            l.dedup();
            l
        }
    };
    if labels.iter().any(|l| l == MISSING_GROUP) {
        order.push(MISSING_GROUP.to_string());
    }
    (labels, order)
}

fn band_name(cuts: &[f64], i: usize) -> String {
    match i {
        0 => format!("<{}", fmt_num(cuts[0])),
        i if i == cuts.len() => format!("≥{}", fmt_num(cuts[i - 1])),
        i => format!("{} to <{}", fmt_num(cuts[i - 1]), fmt_num(cuts[i])),
    }
}

fn band_label(cuts: &[f64], x: f64) -> String {
    band_name(cuts, cuts.iter().take_while(|&&c| x >= c).count())
}
// @glassbox:end assign_groups

// @glassbox:begin gaps
/// A metric value with its 95% interval, or None when it is not estimable or
/// its denominator is below MIN_CLASS_COUNT (for example PPV when the model
/// flags only one patient in the group).
type Interval = Option<(f64, f64)>;
type Estimate = Option<(f64, Interval)>;

fn prop(p: &Proportion) -> Estimate {
    if p.denominator < MIN_CLASS_COUNT {
        return None;
    }
    p.value.map(|v| (v, p.lower.zip(p.upper)))
}

fn gaps(groups: &[GroupMetrics]) -> (Vec<Gap>, Option<f64>) {
    let ok: Vec<&GroupMetrics> = groups.iter().filter(|g| g.assessable).collect();
    type Getter = fn(&GroupMetrics) -> Estimate;
    let metrics: [(&str, Getter); 5] = [
        ("sensitivity", |g| prop(&g.sensitivity)),
        ("false_positive_rate", |g| {
            prop(&g.specificity).map(|(v, ci)| (1.0 - v, ci.map(|(l, u)| (1.0 - u, 1.0 - l))))
        }),
        ("ppv", |g| prop(&g.ppv)),
        ("auroc", |g| g.auroc.map(|a| (a, g.auroc_ci))),
        ("calibration_in_the_large", |g| {
            Some((g.calibration_in_the_large, None))
        }),
    ];
    let mut out = Vec::new();
    for (name, get) in metrics {
        let vals: Vec<(f64, Interval, &str)> = ok
            .iter()
            .filter_map(|g| get(g).map(|(v, ci)| (v, ci, g.group.as_str())))
            .collect();
        if vals.len() < 2 {
            continue;
        }
        let lo = vals
            .iter()
            .fold(vals[0], |a, b| if b.0 < a.0 { *b } else { a });
        let hi = vals
            .iter()
            .fold(vals[0], |a, b| if b.0 > a.0 { *b } else { a });
        let gap = hi.0 - lo.0;
        out.push(Gap {
            metric: name.to_string(),
            gap,
            lowest_group: lo.2.to_string(),
            highest_group: hi.2.to_string(),
            intervals_overlap: lo.1.zip(hi.1).map(|(l, h)| l.1 >= h.0),
            flagged: gap > FLAG_GAP,
        });
    }
    let find = |m: &str| out.iter().find(|g| g.metric == m).map(|g| g.gap);
    let eod = match (find("sensitivity"), find("false_positive_rate")) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    (out, eod)
}
// @glassbox:end gaps

/// Evaluate the test predictions `p` (outcomes `y`) within each group of each
/// spec. `test` is the test partition, row-aligned with `p` and `y`.
pub fn subgroup_analysis(
    test: &Dataset,
    p: &[f64],
    y: &[f64],
    threshold: f64,
    specs: &[SubgroupSpec],
) -> Result<(FairnessReport, StepRecord)> {
    let mut step = StepBuilder::begin("subgroup_performance", "fairness", "Subgroup performance (fairness screen)")
        .purpose("Check whether the model performs comparably across patient groups, so that a model that works on average but fails a group is not missed.")
        .method(&format!("Test predictions are split by each subgroup column (numeric columns into the configured bands; missing values form their own group). Each group is evaluated with the same metrics as the whole test set: AUROC with Hanley–McNeil 95% CI, sensitivity, specificity and PPV with Wilson 95% intervals at threshold {threshold}, Brier score and calibration-in-the-large. Groups with at least {MIN_GROUP_SIZE} rows and at least {MIN_CLASS_COUNT} positive and {MIN_CLASS_COUNT} negative outcomes enter the gap calculation, and a proportion enters only when its denominator is at least {MIN_CLASS_COUNT}. The gap is the largest minus the smallest value across them, flagged above {FLAG_GAP}, with a note on whether the two groups' 95% intervals overlap. The Brier score is reported per group but not compared, because it depends on prevalence. Equalized-odds difference = max(sensitivity gap, false-positive-rate gap)."))
        .implementation(Implementation::new("rustclinica_bias::assign_groups", "crates/rustclinica-bias/src/lib.rs", SOURCE))
        .implementation(Implementation::new("rustclinica_bias::gaps", "crates/rustclinica-bias/src/lib.rs", SOURCE))
        .parameters(serde_json::to_value(specs).unwrap_or_default())
        .input(test.n_rows(), specs.len(), "Test partition: predictions, outcomes and subgroup columns")
        .limitation("Gaps are point estimates; with small groups the confidence intervals are wide and a large gap can be chance. Read the intervals.")
        .limitation("Equal metrics across groups do not establish fairness, and unequal metrics do not establish bias: case mix, measurement and label quality can differ between groups.")
        .limitation("Only the configured columns are examined; intersections (for example older women) are not analysed yet.");
    let mut analyses = Vec::new();
    for spec in specs {
        validate_spec(spec, test)?;
        let (labels, order) = assign_groups(spec, test.column(&spec.column)?);
        let mut groups = Vec::new();
        let mut warnings = Vec::new();
        for g in &order {
            let idx: Vec<usize> = (0..labels.len()).filter(|&i| &labels[i] == g).collect();
            let gp: Vec<f64> = idx.iter().map(|&i| p[i]).collect();
            let gy: Vec<f64> = idx.iter().map(|&i| y[i]).collect();
            let (e, _) = evaluate(&gp, &gy, threshold, "subgroup");
            let positives = gy.iter().filter(|&&v| v == 1.0).count();
            let negatives = gy.len() - positives;
            let assessable = gy.len() >= MIN_GROUP_SIZE
                && positives >= MIN_CLASS_COUNT
                && negatives >= MIN_CLASS_COUNT;
            if !assessable {
                warnings.push(format!(
                    "{} = {g}: {} rows ({positives} with the outcome) is too few for a reliable comparison; shown but not used in gaps.",
                    spec.column,
                    gy.len()
                ));
            }
            let mean_predicted = gp.iter().sum::<f64>() / gp.len().max(1) as f64;
            groups.push(GroupMetrics {
                group: g.clone(),
                n: gy.len(),
                positives,
                prevalence: e.prevalence,
                mean_predicted,
                calibration_in_the_large: mean_predicted - e.prevalence,
                auroc: e.auroc,
                auroc_ci: e.auroc_ci,
                sensitivity: e.sensitivity,
                specificity: e.specificity,
                ppv: e.ppv,
                brier: e.brier,
                assessable,
            });
        }
        let (gaps, equalized_odds_difference) = gaps(&groups);
        for g in gaps.iter().filter(|g| g.flagged) {
            let caution = match g.intervals_overlap {
                Some(true) => " Their 95% intervals overlap, so the gap may be chance.",
                Some(false) => " Their 95% intervals do not overlap.",
                None => "",
            };
            let msg = format!(
                "{}: {} differs by {:.3} between {} (lowest) and {} (highest).{caution} Review before use.",
                spec.column, g.metric, g.gap, g.lowest_group, g.highest_group
            );
            step.warn(msg.clone());
            warnings.push(msg);
        }
        analyses.push(SubgroupAnalysis {
            column: spec.column.clone(),
            groups,
            gaps,
            equalized_odds_difference,
            warnings,
        });
    }
    let report = FairnessReport {
        threshold,
        min_group_size: MIN_GROUP_SIZE,
        flag_gap: FLAG_GAP,
        analyses,
    };
    step.artifacts(serde_json::to_value(&report).unwrap_or_default());
    let n_groups = report.analyses.iter().map(|a| a.groups.len()).sum();
    step.output(n_groups, 8, "Metrics per subgroup, gaps and flags");
    Ok((report, step.finish()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_are_half_open() {
        let c = [40.0, 65.0];
        assert_eq!(band_label(&c, 39.9), "<40");
        assert_eq!(band_label(&c, 40.0), "40 to <65");
        assert_eq!(band_label(&c, 65.0), "≥65");
        assert_eq!(band_label(&[2.5], 3.0), "≥2.5");
    }

    #[test]
    fn groups_keep_numeric_order_and_missing_last() {
        let spec = SubgroupSpec {
            column: "age".into(),
            cut_points: vec![40.0, 65.0],
        };
        let col = Column::Numeric(vec![Some(70.0), None, Some(20.0), Some(50.0)]);
        let (labels, order) = assign_groups(&spec, &col);
        assert_eq!(labels, ["≥65", MISSING_GROUP, "<40", "40 to <65"]);
        assert_eq!(order, ["<40", "40 to <65", "≥65", MISSING_GROUP]);
    }

    fn ds(sex: Vec<&str>) -> Dataset {
        let n = sex.len();
        Dataset::new(
            vec!["sex".into()],
            vec![Column::Categorical(
                sex.into_iter().map(|s| Some(s.to_string())).collect(),
            )],
            (1..=n).collect(),
        )
        .unwrap()
    }

    #[test]
    fn a_model_that_fails_one_group_is_flagged() {
        // Group A: perfectly separated. Group B: predictions carry no signal.
        let mut sex = Vec::new();
        let (mut p, mut y) = (Vec::new(), Vec::new());
        for i in 0..100 {
            let pos = i % 2 == 0;
            sex.push("A");
            y.push(if pos { 1.0 } else { 0.0 });
            p.push(if pos { 0.9 } else { 0.1 });
            sex.push("B");
            y.push(if pos { 1.0 } else { 0.0 });
            p.push(if i % 4 < 2 { 0.9 } else { 0.1 });
        }
        let spec = [SubgroupSpec {
            column: "sex".into(),
            cut_points: vec![],
        }];
        let (r, step) = subgroup_analysis(&ds(sex), &p, &y, 0.5, &spec).unwrap();
        let a = &r.analyses[0];
        assert_eq!(a.groups.len(), 2);
        let auroc = a.gaps.iter().find(|g| g.metric == "auroc").unwrap();
        assert!(auroc.flagged && auroc.lowest_group == "B", "{auroc:?}");
        assert!(a.equalized_odds_difference.unwrap() > 0.4);
        assert!(!step.warnings.is_empty());
    }

    #[test]
    fn small_groups_are_reported_but_not_compared() {
        let sex = [vec!["A"; 60], vec!["B"; 6]].concat();
        let y: Vec<f64> = (0..66).map(|i| (i % 2) as f64).collect();
        let p: Vec<f64> = y.iter().map(|v| 0.2 + 0.6 * v).collect();
        let spec = [SubgroupSpec {
            column: "sex".into(),
            cut_points: vec![],
        }];
        let (r, _) = subgroup_analysis(&ds(sex), &p, &y, 0.5, &spec).unwrap();
        let a = &r.analyses[0];
        assert!(!a.groups[1].assessable);
        assert!(a.gaps.is_empty(), "only one assessable group");
        assert!(a.warnings[0].contains("too few"));
    }

    #[test]
    fn invalid_specs_are_rejected() {
        let d = ds(vec!["A", "B"]);
        let bad = SubgroupSpec {
            column: "sex".into(),
            cut_points: vec![1.0],
        };
        assert!(validate_spec(&bad, &d).is_err());
        let missing = SubgroupSpec {
            column: "nope".into(),
            cut_points: vec![],
        };
        assert!(validate_spec(&missing, &d).is_err());
    }
}
