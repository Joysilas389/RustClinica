//! External validation: apply a developed model, unchanged, to patients it has
//! never seen (another hospital, a later period) and measure how it performs.
//!
//! Nothing is re-fitted. The development record's cleaning rules, fill values,
//! encodings, scaling and model coefficients are applied exactly as they were
//! frozen. The report compares performance with the development test set,
//! checks how the new cohort's case mix differs, and computes a logistic
//! recalibration that a person may decide to adopt: it is never applied
//! automatically.

use crate::pipeline::{DataSource, ExperimentRecord, Prediction};
use rustclinica_bias::FairnessReport;
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{ColumnKind, Error, Result, ENGINE_VERSION};
use rustclinica_data::{profile_dataset, ColumnProfile, DatasetProfile};
use rustclinica_explainability::explain_instance;
use rustclinica_features::{binary_target, TransformSummary};
use rustclinica_glassbox::{Implementation, StepBuilder, Trace};
use rustclinica_ml::{evaluate, Classifier, Evaluation};
use rustclinica_quality::{assess, clean, CleaningConfig, QualityReport};
use serde::{Deserialize, Serialize};

const SOURCE: &str = include_str!("validation.rs");
const FILE: &str = "crates/rustclinica-engine/src/validation.rs";

/// Version of the [`ValidationReport`] JSON schema.
pub const VALIDATION_SCHEMA_VERSION: u32 = 1;
/// Standardised difference above which a feature's distribution is flagged
/// (the 0.1 convention for covariate balance; Austin, 2009).
pub const SHIFT_FLAG: f64 = 0.10;
/// Absolute change in the missing fraction, or in a category's share, that is flagged.
pub const PROPORTION_FLAG: f64 = 0.10;
/// Fewest events (and non-events) for reasonably precise validation estimates.
pub const MIN_EVENTS: usize = 100;

/// How one feature's distribution differs between development and validation data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureShift {
    pub feature: String,
    pub kind: ColumnKind,
    pub development_missing: f64,
    pub validation_missing: f64,
    /// Numeric: development and validation medians.
    pub development_median: Option<f64>,
    pub validation_median: Option<f64>,
    /// Numeric: robust standardised difference (median difference over the pooled
    /// IQR-based standard deviation). Categorical: the largest absolute
    /// difference in a category's share.
    pub difference: Option<f64>,
    pub flagged: bool,
    pub note: String,
}

/// Differences in the patients themselves, which explain much of any change in performance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseMix {
    pub development_prevalence: f64,
    pub validation_prevalence: f64,
    pub features: Vec<FeatureShift>,
}

/// One metric, development test set versus validation cohort.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricComparison {
    pub metric: String,
    pub development: Option<f64>,
    pub validation: Option<f64>,
}

/// A recalibration the evidence suggests, for a person to consider. Not applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recalibration {
    /// Observed events divided by the sum of predicted risks (ideal 1).
    pub observed_expected_ratio: Option<f64>,
    /// logit p_new = intercept + slope · logit p, fitted on the validation cohort.
    pub intercept: Option<f64>,
    pub slope: Option<f64>,
    pub recommended: bool,
    pub note: String,
}

/// Result of validating a developed model on a new cohort.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub schema_version: u32,
    pub engine_version: String,
    /// SHA-256 of the model's results hash, the validation dataset hash and the engine version.
    pub validation_id: String,
    pub experiment_id: String,
    pub model_results_sha256: String,
    pub model_name: String,
    pub dataset_sha256: String,
    pub profile: DatasetProfile,
    pub quality: QualityReport,
    pub evaluation: Evaluation,
    pub comparison: Vec<MetricComparison>,
    pub case_mix: CaseMix,
    pub recalibration: Recalibration,
    pub transform: TransformSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fairness: Option<FairnessReport>,
    pub warnings: Vec<String>,
    pub predictions: Vec<Prediction>,
    pub trace: Trace,
    /// SHA-256 of every deterministic field (timings zeroed).
    pub results_sha256: String,
}

fn model_name(r: &ExperimentRecord) -> String {
    use rustclinica_ml::ModelConfig as M;
    match &r.config.model {
        M::LogisticRegression { .. } => "Logistic regression (ridge)",
        M::ElasticNetLogistic { alpha, .. } if *alpha >= 1.0 => "LASSO logistic regression",
        M::ElasticNetLogistic { .. } => "Elastic-net logistic regression",
        M::DecisionTree { .. } => "Decision tree",
        M::RandomForest { .. } => "Random forest",
        M::GradientBoosting { .. } => "Gradient boosting",
        M::NeuralNet { .. } => "Neural network (MLP)",
    }
    .to_string()
}

// @glassbox:begin case_mix
/// Compare each feature's distribution in the development and validation data.
/// Both profiles describe the raw data before cleaning, so they are comparable;
/// medians and interquartile ranges keep the comparison robust to the
/// implausible values that cleaning would later remove.
pub fn case_mix(
    dev: &DatasetProfile,
    val: &DatasetProfile,
    features: &[String],
) -> Vec<FeatureShift> {
    let find =
        |p: &DatasetProfile, f: &str| p.column_profiles.iter().find(|c| c.name == f).cloned();
    let frac = |c: &ColumnProfile| {
        if c.n == 0 {
            0.0
        } else {
            c.missing as f64 / c.n as f64
        }
    };
    let mut out = vec![];
    for f in features {
        let (Some(d), Some(v)) = (find(dev, f), find(val, f)) else {
            continue;
        };
        let (dm, vm) = (frac(&d), frac(&v));
        let mut notes = vec![];
        let difference = match d.kind {
            ColumnKind::Numeric => match (d.median, v.median, d.q1, d.q3, v.q1, v.q3) {
                (Some(a), Some(b), Some(dq1), Some(dq3), Some(vq1), Some(vq3)) => {
                    // IQR / 1.349 estimates the standard deviation of a normal distribution.
                    let sd_d = (dq3 - dq1) / 1.349;
                    let sd_v = (vq3 - vq1) / 1.349;
                    let pooled = ((sd_d * sd_d + sd_v * sd_v) / 2.0).sqrt();
                    (pooled > 1e-12).then(|| (b - a) / pooled)
                }
                _ => None,
            },
            ColumnKind::Categorical => {
                let share = |c: &ColumnProfile| {
                    let total: usize = c.top_values.iter().map(|(_, k)| k).sum();
                    c.top_values
                        .iter()
                        .map(|(l, k)| (l.clone(), *k as f64 / total.max(1) as f64))
                        .collect::<Vec<_>>()
                };
                let (sd_, sv) = (share(&d), share(&v));
                let get = |s: &[(String, f64)], l: &str| {
                    s.iter().find(|(x, _)| x == l).map_or(0.0, |(_, p)| *p)
                };
                let mut levels: Vec<&String> =
                    sd_.iter().chain(sv.iter()).map(|(l, _)| l).collect();
                levels.sort();
                levels.dedup();
                let mut worst: Option<(f64, String)> = None;
                for l in levels {
                    let diff = get(&sv, l) - get(&sd_, l);
                    if worst.as_ref().map_or(true, |(w, _)| diff.abs() > w.abs()) {
                        worst = Some((diff, l.clone()));
                    }
                }
                worst.map(|(diff, l)| {
                    notes.push(format!(
                        "largest change: '{l}' {:+.0} percentage points",
                        diff * 100.0
                    ));
                    diff.abs()
                })
            }
        };
        let shift_flag = difference.is_some_and(|x| x.abs() > SHIFT_FLAG);
        let missing_flag = (vm - dm).abs() > PROPORTION_FLAG;
        if missing_flag {
            notes.push(format!("missing {:.0}% → {:.0}%", dm * 100.0, vm * 100.0));
        }
        out.push(FeatureShift {
            feature: f.clone(),
            kind: d.kind,
            development_missing: dm,
            validation_missing: vm,
            development_median: d.median,
            validation_median: v.median,
            difference,
            flagged: shift_flag || missing_flag,
            note: notes.join("; "),
        });
    }
    out
}
// @glassbox:end case_mix

/// Validate the model in `record`, unchanged, on a new dataset.
///
/// The new data must contain the outcome column and every feature column used
/// in development, with the same names and units. Subgroup columns are used
/// when present.
pub fn validate_model_source(
    src: DataSource,
    record: &ExperimentRecord,
) -> Result<ValidationReport> {
    let cfg = &record.config;
    let mut trace = Trace::default();
    let mut warnings = vec![];
    let dataset_sha256 = sha256_hex(src.bytes());
    if dataset_sha256 == record.dataset_sha256 {
        warnings.push(
            "This is the development dataset, so this is not an external validation.".to_string(),
        );
    }

    let (raw, s) = src.load()?;
    trace.push(s);
    let missing: Vec<&String> = cfg
        .features
        .iter()
        .chain([&cfg.target])
        .filter(|c| raw.index_of(c).is_err())
        .collect();
    if !missing.is_empty() {
        return Err(Error::Config(format!(
            "the validation data lack column(s) the model needs: {}",
            missing
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let profile = profile_dataset(&raw);
    let (quality, s) = assess(&raw, &cfg.plausibility_rules, &cfg.id_columns);
    trace.push(s);

    let cleaning = CleaningConfig {
        drop_duplicates: cfg.drop_duplicates,
        ignore_for_duplicates: cfg.id_columns.clone(),
        plausibility_rules: cfg.plausibility_rules.clone(),
        implausible_action: cfg.implausible_action,
        require_present: vec![cfg.target.clone()],
    };
    let (data, s) = clean(&raw, &cleaning)?;
    trace.push(s);
    let y = binary_target(&data, &cfg.target, &cfg.positive_label)?;

    let mut tstep = StepBuilder::begin("apply_frozen_preprocessing", "preprocessing", "Apply the development preprocessing, unchanged")
        .purpose("Turn the new patients' data into model inputs exactly as during development, so that the model is tested as it would be used.")
        .method("Every transformation parameter comes from the development record: missing numeric values get the development fill value (with the same missingness indicators), categories use the development reference level and indicator columns, and scaling uses the development mean and standard deviation. Categories not seen in development map to the reference level and are reported.")
        .implementation(Implementation::new("rustclinica_features::preprocess::FittedPreprocessor::transform", "crates/rustclinica-features/src/preprocess.rs", rustclinica_features::preprocess::SOURCE))
        .parameters(serde_json::to_value(&record.preprocessor.config).unwrap_or_default())
        .input(data.n_rows(), cfg.features.len(), "Cleaned validation cohort")
        .limitation("Fill values learned in one hospital may not suit another, especially when a variable is missing for different reasons.");
    let (x, transform) = record.preprocessor.transform(&data)?;
    for (col, levels) in &transform.unseen_categories {
        let total: usize = levels.iter().map(|(_, k)| k).sum();
        let msg = format!(
            "{total} value(s) of '{col}' were categories not seen in development ({}); they were treated as the reference level.",
            levels.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>().join(", ")
        );
        tstep.warn(msg.clone());
        warnings.push(msg);
    }
    tstep.artifacts(serde_json::to_value(&transform).unwrap_or_default());
    tstep.output(
        x.rows.len(),
        x.feature_names.len(),
        "Validation design matrix",
    );
    trace.push(tstep.finish());

    let p = record.model.predict_proba_batch(&x.rows);
    let (evaluation, mut s) = evaluate(&p, &y, cfg.threshold, "validation");
    let events = y.iter().filter(|v| **v == 1.0).count();
    let non_events = y.len() - events;
    if events < MIN_EVENTS || non_events < MIN_EVENTS {
        let msg = format!(
            "{events} events and {non_events} non-events: validation studies should have at least {MIN_EVENTS} of each, so these estimates are imprecise."
        );
        s.warnings.push(msg.clone());
        warnings.push(msg);
    }
    trace.push(s);

    let dev = &record.test_evaluation;
    let comparison = vec![
        MetricComparison {
            metric: "AUROC".into(),
            development: dev.auroc,
            validation: evaluation.auroc,
        },
        MetricComparison {
            metric: "Brier score".into(),
            development: Some(dev.brier),
            validation: Some(evaluation.brier),
        },
        MetricComparison {
            metric: "Calibration slope".into(),
            development: dev.calibration_slope,
            validation: evaluation.calibration_slope,
        },
        MetricComparison {
            metric: "Calibration intercept".into(),
            development: dev.calibration_intercept,
            validation: evaluation.calibration_intercept,
        },
        MetricComparison {
            metric: "Mean predicted − observed".into(),
            development: Some(dev.calibration_in_the_large),
            validation: Some(evaluation.calibration_in_the_large),
        },
        MetricComparison {
            metric: "Sensitivity".into(),
            development: dev.sensitivity.value,
            validation: evaluation.sensitivity.value,
        },
        MetricComparison {
            metric: "Specificity".into(),
            development: dev.specificity.value,
            validation: evaluation.specificity.value,
        },
        MetricComparison {
            metric: "Outcome prevalence".into(),
            development: Some(dev.prevalence),
            validation: Some(evaluation.prevalence),
        },
    ];
    if let (Some(a), Some(b)) = (dev.auroc, evaluation.auroc) {
        if a - b > 0.05 {
            warnings.push(format!(
                "AUROC fell from {a:.3} in development to {b:.3} in validation."
            ));
        }
    }

    let expected: f64 = p.iter().sum();
    let oe = (expected > 0.0).then(|| events as f64 / expected);
    let slope = evaluation.calibration_slope;
    let miscalibrated = oe.is_some_and(|r| !(0.8..=1.25).contains(&r))
        || slope.is_some_and(|b| !(0.8..=1.2).contains(&b));
    let recalibration = Recalibration {
        observed_expected_ratio: oe,
        intercept: evaluation.calibration_intercept,
        slope,
        recommended: miscalibrated,
        note: if miscalibrated {
            "Predicted risks do not match observed rates in this cohort (O/E outside 0.8–1.25 or slope outside 0.8–1.2). Recalibrating with the intercept and slope above would keep the ranking of patients and correct the risk levels. RustClinica does not apply it: updating a model for a new setting is a decision for the research team and governance."
        } else {
            "Calibration is within the usual tolerances (O/E 0.8–1.25, slope 0.8–1.2); no recalibration is suggested."
        }
        .to_string(),
    };
    if miscalibrated {
        warnings.push(
            "The model is miscalibrated in this cohort; see the suggested recalibration."
                .to_string(),
        );
    }

    let development_prevalence = {
        let (a, b) = (&record.train_evaluation, &record.test_evaluation);
        (a.prevalence * a.n as f64 + b.prevalence * b.n as f64) / (a.n + b.n).max(1) as f64
    };
    let mut cstep = StepBuilder::begin("case_mix", "validation", "Compare case mix with development")
        .purpose("Show how the new patients differ from the development patients, since differences in case mix explain much of any change in performance.")
        .method(&format!("For each feature, numeric columns are compared by the robust standardised difference (validation median − development median) / pooled SD, with SD estimated as IQR / 1.349 in each cohort; categorical columns by the largest absolute change in a category's share. Differences above {SHIFT_FLAG}, or a change of more than {:.0} percentage points in the missing fraction, are flagged. Both cohorts are profiled before cleaning.", PROPORTION_FLAG * 100.0))
        .implementation(Implementation::new("rustclinica_engine::validation::case_mix", FILE, SOURCE))
        .input(raw.n_rows(), cfg.features.len(), "Development and validation profiles")
        .limitation("Marginal comparisons can miss differences in how features combine; a flagged feature is a prompt to investigate, not proof that the model is unsuitable.");
    let features = case_mix(&record.profile, &profile, &cfg.features);
    let flagged: Vec<&str> = features
        .iter()
        .filter(|f| f.flagged)
        .map(|f| f.feature.as_str())
        .collect();
    if !flagged.is_empty() {
        let msg = format!(
            "Case mix differs from development in: {}.",
            flagged.join(", ")
        );
        cstep.warn(msg.clone());
        warnings.push(msg);
    }
    cstep.artifacts(serde_json::to_value(&features).unwrap_or_default());
    cstep.output(features.len(), 1, "One comparison per feature");
    trace.push(cstep.finish());
    let case_mix = CaseMix {
        development_prevalence,
        validation_prevalence: evaluation.prevalence,
        features,
    };

    let specs: Vec<_> = cfg
        .subgroups
        .iter()
        .filter(|s| rustclinica_bias::validate_spec(s, &data).is_ok())
        .cloned()
        .collect();
    let fairness = if specs.is_empty() {
        None
    } else {
        let (f, s) = rustclinica_bias::subgroup_analysis(&data, &p, &y, cfg.threshold, &specs)?;
        trace.push(s);
        Some(f)
    };

    let predictions = x
        .rows
        .iter()
        .zip(&x.row_ids)
        .zip(y.iter().zip(&p))
        .map(|((xi, rid), (yi, pi))| Prediction {
            row_id: *rid,
            outcome: *yi,
            probability: *pi,
            explanation: explain_instance(&record.model, xi, &x.feature_names),
        })
        .collect();

    let validation_id = sha256_hex(
        format!(
            "{}\n{dataset_sha256}\n{ENGINE_VERSION}",
            record.results_sha256
        )
        .as_bytes(),
    );
    let mut report = ValidationReport {
        schema_version: VALIDATION_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        validation_id,
        experiment_id: record.experiment_id.clone(),
        model_results_sha256: record.results_sha256.clone(),
        model_name: model_name(record),
        dataset_sha256,
        profile,
        quality,
        evaluation,
        comparison,
        case_mix,
        recalibration,
        transform,
        fairness,
        warnings,
        predictions,
        trace,
        results_sha256: String::new(),
    };
    report.results_sha256 = validation_hash(&report);
    Ok(report)
}

/// Validate on CSV text.
pub fn validate_model(csv: &str, record: &ExperimentRecord) -> Result<ValidationReport> {
    validate_model_source(DataSource::Csv(csv), record)
}

/// Hash of all deterministic content of a report (timings and the hash field excluded).
pub fn validation_hash(r: &ValidationReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{default_config, run_pipeline, sample};
    use rustclinica_data::{read_csv, IngestOptions};

    fn developed() -> ExperimentRecord {
        let csv = sample::generate();
        let (d, _) = read_csv(&csv, &IngestOptions::default()).unwrap();
        run_pipeline(&csv, &default_config(&d)).unwrap()
    }

    #[test]
    fn external_cohort_keeps_discrimination_but_is_miscalibrated() {
        let rec = developed();
        let v = validate_model(&sample::generate_external(), &rec).unwrap();
        let auc = v.evaluation.auroc.unwrap();
        assert!(auc > 0.7, "auroc {auc}");
        assert!(v.recalibration.recommended, "{:?}", v.recalibration);
        assert!(v.recalibration.observed_expected_ratio.unwrap() > 1.25);
        let age = v
            .case_mix
            .features
            .iter()
            .find(|f| f.feature == "age")
            .unwrap();
        assert!(age.flagged && age.difference.unwrap() > 0.0);
        assert!(v.case_mix.validation_prevalence > v.case_mix.development_prevalence);
        assert_eq!(v.predictions.len(), v.evaluation.n);
        assert_eq!(v.experiment_id, rec.experiment_id);
    }

    #[test]
    fn validation_is_deterministic() {
        let rec = developed();
        let ext = sample::generate_external();
        let a = validate_model(&ext, &rec).unwrap();
        let b = validate_model(&ext, &rec).unwrap();
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.validation_id, b.validation_id);
    }

    #[test]
    fn missing_feature_column_is_an_error() {
        let rec = developed();
        let ext = sample::generate_external().replace("lactate,", "lact,");
        let e = validate_model(&ext, &rec).unwrap_err().to_string();
        assert!(e.contains("lactate"), "{e}");
    }

    #[test]
    fn development_data_is_called_out() {
        let rec = developed();
        let v = validate_model(&sample::generate(), &rec).unwrap();
        assert!(v
            .warnings
            .iter()
            .any(|w| w.contains("not an external validation")));
    }
}
