//! Stratified k-fold cross-validation on the training partition.

use crate::config::PipelineConfig;
use rustclinica_core::{Dataset, Error, Result};
use rustclinica_features::split::SPLIT_SOURCE;
use rustclinica_features::{fit_transform, stratified_kfold};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_ml::metrics::auroc;
use rustclinica_ml::{train, Classifier};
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
        .implementation(Implementation::new("rustclinica_features::split::stratified_kfold", "crates/rustclinica-features/src/split.rs", SPLIT_SOURCE))
        .implementation(Implementation::new("rustclinica_engine::cv::cross_validate_folds", "crates/rustclinica-engine/src/cv.rs", SOURCE))
        .parameters(serde_json::json!({ "folds": k, "seed": cfg.seed ^ 0xCF, "stratified_by": "outcome" }))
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

// @glassbox:begin cross_validate_folds
fn cross_validate_folds(
    train_ds: &Dataset,
    ytr: &[f64],
    cfg: &PipelineConfig,
    k: usize,
) -> Result<Vec<FoldResult>> {
    let fold_of = stratified_kfold(ytr, k, cfg.seed ^ 0xCF);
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
