//! Tutorial 8: validate a developed model on patients from another hospital.
//! Run with: cargo run -p rustclinica --example 08_external_validation

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ANCHOR: develop
    // Development: hospital A (the synthetic sample).
    let development = Study::from_csv(&rustclinica::sample_dataset())?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?;
    let model = development.run(Model::logistic())?;
    println!("Development test AUROC: {:.3}", model.auroc().unwrap());
    // ANCHOR_END: develop

    // ANCHOR: validate
    // Validation: hospital B, 800 different (synthetic) patients. Only the data are
    // used; cleaning rules, preprocessing and coefficients stay exactly as developed.
    let hospital_b = Study::from_csv(&rustclinica::external_sample_dataset())?;
    let validation = model.validate(&hospital_b)?;
    print!("{}", validation.summary());
    // ANCHOR_END: validate

    // ANCHOR: compare
    print!("{}", validation.table());
    // ANCHOR_END: compare

    // ANCHOR: case_mix
    for f in validation.shifted_features() {
        println!(
            "shifted: {:<15} difference {:+.2}  {}",
            f.feature,
            f.difference.unwrap_or(0.0),
            f.note
        );
    }
    // ANCHOR_END: case_mix

    // ANCHOR: recalibration
    let r = validation.recalibration();
    println!("recalibration suggested: {}", r.recommended);
    println!("{}", r.note);
    // ANCHOR_END: recalibration

    assert!(validation.auroc().unwrap() > 0.7);
    Ok(())
}
