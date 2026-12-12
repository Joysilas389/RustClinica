//! Imputation, categorical encoding and scaling, fitted on training data only.

use rustclinica_core::{Column, Dataset, Error, Result, Value};
use rustclinica_data::stats::{mean, present_sorted, quantile_sorted, sd};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord, ValueChange};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// This file's source, for GlassBox records.
pub const SOURCE: &str = include_str!("preprocess.rs");
const FILE: &str = "crates/rustclinica-features/src/preprocess.rs";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Imputation {
    Median,
    Mean,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scaling {
    Standardize,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreprocessConfig {
    pub imputation: Imputation,
    /// Add a 0/1 `<name>__missing` feature for numeric columns with missing training values.
    pub add_missing_indicators: bool,
    pub scaling: Scaling,
}

/// Frozen transformation parameters for one input column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FeatureTransform {
    Numeric {
        column: String,
        fill: f64,
        indicator: bool,
        center: f64,
        scale: f64,
    },
    Categorical {
        column: String,
        reference: String,
        levels: Vec<String>,
    },
}

/// All fitted parameters; applying it to new data reproduces the training transform exactly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FittedPreprocessor {
    pub config: PreprocessConfig,
    pub transforms: Vec<FeatureTransform>,
    pub feature_names: Vec<String>,
}

/// Row-major numeric design matrix with lineage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignMatrix {
    pub feature_names: Vec<String>,
    pub rows: Vec<Vec<f64>>,
    pub row_ids: Vec<usize>,
}

const MISSING_LEVEL: &str = "(missing)";

// @glassbox:begin fit_imputation
fn fit_imputation(train: &[Option<f64>], method: Imputation) -> Option<f64> {
    let s = present_sorted(train);
    match method {
        Imputation::Median => quantile_sorted(&s, 0.5),
        Imputation::Mean => mean(&s),
    }
}
// @glassbox:end fit_imputation

// @glassbox:begin fit_encoding
/// Levels sorted by descending training frequency (ties by name). The most frequent
/// level is the reference category and gets no indicator column. Missing values
/// form their own level so missingness is never silently merged with a real category.
fn fit_encoding(train: &[Option<String>]) -> (String, Vec<String>) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for v in train {
        *counts
            .entry(v.clone().unwrap_or_else(|| MISSING_LEVEL.to_string()))
            .or_default() += 1;
    }
    let mut levels: Vec<(String, usize)> = counts.into_iter().collect();
    levels.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let reference = levels[0].0.clone();
    (
        reference,
        levels.into_iter().skip(1).map(|(l, _)| l).collect(),
    )
}
// @glassbox:end fit_encoding

// @glassbox:begin fit_standardizer
/// z = (x − mean_train) / sd_train, with sd = 1 for constant features.
fn fit_standardizer(train_values: &[f64]) -> (f64, f64) {
    let m = mean(train_values).unwrap_or(0.0);
    let s = sd(train_values).filter(|s| *s > 1e-12).unwrap_or(1.0);
    (m, s)
}
// @glassbox:end fit_standardizer

/// Fit preprocessing on `train` and apply it to `train` and `test`.
///
/// Returns the train and test design matrices, the fitted preprocessor and three
/// GlassBox step records (imputation, encoding, scaling).
#[allow(clippy::needless_range_loop)]
pub fn fit_transform(
    train: &Dataset,
    test: &Dataset,
    features: &[String],
    cfg: &PreprocessConfig,
) -> Result<(
    DesignMatrix,
    DesignMatrix,
    FittedPreprocessor,
    Vec<StepRecord>,
)> {
    if features.is_empty() {
        return Err(Error::Config("no feature columns selected".into()));
    }
    let mut imp = StepBuilder::begin("impute", "preprocessing", "Impute missing numeric values")
        .purpose("Models need complete numeric inputs. Fill values are learned from the training partition only, so no test information leaks into training.")
        .method(match cfg.imputation {
            Imputation::Median => "Each numeric feature's missing values are replaced by the training-partition median (type-7 quantile at p = 0.5). Optionally a binary missingness indicator is added so the model can learn from the fact that a value was not recorded.",
            Imputation::Mean => "Each numeric feature's missing values are replaced by the training-partition arithmetic mean. Optionally a binary missingness indicator is added.",
        })
        .implementation(Implementation::new("rustclinica_features::preprocess::fit_imputation", FILE, SOURCE))
        .parameters(serde_json::json!({ "imputation": cfg.imputation, "add_missing_indicators": cfg.add_missing_indicators }))
        .input(train.n_rows() + test.n_rows(), features.len(), "Train + test partitions")
        .limitation("Single imputation understates uncertainty; multiple imputation is planned.")
        .limitation("Median/mean imputation assumes values are missing at random conditional on the indicator; informative missingness can bias estimates.");
    let mut enc = StepBuilder::begin("encode", "preprocessing", "One-hot encode categorical features")
        .purpose("Represent categories as numeric indicator columns, with the most frequent training category as the reference level.")
        .method("For a categorical feature with training levels L₀ (most frequent, reference), L₁…Lₖ, create k columns x_j = 1[value = L_j]. Test values unseen in training map to the reference (all zeros) and are counted as a warning.")
        .implementation(Implementation::new("rustclinica_features::preprocess::fit_encoding", FILE, SOURCE))
        .parameters(serde_json::json!({ "missing_level": MISSING_LEVEL, "reference": "most frequent training level" }))
        .input(train.n_rows() + test.n_rows(), features.len(), "Imputed partitions");
    let mut scl = StepBuilder::begin("scale", "preprocessing", "Scale numeric features")
        .purpose("Put numeric features on comparable scales so the regularisation penalty treats them evenly and coefficients are per-standard-deviation.")
        .method(match cfg.scaling {
            Scaling::Standardize => "z = (x − μ_train) / σ_train using the training mean and sample standard deviation (n − 1). Indicator columns are not scaled.",
            Scaling::None => "No scaling applied (identity transform).",
        })
        .implementation(Implementation::new("rustclinica_features::preprocess::fit_standardizer", FILE, SOURCE))
        .parameters(serde_json::json!({ "scaling": cfg.scaling }))
        .input(train.n_rows() + test.n_rows(), features.len(), "Encoded partitions");

    let mut transforms = vec![];
    let mut feature_names = vec![];
    let mut imp_art = serde_json::Map::new();
    let mut enc_art = serde_json::Map::new();
    let mut scl_art = serde_json::Map::new();
    for f in features {
        match train.column(f)? {
            Column::Numeric(v) => {
                let fill = fit_imputation(v, cfg.imputation).ok_or_else(|| {
                    Error::InsufficientData(format!(
                        "feature '{f}' has no observed training values"
                    ))
                })?;
                let indicator = cfg.add_missing_indicators && v.iter().any(|x| x.is_none());
                let filled: Vec<f64> = v.iter().map(|x| x.unwrap_or(fill)).collect();
                let (center, scale) = match cfg.scaling {
                    Scaling::Standardize => fit_standardizer(&filled),
                    Scaling::None => (0.0, 1.0),
                };
                imp_art.insert(f.clone(), serde_json::json!({ "fill_value": fill, "missing_in_train": v.iter().filter(|x| x.is_none()).count(), "indicator_added": indicator }));
                scl_art.insert(
                    f.clone(),
                    serde_json::json!({ "mean": center, "sd": scale }),
                );
                feature_names.push(f.clone());
                if indicator {
                    feature_names.push(format!("{f}__missing"));
                }
                transforms.push(FeatureTransform::Numeric {
                    column: f.clone(),
                    fill,
                    indicator,
                    center,
                    scale,
                });
            }
            Column::Categorical(v) => {
                let (reference, levels) = fit_encoding(v);
                enc_art.insert(
                    f.clone(),
                    serde_json::json!({ "reference": reference, "indicator_levels": levels }),
                );
                for l in &levels {
                    feature_names.push(format!("{f}={l}"));
                }
                transforms.push(FeatureTransform::Categorical {
                    column: f.clone(),
                    reference,
                    levels,
                });
            }
        }
    }
    let fitted = FittedPreprocessor {
        config: cfg.clone(),
        transforms,
        feature_names: feature_names.clone(),
    };
    let mut unseen = 0usize;
    let mut apply = |d: &Dataset, part: &str, imp: &mut StepBuilder| -> Result<DesignMatrix> {
        let mut rows = vec![Vec::with_capacity(feature_names.len()); d.n_rows()];
        for t in &fitted.transforms {
            match t {
                FeatureTransform::Numeric {
                    column,
                    fill,
                    indicator,
                    center,
                    scale,
                } => {
                    let v = d.column(column)?.as_numeric().ok_or_else(|| {
                        Error::Config(format!("'{column}' changed type between partitions"))
                    })?;
                    for (i, x) in v.iter().enumerate() {
                        if x.is_none() {
                            imp.change(ValueChange {
                                row_id: d.row_ids()[i],
                                column: column.clone(),
                                original: Value::Missing,
                                new: Value::Number(*fill),
                                reason: format!(
                                    "{part} partition: filled with training {:?}",
                                    cfg.imputation
                                )
                                .to_lowercase(),
                            });
                        }
                        rows[i].push((x.unwrap_or(*fill) - center) / scale);
                        if *indicator {
                            rows[i].push(if x.is_none() { 1.0 } else { 0.0 });
                        }
                    }
                }
                FeatureTransform::Categorical { column, levels, .. } => {
                    let v = d.column(column)?;
                    for i in 0..d.n_rows() {
                        let val = match v.value(i) {
                            Value::Missing => MISSING_LEVEL.to_string(),
                            other => other.to_string(),
                        };
                        let known = levels.contains(&val) || t_reference(t) == val;
                        if !known {
                            unseen += 1;
                        }
                        for l in levels {
                            rows[i].push(if *l == val { 1.0 } else { 0.0 });
                        }
                    }
                }
            }
        }
        Ok(DesignMatrix {
            feature_names: feature_names.clone(),
            rows,
            row_ids: d.row_ids().to_vec(),
        })
    };
    let xtr = apply(train, "train", &mut imp)?;
    let xte = apply(test, "test", &mut imp)?;
    if unseen > 0 {
        enc.warn(format!("{unseen} test values had categories unseen in training and were mapped to the reference level."));
    }
    imp.artifacts(serde_json::Value::Object(imp_art));
    enc.artifacts(serde_json::Value::Object(enc_art));
    scl.artifacts(serde_json::Value::Object(scl_art));
    let n = xtr.rows.len() + xte.rows.len();
    imp.output(n, features.len(), "Numeric features complete");
    enc.output(
        n,
        feature_names.len(),
        "Categorical features expanded to indicators",
    );
    scl.output(
        n,
        feature_names.len(),
        "Model-ready design matrices (Layer 3)",
    );
    Ok((
        xtr,
        xte,
        fitted,
        vec![imp.finish(), enc.finish(), scl.finish()],
    ))
}

/// What happened when a frozen preprocessor was applied to new data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TransformSummary {
    /// Missing values filled with the development fill value, per numeric column.
    pub imputed: BTreeMap<String, usize>,
    /// Categories not seen in development, per column: (value, count). They are
    /// mapped to the reference level, as during development.
    pub unseen_categories: BTreeMap<String, Vec<(String, usize)>>,
}

impl FittedPreprocessor {
    /// Apply the frozen transformation to a new dataset (for example an external
    /// validation cohort). Nothing is re-fitted: fill values, reference levels,
    /// indicator columns, means and standard deviations all come from development.
    // @glassbox:begin transform
    pub fn transform(&self, d: &Dataset) -> Result<(DesignMatrix, TransformSummary)> {
        let mut rows = vec![Vec::with_capacity(self.feature_names.len()); d.n_rows()];
        let mut summary = TransformSummary::default();
        for t in &self.transforms {
            match t {
                FeatureTransform::Numeric {
                    column,
                    fill,
                    indicator,
                    center,
                    scale,
                } => {
                    let v = d.column(column)?.as_numeric().ok_or_else(|| {
                        Error::Config(format!(
                            "'{column}' was numeric in development but is not numeric in the new data"
                        ))
                    })?;
                    let mut filled = 0;
                    for (i, x) in v.iter().enumerate() {
                        filled += usize::from(x.is_none());
                        rows[i].push((x.unwrap_or(*fill) - center) / scale);
                        if *indicator {
                            rows[i].push(if x.is_none() { 1.0 } else { 0.0 });
                        }
                    }
                    if filled > 0 {
                        summary.imputed.insert(column.clone(), filled);
                    }
                }
                FeatureTransform::Categorical {
                    column,
                    reference,
                    levels,
                } => {
                    let v = d.column(column)?;
                    let mut unseen: BTreeMap<String, usize> = BTreeMap::new();
                    for (i, row) in rows.iter_mut().enumerate() {
                        let val = match v.value(i) {
                            Value::Missing => MISSING_LEVEL.to_string(),
                            other => other.to_string(),
                        };
                        if !levels.contains(&val) && *reference != val {
                            *unseen.entry(val.clone()).or_default() += 1;
                        }
                        for l in levels {
                            row.push(if *l == val { 1.0 } else { 0.0 });
                        }
                    }
                    if !unseen.is_empty() {
                        summary
                            .unseen_categories
                            .insert(column.clone(), unseen.into_iter().collect());
                    }
                }
            }
        }
        let x = DesignMatrix {
            feature_names: self.feature_names.clone(),
            rows,
            row_ids: d.row_ids().to_vec(),
        };
        Ok((x, summary))
    }
    // @glassbox:end transform
}

fn t_reference(t: &FeatureTransform) -> String {
    match t {
        FeatureTransform::Categorical { reference, .. } => reference.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_data::{read_csv, IngestOptions};

    fn parts() -> (Dataset, Dataset) {
        let (d, _) = read_csv(
            "x,c\n1,a\n2,a\n,b\n3,a\n100,z\n,b\n",
            &IngestOptions::default(),
        )
        .unwrap();
        (d.take_rows(&[0, 1, 2, 3]), d.take_rows(&[4, 5]))
    }

    #[test]
    fn frozen_transform_matches_fit_and_reports_unseen() {
        let (tr, te) = parts();
        let cfg = PreprocessConfig {
            imputation: Imputation::Median,
            add_missing_indicators: true,
            scaling: Scaling::Standardize,
        };
        let names = vec!["x".to_string(), "c".to_string()];
        let (_, xte, fitted, _) = fit_transform(&tr, &te, &names, &cfg).unwrap();
        let (again, summary) = fitted.transform(&te).unwrap();
        assert_eq!(again, xte);
        assert_eq!(summary.imputed.get("x"), Some(&1));
        assert_eq!(summary.unseen_categories["c"], vec![("z".to_string(), 1)]);
    }

    #[test]
    fn fits_on_train_only() {
        let (tr, te) = parts();
        let cfg = PreprocessConfig {
            imputation: Imputation::Median,
            add_missing_indicators: true,
            scaling: Scaling::None,
        };
        let (xtr, xte, fitted, steps) =
            fit_transform(&tr, &te, &["x".into(), "c".into()], &cfg).unwrap();
        assert_eq!(fitted.feature_names, vec!["x", "x__missing", "c=b"]);
        // training median of [1,2,3] = 2; the 100 in test must not affect it
        assert_eq!(xtr.rows[2], vec![2.0, 1.0, 1.0]);
        assert_eq!(xte.rows[1], vec![2.0, 1.0, 1.0]);
        // unseen 'z' maps to reference
        assert_eq!(xte.rows[0], vec![100.0, 0.0, 0.0]);
        assert_eq!(steps[1].warnings.len(), 1);
        assert_eq!(steps[0].value_changes_total, 2);
        assert!(steps.iter().all(|s| s
            .implementation
            .iter()
            .all(|i| !i.source.contains("not found"))));
    }

    #[test]
    fn standardizes_with_train_stats() {
        let (tr, te) = parts();
        let cfg = PreprocessConfig {
            imputation: Imputation::Mean,
            add_missing_indicators: false,
            scaling: Scaling::Standardize,
        };
        let (xtr, _, _, _) = fit_transform(&tr, &te, &["x".into()], &cfg).unwrap();
        let col: Vec<f64> = xtr.rows.iter().map(|r| r[0]).collect();
        let m = col.iter().sum::<f64>() / col.len() as f64;
        assert!(m.abs() < 1e-12);
    }
}
