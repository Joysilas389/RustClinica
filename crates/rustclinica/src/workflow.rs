//! Visual Workflow Studio (ADR 0021): declarative clinical analysis DAGs
//! executed through the unified RustClinica engine with GlassBox provenance.

use crate::Study;
use rustclinica_core::{Error, Result};
use rustclinica_engine::workflow::{
    render_workflow_summary, run_workflow_source, workflow_report_markdown, WorkflowNodeResult,
    WorkflowReport, WorkflowResult, WorkflowSpec,
};
use rustclinica_stats::table_one::TableFormat;

/// The result of [`Study::run_workflow`]: executed per-node summaries, metrics,
/// warnings, GlassBox provenance trace, and deterministic integrity hashes.
#[derive(Debug, Clone)]
pub struct WorkflowRun {
    report: WorkflowReport,
}

impl WorkflowRun {
    /// The full, reproducible workflow report (with its GlassBox trace and hashes).
    pub fn report(&self) -> &WorkflowReport {
        &self.report
    }

    /// The workflow DAG specification that was executed.
    pub fn spec(&self) -> &WorkflowSpec {
        &self.report.spec
    }

    /// Structured workflow result including execution order, counts, and governance notice.
    pub fn result(&self) -> &WorkflowResult {
        &self.report.result
    }

    /// Per-node execution results in topological execution order.
    pub fn nodes(&self) -> &[WorkflowNodeResult] {
        &self.report.result.nodes
    }

    /// The report as Markdown, with its provenance header and governance notice.
    pub fn markdown(&self) -> String {
        workflow_report_markdown(&self.report)
    }

    /// The per-node execution summary table in a publication format.
    pub fn table(&self, format: TableFormat) -> String {
        render_workflow_summary(&self.report.result, format)
    }
}

impl Study {
    /// Construct one of the built-in Visual Workflow Studio presets (`clinical_prediction`,
    /// `governed_automl`, or `longitudinal_landmark`).
    pub fn workflow_preset(name: &str) -> Result<WorkflowSpec> {
        WorkflowSpec::preset(name).map_err(Error::Config)
    }

    /// Execute a declarative [`WorkflowSpec`] DAG on this study's dataset.
    pub fn run_workflow(&self, spec: &WorkflowSpec) -> Result<WorkflowRun> {
        run_workflow_source(self.source(), spec).map(|report| WorkflowRun { report })
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;

    #[test]
    fn workflow_facade_runs_clinical_prediction_preset() {
        let study = Study::from_csv(&crate::sample_dataset()).unwrap();
        let spec = Study::workflow_preset("clinical_prediction").unwrap();
        let run = study.run_workflow(&spec).unwrap();
        assert_eq!(run.nodes().len(), 5);
        assert!(run.markdown().contains("# Visual Workflow Studio report"));
        assert!(run.table(TableFormat::Markdown).contains("Key Metrics"));
    }
}
