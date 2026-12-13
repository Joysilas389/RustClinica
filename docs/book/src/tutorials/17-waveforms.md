# 17. Signal quality and waveform features

**Goal:** find the stretches of a physiological recording that are fit to analyse, say why the
others are not, and turn every window into a row of features that a model can use.

**Program:** `crates/rustclinica/examples/17_waveforms.rs`. Run it with
`cargo run -p rustclinica --example 17_waveforms`.

The data is four synthetic one-minute bedside-monitor recordings, stacked in one file with the
columns `record_id`, `time_s` (restarting at 0 in each recording), `ecg_mv` (one ECG lead,
high-pass filtered at 0.5 Hz as a monitor exports it), `ppg` (the pulse oximeter waveform) and
`respiration`, all at 125 Hz. R01 is clean. The others carry the artefacts that quality indices
exist to catch: an ECG lead coming off and PPG motion artefact (R02), muscle noise, baseline
movement and a saturated respiration channel (R03), and a detached PPG probe and a gap in the
ECG (R04). Get the file with `rustclinica sample monitor > monitor.csv`, or open **Signal
Quality** in the web app and choose **synthetic monitor recordings**.

## The layout

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/17_waveforms.rs:layout}}
```

```text
record: Some("record_id"), fs: Some(125.0) Hz, windows of 10 s
  ecg_mv → Ecg
  ppg → Ppg
  respiration → Respiration
```

`waveform_spec` finds a time column, a record column (text, or named like an identifier) and
treats every other numeric column as a signal. The kind comes from the name (`ecg`, `ppg` or
`pleth`, `resp`) and chooses the quality rules and the kind-specific features; anything else is
`Other` and gets the generic rules and features. The sampling rate is one over the median time
step within recordings, and the steps must be regular; give `fs` yourself when there is no time
column. Rows must be in time order within each recording.

## Quality

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/17_waveforms.rs:quality}}
```

```text
R01: 6 of 6 windows fully acceptable
R02: 4 of 6 windows fully acceptable
R03: 2 of 6 windows fully acceptable
R04: 3 of 6 windows fully acceptable
ecg_mv: 19/24 acceptable; low kurtosis (kSQI) ×3, irregular RR intervals ×2, baseline wander (basSQI) ×2, flat line ×1, QRS power ratio (pSQI) ×1, missing samples ×1
ppg: 21/24 acceptable; flat line ×2, power outside the band ×1
respiration: 21/24 acceptable; clipped ×3
```

Each recording is cut into windows (10 seconds, not overlapping, by default; a partial window at
the end is dropped). A window of a signal is acceptable when it passes every rule for its kind:

| Rule | Applies to | Default | Source |
|---|---|---|---|
| Missing samples | all | at most 10% | — |
| Flat line: runs of identical values of 0.2 s or more | all | at most 5% | — |
| Clipped: repeated identical runs at the window's minimum or maximum | all | at most 1% | — |
| Kurtosis (kSQI) | ECG | at least 5 | Li, Mark and Clifford 2008 |
| QRS power ratio P(5–15 Hz) / P(5–40 Hz) (pSQI) | ECG | 0.5 to 0.8 | Li, Mark and Clifford 2008 |
| Baseline power ratio P(1–40 Hz) / P(0–40 Hz) (basSQI) | ECG | at least 0.95 | Li, Mark and Clifford 2008 |
| Heart rate from the detected R peaks | ECG | 40 to 180 per minute | Orphanidou et al. 2015 |
| Longest RR interval | ECG | at most 3 s | Orphanidou et al. 2015 |
| Longest RR over shortest RR | ECG | at most 2.2 | Orphanidou et al. 2015 |
| Power in the physiological band (0.5–4 Hz for PPG, 0.1–1 Hz for respiration) | PPG, respiration | at least 50% | — |

Every threshold is a field of `spec.thresholds`. The published ones were derived on adult
recordings; check them against windows you have labelled by eye before relying on them,
especially in children, at other sampling rates or with other devices. An ECG exported without
a high-pass filter (diagnostic mode) carries baseline wander from breathing and can fail basSQI;
filter it first in the Statistical Studio, or lower the threshold. A window can pass every rule
and still hold an artefact the rules do not test for.

## One window

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/17_waveforms.rs:window}}
```

```text
R03 10–20 s, ECG: kurtosis 3.7 below 5 (no clear QRS complexes); QRS power ratio (pSQI) 0.41 outside 0.5–0.8; longest RR 3.9× the shortest (above 2.2)
R01 0–10 s: heart rate 72.5/min, pulse rate 71.8/min, breathing 13.2/min, kSQI 14.9
```

Muscle noise flattens the kurtosis, spreads power above 15 Hz and makes the R-peak detector miss
or add beats, so three rules fail together. Every window of every signal has these features:

| Feature | Meaning |
|---|---|
| `mean`, `sd`, `min`, `max`, `rms`, `iqr` | level and spread (SD with n − 1; IQR as `numpy.percentile`) |
| `line_length_per_s` | sum of absolute sample-to-sample changes per second |
| `zero_crossings_per_s` | crossings of the window mean per second |
| `hjorth_mobility`, `hjorth_complexity` | Hjorth's parameters (1970): mean frequency and bandwidth in the time domain |
| `dominant_hz` | largest peak of the Welch spectrum (Hann window, 4-second segments, 50% overlap), refined by a parabola |
| `spectral_entropy` | Shannon entropy of the spectrum as a distribution, divided by its maximum (0 = one tone, 1 = white noise) |
| `edge_95_hz` | frequency below which 95% of the power lies |

and, by kind: for ECG `beats`, `heart_rate_bpm`, `sdnn_ms` and `rmssd_ms` from the R peaks; for
PPG `pulse_rate_bpm`; for respiration `breathing_rate_bpm`. Pulse and breathing rates are the
peak of a finely sampled (every 0.005 Hz) Hann-windowed spectrum within the physiological band.
HRV over 10 seconds is noisy; the Task Force standard for short-term HRV is 5 minutes.

The generic features, the moments and the band powers are checked against NumPy and SciPy to
1e-9 (`crates/rustclinica-longitudinal/reference/generate_waveform.py`).

## Longer and overlapping windows

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/17_waveforms.rs:tune}}
```

```text
30 s windows every 10 s: 16 windows, 5 fully acceptable
```

Longer windows give steadier rates and spectra but catch more artefacts, so fewer of them pass.
Overlapping windows (a step shorter than the window) give more rows, but they share samples:
they are even less independent than adjacent windows.

## The feature table

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/17_waveforms.rs:export}}
```

```text
feature table: 24 rows × 72 columns
| Signal | Kind | Windows | Acceptable | Most common reasons |
```

`feature_csv` writes one row per window: the record, the window number, its start and end,
`acceptable` (every signal acceptable), and for each signal its acceptable flag, the quality
indices and the features. Load it in the Data Studio, or anywhere else, to build a model. Two
rules matter there:

* **Split by record, never by window.** Windows from one recording are correlated; a random
  split by window puts the same patient in training and test data and inflates performance.
  Leakage-safe landmark datasets for repeated measures are the next part of this work.
* **Decide what to do with poor windows before you look at results**: drop them, or keep the
  quality columns as inputs. Report how many were excluded and why; the GlassBox trace and the
  quality table record both.

From the command line:

```sh
rustclinica sample monitor > monitor.csv
rustclinica waveform-spec monitor.csv > waveform.json
rustclinica waveform-report monitor.csv waveform.json > quality.md
rustclinica waveform-features monitor.csv waveform.json > features.csv
```

In the web app, **Signal Quality** shows a quality timeline of every window (select a cell to
see its indices, reasons and features), each recording's signals with the failed windows shaded,
and any feature over time by recording. Figures export as SVG or PNG at 300 or 600 dpi, tables
as Word, HTML, LaTeX, CSV or Markdown, and **Feature table** downloads the modelling table.

## References

* Li Q, Mark RG, Clifford GD. Robust heart rate estimation from multiple asynchronous noisy
  sources using signal quality indices and a Kalman filter. *Physiol Meas.* 2008;29(1):15–32.
* Orphanidou C, Bonnici T, Charlton P, et al. Signal-quality indices for the electrocardiogram
  and photoplethysmogram: derivation and applications to wireless monitoring. *IEEE J Biomed
  Health Inform.* 2015;19(3):832–838.
* Hjorth B. EEG analysis based on time domain properties. *Electroencephalogr Clin
  Neurophysiol.* 1970;29(3):306–310.
