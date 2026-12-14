//! Leakage-safe landmark datasets and linear mixed models from a study of repeated
//! observations.

use crate::Study;
use rustclinica_core::Result;
use rustclinica_engine::landmark::{
    build_landmarks_source, landmark_report_markdown, suggest_landmark_source, LandmarkReport,
};
use rustclinica_engine::mixed::{
    analyze_mixed_source, mixed_report_markdown, suggest_mixed_source, MixedReport,
};
use rustclinica_longitudinal::landmark::{
    render_audit, render_landmarks, LandmarkSummary, LeakageAudit, SplitSummary,
};
use rustclinica_longitudinal::LandmarkSpec;
use rustclinica_stats::mixed::{
    render_mixed, FixedEffect, GroupEffect, MixedResult, MixedSpec, VarianceComponent,
};
use rustclinica_stats::table_one::TableFormat;

/// The result of [`Study::landmarks`]: one row per patient at risk at each landmark, with
/// features from what was recorded up to then and the outcome from the horizon after it.
#[derive(Debug, Clone)]
pub struct Landmarks {
    report: LandmarkReport,
    csv: String,
}

impl Landmarks {
    /// The full, reproducible report (with its GlassBox trace).
    pub fn report(&self) -> &LandmarkReport {
        &self.report
    }
    /// The design used.
    pub fn spec(&self) -> &LandmarkSpec {
        &self.report.spec
    }
    /// Patients and outcomes at each landmark.
    pub fn landmarks(&self) -> &[LandmarkSummary] {
        &self.report.result.landmarks
    }
    /// The checks that no value from after a landmark was used.
    pub fn audit(&self) -> &LeakageAudit {
        &self.report.result.audit
    }
    /// The patient-grouped train/test split.
    pub fn split(&self) -> &SplitSummary {
        &self.report.result.split
    }
    /// Rows in the dataset.
    pub fn rows(&self) -> usize {
        self.report.result.rows
    }
    /// The name of the outcome column (`event_within_24h`, say).
    pub fn outcome_column(&self) -> &str {
        &self.report.result.outcome_column
    }
    /// The feature column names.
    pub fn feature_columns(&self) -> &[String] {
        &self.report.result.feature_columns
    }
    /// The dataset as CSV.
    pub fn csv(&self) -> &str {
        &self.csv
    }
    /// A new study on the landmark dataset, ready to model: the outcome is the landmark
    /// outcome, the patient column is the group column (the split and cross-validation keep a
    /// patient's rows together), and the split column is not a feature.
    pub fn study(&self) -> Result<Study> {
        let patient = self.report.spec.patient.clone();
        Study::from_csv(&self.csv)?
            .outcome(&self.report.result.outcome_column, "1")?
            .id_columns([patient.as_str(), "split"])?
            .group_by(&patient)
    }
    /// The report as Markdown, with its provenance.
    pub fn markdown(&self) -> String {
        landmark_report_markdown(&self.report)
    }
    /// Patients and outcomes at each landmark as a publication table.
    pub fn table(&self, format: TableFormat) -> String {
        render_landmarks(&self.report.result, format)
    }
    /// The leakage audit and split as a table.
    pub fn audit_table(&self, format: TableFormat) -> String {
        render_audit(&self.report.result, format)
    }
}

/// The result of [`Study::mixed_model`]: a linear mixed model for repeated measures.
#[derive(Debug, Clone)]
pub struct MixedModel {
    report: MixedReport,
}

impl MixedModel {
    /// The full, reproducible report (with its GlassBox trace).
    pub fn report(&self) -> &MixedReport {
        &self.report
    }
    /// Everything estimated.
    pub fn result(&self) -> &MixedResult {
        &self.report.result
    }
    /// Fixed effects with standard errors, Wald tests and 95% intervals.
    pub fn fixed(&self) -> &[FixedEffect] {
        &self.report.result.fixed
    }
    /// One fixed effect by column name (the term), or by its full name for a factor level.
    pub fn coefficient(&self, name: &str) -> Option<&FixedEffect> {
        self.fixed()
            .iter()
            .find(|f| f.term == name)
            .or_else(|| self.fixed().iter().find(|f| f.name == name))
    }
    /// Variance components: the random effects and the residual.
    pub fn variance_components(&self) -> &[VarianceComponent] {
        &self.report.result.variance_components
    }
    /// The intraclass correlation (random-intercept models only).
    pub fn icc(&self) -> Option<f64> {
        self.report.result.icc
    }
    /// Each group's predicted intercept (and slope) deviation, with its conditional error.
    pub fn group_effects(&self) -> &[GroupEffect] {
        &self.report.result.groups
    }
    /// The report as Markdown, with its provenance.
    pub fn markdown(&self) -> String {
        mixed_report_markdown(&self.report)
    }
    /// The model as a publication table.
    pub fn table(&self, format: TableFormat) -> String {
        render_mixed(&self.report.result, format)
    }
}

impl Study {
    /// The landmark design found from the column names: patient, time, event indicator,
    /// time-varying predictors and baseline columns, landmarks at 24, 48 and 72 hours with a
    /// 24-hour horizon (`None` without a patient, a time and an event column).
    pub fn landmark_spec(&self) -> Result<Option<LandmarkSpec>> {
        suggest_landmark_source(self.source())
    }

    /// A leakage-safe landmark dataset with the design found by name.
    pub fn landmarks(&self) -> Result<Landmarks> {
        build_landmarks_source(self.source(), None).map(|(report, csv)| Landmarks { report, csv })
    }

    /// The same with an explicit design.
    pub fn landmarks_with(&self, spec: &LandmarkSpec) -> Result<Landmarks> {
        build_landmarks_source(self.source(), Some(spec))
            .map(|(report, csv)| Landmarks { report, csv })
    }

    /// A starting mixed model from the column names (`None` without a group and an outcome).
    pub fn mixed_spec(&self) -> Result<Option<MixedSpec>> {
        suggest_mixed_source(self.source())
    }

    /// Fit a linear mixed model for repeated measures.
    pub fn mixed_model(&self, spec: &MixedSpec) -> Result<MixedModel> {
        analyze_mixed_source(self.source(), Some(spec)).map(|report| MixedModel { report })
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;

    #[test]
    fn landmarks_feed_a_grouped_model_and_mixed_models_fit() {
        let study = Study::from_csv(&crate::inpatient_sample_dataset()).unwrap();
        let lm = study.landmarks().unwrap();
        assert!(lm.audit().passed);
        let s = lm.study().unwrap().cv_folds(0);
        assert_eq!(s.config().group_column.as_deref(), Some("patient_id"));
        assert!(!s.config().features.iter().any(|f| f == "split"));
        let e = s.run(Model::logistic()).unwrap();
        assert!(e.auroc().unwrap() > 0.7);

        let spec = MixedSpec {
            outcome: "creatinine".into(),
            fixed: vec!["hours".into(), "age".into()],
            group: "patient_id".into(),
            random_slope: None,
            method: MixedMethod::Reml,
            categorical: vec![],
            reference: Default::default(),
        };
        let m = study.mixed_model(&spec).unwrap();
        assert!(m.icc().unwrap() > 0.5);
        assert!(m.coefficient("age").unwrap().estimate > 0.0);
        assert!(m.table(TableFormat::Markdown).contains("Fixed effects"));
    }
}
