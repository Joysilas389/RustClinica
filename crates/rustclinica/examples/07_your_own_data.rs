//! Tutorial 7: bring your own dataset (CSV or Parquet).
//! Run with: cargo run -p rustclinica --example 07_your_own_data
use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    // ANCHOR: path
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/data/synthetic_deterioration.csv"
    );
    let study = Study::from_path(path)?;
    // RustClinica proposes a plan; always check it.
    let cfg = study.config();
    println!(
        "guessed outcome: {} (event = {})",
        cfg.target, cfg.positive_label
    );
    println!("identifiers:     {:?}", cfg.id_columns);
    println!("features:        {:?}", cfg.features);
    // ANCHOR_END: path

    // ANCHOR: plan
    let study = study
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?
        // Suppose lactate is only measured after the clinician is already worried:
        // drop it so the model does not learn from the decision it should support.
        .drop_features(["lactate"])
        .test_fraction(0.3)
        .seed(42)
        .threshold(0.2);
    let experiment = study.run(Model::lasso(5.0))?;
    println!("{}", experiment.summary());
    // ANCHOR_END: plan

    // ANCHOR: parquet
    let (dataset, _) =
        rustclinica::data::read_csv(&std::fs::read_to_string(path).unwrap(), &Default::default())?;
    let bytes = rustclinica::data::write_parquet(&dataset)?;
    let from_parquet = Study::from_parquet(bytes)?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?;
    println!("Parquet rows: {}", from_parquet.dataset().n_rows());
    // ANCHOR_END: parquet

    // ANCHOR: config_json
    // The whole plan is plain JSON: save it with the study protocol.
    let json = serde_json::to_string_pretty(study.config()).unwrap();
    println!("{} bytes of configuration", json.len());
    // ANCHOR_END: config_json
    Ok(())
}
