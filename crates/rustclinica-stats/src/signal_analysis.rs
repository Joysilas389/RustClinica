//! Signal analyses on dataset columns: the plan-level layer over [`crate::signal`].
//!
//! A signal is a numeric column with one row per sample, in time order, sampled at `fs` Hz.
//! Interior gaps up to 5% of the samples are filled by linear interpolation (and counted);
//! leading and trailing gaps are dropped.

use crate::regression::fmt_num;
use crate::signal::{
    autocorrelation, band_power, butterworth, db, default_penalty, hrv, pelt, periodogram, r_peaks,
    sos_response, sosfilt, sosfiltfilt, spectrogram, welch, ChangeCost, Detrend, FilterKind, Hrv,
    Psd,
};
use crate::table_one::{render_grid, TableFormat};
use crate::tests::TestResult;
use rustclinica_core::{Column, Dataset};
use serde::{Deserialize, Serialize};

type Res<T> = std::result::Result<T, String>;

/// Previews and plots keep at most this many points.
const MAX_POINTS: usize = 3000;
/// Most frequencies returned in a spectrum.
const MAX_PSD: usize = 8193;

/// A signal column, with interior gaps interpolated.
pub fn signal_column(d: &Dataset, col: &str) -> Res<(Vec<f64>, Vec<String>)> {
    let v = match d.column(col).map_err(|e| e.to_string())? {
        Column::Numeric(v) => v,
        Column::Categorical(_) => {
            return Err(format!("'{col}' is categorical; a signal must be numeric"))
        }
    };
    let first = v.iter().position(|x| x.is_some_and(f64::is_finite));
    let last = v.iter().rposition(|x| x.is_some_and(f64::is_finite));
    let (first, last) = match (first, last) {
        (Some(a), Some(b)) => (a, b),
        _ => return Err(format!("'{col}' has no values")),
    };
    let mut notes = Vec::new();
    let trimmed = first + (v.len() - 1 - last);
    if trimmed > 0 {
        notes.push(format!(
            "{trimmed} missing samples at the start or end of '{col}' were dropped."
        ));
    }
    let span = &v[first..=last];
    let gaps = span
        .iter()
        .filter(|x| !x.is_some_and(f64::is_finite))
        .count();
    if gaps as f64 > 0.05 * span.len() as f64 {
        return Err(format!(
            "'{col}' has {gaps} missing samples inside the recording (more than 5%); clean the signal first"
        ));
    }
    let mut out: Vec<f64> = Vec::with_capacity(span.len());
    let mut i = 0;
    while i < span.len() {
        match span[i] {
            Some(x) if x.is_finite() => {
                out.push(x);
                i += 1;
            }
            _ => {
                let j = (i..span.len())
                    .find(|&j| span[j].is_some_and(f64::is_finite))
                    .unwrap_or(span.len() - 1);
                let a = out[out.len() - 1];
                let b = span[j].unwrap_or(a);
                let len = (j - i + 1) as f64;
                for k in i..j {
                    out.push(a + (b - a) * (k - i + 1) as f64 / len);
                }
                i = j;
            }
        }
    }
    if gaps > 0 {
        notes.push(format!(
            "{gaps} missing samples inside '{col}' were filled by linear interpolation."
        ));
    }
    Ok((out, notes))
}

fn check_fs(fs: f64) -> Res<()> {
    if fs > 0.0 && fs.is_finite() {
        Ok(())
    } else {
        Err("the sampling rate fs must be positive (samples per second)".into())
    }
}

/// Keep at most `max` points, preserving extremes: each bucket keeps its minimum and maximum.
pub fn decimate(t: &[f64], y: &[f64], max: usize) -> Vec<(f64, f64)> {
    let n = y.len();
    if n <= max {
        return t.iter().copied().zip(y.iter().copied()).collect();
    }
    let buckets = (max / 2).max(1);
    let mut out = Vec::with_capacity(2 * buckets);
    for b in 0..buckets {
        let lo = b * n / buckets;
        let hi = ((b + 1) * n / buckets).max(lo + 1);
        let (mut imin, mut imax) = (lo, lo);
        for i in lo..hi {
            if y[i] < y[imin] {
                imin = i;
            }
            if y[i] > y[imax] {
                imax = i;
            }
        }
        let (a, c) = if imin <= imax {
            (imin, imax)
        } else {
            (imax, imin)
        };
        out.push((t[a], y[a]));
        if c != a {
            out.push((t[c], y[c]));
        }
    }
    out
}

fn times(n: usize, fs: f64) -> Vec<f64> {
    (0..n).map(|i| i as f64 / fs).collect()
}

fn rms(x: &[f64]) -> f64 {
    let m = x.iter().sum::<f64>() / x.len() as f64;
    (x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn short(v: f64) -> String {
    if !v.is_finite() {
        return fmt_num(v);
    }
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" {
        "0".into()
    } else {
        t.into()
    }
}

fn half() -> f64 {
    0.5
}
fn four() -> f64 {
    4.0
}
fn order_default() -> usize {
    4
}
fn yes() -> bool {
    true
}
fn lags() -> usize {
    40
}

// ---------------------------------------------------------------------------------------
// Filter
// ---------------------------------------------------------------------------------------

/// A Butterworth filter applied to a column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterSpec {
    pub signal: String,
    pub fs: f64,
    pub kind: FilterKind,
    /// Cutoff for low-pass and band-stop/band-pass lower edge (Hz).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low: Option<f64>,
    /// Cutoff for high-pass... see [`FilterSpec::cutoffs`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high: Option<f64>,
    #[serde(default = "order_default")]
    pub order: usize,
    /// Forward–backward (zero phase, effective order doubled) or causal.
    #[serde(default = "yes")]
    pub zero_phase: bool,
}

impl FilterSpec {
    /// The cutoffs in hertz: low-pass uses `high` (pass below it), high-pass uses `low` (pass
    /// above it), band filters use both.
    pub fn cutoffs(&self) -> Res<Vec<f64>> {
        let need = |v: Option<f64>, what: &str| v.ok_or_else(|| format!("give the {what} cutoff"));
        Ok(match self.kind {
            FilterKind::Lowpass => vec![need(self.high, "upper (high)")?],
            FilterKind::Highpass => vec![need(self.low, "lower (low)")?],
            FilterKind::Bandpass | FilterKind::Bandstop => {
                vec![
                    need(self.low, "lower (low)")?,
                    need(self.high, "upper (high)")?,
                ]
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterResult {
    pub signal: String,
    pub fs: f64,
    /// Serialised as `filter_kind`: inside a report the output's own tag is `kind`.
    #[serde(rename = "filter_kind")]
    pub kind: FilterKind,
    pub cutoffs: Vec<f64>,
    pub order: usize,
    pub zero_phase: bool,
    pub n: usize,
    /// Second-order sections `[b0, b1, b2, 1, a1, a2]`.
    pub sections: Vec<[f64; 6]>,
    /// Magnitude response: (frequency Hz, gain).
    pub response: Vec<(f64, f64)>,
    /// The first 10 seconds: (time s, raw, filtered).
    pub preview: Vec<(f64, f64, f64)>,
    pub rms_raw: f64,
    pub rms_filtered: f64,
    pub notes: Vec<String>,
}

// @glassbox:begin filter_signal
/// Design and apply a Butterworth filter to a signal column.
pub fn filter_signal(d: &Dataset, spec: &FilterSpec) -> Res<FilterResult> {
    check_fs(spec.fs)?;
    let (x, mut notes) = signal_column(d, &spec.signal)?;
    let cutoffs = spec.cutoffs()?;
    let sos = butterworth(spec.order, spec.kind, &cutoffs, spec.fs)?;
    let y = if spec.zero_phase {
        sosfiltfilt(&sos, &x)?
    } else {
        sosfilt(&sos, &x, None)
    };
    let nyq = spec.fs / 2.0;
    let freqs: Vec<f64> = (0..=400).map(|i| nyq * i as f64 / 400.0).collect();
    let gain = sos_response(&sos, spec.fs, &freqs);
    // Zero-phase filtering applies the filter twice: the response is squared.
    let response = freqs
        .iter()
        .zip(gain)
        .map(|(f, g)| (*f, if spec.zero_phase { g * g } else { g }))
        .collect();
    let m = ((10.0 * spec.fs) as usize).min(x.len());
    let step = (m / MAX_POINTS).max(1);
    let preview = (0..m)
        .step_by(step)
        .map(|i| (i as f64 / spec.fs, x[i], y[i]))
        .collect();
    notes.push(if spec.zero_phase {
        format!("Zero-phase (forward–backward) filtering: no time shift, effective order {}, response squared.", 2 * spec.order)
    } else {
        "Causal filtering: the output is delayed and the phase is distorted near the cutoff.".into()
    });
    Ok(FilterResult {
        signal: spec.signal.clone(),
        fs: spec.fs,
        kind: spec.kind,
        cutoffs,
        order: spec.order,
        zero_phase: spec.zero_phase,
        n: x.len(),
        sections: sos.sections,
        response,
        preview,
        rms_raw: rms(&x),
        rms_filtered: rms(&y),
        notes,
    })
}
// @glassbox:end filter_signal

// ---------------------------------------------------------------------------------------
// Spectrum
// ---------------------------------------------------------------------------------------

/// PSD estimator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpectrumMethod {
    #[default]
    Welch,
    Periodogram,
}

/// A named frequency band.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub name: String,
    pub low: f64,
    pub high: f64,
}

/// Power spectral density of a column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrumSpec {
    pub signal: String,
    pub fs: f64,
    #[serde(default)]
    pub method: SpectrumMethod,
    /// Welch segment length in seconds (default 4 s).
    #[serde(default = "four")]
    pub segment_seconds: f64,
    /// Overlap between segments, as a fraction (default 0.5).
    #[serde(default = "half")]
    pub overlap: f64,
    #[serde(default)]
    pub detrend: Detrend,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<Band>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BandPower {
    pub name: String,
    pub low: f64,
    pub high: f64,
    pub power: f64,
    /// Share of the total power (0–1).
    pub relative: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrumResult {
    pub signal: String,
    pub fs: f64,
    pub n: usize,
    pub method: SpectrumMethod,
    pub segment: usize,
    pub segments: usize,
    pub resolution_hz: f64,
    pub psd: Psd,
    pub peak_hz: f64,
    pub total_power: f64,
    pub bands: Vec<BandPower>,
    pub notes: Vec<String>,
}

// @glassbox:begin spectrum
/// Power spectral density by Welch's method or the periodogram, with band powers.
pub fn spectrum(d: &Dataset, spec: &SpectrumSpec) -> Res<SpectrumResult> {
    check_fs(spec.fs)?;
    if !(0.0..0.95).contains(&spec.overlap) {
        return Err("the overlap must be at least 0 and below 0.95".into());
    }
    let (x, mut notes) = signal_column(d, &spec.signal)?;
    let (psd, segment, segments) = match spec.method {
        SpectrumMethod::Welch => {
            let seg = ((spec.segment_seconds * spec.fs).round() as usize).clamp(8, x.len());
            let ov = ((seg as f64) * spec.overlap).floor() as usize;
            let count = (x.len() - ov) / (seg - ov);
            (welch(&x, spec.fs, seg, ov, spec.detrend)?, seg, count)
        }
        SpectrumMethod::Periodogram => (periodogram(&x, spec.fs, spec.detrend)?, x.len(), 1),
    };
    let nyq = spec.fs / 2.0;
    let total_power = band_power(&psd, 0.0, nyq + 1e-9);
    let peak_hz = psd
        .frequencies
        .iter()
        .zip(&psd.power)
        .skip(1)
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(f, _)| *f)
        .unwrap_or(f64::NAN);
    let bands = spec
        .bands
        .iter()
        .map(|b| {
            if !(b.low >= 0.0 && b.high > b.low) {
                return Err(format!("band '{}' needs 0 ≤ low < high", b.name));
            }
            let p = band_power(&psd, b.low, b.high.min(nyq));
            Ok(BandPower {
                name: b.name.clone(),
                low: b.low,
                high: b.high,
                power: p,
                relative: if total_power > 0.0 {
                    p / total_power
                } else {
                    f64::NAN
                },
            })
        })
        .collect::<Res<Vec<_>>>()?;
    if spec.method == SpectrumMethod::Periodogram {
        notes.push("The raw periodogram is not a consistent estimator: its variance does not shrink with more data. Prefer Welch's method for inference.".into());
    } else if segments < 4 {
        notes.push(format!("Only {segments} segment(s) averaged: the estimate is noisy. Use shorter segments or a longer recording."));
    }
    // Keep the returned PSD small without losing peaks: above MAX_PSD frequencies, each
    // run of `step` bins is represented by its largest bin (frequency and power).
    let psd = if psd.frequencies.len() > MAX_PSD {
        let step = psd.frequencies.len().div_ceil(MAX_PSD);
        let mut frequencies = Vec::new();
        let mut power = Vec::new();
        for (f, p) in psd.frequencies.chunks(step).zip(psd.power.chunks(step)) {
            let k = (0..p.len())
                .max_by(|&a, &b| p[a].total_cmp(&p[b]))
                .unwrap_or(0);
            frequencies.push(f[k]);
            power.push(p[k]);
        }
        notes.push(format!("The returned spectrum keeps the largest of every {step} frequency bins (peaks preserved); band powers use every bin."));
        Psd { frequencies, power }
    } else {
        psd
    };
    Ok(SpectrumResult {
        signal: spec.signal.clone(),
        fs: spec.fs,
        n: x.len(),
        method: spec.method,
        segment,
        segments,
        resolution_hz: spec.fs / segment as f64,
        psd,
        peak_hz,
        total_power,
        bands,
        notes,
    })
}
// @glassbox:end spectrum

// ---------------------------------------------------------------------------------------
// Spectrogram
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrogramSpec {
    pub signal: String,
    pub fs: f64,
    /// Segment length in seconds (default 2 s).
    #[serde(default = "two")]
    pub segment_seconds: f64,
    #[serde(default = "half")]
    pub overlap: f64,
    /// Highest frequency to keep (default: Nyquist).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_frequency: Option<f64>,
}

fn two() -> f64 {
    2.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrogramResult {
    pub signal: String,
    pub fs: f64,
    pub n: usize,
    pub segment: usize,
    pub times: Vec<f64>,
    pub frequencies: Vec<f64>,
    /// `power_db[t][f]`: 10·log10 of the PSD.
    pub power_db: Vec<Vec<f64>>,
    pub notes: Vec<String>,
}

// @glassbox:begin spectrogram_signal
/// A time–frequency map: Hann-windowed segments, PSD in decibels.
pub fn spectrogram_signal(d: &Dataset, spec: &SpectrogramSpec) -> Res<SpectrogramResult> {
    check_fs(spec.fs)?;
    if !(0.0..0.95).contains(&spec.overlap) {
        return Err("the overlap must be at least 0 and below 0.95".into());
    }
    let (x, mut notes) = signal_column(d, &spec.signal)?;
    let seg = ((spec.segment_seconds * spec.fs).round() as usize).clamp(8, x.len());
    let ov = ((seg as f64) * spec.overlap).floor() as usize;
    let s = spectrogram(&x, spec.fs, seg, ov, Detrend::Constant)?;
    let fmax = spec.max_frequency.unwrap_or(spec.fs / 2.0);
    let keep_f: Vec<usize> = (0..s.frequencies.len())
        .filter(|&i| s.frequencies[i] <= fmax + 1e-9)
        .collect();
    // At most 240 time columns and 160 frequency rows: average neighbours.
    let tstep = s.times.len().div_ceil(240).max(1);
    let fstep = keep_f.len().div_ceil(160).max(1);
    let fidx: Vec<Vec<usize>> = keep_f.chunks(fstep).map(|c| c.to_vec()).collect();
    let times: Vec<f64> = s
        .times
        .chunks(tstep)
        .map(|c| c.iter().sum::<f64>() / c.len() as f64)
        .collect();
    let frequencies: Vec<f64> = fidx
        .iter()
        .map(|c| c.iter().map(|&i| s.frequencies[i]).sum::<f64>() / c.len() as f64)
        .collect();
    let power_db = s
        .power
        .chunks(tstep)
        .map(|rows| {
            fidx.iter()
                .map(|c| {
                    let mut tot = 0.0;
                    for r in rows {
                        for &i in c {
                            tot += r[i];
                        }
                    }
                    db(tot / (rows.len() * c.len()) as f64)
                })
                .collect()
        })
        .collect();
    if tstep > 1 || fstep > 1 {
        notes.push(format!(
            "Averaged over {tstep} segment(s) × {fstep} frequency bin(s) for display."
        ));
    }
    Ok(SpectrogramResult {
        signal: spec.signal.clone(),
        fs: spec.fs,
        n: x.len(),
        segment: seg,
        times,
        frequencies,
        power_db,
        notes,
    })
}
// @glassbox:end spectrogram_signal

// ---------------------------------------------------------------------------------------
// ECG and HRV
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EcgSpec {
    pub signal: String,
    pub fs: f64,
    /// Look for changes in heart rate along the recording (PELT on the NN tachogram).
    #[serde(default = "yes")]
    pub rate_changes: bool,
}

/// A stretch of recording with a stable heart rate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RateSegment {
    pub start_s: f64,
    pub end_s: f64,
    pub mean_hr_bpm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EcgResult {
    pub signal: String,
    pub fs: f64,
    pub n: usize,
    /// R-peak sample indices.
    pub peaks: Vec<usize>,
    pub hrv: Hrv,
    /// The first 10 seconds: (time s, mV).
    pub preview: Vec<(f64, f64)>,
    /// R peaks within the preview: (time s, mV).
    pub preview_peaks: Vec<(f64, f64)>,
    pub rate_segments: Vec<RateSegment>,
    pub notes: Vec<String>,
}

fn rr_from_peaks(peaks: &[usize], fs: f64) -> Vec<f64> {
    peaks
        .windows(2)
        .map(|w| 1000.0 * (w[1] - w[0]) as f64 / fs)
        .collect()
}

fn rate_segments(h: &Hrv) -> Vec<RateSegment> {
    let hr: Vec<f64> = h.tachogram.iter().map(|p| 60_000.0 / p.1).collect();
    if hr.len() < 20 {
        return Vec::new();
    }
    let pen = default_penalty(&hr, ChangeCost::Mean);
    let Ok(bk) = pelt(&hr, ChangeCost::Mean, 10, pen) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut a = 0;
    for &b in &bk {
        let start = if a == 0 { 0.0 } else { h.tachogram[a - 1].0 };
        out.push(RateSegment {
            start_s: start,
            end_s: h.tachogram[b - 1].0,
            mean_hr_bpm: hr[a..b].iter().sum::<f64>() / (b - a) as f64,
        });
        a = b;
    }
    out
}

// @glassbox:begin ecg_analysis
/// R-peak detection, heart rate variability and heart-rate change points from an ECG column.
pub fn ecg_analysis(d: &Dataset, spec: &EcgSpec) -> Res<EcgResult> {
    check_fs(spec.fs)?;
    let (x, mut notes) = signal_column(d, &spec.signal)?;
    let peaks = r_peaks(&x, spec.fs)?;
    let h = hrv(&rr_from_peaks(&peaks, spec.fs))?;
    let m = ((10.0 * spec.fs) as usize).min(x.len());
    let step = (m / MAX_POINTS).max(1);
    let preview: Vec<(f64, f64)> = (0..m)
        .step_by(step)
        .map(|i| (i as f64 / spec.fs, x[i]))
        .collect();
    let preview_peaks = peaks
        .iter()
        .filter(|&&p| p < m)
        .map(|&p| (p as f64 / spec.fs, x[p]))
        .collect();
    let rate_segments = if spec.rate_changes {
        rate_segments(&h)
    } else {
        Vec::new()
    };
    if rate_segments.len() > 1 {
        notes.push(format!(
            "The heart rate changes {} time(s) (PELT on the NN series, BIC-type penalty); HRV over the whole recording mixes these periods.",
            rate_segments.len() - 1
        ));
    }
    notes.push("Automatic detection: review the marked beats before reporting, especially with arrhythmia, pacing or noise.".into());
    Ok(EcgResult {
        signal: spec.signal.clone(),
        fs: spec.fs,
        n: x.len(),
        peaks,
        hrv: h,
        preview,
        preview_peaks,
        rate_segments,
        notes,
    })
}
// @glassbox:end ecg_analysis

/// HRV from a column of RR (or NN) intervals in milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HrvSpec {
    pub rr: String,
}

pub fn hrv_analysis(d: &Dataset, spec: &HrvSpec) -> Res<Hrv> {
    let v = match d.column(&spec.rr).map_err(|e| e.to_string())? {
        Column::Numeric(v) => v,
        Column::Categorical(_) => return Err(format!("'{}' must be numeric (ms)", spec.rr)),
    };
    let rr: Vec<f64> = v.iter().flatten().copied().collect();
    if rr.iter().sum::<f64>() / rr.len().max(1) as f64 <= 5.0 {
        return Err("RR intervals must be in milliseconds".into());
    }
    hrv(&rr)
}

// ---------------------------------------------------------------------------------------
// Autocorrelation and change points
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutocorrelationSpec {
    pub signal: String,
    #[serde(default = "lags")]
    pub max_lag: usize,
    /// Sampling rate, to show lags in seconds (optional).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutocorrelationResult {
    pub signal: String,
    pub n: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs: Option<f64>,
    pub acf: Vec<f64>,
    pub band: Vec<f64>,
    pub ljung_box: TestResult,
    pub notes: Vec<String>,
}

pub fn autocorrelation_signal(
    d: &Dataset,
    spec: &AutocorrelationSpec,
) -> Res<AutocorrelationResult> {
    if let Some(fs) = spec.fs {
        check_fs(fs)?;
    }
    let (x, notes) = signal_column(d, &spec.signal)?;
    let a = autocorrelation(&x, spec.max_lag)?;
    Ok(AutocorrelationResult {
        signal: spec.signal.clone(),
        n: x.len(),
        fs: spec.fs,
        acf: a.acf,
        band: a.band,
        ljung_box: a.ljung_box,
        notes,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangePointSpec {
    pub signal: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs: Option<f64>,
    #[serde(default)]
    pub cost: ChangeCost,
    /// Penalty per change (default: BIC-type, see [`default_penalty`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub penalty: Option<f64>,
    /// Shortest segment in samples (default 5).
    #[serde(default = "min_size")]
    pub min_size: usize,
}

fn min_size() -> usize {
    5
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: usize,
    pub end: usize,
    pub mean: f64,
    pub sd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangePointResult {
    pub signal: String,
    pub n: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs: Option<f64>,
    pub cost: ChangeCost,
    pub penalty: f64,
    /// Sample indices where a new segment starts.
    pub change_points: Vec<usize>,
    pub segments: Vec<Segment>,
    /// The signal for plotting: (time or index, value).
    pub preview: Vec<(f64, f64)>,
    pub notes: Vec<String>,
}

// @glassbox:begin change_points
/// Change points in the mean (or mean and variance) of a column by PELT.
pub fn change_points(d: &Dataset, spec: &ChangePointSpec) -> Res<ChangePointResult> {
    if let Some(fs) = spec.fs {
        check_fs(fs)?;
    }
    let (x, mut notes) = signal_column(d, &spec.signal)?;
    if x.len() > 20_000 {
        return Err(format!(
            "change-point detection is limited to 20,000 samples ('{}' has {}); average or downsample the signal first",
            spec.signal,
            x.len()
        ));
    }
    let penalty = match spec.penalty {
        Some(p) => p,
        None => {
            notes.push("Penalty: BIC-type default (2σ² ln n for the mean, σ from successive differences; 2 ln n for mean and variance).".into());
            default_penalty(&x, spec.cost)
        }
    };
    let bk = pelt(&x, spec.cost, spec.min_size, penalty)?;
    let mut segments = Vec::new();
    let mut a = 0;
    for &b in &bk {
        let s = &x[a..b];
        let m = s.iter().sum::<f64>() / s.len() as f64;
        let sd = if s.len() > 1 {
            (s.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (s.len() - 1) as f64).sqrt()
        } else {
            0.0
        };
        segments.push(Segment {
            start: a,
            end: b,
            mean: m,
            sd,
        });
        a = b;
    }
    let t: Vec<f64> = match spec.fs {
        Some(fs) => times(x.len(), fs),
        None => (0..x.len()).map(|i| i as f64).collect(),
    };
    notes.push("Change points assume independent noise around each segment; autocorrelated signals give too many changes unless the penalty is raised.".into());
    Ok(ChangePointResult {
        signal: spec.signal.clone(),
        n: x.len(),
        fs: spec.fs,
        cost: spec.cost,
        penalty,
        change_points: bk[..bk.len() - 1].to_vec(),
        segments,
        preview: decimate(&t, &x, MAX_POINTS),
        notes,
    })
}
// @glassbox:end change_points

// ---------------------------------------------------------------------------------------
// Reporting
// ---------------------------------------------------------------------------------------

fn kind_name(k: FilterKind) -> &'static str {
    match k {
        FilterKind::Lowpass => "Low-pass",
        FilterKind::Highpass => "High-pass",
        FilterKind::Bandpass => "Band-pass",
        FilterKind::Bandstop => "Band-stop",
    }
}

fn hz(v: &[f64]) -> String {
    v.iter().map(|c| short(*c)).collect::<Vec<_>>().join("–") + " Hz"
}

pub fn filter_markdown(r: &FilterResult) -> String {
    format!(
        "{} Butterworth, order {}, {} on `{}` ({} samples at {} Hz). RMS {} → {}.\n",
        kind_name(r.kind),
        r.order,
        hz(&r.cutoffs),
        r.signal,
        r.n,
        short(r.fs),
        short(r.rms_raw),
        short(r.rms_filtered)
    ) + if r.zero_phase {
        "Zero-phase (forward–backward).\n"
    } else {
        "Causal.\n"
    }
}

pub fn spectrum_markdown(r: &SpectrumResult) -> String {
    let mut out = format!(
        "{} PSD of `{}` ({} samples at {} Hz; segment {} samples, {} averaged; resolution {} Hz). Peak {} Hz; total power {}.\n",
        match r.method {
            SpectrumMethod::Welch => "Welch",
            SpectrumMethod::Periodogram => "Periodogram",
        },
        r.signal,
        r.n,
        short(r.fs),
        r.segment,
        r.segments,
        short(r.resolution_hz),
        short(r.peak_hz),
        fmt_num(r.total_power)
    );
    if !r.bands.is_empty() {
        out.push_str("\n| Band | Range (Hz) | Power | Relative |\n|---|---|---|---|\n");
        for b in &r.bands {
            out.push_str(&format!(
                "| {} | {}–{} | {} | {:.1}% |\n",
                b.name,
                short(b.low),
                short(b.high),
                fmt_num(b.power),
                100.0 * b.relative
            ));
        }
    }
    out
}

fn hrv_rows(h: &Hrv) -> Vec<(String, String)> {
    let mut v = vec![
        ("Beats".to_string(), h.beats.to_string()),
        (
            "NN intervals (excluded)".into(),
            format!("{} ({})", h.nn_intervals, h.excluded),
        ),
        ("Duration (s)".into(), format!("{:.1}", h.duration_s)),
        (
            "Mean heart rate (bpm)".into(),
            format!("{:.1} (SD {:.1})", h.mean_hr_bpm, h.sd_hr_bpm),
        ),
        ("Mean NN (ms)".into(), format!("{:.1}", h.mean_nn_ms)),
        ("SDNN (ms)".into(), format!("{:.1}", h.sdnn_ms)),
        ("RMSSD (ms)".into(), format!("{:.1}", h.rmssd_ms)),
        ("SDSD (ms)".into(), format!("{:.1}", h.sdsd_ms)),
        (
            "pNN50 (%)".into(),
            format!("{:.1} ({} pairs)", h.pnn50, h.nn50),
        ),
    ];
    if let Some(f) = &h.frequency {
        v.push(("VLF power (ms²)".into(), format!("{:.1}", f.vlf_ms2)));
        v.push((
            "LF power (ms²)".into(),
            format!("{:.1} ({:.1} n.u.)", f.lf_ms2, f.lf_nu),
        ));
        v.push((
            "HF power (ms²)".into(),
            format!("{:.1} ({:.1} n.u.)", f.hf_ms2, f.hf_nu),
        ));
        v.push(("LF/HF".into(), format!("{:.2}", f.lf_hf)));
        v.push((
            "LF / HF peak (Hz)".into(),
            format!("{:.3} / {:.3}", f.lf_peak_hz, f.hf_peak_hz),
        ));
    }
    v
}

pub fn hrv_markdown(h: &Hrv) -> String {
    let mut out = "| Measure | Value |\n|---|---|\n".to_string();
    for (k, v) in hrv_rows(h) {
        out.push_str(&format!("| {k} | {v} |\n"));
    }
    out
}

pub fn ecg_markdown(r: &EcgResult) -> String {
    let mut out = format!(
        "{} R peaks in `{}` ({:.1} s at {} Hz).\n\n{}",
        r.peaks.len(),
        r.signal,
        r.n as f64 / r.fs,
        short(r.fs),
        hrv_markdown(&r.hrv)
    );
    if r.rate_segments.len() > 1 {
        out.push_str("\n| Period (s) | Mean heart rate (bpm) |\n|---|---|\n");
        for s in &r.rate_segments {
            out.push_str(&format!(
                "| {:.1}–{:.1} | {:.1} |\n",
                s.start_s, s.end_s, s.mean_hr_bpm
            ));
        }
    }
    out
}

pub fn autocorrelation_markdown(r: &AutocorrelationResult) -> String {
    let t = &r.ljung_box;
    let mut out = format!(
        "Autocorrelation of `{}` ({} samples). Ljung–Box Q = {} (df {}), p {}.\n\n| Lag | r | 95% band |\n|---|---|---|\n",
        r.signal,
        r.n,
        short(t.statistic),
        t.df.unwrap_or(0.0),
        crate::regression::fmt_p(t.p_value)
    );
    for (k, (a, b)) in r.acf.iter().zip(&r.band).enumerate().skip(1).take(10) {
        out.push_str(&format!("| {k} | {a:.3} | ±{b:.3} |\n"));
    }
    out
}

pub fn change_points_markdown(r: &ChangePointResult) -> String {
    let mut out = format!(
        "{} change point(s) in the {} of `{}` (PELT, penalty {}).\n\n| Segment | Samples | Mean | SD |\n|---|---|---|---|\n",
        r.change_points.len(),
        match r.cost {
            ChangeCost::Mean => "mean",
            ChangeCost::MeanVariance => "mean and variance",
        },
        r.signal,
        short(r.penalty)
    );
    for (i, s) in r.segments.iter().enumerate() {
        let range = match r.fs {
            Some(fs) => format!("{:.2}–{:.2} s", s.start as f64 / fs, s.end as f64 / fs),
            None => format!("{}–{}", s.start, s.end - 1),
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            i + 1,
            range,
            short(s.mean),
            short(s.sd)
        ));
    }
    out
}

/// Publication table for a signal result.
pub fn render_hrv(h: &Hrv, caption: &str, format: TableFormat) -> String {
    let head = vec!["Measure".to_string(), "Value".into()];
    let rows: Vec<(bool, Vec<String>)> = hrv_rows(h)
        .into_iter()
        .map(|(k, v)| (false, vec![k, v]))
        .collect();
    render_grid(&head, &rows, &h.notes, caption, format)
}

pub fn render_spectrum(r: &SpectrumResult, format: TableFormat) -> String {
    let head = vec![
        "Band".to_string(),
        "Range (Hz)".into(),
        "Power".into(),
        "Relative (%)".into(),
    ];
    let mut rows: Vec<(bool, Vec<String>)> = r
        .bands
        .iter()
        .map(|b| {
            (
                false,
                vec![
                    b.name.clone(),
                    format!("{}–{}", short(b.low), short(b.high)),
                    fmt_num(b.power),
                    format!("{:.1}", 100.0 * b.relative),
                ],
            )
        })
        .collect();
    rows.push((
        true,
        vec![
            "Total".into(),
            format!("0–{}", short(r.fs / 2.0)),
            fmt_num(r.total_power),
            "100.0".into(),
        ],
    ));
    let notes = vec![format!(
        "Peak frequency {} Hz; resolution {} Hz.",
        short(r.peak_hz),
        short(r.resolution_hz)
    )];
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("Power spectrum of {}", r.signal),
        format,
    )
}

pub fn render_change_points(r: &ChangePointResult, format: TableFormat) -> String {
    let head = vec![
        "Segment".to_string(),
        "Range".into(),
        "Mean".into(),
        "SD".into(),
    ];
    let rows: Vec<(bool, Vec<String>)> = r
        .segments
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let range = match r.fs {
                Some(fs) => format!("{:.2}–{:.2} s", s.start as f64 / fs, s.end as f64 / fs),
                None => format!("{}–{}", s.start, s.end - 1),
            };
            (
                false,
                vec![(i + 1).to_string(), range, short(s.mean), short(s.sd)],
            )
        })
        .collect();
    let notes = vec![format!("PELT, penalty {}.", short(r.penalty))];
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("Change points in {}", r.signal),
        format,
    )
}

pub fn render_filter(r: &FilterResult, format: TableFormat) -> String {
    let head = vec![
        "Section".to_string(),
        "b0".into(),
        "b1".into(),
        "b2".into(),
        "a1".into(),
        "a2".into(),
    ];
    let rows: Vec<(bool, Vec<String>)> = r
        .sections
        .iter()
        .enumerate()
        .map(|(i, s)| {
            (
                false,
                vec![
                    (i + 1).to_string(),
                    format!("{:.6e}", s[0]),
                    format!("{:.6e}", s[1]),
                    format!("{:.6e}", s[2]),
                    format!("{:.6e}", s[4]),
                    format!("{:.6e}", s[5]),
                ],
            )
        })
        .collect();
    let notes = vec![filter_markdown(r).trim().replace('\n', " ")];
    render_grid(
        &head,
        &rows,
        &notes,
        "Filter coefficients (second-order sections)",
        format,
    )
}

pub fn render_autocorrelation(r: &AutocorrelationResult, format: TableFormat) -> String {
    let head = vec!["Lag".to_string(), "r".into(), "95% band".into()];
    let rows: Vec<(bool, Vec<String>)> = r
        .acf
        .iter()
        .zip(&r.band)
        .enumerate()
        .skip(1)
        .map(|(k, (a, b))| {
            (
                false,
                vec![k.to_string(), format!("{a:.3}"), format!("±{b:.3}")],
            )
        })
        .collect();
    let t = &r.ljung_box;
    let notes = vec![format!(
        "Ljung–Box Q = {} (df {}), p {}.",
        short(t.statistic),
        t.df.unwrap_or(0.0),
        crate::regression::fmt_p(t.p_value)
    )];
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("Autocorrelation of {}", r.signal),
        format,
    )
}

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("signal_analysis.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::synthetic_ecg;

    fn ecg_data() -> Dataset {
        let s = synthetic_ecg(250.0, 120.0, (64.0, 82.0), 0.25, 7);
        let n = s.ecg.len();
        let mut ecg: Vec<Option<f64>> = s.ecg.iter().map(|v| Some(*v)).collect();
        ecg[1000] = None; // an interior gap
        Dataset::new(
            vec!["ecg".into(), "resp".into()],
            vec![
                Column::Numeric(ecg),
                Column::Numeric(s.respiration.iter().map(|v| Some(*v)).collect()),
            ],
            (0..n).collect(),
        )
        .unwrap()
    }

    #[test]
    fn analyses_run_on_columns() {
        let d = ecg_data();
        let e = ecg_analysis(
            &d,
            &EcgSpec {
                signal: "ecg".into(),
                fs: 250.0,
                rate_changes: true,
            },
        )
        .unwrap();
        assert!(e
            .notes
            .iter()
            .any(|n| n.contains("filled by linear interpolation")));
        assert_eq!(e.rate_segments.len(), 2, "{:?}", e.rate_segments);
        assert!((e.rate_segments[0].mean_hr_bpm - 64.0).abs() < 3.0);
        assert!((e.rate_segments[1].mean_hr_bpm - 82.0).abs() < 3.0);
        assert!((e.rate_segments[0].end_s - 60.0).abs() < 3.0);
        let f = e.hrv.frequency.as_ref().unwrap();
        assert!((f.hf_peak_hz - 0.25).abs() < 0.03, "{}", f.hf_peak_hz);

        let s = spectrum(
            &d,
            &SpectrumSpec {
                signal: "resp".into(),
                fs: 250.0,
                method: SpectrumMethod::Welch,
                segment_seconds: 20.0,
                overlap: 0.5,
                detrend: Detrend::Constant,
                bands: vec![Band {
                    name: "Breathing".into(),
                    low: 0.1,
                    high: 0.5,
                }],
            },
        )
        .unwrap();
        assert!((s.peak_hz - 0.25).abs() < 0.06, "{}", s.peak_hz);
        assert!(s.bands[0].relative > 0.8);

        let fl = filter_signal(
            &d,
            &FilterSpec {
                signal: "ecg".into(),
                fs: 250.0,
                kind: FilterKind::Bandstop,
                low: Some(48.0),
                high: Some(52.0),
                order: 2,
                zero_phase: true,
            },
        )
        .unwrap();
        let at50 = fl
            .response
            .iter()
            .min_by(|a, b| (a.0 - 50.0).abs().total_cmp(&(b.0 - 50.0).abs()))
            .unwrap();
        assert!(at50.1 < 1e-3 && fl.rms_filtered < fl.rms_raw);

        let sp = spectrogram_signal(
            &d,
            &SpectrogramSpec {
                signal: "ecg".into(),
                fs: 250.0,
                segment_seconds: 2.0,
                overlap: 0.5,
                max_frequency: Some(40.0),
            },
        )
        .unwrap();
        assert!(sp.times.len() <= 240 && sp.frequencies.last().unwrap() <= &40.0);

        let a = autocorrelation_signal(
            &d,
            &AutocorrelationSpec {
                signal: "resp".into(),
                max_lag: 40,
                fs: Some(250.0),
            },
        )
        .unwrap();
        assert!(a.ljung_box.p_value < 1e-10);

        let too_long = ChangePointSpec {
            signal: "ecg".into(),
            fs: Some(250.0),
            cost: ChangeCost::Mean,
            penalty: None,
            min_size: 5,
        };
        assert!(change_points(&d, &too_long).unwrap_err().contains("20,000"));
        let hr: Vec<Option<f64>> = e
            .hrv
            .tachogram
            .iter()
            .map(|p| Some(60_000.0 / p.1))
            .collect();
        let n = hr.len();
        let short_d = Dataset::new(
            vec!["hr".into()],
            vec![Column::Numeric(hr)],
            (0..n).collect(),
        )
        .unwrap();
        let c = change_points(
            &short_d,
            &ChangePointSpec {
                signal: "hr".into(),
                fs: None,
                cost: ChangeCost::Mean,
                penalty: None,
                min_size: 10,
            },
        )
        .unwrap();
        assert_eq!(c.change_points.len(), 1, "{:?}", c.change_points);
        assert!(c.preview.len() <= MAX_POINTS);
        for md in [
            ecg_markdown(&e),
            spectrum_markdown(&s),
            filter_markdown(&fl),
            autocorrelation_markdown(&a),
            change_points_markdown(&c),
        ] {
            assert!(!md.is_empty());
        }
        assert!(render_hrv(&e.hrv, "HRV", TableFormat::Latex).contains("RMSSD"));
        assert!(filter_signal(
            &d,
            &FilterSpec {
                signal: "ecg".into(),
                fs: 250.0,
                kind: FilterKind::Lowpass,
                low: Some(1.0),
                high: None,
                order: 4,
                zero_phase: true
            }
        )
        .is_err());
    }
}
