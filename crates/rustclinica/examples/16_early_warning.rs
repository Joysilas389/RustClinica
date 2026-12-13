//! Tutorial 16: early-warning scores and vital-sign trajectories from a ward chart.
//! Run with: cargo run -p rustclinica --example 16_early_warning

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ANCHOR: score
    // One NEWS2 by hand: RR 24, SpO2 93% on oxygen, SBP 105, pulse 115, alert, 38.5 °C.
    let v = rustclinica::longitudinal::Vitals {
        respiratory_rate: Some(24.0),
        spo2: Some(93.0),
        on_oxygen: Some(true),
        systolic_bp: Some(105.0),
        pulse: Some(115.0),
        consciousness: Some(rustclinica::longitudinal::Acvpu::Alert),
        temperature: Some(38.5),
    };
    let n = rustclinica::longitudinal::news2(&v, Spo2Scale::Scale1);
    let next = match n.max_interval_hours(6.0) {
        Some(h) => format!("repeat within {h} h"),
        None => "monitor continuously".into(),
    };
    println!(
        "NEWS2 {} ({} risk, red score: {}); {next}",
        n.total,
        n.risk.map_or("unknown", |r| r.label()),
        n.red_score
    );
    // ANCHOR_END: score

    // ANCHOR: chart
    // A synthetic ward chart: one row per set of observations.
    let study = Study::from_csv(&rustclinica::ward_sample_dataset())?;
    let spec = study
        .early_warning_spec()?
        .expect("patient and time columns");
    println!(
        "patient: {}, time: {}, SpO2 scale: {:?}",
        spec.patient, spec.time, spec.spo2_scale
    );
    let ews = study.early_warning_with(&spec)?;
    let c = ews.cohort();
    println!(
        "{} patients, {} observation sets, {:.0}% complete",
        c.patients,
        c.observations,
        100.0 * c.complete as f64 / c.observations as f64
    );
    println!(
        "reached medium risk {}, high risk {}, positive qSOFA {}",
        c.patients_medium_or_above, c.patients_high, c.patients_qsofa_positive
    );
    println!(
        "next observations on time: {} of {}",
        c.audit.on_time, c.audit.due
    );
    // ANCHOR_END: chart

    // ANCHOR: patient
    // The first patient who was well at admission and later reached high risk.
    let p = ews
        .patients()
        .iter()
        .find(|p| p.first_medium_hours.is_some_and(|h| h > 0.0) && p.first_high_hours.is_some())
        .expect("a deteriorating patient");
    println!(
        "{}: medium at {:.1} h, high at {:.1} h, max NEWS2 {}",
        p.patient,
        p.first_medium_hours.unwrap_or(f64::NAN),
        p.first_high_hours.unwrap_or(f64::NAN),
        p.max_news2
    );
    for t in p.trends.iter().filter(|t| t.name != "SpO2") {
        println!(
            "  {:<16} {:>6.1} → {:>6.1}  ({:+.2}/h over the last 24 h)",
            t.name,
            t.first,
            t.last,
            t.recent_slope_per_hour.unwrap_or(f64::NAN)
        );
    }
    // ANCHOR_END: patient

    // ANCHOR: export
    println!(
        "{}",
        ews.patient_table(TableFormat::Csv)
            .lines()
            .next()
            .unwrap_or("")
    );
    println!("{}", ews.markdown().lines().next().unwrap_or(""));
    // ANCHOR_END: export
    Ok(())
}
