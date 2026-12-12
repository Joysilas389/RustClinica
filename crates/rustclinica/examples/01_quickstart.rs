//! Tutorial 1: your first clinical prediction model.
//! Run with: cargo run -p rustclinica --example 01_quickstart
use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    // ANCHOR: load
    // The synthetic in-hospital deterioration dataset (no real patients).
    let csv = rustclinica::sample_dataset();
    let study = Study::from_csv(&csv)?
        .outcome("outcome", "1")? // 1 = deteriorated within 24 hours
        .id_columns(["patient_id"])? // never a predictor
        .cv_folds(5);
    // ANCHOR_END: load

    // ANCHOR: run
    let experiment = study.run(Model::logistic())?;
    println!("{}", experiment.summary());
    // ANCHOR_END: run

    // ANCHOR: metrics
    let (lo, hi) = experiment.auroc_ci().expect("both outcomes present");
    println!(
        "AUROC {:.3} (95% CI {lo:.3} to {hi:.3}), calibration slope {:.2}",
        experiment.auroc().unwrap(),
        experiment.calibration_slope().unwrap()
    );
    // ANCHOR_END: metrics
    assert!(experiment.auroc().unwrap() > 0.7);
    Ok(())
}
