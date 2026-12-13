//! Signal quality and windowed waveform features: the engine entry point.
//!
//! The analysis reads one or more physiological recordings (optionally stacked with a record
//! column) and runs `rustclinica_longitudinal::run_waveform`. The report has a deterministic id
//! (data, specification and engine version) and a results hash, as every other report.

use crate::pipeline::DataSource;
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Error, Result, ENGINE_VERSION};
use rustclinica_glassbox::Trace;
use rustclinica_longitudinal::waveform::waveform_markdown;
pub use rustclinica_longitudinal::{WaveformResult, WaveformSpec};
use serde::{Deserialize, Serialize};

/// Version of the waveform report format.
pub const WAVEFORM_SCHEMA_VERSION: u32 = 1;

/// The complete, reproducible result of a signal quality and feature analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveformReport {
    pub schema_version: u32,
    pub engine_version: String,
    pub report_id: String,
    pub dataset_sha256: String,
    pub spec: WaveformSpec,
    pub result: WaveformResult,
    pub trace: Trace,
    pub results_sha256: String,
}

/// Guess the layout of a recording (`None` without a signal column or a sampling rate).
pub fn suggest_waveform_source(src: DataSource) -> Result<Option<WaveformSpec>> {
    let (d, _) = src.load()?;
    Ok(WaveformSpec::detect(&d))
}

/// Run the analysis. Without a specification the layout is detected from the column names.
pub fn analyze_waveform_source(
    src: DataSource,
    spec: Option<&WaveformSpec>,
) -> Result<WaveformReport> {
    let dataset_sha256 = sha256_hex(src.bytes());
    let mut trace = Trace::default();
    let (d, s) = src.load()?;
    trace.push(s);
    let spec = match spec {
        Some(s) => s.clone(),
        None => WaveformSpec::detect(&d).ok_or_else(|| {
            Error::Config(
                "no signal columns or sampling rate found; give them in the specification".into(),
            )
        })?,
    };
    let (result, steps) =
        rustclinica_longitudinal::run_waveform(&d, &spec).map_err(Error::Config)?;
    for s in steps {
        trace.push(s);
    }
    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let mut r = WaveformReport {
        schema_version: WAVEFORM_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("waveform\n{dataset_sha256}\n{spec_json}\n{ENGINE_VERSION}").as_bytes(),
        ),
        dataset_sha256,
        spec,
        result,
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = waveform_hash(&r);
    Ok(r)
}

/// Run the analysis on CSV text.
pub fn analyze_waveform(csv: &str, spec: Option<&WaveformSpec>) -> Result<WaveformReport> {
    analyze_waveform_source(DataSource::Csv(csv), spec)
}

/// Results hash of a report (timings excluded).
pub fn waveform_hash(r: &WaveformReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// The report as Markdown with its provenance.
pub fn waveform_report_markdown(r: &WaveformReport) -> String {
    format!(
        "# Signal quality and waveform features\n\n- Report: `{}`\n- Dataset SHA-256: `{}`\n- Results SHA-256: `{}`\n- Engine: RustClinica {}\n\n{}",
        r.report_id,
        r.dataset_sha256,
        r.results_sha256,
        r.engine_version,
        waveform_markdown(&r.result)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::generate_monitor;

    #[test]
    fn monitor_sample_reproduces() {
        let csv = generate_monitor();
        let a = analyze_waveform(&csv, None).unwrap();
        let b = analyze_waveform(&csv, None).unwrap();
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.result.records.len(), 4);
        assert_eq!(a.result.windows.len(), 24);
        assert_eq!(a.trace.steps.len(), 4);
        let md = waveform_report_markdown(&a);
        assert!(md.contains("| Signal | Kind | Windows | Acceptable |"));
    }
}
