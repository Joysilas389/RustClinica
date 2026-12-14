//! Tutorial 18: a leakage-safe landmark dataset for a deterioration model, and a linear mixed
//! model of a laboratory value measured repeatedly.
//! Run with: cargo run -p rustclinica --example 18_landmarks_mixed

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ANCHOR: design
    // 300 inpatients observed every 4–8 hours for up to five days; some deteriorate.
    let study = Study::from_csv(&rustclinica::inpatient_sample_dataset())?;
    let mut spec = study
        .landmark_spec()?
        .expect("patient, time and event columns");
    println!(
        "patient: {}, time: {}, event: {}",
        spec.patient,
        spec.time,
        spec.event.column()
    );
    println!("predictors: {:?}", spec.predictors);
    println!("baseline: {:?}", spec.baseline);
    // Predict deterioration in the next 24 hours at 24, 48 and 72 hours after admission,
    // from the last 24 hours of observations.
    spec.landmarks = vec![24.0, 48.0, 72.0];
    spec.horizon_hours = 24.0;
    spec.lookback_hours = Some(24.0);
    // ANCHOR_END: design

    // ANCHOR: build
    let lm = study.landmarks_with(&spec)?;
    for l in lm.landmarks() {
        println!(
            "{:>3} h: {:>3} rows, {:>2} events; {} had the event before, {} had left, {} left during the horizon",
            l.landmark_hours, l.rows, l.events, l.event_before, l.left_before, l.censored
        );
    }
    let a = lm.audit();
    println!(
        "leakage audit {}: {} values used, {} later values ignored, latest used {:.1} h after its landmark",
        if a.passed { "passed" } else { "FAILED" },
        a.observations_used,
        a.observations_after_landmark,
        a.latest_used_minus_landmark
    );
    // ANCHOR_END: build

    // ANCHOR: model
    // The landmark dataset becomes a study whose split and folds keep each patient whole.
    let model_study = lm.study()?.cv_folds(5);
    let e = model_study.run(Model::logistic())?;
    println!(
        "AUROC on held-out patients: {:.3}",
        e.auroc().unwrap_or(f64::NAN)
    );
    // ANCHOR_END: model

    // ANCHOR: mixed
    // Creatinine over the stay: a level and a slope per patient, adjusted for age.
    let mixed = study.mixed_model(&MixedSpec {
        outcome: "creatinine".into(),
        fixed: vec!["hours".into(), "age".into()],
        group: "patient_id".into(),
        random_slope: Some("hours".into()),
        method: MixedMethod::Reml,
        categorical: vec![],
        reference: Default::default(),
    })?;
    for f in mixed.fixed() {
        println!(
            "{:<12} {:>9.5} (95% CI {:.5} to {:.5})",
            f.name, f.estimate, f.ci_low, f.ci_high
        );
    }
    for v in mixed.variance_components() {
        println!("SD of {:<10} {:.4}", v.name, v.sd);
    }
    // ANCHOR_END: mixed

    // ANCHOR: icc
    // A random-intercept model gives the intraclass correlation: the share of variance that
    // lies between patients.
    let ri = study.mixed_model(&MixedSpec {
        random_slope: None,
        ..mixed.report().spec.clone()
    })?;
    println!("ICC: {:.3}", ri.icc().unwrap_or(f64::NAN));
    println!("{}", ri.table(TableFormat::Markdown));
    // ANCHOR_END: icc
    Ok(())
}
