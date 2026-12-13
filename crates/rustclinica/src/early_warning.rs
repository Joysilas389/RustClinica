//! Early-warning scores and vital-sign trajectories from a study of repeated observations.

use crate::Study;
use rustclinica_core::Result;
use rustclinica_engine::longitudinal::{
    analyze_ews_source, ews_report_markdown, suggest_ews_source, EwsReport,
};
use rustclinica_longitudinal::trajectory::{render_cohort, render_patients, CohortSummary};
use rustclinica_longitudinal::{EwsSpec, PatientTrajectory};
use rustclinica_stats::table_one::TableFormat;

/// The result of [`Study::early_warning`]: NEWS2 and qSOFA on every set of observations, each
/// patient's trajectory and a cohort summary with a monitoring audit.
#[derive(Debug, Clone)]
pub struct EarlyWarning {
    report: EwsReport,
}

impl EarlyWarning {
    /// The full, reproducible report (with its GlassBox trace).
    pub fn report(&self) -> &EwsReport {
        &self.report
    }
    /// The column mapping used.
    pub fn spec(&self) -> &EwsSpec {
        &self.report.spec
    }
    pub fn cohort(&self) -> &CohortSummary {
        &self.report.result.cohort
    }
    /// Every patient, in identifier order.
    pub fn patients(&self) -> &[PatientTrajectory] {
        &self.report.result.patients
    }
    /// One patient by identifier.
    pub fn patient(&self, id: &str) -> Option<&PatientTrajectory> {
        self.patients().iter().find(|p| p.patient == id)
    }
    /// The report as Markdown, with its provenance.
    pub fn markdown(&self) -> String {
        ews_report_markdown(&self.report)
    }
    /// The cohort summary as a publication table.
    pub fn cohort_table(&self, format: TableFormat) -> String {
        render_cohort(&self.report.result, format)
    }
    /// One row per patient as a publication table.
    pub fn patient_table(&self, format: TableFormat) -> String {
        render_patients(&self.report.result, format)
    }
}

impl Study {
    /// The column mapping an early-warning analysis would use, found from the column names
    /// (`None` without a patient and a time column).
    pub fn early_warning_spec(&self) -> Result<Option<EwsSpec>> {
        suggest_ews_source(self.source())
    }

    /// NEWS2, qSOFA and trajectories, with the columns found by name. Each row of the study is
    /// one set of observations of one patient at one time.
    pub fn early_warning(&self) -> Result<EarlyWarning> {
        analyze_ews_source(self.source(), None).map(|report| EarlyWarning { report })
    }

    /// The same with an explicit column mapping.
    pub fn early_warning_with(&self, spec: &EwsSpec) -> Result<EarlyWarning> {
        analyze_ews_source(self.source(), Some(spec)).map(|report| EarlyWarning { report })
    }
}
