//! Clinical AutoML (ADR 0019): leakage-safe multi-family model search,
//! calibration- and fairness-aware ranking, and advisory-only recommendations.
//!
//! All candidate models share the exact same data cleaning, stratified or
//! patient-grouped train/test split, and per-fold preprocessing refit so no
//! validation or test information leaks. Ranking is strictly advisory: AutoML
//! never deploys, promotes, or overwrites a model without human governance
//! review.

use crate::config::default_config;
use crate::pipeline::DataSource;
use rustclinica_bias::SubgroupSpec;
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Column, Dataset, Error, Result, ENGINE_VERSION};
use rustclinica_features::{
    binary_target, fit_transform, grouped_kfold, grouped_split, stratified_kfold, stratified_split,
    Imputation, PreprocessConfig, Scaling,
};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord, Trace};
use rustclinica_ml::metrics::{auroc, calibration};
use rustclinica_ml::{train, Activation, Classifier, ModelConfig};
use rustclinica_quality::{clean, default_rules_for, CleaningConfig, ImplausibleAction};
use rustclinica_stats::table_one::{render_grid, TableFormat};
use serde::{Deserialize, Serialize};

/// Version of the [`AutoMlReport`] JSON schema.
pub const AUTOML_SCHEMA_VERSION: u32 = 1;

/// Source of this module, embedded for GlassBox provenance inspection.
pub const SOURCE: &str = include_str!("automl.rs");

const FILE: &str = "crates/rustclinica-engine/src/automl.rs";

const GOVERNANCE_NOTICE: &str = "Advisory ranking only — RustClinica Clinical AutoML never \
auto-deploys, promotes, or overwrites a model. Human clinical, statistical, and institutional \
governance approval (including external validation, calibration audit, and subgroup fairness \
review) is required before any clinical or operational use.";

fn default_cv_folds() -> usize {
    5
}

fn default_seed() -> u64 {
    42
}

fn default_true() -> bool {
    true
}

/// Objective used to rank candidate models on cross-validated performance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoMlObjective {
    /// Rank by mean cross-validated AUROC (discrimination only).
    Auroc,
    /// Rank by `1 - cv_brier` (overall probabilistic accuracy and calibration).
    Brier,
    /// Composite clinical score balancing discrimination, Brier score, and calibration slope:
    /// `0.60 * cv_auroc + 0.25 * (1 - cv_brier) + 0.15 * (1 - min(|cv_cal_slope - 1|, 1))`.
    #[default]
    ClinicalComposite,
}

impl AutoMlObjective {
    /// Compute the scalar objective score (higher is better) for a candidate.
    pub fn score(&self, cv_auroc: f64, cv_brier: f64, cv_cal_slope: f64) -> f64 {
        let auc = if cv_auroc.is_finite() {
            cv_auroc.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let brier = if cv_brier.is_finite() {
            cv_brier.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let slope_err = if cv_cal_slope.is_finite() {
            (cv_cal_slope - 1.0).abs().min(1.0)
        } else {
            1.0
        };
        match self {
            AutoMlObjective::Auroc => auc,
            AutoMlObjective::Brier => 1.0 - brier,
            AutoMlObjective::ClinicalComposite => {
                0.60 * auc + 0.25 * (1.0 - brier) + 0.15 * (1.0 - slope_err)
            }
        }
    }

    /// Human-readable label for reports and tables.
    pub fn label(&self) -> &'static str {
        match self {
            AutoMlObjective::Auroc => "CV AUROC",
            AutoMlObjective::Brier => "CV Brier (1 − Brier)",
            AutoMlObjective::ClinicalComposite => "Clinical composite",
        }
    }
}

/// Search budget preset controlling the candidate grid size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchPreset {
    /// Six fast candidates spanning all six model families (ideal for browser WASM and tests).
    Quick,
    /// Ten balanced candidates across all six model families (default).
    #[default]
    Standard,
    /// Fourteen candidates exploring wider regularisation, tree depth, and MLP architectures.
    Thorough,
}

impl SearchPreset {
    /// Human-readable label for reports.
    pub fn label(&self) -> &'static str {
        match self {
            SearchPreset::Quick => "quick",
            SearchPreset::Standard => "standard",
            SearchPreset::Thorough => "thorough",
        }
    }
}

/// A named candidate model specification in an AutoML search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoMlCandidateSpec {
    /// Human-readable candidate name shown on the leaderboard.
    pub name: String,
    /// Underlying model configuration trained on each fold and on the training partition.
    pub config: ModelConfig,
}

/// Complete, serialisable specification for a Clinical AutoML run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoMlSpec {
    /// Name of the binary outcome column.
    pub outcome: String,
    /// Value of `outcome` treated as the positive class (`1`).
    pub positive_class: String,
    /// Identifier columns excluded from features and duplicate detection.
    #[serde(default)]
    pub id_columns: Vec<String>,
    /// Optional patient or cluster column for leakage-safe grouped splits and CV.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_column: Option<String>,
    /// Demographic or clinical subgroup columns screened on the held-out test set.
    #[serde(default)]
    pub sensitive_columns: Vec<String>,
    /// Number of cross-validation folds on the training partition (`2..=20`, default `5`).
    #[serde(default = "default_cv_folds")]
    pub cv_folds: usize,
    /// Deterministic seed controlling splits, folds, and stochastic learners (default `42`).
    #[serde(default = "default_seed")]
    pub seed: u64,
    /// Candidate search budget preset (`quick`, `standard`, or `thorough`).
    #[serde(default)]
    pub preset: SearchPreset,
    /// Ranking objective (`clinical_composite`, `auroc`, or `brier`).
    #[serde(default)]
    pub objective: AutoMlObjective,
    /// Whether to include tabular MLP neural-network candidates in preset searches.
    #[serde(default = "default_true")]
    pub include_neural_net: bool,
    /// Optional explicit candidate list overriding the preset search space.
    #[serde(default)]
    pub custom_candidates: Vec<AutoMlCandidateSpec>,
}

impl AutoMlSpec {
    /// Detect a sensible starting [`AutoMlSpec`] from a dataset's columns and values.
    ///
    /// Returns `None` if no binary outcome column or no usable predictor columns are found.
    pub fn detect(d: &Dataset) -> Option<AutoMlSpec> {
        let cfg = default_config(d);
        let outcome_col = d.column(&cfg.target).ok()?;
        let mut distinct: Vec<String> = (0..outcome_col.len())
            .filter(|&i| !outcome_col.is_missing(i))
            .map(|i| outcome_col.value(i).to_string())
            .collect();
        distinct.sort();
        distinct.dedup();
        if distinct.len() != 2 || cfg.features.is_empty() {
            return None;
        }
        Some(AutoMlSpec {
            outcome: cfg.target,
            positive_class: cfg.positive_label,
            id_columns: cfg.id_columns,
            group_column: cfg.group_column,
            sensitive_columns: cfg.subgroups.into_iter().map(|s| s.column).collect(),
            cv_folds: default_cv_folds(),
            seed: default_seed(),
            preset: SearchPreset::Standard,
            objective: AutoMlObjective::ClinicalComposite,
            include_neural_net: true,
            custom_candidates: Vec::new(),
        })
    }
}

/// Cross-validated, held-out, and subgroup-fairness results for one candidate model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CandidateResult {
    /// 1-based rank on the leaderboard (1 = top-ranked advisory candidate).
    pub rank: usize,
    /// Candidate name.
    pub name: String,
    /// Model family label (e.g. `Logistic regression`, `Random forest`, `Neural network`).
    pub family: String,
    /// Exact model configuration evaluated.
    pub config: ModelConfig,
    /// Mean cross-validated AUROC across training folds.
    pub cv_auroc: f64,
    /// Sample standard deviation of cross-validated AUROC across folds.
    pub cv_auroc_sd: f64,
    /// Out-of-fold area under the precision–recall curve (average precision).
    pub cv_auprc: f64,
    /// Out-of-fold Brier score (lower is better).
    pub cv_brier: f64,
    /// Out-of-fold expected calibration error across 10 probability bins (lower is better).
    pub cv_ece: f64,
    /// Out-of-fold logistic recalibration slope (ideal = 1.0).
    pub cv_cal_slope: f64,
    /// Out-of-fold logistic recalibration intercept (ideal = 0.0).
    pub cv_cal_intercept: f64,
    /// Held-out test-set AUROC (model refitted on full training partition).
    pub test_auroc: f64,
    /// Held-out test-set Brier score.
    pub test_brier: f64,
    /// Held-out test-set expected calibration error.
    pub test_ece: f64,
    /// Held-out test-set logistic recalibration slope.
    pub test_cal_slope: f64,
    /// Largest assessable subgroup AUROC gap on the held-out test set, if sensitive columns were screened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fairness_max_auroc_gap: Option<f64>,
    /// Scalar score under the configured [`AutoMlObjective`] (higher is better).
    pub objective_score: f64,
    /// Candidate-specific calibration, overfitting, or fairness warnings.
    pub warnings: Vec<String>,
}

/// Ranked leaderboard and advisory recommendation from a Clinical AutoML search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoMlResult {
    /// Number of rows retained after cleaning.
    pub n_rows: usize,
    /// Number of input predictor columns.
    pub n_features: usize,
    /// Number of candidates evaluated.
    pub n_candidates: usize,
    /// Number of cross-validation folds used on the training partition.
    pub cv_folds: usize,
    /// Whether splits and CV folds were grouped by a patient/cluster column.
    pub grouped: bool,
    /// Objective used to rank candidates.
    pub objective: AutoMlObjective,
    /// Candidates ordered from rank 1 (best objective score) to last.
    pub leaderboard: Vec<CandidateResult>,
    /// Index of the top-ranked advisory candidate in [`AutoMlResult::leaderboard`].
    pub recommended_index: usize,
    /// Plain-language advisory summary of the top-ranked candidate.
    pub recommendation_summary: String,
    /// Mandatory clinical governance notice reminding users that ranking is advisory only.
    pub governance_notice: String,
    /// Study-level warnings emitted during search-space setup, evaluation, or ranking.
    pub warnings: Vec<String>,
}

/// Complete, reproducible Clinical AutoML report with GlassBox trace and integrity hashes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoMlReport {
    /// Schema version of this report format.
    pub schema_version: u32,
    /// Version of the RustClinica engine that produced this report.
    pub engine_version: String,
    /// Deterministic SHA-256 identifier derived from dataset, specification, and engine version.
    pub report_id: String,
    /// SHA-256 digest of the raw input dataset bytes.
    pub dataset_sha256: String,
    /// AutoML specification used for the run.
    pub spec: AutoMlSpec,
    /// Ranked leaderboard and advisory summary.
    pub result: AutoMlResult,
    /// GlassBox provenance trace of every step executed.
    pub trace: Trace,
    /// Deterministic SHA-256 digest of the report contents (excluding step timings).
    pub results_sha256: String,
}

fn family_label(cfg: &ModelConfig) -> &'static str {
    match cfg {
        ModelConfig::LogisticRegression { .. } => "Logistic regression",
        ModelConfig::ElasticNetLogistic { .. } => "Elastic net",
        ModelConfig::DecisionTree { .. } => "Decision tree",
        ModelConfig::RandomForest { .. } => "Random forest",
        ModelConfig::GradientBoosting { .. } => "Gradient boosting",
        ModelConfig::NeuralNet { .. } => "Neural network",
    }
}

fn auprc(p: &[f64], y: &[f64]) -> f64 {
    let n_pos = y.iter().filter(|&&v| v == 1.0).count() as f64;
    if n_pos == 0.0 || p.is_empty() {
        return 0.0;
    }
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|&a, &b| p[b].total_cmp(&p[a]).then(a.cmp(&b)));
    let mut tp = 0.0;
    let mut fp = 0.0;
    let mut prev_recall = 0.0;
    let mut ap = 0.0;
    let mut i = 0;
    while i < order.len() {
        let score = p[order[i]];
        let mut j = i;
        while j < order.len() && p[order[j]] == score {
            if y[order[j]] == 1.0 {
                tp += 1.0;
            } else {
                fp += 1.0;
            }
            j += 1;
        }
        let recall = tp / n_pos;
        let precision = if tp + fp > 0.0 { tp / (tp + fp) } else { 1.0 };
        ap += (recall - prev_recall) * precision;
        prev_recall = recall;
        i = j;
    }
    ap
}

fn ece(p: &[f64], y: &[f64]) -> f64 {
    if p.is_empty() {
        return 0.0;
    }
    let n = p.len() as f64;
    let mut sum_p = [0.0_f64; 10];
    let mut sum_y = [0.0_f64; 10];
    let mut counts = [0usize; 10];
    for (&pi, &yi) in p.iter().zip(y) {
        let clamped = pi.clamp(0.0, 1.0);
        let bin = ((clamped * 10.0).floor() as usize).min(9);
        sum_p[bin] += clamped;
        sum_y[bin] += yi;
        counts[bin] += 1;
    }
    let mut err = 0.0;
    for b in 0..10 {
        if counts[b] > 0 {
            let c = counts[b] as f64;
            err += (c / n) * (sum_p[b] / c - sum_y[b] / c).abs();
        }
    }
    err
}

fn mean_sd(v: &[f64]) -> (f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0);
    }
    let m = v.iter().sum::<f64>() / v.len() as f64;
    let sd = if v.len() > 1 {
        (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt()
    } else {
        0.0
    };
    (m, sd)
}

fn group_labels_for(d: &Dataset, group_column: Option<&str>) -> Result<Option<Vec<String>>> {
    let Some(g) = group_column else {
        return Ok(None);
    };
    let c = d.column(g)?;
    Ok(Some(
        (0..c.len())
            .map(|i| {
                if c.is_missing(i) {
                    format!("\u{0}row {}", d.row_ids()[i])
                } else {
                    c.value(i).to_string()
                }
            })
            .collect(),
    ))
}

fn build_subgroup_specs(d: &Dataset, spec: &AutoMlSpec) -> Vec<SubgroupSpec> {
    let mut out = Vec::new();
    for name in &spec.sensitive_columns {
        if name == &spec.outcome {
            continue;
        }
        let Ok(col) = d.column(name) else {
            continue;
        };
        match col {
            Column::Categorical(_) => out.push(SubgroupSpec {
                column: name.clone(),
                cut_points: Vec::new(),
            }),
            Column::Numeric(vals) => {
                let l = name.to_lowercase();
                let cuts = if l == "age" || l == "age_years" {
                    vec![40.0, 65.0, 80.0]
                } else {
                    let mut finite: Vec<f64> = vals
                        .iter()
                        .filter_map(|v| *v)
                        .filter(|v| v.is_finite())
                        .collect();
                    finite.sort_by(f64::total_cmp);
                    if finite.len() < 4 {
                        continue;
                    }
                    let q1 = finite[finite.len() / 4];
                    let q2 = finite[finite.len() / 2];
                    let q3 = finite[(3 * finite.len()) / 4];
                    let mut c = vec![q1, q2, q3];
                    c.dedup();
                    if c.is_empty() {
                        continue;
                    }
                    c
                };
                out.push(SubgroupSpec {
                    column: name.clone(),
                    cut_points: cuts,
                });
            }
        }
    }
    out
}

// @glassbox:begin build_search_space
/// Construct the deterministic candidate search space and validate leakage-safe CV settings.
fn build_search_space(
    d: &Dataset,
    spec: &AutoMlSpec,
) -> Result<(Vec<String>, Vec<AutoMlCandidateSpec>, StepRecord)> {
    if !(2..=20).contains(&spec.cv_folds) {
        return Err(Error::Config(
            "cv_folds must be between 2 and 20 for Clinical AutoML".into(),
        ));
    }
    d.index_of(&spec.outcome)?;
    if let Some(g) = &spec.group_column {
        d.index_of(g)?;
        if g == &spec.outcome {
            return Err(Error::Config(
                "the group column cannot also be the outcome column".into(),
            ));
        }
    }

    let mut excluded: Vec<&str> = spec.id_columns.iter().map(String::as_str).collect();
    excluded.push(spec.outcome.as_str());
    if let Some(g) = &spec.group_column {
        excluded.push(g.as_str());
    }
    let features: Vec<String> = d
        .names()
        .iter()
        .filter(|n| !excluded.contains(&n.as_str()))
        .cloned()
        .collect();
    if features.is_empty() {
        return Err(Error::Config(
            "no predictor columns remain after excluding outcome, id_columns, and group_column"
                .into(),
        ));
    }

    let seed = spec.seed;
    let mut candidates = if !spec.custom_candidates.is_empty() {
        spec.custom_candidates.clone()
    } else {
        match spec.preset {
            SearchPreset::Quick => vec![
                AutoMlCandidateSpec {
                    name: "Logistic (L2=1.0)".into(),
                    config: ModelConfig::LogisticRegression {
                        l2: 1.0,
                        max_iter: 100,
                        tol: 1e-8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "ElasticNet (λ=0.05, α=0.5)".into(),
                    config: ModelConfig::ElasticNetLogistic {
                        lambda: 0.05,
                        alpha: 0.5,
                        max_iter: 200,
                        tol: 1e-6,
                    },
                },
                AutoMlCandidateSpec {
                    name: "CART (depth 4)".into(),
                    config: ModelConfig::DecisionTree {
                        max_depth: 4,
                        min_samples_leaf: 10,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Random Forest (30 trees)".into(),
                    config: ModelConfig::RandomForest {
                        n_trees: 30,
                        max_depth: 6,
                        min_samples_leaf: 5,
                        max_features: None,
                        seed: seed ^ 0x101,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Gradient Boosting (25 trees)".into(),
                    config: ModelConfig::GradientBoosting {
                        n_estimators: 25,
                        learning_rate: 0.1,
                        max_depth: 3,
                        min_samples_leaf: 10,
                        subsample: 0.8,
                        seed: seed ^ 0x201,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Clinical MLP [16] ReLU".into(),
                    config: ModelConfig::NeuralNet {
                        hidden_layers: vec![16],
                        activation: Activation::Relu,
                        learning_rate: 0.005,
                        weight_decay: 1e-3,
                        dropout: 0.1,
                        epochs: 60,
                        batch_size: 32,
                        patience: 10,
                        seed: seed ^ 0x301,
                    },
                },
            ],
            SearchPreset::Standard => vec![
                AutoMlCandidateSpec {
                    name: "Logistic (L2=0.1)".into(),
                    config: ModelConfig::LogisticRegression {
                        l2: 0.1,
                        max_iter: 100,
                        tol: 1e-8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Logistic (L2=1.0)".into(),
                    config: ModelConfig::LogisticRegression {
                        l2: 1.0,
                        max_iter: 100,
                        tol: 1e-8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Logistic (L2=10.0)".into(),
                    config: ModelConfig::LogisticRegression {
                        l2: 10.0,
                        max_iter: 100,
                        tol: 1e-8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "ElasticNet (λ=0.05, α=0.5)".into(),
                    config: ModelConfig::ElasticNetLogistic {
                        lambda: 0.05,
                        alpha: 0.5,
                        max_iter: 200,
                        tol: 1e-6,
                    },
                },
                AutoMlCandidateSpec {
                    name: "CART (depth 4)".into(),
                    config: ModelConfig::DecisionTree {
                        max_depth: 4,
                        min_samples_leaf: 10,
                    },
                },
                AutoMlCandidateSpec {
                    name: "CART (depth 6)".into(),
                    config: ModelConfig::DecisionTree {
                        max_depth: 6,
                        min_samples_leaf: 8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Random Forest (50 trees)".into(),
                    config: ModelConfig::RandomForest {
                        n_trees: 50,
                        max_depth: 8,
                        min_samples_leaf: 5,
                        max_features: None,
                        seed: seed ^ 0x101,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Gradient Boosting (35 trees)".into(),
                    config: ModelConfig::GradientBoosting {
                        n_estimators: 35,
                        learning_rate: 0.08,
                        max_depth: 3,
                        min_samples_leaf: 10,
                        subsample: 0.8,
                        seed: seed ^ 0x201,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Clinical MLP [32, 16] ReLU".into(),
                    config: ModelConfig::NeuralNet {
                        hidden_layers: vec![32, 16],
                        activation: Activation::Relu,
                        learning_rate: 0.003,
                        weight_decay: 1e-3,
                        dropout: 0.1,
                        epochs: 80,
                        batch_size: 32,
                        patience: 12,
                        seed: seed ^ 0x301,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Clinical MLP [32, 16] GELU".into(),
                    config: ModelConfig::NeuralNet {
                        hidden_layers: vec![32, 16],
                        activation: Activation::Gelu,
                        learning_rate: 0.003,
                        weight_decay: 1e-3,
                        dropout: 0.1,
                        epochs: 80,
                        batch_size: 32,
                        patience: 12,
                        seed: seed ^ 0x302,
                    },
                },
            ],
            SearchPreset::Thorough => vec![
                AutoMlCandidateSpec {
                    name: "Logistic (L2=0.01)".into(),
                    config: ModelConfig::LogisticRegression {
                        l2: 0.01,
                        max_iter: 120,
                        tol: 1e-8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Logistic (L2=0.1)".into(),
                    config: ModelConfig::LogisticRegression {
                        l2: 0.1,
                        max_iter: 120,
                        tol: 1e-8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Logistic (L2=1.0)".into(),
                    config: ModelConfig::LogisticRegression {
                        l2: 1.0,
                        max_iter: 120,
                        tol: 1e-8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Logistic (L2=10.0)".into(),
                    config: ModelConfig::LogisticRegression {
                        l2: 10.0,
                        max_iter: 120,
                        tol: 1e-8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "LASSO (λ=0.02, α=1.0)".into(),
                    config: ModelConfig::ElasticNetLogistic {
                        lambda: 0.02,
                        alpha: 1.0,
                        max_iter: 250,
                        tol: 1e-6,
                    },
                },
                AutoMlCandidateSpec {
                    name: "ElasticNet (λ=0.05, α=0.5)".into(),
                    config: ModelConfig::ElasticNetLogistic {
                        lambda: 0.05,
                        alpha: 0.5,
                        max_iter: 250,
                        tol: 1e-6,
                    },
                },
                AutoMlCandidateSpec {
                    name: "CART (depth 4)".into(),
                    config: ModelConfig::DecisionTree {
                        max_depth: 4,
                        min_samples_leaf: 10,
                    },
                },
                AutoMlCandidateSpec {
                    name: "CART (depth 6)".into(),
                    config: ModelConfig::DecisionTree {
                        max_depth: 6,
                        min_samples_leaf: 8,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Random Forest (50 trees, depth 6)".into(),
                    config: ModelConfig::RandomForest {
                        n_trees: 50,
                        max_depth: 6,
                        min_samples_leaf: 5,
                        max_features: None,
                        seed: seed ^ 0x101,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Random Forest (80 trees, depth 10)".into(),
                    config: ModelConfig::RandomForest {
                        n_trees: 80,
                        max_depth: 10,
                        min_samples_leaf: 4,
                        max_features: None,
                        seed: seed ^ 0x102,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Gradient Boosting (40 trees, depth 3)".into(),
                    config: ModelConfig::GradientBoosting {
                        n_estimators: 40,
                        learning_rate: 0.08,
                        max_depth: 3,
                        min_samples_leaf: 10,
                        subsample: 0.8,
                        seed: seed ^ 0x201,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Gradient Boosting (70 trees, depth 4)".into(),
                    config: ModelConfig::GradientBoosting {
                        n_estimators: 70,
                        learning_rate: 0.05,
                        max_depth: 4,
                        min_samples_leaf: 8,
                        subsample: 0.8,
                        seed: seed ^ 0x202,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Clinical MLP [32, 16] ReLU".into(),
                    config: ModelConfig::NeuralNet {
                        hidden_layers: vec![32, 16],
                        activation: Activation::Relu,
                        learning_rate: 0.003,
                        weight_decay: 1e-3,
                        dropout: 0.1,
                        epochs: 100,
                        batch_size: 32,
                        patience: 15,
                        seed: seed ^ 0x301,
                    },
                },
                AutoMlCandidateSpec {
                    name: "Clinical MLP [64, 32] GELU".into(),
                    config: ModelConfig::NeuralNet {
                        hidden_layers: vec![64, 32],
                        activation: Activation::Gelu,
                        learning_rate: 0.002,
                        weight_decay: 2e-3,
                        dropout: 0.15,
                        epochs: 100,
                        batch_size: 32,
                        patience: 15,
                        seed: seed ^ 0x302,
                    },
                },
            ],
        }
    };

    if spec.custom_candidates.is_empty() && !spec.include_neural_net {
        candidates.retain(|c| !matches!(c.config, ModelConfig::NeuralNet { .. }));
    }
    if candidates.is_empty() {
        return Err(Error::Config(
            "Clinical AutoML search space is empty; enable a model family or supply custom_candidates"
                .into(),
        ));
    }

    let mut step = StepBuilder::begin(
        "automl_search_space",
        "automl",
        "Build Clinical AutoML search space",
    )
    .purpose("Define a deterministic, leakage-safe multi-family candidate grid and validate outcome, identifier, and patient-grouping settings.")
    .method("Excludes the outcome, identifier columns, and any patient-grouping column from predictors; constructs candidates from the selected preset (or custom_candidates) with deterministic seeds.")
    .implementation(Implementation::new(
        "rustclinica_engine::automl::build_search_space",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "preset": spec.preset,
        "objective": spec.objective,
        "cv_folds": spec.cv_folds,
        "seed": spec.seed,
        "grouped_by": spec.group_column,
        "include_neural_net": spec.include_neural_net,
        "custom_candidate_count": spec.custom_candidates.len(),
    }))
    .input(d.n_rows(), features.len(), "Input dataset and predictor columns")
    .limitation("Preset grids cover six clinical model families with sensible defaults; domain-specific feature engineering or hyperparameter refinement may further improve performance.");

    step.artifacts(serde_json::json!({
        "n_candidates": candidates.len(),
        "candidates": candidates.iter().map(|c| serde_json::json!({
            "name": c.name,
            "family": family_label(&c.config),
        })).collect::<Vec<_>>(),
        "features": features,
    }));
    step.output(
        candidates.len(),
        features.len(),
        &format!("{} candidate models configured", candidates.len()),
    );
    Ok((features, candidates, step.finish()))
}
// @glassbox:end build_search_space

struct FoldData {
    x_fit: Vec<Vec<f64>>,
    y_fit: Vec<f64>,
    x_val: Vec<Vec<f64>>,
    y_val: Vec<f64>,
    feature_names: Vec<String>,
}

// @glassbox:begin evaluate_candidates
/// Evaluate every candidate using leakage-safe k-fold CV, a held-out test set, and a subgroup fairness screen.
fn evaluate_candidates(
    raw: &Dataset,
    features: &[String],
    candidates: &[AutoMlCandidateSpec],
    spec: &AutoMlSpec,
) -> Result<(usize, Vec<CandidateResult>, Vec<String>, StepRecord)> {
    let cleaning = CleaningConfig {
        drop_duplicates: true,
        ignore_for_duplicates: spec.id_columns.clone(),
        plausibility_rules: default_rules_for(raw),
        implausible_action: ImplausibleAction::SetMissing,
        require_present: vec![spec.outcome.clone()],
    };
    let (clean_ds, _) = clean(raw, &cleaning)?;
    let n_rows = clean_ds.n_rows();
    let y = binary_target(&clean_ds, &spec.outcome, &spec.positive_class)?;

    let split = match group_labels_for(&clean_ds, spec.group_column.as_deref())? {
        Some(groups) => grouped_split(&y, &groups, clean_ds.row_ids(), 0.25, spec.seed)?.0,
        None => stratified_split(&y, clean_ds.row_ids(), 0.25, spec.seed)?.0,
    };
    let train_ds = clean_ds.take_rows(&split.train);
    let test_ds = clean_ds.take_rows(&split.test);
    let y_train: Vec<f64> = split.train.iter().map(|&i| y[i]).collect();
    let y_test: Vec<f64> = split.test.iter().map(|&i| y[i]).collect();

    let preprocess = PreprocessConfig {
        imputation: Imputation::Median,
        add_missing_indicators: true,
        scaling: Scaling::Standardize,
    };
    let (x_train, x_test, _, _) = fit_transform(&train_ds, &test_ds, features, &preprocess)?;

    let k = spec.cv_folds;
    let fold_of = match group_labels_for(&train_ds, spec.group_column.as_deref())? {
        Some(groups) => grouped_kfold(&y_train, &groups, k, spec.seed ^ 0xCF),
        None => stratified_kfold(&y_train, k, spec.seed ^ 0xCF),
    };

    // Refit preprocessing inside each fold once so all candidates share identical, leakage-safe folds.
    let mut folds = Vec::with_capacity(k);
    let mut study_warnings: Vec<String> = Vec::new();
    let mut low_pos_fold = false;
    for fold in 0..k {
        let fit_idx: Vec<usize> = (0..y_train.len()).filter(|&i| fold_of[i] != fold).collect();
        let val_idx: Vec<usize> = (0..y_train.len()).filter(|&i| fold_of[i] == fold).collect();
        let y_fit: Vec<f64> = fit_idx.iter().map(|&i| y_train[i]).collect();
        let y_val: Vec<f64> = val_idx.iter().map(|&i| y_train[i]).collect();
        if y_val.iter().filter(|&&v| v == 1.0).count() < 5 {
            low_pos_fold = true;
        }
        let (x_fit, x_val, _, _) = fit_transform(
            &train_ds.take_rows(&fit_idx),
            &train_ds.take_rows(&val_idx),
            features,
            &preprocess,
        )?;
        folds.push(FoldData {
            x_fit: x_fit.rows,
            y_fit,
            x_val: x_val.rows,
            y_val,
            feature_names: x_fit.feature_names,
        });
    }
    if low_pos_fold {
        study_warnings.push(
            "At least one CV fold has fewer than 5 positive outcomes; fold AUROC estimates may be noisy."
                .into(),
        );
    }

    let subgroup_specs = build_subgroup_specs(&clean_ds, spec);

    let mut step = StepBuilder::begin(
        "automl_evaluate",
        "automl",
        &format!(
            "Evaluate {} candidates with {k}-fold CV and held-out test set",
            candidates.len()
        ),
    )
    .purpose("Measure cross-validated discrimination, calibration, held-out generalisation, and subgroup fairness for every candidate on identical, leakage-safe splits.")
    .method("Cleans data with default physiological plausibility rules, splits 75/25 (grouped by patient when group_column is set, otherwise outcome-stratified), refits median imputation + missingness indicators + standardisation inside each training fold, evaluates out-of-fold AUROC, AUPRC, Brier, ECE and calibration slope/intercept, then refits on the full training partition for held-out test evaluation and subgroup fairness screening.")
    .implementation(Implementation::new(
        "rustclinica_engine::automl::evaluate_candidates",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "cv_folds": k,
        "test_fraction": 0.25,
        "grouped_by": spec.group_column,
        "sensitive_columns": spec.sensitive_columns,
        "n_candidates": candidates.len(),
    }))
    .input(n_rows, features.len(), "Cleaned cohort")
    .limitation("Held-out test metrics are internal validation on a single split; external validation on an independent cohort is still required.")
    .limitation("Subgroup fairness screening flags large AUROC gaps for investigation; absence of a flag is not proof of clinical equity.");

    let mut evaluated = Vec::with_capacity(candidates.len());
    for cand in candidates {
        let mut fold_aucs = Vec::with_capacity(k);
        let mut oof_p = Vec::with_capacity(y_train.len());
        let mut oof_y = Vec::with_capacity(y_train.len());
        for f in &folds {
            let (m, _) = train(&f.x_fit, &f.y_fit, &f.feature_names, &cand.config)?;
            let p_val = m.predict_proba_batch(&f.x_val);
            if let Some((a, _)) = auroc(&p_val, &f.y_val) {
                fold_aucs.push(a);
            }
            oof_p.extend_from_slice(&p_val);
            oof_y.extend_from_slice(&f.y_val);
        }

        let (cv_auroc, cv_auroc_sd) = if fold_aucs.is_empty() {
            (auroc(&oof_p, &oof_y).map_or(0.0, |(a, _)| a), 0.0)
        } else {
            mean_sd(&fold_aucs)
        };
        let cv_auprc = auprc(&oof_p, &oof_y);
        let (cv_brier, _citl, cv_recal) = calibration(&oof_p, &oof_y);
        let cv_ece = ece(&oof_p, &oof_y);
        let mut warnings = Vec::new();
        let (cv_cal_intercept, cv_cal_slope) = match cv_recal {
            Some((a, b)) => (a, b),
            None => {
                warnings.push(
                    "Out-of-fold logistic recalibration did not converge; calibration slope defaulted to 1.0."
                        .into(),
                );
                (0.0, 1.0)
            }
        };

        // Held-out test evaluation (model refitted on full training partition).
        let (final_model, _) = train(
            &x_train.rows,
            &y_train,
            &x_train.feature_names,
            &cand.config,
        )?;
        let p_test = final_model.predict_proba_batch(&x_test.rows);
        let test_auroc = auroc(&p_test, &y_test).map_or(0.0, |(a, _)| a);
        let (test_brier, _, test_recal) = calibration(&p_test, &y_test);
        let test_ece = ece(&p_test, &y_test);
        let test_cal_slope = test_recal.map_or(1.0, |(_, b)| b);

        // Subgroup fairness screen on held-out test set.
        let fairness_max_auroc_gap = if subgroup_specs.is_empty() {
            None
        } else {
            let (fairness, _) = rustclinica_bias::subgroup_analysis(
                &test_ds,
                &p_test,
                &y_test,
                0.5,
                &subgroup_specs,
            )?;
            let mut max_gap: Option<f64> = None;
            for analysis in &fairness.analyses {
                for gap in &analysis.gaps {
                    if gap.metric.eq_ignore_ascii_case("auroc") {
                        max_gap = Some(match max_gap {
                            Some(cur) => cur.max(gap.gap),
                            None => gap.gap,
                        });
                    }
                }
            }
            max_gap
        };

        if cv_cal_slope < 0.7 || cv_cal_slope > 1.3 {
            warnings.push(format!(
                "Out-of-fold calibration slope ({cv_cal_slope:.2}) is outside [0.70, 1.30]; consider recalibration."
            ));
        }
        if cv_auroc - test_auroc > 0.05 {
            warnings.push(format!(
                "CV AUROC ({cv_auroc:.3}) exceeds held-out test AUROC ({test_auroc:.3}) by more than 0.05."
            ));
        }
        if let Some(gap) = fairness_max_auroc_gap {
            if gap > rustclinica_bias::FLAG_GAP {
                warnings.push(format!(
                    "Held-out subgroup AUROC gap ({gap:.3}) exceeds {:.2}; investigate subgroup performance before clinical use.",
                    rustclinica_bias::FLAG_GAP
                ));
            }
        }

        let objective_score = spec.objective.score(cv_auroc, cv_brier, cv_cal_slope);
        evaluated.push(CandidateResult {
            rank: 0,
            name: cand.name.clone(),
            family: family_label(&cand.config).to_string(),
            config: cand.config.clone(),
            cv_auroc,
            cv_auroc_sd,
            cv_auprc,
            cv_brier,
            cv_ece,
            cv_cal_slope,
            cv_cal_intercept,
            test_auroc,
            test_brier,
            test_ece,
            test_cal_slope,
            fairness_max_auroc_gap,
            objective_score,
            warnings,
        });
    }

    for w in &study_warnings {
        step.warn(w.clone());
    }
    step.artifacts(serde_json::json!({
        "n_rows": n_rows,
        "train_rows": y_train.len(),
        "test_rows": y_test.len(),
        "evaluated": evaluated.len(),
    }));
    step.output(
        evaluated.len(),
        12,
        &format!("Evaluated {} candidate models", evaluated.len()),
    );
    Ok((n_rows, evaluated, study_warnings, step.finish()))
}
// @glassbox:end evaluate_candidates

// @glassbox:begin rank_candidates
/// Deterministically rank candidates by objective score and produce an advisory-only summary.
fn rank_candidates(
    mut candidates: Vec<CandidateResult>,
    n_rows: usize,
    n_features: usize,
    spec: &AutoMlSpec,
    mut warnings: Vec<String>,
) -> (AutoMlResult, StepRecord) {
    candidates.sort_by(|a, b| {
        b.objective_score
            .total_cmp(&a.objective_score)
            .then(b.cv_auroc.total_cmp(&a.cv_auroc))
            .then(a.cv_brier.total_cmp(&b.cv_brier))
            .then(a.name.cmp(&b.name))
    });
    for (idx, c) in candidates.iter_mut().enumerate() {
        c.rank = idx + 1;
    }

    let top = &candidates[0];
    let fairness_clause = match top.fairness_max_auroc_gap {
        Some(g) => format!("; max subgroup AUROC gap {g:.3}"),
        None => String::new(),
    };
    let recommendation_summary = format!(
        "Top advisory candidate: {} ({}) — {} score {:.4} (CV AUROC {:.3} ± {:.3}, CV Brier {:.4}, cal slope {:.2}, test AUROC {:.3}{}). Review calibration, subgroup gaps, and clinical interpretability before selecting a model.",
        top.name,
        top.family,
        spec.objective.label(),
        top.objective_score,
        top.cv_auroc,
        top.cv_auroc_sd,
        top.cv_brier,
        top.cv_cal_slope,
        top.test_auroc,
        fairness_clause,
    );

    if let Some(gap) = top.fairness_max_auroc_gap {
        if gap > rustclinica_bias::FLAG_GAP {
            warnings.push(format!(
                "Top-ranked candidate '{}' has a held-out subgroup AUROC gap of {gap:.3} (> {:.2}).",
                top.name,
                rustclinica_bias::FLAG_GAP
            ));
        }
    }

    let mut step = StepBuilder::begin(
        "automl_rank",
        "automl",
        "Rank candidates and emit advisory recommendation",
    )
    .purpose("Order evaluated candidates deterministically under the chosen clinical objective without auto-deploying any model.")
    .method("Sorts candidates descending by objective_score (tie-broken by CV AUROC, lower CV Brier, and candidate name) and attaches the mandatory clinical governance notice.")
    .implementation(Implementation::new(
        "rustclinica_engine::automl::rank_candidates",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "objective": spec.objective,
        "advisory_only": true,
    }))
    .input(candidates.len(), 1, "Evaluated candidate metrics")
    .limitation("Automatic ranking cannot weigh clinical workflow constraints, deployment latency, interpretability requirements, or external cohort shift.");

    for w in &warnings {
        step.warn(w.clone());
    }
    step.artifacts(serde_json::json!({
        "recommended_name": top.name,
        "recommended_family": top.family,
        "objective_score": top.objective_score,
        "governance_notice": GOVERNANCE_NOTICE,
    }));
    step.output(
        candidates.len(),
        1,
        &format!("Advisory rank #1: {}", top.name),
    );

    let result = AutoMlResult {
        n_rows,
        n_features,
        n_candidates: candidates.len(),
        cv_folds: spec.cv_folds,
        grouped: spec.group_column.is_some(),
        objective: spec.objective,
        leaderboard: candidates,
        recommended_index: 0,
        recommendation_summary,
        governance_notice: GOVERNANCE_NOTICE.to_string(),
        warnings,
    };
    (result, step.finish())
}
// @glassbox:end rank_candidates

/// Detect a suggested [`AutoMlSpec`] for a dataset source (`None` if no binary outcome is found).
pub fn suggest_automl_source(src: DataSource) -> Result<Option<AutoMlSpec>> {
    let (d, _) = src.load()?;
    Ok(AutoMlSpec::detect(&d))
}

/// Run Clinical AutoML on any supported [`DataSource`]. When `spec` is `None`, the specification
/// is detected from the dataset columns.
pub fn analyze_automl_source(src: DataSource, spec: Option<&AutoMlSpec>) -> Result<AutoMlReport> {
    let dataset_sha256 = sha256_hex(src.bytes());
    let mut trace = Trace::default();
    let (raw, ingest_step) = src.load()?;
    trace.push(ingest_step);

    let spec = match spec {
        Some(s) => s.clone(),
        None => AutoMlSpec::detect(&raw).ok_or_else(|| {
            Error::Config(
                "no binary outcome and predictor columns found; provide an AutoMlSpec".into(),
            )
        })?,
    };

    let (features, candidates, s1) = build_search_space(&raw, &spec)?;
    trace.push(s1);
    let (n_rows, evaluated, study_warnings, s2) =
        evaluate_candidates(&raw, &features, &candidates, &spec)?;
    trace.push(s2);
    let (result, s3) = rank_candidates(evaluated, n_rows, features.len(), &spec, study_warnings);
    trace.push(s3);

    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let mut report = AutoMlReport {
        schema_version: AUTOML_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("automl\n{dataset_sha256}\n{spec_json}\n{ENGINE_VERSION}").as_bytes(),
        ),
        dataset_sha256,
        spec,
        result,
        trace,
        results_sha256: String::new(),
    };
    report.results_sha256 = automl_hash(&report);
    Ok(report)
}

/// Run Clinical AutoML on CSV text.
pub fn analyze_automl_csv(csv: &str, spec: Option<&AutoMlSpec>) -> Result<AutoMlReport> {
    analyze_automl_source(DataSource::Csv(csv), spec)
}

/// Compute the deterministic results SHA-256 hash of an [`AutoMlReport`] (timings excluded).
pub fn automl_hash(r: &AutoMlReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// Render the Clinical AutoML leaderboard in a publication [`TableFormat`].
pub fn render_leaderboard(r: &AutoMlResult, format: TableFormat) -> String {
    let head: Vec<String> = vec![
        "Rank",
        "Candidate",
        "Family",
        "Score",
        "CV AUROC (SD)",
        "CV AUPRC",
        "CV Brier",
        "CV ECE",
        "Cal Slope",
        "Test AUROC",
        "Max Fairness Gap",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let rows: Vec<(bool, Vec<String>)> = r
        .leaderboard
        .iter()
        .map(|c| {
            let gap = c
                .fairness_max_auroc_gap
                .map_or_else(|| "—".to_string(), |g| format!("{g:.3}"));
            (
                false,
                vec![
                    c.rank.to_string(),
                    c.name.clone(),
                    c.family.clone(),
                    format!("{:.4}", c.objective_score),
                    format!("{:.3} ({:.3})", c.cv_auroc, c.cv_auroc_sd),
                    format!("{:.3}", c.cv_auprc),
                    format!("{:.4}", c.cv_brier),
                    format!("{:.4}", c.cv_ece),
                    format!("{:.2}", c.cv_cal_slope),
                    format!("{:.3}", c.test_auroc),
                    gap,
                ],
            )
        })
        .collect();

    let notes = vec![
        format!("Objective: {}.", r.objective.label()),
        r.governance_notice.clone(),
    ];
    render_grid(
        &head,
        &rows,
        &notes,
        "Clinical AutoML candidate leaderboard (advisory)",
        format,
    )
}

/// Render an [`AutoMlReport`] as a Markdown report with provenance header, leaderboard, and
/// governance notice.
pub fn automl_report_markdown(r: &AutoMlReport) -> String {
    let mut out = format!(
        "# Clinical AutoML report\n\n\
         - Report: `{}`\n\
         - Dataset SHA-256: `{}`\n\
         - Results SHA-256: `{}`\n\
         - Engine: RustClinica {}\n\
         - Outcome: `{}` (positive class: `{}`)\n\
         - Preset: `{}` | Objective: {} | CV folds: {} ({})\n\
         - Cohort: {} rows, {} features, {} candidates evaluated\n\n\
         > **Governance notice:** {}\n\n\
         ## Advisory recommendation\n\n\
         {}\n\n\
         ## Candidate leaderboard\n\n{}",
        r.report_id,
        r.dataset_sha256,
        r.results_sha256,
        r.engine_version,
        r.spec.outcome,
        r.spec.positive_class,
        r.spec.preset.label(),
        r.result.objective.label(),
        r.result.cv_folds,
        if r.result.grouped {
            "patient-grouped"
        } else {
            "stratified"
        },
        r.result.n_rows,
        r.result.n_features,
        r.result.n_candidates,
        r.result.governance_notice,
        r.result.recommendation_summary,
        render_leaderboard(&r.result, TableFormat::Markdown),
    );
    if !r.result.warnings.is_empty() {
        out.push_str("\n## Warnings\n\n");
        for w in &r.result.warnings {
            out.push_str(&format!("- {w}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::generate;

    #[test]
    fn quick_preset_is_deterministic_and_verified() {
        let csv = generate();
        let mut spec = suggest_automl_source(DataSource::Csv(&csv))
            .unwrap()
            .expect("detect spec");
        spec.preset = SearchPreset::Quick;
        spec.cv_folds = 3;

        let a = analyze_automl_csv(&csv, Some(&spec)).unwrap();
        let b = analyze_automl_csv(&csv, Some(&spec)).unwrap();
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.result.n_candidates, 6);
        assert_eq!(a.result.leaderboard.len(), 6);
        assert_eq!(a.result.leaderboard[0].rank, 1);
        assert!(a.result.leaderboard[0].cv_auroc > 0.7);
        assert!(a.result.governance_notice.contains("Advisory ranking only"));

        // Verify all 3 GlassBox automl steps have extracted source code.
        let automl_steps: Vec<&StepRecord> = a
            .trace
            .steps
            .iter()
            .filter(|s| s.stage == "automl")
            .collect();
        assert_eq!(automl_steps.len(), 3);
        for st in automl_steps {
            assert!(!st.implementation.is_empty());
            for imp in &st.implementation {
                assert!(
                    !imp.source.is_empty() && !imp.source.contains("marker not found"),
                    "missing @glassbox excerpt for {}: {}",
                    imp.function,
                    imp.source
                );
            }
        }

        let md = automl_report_markdown(&a);
        assert!(md.contains("# Clinical AutoML report"));
        assert!(md.contains("Governance notice"));
        let csv_tbl = render_leaderboard(&a.result, TableFormat::Csv);
        assert!(csv_tbl.contains("Rank,Candidate,Family"));
    }

    #[test]
    fn custom_candidates_override_preset() {
        let csv = generate();
        let mut spec = suggest_automl_source(DataSource::Csv(&csv))
            .unwrap()
            .expect("detect spec");
        spec.cv_folds = 3;
        spec.custom_candidates = vec![
            AutoMlCandidateSpec {
                name: "Ridge 0.5".into(),
                config: ModelConfig::LogisticRegression {
                    l2: 0.5,
                    max_iter: 100,
                    tol: 1e-8,
                },
            },
            AutoMlCandidateSpec {
                name: "CART 3".into(),
                config: ModelConfig::DecisionTree {
                    max_depth: 3,
                    min_samples_leaf: 15,
                },
            },
        ];
        let rep = analyze_automl_csv(&csv, Some(&spec)).unwrap();
        assert_eq!(rep.result.n_candidates, 2);
        assert_eq!(rep.result.leaderboard.len(), 2);
        assert!(rep.result.leaderboard.iter().any(|c| c.name == "Ridge 0.5"));
    }
}
