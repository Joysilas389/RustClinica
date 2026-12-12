//! Tutorial 3: compare model families fairly.
//! Run with: cargo run -p rustclinica --example 03_compare_models
use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    let csv = rustclinica::sample_dataset();
    let study = Study::from_csv(&csv)?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?
        .cv_folds(5);

    // ANCHOR: compare
    // Same cleaning, split, preprocessing and seed: only the model differs.
    let comparison = study.compare(Model::all())?;
    println!("{}", comparison.table());
    let best = comparison.best().unwrap();
    println!("Highest cross-validated AUROC: {}", best.model_name());
    // ANCHOR_END: compare

    // ANCHOR: tune
    // Adjust a model's settings, e.g. a stronger LASSO penalty selects fewer variables.
    let sparse = study.run(Model::lasso(20.0))?;
    if let rustclinica::ml::TrainedModel::ElasticNetLogistic(m) = &sparse.record().model {
        println!(
            "LASSO kept {} of {} features",
            m.selected,
            m.coefficients.len()
        );
    }
    // ANCHOR_END: tune

    // ANCHOR: cv_tune
    // Or let cross-validation on the training partition choose the penalty.
    let tuned = study
        .clone()
        .tune_penalty(Model::penalty_grid())
        .run(Model::lasso(1.0))?; // the 1.0 is ignored when tuning
    let t = tuned.tuning().unwrap();
    for r in &t.results {
        println!(
            "λ = {:>8}  CV log loss {:.4}  CV AUROC {:.3}  features {:.1}",
            r.penalty,
            r.mean_log_loss,
            r.mean_auroc.unwrap_or(f64::NAN),
            r.mean_nonzero
        );
    }
    println!("Selected λ = {}", t.selected_penalty);
    println!(
        "Test AUROC with the selected λ: {:.3}",
        tuned.auroc().unwrap()
    );
    // ANCHOR_END: cv_tune
    Ok(())
}
