//! Clinical AutoML (ADR 0019): leakage-safe multi-family model search,
//! calibration- and fairness-aware ranking, and advisory-only recommendations.

use crate::Study;
use rustclinica_core::Result;
use rustclinica_engine::automl::{
    analyze_automl_source, automl_report_markdown, render_leaderboard, suggest_automl_source,
    AutoMlReport, AutoMlResult, AutoMlSpec, CandidateResult,
};
use rustclinica_stats::table_one::TableFormat;

/// The result of [`Study::automl`] or [`Study::automl_with`]: a ranked, advisory-only
/// leaderboard of candidate clinical prediction models with GlassBox provenance.
#[derive(Debug, Clone)]
pub struct AutoMl {
    report: AutoMlReport,
}

impl AutoMl {
    /// The full, reproducible report (with its GlassBox trace and integrity hashes).
    pub fn report(&self) -> &AutoMlReport {
        &self.report
    }

    /// The AutoML specification used for the search.
    pub fn spec(&self) -> &AutoMlSpec {
        &self.report.spec
    }

    /// The structured AutoML result including warnings and governance notice.
    pub fn result(&self) -> &AutoMlResult {
        &self.report.result
    }

    /// Evaluated candidates ordered from rank 1 (best objective score) to last.
    pub fn leaderboard(&self) -> &[CandidateResult] {
        &self.report.result.leaderboard
    }

    /// The top-ranked advisory candidate (never auto-deployed).
    pub fn recommended(&self) -> &CandidateResult {
        &self.report.result.leaderboard[self.report.result.recommended_index]
    }

    /// The report as Markdown, with its provenance header and governance notice.
    pub fn markdown(&self) -> String {
        automl_report_markdown(&self.report)
    }

    /// The candidate leaderboard table in a publication format.
    pub fn leaderboard_table(&self, format: TableFormat) -> String {
        render_leaderboard(&self.report.result, format)
    }
}

impl Study {
    /// Detect a starting [`AutoMlSpec`] from the dataset columns (`None` if no binary outcome
    /// and predictor columns are found).
    pub fn automl_spec(&self) -> Result<Option<AutoMlSpec>> {
        suggest_automl_source(self.source())
    }

    /// Run Clinical AutoML using an auto-detected specification.
    pub fn automl(&self) -> Result<AutoMl> {
        analyze_automl_source(self.source(), None).map(|report| AutoMl { report })
    }

    /// Run Clinical AutoML with an explicit specification.
    pub fn automl_with(&self, spec: &AutoMlSpec) -> Result<AutoMl> {
        analyze_automl_source(self.source(), Some(spec)).map(|report| AutoMl { report })
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;

    #[test]
    fn quick_automl_facade_workflow() {
        let study = Study::from_csv(&crate::sample_dataset()).unwrap();
        let mut spec = study.automl_spec().unwrap().unwrap();
        spec.preset = SearchPreset::Quick;
        spec.cv_folds = 3;

        let res = study.automl_with(&spec).unwrap();
        assert_eq!(res.leaderboard().len(), 6);
        assert_eq!(res.recommended().rank, 1);
        assert!(res.recommended().cv_auroc > 0.7);
        assert!(res
            .result()
            .governance_notice
            .contains("Advisory ranking only"));
        assert!(res
            .leaderboard_table(TableFormat::Markdown)
            .contains("Candidate"));
        assert!(res.markdown().contains("# Clinical AutoML report"));
    }
}
