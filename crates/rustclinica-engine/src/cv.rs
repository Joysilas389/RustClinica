//! Stratified k-fold cross-validation on the training partition.

use crate::config::PipelineConfig;
use rustclinica_core::{math, Dataset, Error, Result};
use rustclinica_features::split::SPLIT_SOURCE;
use rustclinica_features::{fit_transform, grouped_kfold, stratified_kfold};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_ml::metrics::auroc;
use rustclinica_ml::{train, Classifier, ModelConfig, TrainedModel};
use serde::{Deserialize, Serialize};

const SOURCE: &str = include_str!("cv.rs");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoldResult {
    pub fold: usize,
    pub train_rows: usize,
    pub validation_rows: usize,
    pub validation_positives: usize,
    pub auroc: Option<f64>,
    pub brier: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossValidation {
    pub folds: usize,
    pub results: Vec<FoldResult>,
    pub mean_auroc: Option<f64>,
    pub sd_auroc: Option<f64>,
    pub mean_brier: f64,
    pub sd_brier: Option<f64>,
}

fn mean_sd(v: &[f64]) -> (Option<f64>, Option<f64>) {
    if v.is_empty() {
        return (None, None);
    }
    let m = v.iter().sum::<f64>() / v.len() as f64;
    let sd = (v.len() > 1)
        .then(|| (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt());
    (Some(m), sd)
}

/// Run k-fold cross-validation of the whole preprocessing + model pipeline on the
/// training partition. The test partition is never touched.
pub fn cross_validate(
    train_ds: &Dataset,
    ytr: &[f64],
    cfg: &PipelineConfig,
) -> Result<(CrossValidation, StepRecord)> {
    let k = cfg.cv_folds;
    if !(2..=20).contains(&k) {
        return Err(Error::Config(
            "cv_folds must be between 2 and 20 (or 0 to disable)".into(),
        ));
    }
    let mut step = StepBuilder::begin("cross_validate", "evaluation", &format!("{k}-fold cross-validation (training partition)"))
        .purpose("Estimate how much performance varies across resamples of the training data, without touching the held-out test partition.")
        .method("Training rows are dealt into k outcome-stratified folds (seeded shuffle within class, round-robin). For each fold, imputation, encoding, scaling and the model are refitted on the other k − 1 folds and evaluated on the held-out fold (AUROC, Brier score). Mean and sample SD across folds are reported.")
        .implementation(match cfg.group_column {
            Some(_) => Implementation::new("rustclinica_features::split::grouped_kfold", "crates/rustclinica-features/src/split.rs", SPLIT_SOURCE),
            None => Implementation::new("rustclinica_features::split::stratified_kfold", "crates/rustclinica-features/src/split.rs", SPLIT_SOURCE),
        })
        .implementation(Implementation::new("rustclinica_engine::cv::cross_validate_folds", "crates/rustclinica-engine/src/cv.rs", SOURCE))
        .parameters(match &cfg.group_column {
            Some(g) => serde_json::json!({ "folds": k, "seed": cfg.seed ^ 0xCF, "stratified_by": "any positive outcome in the group", "grouped_by": g }),
            None => serde_json::json!({ "folds": k, "seed": cfg.seed ^ 0xCF, "stratified_by": "outcome" }),
        })
        .input(train_ds.n_rows(), cfg.features.len(), "Training partition")
        .limitation("Fold estimates are correlated (they share training rows), so the SD understates the true uncertainty of the mean.")
        .limitation("Cross-validation estimates internal performance only; it is not external validation.");
    let results = cross_validate_folds(train_ds, ytr, cfg, k)?;
    let aucs: Vec<f64> = results.iter().filter_map(|r| r.auroc).collect();
    let briers: Vec<f64> = results.iter().map(|r| r.brier).collect();
    if results.iter().any(|r| r.validation_positives < 5) {
        step.warn("At least one fold has fewer than 5 positive outcomes; its AUROC is very unstable. Consider fewer folds.");
    }
    let (mean_auroc, sd_auroc) = mean_sd(&aucs);
    let (mean_brier, sd_brier) = mean_sd(&briers);
    let cv = CrossValidation {
        folds: k,
        results,
        mean_auroc,
        sd_auroc,
        mean_brier: mean_brier.unwrap_or(f64::NAN),
        sd_brier,
    };
    step.artifacts(serde_json::to_value(&cv).unwrap_or_default());
    step.output(k, 2, "Per-fold validation AUROC and Brier score");
    Ok((cv, step.finish()))
}

// @glassbox:begin folds
/// Fold of each training row: grouped by patient when the configuration names a group column,
/// otherwise stratified by outcome.
fn folds(train_ds: &Dataset, ytr: &[f64], cfg: &PipelineConfig, k: usize) -> Result<Vec<usize>> {
    Ok(match crate::config::group_labels(train_ds, cfg)? {
        Some(groups) => grouped_kfold(ytr, &groups, k, cfg.seed ^ 0xCF),
        None => stratified_kfold(ytr, k, cfg.seed ^ 0xCF),
    })
}
// @glassbox:end folds

// @glassbox:begin cross_validate_folds
fn cross_validate_folds(
    train_ds: &Dataset,
    ytr: &[f64],
    cfg: &PipelineConfig,
    k: usize,
) -> Result<Vec<FoldResult>> {
    let fold_of = folds(train_ds, ytr, cfg, k)?;
    let mut out = Vec::with_capacity(k);
    for fold in 0..k {
        let fit_idx: Vec<usize> = (0..ytr.len()).filter(|&i| fold_of[i] != fold).collect();
        let val_idx: Vec<usize> = (0..ytr.len()).filter(|&i| fold_of[i] == fold).collect();
        let y_fit: Vec<f64> = fit_idx.iter().map(|&i| ytr[i]).collect();
        let y_val: Vec<f64> = val_idx.iter().map(|&i| ytr[i]).collect();
        // Preprocessing is refitted inside each fold so no validation information leaks.
        let (x_fit, x_val, _, _) = fit_transform(
            &train_ds.take_rows(&fit_idx),
            &train_ds.take_rows(&val_idx),
            &cfg.features,
            &cfg.preprocess,
        )?;
        let (model, _) = train(&x_fit.rows, &y_fit, &x_fit.feature_names, &cfg.model)?;
        let p = model.predict_proba_batch(&x_val.rows);
        let brier = p
            .iter()
            .zip(&y_val)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            / p.len() as f64;
        out.push(FoldResult {
            fold: fold + 1,
            train_rows: fit_idx.len(),
            validation_rows: val_idx.len(),
            validation_positives: y_val.iter().filter(|&&v| v == 1.0).count(),
            auroc: auroc(&p, &y_val).map(|a| a.0),
            brier,
        });
    }
    Ok(out)
}
// @glassbox:end cross_validate_folds

/// Cross-validated performance of one candidate penalty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PenaltyResult {
    pub penalty: f64,
    /// Mean held-out log loss across folds (lower is better).
    pub mean_log_loss: f64,
    pub sd_log_loss: Option<f64>,
    pub mean_auroc: Option<f64>,
    /// Mean number of non-zero coefficients (LASSO / elastic net; all for ridge).
    pub mean_nonzero: f64,
}

/// Result of choosing a penalty by cross-validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tuning {
    pub parameter: String,
    pub criterion: String,
    pub folds: usize,
    pub results: Vec<PenaltyResult>,
    pub selected_penalty: f64,
}

fn with_penalty(model: &ModelConfig, v: f64) -> Result<ModelConfig> {
    let mut m = model.clone();
    match &mut m {
        ModelConfig::LogisticRegression { l2, .. } => *l2 = v,
        ModelConfig::ElasticNetLogistic { lambda, .. } => *lambda = v,
        _ => {
            return Err(Error::Config(
                "penalty tuning applies to ridge logistic regression and LASSO / elastic net only"
                    .into(),
            ))
        }
    }
    Ok(m)
}

/// Choose the penalty with the lowest mean held-out log loss in k-fold
/// cross-validation on the training partition, and return the model
/// configuration with that penalty. The test partition is never touched.
pub fn tune_penalty(
    train_ds: &Dataset,
    ytr: &[f64],
    cfg: &PipelineConfig,
    grid: &[f64],
) -> Result<(Tuning, ModelConfig, StepRecord)> {
    let k = cfg.cv_folds;
    if !(2..=20).contains(&k) {
        return Err(Error::Config(
            "penalty tuning needs cross-validation: set cv_folds between 2 and 20".into(),
        ));
    }
    if grid.is_empty() || grid.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return Err(Error::Config(
            "tuning penalties must be a non-empty list of non-negative numbers".into(),
        ));
    }
    let parameter = match &cfg.model {
        ModelConfig::LogisticRegression { .. } => "l2",
        ModelConfig::ElasticNetLogistic { .. } => "lambda",
        _ => "",
    };
    with_penalty(&cfg.model, grid[0])?;
    let mut step = StepBuilder::begin("tune_penalty", "training", &format!("Choose the penalty by {k}-fold cross-validation"))
        .purpose("Pick the amount of shrinkage from the data rather than by hand, using only the training partition.")
        .method(&format!("Training rows are dealt into the same {k} outcome-stratified folds as cross-validation. In each fold, preprocessing is refitted on the other folds; then the model is fitted once per candidate {parameter} and scored on the held-out fold by log loss −mean[y·ln p + (1 − y)·ln(1 − p)] (p clipped to [10⁻¹⁵, 1 − 10⁻¹⁵]). The candidate with the lowest mean log loss is selected (ties go to the larger penalty) and the final model is refitted on the whole training partition with it."))
        .implementation(Implementation::new("rustclinica_engine::cv::tune_penalty_folds", "crates/rustclinica-engine/src/cv.rs", SOURCE))
        .parameters(match &cfg.group_column {
            Some(g) => serde_json::json!({ "parameter": parameter, "candidates": grid, "folds": k, "criterion": "mean held-out log loss", "grouped_by": g }),
            None => serde_json::json!({ "parameter": parameter, "candidates": grid, "folds": k, "criterion": "mean held-out log loss" }),
        })
        .input(train_ds.n_rows(), cfg.features.len(), "Training partition")
        .limitation("The cross-validated AUROC reported for the selected penalty is slightly optimistic, because the same folds chose it; the held-out test set remains an unbiased estimate.");
    let results = tune_penalty_folds(train_ds, ytr, cfg, grid, k)?;
    let best = results
        .iter()
        .min_by(|a, b| {
            a.mean_log_loss
                .total_cmp(&b.mean_log_loss)
                .then(b.penalty.total_cmp(&a.penalty))
        })
        .map(|r| r.penalty)
        .unwrap_or(grid[0]);
    let (lo, hi) = grid
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
            (l.min(*v), h.max(*v))
        });
    if best == lo || best == hi {
        step.warn(format!("The selected {parameter} ({best}) is at the edge of the candidate grid; consider extending the grid."));
    }
    let tuning = Tuning {
        parameter: parameter.to_string(),
        criterion: "mean held-out log loss".to_string(),
        folds: k,
        results,
        selected_penalty: best,
    };
    step.artifacts(serde_json::to_value(&tuning).unwrap_or_default());
    step.output(grid.len(), 3, &format!("Selected {parameter} = {best}"));
    Ok((tuning, with_penalty(&cfg.model, best)?, step.finish()))
}

// @glassbox:begin tune_penalty_folds
fn tune_penalty_folds(
    train_ds: &Dataset,
    ytr: &[f64],
    cfg: &PipelineConfig,
    grid: &[f64],
    k: usize,
) -> Result<Vec<PenaltyResult>> {
    let fold_of = folds(train_ds, ytr, cfg, k)?;
    // losses[c][f], aucs[c][f], nonzero[c][f] for candidate c and fold f
    let mut losses = vec![Vec::with_capacity(k); grid.len()];
    let mut aucs = vec![Vec::with_capacity(k); grid.len()];
    let mut nonzero = vec![Vec::with_capacity(k); grid.len()];
    for fold in 0..k {
        let fit_idx: Vec<usize> = (0..ytr.len()).filter(|&i| fold_of[i] != fold).collect();
        let val_idx: Vec<usize> = (0..ytr.len()).filter(|&i| fold_of[i] == fold).collect();
        let y_fit: Vec<f64> = fit_idx.iter().map(|&i| ytr[i]).collect();
        let y_val: Vec<f64> = val_idx.iter().map(|&i| ytr[i]).collect();
        let (x_fit, x_val, _, _) = fit_transform(
            &train_ds.take_rows(&fit_idx),
            &train_ds.take_rows(&val_idx),
            &cfg.features,
            &cfg.preprocess,
        )?;
        for (c, &v) in grid.iter().enumerate() {
            let mc = with_penalty(&cfg.model, v)?;
            let (model, _) = train(&x_fit.rows, &y_fit, &x_fit.feature_names, &mc)?;
            let p = model.predict_proba_batch(&x_val.rows);
            let ll = p
                .iter()
                .zip(&y_val)
                .map(|(pi, yi)| {
                    let q = pi.clamp(1e-15, 1.0 - 1e-15);
                    -(yi * math::ln(q) + (1.0 - yi) * math::ln(1.0 - q))
                })
                .sum::<f64>()
                / p.len() as f64;
            losses[c].push(ll);
            if let Some(a) = auroc(&p, &y_val) {
                aucs[c].push(a.0);
            }
            nonzero[c].push(match &model {
                TrainedModel::ElasticNetLogistic(m) => m.selected as f64,
                TrainedModel::LogisticRegression(m) => m.coefficients.len() as f64,
                _ => 0.0,
            });
        }
    }
    Ok(grid
        .iter()
        .enumerate()
        .map(|(c, &v)| {
            let (m, sd) = mean_sd(&losses[c]);
            PenaltyResult {
                penalty: v,
                mean_log_loss: m.unwrap_or(f64::NAN),
                sd_log_loss: sd,
                mean_auroc: mean_sd(&aucs[c]).0,
                mean_nonzero: mean_sd(&nonzero[c]).0.unwrap_or(0.0),
            }
        })
        .collect())
}
// @glassbox:end tune_penalty_folds
