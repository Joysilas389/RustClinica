//! Tutorial 21: Clinical AutoML (ADR 0019) — leakage-safe multi-family search,
//! calibration- and fairness-aware ranking, and advisory-only recommendations.
//! Run with: cargo run --release -p rustclinica --example 21_automl

use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    let csv = rustclinica::sample_dataset();
    let study = Study::from_csv(&csv)?;

    // ANCHOR: detect_spec
    // Auto-detect outcome, identifiers, and demographic fairness columns, then configure
    // a fast clinical composite search across all six model families.
    let mut spec = study
        .automl_spec()?
        .expect("sample dataset has a binary outcome");
    spec.preset = SearchPreset::Quick;
    spec.cv_folds = 3;
    spec.objective = AutoMlObjective::ClinicalComposite;
    println!(
        "Outcome: {} (positive={}), preset={:?}, objective={:?}, sensitive={:?}",
        spec.outcome, spec.positive_class, spec.preset, spec.objective, spec.sensitive_columns
    );
    // ANCHOR_END: detect_spec

    // ANCHOR: run_search
    // Run the leakage-safe search (strictly advisory ranking — never auto-deploys).
    let automl = study.automl_with(&spec)?;
    let top = automl.recommended();
    println!("\n{}", automl.result().recommendation_summary);
    println!("Governance: {}", automl.result().governance_notice);
    println!(
        "Advisory #1: {} ({}) — CV AUROC {:.3} ± {:.3}, Brier {:.4}, cal slope {:.2}, test AUROC {:.3}",
        top.name,
        top.family,
        top.cv_auroc,
        top.cv_auroc_sd,
        top.cv_brier,
        top.cv_cal_slope,
        top.test_auroc
    );
    // ANCHOR_END: run_search

    // ANCHOR: leaderboard
    // Print the publication-ready candidate leaderboard.
    println!("\n{}", automl.leaderboard_table(TableFormat::Markdown));
    // ANCHOR_END: leaderboard

    // ANCHOR: provenance
    // Verify bit-for-bit reproducibility and inspect GlassBox trace steps.
    let repeat = study.automl_with(&spec)?;
    assert_eq!(automl.report().report_id, repeat.report().report_id);
    assert_eq!(
        automl.report().results_sha256,
        repeat.report().results_sha256
    );
    let automl_steps: Vec<&str> = automl
        .report()
        .trace
        .steps
        .iter()
        .filter(|s| s.stage == "automl")
        .map(|s| s.id.as_str())
        .collect();
    println!("GlassBox automl steps: {automl_steps:?}");
    println!("report_id:      {}", &automl.report().report_id[..12]);
    println!("results_sha256: {}", &automl.report().results_sha256[..12]);
    // ANCHOR_END: provenance

    Ok(())
}
