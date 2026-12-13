//! Tutorial 11: regression models with odds ratios, rate ratios and diagnostics.
//! Run with: cargo run -p rustclinica --example 11_regression

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let study = Study::from_csv(&rustclinica::sample_dataset())?
        .outcome("outcome", "1")?
        .id_columns(["patient_id"])?;

    // ANCHOR: logistic
    let stats = study.statistics(
        [Analysis::logistic(
            "outcome",
            "1",
            ["age", "sex", "lactate", "creatinine", "admission_type"],
        )],
        Adjustment::None,
    )?;
    let (_, model) = &stats.models()[0];
    for c in &model.coefficients[1..] {
        let or = c.ratio.as_ref().unwrap();
        let (lo, hi) = or.ci.unwrap();
        println!(
            "{:<42} OR {:>6.2} (95% CI {:.2} to {:.2})  p = {:.4}",
            c.name, or.value, lo, hi, c.p_value
        );
    }
    // ANCHOR_END: logistic

    // ANCHOR: fit
    let f = &model.fit;
    println!(
        "n = {}, events = {}, c-statistic {:.3}, McFadden R² {:.3}, Hosmer–Lemeshow p = {:.3}",
        model.n,
        model.events.unwrap(),
        f.c_statistic.unwrap(),
        f.pseudo_r_squared.unwrap(),
        model.diagnostics[0].p_value
    );
    for t in &model.term_tests {
        println!(
            "{:<15} {} = {:.2} on {} df, p = {:.4}",
            t.term, t.statistic_name, t.statistic, t.df, t.p_value
        );
    }
    // ANCHOR_END: fit

    // ANCHOR: reference
    // Choose the reference category and force a numeric code to be a category.
    let mut spec =
        Analysis::regression(Family::Linear, "lactate", ["systolic_bp", "admission_type"]);
    spec.reference
        .insert("admission_type".into(), "emergency".into());
    let linear = study.statistics([spec.into()], Adjustment::None)?;
    let (_, lm) = &linear.models()[0];
    println!(
        "R² = {:.3}; {}",
        lm.fit.r_squared.unwrap(),
        lm.coefficients[2].name
    );
    // ANCHOR_END: reference

    // ANCHOR: export
    let table = rustclinica::stats::regression::render(model, TableFormat::Html);
    assert!(table.starts_with("<table"));
    // ANCHOR_END: export

    assert!(f.c_statistic.unwrap() > 0.7);
    assert_eq!(
        lm.coefficients[2].name,
        "admission_type: elective (vs emergency)"
    );
    Ok(())
}
