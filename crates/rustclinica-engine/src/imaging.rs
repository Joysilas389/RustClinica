//! Clinical imaging quality control and radiomics (ADR 0020): engine entry point.
//!
//! Runs [`rustclinica_imaging::analyze_images`] on a JSON array of
//! [`ClinicalImage`] records, wraps the result in a reproducible
//! [`ImagingReport`] with GlassBox provenance, deterministic `report_id`, and
//! `results_sha256`.

use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Error, Result, ENGINE_VERSION};
use rustclinica_glassbox::Trace;
pub use rustclinica_imaging::{
    imaging_markdown, render_features, render_qc, ClinicalImage, FirstOrderFeatures, GlcmFeatures,
    HistogramBin, ImageAnalysis, ImageQc, ImagingResult, ImagingSpec, QcStatus, RoiBox,
};
use serde::{Deserialize, Serialize};

/// Version of the [`ImagingReport`] JSON schema.
pub const IMAGING_SCHEMA_VERSION: u32 = 1;

/// Complete, reproducible clinical imaging QC and radiomics report with GlassBox trace
/// and integrity hashes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImagingReport {
    /// Schema version of this report format.
    pub schema_version: u32,
    /// Version of the RustClinica engine that produced this report.
    pub engine_version: String,
    /// Deterministic SHA-256 identifier derived from input JSON, specification, and engine version.
    pub report_id: String,
    /// SHA-256 digest of the raw input JSON bytes.
    pub input_sha256: String,
    /// Imaging QC and radiomics specification used for the analysis.
    pub spec: ImagingSpec,
    /// Structured cohort QC and radiomics result (including `radiomics_csv`).
    pub result: ImagingResult,
    /// GlassBox provenance trace of every step executed.
    pub trace: Trace,
    /// Deterministic SHA-256 digest of the report contents (excluding step timings).
    pub results_sha256: String,
}

/// Generate the bundled synthetic clinical imaging sample cohort (24 32×32 chest-radiograph-like
/// phantoms, seed 42) as JSON.
pub fn imaging_sample_dataset() -> String {
    rustclinica_imaging::sample::imaging_sample_json(24, 42)
}

/// Analyze a JSON array of [`ClinicalImage`] records with optional [`ImagingSpec`]
/// (uses [`ImagingSpec::default`] when `None`).
pub fn analyze_imaging_json(
    images_json: &str,
    spec: Option<&ImagingSpec>,
) -> Result<ImagingReport> {
    let input_sha256 = sha256_hex(images_json.as_bytes());
    let images: Vec<ClinicalImage> = serde_json::from_str(images_json)
        .map_err(|e| Error::Ingestion(format!("invalid clinical images JSON: {e}")))?;
    let spec = spec.cloned().unwrap_or_default();
    let (result, steps) =
        rustclinica_imaging::analyze_images(&images, &spec).map_err(Error::Config)?;
    let mut trace = Trace::default();
    for s in steps {
        trace.push(s);
    }
    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let mut r = ImagingReport {
        schema_version: IMAGING_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("imaging\n{input_sha256}\n{spec_json}\n{ENGINE_VERSION}").as_bytes(),
        ),
        input_sha256,
        spec,
        result,
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = imaging_hash(&r);
    Ok(r)
}

/// Compute the deterministic results SHA-256 hash of an [`ImagingReport`] (timings excluded).
pub fn imaging_hash(r: &ImagingReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// Render an [`ImagingReport`] as Markdown with its provenance header.
pub fn imaging_report_markdown(r: &ImagingReport) -> String {
    format!(
        "# Clinical imaging report\n\n\
         - Report: `{}`\n\
         - Input SHA-256: `{}`\n\
         - Results SHA-256: `{}`\n\
         - Engine: RustClinica {}\n\
         - Histogram bins: {} | GLCM levels: {} | Min SNR: {:.1} dB | Max clip: {:.1}% | Min sharpness: {:.5}\n\n\
         {}",
        r.report_id,
        r.input_sha256,
        r.results_sha256,
        r.engine_version,
        r.spec.histogram_bins,
        r.spec.glcm_levels,
        r.spec.min_snr_db,
        r.spec.max_clip_fraction * 100.0,
        r.spec.min_sharpness,
        imaging_markdown(&r.result)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_imaging_reproduces_deterministically() {
        let json = imaging_sample_dataset();
        let a = analyze_imaging_json(&json, None).unwrap();
        let b = analyze_imaging_json(&json, None).unwrap();
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.result.n_images, 24);
        assert_eq!(a.trace.steps.len(), 3);
        let md = imaging_report_markdown(&a);
        assert!(md.starts_with("# Clinical imaging report"));
        assert!(md.contains(&a.report_id));
        assert!(md.contains("Quality control"));
        assert!(md.contains("Radiomics features"));
    }
}
