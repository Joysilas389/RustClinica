//! Sentinel post-deployment monitoring facade (ADR 0022): covariate shift,
//! prediction/calibration drift, and intersectional bias auditing on a frozen
//! clinical model.

use crate::Study;
use rustclinica_bias::IntersectionalAudit;
use rustclinica_core::Result;
use rustclinica_engine::sentinel::{
    analyze_sentinel_source, render_drift_table, render_intersectional_table,
    sentinel_report_markdown, FeatureDrift, SentinelReport, SentinelResult, SentinelSpec,
    SentinelStatus,
};
use rustclinica_engine::{DataSource, ExperimentRecord};
use rustclinica_stats::table_one::TableFormat;

/// The result of [`Study::sentinel`] or [`Study::sentinel_with`]: advisory
/// covariate shift, prediction/calibration drift, intersectional bias audit,
/// GlassBox provenance trace, and deterministic integrity hashes.
#[derive(Debug, Clone)]
pub struct SentinelMonitor {
    report: SentinelReport,
}

impl SentinelMonitor {
    /// The full, reproducible Sentinel monitoring report.
    pub fn report(&self) -> &SentinelReport {
        &self.report
    }

    /// Structured Sentinel monitoring result.
    pub fn result(&self) -> &SentinelResult {
        &self.report.result
    }

    /// Overall advisory Sentinel status (`stable`, `watch`, or `action_required`).
    pub fn status(&self) -> SentinelStatus {
        self.report.result.status
    }

    /// Per-feature covariate shift metrics (PSI, KS, SMD).
    pub fn drift(&self) -> &[FeatureDrift] {
        &self.report.result.feature_drift
    }

    /// Intersectional subgroup bias audit on the deployment cohort, when available.
    pub fn intersectional_bias(&self) -> Option<&IntersectionalAudit> {
        self.report.result.intersectional_bias.as_ref()
    }

    /// The full Sentinel report as Markdown, including governance notice and tables.
    pub fn markdown(&self) -> String {
        sentinel_report_markdown(&self.report)
    }

    /// The per-feature covariate shift table in a publication format.
    pub fn drift_table(&self, format: TableFormat) -> String {
        render_drift_table(&self.report.result, format)
    }

    /// The intersectional bias strata table in a publication format, when available.
    pub fn intersectional_table(&self, format: TableFormat) -> Option<String> {
        self.report
            .result
            .intersectional_bias
            .as_ref()
            .map(|a| render_intersectional_table(a, format))
    }
}

impl Study {
    /// Run advisory Sentinel post-deployment monitoring comparing `deployment_csv`
    /// against this study's reference cohort under a frozen [`ExperimentRecord`].
    pub fn sentinel(
        &self,
        record: &ExperimentRecord,
        deployment_csv: &str,
    ) -> Result<SentinelMonitor> {
        analyze_sentinel_source(record, self.source(), DataSource::Csv(deployment_csv), None)
            .map(|report| SentinelMonitor { report })
    }

    /// Run advisory Sentinel post-deployment monitoring with a custom [`SentinelSpec`].
    pub fn sentinel_with(
        &self,
        record: &ExperimentRecord,
        deployment_csv: &str,
        spec: &SentinelSpec,
    ) -> Result<SentinelMonitor> {
        analyze_sentinel_source(
            record,
            self.source(),
            DataSource::Csv(deployment_csv),
            Some(spec),
        )
        .map(|report| SentinelMonitor { report })
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;

    #[test]
    fn sentinel_facade_monitors_external_cohort() {
        let study = Study::from_csv(&crate::sample_dataset()).unwrap();
        let exp = study.run(Model::logistic()).unwrap();
        let mon = study
            .sentinel(exp.record(), &crate::external_sample_dataset())
            .unwrap();
        assert_eq!(mon.status(), SentinelStatus::ActionRequired);
        assert!(mon.intersectional_bias().is_some());
        assert!(mon.markdown().contains("# Sentinel Monitoring Report"));
        assert!(mon.drift_table(TableFormat::Markdown).contains("PSI"));
    }
}
