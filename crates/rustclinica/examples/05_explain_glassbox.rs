//! Tutorial 5: explain predictions and inspect the GlassBox record.
//! Run with: cargo run -p rustclinica --example 05_explain_glassbox
use rustclinica::explainability::LocalExplanation;
use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    let csv = rustclinica::sample_dataset();
    let study = Study::from_csv(&csv)?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?;
    let experiment = study.run(Model::logistic())?;

    // ANCHOR: global
    for f in experiment.top_features(5) {
        println!(
            "{:<14} AUROC drop {:.3} ± {:.3}",
            f.feature, f.mean_decrease, f.sd_decrease
        );
    }
    // ANCHOR_END: global

    // ANCHOR: local
    // The highest-risk test patient, traced back to their row in the original file.
    let p = experiment
        .record()
        .test_predictions
        .iter()
        .max_by(|a, b| a.probability.total_cmp(&b.probability))
        .unwrap();
    println!(
        "Source row {}: predicted risk {:.1}%",
        p.row_id,
        100.0 * p.probability
    );
    if let LocalExplanation::Additive { contributions, .. } = &p.explanation {
        for (feature, c) in contributions.iter().take(5) {
            println!("  {feature:<14} {c:+.3} log-odds");
        }
    }
    // ANCHOR_END: local

    // ANCHOR: glassbox
    for step in experiment.steps() {
        println!(
            "{:<24} {:>5} -> {:>5} rows  {}",
            step.id, step.input.rows, step.output.rows, step.title
        );
    }
    let train = experiment.steps().iter().find(|s| s.id == "train").unwrap();
    println!("\nMethod: {}", train.method);
    println!(
        "Source that ran ({}):\n{}",
        train.implementation[0].function, train.implementation[0].source
    );
    // ANCHOR_END: glassbox
    Ok(())
}
