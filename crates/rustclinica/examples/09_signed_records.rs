//! Tutorial 9: sign an experiment and check the signature.
//! Run with: cargo run -p rustclinica --example 09_signed_records

use rustclinica::engine::signing::SIGNING_KEY_ENV;
use rustclinica::engine::RecordSigner;
use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let experiment = Study::from_csv(&rustclinica::sample_dataset())?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?
        .run(Model::logistic())?;

    // ANCHOR: key
    // A real key lives in a private file (create it with `rustclinica keygen`) named
    // by RUSTCLINICA_SIGNING_KEY_FILE. Without one, this tutorial uses a throwaway
    // demonstration key: it is public, so its signatures prove nothing.
    let key = match std::env::var(SIGNING_KEY_ENV) {
        Ok(path) => RecordSigner::from_hex(&std::fs::read_to_string(path)?)?,
        Err(_) => RecordSigner::from_bytes(&[42; 32]),
    };
    println!("public key: {}", key.public_key_hex());
    println!("key id:     {}", key.key_id());
    // ANCHOR_END: key

    // ANCHOR: sign
    let signature = experiment.sign(&key, "Tutorial reader", "2026-12-12T09:00:00Z")?;
    println!("{}", serde_json::to_string_pretty(&signature)?);
    // ANCHOR_END: sign

    // ANCHOR: verify
    // The verifier trusts this key because they received its id separately.
    let trusted = vec![key.key_id()];
    let check = experiment.verify_signature(&signature, &trusted);
    println!(
        "valid: {}  intact: {}  matches: {}  signature: {}  trusted: {:?}",
        check.valid,
        check.record_intact,
        check.statement_matches,
        check.signature_valid,
        check.trusted
    );
    // ANCHOR_END: verify

    // ANCHOR: tamper
    // Change one number in the record and the check fails, with a reason.
    let mut record = experiment.record().clone();
    record.test_evaluation.brier += 0.001;
    let changed = Experiment::from_record(record);
    let check = changed.verify_signature(&signature, &trusted);
    println!("after a change: valid = {}", check.valid);
    for p in &check.problems {
        println!("  - {p}");
    }
    // ANCHOR_END: tamper

    assert!(!check.valid);
    Ok(())
}
