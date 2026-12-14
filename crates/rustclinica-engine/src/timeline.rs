//! Single-patient clinical timeline: the engine entry point.
//!
//! The analysis reads a table of repeated observations and runs
//! [`rustclinica_longitudinal::build_timeline`]: vital-sign and laboratory tracks with adult
//! reference ranges and PELT change points, NEWS2/qSOFA trajectory, clinical event and
//! state-change markers, landmark risk-window context, and a cohort patient roster. The report
//! carries a deterministic id (data, specification and engine version) and a results hash.

use crate::pipeline::DataSource;
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Error, Result, ENGINE_VERSION};
use rustclinica_glassbox::Trace;
use rustclinica_longitudinal::timeline::timeline_markdown;
pub use rustclinica_longitudinal::{TimelineResult, TimelineSpec};
use serde::{Deserialize, Serialize};

/// Version of the patient timeline report format.
pub const TIMELINE_SCHEMA_VERSION: u32 = 1;

/// The complete, reproducible result of a single-patient clinical timeline analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineReport {
    /// Schema version of this report format.
    pub schema_version: u32,
    /// Version of the RustClinica engine that produced this report.
    pub engine_version: String,
    /// Deterministic SHA-256 identifier derived from dataset, specification, and engine version.
    pub report_id: String,
    /// SHA-256 digest of the raw input dataset bytes.
    pub dataset_sha256: String,
    /// Timeline specification used for the analysis.
    pub spec: TimelineSpec,
    /// Structured clinical timeline result and cohort roster.
    pub result: TimelineResult,
    /// GlassBox provenance trace of every step executed.
    pub trace: Trace,
    /// Deterministic SHA-256 digest of the report contents (excluding step timings).
    pub results_sha256: String,
}

/// Guess the timeline specification of an observation table (`None` without patient and time
/// columns).
pub fn suggest_timeline_source(src: DataSource) -> Result<Option<TimelineSpec>> {
    let (d, _) = src.load()?;
    Ok(TimelineSpec::detect(&d))
}

/// Build a single-patient clinical timeline. Without a specification the columns are detected by
/// name and the highest-acuity patient is selected deterministically.
pub fn analyze_timeline_source(
    src: DataSource,
    spec: Option<&TimelineSpec>,
) -> Result<TimelineReport> {
    let dataset_sha256 = sha256_hex(src.bytes());
    let mut trace = Trace::default();
    let (d, s) = src.load()?;
    trace.push(s);
    let spec = match spec {
        Some(s) => s.clone(),
        None => TimelineSpec::detect(&d).ok_or_else(|| {
            Error::Config(
                "no patient and time columns found; name them in the specification".into(),
            )
        })?,
    };
    let (result, steps) =
        rustclinica_longitudinal::build_timeline(&d, &spec).map_err(Error::Config)?;
    for s in steps {
        trace.push(s);
    }
    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let mut r = TimelineReport {
        schema_version: TIMELINE_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("timeline\n{dataset_sha256}\n{spec_json}\n{ENGINE_VERSION}").as_bytes(),
        ),
        dataset_sha256,
        spec,
        result,
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = timeline_hash(&r);
    Ok(r)
}

/// Build a single-patient clinical timeline from CSV text.
pub fn analyze_timeline_csv(csv: &str, spec: Option<&TimelineSpec>) -> Result<TimelineReport> {
    analyze_timeline_source(DataSource::Csv(csv), spec)
}

/// Results hash of a timeline report (timings excluded).
pub fn timeline_hash(r: &TimelineReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// The timeline report as Markdown with its provenance header.
pub fn timeline_report_markdown(r: &TimelineReport) -> String {
    format!(
        "# Patient timeline report\n\n- Report: `{}`\n- Dataset SHA-256: `{}`\n- Results SHA-256: `{}`\n- Engine: RustClinica {}\n\n{}",
        r.report_id,
        r.dataset_sha256,
        r.results_sha256,
        r.engine_version,
        timeline_markdown(&r.result)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{generate_inpatient, generate_ward};

    #[test]
    fn inpatient_sample_reproduces() {
        let csv = generate_inpatient();
        let a = analyze_timeline_csv(&csv, None).unwrap();
        let b = analyze_timeline_csv(&csv, None).unwrap();
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.result.n_patients, 300);
        assert!(!a.result.tracks.is_empty());
        assert!(!a.result.landmarks.is_empty());
        assert_eq!(a.trace.steps.len(), 4);
        let md = timeline_report_markdown(&a);
        assert!(md.contains("# Patient timeline report"));
        assert!(md.contains(&a.report_id));
    }

    #[test]
    fn ward_sample_reproduces() {
        let csv = generate_ward();
        let a = analyze_timeline_csv(&csv, None).unwrap();
        let b = analyze_timeline_csv(&csv, None).unwrap();
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.result.n_patients, 40);
        assert!(!a.result.ews.is_empty());
        assert!(a.result.peak_news2.is_some());
        assert_eq!(a.trace.steps.len(), 4);
        let md = timeline_report_markdown(&a);
        assert!(md.contains("Cohort patient roster"));
    }
}
