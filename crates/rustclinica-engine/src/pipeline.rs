//! End-to-end pipeline execution and experiment records.

use crate::config::{default_config, PipelineConfig};
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::Dataset;
use rustclinica_core::{Error, Result, ENGINE_VERSION};
use rustclinica_data::{profile_dataset, read_csv, read_parquet, DatasetProfile, IngestOptions};
use rustclinica_glassbox::StepRecord;

/// Raw input data. The dataset hash is always computed over these exact bytes.
#[derive(Debug, Clone, Copy)]
pub enum DataSource<'a> {
    Csv(&'a str),
    Parquet(&'a [u8]),
}

impl DataSource<'_> {
    pub fn bytes(&self) -> &[u8] {
        match self {
            DataSource::Csv(s) => s.as_bytes(),
            DataSource::Parquet(b) => b,
        }
    }
    /// Parse into the original dataset (Layer 1) with its GlassBox ingestion record.
    pub fn load(&self) -> Result<(Dataset, StepRecord)> {
        match self {
            DataSource::Csv(s) => read_csv(s, &IngestOptions::default()),
            DataSource::Parquet(b) => read_parquet(b),
        }
    }
}
use rustclinica_explainability::{
    explain_instance, permutation_importance, FeatureImportance, LocalExplanation,
};
use rustclinica_features::{
    binary_target, fit_transform, grouped_split, stratified_split, FittedPreprocessor,
};
use rustclinica_glassbox::{Implementation, StepBuilder, Trace};
use rustclinica_ml::{evaluate, train, Classifier, Evaluation, TrainedModel};
use rustclinica_quality::{assess, clean, CleaningConfig, QualityReport};
use serde::{Deserialize, Serialize};

/// Version of the [`ExperimentRecord`] JSON schema.
pub const RECORD_SCHEMA_VERSION: u32 = 1;

/// Engine version string recorded in experiment records.
pub const ENGINE_VERSION_STR: &str = ENGINE_VERSION;

/// Result of inspecting a dataset before configuring a run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inspection {
    pub dataset_sha256: String,
    pub profile: DatasetProfile,
    pub quality: QualityReport,
    pub suggested_config: PipelineConfig,
}

/// Inspect a CSV dataset: profile, quality assessment and a suggested configuration.
pub fn inspect(csv: &str) -> Result<Inspection> {
    inspect_source(DataSource::Csv(csv))
}

/// Inspect a dataset from any supported source.
pub fn inspect_source(src: DataSource) -> Result<Inspection> {
    let (d, _) = src.load()?;
    let cfg = default_config(&d);
    let (quality, _) = assess(&d, &cfg.plausibility_rules, &cfg.id_columns);
    Ok(Inspection {
        dataset_sha256: sha256_hex(src.bytes()),
        profile: profile_dataset(&d),
        quality,
        suggested_config: cfg,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prediction {
    /// 1-based row number in the original CSV.
    pub row_id: usize,
    pub outcome: f64,
    pub probability: f64,
    pub explanation: LocalExplanation,
}

/// Everything needed to inspect and reproduce an experiment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentRecord {
    pub schema_version: u32,
    pub engine_version: String,
    /// SHA-256 of dataset hash + canonical config JSON + engine version.
    pub experiment_id: String,
    pub dataset_sha256: String,
    pub config: PipelineConfig,
    pub profile: DatasetProfile,
    pub quality: QualityReport,
    pub preprocessor: FittedPreprocessor,
    pub model: TrainedModel,
    pub train_evaluation: Evaluation,
    pub test_evaluation: Evaluation,
    pub importance: Vec<FeatureImportance>,
    /// k-fold cross-validation on the training partition, when enabled.
    #[serde(default)]
    pub cross_validation: Option<crate::cv::CrossValidation>,
    /// Penalty chosen by cross-validation, when tuning is configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning: Option<crate::cv::Tuning>,
    /// Test-set performance by subgroup, when subgroups are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fairness: Option<rustclinica_bias::FairnessReport>,
    pub test_predictions: Vec<Prediction>,
    pub trace: Trace,
    /// SHA-256 of every deterministic field (all of the above with timings zeroed).
    pub results_sha256: String,
}

fn validate(cfg: &PipelineConfig) -> Result<()> {
    if cfg.features.contains(&cfg.target) {
        return Err(Error::Config(
            "the outcome column cannot also be a feature (direct leakage)".into(),
        ));
    }
    if let Some(id) = cfg.features.iter().find(|f| cfg.id_columns.contains(f)) {
        return Err(Error::Config(format!(
            "identifier column '{id}' cannot be a feature"
        )));
    }
    if !(0.0..=1.0).contains(&cfg.threshold) {
        return Err(Error::Config("threshold must be in [0, 1]".into()));
    }
    Ok(())
}

/// Run the complete Phase 1 pipeline on CSV text.
pub fn run_pipeline(csv: &str, cfg: &PipelineConfig) -> Result<ExperimentRecord> {
    run_pipeline_source(DataSource::Csv(csv), cfg)
}

/// Run the complete pipeline on a dataset from any supported source.
pub fn run_pipeline_source(src: DataSource, cfg: &PipelineConfig) -> Result<ExperimentRecord> {
    validate(cfg)?;
    let mut trace = Trace::default();
    let dataset_sha256 = sha256_hex(src.bytes());

    let (raw, s) = src.load()?;
    trace.push(s);
    for c in cfg.features.iter().chain([&cfg.target]) {
        raw.index_of(c)?;
    }
    if let Some(g) = &cfg.group_column {
        raw.index_of(g)?;
        if cfg.features.contains(g) || *g == cfg.target {
            return Err(Error::Config(
                "the group column cannot be a feature or the outcome".into(),
            ));
        }
    }
    for s in &cfg.subgroups {
        if s.column == cfg.target {
            return Err(Error::Config(
                "the outcome column cannot be a subgroup column".into(),
            ));
        }
        rustclinica_bias::validate_spec(s, &raw)?;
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
    let (clean_ds, s) = clean(&raw, &cleaning)?;
    trace.push(s);

    let y = binary_target(&clean_ds, &cfg.target, &cfg.positive_label)?;
    let (split, s) = match crate::config::group_labels(&clean_ds, cfg)? {
        Some(groups) => {
            grouped_split(&y, &groups, clean_ds.row_ids(), cfg.test_fraction, cfg.seed)?
        }
        None => stratified_split(&y, clean_ds.row_ids(), cfg.test_fraction, cfg.seed)?,
    };
    trace.push(s);
    let (train_ds, test_ds) = (
        clean_ds.take_rows(&split.train),
        clean_ds.take_rows(&split.test),
    );
    let ytr: Vec<f64> = split.train.iter().map(|&i| y[i]).collect();
    let yte: Vec<f64> = split.test.iter().map(|&i| y[i]).collect();

    let (xtr, xte, preprocessor, steps) =
        fit_transform(&train_ds, &test_ds, &cfg.features, &cfg.preprocess)?;
    for s in steps {
        trace.push(s);
    }

    // Penalty tuning (training partition only) decides the model actually fitted.
    let (tuning, tuned_cfg) = match &cfg.tuning {
        Some(t) => {
            let (tuning, model_cfg, s) =
                crate::cv::tune_penalty(&train_ds, &ytr, cfg, &t.penalties)?;
            trace.push(s);
            let mut c = cfg.clone();
            c.model = model_cfg;
            (Some(tuning), c)
        }
        None => (None, cfg.clone()),
    };

    let (model, s) = train(&xtr.rows, &ytr, &xtr.feature_names, &tuned_cfg.model)?;
    trace.push(s);

    let cross_validation = if cfg.cv_folds >= 2 {
        let (cv, s) = crate::cv::cross_validate(&train_ds, &ytr, &tuned_cfg)?;
        trace.push(s);
        Some(cv)
    } else {
        None
    };

    let ptr = model.predict_proba_batch(&xtr.rows);
    let pte = model.predict_proba_batch(&xte.rows);
    let (train_evaluation, s) = evaluate(&ptr, &ytr, cfg.threshold, "train");
    trace.push(s);
    let (test_evaluation, mut s) = evaluate(&pte, &yte, cfg.threshold, "test");
    if let (Some(a), Some(b)) = (train_evaluation.auroc, test_evaluation.auroc) {
        if a - b > 0.05 {
            s.warnings.push(format!("Train AUROC ({a:.3}) exceeds test AUROC ({b:.3}) by more than 0.05: possible overfitting."));
        }
    }
    trace.push(s);

    let fairness = if cfg.subgroups.is_empty() {
        None
    } else {
        let (f, s) = rustclinica_bias::subgroup_analysis(
            &test_ds,
            &pte,
            &yte,
            cfg.threshold,
            &cfg.subgroups,
        )?;
        trace.push(s);
        Some(f)
    };

    let (importance, s) = permutation_importance(
        &model,
        &xte.rows,
        &yte,
        &xte.feature_names,
        cfg.permutation_repeats,
        cfg.seed ^ 0x5EED,
    );
    trace.push(s);

    let mut lstep = StepBuilder::begin("local_explanations", "explainability", "Local explanations for test predictions")
        .purpose("Show, for every individual test prediction, which inputs moved it and by how much.")
        .method(match &model {
            TrainedModel::LogisticRegression(_) => "Logistic regression is additive on the log-odds scale: log-odds = β₀ + Σ βⱼxⱼ, so each feature's contribution is exactly βⱼxⱼ (on the standardised scale, relative to the training mean).",
            TrainedModel::DecisionTree(_) => "The prediction is the leaf probability reached by following the tree's threshold rules; the explanation is that exact path.",
            TrainedModel::ElasticNetLogistic(_) => "Elastic-net logistic regression is additive on the log-odds scale: each selected feature contributes exactly βⱼxⱼ (standardised scale); features with β = 0 contribute nothing.",
            TrainedModel::RandomForest(_) => "Saabas path attribution: along each tree's decision path, the change in node value at every split is credited to the split feature; averaged over trees, baseline + Σ contributions equals the forest probability exactly. This is not a Shapley value and can over-credit features split near the root.",
            TrainedModel::GradientBoosting(_) => "Saabas path attribution on the log-odds scale: the change in node value at every split along each tree's path is credited to the split feature and scaled by the learning rate; baseline + Σ contributions equals the model's log-odds exactly. This is not a Shapley value.",
            TrainedModel::NeuralNet(_) => "Integrated Gradients (Sundararajan, Taly & Yan 2017) on the log-odds scale from the standardised zero baseline (50-step Riemann midpoint rule): baseline + Σ contributions approximates the network's log-odds output.",
        })
        .implementation(Implementation::new("rustclinica_explainability::local::explain_instance", "crates/rustclinica-explainability/src/local.rs", rustclinica_explainability::local::SOURCE))
        .input(xte.rows.len(), xte.feature_names.len(), "Test design matrix")
        .limitation("Explanations are exact for these models but describe associations the model learned, not causes.");
    let test_predictions: Vec<Prediction> = xte
        .rows
        .iter()
        .zip(&xte.row_ids)
        .zip(yte.iter().zip(&pte))
        .map(|((xi, rid), (yi, pi))| Prediction {
            row_id: *rid,
            outcome: *yi,
            probability: *pi,
            explanation: explain_instance(&model, xi, &xte.feature_names),
        })
        .collect();
    lstep.output(
        test_predictions.len(),
        1,
        "One explanation per test prediction",
    );
    trace.push(lstep.finish());

    let config_json = serde_json::to_string(cfg).map_err(|e| Error::Config(e.to_string()))?;
    let experiment_id =
        sha256_hex(format!("{dataset_sha256}\n{config_json}\n{ENGINE_VERSION}").as_bytes());
    let mut record = ExperimentRecord {
        schema_version: RECORD_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        experiment_id,
        dataset_sha256,
        config: cfg.clone(),
        profile,
        quality,
        preprocessor,
        model,
        train_evaluation,
        test_evaluation,
        importance,
        cross_validation,
        tuning,
        fairness,
        test_predictions,
        trace,
        results_sha256: String::new(),
    };
    record.results_sha256 = results_hash(&record);
    Ok(record)
}

/// Hash of all deterministic content of a record (timings and the hash field excluded).
pub fn results_hash(r: &ExperimentRecord) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// Outcome of re-running a recorded experiment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReproductionReport {
    pub dataset_matches: bool,
    pub engine_version_matches: bool,
    pub original_results_sha256: String,
    pub reproduced_results_sha256: String,
    pub reproduced: bool,
}

/// Re-run `record`'s configuration on `csv` and compare result hashes.
pub fn verify_reproduction(csv: &str, record: &ExperimentRecord) -> Result<ReproductionReport> {
    verify_reproduction_source(DataSource::Csv(csv), record)
}

/// Re-run `record`'s configuration on a dataset from any supported source.
pub fn verify_reproduction_source(
    src: DataSource,
    record: &ExperimentRecord,
) -> Result<ReproductionReport> {
    let again = run_pipeline_source(src, &record.config)?;
    Ok(ReproductionReport {
        dataset_matches: again.dataset_sha256 == record.dataset_sha256,
        engine_version_matches: again.engine_version == record.engine_version,
        original_results_sha256: record.results_sha256.clone(),
        reproduced_results_sha256: again.results_sha256.clone(),
        reproduced: again.results_sha256 == record.results_sha256,
    })
}
