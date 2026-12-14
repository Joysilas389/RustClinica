//! Clinical imaging quality control and IBSI-inspired radiomics (ADR 0020).

use crate::Study;
use rustclinica_core::Result;
use rustclinica_engine::imaging::{
    analyze_imaging_json, imaging_report_markdown, render_features, render_qc, ImagingReport,
    ImagingResult, ImagingSpec,
};
use rustclinica_stats::table_one::TableFormat;

/// The result of clinical imaging quality control and radiomics feature extraction
/// with GlassBox provenance and direct bridging into [`Study`] for ML modelling.
#[derive(Debug, Clone)]
pub struct ImagingStudy {
    report: ImagingReport,
}

impl ImagingStudy {
    /// Analyze a JSON array of [`rustclinica_imaging::ClinicalImage`] records using
    /// the default [`ImagingSpec`].
    pub fn from_json(json: &str) -> Result<Self> {
        analyze_imaging_json(json, None).map(|report| Self { report })
    }

    /// Analyze a JSON array of [`rustclinica_imaging::ClinicalImage`] records using
    /// an explicit [`ImagingSpec`].
    pub fn from_json_with(json: &str, spec: &ImagingSpec) -> Result<Self> {
        analyze_imaging_json(json, Some(spec)).map(|report| Self { report })
    }

    /// The full, reproducible report (with its GlassBox trace and integrity hashes).
    pub fn report(&self) -> &ImagingReport {
        &self.report
    }

    /// The structured cohort QC and radiomics result.
    pub fn result(&self) -> &ImagingResult {
        &self.report.result
    }

    /// Tabular CSV of per-image QC and radiomics features ready for Data Studio / ML.
    pub fn radiomics_csv(&self) -> &str {
        &self.report.result.radiomics_csv
    }

    /// Load the extracted `radiomics_csv` directly into a tabular [`Study`] for
    /// statistical analysis or clinical prediction modelling.
    pub fn study(&self) -> Result<Study> {
        Study::from_csv(self.radiomics_csv())
    }

    /// The report as Markdown, with its provenance header, QC table, and radiomics table.
    pub fn markdown(&self) -> String {
        imaging_report_markdown(&self.report)
    }

    /// The per-image quality-control table in a publication [`TableFormat`].
    pub fn qc_table(&self, format: TableFormat) -> String {
        render_qc(&self.report.result, format)
    }

    /// The per-image radiomics feature table in a publication [`TableFormat`].
    pub fn features_table(&self, format: TableFormat) -> String {
        render_features(&self.report.result, format)
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;

    #[test]
    fn imaging_study_facade_and_study_bridge() {
        let json = crate::imaging_sample_dataset();
        let img = ImagingStudy::from_json(&json).unwrap();
        assert_eq!(img.result().n_images, 24);
        assert_eq!(img.result().n_pass, 18);
        assert!(img.qc_table(TableFormat::Markdown).contains("SNR (dB)"));
        assert!(img
            .features_table(TableFormat::Markdown)
            .contains("GLCM Contrast"));
        assert!(img.markdown().contains("# Clinical imaging report"));

        let study = img.study().unwrap();
        assert_eq!(study.dataset().n_rows(), 24);
        assert_eq!(study.dataset().n_cols(), 21);
    }
}
