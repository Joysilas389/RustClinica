//! Landmark datasets: the engine entry point.
//!
//! The analysis reads a table of repeated observations and runs
//! `rustclinica_longitudinal::build_landmarks`: one row per patient at risk at each landmark,
//! features from what was recorded up to then, the outcome from the horizon after it, a
//! leakage audit and a patient-grouped split. The report has a deterministic id (data,
//! specification and engine version) and a results hash; the dataset itself is exported as CSV.

use crate::pipeline::DataSource;
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Error, Result, ENGINE_VERSION};
use rustclinica_glassbox::Trace;
use rustclinica_longitudinal::landmark::{dataset_csv, landmark_markdown};
pub use rustclinica_longitudinal::{LandmarkResult, LandmarkSpec};
use serde::{Deserialize, Serialize};

/// Version of the landmark report format.
pub const LANDMARK_SCHEMA_VERSION: u32 = 1;

/// The complete, reproducible description of a landmark dataset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LandmarkReport {
    pub schema_version: u32,
    pub engine_version: String,
    pub report_id: String,
    pub dataset_sha256: String,
    pub spec: LandmarkSpec,
    pub result: LandmarkResult,
    /// SHA-256 of the landmark dataset as CSV.
    pub landmark_csv_sha256: String,
    pub trace: Trace,
    pub results_sha256: String,
}

/// Guess the landmark design (`None` without a patient, a time and an event column).
pub fn suggest_landmark_source(src: DataSource) -> Result<Option<LandmarkSpec>> {
    let (d, _) = src.load()?;
    Ok(LandmarkSpec::detect(&d))
}

fn spec_or_detect(
    d: &rustclinica_core::Dataset,
    spec: Option<&LandmarkSpec>,
) -> Result<LandmarkSpec> {
    match spec {
        Some(s) => Ok(s.clone()),
        None => LandmarkSpec::detect(d).ok_or_else(|| {
            Error::Config(
                "no patient, time or event column found; give them in the specification".into(),
            )
        }),
    }
}

/// Build the landmark dataset. Returns the report and the dataset as CSV. Without a
/// specification the design is detected from the column names.
pub fn build_landmarks_source(
    src: DataSource,
    spec: Option<&LandmarkSpec>,
) -> Result<(LandmarkReport, String)> {
    let dataset_sha256 = sha256_hex(src.bytes());
    let mut trace = Trace::default();
    let (d, s) = src.load()?;
    trace.push(s);
    let spec = spec_or_detect(&d, spec)?;
    let (ds, result, steps) =
        rustclinica_longitudinal::build_landmarks(&d, &spec).map_err(Error::Config)?;
    for s in steps {
        trace.push(s);
    }
    let csv = dataset_csv(&ds);
    let spec = result.spec.clone();
    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let mut r = LandmarkReport {
        schema_version: LANDMARK_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("landmark\n{dataset_sha256}\n{spec_json}\n{ENGINE_VERSION}").as_bytes(),
        ),
        dataset_sha256,
        spec,
        result,
        landmark_csv_sha256: sha256_hex(csv.as_bytes()),
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = landmark_hash(&r);
    Ok((r, csv))
}

/// Build the landmark dataset from CSV text.
pub fn build_landmarks_csv(
    csv: &str,
    spec: Option<&LandmarkSpec>,
) -> Result<(LandmarkReport, String)> {
    build_landmarks_source(DataSource::Csv(csv), spec)
}

/// Results hash of a report (timings excluded).
pub fn landmark_hash(r: &LandmarkReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// The report as Markdown with its provenance.
pub fn landmark_report_markdown(r: &LandmarkReport) -> String {
    format!(
        "# Landmark dataset\n\n- Report: `{}`\n- Dataset SHA-256: `{}`\n- Landmark dataset SHA-256: `{}`\n- Results SHA-256: `{}`\n- Engine: RustClinica {}\n\n{}",
        r.report_id,
        r.dataset_sha256,
        r.landmark_csv_sha256,
        r.results_sha256,
        r.engine_version,
        landmark_markdown(&r.result)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::generate_inpatient;

    #[test]
    fn inpatient_sample_reproduces_and_trains_by_patient() {
        let csv = generate_inpatient();
        let (a, data) = build_landmarks_csv(&csv, None).unwrap();
        let (b, data_b) = build_landmarks_csv(&csv, None).unwrap();
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(data, data_b);
        assert!(a.result.audit.passed);
        assert_eq!(a.trace.steps.len(), 4);
        assert!(landmark_report_markdown(&a).contains("Landmark dataset SHA-256"));

        // The dataset feeds the model pipeline, which keeps each patient's rows together.
        let ins = crate::inspect(&data).unwrap();
        let mut cfg = ins.suggested_config.clone();
        assert_eq!(cfg.target, "event_within_24h");
        assert_eq!(cfg.group_column.as_deref(), Some("patient_id"));
        assert!(!cfg
            .features
            .iter()
            .any(|f| f == "split" || f == "patient_id"));
        cfg.cv_folds = 3;
        let rec = crate::run_pipeline(&data, &cfg).unwrap();
        let split = rec.trace.steps.iter().find(|s| s.id == "split").unwrap();
        assert_eq!(split.artifacts["groups_in_both"], 0);
        let auc = rec.test_evaluation.auroc.unwrap();
        assert!(auc > 0.7, "{auc}");
    }
}
