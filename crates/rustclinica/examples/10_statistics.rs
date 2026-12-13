//! Tutorial 10: describe a cohort and test hypotheses with the Statistical Studio.
//! Run with: cargo run -p rustclinica --example 10_statistics

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ANCHOR: table_one
    let study = Study::from_csv(&rustclinica::sample_dataset())?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?;
    let baseline = study.table_one()?;
    print!("{}", baseline.table_one_markdown().unwrap());
    // ANCHOR_END: table_one

    // ANCHOR: export
    // The same table for a manuscript: LaTeX (booktabs), Word-ready HTML or CSV.
    let latex = baseline.table_one_as(TableFormat::Latex).unwrap();
    assert!(latex.contains("\\toprule"));
    // ANCHOR_END: export

    // ANCHOR: plan
    let stats = study.statistics(
        [
            Analysis::compare("lactate", "outcome"),
            Analysis::compare_with("age", "admission_type", GroupMethod::KruskalWallis),
            Analysis::association("diabetes", "outcome"),
            Analysis::correlation(
                ["age", "creatinine", "lactate"],
                CorrelationMethod::Spearman,
            ),
            Analysis::normality(["lactate", "creatinine"]),
            Analysis::proportion("outcome", "1", 0.10),
        ],
        Adjustment::Holm,
    )?;
    print!("{}", stats.summary());
    // ANCHOR_END: plan

    // ANCHOR: warnings
    for w in stats.warnings() {
        println!("note: {w}");
    }
    // ANCHOR_END: warnings

    // ANCHOR: report
    let report = stats.markdown();
    assert!(report.contains(&stats.report().results_sha256));
    // ANCHOR_END: report

    let lactate = &stats.tests()[0].1;
    assert!(
        lactate.p_value < 0.001,
        "lactate drives the synthetic outcome"
    );
    assert!(lactate.p_adjusted.is_some(), "Holm adjustment applied");
    Ok(())
}
