//! Signal quality indices and windowed waveform features.
//!
//! A recording (one or more physiological waveforms sampled at a fixed rate, optionally several
//! recordings stacked with a record column) is cut into fixed windows. Each window of each
//! channel gets signal quality indices (SQIs), a verdict on whether it is fit to analyse with the
//! reasons when it is not, and a set of features. The features form a table with one row per
//! window that can be used to build models; the quality columns let the model builder drop or
//! down-weight poor windows instead of learning from artefacts.
//!
//! Quality rules follow the published SQIs: kurtosis (kSQI), the QRS power ratio (pSQI) and the
//! baseline power ratio (basSQI) of Li, Mark and Clifford (2008); heart-rate feasibility rules of
//! Orphanidou et al. (2015); and, for every signal, missing, flat-line and clipped samples.
//! Thresholds are parameters with documented defaults; they were derived on adult recordings and
//! should be checked on the data at hand.

use rustclinica_core::{Column, Dataset};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_stats::signal::{band_power, hann, hrv, r_peaks, welch, Detrend, Psd};
use rustclinica_stats::signal_analysis::decimate;
use rustclinica_stats::table_one::{render_grid, TableFormat};
use serde::{Deserialize, Serialize};

type Res<T> = std::result::Result<T, String>;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("waveform.rs");

/// Points kept per record and channel in the preview traces.
const PREVIEW_POINTS: usize = 1200;

/// What a channel records. The kind chooses the quality rules and the kind-specific features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    /// Electrocardiogram (any single lead).
    Ecg,
    /// Photoplethysmogram (pulse oximeter waveform).
    Ppg,
    /// Respiration (impedance, belt or airflow).
    Respiration,
    /// Any other waveform: generic quality rules and features only.
    Other,
}

impl SignalKind {
    /// The physiological band (Hz) used for spectral purity and rate estimates.
    pub fn band(self) -> Option<(f64, f64)> {
        match self {
            SignalKind::Ecg => None,
            SignalKind::Ppg => Some((0.5, 4.0)),
            SignalKind::Respiration => Some((0.1, 1.0)),
            SignalKind::Other => None,
        }
    }
    fn from_name(name: &str) -> SignalKind {
        let l = name.to_lowercase();
        if l.contains("ecg") || l.contains("ekg") || l.starts_with("lead") {
            SignalKind::Ecg
        } else if l.contains("ppg") || l.contains("pleth") {
            SignalKind::Ppg
        } else if l.contains("resp") || l.contains("breath") || l.contains("impedance") {
            SignalKind::Respiration
        } else {
            SignalKind::Other
        }
    }
}

/// One waveform column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub column: String,
    pub kind: SignalKind,
}

fn d_max_missing() -> f64 {
    0.1
}
fn d_flat_seconds() -> f64 {
    0.2
}
fn d_max_flat() -> f64 {
    0.05
}
fn d_max_clipped() -> f64 {
    0.01
}
fn d_ecg_min_kurtosis() -> f64 {
    5.0
}
fn d_ecg_psqi() -> (f64, f64) {
    (0.5, 0.8)
}
fn d_ecg_min_bassqi() -> f64 {
    0.95
}
fn d_ecg_hr() -> (f64, f64) {
    (40.0, 180.0)
}
fn d_ecg_max_rr_s() -> f64 {
    3.0
}
fn d_ecg_max_rr_ratio() -> f64 {
    2.2
}
fn d_min_purity() -> f64 {
    0.5
}

/// Quality rules. A window fails if any rule for its kind fails.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityThresholds {
    /// Most missing samples, as a fraction of the window.
    #[serde(default = "d_max_missing")]
    pub max_missing: f64,
    /// Shortest run of identical samples counted as flat, seconds.
    #[serde(default = "d_flat_seconds")]
    pub flat_seconds: f64,
    /// Most flat samples, as a fraction of the window (lead off, sensor detached).
    #[serde(default = "d_max_flat")]
    pub max_flat: f64,
    /// Most flat samples at the window's minimum or maximum (saturation), as a fraction.
    #[serde(default = "d_max_clipped")]
    pub max_clipped: f64,
    /// ECG: least kurtosis (kSQI; Li et al. 2008: above 5).
    #[serde(default = "d_ecg_min_kurtosis")]
    pub ecg_min_kurtosis: f64,
    /// ECG: range of the QRS power ratio P(5–15 Hz) / P(5–40 Hz) (pSQI; Li et al. 2008).
    #[serde(default = "d_ecg_psqi")]
    pub ecg_psqi: (f64, f64),
    /// ECG: least baseline power ratio P(1–40 Hz) / P(0–40 Hz) (basSQI).
    #[serde(default = "d_ecg_min_bassqi")]
    pub ecg_min_bassqi: f64,
    /// ECG: plausible heart rate, beats per minute (Orphanidou et al. 2015: 40–180).
    #[serde(default = "d_ecg_hr")]
    pub ecg_heart_rate: (f64, f64),
    /// ECG: longest plausible RR interval, seconds (Orphanidou et al. 2015: 3).
    #[serde(default = "d_ecg_max_rr_s")]
    pub ecg_max_rr_s: f64,
    /// ECG: largest ratio of the longest to the shortest RR interval (Orphanidou: 2.2).
    #[serde(default = "d_ecg_max_rr_ratio")]
    pub ecg_max_rr_ratio: f64,
    /// PPG and respiration: least fraction of power in the physiological band.
    #[serde(default = "d_min_purity")]
    pub min_band_purity: f64,
}

impl Default for QualityThresholds {
    fn default() -> Self {
        QualityThresholds {
            max_missing: d_max_missing(),
            flat_seconds: d_flat_seconds(),
            max_flat: d_max_flat(),
            max_clipped: d_max_clipped(),
            ecg_min_kurtosis: d_ecg_min_kurtosis(),
            ecg_psqi: d_ecg_psqi(),
            ecg_min_bassqi: d_ecg_min_bassqi(),
            ecg_heart_rate: d_ecg_hr(),
            ecg_max_rr_s: d_ecg_max_rr_s(),
            ecg_max_rr_ratio: d_ecg_max_rr_ratio(),
            min_band_purity: d_min_purity(),
        }
    }
}

fn d_window() -> f64 {
    10.0
}
fn d_segment() -> f64 {
    4.0
}

/// What to analyse and how.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveformSpec {
    /// Column naming the recording (patient, monitoring session); absent for one recording.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// Time column in seconds; used to find the sampling rate when `fs` is not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// Sampling rate, Hz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs: Option<f64>,
    pub channels: Vec<Channel>,
    /// Window length, seconds.
    #[serde(default = "d_window")]
    pub window_seconds: f64,
    /// Step between window starts, seconds; the window length when absent (no overlap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_seconds: Option<f64>,
    /// Welch segment length for spectral features, seconds (shortened to the window).
    #[serde(default = "d_segment")]
    pub psd_segment_seconds: f64,
    #[serde(default)]
    pub thresholds: QualityThresholds,
}

impl WaveformSpec {
    /// Guess the layout from column names: a time column, a record column (categorical, or named
    /// like an identifier) and every other numeric column as a channel, its kind from its name.
    pub fn detect(d: &Dataset) -> Option<WaveformSpec> {
        let names = d.names();
        let time = names
            .iter()
            .find(|n| {
                let l = n.to_lowercase();
                (l == "t" || l.starts_with("time") || l == "seconds" || l == "sec")
                    && matches!(d.column(n), Ok(Column::Numeric(_)))
            })
            .cloned();
        let record = names
            .iter()
            .find(|n| {
                let l = n.to_lowercase();
                Some(*n) != time.as_ref()
                    && (matches!(d.column(n), Ok(Column::Categorical(_)))
                        || l.contains("record")
                        || l.contains("patient")
                        || l.contains("subject")
                        || l.ends_with("_id")
                        || l == "id")
            })
            .cloned();
        let channels: Vec<Channel> = names
            .iter()
            .filter(|n| {
                Some(*n) != time.as_ref()
                    && Some(*n) != record.as_ref()
                    && matches!(d.column(n), Ok(Column::Numeric(_)))
            })
            .map(|n| Channel {
                column: n.clone(),
                kind: SignalKind::from_name(n),
            })
            .collect();
        if channels.is_empty() {
            return None;
        }
        let mut spec = WaveformSpec {
            record,
            time,
            fs: None,
            channels,
            window_seconds: d_window(),
            step_seconds: None,
            psd_segment_seconds: d_segment(),
            thresholds: QualityThresholds::default(),
        };
        spec.fs = infer_fs(d, &spec).ok();
        spec.fs?;
        Some(spec)
    }
}

/// Signal quality indices of one window of one channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quality {
    /// Missing samples, fraction of the window.
    pub missing: f64,
    /// Samples in flat runs (identical values lasting at least `flat_seconds`) that are not
    /// saturation, fraction; a constant window is entirely flat.
    pub flat: f64,
    /// Samples in repeated runs of identical values at the window's minimum or maximum
    /// (saturation), fraction.
    pub clipped: f64,
    /// Kurtosis (Pearson, 3 for a normal distribution): kSQI.
    pub kurtosis: Option<f64>,
    /// Skewness: sSQI.
    pub skewness: Option<f64>,
    /// ECG: P(5–15 Hz) / P(5–40 Hz).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub psqi: Option<f64>,
    /// ECG: P(1–40 Hz) / P(0–40 Hz).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bassqi: Option<f64>,
    /// PPG and respiration: fraction of power in the physiological band.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purity: Option<f64>,
    pub acceptable: bool,
    /// Why the window is not acceptable (empty when it is).
    pub reasons: Vec<String>,
}

/// One window of one channel: quality and features (in the order of the channel's
/// `features`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowChannel {
    pub quality: Quality,
    pub values: Vec<Option<f64>>,
}

/// One window across all channels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// Window number within its record, from 0.
    pub index: usize,
    pub start_s: f64,
    pub end_s: f64,
    /// Every channel acceptable.
    pub acceptable: bool,
    /// One per channel, in the spec's order.
    pub channels: Vec<WindowChannel>,
}

/// A channel and the names of its features.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelInfo {
    pub column: String,
    pub kind: SignalKind,
    pub features: Vec<String>,
}

/// Windows and acceptable windows of one channel, with how often each rule failed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelSummary {
    pub column: String,
    pub windows: usize,
    pub acceptable: usize,
    pub reasons: Vec<(String, usize)>,
}

/// One recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    pub samples: usize,
    pub duration_s: f64,
    pub windows: usize,
    /// Windows where every channel is acceptable.
    pub acceptable: usize,
}

/// A decimated trace of one channel of one recording, for plotting (min and max of each
/// bucket, so spikes and flat lines stay visible).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    pub column: String,
    pub points: Vec<(f64, f64)>,
}

/// The analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveformResult {
    pub spec: WaveformSpec,
    /// Sampling rate used, Hz.
    pub fs: f64,
    pub channels: Vec<ChannelInfo>,
    pub records: Vec<RecordSummary>,
    pub summary: Vec<ChannelSummary>,
    pub windows: Vec<WindowRow>,
    pub previews: Vec<Preview>,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------------------------------
// Features of one window
// ---------------------------------------------------------------------------------------

fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}

/// Population variance (ddof 0).
fn var0(x: &[f64]) -> f64 {
    let m = mean(x);
    x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / x.len() as f64
}

/// Percentile with linear interpolation between order statistics (`numpy.percentile`).
pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    let h = (sorted.len() - 1) as f64 * p / 100.0;
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo])
}

/// Skewness and Pearson kurtosis, both biased (`scipy.stats.skew`, `kurtosis(fisher=False)`).
/// `None` for a constant window.
pub fn moments(x: &[f64]) -> (Option<f64>, Option<f64>) {
    let m = mean(x);
    let n = x.len() as f64;
    let (mut m2, mut m3, mut m4) = (0.0, 0.0, 0.0);
    for v in x {
        let d = v - m;
        m2 += d * d;
        m3 += d * d * d;
        m4 += d * d * d * d;
    }
    let (m2, m3, m4) = (m2 / n, m3 / n, m4 / n);
    if m2 <= 1e-300 * (1.0 + m * m) {
        return (None, None);
    }
    (Some(m3 / m2.powf(1.5)), Some(m4 / (m2 * m2)))
}

/// Hjorth mobility and complexity (Hjorth 1970), from population variances of the signal and
/// its first and second differences.
pub fn hjorth(x: &[f64]) -> (Option<f64>, Option<f64>) {
    if x.len() < 3 {
        return (None, None);
    }
    let dx: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
    let ddx: Vec<f64> = dx.windows(2).map(|w| w[1] - w[0]).collect();
    let (v0, v1, v2) = (var0(x), var0(&dx), var0(&ddx));
    if v0 <= 0.0 || v1 <= 0.0 {
        return (None, None);
    }
    let mob = (v1 / v0).sqrt();
    (Some(mob), Some((v2 / v1).sqrt() / mob))
}

/// Flat and clipped fractions. Runs of identical values lasting at least `min_run` samples are
/// clipped (saturated) when two or more of them sit at the window's minimum, or at its maximum;
/// every other run is flat, and a constant window is entirely flat.
pub fn flat_runs(x: &[f64], min_run: usize) -> (f64, f64) {
    let n = x.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    let (lo, hi) = x
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    let tol = 1e-12 * (hi - lo).abs().max(lo.abs()).max(hi.abs()).max(1e-300);
    // Runs as (length, -1 at the minimum, 1 at the maximum, 0 in between).
    let mut runs: Vec<(usize, i8)> = Vec::new();
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && (x[j] - x[i]).abs() <= tol {
            j += 1;
        }
        if j - i >= min_run.max(2) {
            let side = if (hi - lo).abs() <= tol {
                0
            } else if (x[i] - lo).abs() <= tol {
                -1
            } else if (x[i] - hi).abs() <= tol {
                1
            } else {
                0
            };
            runs.push((j - i, side));
        }
        i = j;
    }
    // Saturation recurs: count runs at an extreme as clipped only when that extreme is reached
    // by two or more runs. A single long run (a detached sensor) is a flat line.
    let at = |s: i8| runs.iter().filter(|r| r.1 == s).count();
    let (n_lo, n_hi) = (at(-1), at(1));
    let (mut flat, mut clipped) = (0usize, 0usize);
    for (len, side) in runs {
        if (side == -1 && n_lo >= 2) || (side == 1 && n_hi >= 2) {
            clipped += len;
        } else {
            flat += len;
        }
    }
    (flat as f64 / n as f64, clipped as f64 / n as f64)
}

/// Frequency of the largest PSD bin within `[lo, hi]` Hz, refined by fitting a parabola through
/// it and its neighbours. `None` when the band holds no bin.
pub fn peak_frequency(psd: &Psd, lo: f64, hi: f64) -> Option<f64> {
    let f = &psd.frequencies;
    let p = &psd.power;
    let k = (0..f.len())
        .filter(|&i| f[i] >= lo && f[i] <= hi)
        .max_by(|&a, &b| p[a].total_cmp(&p[b]))?;
    if k == 0 || k + 1 >= f.len() {
        return Some(f[k]);
    }
    let (a, b, c) = (p[k - 1], p[k], p[k + 1]);
    let den = a - 2.0 * b + c;
    let off = if den.abs() > 0.0 {
        (0.5 * (a - c) / den).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    Some(f[k] + off * (f[1] - f[0]))
}

/// Grid step for rate estimates, Hz (0.3 per minute).
pub const RATE_GRID_HZ: f64 = 0.005;

/// The frequency of the largest peak within `[lo, hi]` Hz of a finely sampled spectrum: the
/// window is mean-centred, Hann-tapered and its power evaluated every [`RATE_GRID_HZ`] (as a
/// zero-padded periodogram would), then refined by a parabola through the peak and its
/// neighbours. Finer than the Welch bins, which are 0.25 Hz wide for 4-second segments.
pub fn band_peak_hz(x: &[f64], fs: f64, lo: f64, hi: f64) -> Option<f64> {
    let hi = hi.min(fs / 2.0);
    if x.len() < 4 || hi <= lo {
        return None;
    }
    let m = mean(x);
    let w = hann(x.len());
    let xw: Vec<f64> = x.iter().zip(&w).map(|(v, w)| (v - m) * w).collect();
    let k = ((hi - lo) / RATE_GRID_HZ).floor() as usize + 1;
    let power: Vec<f64> = (0..k)
        .map(|j| {
            let f = lo + j as f64 * RATE_GRID_HZ;
            let (mut re, mut im) = (0.0, 0.0);
            let step = 2.0 * std::f64::consts::PI * f / fs;
            for (i, v) in xw.iter().enumerate() {
                let a = step * i as f64;
                re += v * a.cos();
                im -= v * a.sin();
            }
            re * re + im * im
        })
        .collect();
    let j = (0..k).max_by(|&a, &b| power[a].total_cmp(&power[b]))?;
    if power[j] <= 0.0 {
        return None;
    }
    let mut f = lo + j as f64 * RATE_GRID_HZ;
    if j > 0 && j + 1 < k {
        let (a, b, c) = (power[j - 1], power[j], power[j + 1]);
        let den = a - 2.0 * b + c;
        if den.abs() > 0.0 {
            f += (0.5 * (a - c) / den).clamp(-0.5, 0.5) * RATE_GRID_HZ;
        }
    }
    Some(f)
}

/// Normalised spectral entropy over the bins above 0 Hz: Shannon entropy of the PSD as a
/// distribution, divided by the log of the number of bins (0 = one tone, 1 = white noise).
pub fn spectral_entropy(psd: &Psd) -> Option<f64> {
    let p: Vec<f64> = psd.power.iter().skip(1).copied().collect();
    let total: f64 = p.iter().sum();
    if p.len() < 2 || total <= 0.0 {
        return None;
    }
    let h: f64 = p
        .iter()
        .filter(|v| **v > 0.0)
        .map(|v| {
            let q = v / total;
            -q * q.ln()
        })
        .sum();
    Some(h / (p.len() as f64).ln())
}

/// Spectral edge frequency: the lowest bin frequency at which the cumulative power (bins above
/// 0 Hz) reaches `fraction` of the total.
pub fn spectral_edge(psd: &Psd, fraction: f64) -> Option<f64> {
    let total: f64 = psd.power.iter().skip(1).sum();
    if total <= 0.0 {
        return None;
    }
    let mut c = 0.0;
    for (f, p) in psd.frequencies.iter().zip(&psd.power).skip(1) {
        c += p;
        if c >= fraction * total {
            return Some(*f);
        }
    }
    psd.frequencies.last().copied()
}

fn ratio(a: f64, b: f64) -> Option<f64> {
    (b > 0.0 && a.is_finite()).then(|| a / b)
}

fn generic_features() -> Vec<&'static str> {
    vec![
        "mean",
        "sd",
        "min",
        "max",
        "rms",
        "iqr",
        "line_length_per_s",
        "zero_crossings_per_s",
        "hjorth_mobility",
        "hjorth_complexity",
        "dominant_hz",
        "spectral_entropy",
        "edge_95_hz",
    ]
}

fn kind_features(kind: SignalKind) -> Vec<&'static str> {
    match kind {
        SignalKind::Ecg => vec!["beats", "heart_rate_bpm", "sdnn_ms", "rmssd_ms"],
        SignalKind::Ppg => vec!["pulse_rate_bpm"],
        SignalKind::Respiration => vec!["breathing_rate_bpm"],
        SignalKind::Other => vec![],
    }
}

/// Feature names for a channel kind, in output order.
pub fn feature_names(kind: SignalKind) -> Vec<String> {
    generic_features()
        .into_iter()
        .chain(kind_features(kind))
        .map(String::from)
        .collect()
}

fn window_psd(x: &[f64], fs: f64, segment_s: f64) -> Option<Psd> {
    let nper = ((segment_s * fs).round() as usize).clamp(8, x.len().max(8));
    welch(x, fs, nper, nper / 2, Detrend::Constant).ok()
}

/// Everything computed from one window of one channel.
struct WindowCalc {
    quality: Quality,
    values: Vec<Option<f64>>,
}

// @glassbox:begin window_quality
/// Signal quality indices of one window and whether it passes the rules for its kind.
/// `raw` holds the window as read (missing samples as `None`); `x` the same window with gaps
/// filled; `beats` the R peaks in the window for an ECG (sample indices).
fn window_quality(
    raw: &[Option<f64>],
    x: &[f64],
    fs: f64,
    kind: SignalKind,
    psd: Option<&Psd>,
    beats: &Option<Vec<usize>>,
    t: &QualityThresholds,
) -> Quality {
    let n = raw.len() as f64;
    let missing = raw
        .iter()
        .filter(|v| !v.is_some_and(f64::is_finite))
        .count() as f64
        / n;
    let min_run = (t.flat_seconds * fs).round() as usize;
    let (flat, clipped) = flat_runs(x, min_run);
    let (skewness, kurtosis) = moments(x);
    let mut q = Quality {
        missing,
        flat,
        clipped,
        kurtosis,
        skewness,
        psqi: None,
        bassqi: None,
        purity: None,
        acceptable: true,
        reasons: Vec::new(),
    };
    if missing > t.max_missing {
        q.reasons
            .push(format!("missing {:.0}% of samples", 100.0 * missing));
    }
    if flat > t.max_flat {
        q.reasons.push(format!(
            "flat line for {:.0}% of the window (lead or sensor off?)",
            100.0 * flat
        ));
    }
    if clipped > t.max_clipped {
        q.reasons.push(format!(
            "clipped (saturated) for {:.0}% of the window",
            100.0 * clipped
        ));
    }
    let nyq = fs / 2.0;
    match kind {
        SignalKind::Ecg => {
            if let Some(p) = psd {
                let top = 40.0f64.min(nyq);
                q.psqi = ratio(band_power(p, 5.0, 15.0), band_power(p, 5.0, top));
                q.bassqi = ratio(band_power(p, 1.0, top), band_power(p, 0.0, top));
            }
            match kurtosis {
                Some(k) if k >= t.ecg_min_kurtosis => {}
                Some(k) => q.reasons.push(format!(
                    "kurtosis {k:.1} below {} (no clear QRS complexes)",
                    t.ecg_min_kurtosis
                )),
                None => q.reasons.push("constant signal".into()),
            }
            if let Some(ps) = q.psqi {
                if ps < t.ecg_psqi.0 || ps > t.ecg_psqi.1 {
                    q.reasons.push(format!(
                        "QRS power ratio (pSQI) {ps:.2} outside {}–{}",
                        t.ecg_psqi.0, t.ecg_psqi.1
                    ));
                }
            }
            if let Some(b) = q.bassqi {
                if b < t.ecg_min_bassqi {
                    q.reasons.push(format!(
                        "baseline power ratio (basSQI) {b:.2} below {} (baseline wander or motion)",
                        t.ecg_min_bassqi
                    ));
                }
            }
            match beats {
                Some(b) if b.len() >= 2 => {
                    let rr: Vec<f64> = b.windows(2).map(|w| (w[1] - w[0]) as f64 / fs).collect();
                    let hr = 60.0 / mean(&rr);
                    let (mn, mx) = rr
                        .iter()
                        .fold((f64::MAX, f64::MIN), |(a, c), &v| (a.min(v), c.max(v)));
                    if hr < t.ecg_heart_rate.0 || hr > t.ecg_heart_rate.1 {
                        q.reasons.push(format!(
                            "heart rate {hr:.0}/min outside {}–{}",
                            t.ecg_heart_rate.0, t.ecg_heart_rate.1
                        ));
                    }
                    if mx > t.ecg_max_rr_s {
                        q.reasons
                            .push(format!("RR interval of {mx:.1} s (beats missed?)"));
                    }
                    if mx / mn > t.ecg_max_rr_ratio {
                        q.reasons.push(format!(
                            "longest RR {:.1}× the shortest (above {})",
                            mx / mn,
                            t.ecg_max_rr_ratio
                        ));
                    }
                }
                _ => q.reasons.push("fewer than two beats detected".into()),
            }
        }
        SignalKind::Ppg | SignalKind::Respiration => {
            if let (Some(p), Some((lo, hi))) = (psd, kind.band()) {
                let top = (3.0 * hi).min(nyq);
                q.purity = ratio(band_power(p, lo, hi.min(nyq)), band_power(p, 0.0, top));
                if let Some(u) = q.purity {
                    if u < t.min_band_purity {
                        q.reasons.push(format!(
                            "only {:.0}% of power in the {lo}–{hi} Hz band (motion or noise)",
                            100.0 * u
                        ));
                    }
                }
            }
        }
        SignalKind::Other => {}
    }
    q.acceptable = q.reasons.is_empty();
    q
}
// @glassbox:end window_quality

// @glassbox:begin window_features
/// Features of one window (see [`feature_names`] for the order).
fn window_features(
    x: &[f64],
    fs: f64,
    kind: SignalKind,
    psd: Option<&Psd>,
    beats: &Option<Vec<usize>>,
) -> Vec<Option<f64>> {
    let n = x.len();
    let dur = n as f64 / fs;
    let m = mean(x);
    let sd = (x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (n as f64 - 1.0)).sqrt();
    let mut sorted = x.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rms = (x.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
    let iqr = percentile(&sorted, 75.0) - percentile(&sorted, 25.0);
    let line = x.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / dur;
    let zc = x
        .windows(2)
        .filter(|w| (w[0] - m) * (w[1] - m) < 0.0)
        .count() as f64
        / dur;
    let (mob, cplx) = hjorth(x);
    let mut out = vec![
        Some(m),
        Some(sd),
        Some(sorted[0]),
        Some(sorted[n - 1]),
        Some(rms),
        Some(iqr),
        Some(line),
        Some(zc),
        mob,
        cplx,
        psd.and_then(|p| peak_frequency(p, p.frequencies.get(1).copied().unwrap_or(0.0), f64::MAX)),
        psd.and_then(spectral_entropy),
        psd.and_then(|p| spectral_edge(p, 0.95)),
    ];
    match kind {
        SignalKind::Ecg => {
            let b = beats.as_deref().unwrap_or(&[]);
            let rr: Vec<f64> = b
                .windows(2)
                .map(|w| 1000.0 * (w[1] - w[0]) as f64 / fs)
                .collect();
            out.push(Some(b.len() as f64));
            out.push((!rr.is_empty()).then(|| 60000.0 / mean(&rr)));
            let h = hrv(&rr).ok();
            out.push(h.as_ref().map(|h| h.sdnn_ms));
            out.push(h.as_ref().map(|h| h.rmssd_ms));
        }
        SignalKind::Ppg | SignalKind::Respiration => {
            let (lo, hi) = kind.band().unwrap_or((0.0, fs / 2.0));
            out.push(band_peak_hz(x, fs, lo, hi).map(|f| 60.0 * f));
        }
        SignalKind::Other => {}
    }
    out.iter().map(|v| v.filter(|x| x.is_finite())).collect()
}
// @glassbox:end window_features

fn analyse_window(
    raw: &[Option<f64>],
    fs: f64,
    kind: SignalKind,
    spec: &WaveformSpec,
) -> WindowCalc {
    let names = feature_names(kind);
    let missing = raw
        .iter()
        .filter(|v| !v.is_some_and(f64::is_finite))
        .count();
    if missing as f64 > spec.thresholds.max_missing * raw.len() as f64 || missing + 3 > raw.len() {
        let x: Vec<f64> = raw.iter().map(|v| v.unwrap_or(0.0)).collect();
        let mut q = window_quality(
            raw,
            &x,
            fs,
            SignalKind::Other,
            None,
            &None,
            &spec.thresholds,
        );
        q.kurtosis = None;
        q.skewness = None;
        q.flat = 0.0;
        q.clipped = 0.0;
        q.reasons.retain(|r| r.starts_with("missing"));
        q.acceptable = false;
        return WindowCalc {
            quality: q,
            values: vec![None; names.len()],
        };
    }
    let x = fill_gaps(raw);
    let psd = window_psd(&x, fs, spec.psd_segment_seconds);
    let beats = (kind == SignalKind::Ecg)
        .then(|| r_peaks(&x, fs).ok())
        .flatten();
    let quality = window_quality(raw, &x, fs, kind, psd.as_ref(), &beats, &spec.thresholds);
    let values = window_features(&x, fs, kind, psd.as_ref(), &beats);
    WindowCalc { quality, values }
}

/// Fill missing samples by linear interpolation; missing samples at either end take the
/// nearest value.
fn fill_gaps(raw: &[Option<f64>]) -> Vec<f64> {
    let ok: Vec<usize> = (0..raw.len())
        .filter(|&i| raw[i].is_some_and(f64::is_finite))
        .collect();
    let mut out = vec![0.0; raw.len()];
    if ok.is_empty() {
        return out;
    }
    let mut k = 0;
    for (i, o) in out.iter_mut().enumerate() {
        while k + 1 < ok.len() && ok[k + 1] <= i {
            k += 1;
        }
        let a = ok[k];
        let va = raw[a].unwrap_or(0.0);
        *o = if i <= a || k + 1 >= ok.len() {
            va
        } else {
            let b = ok[k + 1];
            let vb = raw[b].unwrap_or(va);
            va + (vb - va) * (i - a) as f64 / (b - a) as f64
        };
    }
    out
}

// ---------------------------------------------------------------------------------------
// Recordings
// ---------------------------------------------------------------------------------------

/// Rows of each recording, in file order.
struct Recording {
    record: Option<String>,
    rows: Vec<usize>,
}

fn recordings(d: &Dataset, spec: &WaveformSpec) -> Res<Vec<Recording>> {
    let Some(rc) = &spec.record else {
        return Ok(vec![Recording {
            record: None,
            rows: (0..d.n_rows()).collect(),
        }]);
    };
    let key: Vec<Option<String>> = match d.column(rc).map_err(|e| e.to_string())? {
        Column::Categorical(v) => v.clone(),
        Column::Numeric(v) => v.iter().map(|x| x.map(|x| format!("{x}"))).collect(),
    };
    let mut out: Vec<Recording> = Vec::new();
    for (i, k) in key.iter().enumerate() {
        let Some(k) = k else { continue };
        match out
            .iter_mut()
            .find(|r| r.record.as_deref() == Some(k.as_str()))
        {
            Some(r) => r.rows.push(i),
            None => out.push(Recording {
                record: Some(k.clone()),
                rows: vec![i],
            }),
        }
    }
    Ok(out)
}

fn numeric<'a>(d: &'a Dataset, col: &str) -> Res<&'a Vec<Option<f64>>> {
    match d.column(col).map_err(|e| e.to_string())? {
        Column::Numeric(v) => Ok(v),
        Column::Categorical(_) => Err(format!("'{col}' is not numeric")),
    }
}

/// The sampling rate: `spec.fs`, or one over the median time step within recordings, which must
/// be regular (99% of steps within 1% of the median).
pub fn infer_fs(d: &Dataset, spec: &WaveformSpec) -> Res<f64> {
    if let Some(fs) = spec.fs {
        return if fs > 0.0 && fs.is_finite() {
            Ok(fs)
        } else {
            Err("the sampling rate must be positive".into())
        };
    }
    let Some(tc) = &spec.time else {
        return Err("give the sampling rate (fs) or a time column in seconds".into());
    };
    let t = numeric(d, tc)?;
    let mut steps = Vec::new();
    for r in recordings(d, spec)? {
        for w in r.rows.windows(2) {
            if let (Some(a), Some(b)) = (t[w[0]], t[w[1]]) {
                steps.push(b - a);
            }
        }
    }
    if steps.len() < 10 {
        return Err("too few time steps to find the sampling rate".into());
    }
    let mut s = steps.clone();
    s.sort_by(f64::total_cmp);
    let med = percentile(&s, 50.0);
    if med.is_nan() || med <= 0.0 {
        return Err(format!("'{tc}' does not increase"));
    }
    let regular = steps
        .iter()
        .filter(|v| (*v - med).abs() <= 0.01 * med)
        .count();
    if (regular as f64) < 0.99 * steps.len() as f64 {
        return Err(format!(
            "'{tc}' is not sampled at a regular rate; resample first or give fs"
        ));
    }
    Ok((1e6 / med).round() / 1e6)
}

// @glassbox:begin extract_windows
/// Cut each recording into windows of `window_seconds` every `step_seconds`; a partial window
/// at the end is dropped. Returns, per recording, its windows as sample ranges.
fn extract_windows(
    recs: &[Recording],
    fs: f64,
    window_s: f64,
    step_s: f64,
) -> Vec<Vec<(usize, usize)>> {
    let w = (window_s * fs).round() as usize;
    let s = ((step_s * fs).round() as usize).max(1);
    recs.iter()
        .map(|r| {
            let n = r.rows.len();
            let mut out = Vec::new();
            let mut a = 0;
            while w > 0 && a + w <= n {
                out.push((a, a + w));
                a += s;
            }
            out
        })
        .collect()
}
// @glassbox:end extract_windows

/// Run the analysis. Returns the result and three GlassBox steps (windows, quality, features).
pub fn run_waveform(d: &Dataset, spec: &WaveformSpec) -> Res<(WaveformResult, Vec<StepRecord>)> {
    if spec.channels.is_empty() {
        return Err("choose at least one signal column".into());
    }
    if !(spec.window_seconds > 0.0 && spec.psd_segment_seconds > 0.0) {
        return Err("the window and segment lengths must be positive".into());
    }
    let step_s = spec.step_seconds.unwrap_or(spec.window_seconds);
    if step_s.is_nan() || step_s <= 0.0 {
        return Err("the step between windows must be positive".into());
    }
    let fs = infer_fs(d, spec)?;
    if spec.window_seconds * fs < 16.0 {
        return Err("a window needs at least 16 samples".into());
    }
    let cols: Vec<&Vec<Option<f64>>> = spec
        .channels
        .iter()
        .map(|c| numeric(d, &c.column))
        .collect::<Res<_>>()?;
    let mut notes = Vec::new();
    let mut s1 = StepBuilder::begin("waveform_windows", "longitudinal", "Cut the recordings into windows")
        .purpose("Split each recording into fixed windows so that quality and features describe short, comparable stretches of signal.")
        .method("Rows are grouped by record in file order; the sampling rate is given or read from the median time step; windows start every step; a partial window at the end is dropped.")
        .implementation(Implementation::new(
            "rustclinica_longitudinal::waveform::extract_windows",
            "crates/rustclinica-longitudinal/src/waveform.rs",
            SOURCE,
        ))
        .parameters(serde_json::json!({
            "fs": fs,
            "window_seconds": spec.window_seconds,
            "step_seconds": step_s,
            "record": spec.record,
            "channels": spec.channels,
        }))
        .input(d.n_rows(), d.n_cols(), "samples")
        .limitation("Rows must be in time order within each record and sampled at one regular rate.");
    let recs = recordings(d, spec)?;
    if recs.is_empty() {
        return Err("no row has a record".into());
    }
    if let Some(rc) = &spec.record {
        let skipped = d.n_rows() - recs.iter().map(|r| r.rows.len()).sum::<usize>();
        if skipped > 0 {
            s1.warn(format!("{skipped} rows with no '{rc}' were skipped."));
        }
    }
    let wins = extract_windows(&recs, fs, spec.window_seconds, step_s);
    let total: usize = wins.iter().map(Vec::len).sum();
    if total == 0 {
        return Err(format!(
            "no recording is as long as one window ({} s)",
            spec.window_seconds
        ));
    }
    let short: Vec<String> = recs
        .iter()
        .zip(&wins)
        .filter(|(_, w)| w.is_empty())
        .map(|(r, _)| r.record.clone().unwrap_or_default())
        .collect();
    if !short.is_empty() {
        let n = format!(
            "{} recording(s) shorter than one window gave no windows: {}.",
            short.len(),
            short.join(", ")
        );
        s1.warn(n.clone());
        notes.push(n);
    }
    s1.output(total, spec.channels.len(), "windows");
    let mut steps = vec![s1.finish()];

    let mut s2 = StepBuilder::begin("waveform_quality", "longitudinal", "Score signal quality")
        .purpose("Decide, window by window, whether each signal is fit to analyse, and say why not.")
        .method("Missing, flat-line and clipped samples for every signal; for ECG, kurtosis (kSQI), the QRS power ratio pSQI and the baseline power ratio basSQI (Li, Mark and Clifford 2008) and heart-rate feasibility rules (Orphanidou et al. 2015) on Pan–Tompkins style R peaks; for PPG and respiration, the fraction of power in the physiological band.")
        .implementation(Implementation::new(
            "rustclinica_longitudinal::waveform::window_quality",
            "crates/rustclinica-longitudinal/src/waveform.rs",
            SOURCE,
        ))
        .parameters(serde_json::to_value(&spec.thresholds).unwrap_or_default())
        .input(total, spec.channels.len(), "windows")
        .limitation("The thresholds come from adult recordings; check them against windows labelled by eye before relying on them, especially in children or at other sampling rates.")
        .limitation("A window can pass every rule and still hold an artefact the rules do not test for.");
    let mut s3 = StepBuilder::begin("waveform_features", "longitudinal", "Compute window features")
        .purpose("Describe each window with features that a model can use.")
        .method("Time domain: mean, SD, range, RMS, IQR, line length, zero crossings, Hjorth mobility and complexity. Frequency domain (Welch, Hann window, 50% overlap): dominant frequency, normalised spectral entropy, 95% spectral edge. ECG: beats, heart rate, SDNN and RMSSD; PPG: pulse rate; respiration: breathing rate (peak of a finely sampled Hann-windowed spectrum within the physiological band, refined by a parabola).")
        .implementation(Implementation::new(
            "rustclinica_longitudinal::waveform::window_features",
            "crates/rustclinica-longitudinal/src/waveform.rs",
            SOURCE,
        ))
        .parameters(serde_json::json!({ "psd_segment_seconds": spec.psd_segment_seconds }))
        .input(total, spec.channels.len(), "windows")
        .limitation("Windows of one recording are not independent: when the table is used for modelling, split training and test data by record, never by window.")
        .limitation("Short-window HRV (SDNN, RMSSD over 10 s) is noisy; the Task Force standard is 5 minutes.");

    let channels: Vec<ChannelInfo> = spec
        .channels
        .iter()
        .map(|c| ChannelInfo {
            column: c.column.clone(),
            kind: c.kind,
            features: feature_names(c.kind),
        })
        .collect();
    let mut windows = Vec::with_capacity(total);
    let mut records = Vec::with_capacity(recs.len());
    let mut previews = Vec::new();
    for (r, ws) in recs.iter().zip(&wins) {
        let raw: Vec<Vec<Option<f64>>> = cols
            .iter()
            .map(|c| r.rows.iter().map(|&i| c[i]).collect())
            .collect();
        let mut ok = 0;
        for (k, &(a, b)) in ws.iter().enumerate() {
            let chans: Vec<WindowChannel> = spec
                .channels
                .iter()
                .zip(&raw)
                .map(|(c, v)| {
                    let w = analyse_window(&v[a..b], fs, c.kind, spec);
                    WindowChannel {
                        quality: w.quality,
                        values: w.values,
                    }
                })
                .collect();
            let acceptable = chans.iter().all(|c| c.quality.acceptable);
            ok += usize::from(acceptable);
            windows.push(WindowRow {
                record: r.record.clone(),
                index: k,
                start_s: a as f64 / fs,
                end_s: b as f64 / fs,
                acceptable,
                channels: chans,
            });
        }
        records.push(RecordSummary {
            record: r.record.clone(),
            samples: r.rows.len(),
            duration_s: r.rows.len() as f64 / fs,
            windows: ws.len(),
            acceptable: ok,
        });
        let t: Vec<f64> = (0..r.rows.len()).map(|i| i as f64 / fs).collect();
        for (c, v) in spec.channels.iter().zip(&raw) {
            let pts: (Vec<f64>, Vec<f64>) = t
                .iter()
                .zip(v)
                .filter_map(|(t, v)| v.filter(|x| x.is_finite()).map(|x| (*t, x)))
                .unzip();
            previews.push(Preview {
                record: r.record.clone(),
                column: c.column.clone(),
                points: decimate(&pts.0, &pts.1, PREVIEW_POINTS),
            });
        }
    }
    let summary: Vec<ChannelSummary> = spec
        .channels
        .iter()
        .enumerate()
        .map(|(j, c)| {
            let mut reasons: Vec<(String, usize)> = Vec::new();
            let mut acc = 0;
            for w in &windows {
                let q = &w.channels[j].quality;
                acc += usize::from(q.acceptable);
                for r in &q.reasons {
                    // Group by the rule, not the value.
                    let key = rule_of(r);
                    match reasons.iter_mut().find(|(k, _)| *k == key) {
                        Some(e) => e.1 += 1,
                        None => reasons.push((key, 1)),
                    }
                }
            }
            reasons.sort_by_key(|r| std::cmp::Reverse(r.1));
            ChannelSummary {
                column: c.column.clone(),
                windows: windows.len(),
                acceptable: acc,
                reasons,
            }
        })
        .collect();
    for s in &summary {
        if s.acceptable < s.windows {
            s2.warn(format!(
                "{}: {} of {} windows not acceptable.",
                s.column,
                s.windows - s.acceptable,
                s.windows
            ));
        }
    }
    let bad = windows.iter().filter(|w| !w.acceptable).count();
    s2.output(total - bad, spec.channels.len(), "acceptable windows");
    s3.output(
        total,
        channels.iter().map(|c| c.features.len()).sum(),
        "window features",
    );
    steps.push(s2.finish());
    steps.push(s3.finish());
    notes.push("Windows from the same recording are correlated. Split by record, not by window, when this table trains or tests a model.".into());
    Ok((
        WaveformResult {
            spec: spec.clone(),
            fs,
            channels,
            records,
            summary,
            windows,
            previews,
            notes,
        },
        steps,
    ))
}

/// The rule a reason names, without its values.
fn rule_of(reason: &str) -> String {
    let r = reason.to_lowercase();
    for (k, label) in [
        ("missing", "missing samples"),
        ("flat line", "flat line"),
        ("clipped", "clipped"),
        ("kurtosis", "low kurtosis (kSQI)"),
        ("constant", "constant signal"),
        ("psqi", "QRS power ratio (pSQI)"),
        ("bassqi", "baseline wander (basSQI)"),
        ("heart rate", "implausible heart rate"),
        ("rr interval", "long RR interval"),
        ("longest rr", "irregular RR intervals"),
        ("fewer than two beats", "no beats detected"),
        ("of power in", "power outside the band"),
    ] {
        if r.contains(k) {
            return label.into();
        }
    }
    reason.into()
}

// ---------------------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------------------

fn num(v: Option<f64>) -> String {
    match v {
        None => String::new(),
        Some(x) if x == x.round() && x.abs() < 1e9 => format!("{x:.0}"),
        Some(x) if x.abs() < 1e-3 => format!("{x:.5e}"),
        Some(x) => format!("{x:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string(),
    }
}

/// The feature table as CSV: one row per window; per channel an acceptable flag (1 or 0), the
/// quality indices and the features. Ready to load as a modelling dataset.
pub fn feature_table_csv(r: &WaveformResult) -> String {
    let mut head: Vec<String> = Vec::new();
    if r.spec.record.is_some() {
        head.push(r.spec.record.clone().unwrap_or_else(|| "record".into()));
    }
    head.extend(["window", "start_s", "end_s", "acceptable"].map(String::from));
    for c in &r.channels {
        let p = &c.column;
        head.push(format!("{p}_acceptable"));
        for q in ["missing", "flat", "clipped", "ksqi", "ssqi"] {
            head.push(format!("{p}_{q}"));
        }
        match c.kind {
            SignalKind::Ecg => {
                head.push(format!("{p}_psqi"));
                head.push(format!("{p}_bassqi"));
            }
            SignalKind::Ppg | SignalKind::Respiration => head.push(format!("{p}_purity")),
            SignalKind::Other => {}
        }
        for f in &c.features {
            head.push(format!("{p}_{f}"));
        }
    }
    let esc = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = head.iter().map(|h| esc(h)).collect::<Vec<_>>().join(",");
    out.push('\n');
    for w in &r.windows {
        let mut row: Vec<String> = Vec::new();
        if r.spec.record.is_some() {
            row.push(esc(w.record.as_deref().unwrap_or("")));
        }
        row.push(w.index.to_string());
        row.push(num(Some(w.start_s)));
        row.push(num(Some(w.end_s)));
        row.push(u8::from(w.acceptable).to_string());
        for (c, wc) in r.channels.iter().zip(&w.channels) {
            let q = &wc.quality;
            row.push(u8::from(q.acceptable).to_string());
            for v in [
                Some(q.missing),
                Some(q.flat),
                Some(q.clipped),
                q.kurtosis,
                q.skewness,
            ] {
                row.push(num(v));
            }
            match c.kind {
                SignalKind::Ecg => {
                    row.push(num(q.psqi));
                    row.push(num(q.bassqi));
                }
                SignalKind::Ppg | SignalKind::Respiration => row.push(num(q.purity)),
                SignalKind::Other => {}
            }
            for v in &wc.values {
                row.push(num(*v));
            }
        }
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Quality by channel: windows, acceptable windows and the most common reasons.
pub fn render_quality(r: &WaveformResult, format: TableFormat) -> String {
    let head: Vec<String> = [
        "Signal",
        "Kind",
        "Windows",
        "Acceptable",
        "Most common reasons",
    ]
    .map(String::from)
    .to_vec();
    let rows: Vec<(bool, Vec<String>)> = r
        .channels
        .iter()
        .zip(&r.summary)
        .map(|(c, s)| {
            let pct = if s.windows > 0 {
                100.0 * s.acceptable as f64 / s.windows as f64
            } else {
                0.0
            };
            let reasons = if s.reasons.is_empty() {
                "—".to_string()
            } else {
                s.reasons
                    .iter()
                    .take(3)
                    .map(|(k, n)| format!("{k} ({n})"))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            (
                false,
                vec![
                    c.column.clone(),
                    kind_label(c.kind).into(),
                    s.windows.to_string(),
                    format!("{} ({pct:.0}%)", s.acceptable),
                    reasons,
                ],
            )
        })
        .collect();
    render_grid(
        &head,
        &rows,
        &[format!(
            "Windows of {} s every {} s at {} Hz. A window can fail more than one rule.",
            r.spec.window_seconds,
            r.spec.step_seconds.unwrap_or(r.spec.window_seconds),
            r.fs
        )],
        "Signal quality by channel",
        format,
    )
}

/// Recordings: duration, windows and acceptable windows.
pub fn render_records(r: &WaveformResult, format: TableFormat) -> String {
    let head: Vec<String> = [
        "Record",
        "Duration (s)",
        "Windows",
        "All signals acceptable",
    ]
    .map(String::from)
    .to_vec();
    let rows: Vec<(bool, Vec<String>)> = r
        .records
        .iter()
        .map(|x| {
            (
                false,
                vec![
                    x.record.clone().unwrap_or_else(|| "(one recording)".into()),
                    format!("{:.1}", x.duration_s),
                    x.windows.to_string(),
                    x.acceptable.to_string(),
                ],
            )
        })
        .collect();
    render_grid(&head, &rows, &[], "Recordings", format)
}

/// Median of each feature over acceptable windows, per channel.
pub fn render_features(r: &WaveformResult, format: TableFormat) -> String {
    let head: Vec<String> = ["Signal", "Feature", "Acceptable windows", "Median", "IQR"]
        .map(String::from)
        .to_vec();
    let mut rows = Vec::new();
    for (j, c) in r.channels.iter().enumerate() {
        for (k, f) in c.features.iter().enumerate() {
            let mut v: Vec<f64> = r
                .windows
                .iter()
                .filter(|w| w.channels[j].quality.acceptable)
                .filter_map(|w| w.channels[j].values[k])
                .collect();
            v.sort_by(f64::total_cmp);
            let (med, iqr) = if v.is_empty() {
                ("—".to_string(), "—".to_string())
            } else {
                (
                    fmt_sig(percentile(&v, 50.0)),
                    format!(
                        "{} to {}",
                        fmt_sig(percentile(&v, 25.0)),
                        fmt_sig(percentile(&v, 75.0))
                    ),
                )
            };
            rows.push((
                false,
                vec![
                    if k == 0 {
                        c.column.clone()
                    } else {
                        String::new()
                    },
                    f.clone(),
                    v.len().to_string(),
                    med,
                    iqr,
                ],
            ));
        }
    }
    render_grid(
        &head,
        &rows,
        &["Summaries over acceptable windows only.".into()],
        "Window features",
        format,
    )
}

fn fmt_sig(x: f64) -> String {
    let a = x.abs();
    if a == 0.0 {
        "0".into()
    } else if !(1e-3..1e5).contains(&a) {
        format!("{x:.3e}")
    } else if a >= 100.0 {
        format!("{x:.1}")
    } else if a >= 1.0 {
        format!("{x:.3}")
    } else {
        format!("{x:.4}")
    }
}

/// A short label for a kind.
pub fn kind_label(k: SignalKind) -> &'static str {
    match k {
        SignalKind::Ecg => "ECG",
        SignalKind::Ppg => "PPG",
        SignalKind::Respiration => "respiration",
        SignalKind::Other => "other",
    }
}

/// The analysis as Markdown.
pub fn waveform_markdown(r: &WaveformResult) -> String {
    let mut out = String::from("## Signal quality and window features\n\n");
    for n in &r.notes {
        out.push_str(&format!("> {n}\n\n"));
    }
    out.push_str(&render_records(r, TableFormat::Markdown));
    out.push('\n');
    out.push_str(&render_quality(r, TableFormat::Markdown));
    out.push('\n');
    out.push_str(&render_features(r, TableFormat::Markdown));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_stats::signal::{butterworth, sosfiltfilt, synthetic_ecg, FilterKind};

    mod reference {
        include!("reference_waveform.rs");
    }
    use reference::*;

    fn close(a: f64, b: f64, tol: f64, what: &str) {
        assert!(
            (a - b).abs() <= tol * b.abs().max(1.0),
            "{what}: {a} vs {b}"
        );
    }

    #[test]
    fn features_match_numpy_and_scipy() {
        let x = SIG.to_vec();
        let fs = FS;
        let psd = window_psd(&x, fs, 4.0).unwrap();
        assert_eq!(psd.power.len(), WELCH.len());
        for (a, b) in psd.power.iter().zip(WELCH.iter()) {
            close(*a, *b, 1e-9, "welch");
        }
        let v = window_features(&x, fs, SignalKind::Respiration, Some(&psd), &None);
        let names = feature_names(SignalKind::Respiration);
        for (k, name) in names.iter().enumerate() {
            let want = FEATURES[k];
            close(v[k].unwrap(), want, 1e-9, name);
        }
        let (s, k) = moments(&x);
        close(s.unwrap(), SKEW, 1e-10, "skew");
        close(k.unwrap(), KURT, 1e-10, "kurtosis");
        close(band_power(&psd, 0.1, 1.0), BAND_01_1, 1e-9, "band power");
        close(
            band_power(&psd, 0.0, 3.0),
            BAND_0_3,
            1e-9,
            "band power total",
        );
    }

    #[test]
    fn flat_and_clipped_runs() {
        let mut x: Vec<f64> = (0..100).map(|i| (i as f64 * 0.3).sin()).collect();
        for v in x.iter_mut().take(30).skip(20) {
            *v = 0.25; // flat inside the range
        }
        for v in x.iter_mut().take(60).skip(50) {
            *v = 2.0; // saturated at the maximum, twice
        }
        for v in x.iter_mut().take(75).skip(70) {
            *v = 2.0;
        }
        let (flat, clipped) = flat_runs(&x, 5);
        assert!((flat - 0.1).abs() < 1e-12, "{flat}");
        assert!((clipped - 0.15).abs() < 1e-12, "{clipped}");
        assert_eq!(flat_runs(&x, 11), (0.0, 0.0));
        // One run at the maximum is a flat line, not saturation.
        let (f1, c1) = flat_runs(&x, 6);
        assert!((f1 - 0.2).abs() < 1e-12 && c1 == 0.0, "{f1} {c1}");
        assert_eq!(flat_runs(&[3.0; 40], 5), (1.0, 0.0));
    }

    #[test]
    fn gaps_are_filled_linearly() {
        let raw = [None, Some(1.0), None, None, Some(4.0), None];
        assert_eq!(fill_gaps(&raw), vec![1.0, 1.0, 2.0, 3.0, 4.0, 4.0]);
    }

    fn ecg_dataset(fs: f64, ecg: &[f64]) -> Dataset {
        let t = (0..ecg.len()).map(|i| Some(i as f64 / fs)).collect();
        Dataset::new(
            vec!["time_s".into(), "ecg_mv".into()],
            vec![
                Column::Numeric(t),
                Column::Numeric(ecg.iter().map(|v| Some(*v)).collect()),
            ],
            (0..ecg.len()).collect(),
        )
        .unwrap()
    }

    #[test]
    fn clean_ecg_passes_and_artefacts_fail() {
        let fs = 250.0;
        let s = synthetic_ecg(fs, 60.0, (70.0, 70.0), 0.25, 11);
        // As a bedside monitor exports it: high-pass filtered at 0.5 Hz.
        let hp = butterworth(2, FilterKind::Highpass, &[0.5], fs).unwrap();
        let mut ecg = sosfiltfilt(&hp, &s.ecg).unwrap();
        // Lead off for 10–20 s, then broadband noise for 30–40 s.
        for v in ecg
            .iter_mut()
            .take((20.0 * fs) as usize)
            .skip((10.0 * fs) as usize)
        {
            *v = 0.0;
        }
        let mut rng = rustclinica_core::rng::Rng::new(5);
        for v in ecg
            .iter_mut()
            .take((40.0 * fs) as usize)
            .skip((30.0 * fs) as usize)
        {
            *v += 0.6 * rng.normal();
        }
        let d = ecg_dataset(fs, &ecg);
        let spec = WaveformSpec::detect(&d).unwrap();
        assert_eq!(spec.fs, Some(250.0));
        assert_eq!(spec.channels[0].kind, SignalKind::Ecg);
        let (r, steps) = run_waveform(&d, &spec).unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(r.windows.len(), 6);
        let ok: Vec<bool> = r.windows.iter().map(|w| w.acceptable).collect();
        assert_eq!(
            ok,
            vec![true, false, true, false, true, true],
            "{:#?}",
            r.summary
        );
        let flat = &r.windows[1].channels[0].quality;
        assert!(
            flat.reasons.iter().any(|x| x.contains("flat line")),
            "{flat:?}"
        );
        let hr_k = r.channels[0]
            .features
            .iter()
            .position(|f| f == "heart_rate_bpm")
            .unwrap();
        let hr = r.windows[0].channels[0].values[hr_k].unwrap();
        assert!((hr - 70.0).abs() < 4.0, "heart rate {hr}");
        let csv = feature_table_csv(&r);
        assert_eq!(csv.lines().count(), 7);
        assert!(csv.starts_with("window,start_s,end_s,acceptable,ecg_mv_acceptable,"));
        assert!(waveform_markdown(&r).contains("| ecg_mv | ECG | 6 | 4 (67%) |"));
    }

    #[test]
    fn records_and_missing_windows() {
        let fs = 50.0;
        let n = 1000; // 20 s per record
        let mut rec = Vec::new();
        let mut t = Vec::new();
        let mut y = Vec::new();
        for r in ["A", "B"] {
            for i in 0..n {
                rec.push(Some(r.to_string()));
                t.push(Some(i as f64 / fs));
                let ti = i as f64 / fs;
                let v = (2.0 * std::f64::consts::PI * 0.3 * ti).sin();
                // Record B loses its signal for 12–20 s.
                y.push(if r == "B" && ti >= 12.0 {
                    None
                } else {
                    Some(v)
                });
            }
        }
        let d = Dataset::new(
            vec!["record_id".into(), "time_s".into(), "resp".into()],
            vec![
                Column::Categorical(rec),
                Column::Numeric(t),
                Column::Numeric(y),
            ],
            (0..2 * n).collect(),
        )
        .unwrap();
        let spec = WaveformSpec::detect(&d).unwrap();
        assert_eq!(spec.record.as_deref(), Some("record_id"));
        assert_eq!(spec.channels[0].kind, SignalKind::Respiration);
        let (r, _) = run_waveform(&d, &spec).unwrap();
        assert_eq!(r.records.len(), 2);
        assert_eq!(r.windows.len(), 4);
        assert_eq!(r.records[0].acceptable, 2);
        assert_eq!(r.records[1].acceptable, 1);
        let w = &r.windows[3].channels[0];
        assert!(!w.quality.acceptable && w.values.iter().all(Option::is_none));
        let rate_k = r.channels[0].features.len() - 1;
        let rate = r.windows[0].channels[0].values[rate_k].unwrap();
        assert!((rate - 18.0).abs() < 1.0, "breathing rate {rate}");
        assert!(feature_table_csv(&r).starts_with("record_id,window,"));
    }

    #[test]
    fn monitor_sample_artefacts_are_caught() {
        let csv = crate::sample::monitor_recordings_csv(4, 60.0, 125.0, 2033);
        let d = rustclinica_data::ingest::read_csv(&csv, &Default::default())
            .unwrap()
            .0;
        let spec = WaveformSpec::detect(&d).unwrap();
        assert_eq!(spec.fs, Some(125.0));
        let kinds: Vec<SignalKind> = spec.channels.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [SignalKind::Ecg, SignalKind::Ppg, SignalKind::Respiration]
        );
        let (r, _) = run_waveform(&d, &spec).unwrap();
        let ok: Vec<usize> = r.records.iter().map(|x| x.acceptable).collect();
        assert_eq!(ok, [6, 4, 2, 3]);
        let reasons = |rec: &str, k: usize, c: usize| {
            r.windows
                .iter()
                .find(|w| w.record.as_deref() == Some(rec) && w.index == k)
                .unwrap()
                .channels[c]
                .quality
                .reasons
                .join("; ")
        };
        assert!(reasons("R02", 2, 0).contains("flat line"));
        assert!(reasons("R02", 4, 1).contains("of power in the"));
        assert!(reasons("R03", 1, 0).contains("pSQI"));
        assert!(reasons("R03", 3, 0).contains("basSQI"));
        assert!(reasons("R03", 3, 2).contains("clipped"));
        assert!(reasons("R04", 0, 1).contains("flat line"));
        assert!(reasons("R04", 5, 0).contains("missing"));
        // Rates on the clean recording: 72 beats and 0.22 Hz (13.2) breaths per minute.
        let w0 = &r.windows[0];
        let get = |c: usize, f: &str| {
            let k = r.channels[c].features.iter().position(|x| x == f).unwrap();
            w0.channels[c].values[k].unwrap()
        };
        assert!((get(0, "heart_rate_bpm") - 72.0).abs() < 3.0);
        assert!((get(1, "pulse_rate_bpm") - 72.0).abs() < 3.0);
        assert!((get(2, "breathing_rate_bpm") - 13.2).abs() < 1.0);
    }
}
