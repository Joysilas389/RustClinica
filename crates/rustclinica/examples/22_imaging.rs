//! Tutorial 22: Clinical Imaging QC & Radiomics (ADR 0020) — automated image quality
//! control, IBSI-inspired first-order and 4-orientation GLCM texture extraction,
//! downstream radiomics classification with `Study`, and GlassBox provenance.
//! Run with: cargo run --release -p rustclinica --example 22_imaging

use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    // ANCHOR: load_cohort
    // Generate a deterministic synthetic cohort of 40 chest-radiograph-like phantoms
    // across four phenotypes (normal, focal_opacity, cardiomegaly, low_quality_noisy).
    let cohort_json = rustclinica::imaging::sample::imaging_sample_json(40, 42);
    let spec = ImagingSpec::default();
    let imaging = ImagingStudy::from_json_with(&cohort_json, &spec)?;
    let res = imaging.result();
    println!(
        "Analyzed {} images (32x32 CR phantoms): {} pass ({:.1}%), {} warn, {} fail",
        res.n_images,
        res.n_pass,
        res.pass_rate * 100.0,
        res.n_warn,
        res.n_fail
    );
    // ANCHOR_END: load_cohort

    // ANCHOR: qc_summary
    // Inspect quality-control metrics and flags (SNR, CNR, clipping, Laplacian sharpness).
    println!("\nFirst 4 images (one per phenotype):");
    for img in res.images.iter().take(4) {
        println!(
            "  {} [{:<17}] qc={:<4} SNR={:5.2} dB  CNR={:5.2}  sharp={:.5}  flags={:?}",
            img.id,
            img.label.as_deref().unwrap_or("—"),
            img.qc.status.label(),
            img.qc.snr_db,
            img.qc.cnr,
            img.qc.sharpness,
            img.qc.flags
        );
    }
    // ANCHOR_END: qc_summary

    // ANCHOR: radiomics_features
    // Inspect first-order intensity and symmetric 4-orientation GLCM texture features.
    println!("\nRadiomics feature snapshot (first 4 images):");
    for img in res.images.iter().take(4) {
        println!(
            "  {} [{:<17}] mean={:.3} sd={:.3} entropy={:.3} bits  GLCM contrast={:.3} homog={:.3} energy={:.3}",
            img.id,
            img.label.as_deref().unwrap_or("—"),
            img.first_order.mean,
            img.first_order.sd,
            img.first_order.entropy,
            img.glcm.contrast,
            img.glcm.homogeneity,
            img.glcm.energy
        );
    }
    // ANCHOR_END: radiomics_features

    // ANCHOR: model_radiomics
    // Bridge directly from extracted radiomics CSV into a tabular Study to classify
    // low-quality/failing acquisitions using image features alone.
    let study = imaging
        .study()?
        .outcome("qc_status", "fail")?
        .id_columns(["image_id", "modality", "label"])?
        .features([
            "mean",
            "sd",
            "median",
            "iqr",
            "skewness",
            "kurtosis",
            "energy",
            "entropy",
            "glcm_contrast",
            "glcm_dissimilarity",
            "glcm_homogeneity",
            "glcm_asm",
            "glcm_energy",
            "glcm_correlation",
        ])?;
    let experiment = study.run(Model::logistic())?;
    println!(
        "\nRadiomics QC classifier — test AUROC: {:.3}, Brier: {:.4}",
        experiment.auroc().unwrap_or(0.0),
        experiment.brier()
    );
    // ANCHOR_END: model_radiomics

    // ANCHOR: provenance
    // Verify bit-for-bit reproducibility and inspect GlassBox imaging trace steps.
    let repeat = ImagingStudy::from_json_with(&cohort_json, &spec)?;
    assert_eq!(imaging.report().report_id, repeat.report().report_id);
    assert_eq!(
        imaging.report().results_sha256,
        repeat.report().results_sha256
    );
    let imaging_steps: Vec<&str> = imaging
        .report()
        .trace
        .steps
        .iter()
        .filter(|s| s.stage == "imaging")
        .map(|s| s.id.as_str())
        .collect();
    println!("GlassBox imaging steps: {imaging_steps:?}");
    println!("report_id:      {}", &imaging.report().report_id[..12]);
    println!("results_sha256: {}", &imaging.report().results_sha256[..12]);
    // ANCHOR_END: provenance

    Ok(())
}
