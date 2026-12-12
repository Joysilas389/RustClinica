//! Model evaluation: discrimination, classification at a threshold, calibration.

use crate::logistic::LogisticRegression;
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};

const SOURCE: &str = include_str!("metrics.rs");
const FILE: &str = "crates/rustclinica-ml/src/metrics.rs";

/// A proportion with its 95% Wilson score interval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Proportion {
    pub value: Option<f64>,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    pub numerator: usize,
    pub denominator: usize,
}

// @glassbox:begin wilson
/// 95% Wilson score interval for k successes out of n.
pub fn wilson(k: usize, n: usize) -> Proportion {
    if n == 0 {
        return Proportion {
            value: None,
            lower: None,
            upper: None,
            numerator: k,
            denominator: n,
        };
    }
    let z = 1.959963984540054_f64;
    let (kf, nf) = (k as f64, n as f64);
    let p = kf / nf;
    let denom = 1.0 + z * z / nf;
    let centre = (p + z * z / (2.0 * nf)) / denom;
    let half = z * (p * (1.0 - p) / nf + z * z / (4.0 * nf * nf)).sqrt() / denom;
    Proportion {
        value: Some(p),
        lower: Some((centre - half).max(0.0)),
        upper: Some((centre + half).min(1.0)),
        numerator: k,
        denominator: n,
    }
}
// @glassbox:end wilson

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Confusion {
    pub tp: usize,
    pub fp: usize,
    pub tn: usize,
    pub fn_: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evaluation {
    pub n: usize,
    pub prevalence: f64,
    pub threshold: f64,
    pub auroc: Option<f64>,
    pub auroc_ci: Option<(f64, f64)>,
    pub confusion: Confusion,
    pub sensitivity: Proportion,
    pub specificity: Proportion,
    pub ppv: Proportion,
    pub npv: Proportion,
    pub accuracy: Proportion,
    pub balanced_accuracy: Option<f64>,
    pub f1: Option<f64>,
    pub brier: f64,
    pub calibration_in_the_large: f64,
    pub calibration_slope: Option<f64>,
    pub calibration_intercept: Option<f64>,
    /// (mean predicted, observed rate, n) per decile of predicted risk.
    pub calibration_bins: Vec<(f64, f64, usize)>,
    /// (false positive rate, true positive rate, threshold), at most ~200 points.
    /// The first point (0, 0) has no threshold ("classify nobody as positive").
    pub roc_curve: Vec<(f64, f64, Option<f64>)>,
}

// @glassbox:begin auroc
/// AUROC as the Mann–Whitney probability P(score_pos > score_neg) + ½P(tie),
/// computed from mid-ranks. 95% CI by the Hanley & McNeil (1982) standard error.
pub fn auroc(p: &[f64], y: &[f64]) -> Option<(f64, (f64, f64))> {
    let n1 = y.iter().filter(|&&v| v == 1.0).count() as f64;
    let n0 = y.len() as f64 - n1;
    if n1 == 0.0 || n0 == 0.0 {
        return None;
    }
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let mut ranks = vec![0.0; p.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i;
        while j + 1 < order.len() && p[order[j + 1]] == p[order[i]] {
            j += 1;
        }
        let mid = (i + j) as f64 / 2.0 + 1.0;
        for k in i..=j {
            ranks[order[k]] = mid;
        }
        i = j + 1;
    }
    let rank_sum: f64 = (0..p.len())
        .filter(|&k| y[k] == 1.0)
        .map(|k| ranks[k])
        .sum();
    let a = (rank_sum - n1 * (n1 + 1.0) / 2.0) / (n1 * n0);
    let q1 = a / (2.0 - a);
    let q2 = 2.0 * a * a / (1.0 + a);
    let se = ((a * (1.0 - a) + (n1 - 1.0) * (q1 - a * a) + (n0 - 1.0) * (q2 - a * a)) / (n1 * n0))
        .max(0.0)
        .sqrt();
    Some((
        a,
        (
            (a - 1.959963984540054 * se).max(0.0),
            (a + 1.959963984540054 * se).min(1.0),
        ),
    ))
}
// @glassbox:end auroc

// @glassbox:begin calibration
/// Brier score, calibration-in-the-large (mean p − mean y), and the logistic
/// recalibration fit logit P(y=1) = a + b·logit(p) giving calibration intercept a
/// and slope b (ideal: a = 0, b = 1).
pub fn calibration(p: &[f64], y: &[f64]) -> (f64, f64, Option<(f64, f64)>) {
    let n = p.len() as f64;
    let brier = p
        .iter()
        .zip(y)
        .map(|(pi, yi)| (pi - yi).powi(2))
        .sum::<f64>()
        / n;
    let citl = p.iter().sum::<f64>() / n - y.iter().sum::<f64>() / n;
    let lp: Vec<Vec<f64>> = p
        .iter()
        .map(|pi| {
            let q = pi.clamp(1e-6, 1.0 - 1e-6);
            vec![rustclinica_core::math::ln(q / (1.0 - q))]
        })
        .collect();
    let recal = LogisticRegression::fit(&lp, y, 0.0, 50, 1e-9)
        .ok()
        .filter(|m| m.converged)
        .map(|m| (m.intercept, m.coefficients[0]));
    (brier, citl, recal)
}
// @glassbox:end calibration

/// Evaluate predicted probabilities `p` against outcomes `y` at `threshold`.
pub fn evaluate(p: &[f64], y: &[f64], threshold: f64, partition: &str) -> (Evaluation, StepRecord) {
    let mut step = StepBuilder::begin(&format!("evaluate_{partition}"), "evaluation", &format!("Evaluate on {partition} partition"))
        .purpose("Measure discrimination, classification performance at the chosen threshold and calibration, each with uncertainty.")
        .method("AUROC via mid-rank Mann–Whitney statistic with Hanley–McNeil 95% CI. Sensitivity, specificity, PPV, NPV and accuracy with 95% Wilson score intervals. Brier score; calibration intercept and slope from logistic recalibration on logit(p); decile calibration table.")
        .implementation(Implementation::new("rustclinica_ml::metrics::auroc", FILE, SOURCE))
        .implementation(Implementation::new("rustclinica_ml::metrics::wilson", FILE, SOURCE))
        .implementation(Implementation::new("rustclinica_ml::metrics::calibration", FILE, SOURCE))
        .parameters(serde_json::json!({ "threshold": threshold, "partition": partition, "confidence_level": 0.95 }))
        .input(p.len(), 2, "Predicted probabilities and observed outcomes")
        .limitation("Good discrimination does not imply good calibration, and neither implies clinical usefulness.")
        .limitation("Metrics are estimated on one held-out partition from the same source; external validation is required before any clinical use.")
        .limitation("The Hanley–McNeil interval is an approximation; DeLong or bootstrap intervals are planned.");
    let mut c = Confusion {
        tp: 0,
        fp: 0,
        tn: 0,
        fn_: 0,
    };
    for (pi, yi) in p.iter().zip(y) {
        match (*pi >= threshold, *yi == 1.0) {
            (true, true) => c.tp += 1,
            (true, false) => c.fp += 1,
            (false, false) => c.tn += 1,
            (false, true) => c.fn_ += 1,
        }
    }
    let sens = wilson(c.tp, c.tp + c.fn_);
    let spec = wilson(c.tn, c.tn + c.fp);
    let ppv = wilson(c.tp, c.tp + c.fp);
    let npv = wilson(c.tn, c.tn + c.fn_);
    let acc = wilson(c.tp + c.tn, p.len());
    let f1 = if 2 * c.tp + c.fp + c.fn_ > 0 {
        Some(2.0 * c.tp as f64 / (2 * c.tp + c.fp + c.fn_) as f64)
    } else {
        None
    };
    let bal = match (sens.value, spec.value) {
        (Some(a), Some(b)) => Some((a + b) / 2.0),
        _ => None,
    };
    let au = auroc(p, y);
    let (brier, citl, recal) = calibration(p, y);
    if recal.is_none() {
        step.warn(
            "Calibration slope could not be estimated (recalibration model did not converge).",
        );
    }
    let n_pos = y.iter().filter(|&&v| v == 1.0).count();
    if n_pos < 20 || p.len() - n_pos < 20 {
        step.warn(format!(
            "Only {n_pos} positive and {} negative outcomes: confidence intervals will be wide.",
            p.len() - n_pos
        ));
    }
    // decile calibration bins
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|&a, &b| p[a].total_cmp(&p[b]).then(a.cmp(&b)));
    let bins = 10.min(p.len());
    let calibration_bins = (0..bins)
        .map(|b| {
            let s = b * p.len() / bins;
            let e = (b + 1) * p.len() / bins;
            let idx = &order[s..e];
            let k = idx.len() as f64;
            (
                idx.iter().map(|&i| p[i]).sum::<f64>() / k,
                idx.iter().map(|&i| y[i]).sum::<f64>() / k,
                idx.len(),
            )
        })
        .collect();
    // ROC curve
    let mut roc: Vec<(f64, f64, Option<f64>)> = vec![(0.0, 0.0, None)];
    let (np, nn) = (n_pos as f64, (p.len() - n_pos) as f64);
    let (mut tp, mut fp) = (0.0, 0.0);
    let desc: Vec<usize> = order.iter().rev().copied().collect();
    let mut k = 0;
    while k < desc.len() {
        let t = p[desc[k]];
        while k < desc.len() && p[desc[k]] == t {
            if y[desc[k]] == 1.0 {
                tp += 1.0
            } else {
                fp += 1.0
            }
            k += 1;
        }
        roc.push((
            if nn > 0.0 { fp / nn } else { 0.0 },
            if np > 0.0 { tp / np } else { 0.0 },
            Some(t),
        ));
    }
    if roc.len() > 200 {
        let stride = roc.len().div_ceil(200);
        let last = *roc.last().unwrap();
        roc = roc.into_iter().step_by(stride).collect();
        if roc.last() != Some(&last) {
            roc.push(last);
        }
    }
    let ev = Evaluation {
        n: p.len(),
        prevalence: np / p.len() as f64,
        threshold,
        auroc: au.map(|a| a.0),
        auroc_ci: au.map(|a| a.1),
        confusion: c,
        sensitivity: sens,
        specificity: spec,
        ppv,
        npv,
        accuracy: acc,
        balanced_accuracy: bal,
        f1,
        brier,
        calibration_in_the_large: citl,
        calibration_slope: recal.map(|r| r.1),
        calibration_intercept: recal.map(|r| r.0),
        calibration_bins,
        roc_curve: roc,
    };
    step.artifacts(
        serde_json::json!({ "auroc": ev.auroc, "brier": ev.brier, "confusion": ev.confusion }),
    );
    step.output(p.len(), 0, "Evaluation metrics");
    (ev, step.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auroc_hand_computed() {
        // pos scores {0.8, 0.4}, neg {0.6, 0.2, 0.4}: pairs won 0.8>all(3), 0.4>0.2(1), 0.4=0.4 (0.5) => 4.5/6
        let p = [0.8, 0.4, 0.6, 0.2, 0.4];
        let y = [1.0, 1.0, 0.0, 0.0, 0.0];
        let (a, (lo, hi)) = auroc(&p, &y).unwrap();
        assert!((a - 0.75).abs() < 1e-12);
        assert!(lo < a && a < hi);
    }

    #[test]
    fn auroc_perfect_and_degenerate() {
        assert_eq!(auroc(&[0.1, 0.9], &[0.0, 1.0]).unwrap().0, 1.0);
        assert!(auroc(&[0.1, 0.9], &[1.0, 1.0]).is_none());
    }

    #[test]
    fn wilson_reference() {
        // Reference: R binom::binom.wilson(8, 10) => 0.4901625, 0.9433178
        let w = wilson(8, 10);
        assert!((w.lower.unwrap() - 0.4901625).abs() < 1e-6, "{:?}", w);
        assert!((w.upper.unwrap() - 0.9433178).abs() < 1e-6, "{:?}", w);
    }

    #[test]
    fn perfectly_calibrated_predictions() {
        use rustclinica_core::rng::Rng;
        let mut r = Rng::new(4);
        let p: Vec<f64> = (0..20_000).map(|_| 0.05 + 0.9 * r.next_f64()).collect();
        let y: Vec<f64> = p
            .iter()
            .map(|&pi| if r.next_f64() < pi { 1.0 } else { 0.0 })
            .collect();
        let (_, citl, recal) = calibration(&p, &y);
        let (a, b) = recal.unwrap();
        assert!(citl.abs() < 0.01);
        assert!((b - 1.0).abs() < 0.08, "slope {b}");
        assert!(a.abs() < 0.08, "intercept {a}");
    }

    #[test]
    fn confusion_and_roc() {
        let p = [0.9, 0.7, 0.3, 0.1];
        let y = [1.0, 0.0, 1.0, 0.0];
        let (e, step) = evaluate(&p, &y, 0.5, "test");
        assert_eq!(
            (
                e.confusion.tp,
                e.confusion.fp,
                e.confusion.tn,
                e.confusion.fn_
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(e.roc_curve.first().unwrap().0, 0.0);
        assert_eq!(*e.roc_curve.last().map(|r| &r.1).unwrap(), 1.0);
        assert!(step
            .implementation
            .iter()
            .all(|i| !i.source.contains("not found")));
    }
}
