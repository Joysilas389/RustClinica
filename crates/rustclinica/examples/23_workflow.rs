//! Tutorial 23: Visual Workflow Studio (ADR 0021) — declarative clinical analysis DAGs,
//! deterministic topological validation, patient-grouped landmark propagation, and
//! GlassBox provenance.
//! Run with: cargo run --release -p rustclinica --example 23_workflow

use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    // ANCHOR: preset_dag
    // Load the built-in clinical prediction DAG preset (DataSource -> DataQuality ->
    // TableOne & TrainEvaluate -> FairnessAudit).
    let clinical_spec = Study::workflow_preset("clinical_prediction")?;
    println!(
        "Preset '{}': {} nodes, {} edges",
        clinical_spec.name,
        clinical_spec.nodes.len(),
        clinical_spec.edges.len()
    );
    // ANCHOR_END: preset_dag

    // ANCHOR: validate_dag
    // Validate graph acyclicity and clinical ordering rules before running any stage.
    let validation = validate_workflow(&clinical_spec);
    assert!(validation.valid, "errors: {:?}", validation.errors);
    println!(
        "Execution order: {}",
        validation.execution_order.join(" -> ")
    );
    // ANCHOR_END: validate_dag

    // ANCHOR: run_clinical
    // Execute the full clinical prediction workflow on the synthetic cohort.
    let study = Study::from_csv(&rustclinica::sample_dataset())?;
    let clinical_run = study.run_workflow(&clinical_spec)?;
    println!("\n{}", clinical_run.table(TableFormat::Markdown));
    // ANCHOR_END: run_clinical

    // ANCHOR: run_landmark
    // Execute the longitudinal landmark preset: the Landmarks node produces a leakage-safe
    // dataset that automatically flows into the downstream patient-grouped TrainEvaluate node.
    let inpatient = Study::from_csv(&rustclinica::inpatient_sample_dataset())?;
    let landmark_spec = Study::workflow_preset("longitudinal_landmark")?;
    let landmark_run = inpatient.run_workflow(&landmark_spec)?;
    for node in landmark_run.nodes() {
        println!("[{:7}] {}: {}", node.status.label(), node.id, node.summary);
    }
    // ANCHOR_END: run_landmark

    // ANCHOR: provenance
    // Verify bit-for-bit reproducibility and inspect GlassBox workflow trace steps.
    let repeat = study.run_workflow(&clinical_spec)?;
    assert_eq!(clinical_run.report().report_id, repeat.report().report_id);
    assert_eq!(
        clinical_run.report().results_sha256,
        repeat.report().results_sha256
    );
    let wf_steps: Vec<&str> = clinical_run
        .report()
        .trace
        .steps
        .iter()
        .filter(|s| s.stage == "workflow")
        .map(|s| s.id.as_str())
        .collect();
    println!("\nGlassBox workflow steps: {wf_steps:?}");
    println!("report_id:      {}", &clinical_run.report().report_id[..12]);
    println!(
        "results_sha256: {}",
        &clinical_run.report().results_sha256[..12]
    );
    // ANCHOR_END: provenance

    Ok(())
}
