//! Tutorial 24: Bias Intelligence, Sentinel Monitoring & Model Registry (ADR 0022) —
//! post-deployment covariate shift (PSI, KS, SMD), calibration & discrimination monitoring,
//! intersectional subgroup bias auditing, and governed Model Registry lifecycle transitions.
//! Run with: cargo run --release -p rustclinica --example 24_sentinel_registry

use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    // ANCHOR: train_baseline
    // Train a baseline clinical prediction model on the development cohort.
    let study = Study::from_csv(&rustclinica::sample_dataset())?;
    let baseline = study.run(Model::logistic())?;
    println!(
        "Baseline test AUROC: {:.3}  Brier: {:.3}  experiment: {}",
        baseline.auroc().unwrap_or(0.0),
        baseline.record().test_evaluation.brier,
        &baseline.record().experiment_id[..12]
    );
    // ANCHOR_END: train_baseline

    // ANCHOR: run_sentinel
    // Monitor the frozen model on an external shifted hospital cohort (strictly advisory).
    let deployment_csv = rustclinica::external_sample_dataset();
    let monitor = study.sentinel(baseline.record(), &deployment_csv)?;
    let res = monitor.result();
    println!(
        "\nSentinel status: {}  (max feature PSI: {:.3}, prediction PSI: {:.3}, cal O:E: {})",
        res.status.as_str(),
        res.max_feature_psi,
        res.prediction_psi,
        res.calibration_oe
            .map_or_else(|| "n/a".into(), |v| format!("{v:.3}"))
    );
    println!("\n{}", monitor.drift_table(TableFormat::Markdown));
    // ANCHOR_END: run_sentinel

    // ANCHOR: intersectional_bias
    // Inspect single-axis and pairwise intersectional subgroup disparities on deployment data.
    if let Some(audit) = monitor.intersectional_bias() {
        println!(
            "Intersectional axes: {:?} ({} strata)",
            audit.axes,
            audit.strata.len()
        );
        println!(
            "Worst-group AUROC: {}  AUROC gap: {}  Equalized odds gap: {}  Disparate impact: {}",
            audit
                .worst_group_auroc
                .map_or_else(|| "n/a".into(), |v| format!("{v:.3}")),
            audit
                .auroc_gap
                .map_or_else(|| "n/a".into(), |v| format!("{v:.3}")),
            audit
                .equalized_odds_gap
                .map_or_else(|| "n/a".into(), |v| format!("{v:.3}")),
            audit
                .disparate_impact_ratio
                .map_or_else(|| "n/a".into(), |v| format!("{v:.3}")),
        );
    }
    // ANCHOR_END: intersectional_bias

    // ANCHOR: registry_governance
    // Register a ModelCard and enforce mandatory human governance approval before promotion.
    let rec = baseline.record();
    let draft = create_model_card(
        "Inpatient Deterioration Risk",
        1,
        &rec.experiment_id,
        &rec.results_sha256,
        "logistic_regression",
        "Adult inpatient deterioration risk stratification (research use only)",
        rec.test_evaluation.auroc.unwrap_or(0.0),
        rec.test_evaluation.brier,
        "dr.ada",
        "2026-12-14T10:00:00Z",
    )
    .map_err(rustclinica::Error::Config)?;

    let validated = promote_model_card(
        &draft,
        ModelStage::Validated,
        None,
        "dr.ada",
        "2026-12-14T11:00:00Z",
    )
    .map_err(rustclinica::Error::Config)?;

    // Promoting to Approved without human sign-off is strictly blocked.
    let blocked = promote_model_card(
        &validated,
        ModelStage::Approved,
        None,
        "dr.ada",
        "2026-12-14T12:00:00Z",
    );
    assert!(blocked.is_err());
    println!("\nUnapproved promotion blocked: {}", blocked.unwrap_err());

    // Promoting with explicit human governance approval succeeds and records the audit trail.
    let approval = GovernanceApproval {
        approver: "Dr. Grace Hopper".into(),
        role: "Clinical Safety Officer".into(),
        decision: "approved".into(),
        rationale: "Reviewed external Sentinel drift, calibration O:E, and intersectional bias."
            .into(),
        recorded_at: "2026-12-14T12:30:00Z".into(),
        signature_hex: None,
    };
    let approved = promote_model_card(
        &validated,
        ModelStage::Approved,
        Some(approval),
        "dr.grace",
        "2026-12-14T12:30:00Z",
    )
    .map_err(rustclinica::Error::Config)?;
    println!(
        "Model '{}' promoted to {} ({} approval(s), {} audit event(s))",
        approved.model_id,
        approved.stage,
        approved.approvals.len(),
        approved.audit_trail.len()
    );
    // ANCHOR_END: registry_governance

    // ANCHOR: provenance
    // Verify deterministic Sentinel hashing and inspect GlassBox monitoring steps.
    let repeat = study.sentinel(baseline.record(), &deployment_csv)?;
    assert_eq!(monitor.report().report_id, repeat.report().report_id);
    assert_eq!(
        monitor.report().results_sha256,
        repeat.report().results_sha256
    );
    let step_ids: Vec<&str> = monitor
        .report()
        .trace
        .steps
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    println!("\nGlassBox steps: {step_ids:?}");
    println!("report_id:      {}", &monitor.report().report_id[..12]);
    println!("results_sha256: {}", &monitor.report().results_sha256[..12]);
    // ANCHOR_END: provenance

    Ok(())
}
