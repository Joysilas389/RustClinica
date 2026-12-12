//! Tutorial 4: check performance across patient subgroups.
//! Run with: cargo run -p rustclinica --example 04_fairness
use rustclinica::prelude::*;

fn main() -> rustclinica::Result<()> {
    let csv = rustclinica::sample_dataset();
    // ANCHOR: subgroups
    let study = Study::from_csv(&csv)?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?
        .subgroups([
            Subgroup::category("sex"),
            Subgroup::bands("age", [40.0, 65.0, 80.0]),
        ]);
    let experiment = study.run(Model::logistic())?;
    // ANCHOR_END: subgroups

    // ANCHOR: report
    let fairness = experiment.fairness().unwrap();
    for analysis in &fairness.analyses {
        println!("By {}:", analysis.column);
        for g in &analysis.groups {
            println!(
                "  {:<10} n={:<4} AUROC {}  sensitivity {}",
                g.group,
                g.n,
                g.auroc.map_or("–".into(), |a| format!("{a:.3}")),
                g.sensitivity
                    .value
                    .map_or("–".into(), |v| format!("{v:.3}")),
            );
        }
    }
    for (column, gap) in experiment.flagged_gaps() {
        println!(
            "Review {column}: {} differs by {:.3} ({} vs {}), intervals overlap: {:?}",
            gap.metric, gap.gap, gap.lowest_group, gap.highest_group, gap.intervals_overlap
        );
    }
    // ANCHOR_END: report
    Ok(())
}
