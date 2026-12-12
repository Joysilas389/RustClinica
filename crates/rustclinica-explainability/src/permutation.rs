//! Permutation importance.

use rustclinica_core::rng::Rng;
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_ml::metrics::auroc;
use rustclinica_ml::Classifier;
use serde::{Deserialize, Serialize};

const SOURCE: &str = include_str!("permutation.rs");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureImportance {
    pub feature: String,
    /// Mean decrease in AUROC when the feature is permuted.
    pub mean_decrease: f64,
    pub sd_decrease: f64,
    pub repeats: usize,
}

/// Permutation importance (Breiman 2001; Fisher, Rudin & Dominici 2019) on a held-out set.
pub fn permutation_importance(
    model: &dyn Classifier,
    x: &[Vec<f64>],
    y: &[f64],
    feature_names: &[String],
    repeats: usize,
    seed: u64,
) -> (Vec<FeatureImportance>, StepRecord) {
    let mut step = StepBuilder::begin("permutation_importance", "explainability", "Global explanation: permutation importance")
        .purpose("Estimate how much the model's discrimination on held-out data depends on each feature.")
        .method("For each feature j and repeat r: shuffle column j of the test matrix with a seeded generator, recompute AUROC, record baseline AUROC − permuted AUROC. Report mean and SD over repeats.")
        .implementation(Implementation::new("rustclinica_explainability::permutation::importance_for_feature", "crates/rustclinica-explainability/src/permutation.rs", SOURCE))
        .parameters(serde_json::json!({ "metric": "auroc", "repeats": repeats, "seed": seed }))
        .input(x.len(), feature_names.len(), "Test design matrix")
        .limitation("Correlated features share importance: permuting one may barely matter if a correlated feature carries the same information.")
        .limitation("Importance describes the model's reliance on a feature, not the feature's causal effect on the outcome.");
    let mut rng = Rng::new(seed);
    let baseline = auroc(&model.predict_proba_batch(x), y)
        .map(|a| a.0)
        .unwrap_or(0.5);
    let mut out: Vec<FeatureImportance> = (0..feature_names.len())
        .map(|j| {
            let d = importance_for_feature(model, x, y, j, repeats, baseline, &mut rng);
            let m = d.iter().sum::<f64>() / d.len() as f64;
            let sd = if d.len() > 1 {
                (d.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (d.len() - 1) as f64).sqrt()
            } else {
                0.0
            };
            FeatureImportance {
                feature: feature_names[j].clone(),
                mean_decrease: m,
                sd_decrease: sd,
                repeats,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.mean_decrease
            .total_cmp(&a.mean_decrease)
            .then(a.feature.cmp(&b.feature))
    });
    step.artifacts(serde_json::json!({ "baseline_auroc": baseline, "importance": out }));
    step.output(feature_names.len(), 3, "Feature importance table");
    (out, step.finish())
}

// @glassbox:begin importance_for_feature
fn importance_for_feature(
    model: &dyn Classifier,
    x: &[Vec<f64>],
    y: &[f64],
    j: usize,
    repeats: usize,
    baseline: f64,
    rng: &mut Rng,
) -> Vec<f64> {
    let mut column: Vec<f64> = x.iter().map(|r| r[j]).collect();
    let mut xp = x.to_vec();
    (0..repeats.max(1))
        .map(|_| {
            rng.shuffle(&mut column);
            for (row, v) in xp.iter_mut().zip(&column) {
                row[j] = *v;
            }
            baseline
                - auroc(&model.predict_proba_batch(&xp), y)
                    .map(|a| a.0)
                    .unwrap_or(0.5)
        })
        .collect()
}
// @glassbox:end importance_for_feature

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_ml::logistic::LogisticRegression;
    use rustclinica_ml::TrainedModel;

    #[test]
    fn informative_feature_ranks_first() {
        let mut r = Rng::new(2);
        let x: Vec<Vec<f64>> = (0..400).map(|_| vec![r.normal(), r.normal()]).collect();
        let y: Vec<f64> = x
            .iter()
            .map(|xi| {
                if 2.0 * xi[0] + 0.3 * r.normal() > 0.0 {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        let m = TrainedModel::LogisticRegression(
            LogisticRegression::fit(&x, &y, 1.0, 50, 1e-9).unwrap(),
        );
        let (imp, step) =
            permutation_importance(&m, &x, &y, &["signal".into(), "noise".into()], 5, 1);
        assert_eq!(imp[0].feature, "signal");
        assert!(imp[0].mean_decrease > 0.2);
        assert!(imp[1].mean_decrease.abs() < 0.02);
        assert!(!step.implementation[0].source.contains("not found"));
    }
}
