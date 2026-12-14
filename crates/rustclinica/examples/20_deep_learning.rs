//! Tutorial 20: clinical deep learning — tabular clinical MLP with AdamW,
//! early stopping, and Integrated Gradients local attribution.
//! Run with: cargo run --release -p rustclinica --example 20_deep_learning

use rustclinica::explainability::LocalExplanation;
use rustclinica::ml::TrainedModel;
use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    let csv = rustclinica::sample_dataset();
    let study = Study::from_csv(&csv)?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?
        .cv_folds(5);

    // ANCHOR: train_mlp
    // Train the default clinical MLP ([32, 16], ReLU, AdamW, dropout 0.1, early stopping).
    let mlp = study.run(Model::neural_net())?;
    println!("{}", mlp.summary());
    if let TrainedModel::NeuralNet(nn) = &mlp.record().model {
        println!(
            "Architecture: {} trainable parameters, stopped at epoch {} (best epoch {}), train loss {:.4}, val loss {}",
            nn.n_params,
            nn.epochs_run,
            nn.best_epoch,
            nn.train_loss,
            nn.val_loss
                .map_or("n/a".to_string(), |v| format!("{v:.4}"))
        );
    }
    // ANCHOR_END: train_mlp

    // ANCHOR: compare_models
    // Compare the clinical MLP against logistic regression, random forest and gradient boosting
    // on the exact same cleaning, split, preprocessing and cross-validation folds.
    let comparison = study.compare([
        Model::logistic(),
        Model::random_forest(),
        Model::gradient_boosting(),
        Model::neural_net(),
    ])?;
    println!("\n{}", comparison.table());
    // ANCHOR_END: compare_models

    // ANCHOR: explain_ig
    // Inspect Integrated Gradients local attribution for the highest-risk test patient.
    let highest = mlp
        .record()
        .test_predictions
        .iter()
        .max_by(|a, b| a.probability.total_cmp(&b.probability))
        .expect("non-empty test predictions");
    println!(
        "\nHighest-risk test patient (row {}, outcome {:.0}, predicted risk {:.1}%):",
        highest.row_id,
        highest.outcome,
        highest.probability * 100.0
    );
    if let LocalExplanation::PathAttribution {
        scale,
        baseline,
        contributions,
        prediction,
        ..
    } = &highest.explanation
    {
        let sum_attr: f64 = contributions.iter().map(|(_, v)| v).sum();
        println!(
            "Scale: {scale}  baseline={baseline:.3}  baseline+sum={:.3}  logit={prediction:.3}",
            baseline + sum_attr
        );
        for (feat, val) in contributions.iter().take(6) {
            println!("  {feat:<24} {val:+.4}");
        }
    }
    // ANCHOR_END: explain_ig

    // ANCHOR: provenance
    // Verify GlassBox provenance and exact bit-for-bit reproducibility.
    let mlp_repeat = study.run(Model::neural_net())?;
    assert_eq!(
        mlp.record().experiment_id,
        mlp_repeat.record().experiment_id
    );
    assert_eq!(
        mlp.record().results_sha256,
        mlp_repeat.record().results_sha256
    );
    let train_step = mlp
        .record()
        .trace
        .steps
        .iter()
        .find(|s| s.id == "train")
        .expect("train step");
    println!(
        "\nGlassBox train step: {} ({} implementation block(s))",
        train_step.title,
        train_step.implementation.len()
    );
    println!("experiment_id:  {}", &mlp.record().experiment_id[..12]);
    println!("results_sha256: {}", &mlp.record().results_sha256[..12]);
    // ANCHOR_END: provenance
    Ok(())
}
