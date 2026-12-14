//! Linear mixed models for repeated measures: the engine entry point.
//!
//! The analysis reads a long table (one row per measurement) and runs
//! `rustclinica_stats::mixed::mixed_model`. The report has a deterministic id (data,
//! specification and engine version) and a results hash, as every other report.

use crate::pipeline::DataSource;
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Column, Dataset, Error, Result, ENGINE_VERSION};
use rustclinica_glassbox::{Implementation, StepBuilder, Trace};
use rustclinica_stats::mixed::{mixed_markdown, mixed_model, SOURCE};
pub use rustclinica_stats::mixed::{MixedMethod, MixedResult, MixedSpec};
use serde::{Deserialize, Serialize};

/// Version of the mixed model report format.
pub const MIXED_SCHEMA_VERSION: u32 = 1;

/// The complete, reproducible result of a mixed model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixedReport {
    pub schema_version: u32,
    pub engine_version: String,
    pub report_id: String,
    pub dataset_sha256: String,
    pub spec: MixedSpec,
    pub result: MixedResult,
    pub trace: Trace,
    pub results_sha256: String,
}

/// A starting specification from the column names: the patient column as the group, the time
/// column as a fixed effect with a random slope, numeric patient-level columns as further fixed
/// effects, and the last time-varying numeric column as the outcome. Check it before use.
pub fn suggest_mixed(d: &Dataset) -> Option<MixedSpec> {
    use rustclinica_longitudinal::landmark::classify_columns;
    let e = rustclinica_longitudinal::trajectory::EwsSpec::detect(d)?;
    let event =
        rustclinica_longitudinal::LandmarkSpec::detect(d).map(|l| l.event.column().to_string());
    let mut skip = vec![e.time.as_str()];
    if let Some(ev) = &event {
        skip.push(ev);
    }
    let (predictors, baseline) = classify_columns(d, &e.patient, &skip);
    let outcome = predictors.last()?.clone();
    let time_numeric = matches!(d.column(&e.time), Ok(Column::Numeric(_)));
    let mut fixed = Vec::new();
    if time_numeric {
        fixed.push(e.time.clone());
    }
    fixed.extend(
        baseline
            .iter()
            .filter(|b| matches!(d.column(b), Ok(Column::Numeric(_))))
            .cloned(),
    );
    Some(MixedSpec {
        outcome,
        fixed,
        group: e.patient,
        random_slope: time_numeric.then_some(e.time),
        method: MixedMethod::Reml,
        categorical: vec![],
        reference: Default::default(),
    })
}

/// [`suggest_mixed`] on a data source.
pub fn suggest_mixed_source(src: DataSource) -> Result<Option<MixedSpec>> {
    let (d, _) = src.load()?;
    Ok(suggest_mixed(&d))
}

/// Fit the model. Without a specification one is suggested from the column names.
pub fn analyze_mixed_source(src: DataSource, spec: Option<&MixedSpec>) -> Result<MixedReport> {
    let dataset_sha256 = sha256_hex(src.bytes());
    let mut trace = Trace::default();
    let (d, s) = src.load()?;
    trace.push(s);
    let spec = match spec {
        Some(s) => s.clone(),
        None => suggest_mixed(&d).ok_or_else(|| {
            Error::Config(
                "no group and outcome columns found; give them in the specification".into(),
            )
        })?,
    };
    let mut step = StepBuilder::begin("mixed_model", "statistics", "Fit a linear mixed model")
        .purpose("Estimate how the outcome changes with the fixed effects while allowing each patient their own level (and slope), so repeated measurements are not treated as independent.")
        .method("y = Xβ + Zb + ε with b ~ N(0, G) per group and ε ~ N(0, σ²I). β and σ² are profiled out and the (restricted) log-likelihood is minimised over the Cholesky factor of G/σ² with Nelder–Mead (Bates et al., 2015). Fixed-effect errors are model-based, σ²(XᵀV⁻¹X)⁻¹, with Wald z tests and intervals. Group effects are BLUPs.")
        .implementation(Implementation::new("rustclinica_stats::mixed::fit_lmm", "crates/rustclinica-stats/src/mixed.rs", SOURCE))
        .parameters(serde_json::to_value(&spec).unwrap_or_default())
        .input(d.n_rows(), d.n_cols(), "rows (one per measurement)")
        .limitation("Wald tests and intervals ignore the uncertainty in the variance components; with few groups they are too narrow (Kenward–Roger or Satterthwaite corrections are not implemented).")
        .limitation("Assumes normal random effects and residuals with constant variance, and observations missing at random given the model.");
    let result = mixed_model(&d, &spec).map_err(Error::Config)?;
    for n in &result.notes {
        step.warn(n.clone());
    }
    step.output(
        result.n_obs,
        result.fixed.len(),
        &format!(
            "{} observations in {} groups",
            result.n_obs, result.n_groups
        ),
    );
    trace.push(step.finish());
    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let mut r = MixedReport {
        schema_version: MIXED_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("mixed\n{dataset_sha256}\n{spec_json}\n{ENGINE_VERSION}").as_bytes(),
        ),
        dataset_sha256,
        spec,
        result,
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = mixed_hash(&r);
    Ok(r)
}

/// Fit the model on CSV text.
pub fn analyze_mixed(csv: &str, spec: Option<&MixedSpec>) -> Result<MixedReport> {
    analyze_mixed_source(DataSource::Csv(csv), spec)
}

/// Results hash of a report (timings excluded).
pub fn mixed_hash(r: &MixedReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// The report as Markdown with its provenance.
pub fn mixed_report_markdown(r: &MixedReport) -> String {
    format!(
        "# Linear mixed model\n\n- Report: `{}`\n- Dataset SHA-256: `{}`\n- Results SHA-256: `{}`\n- Engine: RustClinica {}\n\n{}",
        r.report_id,
        r.dataset_sha256,
        r.results_sha256,
        r.engine_version,
        mixed_markdown(&r.result)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::generate_inpatient;

    #[test]
    fn creatinine_course_reproduces() {
        let csv = generate_inpatient();
        let a = analyze_mixed(&csv, None).unwrap();
        assert_eq!(a.spec.outcome, "creatinine");
        assert_eq!(a.spec.group, "patient_id");
        assert_eq!(a.spec.fixed, vec!["hours", "age"]);
        assert_eq!(a.spec.random_slope.as_deref(), Some("hours"));
        let b = analyze_mixed(&csv, None).unwrap();
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.result.n_groups, 300);
        // The simulation: creatinine rises 0.006 mg/dL per year of age.
        let age = a.result.fixed.iter().find(|f| f.term == "age").unwrap();
        assert!(age.ci_low < 0.006 && 0.006 < age.ci_high, "{age:?}");
        assert!(a.result.converged);
        assert!(mixed_report_markdown(&a).contains("Fixed effects"));
    }
}
