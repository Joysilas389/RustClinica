//! Results of a study run.

use crate::model::Model;
use rustclinica_bias::{FairnessReport, Gap};
use rustclinica_engine::ExperimentRecord;
use rustclinica_explainability::FeatureImportance;
use rustclinica_glassbox::StepRecord;
use rustclinica_ml::metrics::Proportion;
use rustclinica_ml::Evaluation;
use rustclinica_store::{SaveOutcome, Store};
use std::fmt::Write;

/// One trained and evaluated model, with its complete record.
#[derive(Debug, Clone)]
pub struct Experiment {
    record: ExperimentRecord,
}

fn f3(x: Option<f64>) -> String {
    x.map_or("–".into(), |v| format!("{v:.3}"))
}

fn prop(p: &Proportion) -> String {
    match (p.value, p.lower, p.upper) {
        (Some(v), Some(l), Some(u)) => format!("{v:.3} ({l:.3}–{u:.3})"),
        _ => "–".into(),
    }
}

impl Experiment {
    pub(crate) fn new(record: ExperimentRecord) -> Self {
        Self { record }
    }

    /// Wrap a record loaded from JSON or the [`Store`].
    pub fn from_record(record: ExperimentRecord) -> Self {
        Self { record }
    }

    /// The complete, serialisable experiment record.
    pub fn record(&self) -> &ExperimentRecord {
        &self.record
    }

    pub fn into_record(self) -> ExperimentRecord {
        self.record
    }

    /// Short model name, for example "LASSO".
    pub fn model_name(&self) -> &'static str {
        Model::name(&self.record.config.model)
    }

    /// Evaluation on the held-out test patients.
    pub fn test(&self) -> &Evaluation {
        &self.record.test_evaluation
    }

    /// Evaluation on the training patients (optimistic by construction).
    pub fn train(&self) -> &Evaluation {
        &self.record.train_evaluation
    }

    /// Test AUROC (c-statistic).
    pub fn auroc(&self) -> Option<f64> {
        self.test().auroc
    }

    /// 95% confidence interval of the test AUROC (Hanley–McNeil).
    pub fn auroc_ci(&self) -> Option<(f64, f64)> {
        self.test().auroc_ci
    }

    pub fn brier(&self) -> f64 {
        self.test().brier
    }

    /// Calibration slope on the test set (ideal 1; below 1 suggests overfitting).
    pub fn calibration_slope(&self) -> Option<f64> {
        self.test().calibration_slope
    }

    /// Mean cross-validated AUROC on the training patients, if CV was enabled.
    pub fn cv_auroc(&self) -> Option<f64> {
        self.record
            .cross_validation
            .as_ref()
            .and_then(|c| c.mean_auroc)
    }

    /// The `n` most important features by permutation importance on the test set.
    pub fn top_features(&self, n: usize) -> &[FeatureImportance] {
        &self.record.importance[..n.min(self.record.importance.len())]
    }

    /// The penalty search, when the study tuned it by cross-validation.
    pub fn tuning(&self) -> Option<&rustclinica_engine::cv::Tuning> {
        self.record.tuning.as_ref()
    }

    /// The fairness screen, if subgroups were configured.
    pub fn fairness(&self) -> Option<&FairnessReport> {
        self.record.fairness.as_ref()
    }

    /// Subgroup gaps flagged for review, with their column.
    pub fn flagged_gaps(&self) -> Vec<(&str, &Gap)> {
        self.fairness()
            .map(|f| {
                f.analyses
                    .iter()
                    .flat_map(|a| {
                        a.gaps
                            .iter()
                            .filter(|g| g.flagged)
                            .map(move |g| (a.column.as_str(), g))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The GlassBox execution record, one entry per pipeline step.
    pub fn steps(&self) -> &[StepRecord] {
        &self.record.trace.steps
    }

    /// Every warning raised by any step.
    pub fn warnings(&self) -> Vec<String> {
        self.steps()
            .iter()
            .flat_map(|s| s.warnings.iter().map(move |w| format!("{}: {w}", s.title)))
            .collect()
    }

    pub fn experiment_id(&self) -> &str {
        &self.record.experiment_id
    }

    pub fn results_sha256(&self) -> &str {
        &self.record.results_sha256
    }

    /// Sign this experiment with an Ed25519 key, as a detached signature
    /// (the record itself is unchanged). `signed_at` is an RFC 3339 time.
    /// Keep the secret key out of source code: load it from a file named by
    /// `RUSTCLINICA_SIGNING_KEY_FILE`, for example.
    pub fn sign(
        &self,
        key: &rustclinica_engine::RecordSigner,
        signer: &str,
        signed_at: &str,
    ) -> Result<rustclinica_engine::RecordSignature, rustclinica_engine::signing::SigningError>
    {
        key.sign(&self.record, signer, signed_at)
    }

    /// Check a signature against this experiment. `trusted_keys` are public
    /// keys or key ids obtained through a separate channel; leave it empty to
    /// check the signature without deciding trust.
    pub fn verify_signature(
        &self,
        signature: &rustclinica_engine::RecordSignature,
        trusted_keys: &[String],
    ) -> rustclinica_engine::SignatureCheck {
        rustclinica_engine::verify_record(&self.record, signature, trusted_keys)
    }

    /// The record as pretty-printed JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.record).unwrap_or_default()
    }

    /// Save to an experiment store.
    pub fn save(
        &self,
        store: &Store,
        dataset_name: Option<&str>,
    ) -> rustclinica_store::Result<SaveOutcome> {
        store.save(&self.record, dataset_name)
    }

    /// A plain-text report of the main results.
    pub fn summary(&self) -> String {
        let t = self.test();
        let mut s = String::new();
        let _ = writeln!(
            s,
            "{} · experiment {}",
            self.model_name(),
            &self.experiment_id()[..12]
        );
        let _ = writeln!(
            s,
            "Test patients: {} (outcome prevalence {:.1}%)",
            t.n,
            100.0 * t.prevalence
        );
        let ci = self
            .auroc_ci()
            .map_or(String::new(), |(l, u)| format!(" (95% CI {l:.3}–{u:.3})"));
        let _ = writeln!(s, "AUROC:             {}{ci}", f3(t.auroc));
        if let Some(cv) = self.cv_auroc() {
            let _ = writeln!(s, "CV AUROC (train):  {cv:.3}");
        }
        if let Some(tn) = self.tuning() {
            let _ = writeln!(
                s,
                "Penalty ({}):     {} (chosen by {}-fold CV log loss)",
                tn.parameter, tn.selected_penalty, tn.folds
            );
        }
        let _ = writeln!(s, "Brier score:       {:.4}", t.brier);
        let _ = writeln!(s, "Calibration slope: {}", f3(t.calibration_slope));
        let _ = writeln!(
            s,
            "Sensitivity:       {} at threshold {}",
            prop(&t.sensitivity),
            t.threshold
        );
        let _ = writeln!(s, "Specificity:       {}", prop(&t.specificity));
        let top: Vec<&str> = self
            .top_features(5)
            .iter()
            .map(|f| f.feature.as_str())
            .collect();
        let _ = writeln!(s, "Top features:      {}", top.join(", "));
        for (col, g) in self.flagged_gaps() {
            let _ = writeln!(
                s,
                "Fairness flag:     {col}: {} gap {:.3} ({} vs {})",
                g.metric, g.gap, g.lowest_group, g.highest_group
            );
        }
        s
    }
}

/// Several experiments on the same data and plan, one per model.
#[derive(Debug, Clone)]
pub struct Comparison {
    experiments: Vec<Experiment>,
}

impl Comparison {
    pub(crate) fn new(experiments: Vec<Experiment>) -> Self {
        Self { experiments }
    }

    pub fn experiments(&self) -> &[Experiment] {
        &self.experiments
    }

    /// The experiment with the highest cross-validated AUROC (falls back to
    /// test AUROC when CV is off). Choose on CV, not on the test set.
    pub fn best(&self) -> Option<&Experiment> {
        self.experiments.iter().max_by(|a, b| {
            let k = |e: &Experiment| e.cv_auroc().or(e.auroc()).unwrap_or(f64::NEG_INFINITY);
            k(a).total_cmp(&k(b))
        })
    }

    /// A plain-text table, one row per model.
    pub fn table(&self) -> String {
        let mut s = format!(
            "{:<18} {:>9} {:>9} {:>17} {:>8} {:>7}\n",
            "Model", "CV AUROC", "AUROC", "95% CI", "Brier", "Slope"
        );
        for e in &self.experiments {
            let ci = e
                .auroc_ci()
                .map_or("–".into(), |(l, u)| format!("{l:.3}–{u:.3}"));
            let _ = writeln!(
                s,
                "{:<18} {:>9} {:>9} {:>17} {:>8.4} {:>7}",
                e.model_name(),
                f3(e.cv_auroc()),
                f3(e.auroc()),
                ci,
                e.brier(),
                f3(e.calibration_slope())
            );
        }
        s
    }
}
