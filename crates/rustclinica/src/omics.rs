//! Proteomics and omics analysis (ADR 0023): import, QC, normalisation, protein association
//! testing and protein risk scores.

use rustclinica_core::Result;
use rustclinica_engine::omics::{
    omics_report_markdown, omics_sample_dataset, run_omics, OmicsFormat, OmicsReport, OmicsSpec,
};
use rustclinica_omics::assoc::{AssocResult, AssocSpec, ProteinAssoc};
use rustclinica_omics::data::LinkBy;
use rustclinica_omics::normalise::NormaliseSpec;
use rustclinica_omics::qc::{QcResult, QcSpec};
use rustclinica_omics::risk::{RiskResult, RiskSpec};
use rustclinica_stats::regression::Family;

/// An omics study: an omics export and a clinical table, and the analysis to run on them.
///
/// ```no_run
/// use rustclinica::prelude::*;
///
/// let run = OmicsStudy::synthetic(600, 1500)
///     .associate("gdm", Family::Logistic, &["age", "bmi", "parity"])
///     .risk_score("gdm", &["age", "bmi", "parity"])
///     .run()?;
/// println!("{}", run.markdown());
/// # Ok::<(), rustclinica::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct OmicsStudy {
    omics_csv: String,
    clinical_csv: String,
    spec: OmicsSpec,
}

impl OmicsStudy {
    /// An Olink long export and a clinical table keyed by `sample_id` (change with the builder).
    pub fn from_csv(omics_csv: &str, clinical_csv: &str) -> Self {
        OmicsStudy {
            omics_csv: omics_csv.to_string(),
            clinical_csv: clinical_csv.to_string(),
            spec: OmicsSpec::default(),
        }
    }
    /// The bundled synthetic Olink-like pregnancy cohort (no analyses configured yet).
    pub fn synthetic(participants: usize, proteins: usize) -> Self {
        let (o, c) = omics_sample_dataset(participants, proteins, false);
        Self::from_csv(&o, &c)
    }
    /// The layout of the omics CSV.
    pub fn format(mut self, format: OmicsFormat) -> Self {
        self.spec.format = format;
        self
    }
    /// The clinical ID column and whether it holds sample or participant IDs.
    pub fn link(mut self, id_column: &str, by: LinkBy) -> Self {
        self.spec.id_column = id_column.to_string();
        self.spec.link_by = by;
        self
    }
    pub fn qc(mut self, qc: QcSpec) -> Self {
        self.spec.qc = qc;
        self
    }
    pub fn normalise(mut self, n: NormaliseSpec) -> Self {
        self.spec.normalise = n;
        self
    }
    /// Test every protein against `variable` (outcome on protein), adjusted for `covariates`
    /// and plate.
    pub fn associate(mut self, variable: &str, family: Family, covariates: &[&str]) -> Self {
        self.spec.association = Some(AssocSpec::new(variable, family, covariates));
        self
    }
    /// A full association spec (for example the reverse direction).
    pub fn association(mut self, spec: AssocSpec) -> Self {
        self.spec.association = Some(spec);
        self
    }
    /// Compare clinical, protein and combined risk models for a binary `outcome` by nested
    /// cross-validation.
    pub fn risk_score(mut self, outcome: &str, clinical: &[&str]) -> Self {
        self.spec.risk = Some(RiskSpec::new(outcome, clinical));
        self
    }
    /// A full risk-score spec.
    pub fn risk(mut self, spec: RiskSpec) -> Self {
        self.spec.risk = Some(spec);
        self
    }
    /// Replace the whole spec.
    pub fn with_spec(mut self, spec: OmicsSpec) -> Self {
        self.spec = spec;
        self
    }
    pub fn spec(&self) -> &OmicsSpec {
        &self.spec
    }
    /// Run the analysis.
    pub fn run(&self) -> Result<OmicsRun> {
        run_omics(&self.omics_csv, &self.clinical_csv, &self.spec).map(|report| OmicsRun { report })
    }
}

/// The result of an [`OmicsStudy`].
#[derive(Debug, Clone)]
pub struct OmicsRun {
    report: OmicsReport,
}

impl OmicsRun {
    /// The full, reproducible report (with its GlassBox trace and integrity hashes).
    pub fn report(&self) -> &OmicsReport {
        &self.report
    }
    pub fn qc(&self) -> &QcResult {
        &self.report.qc
    }
    pub fn association(&self) -> Option<&AssocResult> {
        self.report.association.as_ref()
    }
    pub fn risk(&self) -> Option<&RiskResult> {
        self.report.risk.as_ref()
    }
    /// Proteins significant at the chosen false discovery rate, smallest p first.
    pub fn significant_proteins(&self) -> Vec<&ProteinAssoc> {
        let mut v: Vec<&ProteinAssoc> = self
            .association()
            .map(|a| a.proteins.iter().filter(|p| p.significant).collect())
            .unwrap_or_default();
        v.sort_by(|a, b| a.p_value.total_cmp(&b.p_value));
        v
    }
    /// The report as Markdown.
    pub fn markdown(&self) -> String {
        omics_report_markdown(&self.report)
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;

    #[test]
    fn omics_study_facade() {
        let mut risk = RiskSpec::new("gdm", &["age", "bmi", "parity"]);
        risk.outer_folds = 3;
        risk.inner_folds = 3;
        risk.bootstrap = 50;
        risk.n_lambda = 8;
        let run = OmicsStudy::synthetic(120, 20)
            .associate("gdm", Family::Logistic, &["age", "bmi", "parity"])
            .risk(risk)
            .run()
            .unwrap();
        assert_eq!(run.report().samples_imported, 120);
        assert!(run.association().is_some() && run.risk().is_some());
        assert!(run.markdown().starts_with("# Omics report"));
        assert!(run.significant_proteins().iter().all(|p| p.significant));
    }
}
