//! Tutorial 14: sample size and power for a protocol.
//! Run with: cargo run -p rustclinica --example 14_power

use rustclinica::power::{self, PowerSpecExt};
use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ANCHOR: means
    // Primary outcome: systolic blood pressure at 12 weeks. A 5 mmHg reduction matters
    // clinically; the SD in a previous trial was 12 mmHg.
    let r = power::two_means(-5.0, 12.0)
        .with_power(0.9)
        .with_dropout(0.15)
        .solve()?;
    for g in &r.groups {
        println!("{:<10} {}", g.name, g.n);
    }
    println!(
        "power at these sizes {:.3}; enrol {}",
        r.achieved_power.unwrap(),
        r.n_enrol
    );
    println!("{}", r.statement);
    // ANCHOR_END: means

    // ANCHOR: proportions
    // Secondary outcome: 30-day readmission, 25% with usual care, hoped 15% with the
    // intervention, randomised 2:1 in favour of the intervention.
    let r = power::with_ratio(power::two_proportions(0.25, 0.15), 2.0).solve()?;
    println!(
        "readmission: {} + {} = {} (before rounding {:.1})",
        r.groups[0].n, r.groups[1].n, r.n_total, r.n_exact
    );
    // ANCHOR_END: proportions

    // ANCHOR: survival
    // Time to death or readmission: hazard ratio 0.75, events in 35% and 28% of each arm.
    let r = power::survival(0.75, 0.35, 0.28).solve()?;
    println!(
        "survival: {} participants, {:.0} events",
        r.n_total,
        r.events.unwrap()
    );
    // With only 500 participants, what can we detect?
    let r = power::survival(0.75, 0.35, 0.28).effect_with(500).solve()?;
    println!("detectable hazard ratio with 500: {:.3}", r.effect[0].value);
    let r = power::survival(0.75, 0.35, 0.28).power_with(500).solve()?;
    println!("power for HR 0.75 with 500: {:.3}", r.power);
    // ANCHOR_END: survival

    // ANCHOR: diagnostic
    // A new rapid test: expected AUC 0.80, 3 controls per case; and precision of
    // sensitivity and specificity to ±5% at 20% prevalence.
    let auc = power::with_ratio(power::auc(0.80), 3.0).solve()?;
    let precision = power::diagnostic_precision(0.90, 0.85, 0.20, 0.05).solve()?;
    println!(
        "AUC: {} cases and {} controls; precision: {} participants",
        auc.groups[0].n, auc.groups[1].n, precision.n_total
    );
    // ANCHOR_END: diagnostic

    // ANCHOR: plan
    // All of them in one reproducible report, with GlassBox steps and a results hash.
    let report = power::plan(vec![
        power::two_means(-5.0, 12.0)
            .with_power(0.9)
            .with_dropout(0.15),
        power::with_ratio(power::two_proportions(0.25, 0.15), 2.0),
        power::survival(0.75, 0.35, 0.28),
        power::diagnostic_precision(0.90, 0.85, 0.20, 0.05),
    ]);
    println!("results {}", &report.results_sha256[..16]);
    let table = power::render_power(&report.results[0].result, TableFormat::Latex);
    println!("{}", table.lines().next().unwrap_or(""));
    // ANCHOR_END: plan
    Ok(())
}
