//! # rustclinica-wasm
//!
//! Thin WebAssembly bindings over [`rustclinica_engine`]. All computation runs in
//! the Rust engine compiled to WebAssembly inside the user's browser; data never
//! leaves the device. Every function takes and returns JSON strings so the
//! contract is the same serde schema the CLI and future REST API use.
//!
//! Errors are returned as `{"error": "..."}` rather than thrown, so the UI can
//! display engine messages verbatim.

use rustclinica_engine::{
    default_config, inspect, inspect_source, run_pipeline, run_pipeline_source, validate_model,
    validate_model_source, verify_reproduction, verify_reproduction_source, DataSource,
    ExperimentRecord, PipelineConfig,
};
use wasm_bindgen::prelude::*;

fn err(e: impl std::fmt::Display) -> String {
    serde_json::json!({ "error": e.to_string() }).to_string()
}

fn ok<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(err)
}

/// Engine version.
#[wasm_bindgen]
pub fn engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// The bundled synthetic sample dataset as CSV text.
#[wasm_bindgen]
pub fn sample_dataset() -> String {
    rustclinica_engine::sample::generate()
}

/// Profile, quality report and suggested configuration for a CSV dataset.
#[wasm_bindgen]
pub fn inspect_dataset(csv: &str) -> String {
    match inspect(csv) {
        Ok(i) => ok(&i),
        Err(e) => err(e),
    }
}

/// Suggested pipeline configuration for a CSV dataset.
#[wasm_bindgen]
pub fn suggest_config(csv: &str) -> String {
    match rustclinica_data::read_csv(csv, &Default::default()) {
        Ok((d, _)) => ok(&default_config(&d)),
        Err(e) => err(e),
    }
}

/// Run the full pipeline; returns an experiment record.
#[wasm_bindgen]
pub fn run_experiment(csv: &str, config_json: &str) -> String {
    let cfg: PipelineConfig = match serde_json::from_str(config_json) {
        Ok(c) => c,
        Err(e) => return err(format!("invalid configuration: {e}")),
    };
    match run_pipeline(csv, &cfg) {
        Ok(r) => ok(&r),
        Err(e) => err(e),
    }
}

/// Re-run a recorded experiment on the given data and compare result hashes.
#[wasm_bindgen]
pub fn reproduce_experiment(csv: &str, record_json: &str) -> String {
    let rec: ExperimentRecord = match serde_json::from_str(record_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid experiment record: {e}")),
    };
    match verify_reproduction(csv, &rec) {
        Ok(r) => ok(&r),
        Err(e) => err(e),
    }
}

/// Profile, quality report and suggested configuration for a Parquet file.
#[wasm_bindgen]
pub fn inspect_parquet(bytes: &[u8]) -> String {
    match inspect_source(DataSource::Parquet(bytes)) {
        Ok(i) => ok(&i),
        Err(e) => err(e),
    }
}

/// Run the full pipeline on a Parquet file.
#[wasm_bindgen]
pub fn run_experiment_parquet(bytes: &[u8], config_json: &str) -> String {
    let cfg: PipelineConfig = match serde_json::from_str(config_json) {
        Ok(c) => c,
        Err(e) => return err(format!("invalid configuration: {e}")),
    };
    match run_pipeline_source(DataSource::Parquet(bytes), &cfg) {
        Ok(r) => ok(&r),
        Err(e) => err(e),
    }
}

/// Re-run a recorded experiment on a Parquet file and compare result hashes.
#[wasm_bindgen]
pub fn reproduce_experiment_parquet(bytes: &[u8], record_json: &str) -> String {
    let rec: ExperimentRecord = match serde_json::from_str(record_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid experiment record: {e}")),
    };
    match verify_reproduction_source(DataSource::Parquet(bytes), &rec) {
        Ok(r) => ok(&r),
        Err(e) => err(e),
    }
}

/// The synthetic external validation cohort (a second simulated hospital) as CSV.
#[wasm_bindgen]
pub fn external_sample_dataset() -> String {
    rustclinica_engine::sample::generate_external()
}

/// The synthetic two-year follow-up cohort for survival analysis, as CSV.
#[wasm_bindgen]
pub fn survival_sample_dataset() -> String {
    rustclinica_engine::sample::generate_survival()
}

/// The synthetic diagnostic-accuracy and method-comparison study, as CSV.
#[wasm_bindgen]
pub fn diagnostic_sample_dataset() -> String {
    rustclinica_engine::sample::generate_diagnostic()
}

/// The synthetic two-minute ECG and respiration recording (250 Hz), as CSV.
#[wasm_bindgen]
pub fn signal_sample_dataset() -> String {
    rustclinica_engine::sample::generate_signal()
}

/// Externally validate a recorded model, unchanged, on new CSV data.
#[wasm_bindgen]
pub fn validate_experiment(csv: &str, record_json: &str) -> String {
    let rec: ExperimentRecord = match serde_json::from_str(record_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid experiment record: {e}")),
    };
    match validate_model(csv, &rec) {
        Ok(r) => ok(&r),
        Err(e) => err(e),
    }
}

/// Externally validate a recorded model, unchanged, on a Parquet file.
#[wasm_bindgen]
pub fn validate_experiment_parquet(bytes: &[u8], record_json: &str) -> String {
    let rec: ExperimentRecord = match serde_json::from_str(record_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid experiment record: {e}")),
    };
    match validate_model_source(DataSource::Parquet(bytes), &rec) {
        Ok(r) => ok(&r),
        Err(e) => err(e),
    }
}

/// Check a stored record's integrity: recompute its results hash in Rust.
/// Returns `{"intact": bool, "results_sha256": recorded, "recomputed": hash}`.
#[wasm_bindgen]
pub fn check_record(record_json: &str) -> String {
    let rec: ExperimentRecord = match serde_json::from_str(record_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid experiment record: {e}")),
    };
    let recomputed = rustclinica_engine::pipeline::results_hash(&rec);
    serde_json::json!({
        "intact": recomputed == rec.results_sha256,
        "results_sha256": rec.results_sha256,
        "recomputed": recomputed,
    })
    .to_string()
}

/// Check a detached record signature in the browser (verification only: the
/// web app never holds a secret key). `trusted_json` is a JSON array of public
/// keys or key ids, possibly empty. Returns a `SignatureCheck`.
#[wasm_bindgen]
pub fn verify_signature(record_json: &str, signature_json: &str, trusted_json: &str) -> String {
    let rec: ExperimentRecord = match serde_json::from_str(record_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid experiment record: {e}")),
    };
    let sig: rustclinica_engine::RecordSignature = match serde_json::from_str(signature_json) {
        Ok(s) => s,
        Err(e) => return err(format!("invalid signature: {e}")),
    };
    let trusted: Vec<String> = match serde_json::from_str(if trusted_json.trim().is_empty() {
        "[]"
    } else {
        trusted_json
    }) {
        Ok(t) => t,
        Err(e) => return err(format!("trusted keys must be a JSON array of strings: {e}")),
    };
    ok(&rustclinica_engine::verify_record(&rec, &sig, &trusted))
}

/// Suggested Statistical Studio plan for a CSV dataset (Table 1 by the likely outcome).
#[wasm_bindgen]
pub fn suggest_statistics(csv: &str) -> String {
    match DataSource::Csv(csv).load() {
        Ok((d, _)) => ok(&rustclinica_engine::default_statistics_config(&d)),
        Err(e) => err(e),
    }
}

/// Suggested Statistical Studio plan for a Parquet dataset.
#[wasm_bindgen]
pub fn suggest_statistics_parquet(bytes: &[u8]) -> String {
    match DataSource::Parquet(bytes).load() {
        Ok((d, _)) => ok(&rustclinica_engine::default_statistics_config(&d)),
        Err(e) => err(e),
    }
}

fn run_statistics(src: DataSource, config_json: &str) -> String {
    let cfg: rustclinica_engine::StatisticsConfig = match serde_json::from_str(config_json) {
        Ok(c) => c,
        Err(e) => return err(format!("invalid statistics plan: {e}")),
    };
    match rustclinica_engine::analyze_source(src, &cfg) {
        Ok(r) => ok(&r),
        Err(e) => err(e),
    }
}

/// Run a Statistical Studio plan on CSV text. Returns a `StatisticsReport`.
#[wasm_bindgen]
pub fn analyze_statistics(csv: &str, config_json: &str) -> String {
    run_statistics(DataSource::Csv(csv), config_json)
}

/// Run a Statistical Studio plan on Parquet bytes.
#[wasm_bindgen]
pub fn analyze_statistics_parquet(bytes: &[u8], config_json: &str) -> String {
    run_statistics(DataSource::Parquet(bytes), config_json)
}

/// A Statistical Studio report as Markdown (provenance header, Table 1, every test).
#[wasm_bindgen]
pub fn statistics_markdown(report_json: &str) -> String {
    match serde_json::from_str::<rustclinica_engine::StatisticsReport>(report_json) {
        Ok(r) => rustclinica_engine::statistics_markdown(&r),
        Err(e) => err(format!("invalid statistics report: {e}")),
    }
}

/// A table from a Statistical Studio report in a publication format (`markdown`, `html`,
/// `latex` or `csv`): Table 1, regression coefficients, a Kaplan–Meier summary, Cox hazard
/// ratios, diagnostic accuracy, AUCs, kappa, Bland–Altman, ICC, filter coefficients, band
/// powers, heart rate variability, autocorrelation or change points. `index` is the result's
/// position in the report.
#[wasm_bindgen]
pub fn table_export(report_json: &str, index: usize, format: &str) -> String {
    use rustclinica_stats::analysis::AnalysisOutput;
    use rustclinica_stats::table_one::{render, TableFormat};
    let r: rustclinica_engine::StatisticsReport = match serde_json::from_str(report_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid statistics report: {e}")),
    };
    let f: TableFormat = match serde_json::from_value(serde_json::Value::String(format.into())) {
        Ok(f) => f,
        Err(_) => return err(format!("unknown table format '{format}'")),
    };
    match r.results.get(index).map(|x| &x.output) {
        Some(AnalysisOutput::TableOne(t)) => render(t, f),
        Some(AnalysisOutput::Regression(m)) => rustclinica_stats::regression::render(m, f),
        Some(AnalysisOutput::Survival(m)) => rustclinica_stats::survival::render_km(m, f),
        Some(AnalysisOutput::Cox(m)) => rustclinica_stats::survival::render_cox(m, f),
        Some(AnalysisOutput::Diagnostic(m)) => {
            rustclinica_stats::diagnostic::render_diagnostic(m, f)
        }
        Some(AnalysisOutput::Roc(m)) => rustclinica_stats::diagnostic::render_roc(m, f),
        Some(AnalysisOutput::Kappa(m)) => rustclinica_stats::diagnostic::render_kappa(m, f),
        Some(AnalysisOutput::BlandAltman(m)) => {
            rustclinica_stats::diagnostic::render_bland_altman(m, f)
        }
        Some(AnalysisOutput::Icc(m)) => rustclinica_stats::diagnostic::render_icc(m, f),
        Some(AnalysisOutput::Filter(m)) => rustclinica_stats::signal_analysis::render_filter(m, f),
        Some(AnalysisOutput::Spectrum(m)) => {
            rustclinica_stats::signal_analysis::render_spectrum(m, f)
        }
        Some(AnalysisOutput::Ecg(m)) => {
            rustclinica_stats::signal_analysis::render_hrv(&m.hrv, "Heart rate variability", f)
        }
        Some(AnalysisOutput::Hrv(m)) => {
            rustclinica_stats::signal_analysis::render_hrv(m, "Heart rate variability", f)
        }
        Some(AnalysisOutput::Autocorrelation(m)) => {
            rustclinica_stats::signal_analysis::render_autocorrelation(m, f)
        }
        Some(AnalysisOutput::ChangePoints(m)) => {
            rustclinica_stats::signal_analysis::render_change_points(m, f)
        }
        _ => err(format!("result {index} has no table to export")),
    }
}

/// The synthetic ward observation chart (CSV): repeated vital signs for 40 inpatients.
#[wasm_bindgen]
pub fn ward_sample_dataset() -> String {
    rustclinica_engine::sample::generate_ward()
}

/// The detected column mapping (`EwsSpec`) of an observation table, or `{"error"}`.
#[wasm_bindgen]
pub fn suggest_ews(csv: &str) -> String {
    match rustclinica_engine::suggest_ews_source(DataSource::Csv(csv)) {
        Ok(Some(s)) => ok(&s),
        Ok(None) => err("no patient and time columns found"),
        Err(e) => err(e.to_string()),
    }
}

fn run_ews(src: DataSource, spec_json: &str) -> String {
    let spec: Option<rustclinica_engine::longitudinal::EwsSpec> = if spec_json.trim().is_empty() {
        None
    } else {
        match serde_json::from_str(spec_json) {
            Ok(s) => Some(s),
            Err(e) => return err(format!("invalid specification: {e}")),
        }
    };
    match rustclinica_engine::analyze_ews_source(src, spec.as_ref()) {
        Ok(r) => ok(&r),
        Err(e) => err(e.to_string()),
    }
}

/// NEWS2, qSOFA and trajectories from CSV; an empty `spec_json` detects the columns.
#[wasm_bindgen]
pub fn analyze_ews(csv: &str, spec_json: &str) -> String {
    run_ews(DataSource::Csv(csv), spec_json)
}

/// The same from Parquet bytes.
#[wasm_bindgen]
pub fn analyze_ews_parquet(bytes: &[u8], spec_json: &str) -> String {
    run_ews(DataSource::Parquet(bytes), spec_json)
}

/// An early-warning report as Markdown.
#[wasm_bindgen]
pub fn ews_markdown(report_json: &str) -> String {
    match serde_json::from_str::<rustclinica_engine::EwsReport>(report_json) {
        Ok(r) => rustclinica_engine::ews_report_markdown(&r),
        Err(e) => err(format!("invalid early-warning report: {e}")),
    }
}

/// The cohort (`table` = "cohort") or patient (`table` = "patients") table of an
/// early-warning report as `markdown`, `html`, `latex` or `csv`.
#[wasm_bindgen]
pub fn ews_table_export(report_json: &str, table: &str, format: &str) -> String {
    use rustclinica_longitudinal::trajectory::{render_cohort, render_patients};
    use rustclinica_stats::table_one::TableFormat;
    let r: rustclinica_engine::EwsReport = match serde_json::from_str(report_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid early-warning report: {e}")),
    };
    let f: TableFormat = match serde_json::from_value(serde_json::Value::String(format.into())) {
        Ok(f) => f,
        Err(_) => return err(format!("unknown table format '{format}'")),
    };
    match table {
        "cohort" => render_cohort(&r.result, f),
        "patients" => render_patients(&r.result, f),
        _ => err(format!("unknown table '{table}': use cohort or patients")),
    }
}

/// Synthetic bedside-monitor recordings (CSV): four one-minute recordings with ECG, PPG and
/// respiration at 125 Hz, three with artefacts.
#[wasm_bindgen]
pub fn monitor_sample_dataset() -> String {
    rustclinica_engine::sample::generate_monitor()
}

/// The detected layout (`WaveformSpec`) of a recording, or `{"error"}`.
#[wasm_bindgen]
pub fn suggest_waveform(csv: &str) -> String {
    match rustclinica_engine::suggest_waveform_source(DataSource::Csv(csv)) {
        Ok(Some(s)) => ok(&s),
        Ok(None) => err("no signal columns or sampling rate found"),
        Err(e) => err(e.to_string()),
    }
}

fn run_waveform(src: DataSource, spec_json: &str) -> String {
    let spec: Option<rustclinica_engine::waveform::WaveformSpec> = if spec_json.trim().is_empty() {
        None
    } else {
        match serde_json::from_str(spec_json) {
            Ok(s) => Some(s),
            Err(e) => return err(format!("invalid specification: {e}")),
        }
    };
    match rustclinica_engine::analyze_waveform_source(src, spec.as_ref()) {
        Ok(r) => ok(&r),
        Err(e) => err(e.to_string()),
    }
}

/// Signal quality and window features from CSV; an empty `spec_json` detects the layout.
#[wasm_bindgen]
pub fn analyze_waveform(csv: &str, spec_json: &str) -> String {
    run_waveform(DataSource::Csv(csv), spec_json)
}

/// The same from Parquet bytes.
#[wasm_bindgen]
pub fn analyze_waveform_parquet(bytes: &[u8], spec_json: &str) -> String {
    run_waveform(DataSource::Parquet(bytes), spec_json)
}

fn waveform_report(report_json: &str) -> Result<rustclinica_engine::WaveformReport, String> {
    serde_json::from_str(report_json).map_err(|e| err(format!("invalid waveform report: {e}")))
}

/// A waveform report as Markdown.
#[wasm_bindgen]
pub fn waveform_markdown(report_json: &str) -> String {
    match waveform_report(report_json) {
        Ok(r) => rustclinica_engine::waveform_report_markdown(&r),
        Err(e) => e,
    }
}

/// The window feature table (CSV) of a waveform report, one row per window.
#[wasm_bindgen]
pub fn waveform_features_csv(report_json: &str) -> String {
    match waveform_report(report_json) {
        Ok(r) => rustclinica_longitudinal::waveform::feature_table_csv(&r.result),
        Err(e) => e,
    }
}

/// The recordings (`table` = "records"), quality (`"quality"`) or feature summary
/// (`"features"`) table of a waveform report as `markdown`, `html`, `latex` or `csv`.
#[wasm_bindgen]
pub fn waveform_table_export(report_json: &str, table: &str, format: &str) -> String {
    use rustclinica_longitudinal::waveform::{render_features, render_quality, render_records};
    use rustclinica_stats::table_one::TableFormat;
    let r = match waveform_report(report_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let f: TableFormat = match serde_json::from_value(serde_json::Value::String(format.into())) {
        Ok(f) => f,
        Err(_) => return err(format!("unknown table format '{format}'")),
    };
    match table {
        "records" => render_records(&r.result, f),
        "quality" => render_quality(&r.result, f),
        "features" => render_features(&r.result, f),
        _ => err(format!(
            "unknown table '{table}': use records, quality or features"
        )),
    }
}

/// A starting sample size and power plan (`PowerPlan`) to edit.
#[wasm_bindgen]
pub fn default_power_plan() -> String {
    ok(&rustclinica_engine::default_power_plan())
}

/// Run a sample size and power plan (`PowerPlan` JSON). Returns a `PowerReport`.
#[wasm_bindgen]
pub fn plan_power(plan_json: &str) -> String {
    match serde_json::from_str::<rustclinica_engine::power::PowerPlan>(plan_json) {
        Ok(p) => ok(&rustclinica_engine::plan_power(&p)),
        Err(e) => err(format!("invalid power plan: {e}")),
    }
}

/// A power report as Markdown.
#[wasm_bindgen]
pub fn power_markdown(report_json: &str) -> String {
    match serde_json::from_str::<rustclinica_engine::PowerReport>(report_json) {
        Ok(r) => rustclinica_engine::power_report_markdown(&r),
        Err(e) => err(format!("invalid power report: {e}")),
    }
}

/// One calculation of a power report as a publication table (`markdown`, `html`, `latex`
/// or `csv`). `index` is the result's position in the report.
#[wasm_bindgen]
pub fn power_table_export(report_json: &str, index: usize, format: &str) -> String {
    use rustclinica_stats::table_one::TableFormat;
    let r: rustclinica_engine::PowerReport = match serde_json::from_str(report_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid power report: {e}")),
    };
    let f: TableFormat = match serde_json::from_value(serde_json::Value::String(format.into())) {
        Ok(f) => f,
        Err(_) => return err(format!("unknown table format '{format}'")),
    };
    match r.results.get(index) {
        Some(a) => rustclinica_stats::power::render_power(&a.result, f),
        None => err(format!("no calculation {index}")),
    }
}

/// Synthetic inpatient courses (CSV): 300 adults observed for up to five days, about a fifth
/// of whom deteriorate.
#[wasm_bindgen]
pub fn inpatient_sample_dataset() -> String {
    rustclinica_engine::sample::generate_inpatient()
}

fn spec_from<T: serde::de::DeserializeOwned>(spec_json: &str) -> Result<Option<T>, String> {
    if spec_json.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str(spec_json)
        .map(Some)
        .map_err(|e| err(format!("invalid specification: {e}")))
}

fn table_format(format: &str) -> Result<rustclinica_stats::table_one::TableFormat, String> {
    serde_json::from_value(serde_json::Value::String(format.into()))
        .map_err(|_| err(format!("unknown table format '{format}'")))
}

/// The detected landmark design (`LandmarkSpec`) of a table of repeated observations, or
/// `{"error"}`.
#[wasm_bindgen]
pub fn suggest_landmark(csv: &str) -> String {
    match rustclinica_engine::suggest_landmark_source(DataSource::Csv(csv)) {
        Ok(Some(s)) => ok(&s),
        Ok(None) => err("no patient, time or event column found"),
        Err(e) => err(e.to_string()),
    }
}

fn run_landmark(src: DataSource, spec_json: &str) -> String {
    let spec = match spec_from::<rustclinica_engine::landmark::LandmarkSpec>(spec_json) {
        Ok(s) => s,
        Err(e) => return e,
    };
    match rustclinica_engine::build_landmarks_source(src, spec.as_ref()) {
        Ok((report, csv)) => {
            serde_json::json!({ "report": report, "dataset_csv": csv }).to_string()
        }
        Err(e) => err(e.to_string()),
    }
}

/// A landmark dataset from CSV: `{"report": LandmarkReport, "dataset_csv": "..."}`. An empty
/// `spec_json` detects the design.
#[wasm_bindgen]
pub fn build_landmarks(csv: &str, spec_json: &str) -> String {
    run_landmark(DataSource::Csv(csv), spec_json)
}

/// The same from Parquet bytes.
#[wasm_bindgen]
pub fn build_landmarks_parquet(bytes: &[u8], spec_json: &str) -> String {
    run_landmark(DataSource::Parquet(bytes), spec_json)
}

fn landmark_report(report_json: &str) -> Result<rustclinica_engine::LandmarkReport, String> {
    serde_json::from_str(report_json).map_err(|e| err(format!("invalid landmark report: {e}")))
}

/// A landmark report as Markdown.
#[wasm_bindgen]
pub fn landmark_markdown(report_json: &str) -> String {
    match landmark_report(report_json) {
        Ok(r) => rustclinica_engine::landmark_report_markdown(&r),
        Err(e) => e,
    }
}

/// The landmark (`table` = "landmarks") or audit (`"audit"`) table as `markdown`, `html`,
/// `latex` or `csv`.
#[wasm_bindgen]
pub fn landmark_table_export(report_json: &str, table: &str, format: &str) -> String {
    use rustclinica_longitudinal::landmark::{render_audit, render_landmarks};
    let (r, f) = match (landmark_report(report_json), table_format(format)) {
        (Ok(r), Ok(f)) => (r, f),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    match table {
        "landmarks" => render_landmarks(&r.result, f),
        "audit" => render_audit(&r.result, f),
        _ => err(format!("unknown table '{table}': use landmarks or audit")),
    }
}

/// A suggested mixed model (`MixedSpec`) for a long table, or `{"error"}`.
#[wasm_bindgen]
pub fn suggest_mixed(csv: &str) -> String {
    match rustclinica_engine::suggest_mixed_source(DataSource::Csv(csv)) {
        Ok(Some(s)) => ok(&s),
        Ok(None) => err("no group and outcome columns found"),
        Err(e) => err(e.to_string()),
    }
}

fn run_mixed(src: DataSource, spec_json: &str) -> String {
    let spec = match spec_from::<rustclinica_engine::mixed::MixedSpec>(spec_json) {
        Ok(s) => s,
        Err(e) => return e,
    };
    match rustclinica_engine::analyze_mixed_source(src, spec.as_ref()) {
        Ok(r) => ok(&r),
        Err(e) => err(e.to_string()),
    }
}

/// A linear mixed model from CSV; an empty `spec_json` suggests one from the columns.
#[wasm_bindgen]
pub fn analyze_mixed(csv: &str, spec_json: &str) -> String {
    run_mixed(DataSource::Csv(csv), spec_json)
}

/// The same from Parquet bytes.
#[wasm_bindgen]
pub fn analyze_mixed_parquet(bytes: &[u8], spec_json: &str) -> String {
    run_mixed(DataSource::Parquet(bytes), spec_json)
}

fn mixed_report(report_json: &str) -> Result<rustclinica_engine::MixedReport, String> {
    serde_json::from_str(report_json).map_err(|e| err(format!("invalid mixed model report: {e}")))
}

/// A mixed model report as Markdown.
#[wasm_bindgen]
pub fn mixed_markdown(report_json: &str) -> String {
    match mixed_report(report_json) {
        Ok(r) => rustclinica_engine::mixed_report_markdown(&r),
        Err(e) => e,
    }
}

/// The model table of a mixed model report as `markdown`, `html`, `latex` or `csv`.
#[wasm_bindgen]
pub fn mixed_table_export(report_json: &str, format: &str) -> String {
    match (mixed_report(report_json), table_format(format)) {
        (Ok(r), Ok(f)) => rustclinica_stats::mixed::render_mixed(&r.result, f),
        (Err(e), _) | (_, Err(e)) => e,
    }
}

/// The detected patient timeline specification (`TimelineSpec`) of a longitudinal table, or
/// `{"error"}`.
#[wasm_bindgen]
pub fn suggest_timeline(csv: &str) -> String {
    match rustclinica_engine::suggest_timeline_source(DataSource::Csv(csv)) {
        Ok(Some(s)) => ok(&s),
        Ok(None) => err("no patient and time columns found"),
        Err(e) => err(e.to_string()),
    }
}

fn run_timeline(src: DataSource, spec_json: &str) -> String {
    let spec = match spec_from::<rustclinica_engine::timeline::TimelineSpec>(spec_json) {
        Ok(s) => s,
        Err(e) => return e,
    };
    match rustclinica_engine::analyze_timeline_source(src, spec.as_ref()) {
        Ok(r) => ok(&r),
        Err(e) => err(e.to_string()),
    }
}

/// Single-patient clinical timeline from CSV; an empty `spec_json` detects the columns and
/// selects the highest-acuity patient.
#[wasm_bindgen]
pub fn analyze_timeline(csv: &str, spec_json: &str) -> String {
    run_timeline(DataSource::Csv(csv), spec_json)
}

/// The same from Parquet bytes.
#[wasm_bindgen]
pub fn analyze_timeline_parquet(bytes: &[u8], spec_json: &str) -> String {
    run_timeline(DataSource::Parquet(bytes), spec_json)
}

fn timeline_report(report_json: &str) -> Result<rustclinica_engine::TimelineReport, String> {
    serde_json::from_str(report_json).map_err(|e| err(format!("invalid timeline report: {e}")))
}

/// A patient timeline report as Markdown.
#[wasm_bindgen]
pub fn timeline_markdown(report_json: &str) -> String {
    match timeline_report(report_json) {
        Ok(r) => rustclinica_engine::timeline_report_markdown(&r),
        Err(e) => e,
    }
}

/// The tracks (`table` = "tracks"), events (`"events"`) or cohort roster (`"patients"`) table
/// of a timeline report as `markdown`, `html`, `latex` or `csv`.
#[wasm_bindgen]
pub fn timeline_table_export(report_json: &str, table: &str, format: &str) -> String {
    use rustclinica_longitudinal::timeline::{render_events, render_patients, render_tracks};
    let (r, f) = match (timeline_report(report_json), table_format(format)) {
        (Ok(r), Ok(f)) => (r, f),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    match table {
        "tracks" => render_tracks(&r.result, f),
        "events" => render_events(&r.result, f),
        "patients" => render_patients(&r.result, f),
        _ => err(format!(
            "unknown table '{table}': use tracks, events or patients"
        )),
    }
}

/// The detected Clinical AutoML specification (`AutoMlSpec`) of a tabular dataset, or `{"error"}`.
#[wasm_bindgen]
pub fn suggest_automl(csv: &str) -> String {
    match rustclinica_engine::suggest_automl_source(DataSource::Csv(csv)) {
        Ok(Some(s)) => ok(&s),
        Ok(None) => err("no binary outcome and predictor columns found"),
        Err(e) => err(e.to_string()),
    }
}

fn run_automl(src: DataSource, spec_json: &str) -> String {
    let spec = match spec_from::<rustclinica_engine::AutoMlSpec>(spec_json) {
        Ok(s) => s,
        Err(e) => return e,
    };
    match rustclinica_engine::analyze_automl_source(src, spec.as_ref()) {
        Ok(r) => ok(&r),
        Err(e) => err(e.to_string()),
    }
}

/// Run Clinical AutoML on CSV text; an empty `spec_json` auto-detects the specification.
#[wasm_bindgen]
pub fn analyze_automl(csv: &str, spec_json: &str) -> String {
    run_automl(DataSource::Csv(csv), spec_json)
}

/// Run Clinical AutoML on Parquet bytes; an empty `spec_json` auto-detects the specification.
#[wasm_bindgen]
pub fn analyze_automl_parquet(bytes: &[u8], spec_json: &str) -> String {
    run_automl(DataSource::Parquet(bytes), spec_json)
}

fn automl_report(report_json: &str) -> Result<rustclinica_engine::AutoMlReport, String> {
    serde_json::from_str(report_json).map_err(|e| err(format!("invalid AutoML report: {e}")))
}

/// A Clinical AutoML report as Markdown.
#[wasm_bindgen]
pub fn automl_markdown(report_json: &str) -> String {
    match automl_report(report_json) {
        Ok(r) => rustclinica_engine::automl_report_markdown(&r),
        Err(e) => e,
    }
}

/// The candidate leaderboard table of a Clinical AutoML report as `markdown`, `html`, `latex` or `csv`.
#[wasm_bindgen]
pub fn automl_table_export(report_json: &str, format: &str) -> String {
    match (automl_report(report_json), table_format(format)) {
        (Ok(r), Ok(f)) => rustclinica_engine::render_leaderboard(&r.result, f),
        (Err(e), _) | (_, Err(e)) => e,
    }
}

/// The bundled synthetic clinical imaging cohort (24 32×32 chest-radiograph-like phantoms) as JSON.
#[wasm_bindgen]
pub fn imaging_sample_dataset() -> String {
    rustclinica_engine::imaging_sample_dataset()
}

/// Run clinical imaging QC and radiomics extraction on a JSON array of `ClinicalImage`s;
/// an empty `spec_json` uses the default `ImagingSpec`.
#[wasm_bindgen]
pub fn analyze_imaging(images_json: &str, spec_json: &str) -> String {
    let spec = match spec_from::<rustclinica_imaging::ImagingSpec>(spec_json) {
        Ok(s) => s,
        Err(e) => return e,
    };
    match rustclinica_engine::analyze_imaging_json(images_json, spec.as_ref()) {
        Ok(r) => ok(&r),
        Err(e) => err(e.to_string()),
    }
}

fn imaging_report(report_json: &str) -> Result<rustclinica_engine::ImagingReport, String> {
    serde_json::from_str(report_json).map_err(|e| err(format!("invalid imaging report: {e}")))
}

/// A clinical imaging report as Markdown.
#[wasm_bindgen]
pub fn imaging_markdown(report_json: &str) -> String {
    match imaging_report(report_json) {
        Ok(r) => rustclinica_engine::imaging_report_markdown(&r),
        Err(e) => e,
    }
}

/// Export the QC (`"qc"`) or radiomics features (`"features"`) table of an imaging report as
/// `markdown`, `html`, `latex` or `csv`.
#[wasm_bindgen]
pub fn imaging_table_export(report_json: &str, table: &str, format: &str) -> String {
    let (r, f) = match (imaging_report(report_json), table_format(format)) {
        (Ok(r), Ok(f)) => (r, f),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    match table {
        "qc" => rustclinica_imaging::render_qc(&r.result, f),
        "features" => rustclinica_imaging::render_features(&r.result, f),
        _ => err(format!("unknown table '{table}': use qc or features")),
    }
}

/// The synthetic Olink-like pregnancy cohort as `{omics_csv, clinical_csv}` JSON
/// (`participants` × `proteins`, 3 plates; `null` plants no protein signal).
#[wasm_bindgen]
pub fn omics_sample_dataset(participants: u32, proteins: u32, null: bool) -> String {
    let (omics_csv, clinical_csv) = rustclinica_engine::omics_sample_dataset(
        participants.clamp(40, 2000) as usize,
        proteins.clamp(5, 3000) as usize,
        null,
    );
    serde_json::json!({ "omics_csv": omics_csv, "clinical_csv": clinical_csv }).to_string()
}

/// The default omics analysis of the synthetic cohort (`OmicsSpec`) as JSON.
#[wasm_bindgen]
pub fn omics_default_spec() -> String {
    ok(&rustclinica_engine::OmicsSpec::sample())
}

/// Run the omics analysis; an empty `spec_json` uses the synthetic-cohort analysis.
/// Returns an `OmicsReport` or `{"error"}`.
#[wasm_bindgen]
pub fn run_omics(omics_csv: &str, clinical_csv: &str, spec_json: &str) -> String {
    let spec = match spec_from::<rustclinica_engine::OmicsSpec>(spec_json) {
        Ok(s) => s.unwrap_or_else(rustclinica_engine::OmicsSpec::sample),
        Err(e) => return e,
    };
    match rustclinica_engine::run_omics(omics_csv, clinical_csv, &spec) {
        Ok(r) => ok(&r),
        Err(e) => err(e.to_string()),
    }
}

/// An omics report as Markdown.
#[wasm_bindgen]
pub fn omics_markdown(report_json: &str) -> String {
    match serde_json::from_str::<rustclinica_engine::OmicsReport>(report_json) {
        Ok(r) => rustclinica_engine::omics_report_markdown(&r),
        Err(e) => err(format!("invalid omics report: {e}")),
    }
}

/// Recompute the results hash of an omics report: `{intact, results_sha256, recomputed}`.
#[wasm_bindgen]
pub fn omics_check(report_json: &str) -> String {
    match serde_json::from_str::<rustclinica_engine::OmicsReport>(report_json) {
        Ok(r) => {
            let h = rustclinica_engine::omics_hash(&r);
            serde_json::json!({"intact": h == r.results_sha256, "results_sha256": r.results_sha256, "recomputed": h}).to_string()
        }
        Err(e) => err(format!("invalid omics report: {e}")),
    }
}

/// Return one of the built-in Visual Workflow Studio presets (`clinical_prediction`,
/// `governed_automl`, `longitudinal_landmark` or `omics_biomarker`) as JSON, or `{"error"}`.
#[wasm_bindgen]
pub fn workflow_preset(name: &str) -> String {
    match rustclinica_engine::WorkflowSpec::preset(name) {
        Ok(spec) => ok(&spec),
        Err(e) => err(e),
    }
}

/// Validate a Visual Workflow Studio DAG specification JSON and return a `WorkflowValidation`.
#[wasm_bindgen]
pub fn validate_workflow_json(spec_json: &str) -> String {
    let spec: rustclinica_engine::WorkflowSpec = match serde_json::from_str(spec_json) {
        Ok(s) => s,
        Err(e) => return err(format!("invalid workflow specification: {e}")),
    };
    ok(&rustclinica_engine::validate_workflow(&spec))
}

fn run_workflow_src(src: DataSource, spec_json: &str) -> String {
    let spec: rustclinica_engine::WorkflowSpec = if spec_json.trim().is_empty() {
        match rustclinica_engine::WorkflowSpec::preset("clinical_prediction") {
            Ok(s) => s,
            Err(e) => return err(e),
        }
    } else {
        match serde_json::from_str(spec_json) {
            Ok(s) => s,
            Err(e) => return err(format!("invalid workflow specification: {e}")),
        }
    };
    match rustclinica_engine::run_workflow_source(src, &spec) {
        Ok(r) => ok(&r),
        Err(e) => err(e.to_string()),
    }
}

/// Execute a Visual Workflow Studio DAG on CSV text; an empty `spec_json` runs the
/// `clinical_prediction` preset.
#[wasm_bindgen]
pub fn run_workflow(csv: &str, spec_json: &str) -> String {
    run_workflow_src(DataSource::Csv(csv), spec_json)
}

/// Execute a Visual Workflow Studio DAG on Parquet bytes; an empty `spec_json` runs the
/// `clinical_prediction` preset.
#[wasm_bindgen]
pub fn run_workflow_parquet(bytes: &[u8], spec_json: &str) -> String {
    run_workflow_src(DataSource::Parquet(bytes), spec_json)
}

fn workflow_report(report_json: &str) -> Result<rustclinica_engine::WorkflowReport, String> {
    serde_json::from_str(report_json).map_err(|e| err(format!("invalid workflow report: {e}")))
}

/// A Visual Workflow Studio report as Markdown.
#[wasm_bindgen]
pub fn workflow_markdown(report_json: &str) -> String {
    match workflow_report(report_json) {
        Ok(r) => rustclinica_engine::workflow_report_markdown(&r),
        Err(e) => e,
    }
}

/// Export the per-node execution summary table of a Visual Workflow Studio report as
/// `markdown`, `html`, `latex` or `csv`.
#[wasm_bindgen]
pub fn workflow_table_export(report_json: &str, format: &str) -> String {
    match (workflow_report(report_json), table_format(format)) {
        (Ok(r), Ok(f)) => rustclinica_engine::render_workflow_summary(&r.result, f),
        (Err(e), _) | (_, Err(e)) => e,
    }
}

/// Run advisory Sentinel post-deployment monitoring comparing `reference_csv` and
/// `deployment_csv` under a frozen experiment record; empty `spec_json` uses defaults.
#[wasm_bindgen]
pub fn analyze_sentinel(
    record_json: &str,
    reference_csv: &str,
    deployment_csv: &str,
    spec_json: &str,
) -> String {
    let rec: ExperimentRecord = match serde_json::from_str(record_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid experiment record: {e}")),
    };
    let spec = match spec_from::<rustclinica_engine::SentinelSpec>(spec_json) {
        Ok(s) => s,
        Err(e) => return e,
    };
    match rustclinica_engine::analyze_sentinel_csv(
        &rec,
        reference_csv,
        deployment_csv,
        spec.as_ref(),
    ) {
        Ok(r) => ok(&r),
        Err(e) => err(e),
    }
}

fn sentinel_report(report_json: &str) -> Result<rustclinica_engine::SentinelReport, String> {
    serde_json::from_str(report_json).map_err(|e| err(format!("invalid sentinel report: {e}")))
}

/// A Sentinel monitoring report as Markdown.
#[wasm_bindgen]
pub fn sentinel_markdown(report_json: &str) -> String {
    match sentinel_report(report_json) {
        Ok(r) => rustclinica_engine::sentinel_report_markdown(&r),
        Err(e) => e,
    }
}

/// Export the covariate shift (`"drift"`) or intersectional bias (`"intersectional"`) table of a
/// Sentinel report as `markdown`, `html`, `latex` or `csv`.
#[wasm_bindgen]
pub fn sentinel_table_export(report_json: &str, table: &str, format: &str) -> String {
    let (r, f) = match (sentinel_report(report_json), table_format(format)) {
        (Ok(r), Ok(f)) => (r, f),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    match table {
        "drift" => rustclinica_engine::render_drift_table(&r.result, f),
        "intersectional" => match &r.result.intersectional_bias {
            Some(audit) => rustclinica_engine::render_intersectional_table(audit, f),
            None => err("sentinel report has no intersectional bias audit"),
        },
        _ => err(format!(
            "unknown table '{table}': use drift or intersectional"
        )),
    }
}

/// Create a governed `ModelCard` in `draft` stage from a trained `ExperimentRecord`.
#[wasm_bindgen]
pub fn registry_create_card(
    record_json: &str,
    name: &str,
    version: u32,
    intended_use: &str,
    actor: &str,
    timestamp: &str,
) -> String {
    let rec: ExperimentRecord = match serde_json::from_str(record_json) {
        Ok(r) => r,
        Err(e) => return err(format!("invalid experiment record: {e}")),
    };
    let model_family = serde_json::to_value(&rec.config.model)
        .ok()
        .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(String::from))
        .unwrap_or_else(|| "unknown".into());
    match rustclinica_store::create_model_card(
        name,
        version,
        &rec.experiment_id,
        &rec.results_sha256,
        &model_family,
        intended_use,
        rec.test_evaluation.auroc.unwrap_or(0.0),
        rec.test_evaluation.brier,
        actor,
        timestamp,
    ) {
        Ok(card) => ok(&card),
        Err(e) => err(e),
    }
}

/// Promote a governed `ModelCard` to `target_stage` (`validated`, `approved`, `deployed`,
/// `retired`). `approval_json` may be empty for `validated`/`retired` but is mandatory for
/// `approved` and `deployed`.
#[wasm_bindgen]
pub fn registry_promote_card(
    card_json: &str,
    target_stage: &str,
    approval_json: &str,
    actor: &str,
    timestamp: &str,
) -> String {
    let card: rustclinica_store::ModelCard = match serde_json::from_str(card_json) {
        Ok(c) => c,
        Err(e) => return err(format!("invalid model card: {e}")),
    };
    let target: rustclinica_store::ModelStage = match target_stage.parse() {
        Ok(t) => t,
        Err(e) => return err(e),
    };
    let approval: Option<rustclinica_store::GovernanceApproval> = if approval_json.trim().is_empty()
    {
        None
    } else {
        match serde_json::from_str(approval_json) {
            Ok(a) => Some(a),
            Err(e) => return err(format!("invalid governance approval: {e}")),
        }
    };
    match rustclinica_store::promote_model_card(&card, target, approval, actor, timestamp) {
        Ok(updated) => ok(&updated),
        Err(e) => err(e),
    }
}
