//! Tutorial 15: statistical signal processing of an ECG and a respiration trace.
//! Run with: cargo run -p rustclinica --example 15_signal

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A synthetic two-minute recording at 250 Hz: time_s, ecg_mv, respiration.
    let study = Study::from_csv(&rustclinica::signal_sample_dataset())?;
    let fs = 250.0;

    // ANCHOR: filter
    // Remove 50 Hz mains interference with a band-stop filter, and see what it did.
    let notch = Analysis::filter("ecg_mv", fs, FilterKind::Bandstop, Some(48.0), Some(52.0));
    let stats = study.statistics([notch.into()], Adjustment::None)?;
    let (_, f) = &stats.filters()[0];
    let gain_at = |hz: f64| {
        f.response
            .iter()
            .min_by(|a, b| (a.0 - hz).abs().total_cmp(&(b.0 - hz).abs()))
            .map(|p| p.1)
            .unwrap_or(f64::NAN)
    };
    println!(
        "band-stop 48–52 Hz: gain {:.4} at 10 Hz, {:.2e} at 50 Hz; RMS {:.3} → {:.3} mV",
        gain_at(10.0),
        gain_at(50.0),
        f.rms_raw,
        f.rms_filtered
    );
    // ANCHOR_END: filter

    // ANCHOR: spectrum
    // Welch spectrum of the respiration trace, with a breathing band.
    let mut resp = Analysis::spectrum("respiration", fs);
    resp.segment_seconds = 40.0;
    resp.bands = vec![Band {
        name: "Breathing (6–30/min)".into(),
        low: 0.1,
        high: 0.5,
    }];
    let stats = study.statistics(
        [resp.into(), Analysis::spectrogram("ecg_mv", fs)],
        Adjustment::None,
    )?;
    let (_, s) = &stats.spectra()[0];
    println!(
        "respiration peak {:.3} Hz = {:.1} breaths/min; {:.0}% of power in the breathing band",
        s.peak_hz,
        60.0 * s.peak_hz,
        100.0 * s.bands[0].relative
    );
    let (_, sg) = &stats.spectrograms()[0];
    println!(
        "spectrogram: {} times × {} frequencies",
        sg.times.len(),
        sg.frequencies.len()
    );
    // ANCHOR_END: spectrum

    // ANCHOR: ecg
    let stats = study.statistics([Analysis::ecg("ecg_mv", fs)], Adjustment::None)?;
    let (_, e) = &stats.ecgs()[0];
    let h = &e.hrv;
    println!(
        "{} R peaks; mean HR {:.1} bpm",
        e.peaks.len(),
        h.mean_hr_bpm
    );
    println!(
        "SDNN {:.1} ms, RMSSD {:.1} ms, pNN50 {:.1}%",
        h.sdnn_ms, h.rmssd_ms, h.pnn50
    );
    if let Some(fd) = &h.frequency {
        println!(
            "LF {:.0} ms², HF {:.0} ms² (peak {:.3} Hz), LF/HF {:.2}",
            fd.lf_ms2, fd.hf_ms2, fd.hf_peak_hz, fd.lf_hf
        );
    }
    for seg in &e.rate_segments {
        println!(
            "  {:>5.1}–{:>5.1} s: {:.1} bpm",
            seg.start_s, seg.end_s, seg.mean_hr_bpm
        );
    }
    // ANCHOR_END: ecg

    // ANCHOR: series
    // Any evenly spaced series: here the beat-to-beat heart rate from the ECG.
    let mut csv = String::from("beat,heart_rate\n");
    for (i, (_, nn)) in h.tachogram.iter().enumerate() {
        csv.push_str(&format!("{i},{:.2}\n", 60_000.0 / nn));
    }
    let beats = Study::from_csv(&csv)?;
    let mut cp = Analysis::change_points("heart_rate");
    cp.min_size = 10;
    let stats = beats.statistics(
        [Analysis::autocorrelation("heart_rate", 20), cp.into()],
        Adjustment::None,
    )?;
    let (_, a) = &stats.autocorrelations()[0];
    println!(
        "lag-1 autocorrelation {:.2}; Ljung–Box {}",
        a.acf[1],
        rustclinica::p_text("p", a.ljung_box.p_value)
    );
    let (_, c) = &stats.change_points()[0];
    for s in &c.segments {
        println!(
            "  beats {:>3}–{:>3}: mean {:.1} bpm",
            s.start,
            s.end - 1,
            s.mean
        );
    }
    // ANCHOR_END: series

    // ANCHOR: export
    // The HRV table for a manuscript, and the whole report as Markdown.
    let table = rustclinica::stats::signal_analysis::render_hrv(
        h,
        "Heart rate variability",
        TableFormat::Latex,
    );
    println!("{}", table.lines().nth(1).unwrap_or(""));
    let report = study.statistics([Analysis::ecg("ecg_mv", fs)], Adjustment::None)?;
    println!("{}", report.markdown().lines().next().unwrap_or(""));
    // ANCHOR_END: export
    Ok(())
}
