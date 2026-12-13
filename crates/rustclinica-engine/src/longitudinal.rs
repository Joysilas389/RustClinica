//! Early-warning scores and vital-sign trajectories: the engine entry point.
//!
//! The analysis reads a table of repeated observations (one row per set of vital signs) and
//! runs `rustclinica_longitudinal::run_ews`. Like a statistics report, the report has a
//! deterministic id (data, specification and engine version) and a results hash.

use crate::pipeline::DataSource;
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Error, Result, ENGINE_VERSION};
use rustclinica_glassbox::Trace;
use rustclinica_longitudinal::trajectory::ews_markdown;
pub use rustclinica_longitudinal::{EwsResult, EwsSpec};
use serde::{Deserialize, Serialize};

/// Version of the early-warning report format.
pub const EWS_SCHEMA_VERSION: u32 = 1;

/// The complete, reproducible result of an early-warning analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EwsReport {
    pub schema_version: u32,
    pub engine_version: String,
    pub report_id: String,
    pub dataset_sha256: String,
    pub spec: EwsSpec,
    pub result: EwsResult,
    pub trace: Trace,
    pub results_sha256: String,
}

/// Guess the column mapping of an observation table (`None` without patient and time columns).
pub fn suggest_ews_source(src: DataSource) -> Result<Option<EwsSpec>> {
    let (d, _) = src.load()?;
    Ok(EwsSpec::detect(&d))
}

/// Run an early-warning analysis. Without a specification the columns are detected by name.
pub fn analyze_ews_source(src: DataSource, spec: Option<&EwsSpec>) -> Result<EwsReport> {
    let dataset_sha256 = sha256_hex(src.bytes());
    let mut trace = Trace::default();
    let (d, s) = src.load()?;
    trace.push(s);
    let spec = match spec {
        Some(s) => s.clone(),
        None => EwsSpec::detect(&d).ok_or_else(|| {
            Error::Config(
                "no patient and time columns found; name them in the specification".into(),
            )
        })?,
    };
    let (result, steps) = rustclinica_longitudinal::run_ews(&d, &spec).map_err(Error::Config)?;
    for s in steps {
        trace.push(s);
    }
    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let mut r = EwsReport {
        schema_version: EWS_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("ews\n{dataset_sha256}\n{spec_json}\n{ENGINE_VERSION}").as_bytes(),
        ),
        dataset_sha256,
        spec,
        result,
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = ews_hash(&r);
    Ok(r)
}

/// Run an early-warning analysis on CSV text.
pub fn analyze_ews(csv: &str, spec: Option<&EwsSpec>) -> Result<EwsReport> {
    analyze_ews_source(DataSource::Csv(csv), spec)
}

/// Results hash of a report (timings excluded).
pub fn ews_hash(r: &EwsReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// The report as Markdown with its provenance.
pub fn ews_report_markdown(r: &EwsReport) -> String {
    format!(
        "# Early-warning report\n\n- Report: `{}`\n- Dataset SHA-256: `{}`\n- Results SHA-256: `{}`\n- Engine: RustClinica {}\n\nNEWS2 and qSOFA support clinical judgement; they do not replace it.\n\n{}",
        r.report_id,
        r.dataset_sha256,
        r.results_sha256,
        r.engine_version,
        ews_markdown(&r.result)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::generate_ward;

    #[test]
    fn ward_sample_reproduces() {
        let csv = generate_ward();
        let a = analyze_ews(&csv, None).unwrap();
        let b = analyze_ews(&csv, None).unwrap();
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.spec.spo2_scale.as_deref(), Some("spo2_scale"));
        let c = &a.result.cohort;
        assert_eq!(c.patients, 40);
        assert!(c.patients_high >= 4, "{c:?}");
        assert!(c.max_risk_counts[0].1 >= 10, "{c:?}");
        assert!(
            c.audit.late > 0 && c.audit.on_time > c.audit.late,
            "{:?}",
            c.audit
        );
        let md = ews_report_markdown(&a);
        assert!(md.contains("| Patient | Observations |"));
        assert_eq!(a.trace.steps.len(), 4);
    }
}
