//! External validation of a developed model.

use crate::experiment::Experiment;
use crate::study::Study;
use rustclinica_core::Result;
use rustclinica_engine::validation::{FeatureShift, Recalibration};
use rustclinica_engine::{validate_model_source, ValidationReport};
use rustclinica_ml::Evaluation;
use std::fmt::Write;

/// A developed model tested, unchanged, on new patients.
#[derive(Debug, Clone)]
pub struct Validation {
    report: ValidationReport,
}

fn f3(x: Option<f64>) -> String {
    x.map_or("–".into(), |v| format!("{v:.3}"))
}

impl Experiment {
    /// Validate this experiment's model, unchanged, on another cohort (for example
    /// another hospital or a later period). Only the cohort's data are used: the
    /// cleaning rules, preprocessing and model all come from this experiment.
    pub fn validate(&self, cohort: &Study) -> Result<Validation> {
        validate_model_source(cohort.source(), self.record()).map(|report| Validation { report })
    }
}

impl Validation {
    /// The complete, serialisable report.
    pub fn report(&self) -> &ValidationReport {
        &self.report
    }

    /// Performance in the validation cohort.
    pub fn evaluation(&self) -> &Evaluation {
        &self.report.evaluation
    }

    pub fn auroc(&self) -> Option<f64> {
        self.report.evaluation.auroc
    }

    pub fn auroc_ci(&self) -> Option<(f64, f64)> {
        self.report.evaluation.auroc_ci
    }

    pub fn calibration_slope(&self) -> Option<f64> {
        self.report.evaluation.calibration_slope
    }

    /// Observed events / expected events (sum of predicted risks). Ideal 1.
    pub fn observed_expected(&self) -> Option<f64> {
        self.report.recalibration.observed_expected_ratio
    }

    /// The suggested logistic recalibration. It is never applied automatically.
    pub fn recalibration(&self) -> &Recalibration {
        &self.report.recalibration
    }

    /// Features whose distribution differs from development.
    pub fn shifted_features(&self) -> Vec<&FeatureShift> {
        self.report
            .case_mix
            .features
            .iter()
            .filter(|f| f.flagged)
            .collect()
    }

    pub fn warnings(&self) -> &[String] {
        &self.report.warnings
    }

    pub fn validation_id(&self) -> &str {
        &self.report.validation_id
    }

    pub fn results_sha256(&self) -> &str {
        &self.report.results_sha256
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.report).unwrap_or_default()
    }

    /// Development versus validation, metric by metric.
    pub fn table(&self) -> String {
        let mut s = format!(
            "{:<28}{:>12}{:>12}\n",
            "Metric", "Development", "Validation"
        );
        for m in &self.report.comparison {
            let _ = writeln!(
                s,
                "{:<28}{:>12}{:>12}",
                m.metric,
                f3(m.development),
                f3(m.validation)
            );
        }
        s
    }

    /// A plain-text report of the main findings.
    pub fn summary(&self) -> String {
        let r = &self.report;
        let e = &r.evaluation;
        let mut s = String::new();
        let _ = writeln!(
            s,
            "{} · validated on {} patients ({:.1}% with the outcome)",
            r.model_name,
            e.n,
            100.0 * e.prevalence
        );
        let ci = e
            .auroc_ci
            .map_or(String::new(), |(l, u)| format!(" (95% CI {l:.3}–{u:.3})"));
        let _ = writeln!(s, "AUROC:             {}{ci}", f3(e.auroc));
        let _ = writeln!(s, "Calibration slope: {}", f3(e.calibration_slope));
        let _ = writeln!(
            s,
            "Observed/expected: {}",
            f3(r.recalibration.observed_expected_ratio)
        );
        let shifted: Vec<&str> = self
            .shifted_features()
            .iter()
            .map(|f| f.feature.as_str())
            .collect();
        if !shifted.is_empty() {
            let _ = writeln!(s, "Case-mix shift:    {}", shifted.join(", "));
        }
        let _ = writeln!(
            s,
            "Recalibration:     {}",
            if r.recalibration.recommended {
                format!(
                    "suggested (intercept {}, slope {}), not applied",
                    f3(r.recalibration.intercept),
                    f3(r.recalibration.slope)
                )
            } else {
                "not needed".to_string()
            }
        );
        s
    }
}
