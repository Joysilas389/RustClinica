//! Tutorial 2: assess and clean clinical data before modelling.
//! Run with: cargo run -p rustclinica --example 02_data_quality
use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    let csv = rustclinica::sample_dataset();
    let study = Study::from_csv(&csv)?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?;

    // ANCHOR: inspect
    let inspection = study.inspect()?;
    println!(
        "{} rows, {} columns, quality score {:.0}/100",
        inspection.profile.rows, inspection.profile.columns, inspection.quality.score
    );
    for issue in &inspection.quality.issues {
        let column = issue.column.as_deref().unwrap_or("(dataset)");
        println!("[{:?}] {column}: {}", issue.severity, issue.message);
    }
    // ANCHOR_END: inspect

    // ANCHOR: rules
    // Default rules cover common vital signs and labs. Add or tighten your own:
    let study = study
        .plausibility_rule(
            "lactate",
            0.1,
            30.0,
            "mmol/L",
            "Values outside this range are not physiological",
        )?
        .on_implausible(ImplausibleAction::SetMissing);
    for rule in &study.config().plausibility_rules {
        println!(
            "{}: {} to {} {}",
            rule.column, rule.min, rule.max, rule.unit
        );
    }
    // ANCHOR_END: rules

    // ANCHOR: changes
    // Every change made during cleaning is recorded against the original row.
    let experiment = study.run(Model::logistic())?;
    let clean = experiment.steps().iter().find(|s| s.id == "clean").unwrap();
    for c in &clean.value_changes {
        println!(
            "row {}: {} {} -> {} ({})",
            c.row_id, c.column, c.original, c.new, c.reason
        );
    }
    for x in &clean.excluded_rows {
        println!("row {} excluded: {}", x.row_id, x.reason);
    }
    // ANCHOR_END: changes
    assert!(!clean.value_changes.is_empty());
    Ok(())
}
