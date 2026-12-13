# 15. Statistical signal processing

**Goal:** clean a physiological recording, describe its rhythms, measure heart rate variability
from an ECG, and find where a series changes, with every step reproducible and every figure
ready for a manuscript.

**Program:** `crates/rustclinica/examples/15_signal.rs`. Run it with
`cargo run -p rustclinica --example 15_signal`.

The data is a synthetic two-minute recording at 250 Hz with three columns: `time_s`, `ecg_mv`
(one ECG lead) and `respiration`. The heart rate steps from about 66 to 84 beats per minute
half-way through, breathing is at 15 breaths per minute, and the ECG carries baseline wander,
50 Hz mains interference and noise. Get the file with `rustclinica sample signal > ecg.csv`, or
from **Load the synthetic ECG recording** in the Statistical Studio.

Signal analyses are ordinary entries in a statistics plan. Each one names a numeric column and,
where it needs one, the sampling rate `fs` in Hz. Short interior gaps (up to 5% of the samples)
are filled by linear interpolation and missing values at either end are trimmed, with a note.

| Analysis | Function | Method |
|---|---|---|
| `filter` | `Analysis::filter(signal, fs, kind, low, high)` | Butterworth low-pass, high-pass, band-pass or band-stop as second-order sections; zero phase (forward–backward, `scipy.signal.sosfiltfilt`) by default |
| `spectrum` | `Analysis::spectrum(signal, fs)` | Welch (Hann window, 50% overlap) or the periodogram; power in named bands |
| `spectrogram` | `Analysis::spectrogram(signal, fs)` | short-time Fourier power in dB |
| `ecg` | `Analysis::ecg(signal, fs)` | Pan–Tompkins style R-peak detection, then HRV and changes in heart rate |
| `hrv` | `Analysis::hrv(rr)` | HRV from a column of RR intervals in ms |
| `autocorrelation` | `Analysis::autocorrelation(signal, max_lag)` | autocorrelation with Bartlett's bands; Ljung–Box test |
| `change_points` | `Analysis::change_points(signal)` | PELT, exact for a penalised Gaussian cost on the mean or the mean and variance |

## Filtering

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/15_signal.rs:filter}}
```

```text
band-stop 48–52 Hz: gain 1.0000 at 10 Hz, 1.98e-17 at 50 Hz; RMS 0.220 → 0.218 mV
```

The result holds the filter's second-order sections, its magnitude response, the first 10
seconds before and after filtering, and the RMS of each. Zero-phase filtering runs the filter
forwards and backwards: there is no time shift, the effective order doubles and the response is
squared. Set `zero_phase: false` for a causal, one-pass filter (as a monitor would apply it);
the output is then delayed.

Use a high-pass filter at about 0.5 Hz for baseline wander, a band-stop at 50 or 60 Hz for mains
interference, and a low-pass to remove high-frequency noise. Filtering changes the signal: report
the filter type, order, cut-offs and whether it was zero phase. The Markdown report and the
GlassBox step record all four.

## Spectra and spectrograms

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/15_signal.rs:spectrum}}
```

```text
respiration peak 0.250 Hz = 15.0 breaths/min; 100% of power in the breathing band
spectrogram: 119 times × 126 frequencies
```

Welch's method averages the spectra of overlapping segments: longer segments resolve closer
frequencies (the resolution is 1 / `segment_seconds` Hz), more segments lower the variance. A
40-second segment gives 0.025 Hz resolution, enough for breathing. `detrend` removes the mean
(`constant`, the default) or a straight line (`linear`) from each segment. Band powers integrate
the PSD with the trapezoid rule, with the band edges interpolated; `relative` is the share of the
total power. The web app has presets for the EEG bands (delta 0.5–4, theta 4–8, alpha 8–13,
beta 13–30 Hz), breathing and the ECG.

The spectrogram shows how the spectrum changes over time; above, the ECG's power shifts when
the heart rate rises.

## ECG and heart rate variability

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/15_signal.rs:ecg}}
```

```text
149 R peaks; mean HR 76.2 bpm
SDNN 104.7 ms, RMSSD 43.9 ms, pNN50 32.0%
LF 827 ms², HF 806 ms² (peak 0.250 Hz), LF/HF 1.03
    0.0– 60.0 s: 66.2 bpm
   60.0–118.6 s: 84.2 bpm
```

R peaks are found on a 5–15 Hz band-passed ECG: derivative, squaring, a 150 ms moving-window
integration, adaptive signal and noise thresholds with a 250 ms refractory period, and a
search-back for missed beats. An inverted lead is detected and handled. The RR intervals then go
through the same HRV calculation as the `hrv` analysis, following the 1996 Task Force
standards:

* **Artefact screening:** an interval is excluded if it is outside 300–2,000 ms or differs by
  more than 20% from the median of the five around it. Excluded intervals are counted.
* **Time domain:** mean NN, SDNN, RMSSD, SDSD, NN50 and pNN50, mean and SD of the heart rate.
* **Frequency domain:** the NN tachogram is resampled at 4 Hz and its Welch spectrum gives VLF
  (0.0033–0.04 Hz), LF (0.04–0.15 Hz) and HF (0.15–0.4 Hz) power, LF/HF, normalised units and the
  LF and HF peaks. It needs at least 60 seconds of beats; 5 minutes is the standard for
  short-term HRV, and the result says so when the recording is shorter.

The HF peak at 0.25 Hz is the respiratory sinus arrhythmia: the heart speeds up with each
breath. With `rate_changes` (the default), PELT segments the heart rate, here at 60 s. When the
rate changes, HRV over the whole recording mixes two states; the result warns, and you may
prefer to analyse the segments separately.

Automatic beat detection must be reviewed before it is reported, especially with arrhythmia,
pacing or a noisy lead. The web app shows the detected peaks on the first 10 seconds.

## Any evenly spaced series

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/15_signal.rs:series}}
```

```text
lag-1 autocorrelation 0.90; Ljung–Box p < 0.001
  beats   0– 65: mean 66.2 bpm
  beats  66–147: mean 84.2 bpm
```

The autocorrelation function matches `statsmodels.tsa.stattools.acf`. Bartlett's band at each
lag is the 95% range expected if every later autocorrelation is zero; the Ljung–Box test asks
whether lags 1 to `max_lag` are jointly zero. Like Shapiro–Wilk, it checks an assumption, so it is
not part of the plan's multiple-comparison adjustment. Strong autocorrelation means consecutive values are not independent, so tests that
assume independence (a t-test on every beat, say) overstate the evidence.

Change points use PELT with a Gaussian cost, giving the same segmentation as the `ruptures`
package. The default penalty is BIC-type: 2σ² ln n for the mean, with σ estimated robustly from
successive differences, or 2 ln n for the mean and variance. A larger penalty gives fewer change
points; `min_size` sets the shortest segment. Change points are a description of the series, not
a test: the penalty, not a p-value, controls how many are found. PELT runs on at most 20,000
samples, so segment a derived series (heart rate, a trend, hourly values) rather than a raw
waveform.

## Exports

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/15_signal.rs:export}}
```

Filter, spectrum, ECG, HRV, autocorrelation and change-point results export as Markdown, HTML
(Word-ready), LaTeX and CSV tables, from Rust (`signal_analysis::render_*`), the web app's
*Copy for Word* and download buttons, and `rustclinica stats-report`. The web app draws the ECG
with its R peaks, the signal before and after filtering, the filter's magnitude response, the
PSD on a logarithmic scale with shaded bands, the spectrogram, the heart rate tachogram with
segment means, the HRV spectrum, the autocorrelation function and the change points; each figure
exports as SVG or as PNG at 300 or 600 dpi. The full PSD and the spectrogram's power matrix also
download as CSV.

From the command line, `rustclinica stats ecg.csv` suggests a plan for a recording. When a column
named like a time in seconds (`t`, `time…`, `seconds`) is evenly spaced over at least 500 rows, it
reads the sampling rate from it and plans the ECG analysis for a column named like an ECG and a
spectrum for each other signal.

## How the numbers are checked

`crates/rustclinica-stats/reference/generate_signal.py` computes reference values with
`scipy.signal` (FFT, detrending, Butterworth design, `sosfilt`, `sosfiltfilt`, frequency
response, Welch, periodogram, spectrogram), statsmodels (autocorrelation, Ljung–Box) and
`ruptures` (PELT, three penalties and the mean-and-variance cost). The Rust results match them to
1e-9 or better. HRV is checked against NumPy and `scipy.signal.welch` on an RR series with
artefacts, and R-peak detection on the synthetic ECG, whose true beat times are known, upright and
inverted.
