//! Sentinel Monitoring (ADR 0022): post-deployment covariate shift (PSI, KS, SMD),
//! prediction drift, calibration & discrimination monitoring, and intersectional
//! bias screening with GlassBox provenance.
//!
//! **Strict governance boundary:** Sentinel is strictly advisory. It monitors a
//! frozen model on deployment data and proposes concrete review actions, but it
//! never automatically retrains, recalibrates, or redeploys a clinical model.

use crate::pipeline::{DataSource, ExperimentRecord};
use rustclinica_bias::{intersectional_audit, IntersectionalAudit};
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Column, Dataset, Error, Result, ENGINE_VERSION};
use rustclinica_features::binary_target;
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord, Trace};
use rustclinica_ml::{evaluate, Classifier};
use rustclinica_quality::{clean, CleaningConfig};
use rustclinica_stats::table_one::{render_grid, TableFormat};
use serde::{Deserialize, Serialize};

/// Version of the [`SentinelReport`] JSON schema.
pub const SENTINEL_SCHEMA_VERSION: u32 = 1;

/// Source of this module, embedded for GlassBox provenance inspection.
pub const SOURCE: &str = include_str!("sentinel.rs");

const FILE: &str = "crates/rustclinica-engine/src/sentinel.rs";

const GOVERNANCE_NOTICE: &str = "Advisory monitoring output only — RustClinica Sentinel never \
automatically retrains, recalibrates, or redeploys clinical models. Any model update, \
recalibration, or lifecycle promotion requires human clinical governance review and explicit \
approval in the Model Registry.";

/// Magnitude of distribution drift for a single monitored feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftLevel {
    /// PSI below the warning threshold.
    Stable,
    /// PSI at or above the warning threshold, below the alert threshold.
    Moderate,
    /// PSI at or above the alert threshold.
    Significant,
}

impl DriftLevel {
    /// Lowercase label for reports and tables.
    pub fn as_str(&self) -> &'static str {
        match self {
            DriftLevel::Stable => "stable",
            DriftLevel::Moderate => "moderate",
            DriftLevel::Significant => "significant",
        }
    }
}

/// Overall advisory monitoring status produced by Sentinel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentinelStatus {
    /// Covariates, predictions, calibration, and discrimination are within tolerance.
    Stable,
    /// Moderate drift or subgroup disparities warrant closer observation.
    Watch,
    /// Significant covariate shift, discrimination drop, or miscalibration requires governance review.
    ActionRequired,
}

impl SentinelStatus {
    /// Lowercase label for reports and tables.
    pub fn as_str(&self) -> &'static str {
        match self {
            SentinelStatus::Stable => "stable",
            SentinelStatus::Watch => "watch",
            SentinelStatus::ActionRequired => "action_required",
        }
    }
}

fn default_psi_warn() -> f64 {
    0.10
}
fn default_psi_alert() -> f64 {
    0.25
}
fn default_auroc_drop() -> f64 {
    0.05
}
fn default_oe_tol() -> f64 {
    0.20
}
fn default_min_group() -> usize {
    15
}

/// Threshold configuration for a Sentinel monitoring run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentinelSpec {
    /// PSI threshold for [`DriftLevel::Moderate`] (default `0.10`).
    #[serde(default = "default_psi_warn")]
    pub psi_warn: f64,
    /// PSI threshold for [`DriftLevel::Significant`] (default `0.25`).
    #[serde(default = "default_psi_alert")]
    pub psi_alert: f64,
    /// Maximum tolerable AUROC drop relative to development test AUROC (default `0.05`).
    #[serde(default = "default_auroc_drop")]
    pub max_auroc_drop: f64,
    /// Maximum tolerable absolute deviation of calibration O:E from `1.0` (default `0.20`).
    #[serde(default = "default_oe_tol")]
    pub calibration_oe_tolerance: f64,
    /// Minimum stratum size for intersectional bias gap calculations (default `15`).
    #[serde(default = "default_min_group")]
    pub min_group_size: usize,
}

impl Default for SentinelSpec {
    fn default() -> Self {
        Self {
            psi_warn: default_psi_warn(),
            psi_alert: default_psi_alert(),
            max_auroc_drop: default_auroc_drop(),
            calibration_oe_tolerance: default_oe_tol(),
            min_group_size: default_min_group(),
        }
    }
}

/// Distribution drift metrics for one numeric model feature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureDrift {
    /// Feature column name.
    pub column: String,
    /// Reference cohort mean.
    pub ref_mean: f64,
    /// Reference cohort standard deviation.
    pub ref_sd: f64,
    /// Deployment cohort mean.
    pub dep_mean: f64,
    /// Deployment cohort standard deviation.
    pub dep_sd: f64,
    /// Standardized mean difference `(dep_mean - ref_mean) / pooled_sd`.
    pub smd: f64,
    /// Two-sample Kolmogorov–Smirnov statistic in `[0, 1]`.
    pub ks_stat: f64,
    /// Population Stability Index (10 reference quantile bins).
    pub psi: f64,
    /// Advisory drift level derived from PSI thresholds.
    pub level: DriftLevel,
}

/// Structured advisory monitoring result produced by Sentinel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentinelResult {
    /// Overall advisory status (`stable`, `watch`, or `action_required`).
    pub status: SentinelStatus,
    /// Number of cleaned patients in the reference cohort.
    pub n_reference: usize,
    /// Number of cleaned patients in the deployment cohort.
    pub n_deployment: usize,
    /// Per-feature numeric covariate shift metrics.
    pub feature_drift: Vec<FeatureDrift>,
    /// Maximum PSI observed across numeric features.
    pub max_feature_psi: f64,
    /// Number of numeric features with moderate or significant shift.
    pub n_shifted_features: usize,
    /// Population Stability Index of predicted probabilities.
    pub prediction_psi: f64,
    /// Two-sample KS statistic of predicted probabilities.
    pub prediction_ks: f64,
    /// Mean predicted probability on the reference cohort.
    pub ref_mean_pred: f64,
    /// Mean predicted probability on the deployment cohort.
    pub dep_mean_pred: f64,
    /// Development held-out test AUROC from the frozen [`ExperimentRecord`].
    pub dev_auroc: f64,
    /// Deployment AUROC when outcomes are available in the deployment cohort.
    pub dep_auroc: Option<f64>,
    /// Change in AUROC (`dep_auroc - dev_auroc`), negative when discrimination degrades.
    pub auroc_delta: Option<f64>,
    /// Development held-out test Brier score.
    pub dev_brier: f64,
    /// Deployment Brier score when outcomes are available.
    pub dep_brier: Option<f64>,
    /// Deployment observed-to-expected event ratio (`O:E`) when outcomes are available.
    pub calibration_oe: Option<f64>,
    /// Deployment logistic calibration slope when outcomes are available.
    pub calibration_slope: Option<f64>,
    /// Intersectional subgroup bias audit on the deployment cohort (when outcomes & sensitive columns exist).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intersectional_bias: Option<IntersectionalAudit>,
    /// Concrete advisory actions proposed for human clinical governance review.
    pub proposed_actions: Vec<String>,
    /// Explicit governance boundary statement.
    pub governance_notice: String,
    /// Advisory monitoring warnings.
    pub warnings: Vec<String>,
}

/// Full reproducible Sentinel monitoring report with GlassBox provenance trace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentinelReport {
    /// JSON schema version ([`SENTINEL_SCHEMA_VERSION`]).
    pub schema_version: u32,
    /// RustClinica engine version string.
    pub engine_version: String,
    /// Deterministic SHA-256 identifier for this monitoring run.
    pub report_id: String,
    /// SHA-256 of the reference cohort bytes.
    pub reference_sha256: String,
    /// SHA-256 of the deployment cohort bytes.
    pub deployment_sha256: String,
    /// Monitoring threshold specification used.
    pub spec: SentinelSpec,
    /// Structured monitoring metrics, bias audit, and advisory actions.
    pub result: SentinelResult,
    /// GlassBox provenance trace of all monitoring steps.
    pub trace: Trace,
    /// SHA-256 of all deterministic fields (timings excluded).
    pub results_sha256: String,
}

fn mean_sd(vals: &[f64]) -> (f64, f64) {
    if vals.is_empty() {
        return (0.0, 0.0);
    }
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let var = if vals.len() > 1 {
        vals.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / (n - 1.0)
    } else {
        0.0
    };
    (mean, var.sqrt())
}

fn ks_two_sample(ref_vals: &[f64], dep_vals: &[f64]) -> f64 {
    if ref_vals.is_empty() || dep_vals.is_empty() {
        return 0.0;
    }
    let mut a = ref_vals.to_vec();
    let mut b = dep_vals.to_vec();
    a.sort_by(|x, y| x.total_cmp(y));
    b.sort_by(|x, y| x.total_cmp(y));

    let na = a.len() as f64;
    let nb = b.len() as f64;
    let mut i = 0usize;
    let mut j = 0usize;
    let mut max_d = 0.0_f64;

    while i < a.len() && j < b.len() {
        let x = a[i].min(b[j]);
        while i < a.len() && a[i] <= x {
            i += 1;
        }
        while j < b.len() && b[j] <= x {
            j += 1;
        }
        let d = (i as f64 / na - j as f64 / nb).abs();
        if d > max_d {
            max_d = d;
        }
    }
    max_d
}

fn psi_10_bins(ref_vals: &[f64], dep_vals: &[f64]) -> f64 {
    if ref_vals.is_empty() || dep_vals.is_empty() {
        return 0.0;
    }
    let mut sorted_ref = ref_vals.to_vec();
    sorted_ref.sort_by(|x, y| x.total_cmp(y));

    let mut edges = Vec::with_capacity(9);
    for k in 1..10 {
        let idx = ((k * sorted_ref.len()) / 10).min(sorted_ref.len() - 1);
        let e = sorted_ref[idx];
        if edges.last().copied().map_or(true, |prev: f64| e > prev) {
            edges.push(e);
        }
    }

    let n_bins = edges.len() + 1;
    let mut ref_counts = vec![0usize; n_bins];
    let mut dep_counts = vec![0usize; n_bins];

    let bin_of = |x: f64| -> usize { edges.iter().take_while(|&&e| x > e).count() };
    for &x in ref_vals {
        ref_counts[bin_of(x)] += 1;
    }
    for &x in dep_vals {
        dep_counts[bin_of(x)] += 1;
    }

    let n_ref = ref_vals.len() as f64;
    let n_dep = dep_vals.len() as f64;
    let eps = 1e-6_f64;

    let mut psi = 0.0_f64;
    for b in 0..n_bins {
        let p = (ref_counts[b] as f64 / n_ref).max(eps);
        let q = (dep_counts[b] as f64 / n_dep).max(eps);
        psi += (q - p) * (q / p).ln();
    }
    psi.max(0.0)
}

// @glassbox:begin compute_covariate_shift
fn compute_covariate_shift(
    ref_data: &Dataset,
    dep_data: &Dataset,
    features: &[String],
    spec: &SentinelSpec,
) -> (Vec<FeatureDrift>, f64, usize, StepRecord) {
    let mut step = StepBuilder::begin(
        "sentinel_covariate_shift",
        "monitoring",
        "Sentinel covariate shift monitoring (PSI, KS, SMD)",
    )
    .purpose(
        "Quantify numeric feature distribution drift between the reference cohort and the \
         deployment cohort using Population Stability Index (10 reference quantile bins), \
         two-sample Kolmogorov–Smirnov distance, and standardized mean difference.",
    )
    .method(&format!(
        "For each numeric model feature, compute reference and deployment mean/SD, pooled-SD \
         standardized mean difference (SMD), two-sample KS statistic, and 10-bin reference-quantile \
         PSI. Classify drift as stable (PSI < {:.2}), moderate ({:.2} <= PSI < {:.2}), or \
         significant (PSI >= {:.2}).",
        spec.psi_warn, spec.psi_warn, spec.psi_alert, spec.psi_alert
    ))
    .implementation(Implementation::new(
        "rustclinica_engine::sentinel::compute_covariate_shift",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::to_value(spec).unwrap_or_default())
    .input(
        dep_data.n_rows(),
        features.len(),
        "Cleaned reference and deployment cohorts",
    )
    .limitation(
        "Univariate covariate shift metrics do not capture joint feature-correlation drift; \
         always inspect prediction drift and outcome calibration alongside feature PSI.",
    );

    let mut drifts = Vec::new();
    let mut max_psi = 0.0_f64;
    let mut n_shifted = 0usize;

    for col_name in features {
        let (Ok(Column::Numeric(r_col)), Ok(Column::Numeric(d_col))) =
            (ref_data.column(col_name), dep_data.column(col_name))
        else {
            continue;
        };
        let r_vals: Vec<f64> = r_col
            .iter()
            .filter_map(|v| *v)
            .filter(|v| v.is_finite())
            .collect();
        let d_vals: Vec<f64> = d_col
            .iter()
            .filter_map(|v| *v)
            .filter(|v| v.is_finite())
            .collect();
        if r_vals.is_empty() || d_vals.is_empty() {
            continue;
        }
        let (ref_mean, ref_sd) = mean_sd(&r_vals);
        let (dep_mean, dep_sd) = mean_sd(&d_vals);
        let pooled = ((ref_sd * ref_sd + dep_sd * dep_sd) / 2.0).sqrt();
        let smd = if pooled > 1e-12 {
            (dep_mean - ref_mean) / pooled
        } else {
            0.0
        };
        let ks_stat = ks_two_sample(&r_vals, &d_vals);
        let psi = psi_10_bins(&r_vals, &d_vals);
        let level = if psi >= spec.psi_alert {
            DriftLevel::Significant
        } else if psi >= spec.psi_warn {
            DriftLevel::Moderate
        } else {
            DriftLevel::Stable
        };
        if psi > max_psi {
            max_psi = psi;
        }
        if level != DriftLevel::Stable {
            n_shifted += 1;
            step.warn(format!(
                "Feature '{}' shows {} shift (PSI={psi:.3}, KS={ks_stat:.3}, SMD={smd:+.3}).",
                col_name,
                level.as_str()
            ));
        }
        drifts.push(FeatureDrift {
            column: col_name.clone(),
            ref_mean,
            ref_sd,
            dep_mean,
            dep_sd,
            smd,
            ks_stat,
            psi,
            level,
        });
    }

    step.artifacts(serde_json::to_value(&drifts).unwrap_or_default());
    step.output(drifts.len(), 8, "Per-feature covariate shift summary");
    (drifts, max_psi, n_shifted, step.finish())
}
// @glassbox:end compute_covariate_shift

struct PredCalSummary {
    prediction_psi: f64,
    prediction_ks: f64,
    ref_mean_pred: f64,
    dep_mean_pred: f64,
    dev_auroc: f64,
    dep_auroc: Option<f64>,
    auroc_delta: Option<f64>,
    dev_brier: f64,
    dep_brier: Option<f64>,
    calibration_oe: Option<f64>,
    calibration_slope: Option<f64>,
}

// @glassbox:begin compute_prediction_and_calibration
fn compute_prediction_and_calibration(
    record: &ExperimentRecord,
    ref_probs: &[f64],
    dep_probs: &[f64],
    dep_y: Option<&[f64]>,
    spec: &SentinelSpec,
) -> (PredCalSummary, StepRecord) {
    let mut step = StepBuilder::begin(
        "sentinel_prediction_and_calibration",
        "monitoring",
        "Sentinel prediction drift and calibration audit",
    )
    .purpose(
        "Measure predicted-risk distribution drift (PSI and KS) and, when deployment outcomes \
         are available, compare AUROC, Brier score, calibration O:E, and calibration slope against \
         the frozen development test performance.",
    )
    .method(&format!(
        "Score both reference and deployment cohorts with the frozen preprocessor and model \
         without refitting. Compute 10-bin PSI and two-sample KS between predicted risk \
         distributions. When outcome labels are present, evaluate deployment AUROC, Brier score, \
         observed-to-expected ratio O:E (tolerance +/-{:.2}), and logistic calibration slope, and \
         flag AUROC drops exceeding {:.3}.",
        spec.calibration_oe_tolerance, spec.max_auroc_drop
    ))
    .implementation(Implementation::new(
        "rustclinica_engine::sentinel::compute_prediction_and_calibration",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::to_value(spec).unwrap_or_default())
    .input(
        dep_probs.len(),
        1,
        "Frozen-model predicted probabilities (and deployment outcomes when present)",
    )
    .limitation(
        "Without outcome labels, prediction drift alone cannot distinguish harmless case-mix \
         changes from true concept drift.",
    );

    let prediction_psi = psi_10_bins(ref_probs, dep_probs);
    let prediction_ks = ks_two_sample(ref_probs, dep_probs);
    let (ref_mean_pred, _) = mean_sd(ref_probs);
    let (dep_mean_pred, _) = mean_sd(dep_probs);

    let dev_auroc = record.test_evaluation.auroc.unwrap_or(0.0);
    let dev_brier = record.test_evaluation.brier;

    let (dep_auroc, auroc_delta, dep_brier, calibration_oe, calibration_slope) =
        if let Some(y) = dep_y {
            let (eval, _) = evaluate(dep_probs, y, record.config.threshold, "sentinel_deployment");
            let events = y.iter().filter(|&&v| v == 1.0).count() as f64;
            let expected: f64 = dep_probs.iter().sum();
            let oe = if expected > 1e-12 {
                Some(events / expected)
            } else {
                None
            };
            let delta = eval.auroc.map(|a| a - dev_auroc);
            (
                eval.auroc,
                delta,
                Some(eval.brier),
                oe,
                eval.calibration_slope,
            )
        } else {
            step.warn(
                "Deployment cohort has no outcome column; discrimination and calibration drift \
                 could not be evaluated."
                    .to_string(),
            );
            (None, None, None, None, None)
        };

    if prediction_psi >= spec.psi_alert {
        step.warn(format!(
            "Predicted probability distribution shows significant shift (PSI={prediction_psi:.3}, KS={prediction_ks:.3})."
        ));
    } else if prediction_psi >= spec.psi_warn {
        step.warn(format!(
            "Predicted probability distribution shows moderate shift (PSI={prediction_psi:.3}, KS={prediction_ks:.3})."
        ));
    }
    if let Some(delta) = auroc_delta {
        if delta < -spec.max_auroc_drop {
            step.warn(format!(
                "Deployment AUROC dropped by {:.3} relative to development ({:.3} -> {:.3}).",
                -delta,
                dev_auroc,
                dep_auroc.unwrap_or(0.0)
            ));
        }
    }
    if let Some(oe) = calibration_oe {
        if (oe - 1.0).abs() > spec.calibration_oe_tolerance {
            step.warn(format!(
                "Deployment calibration O:E is {oe:.3} (outside 1.0 +/- {:.2}).",
                spec.calibration_oe_tolerance
            ));
        }
    }

    let summary = PredCalSummary {
        prediction_psi,
        prediction_ks,
        ref_mean_pred,
        dep_mean_pred,
        dev_auroc,
        dep_auroc,
        auroc_delta,
        dev_brier,
        dep_brier,
        calibration_oe,
        calibration_slope,
    };

    step.artifacts(serde_json::json!({
        "prediction_psi": summary.prediction_psi,
        "prediction_ks": summary.prediction_ks,
        "ref_mean_pred": summary.ref_mean_pred,
        "dep_mean_pred": summary.dep_mean_pred,
        "dev_auroc": summary.dev_auroc,
        "dep_auroc": summary.dep_auroc,
        "auroc_delta": summary.auroc_delta,
        "calibration_oe": summary.calibration_oe,
        "calibration_slope": summary.calibration_slope,
    }));
    step.output(1, 9, "Prediction drift and calibration summary");
    (summary, step.finish())
}
// @glassbox:end compute_prediction_and_calibration

// @glassbox:begin compute_governance_review
#[allow(clippy::too_many_arguments)]
fn compute_governance_review(
    n_reference: usize,
    n_deployment: usize,
    feature_drift: Vec<FeatureDrift>,
    max_feature_psi: f64,
    n_shifted_features: usize,
    pred_cal: PredCalSummary,
    intersectional_bias: Option<IntersectionalAudit>,
    spec: &SentinelSpec,
) -> (SentinelResult, StepRecord) {
    let mut step = StepBuilder::begin(
        "sentinel_governance_review",
        "monitoring",
        "Sentinel advisory governance synthesis",
    )
    .purpose(
        "Synthesize covariate shift, prediction drift, calibration, discrimination, and \
         intersectional fairness signals into an advisory Sentinel status and concrete review \
         actions for human clinical governance.",
    )
    .method(
        "Assign action_required if any feature PSI >= psi_alert, prediction PSI >= psi_alert, \
         AUROC drop exceeds max_auroc_drop, or calibration O:E deviates from 1.0 by more than \
         calibration_oe_tolerance; assign watch if moderate drift or intersectional fairness \
         warnings are present; otherwise assign stable. Never perform automated model updates.",
    )
    .implementation(Implementation::new(
        "rustclinica_engine::sentinel::compute_governance_review",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::to_value(spec).unwrap_or_default())
    .input(
        feature_drift.len(),
        1,
        "Covariate, prediction, calibration, and fairness monitoring signals",
    )
    .limitation(
        "Sentinel status thresholds are screening defaults and must be calibrated to institutional \
         clinical risk tolerance.",
    );

    let mut warnings = Vec::new();
    let mut proposed_actions = Vec::new();

    let sig_features: Vec<&str> = feature_drift
        .iter()
        .filter(|f| f.level == DriftLevel::Significant)
        .map(|f| f.column.as_str())
        .collect();
    let mod_features: Vec<&str> = feature_drift
        .iter()
        .filter(|f| f.level == DriftLevel::Moderate)
        .map(|f| f.column.as_str())
        .collect();

    if !sig_features.is_empty() {
        warnings.push(format!(
            "Significant covariate shift (PSI >= {:.2}) in: {}.",
            spec.psi_alert,
            sig_features.join(", ")
        ));
        proposed_actions.push(format!(
            "Audit upstream clinical coding, lab units, and case-mix changes for shifted features ({}).",
            sig_features.join(", ")
        ));
    } else if !mod_features.is_empty() {
        warnings.push(format!(
            "Moderate covariate shift (PSI >= {:.2}) in: {}.",
            spec.psi_warn,
            mod_features.join(", ")
        ));
        proposed_actions.push(format!(
            "Continue monitoring moderately shifted features ({}) on the next reporting window.",
            mod_features.join(", ")
        ));
    }

    let pred_sig = pred_cal.prediction_psi >= spec.psi_alert;
    let pred_mod = pred_cal.prediction_psi >= spec.psi_warn;
    if pred_sig {
        warnings.push(format!(
            "Significant prediction risk shift (PSI={:.3}, KS={:.3}).",
            pred_cal.prediction_psi, pred_cal.prediction_ks
        ));
        proposed_actions.push(
            "Review predicted risk score distribution shift with the clinical safety committee."
                .to_string(),
        );
    } else if pred_mod {
        warnings.push(format!(
            "Moderate prediction risk shift (PSI={:.3}, KS={:.3}).",
            pred_cal.prediction_psi, pred_cal.prediction_ks
        ));
    }

    let auroc_degraded = pred_cal
        .auroc_delta
        .is_some_and(|d| d < -spec.max_auroc_drop);
    if auroc_degraded {
        warnings.push(format!(
            "Discrimination degraded beyond tolerance: AUROC delta {:.3} (< -{:.3}).",
            pred_cal.auroc_delta.unwrap_or(0.0),
            spec.max_auroc_drop
        ));
        proposed_actions.push(
            "Convene governance review to evaluate offline retraining on recent local data (never auto-retrain)."
                .to_string(),
        );
    }

    let cal_miscalibrated = pred_cal
        .calibration_oe
        .is_some_and(|oe| (oe - 1.0).abs() > spec.calibration_oe_tolerance);
    if cal_miscalibrated {
        warnings.push(format!(
            "Calibration O:E ({:.3}) is outside 1.0 +/- {:.2}.",
            pred_cal.calibration_oe.unwrap_or(0.0),
            spec.calibration_oe_tolerance
        ));
        proposed_actions.push(
            "Evaluate offline logistic recalibration (intercept/slope) and submit any updated candidate through Model Registry governance approval."
                .to_string(),
        );
    }

    let bias_flagged = intersectional_bias.as_ref().is_some_and(|b| {
        b.auroc_gap.is_some_and(|g| g > 0.10)
            || b.equalized_odds_gap.is_some_and(|g| g > 0.10)
            || b.disparate_impact_ratio.is_some_and(|r| r < 0.80)
            || b.max_calibration_oe_dev.is_some_and(|d| d > 0.20)
    });
    if let Some(bias) = &intersectional_bias {
        for w in &bias.warnings {
            warnings.push(w.clone());
        }
        if bias_flagged {
            proposed_actions.push(
                "Investigate intersectional subgroup disparities across sensitive strata before continuing or expanding clinical use."
                    .to_string(),
            );
        }
    }

    let status = if !sig_features.is_empty() || pred_sig || auroc_degraded || cal_miscalibrated {
        SentinelStatus::ActionRequired
    } else if !mod_features.is_empty() || pred_mod || bias_flagged {
        SentinelStatus::Watch
    } else {
        SentinelStatus::Stable
    };

    if proposed_actions.is_empty() {
        proposed_actions.push(
            "No immediate corrective action indicated; maintain scheduled Sentinel monitoring."
                .to_string(),
        );
    }

    for w in &warnings {
        step.warn(w.clone());
    }

    let result = SentinelResult {
        status,
        n_reference,
        n_deployment,
        feature_drift,
        max_feature_psi,
        n_shifted_features,
        prediction_psi: pred_cal.prediction_psi,
        prediction_ks: pred_cal.prediction_ks,
        ref_mean_pred: pred_cal.ref_mean_pred,
        dep_mean_pred: pred_cal.dep_mean_pred,
        dev_auroc: pred_cal.dev_auroc,
        dep_auroc: pred_cal.dep_auroc,
        auroc_delta: pred_cal.auroc_delta,
        dev_brier: pred_cal.dev_brier,
        dep_brier: pred_cal.dep_brier,
        calibration_oe: pred_cal.calibration_oe,
        calibration_slope: pred_cal.calibration_slope,
        intersectional_bias,
        proposed_actions,
        governance_notice: GOVERNANCE_NOTICE.to_string(),
        warnings,
    };

    step.artifacts(serde_json::json!({
        "status": result.status,
        "max_feature_psi": result.max_feature_psi,
        "n_shifted_features": result.n_shifted_features,
        "proposed_actions": result.proposed_actions,
    }));
    step.output(1, 4, "Advisory Sentinel status and governance actions");
    (result, step.finish())
}
// @glassbox:end compute_governance_review

fn clean_for_sentinel(
    raw: &Dataset,
    record: &ExperimentRecord,
    has_target: bool,
) -> Result<Dataset> {
    let cfg = &record.config;
    let cleaning = CleaningConfig {
        drop_duplicates: cfg.drop_duplicates,
        ignore_for_duplicates: cfg.id_columns.clone(),
        plausibility_rules: cfg.plausibility_rules.clone(),
        implausible_action: cfg.implausible_action,
        require_present: if has_target {
            vec![cfg.target.clone()]
        } else {
            vec![]
        },
    };
    let (cleaned, _) = clean(raw, &cleaning)?;
    Ok(cleaned)
}

fn resolve_sensitive_columns(record: &ExperimentRecord, dataset: &Dataset) -> Vec<String> {
    let mut cols: Vec<String> = record
        .config
        .subgroups
        .iter()
        .map(|s| s.column.clone())
        .filter(|c| dataset.index_of(c).is_ok())
        .collect();
    if cols.is_empty() {
        for candidate in ["sex", "gender", "age", "ethnicity", "race"] {
            if dataset.index_of(candidate).is_ok() {
                cols.push(candidate.to_string());
            }
        }
    }
    cols
}

/// Run Sentinel post-deployment monitoring comparing a `deployment` cohort
/// against a `reference` cohort under a frozen [`ExperimentRecord`].
///
/// Sentinel is strictly advisory and never modifies, retrains, recalibrates,
/// or redeploys the model.
pub fn analyze_sentinel_source(
    record: &ExperimentRecord,
    reference: DataSource,
    deployment: DataSource,
    spec: Option<&SentinelSpec>,
) -> Result<SentinelReport> {
    let spec = spec.cloned().unwrap_or_default();
    let reference_sha256 = sha256_hex(reference.bytes());
    let deployment_sha256 = sha256_hex(deployment.bytes());

    let (ref_raw, _) = reference.load()?;
    let (dep_raw, _) = deployment.load()?;

    let missing_ref: Vec<&str> = record
        .config
        .features
        .iter()
        .filter(|c| ref_raw.index_of(c).is_err())
        .map(String::as_str)
        .collect();
    if !missing_ref.is_empty() {
        return Err(Error::Config(format!(
            "reference cohort lacks required model feature(s): {}",
            missing_ref.join(", ")
        )));
    }
    let missing_dep: Vec<&str> = record
        .config
        .features
        .iter()
        .filter(|c| dep_raw.index_of(c).is_err())
        .map(String::as_str)
        .collect();
    if !missing_dep.is_empty() {
        return Err(Error::Config(format!(
            "deployment cohort lacks required model feature(s): {}",
            missing_dep.join(", ")
        )));
    }

    let ref_has_target = ref_raw.index_of(&record.config.target).is_ok();
    let dep_has_target = dep_raw.index_of(&record.config.target).is_ok();

    let ref_data = clean_for_sentinel(&ref_raw, record, ref_has_target)?;
    let dep_data = clean_for_sentinel(&dep_raw, record, dep_has_target)?;

    if ref_data.n_rows() == 0 || dep_data.n_rows() == 0 {
        return Err(Error::Config(
            "reference and deployment cohorts must each contain at least one row after cleaning"
                .to_string(),
        ));
    }

    let (ref_x, _) = record.preprocessor.transform(&ref_data)?;
    let (dep_x, _) = record.preprocessor.transform(&dep_data)?;
    let ref_probs = record.model.predict_proba_batch(&ref_x.rows);
    let dep_probs = record.model.predict_proba_batch(&dep_x.rows);

    let dep_y = if dep_has_target {
        Some(binary_target(
            &dep_data,
            &record.config.target,
            &record.config.positive_label,
        )?)
    } else {
        None
    };

    let mut trace = Trace::default();

    // 1. Covariate shift (PSI, KS, SMD)
    let (feature_drift, max_feature_psi, n_shifted_features, shift_step) =
        compute_covariate_shift(&ref_data, &dep_data, &record.config.features, &spec);
    trace.push(shift_step);

    // 2. Prediction drift and outcome calibration/discrimination
    let (pred_cal, pred_step) =
        compute_prediction_and_calibration(record, &ref_probs, &dep_probs, dep_y.as_deref(), &spec);
    trace.push(pred_step);

    // 3. Intersectional bias audit on deployment (when outcomes & sensitive columns exist)
    let sensitive_cols = resolve_sensitive_columns(record, &dep_data);
    let intersectional_bias =
        if let (Some(y), false) = (dep_y.as_deref(), sensitive_cols.is_empty()) {
            let row_indices: Vec<usize> = (0..dep_data.n_rows()).collect();
            let (audit, bias_step) = intersectional_audit(
                &dep_data,
                &row_indices,
                y,
                &dep_probs,
                &sensitive_cols,
                record.config.threshold,
                spec.min_group_size,
            );
            trace.push(bias_step);
            Some(audit)
        } else {
            None
        };

    // 4. Advisory governance review
    let (result, gov_step) = compute_governance_review(
        ref_data.n_rows(),
        dep_data.n_rows(),
        feature_drift,
        max_feature_psi,
        n_shifted_features,
        pred_cal,
        intersectional_bias,
        &spec,
    );
    trace.push(gov_step);

    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let report_id = sha256_hex(
        format!(
            "{}\n{reference_sha256}\n{deployment_sha256}\n{spec_json}\n{ENGINE_VERSION}",
            record.results_sha256
        )
        .as_bytes(),
    );

    let mut report = SentinelReport {
        schema_version: SENTINEL_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id,
        reference_sha256,
        deployment_sha256,
        spec,
        result,
        trace,
        results_sha256: String::new(),
    };
    report.results_sha256 = sentinel_hash(&report);
    Ok(report)
}

/// Run Sentinel monitoring on CSV reference and deployment strings.
pub fn analyze_sentinel_csv(
    record: &ExperimentRecord,
    reference_csv: &str,
    deployment_csv: &str,
    spec: Option<&SentinelSpec>,
) -> Result<SentinelReport> {
    analyze_sentinel_source(
        record,
        DataSource::Csv(reference_csv),
        DataSource::Csv(deployment_csv),
        spec,
    )
}

/// Deterministic SHA-256 hash of a [`SentinelReport`] (timings and hash field excluded).
pub fn sentinel_hash(r: &SentinelReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// Render the per-feature covariate shift table in a publication format.
pub fn render_drift_table(r: &SentinelResult, format: TableFormat) -> String {
    let headers = vec![
        "Feature".to_string(),
        "Ref Mean (SD)".to_string(),
        "Dep Mean (SD)".to_string(),
        "SMD".to_string(),
        "KS".to_string(),
        "PSI".to_string(),
        "Level".to_string(),
    ];
    let rows: Vec<(bool, Vec<String>)> = r
        .feature_drift
        .iter()
        .map(|f| {
            (
                false,
                vec![
                    f.column.clone(),
                    format!("{:.2} ({:.2})", f.ref_mean, f.ref_sd),
                    format!("{:.2} ({:.2})", f.dep_mean, f.dep_sd),
                    format!("{:+.3}", f.smd),
                    format!("{:.3}", f.ks_stat),
                    format!("{:.3}", f.psi),
                    f.level.as_str().to_string(),
                ],
            )
        })
        .collect();
    render_grid(&headers, &rows, &[], "Sentinel Covariate Shift", format)
}

/// Render the intersectional bias strata table in a publication format.
pub fn render_intersectional_table(audit: &IntersectionalAudit, format: TableFormat) -> String {
    let headers = vec![
        "Stratum".to_string(),
        "N".to_string(),
        "Events".to_string(),
        "Prevalence".to_string(),
        "Mean Pred".to_string(),
        "Cal O:E".to_string(),
        "AUROC".to_string(),
        "Brier".to_string(),
        "TPR".to_string(),
        "FPR".to_string(),
        "Sel Rate".to_string(),
    ];
    let opt_f = |v: Option<f64>| v.map_or_else(|| "—".to_string(), |x| format!("{x:.3}"));
    let rows: Vec<(bool, Vec<String>)> = audit
        .strata
        .iter()
        .map(|s| {
            (
                false,
                vec![
                    s.label.clone(),
                    s.n.to_string(),
                    s.events.to_string(),
                    format!("{:.3}", s.prevalence),
                    format!("{:.3}", s.mean_predicted),
                    opt_f(s.calibration_oe),
                    opt_f(s.auroc),
                    format!("{:.3}", s.brier),
                    opt_f(s.tpr),
                    opt_f(s.fpr),
                    format!("{:.3}", s.selection_rate),
                ],
            )
        })
        .collect();
    render_grid(
        &headers,
        &rows,
        &[],
        "Intersectional Subgroup Bias Audit",
        format,
    )
}

/// Render a complete Sentinel monitoring report as Markdown.
pub fn sentinel_report_markdown(r: &SentinelReport) -> String {
    let res = &r.result;
    let mut out = String::new();
    out.push_str("# Sentinel Monitoring Report\n\n");
    out.push_str(&format!(
        "- **Status:** `{}`\n- **Report ID:** `{}`\n- **Results SHA-256:** `{}`\n- **Engine:** `{}`\n- **Reference N:** {} | **Deployment N:** {}\n\n",
        res.status.as_str(),
        &r.report_id[..12.min(r.report_id.len())],
        &r.results_sha256[..12.min(r.results_sha256.len())],
        r.engine_version,
        res.n_reference,
        res.n_deployment
    ));

    out.push_str("## Governance notice\n\n");
    out.push_str(&res.governance_notice);
    out.push_str("\n\n");

    out.push_str("## Prediction & calibration summary\n\n");
    out.push_str(&format!(
        "- **Prediction PSI:** {:.3} | **Prediction KS:** {:.3}\n",
        res.prediction_psi, res.prediction_ks
    ));
    out.push_str(&format!(
        "- **Mean predicted risk:** {:.3} (ref) → {:.3} (dep)\n",
        res.ref_mean_pred, res.dep_mean_pred
    ));
    out.push_str(&format!(
        "- **AUROC:** {:.3} (dev) → {} (dep, delta {})\n",
        res.dev_auroc,
        res.dep_auroc
            .map_or_else(|| "n/a".to_string(), |v| format!("{v:.3}")),
        res.auroc_delta
            .map_or_else(|| "n/a".to_string(), |v| format!("{v:+.3}"))
    ));
    out.push_str(&format!(
        "- **Brier score:** {:.3} (dev) → {}\n",
        res.dev_brier,
        res.dep_brier
            .map_or_else(|| "n/a".to_string(), |v| format!("{v:.3}"))
    ));
    out.push_str(&format!(
        "- **Calibration O:E:** {} | **Slope:** {}\n\n",
        res.calibration_oe
            .map_or_else(|| "n/a".to_string(), |v| format!("{v:.3}")),
        res.calibration_slope
            .map_or_else(|| "n/a".to_string(), |v| format!("{v:.3}"))
    ));

    out.push_str("## Covariate shift\n\n");
    out.push_str(&render_drift_table(res, TableFormat::Markdown));
    out.push('\n');

    if let Some(audit) = &res.intersectional_bias {
        out.push_str("\n## Intersectional bias audit\n\n");
        out.push_str(&format!(
            "- **Axes:** {}\n- **Worst-group AUROC:** {} | **AUROC gap:** {} | **Equalized odds gap:** {} | **Disparate impact ratio:** {}\n\n",
            audit.axes.join(", "),
            audit.worst_group_auroc.map_or_else(|| "n/a".into(), |v| format!("{v:.3}")),
            audit.auroc_gap.map_or_else(|| "n/a".into(), |v| format!("{v:.3}")),
            audit.equalized_odds_gap.map_or_else(|| "n/a".into(), |v| format!("{v:.3}")),
            audit.disparate_impact_ratio.map_or_else(|| "n/a".into(), |v| format!("{v:.3}")),
        ));
        out.push_str(&render_intersectional_table(audit, TableFormat::Markdown));
        out.push('\n');
    }

    out.push_str("\n## Proposed advisory actions\n\n");
    for action in &res.proposed_actions {
        out.push_str(&format!("- {action}\n"));
    }

    if !res.warnings.is_empty() {
        out.push_str("\n## Warnings\n\n");
        for w in &res.warnings {
            out.push_str(&format!("- {w}\n"));
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{default_config, run_pipeline, sample};
    use rustclinica_data::{read_csv, IngestOptions};

    fn developed() -> (String, ExperimentRecord) {
        let csv = sample::generate();
        let (d, _) = read_csv(&csv, &IngestOptions::default()).unwrap();
        let rec = run_pipeline(&csv, &default_config(&d)).unwrap();
        (csv, rec)
    }

    #[test]
    fn identical_cohorts_have_zero_shift_and_stable_status() {
        let (csv, rec) = developed();
        let report = analyze_sentinel_csv(&rec, &csv, &csv, None).unwrap();
        assert!(report.result.max_feature_psi < 1e-9);
        assert!(report.result.prediction_psi < 1e-9);
        assert!(report.result.prediction_ks < 1e-9);
        assert_eq!(report.result.n_shifted_features, 0);
        for f in &report.result.feature_drift {
            assert!(f.psi < 1e-9, "feature {} psi {}", f.column, f.psi);
            assert!(f.ks_stat < 1e-9);
            assert!(f.smd.abs() < 1e-9);
            assert_eq!(f.level, DriftLevel::Stable);
        }
        assert!(
            report
                .result
                .governance_notice
                .contains("never automatically retrains"),
            "{}",
            report.result.governance_notice
        );
    }

    #[test]
    fn external_shifted_cohort_produces_drift_calibration_bias_and_verified_glassbox() {
        let (ref_csv, rec) = developed();
        let dep_csv = sample::generate_external();

        let a = analyze_sentinel_csv(&rec, &ref_csv, &dep_csv, None).unwrap();
        let b = analyze_sentinel_csv(&rec, &ref_csv, &dep_csv, None).unwrap();

        // Deterministic hashes.
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.results_sha256, b.results_sha256);

        // Finite shift metrics and calibration O:E.
        assert!(!a.result.feature_drift.is_empty());
        assert!(a.result.max_feature_psi.is_finite() && a.result.max_feature_psi > 0.0);
        assert!(a.result.prediction_psi.is_finite());
        assert!(a.result.prediction_ks.is_finite());
        assert!(a.result.calibration_oe.is_some());
        assert!(a.result.dep_auroc.is_some());
        assert_eq!(a.result.status, SentinelStatus::ActionRequired);

        // Intersectional bias audit present with strata.
        let bias = a.result.intersectional_bias.as_ref().unwrap();
        assert!(!bias.strata.is_empty());

        // GlassBox monitoring steps and markers verified.
        let step_ids: Vec<&str> = a.trace.steps.iter().map(|s| s.id.as_str()).collect();
        assert!(step_ids.contains(&"sentinel_covariate_shift"));
        assert!(step_ids.contains(&"sentinel_prediction_and_calibration"));
        assert!(step_ids.contains(&"intersectional_bias_audit"));
        assert!(step_ids.contains(&"sentinel_governance_review"));
        for step in &a.trace.steps {
            for imp in &step.implementation {
                assert!(
                    !imp.source.is_empty(),
                    "empty GlassBox source for {}",
                    step.id
                );
                assert!(
                    !imp.source.contains("source markers for"),
                    "missing GlassBox markers for {}",
                    step.id
                );
            }
        }

        // Markdown & table rendering.
        let md = sentinel_report_markdown(&a);
        assert!(md.starts_with("# Sentinel Monitoring Report"));
        assert!(md.contains("Governance notice"));
        assert!(md.contains("Intersectional bias audit"));
    }
}
