//! Tutorial 17: signal quality and windowed waveform features from bedside-monitor recordings.
//! Run with: cargo run -p rustclinica --example 17_waveforms

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ANCHOR: layout
    // Four one-minute recordings: ECG, PPG and respiration at 125 Hz, stacked by record_id.
    let study = Study::from_csv(&rustclinica::monitor_sample_dataset())?;
    let spec = study.waveform_spec()?.expect("signals and a sampling rate");
    println!(
        "record: {:?}, fs: {:?} Hz, windows of {} s",
        spec.record, spec.fs, spec.window_seconds
    );
    for c in &spec.channels {
        println!("  {} → {:?}", c.column, c.kind);
    }
    // ANCHOR_END: layout

    // ANCHOR: quality
    let w = study.waveforms_with(&spec)?;
    for r in w.records() {
        println!(
            "{}: {} of {} windows fully acceptable",
            r.record.as_deref().unwrap_or("-"),
            r.acceptable,
            r.windows
        );
    }
    for q in w.quality() {
        let top: Vec<String> = q.reasons.iter().map(|(k, n)| format!("{k} ×{n}")).collect();
        println!(
            "{}: {}/{} acceptable; {}",
            q.column,
            q.acceptable,
            q.windows,
            if top.is_empty() {
                "—".into()
            } else {
                top.join(", ")
            }
        );
    }
    // ANCHOR_END: quality

    // ANCHOR: window
    // Why one window failed, and the features of a clean one.
    let bad = w
        .windows()
        .iter()
        .find(|x| x.record.as_deref() == Some("R03") && x.index == 1)
        .expect("window");
    println!(
        "R03 {}–{} s, ECG: {}",
        bad.start_s,
        bad.end_s,
        bad.channels[0].quality.reasons.join("; ")
    );
    let good = &w.windows()[0];
    println!(
        "R01 0–10 s: heart rate {:.1}/min, pulse rate {:.1}/min, breathing {:.1}/min, kSQI {:.1}",
        w.feature(good, "ecg_mv", "heart_rate_bpm")
            .unwrap_or(f64::NAN),
        w.feature(good, "ppg", "pulse_rate_bpm").unwrap_or(f64::NAN),
        w.feature(good, "respiration", "breathing_rate_bpm")
            .unwrap_or(f64::NAN),
        good.channels[0].quality.kurtosis.unwrap_or(f64::NAN)
    );
    // ANCHOR_END: window

    // ANCHOR: tune
    // Overlapping 30-second windows every 10 seconds, and a stricter flat-line rule.
    let mut long = spec.clone();
    long.window_seconds = 30.0;
    long.step_seconds = Some(10.0);
    long.thresholds.max_flat = 0.02;
    let w30 = study.waveforms_with(&long)?;
    println!(
        "30 s windows every 10 s: {} windows, {} fully acceptable",
        w30.windows().len(),
        w30.windows().iter().filter(|x| x.acceptable).count()
    );
    // ANCHOR_END: tune

    // ANCHOR: export
    let csv = w.feature_csv();
    let header = csv.lines().next().unwrap_or("");
    println!(
        "feature table: {} rows × {} columns",
        csv.lines().count() - 1,
        header.split(',').count()
    );
    println!(
        "{}",
        w.quality_table(TableFormat::Markdown)
            .lines()
            .next()
            .unwrap_or("")
    );
    // ANCHOR_END: export
    Ok(())
}
