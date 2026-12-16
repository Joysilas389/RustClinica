//! Tutorial 25: Predicting a pregnancy complication from plasma proteomics (ADR 0023).
//! A synthetic Olink-like cohort of 600 pregnancies and 1,500 proteins: quality control,
//! normalisation, protein-by-protein association with gestational diabetes (GDM), and
//! clinical, protein and combined risk scores compared under nested cross-validation.
//! Run with: cargo run --release -p rustclinica --example 25_omics_proteomics

use rustclinica::omics::sample::{synthetic_cohort, SyntheticSpec};
use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    // ANCHOR: data
    // The synthetic cohort: 600 participants, 1,500 proteins on three plates, a planted plate
    // effect, a few bad samples, and 8 proteins that truly raise the risk of GDM. Its answer
    // key (`truth`) lets us check what the analysis finds. No real participant is involved.
    let cohort = synthetic_cohort(&SyntheticSpec::default());
    let omics_csv = cohort.olink_long_csv();
    let clinical_csv = cohort.clinical_csv();
    println!(
        "Olink long export: {} rows; clinical table: {} participants",
        omics_csv.lines().count() - 1,
        clinical_csv.lines().count() - 1
    );
    // ANCHOR_END: data

    // ANCHOR: spec
    // Centre each plate on its median. Inside cross-validation the plate medians are learnt
    // from the training folds only, so nothing about the held-out participants leaks in.
    let normalise = NormaliseSpec {
        plate_centring: true,
        ..Default::default()
    };
    let mut risk = RiskSpec::new("gdm", &["age", "bmi", "parity"]);
    risk.normalise = normalise.clone();
    risk.alphas = vec![0.5, 1.0];
    let study = OmicsStudy::from_csv(&omics_csv, &clinical_csv)
        .link("sample_id", LinkBy::Sample)
        .normalise(normalise)
        .associate("gdm", Family::Logistic, &["age", "bmi", "parity"])
        .risk(risk);
    let run = study.run()?;
    let rep = run.report();
    // ANCHOR_END: spec

    // ANCHOR: qc
    let qc = run.qc();
    println!(
        "\nQC kept {} of {} samples and {} of {} proteins",
        qc.kept_samples.len(),
        rep.samples_linked,
        qc.kept_proteins.len(),
        rep.proteins_imported
    );
    for s in qc.samples.iter().filter(|s| s.excluded) {
        println!("  excluded {}: {}", s.sample_id, s.reasons[0]);
    }
    let planted_bad: Vec<&str> = cohort
        .truth
        .bad_samples
        .iter()
        .map(|b| b.sample_id.as_str())
        .collect();
    let caught = qc
        .samples
        .iter()
        .filter(|s| s.excluded && planted_bad.contains(&s.sample_id.as_str()))
        .count();
    println!(
        "  {caught} of the {} planted bad samples were caught",
        planted_bad.len()
    );
    println!(
        "Plate R² (median across proteins): {:.3} before, {:.3} after centring",
        rep.plates_before.median_r_squared, rep.plates_after.median_r_squared
    );
    // ANCHOR_END: qc

    // ANCHOR: association
    let assoc = run.association().expect("association configured");
    println!(
        "\n{} proteins tested; {} significant at FDR 5%, {} after Bonferroni; inflation λ = {:.2}",
        assoc.n_tested, assoc.n_significant_fdr, assoc.n_significant_bonferroni, assoc.inflation
    );
    let planted: Vec<&str> = cohort.truth.signal.iter().map(|p| p.id.as_str()).collect();
    for p in run.significant_proteins().iter().take(10) {
        let (or, lo, hi) = p.odds_ratio.unwrap_or((f64::NAN, f64::NAN, f64::NAN));
        println!(
            "  {:<10} OR per SD {:.2} ({:.2}–{:.2})  q = {:.2e}  {}",
            p.assay.as_deref().unwrap_or(&p.id),
            or,
            lo,
            hi,
            p.q_value,
            if planted.contains(&p.id.as_str()) {
                "planted"
            } else {
                "not planted"
            }
        );
    }
    let found = run
        .significant_proteins()
        .iter()
        .filter(|p| planted.contains(&p.id.as_str()))
        .count();
    println!("  {found} of the {} planted proteins found", planted.len());
    // ANCHOR_END: association

    // ANCHOR: risk
    let risk = run.risk().expect("risk configured");
    println!(
        "\nRisk scores: {} participants, {} with GDM, {} outer × {} inner folds",
        risk.n, risk.events, risk.spec.outer_folds, risk.spec.inner_folds
    );
    for p in &risk.performance {
        println!(
            "  {:<9} AUROC {:.3} ({:.3}–{:.3})  Brier {:.3}  calibration slope {:.2}",
            format!("{:?}", p.kind).to_lowercase(),
            p.auroc,
            p.auroc_ci.0,
            p.auroc_ci.1,
            p.brier,
            p.calibration_slope.unwrap_or(f64::NAN)
        );
    }
    for c in &risk.comparisons {
        println!(
            "  {:?} − {:?}: ΔAUROC {:+.3}, DeLong 95% CI {:+.3} to {:+.3} (p = {:.1e}), bootstrap {:+.3} to {:+.3}",
            c.a, c.b, c.difference, c.delong_ci.0, c.delong_ci.1, c.delong_p, c.bootstrap_ci.0, c.bootstrap_ci.1
        );
    }
    let stable: Vec<&str> = risk
        .selection
        .iter()
        .filter(|s| s.frequency_combined >= 0.8)
        .map(|s| s.id.as_str())
        .collect();
    let stable_planted = stable.iter().filter(|id| planted.contains(id)).count();
    println!(
        "  {} proteins kept by the combined model in at least 80% of folds, {stable_planted} of them planted",
        stable.len()
    );
    // ANCHOR_END: risk

    // ANCHOR: null
    // The same pipeline on null data, where no protein carries signal: adding proteins must
    // not appear to help. A leak (for example, selecting proteins on all participants before
    // cross-validation) would show up here as a spurious gain.
    let null = synthetic_cohort(&SyntheticSpec {
        participants: 300,
        proteins: 300,
        null: true,
        ..Default::default()
    });
    let mut null_risk = RiskSpec::new("gdm", &["age", "bmi", "parity"]);
    null_risk.bootstrap = 500;
    let null_run = OmicsStudy::from_csv(&null.olink_long_csv(), &null.clinical_csv())
        .associate("gdm", Family::Logistic, &["age", "bmi", "parity"])
        .risk(null_risk)
        .run()?;
    let na = null_run.association().unwrap();
    let nc = &null_run.risk().unwrap().comparisons[0];
    println!(
        "\nNull data: {} proteins significant at FDR 5%, λ = {:.2}; combined − clinical ΔAUROC {:+.3}, bootstrap {:+.3} to {:+.3}",
        na.n_significant_fdr, na.inflation, nc.difference, nc.bootstrap_ci.0, nc.bootstrap_ci.1
    );
    // ANCHOR_END: null

    // ANCHOR: glassbox
    println!("\nGlassBox steps:");
    for s in &rep.trace.steps {
        println!("  {:<24} {}", s.id, s.title);
    }
    println!(
        "report {}  results {}",
        &rep.report_id[..12],
        &rep.results_sha256[..12]
    );
    // ANCHOR_END: glassbox
    Ok(())
}
