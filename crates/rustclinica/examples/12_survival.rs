//! Tutorial 12: survival analysis with Kaplan–Meier curves, log-rank tests and Cox models.
//! Run with: cargo run -p rustclinica --example 12_survival

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let study =
        Study::from_csv(&rustclinica::survival_sample_dataset())?.id_columns(["patient_id"])?;

    // ANCHOR: km
    let mut km = Analysis::survival("time_days", "died", Some("follow_up"));
    km.times = vec![365.0, 730.0];
    let stats = study.statistics([km.into()], Adjustment::None)?;
    let (_, s) = &stats.survival()[0];
    for c in &s.curves {
        let one_year = &c.at_times[0];
        println!(
            "{:<9} n = {}, deaths = {}, 1-year survival {:.1}% ({:.1} to {:.1}), median {}",
            c.label,
            c.n,
            c.events,
            100.0 * one_year.survival.unwrap(),
            100.0 * one_year.lower.unwrap(),
            100.0 * one_year.upper.unwrap(),
            c.median
                .map_or("not reached".into(), |m| format!("{m} days"))
        );
    }
    let lr = s.test.as_ref().unwrap();
    println!(
        "{}: χ² = {:.2}, {}",
        lr.test,
        lr.statistic,
        rustclinica::p_text("p", lr.p_value)
    );
    // ANCHOR_END: km

    // ANCHOR: cox
    let cox = CoxSpec {
        time: "time_days".into(),
        event: "died".into(),
        event_level: None,
        predictors: ["age", "lactate", "diabetes", "admission_type", "follow_up"]
            .map(String::from)
            .to_vec(),
        categorical: vec![],
        // Compare enhanced follow-up against standard care.
        reference: [("follow_up".to_string(), "standard".to_string())].into(),
    };
    let stats = study.statistics([cox.into()], Adjustment::None)?;
    let (_, cox) = &stats.cox_models()[0];
    for h in &cox.coefficients {
        println!(
            "{:<42} HR {:>5.2} (95% CI {:.2} to {:.2})  {}",
            h.name,
            h.hazard_ratio,
            h.ci.0,
            h.ci.1,
            rustclinica::p_text("p", h.p_value)
        );
    }
    println!(
        "n = {}, deaths = {}, Harrell's C = {:.3}",
        cox.n,
        cox.events,
        cox.concordance.unwrap()
    );
    // ANCHOR_END: cox

    // ANCHOR: ph
    for t in &cox.ph_tests {
        println!(
            "PH check {:<42} χ² = {:.2}, p = {:.3}",
            t.name, t.statistic, t.p_value
        );
    }
    // ANCHOR_END: ph

    // ANCHOR: export
    let table = rustclinica::stats::survival::render_cox(cox, TableFormat::Latex);
    assert!(table.contains("Hazard ratio"));
    // ANCHOR_END: export

    assert!(lr.p_value < 0.05);
    assert!(cox.concordance.unwrap() > 0.6);
    assert_eq!(
        cox.coefficients[4].name,
        "follow_up: enhanced (vs standard)"
    );
    Ok(())
}
