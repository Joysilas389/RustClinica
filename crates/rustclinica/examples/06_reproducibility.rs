//! Tutorial 6: save, reload and reproduce experiments.
//! Run with: cargo run -p rustclinica --example 06_reproducibility
use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let csv = rustclinica::sample_dataset();
    let study = Study::from_csv(&csv)?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?;
    let experiment = study.run(Model::random_forest())?;

    // ANCHOR: hashes
    println!("experiment id:  {}", experiment.experiment_id()); // data + plan + engine version
    println!("results sha256: {}", experiment.results_sha256()); // every deterministic result
                                                                 // ANCHOR_END: hashes

    // ANCHOR: store
    let dir = std::env::temp_dir().join("rustclinica-tutorial-store");
    let store = Store::open(&dir)?;
    experiment.save(&store, Some("synthetic_deterioration.csv"))?;
    for s in store.list()? {
        println!(
            "{} {} AUROC {:?}",
            &s.experiment_id[..12],
            s.model,
            s.test_auroc
        );
    }
    let reloaded = store.load(&experiment.experiment_id()[..8])?; // a unique prefix is enough
                                                                  // ANCHOR_END: store

    // ANCHOR: reproduce
    let report = study.reproduce(&reloaded)?;
    println!("reproduced exactly: {}", report.reproduced);
    assert!(report.reproduced);
    // ANCHOR_END: reproduce
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
