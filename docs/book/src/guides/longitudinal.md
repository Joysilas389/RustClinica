# Longitudinal and signal intelligence

Clinical data is rarely one row per patient. Vital signs are charted many times a day, laboratory
values are repeated, and monitors record continuous waveforms. RustClinica's longitudinal
intelligence works on that data directly and keeps the patient, not the row, as the unit of
analysis. It is being delivered in four parts (ADR 0017):

| Part | What it adds | Status |
|---|---|---|
| 1 | Early-warning scores (NEWS2, qSOFA) at every set of observations, vital-sign trajectories and a monitoring-frequency audit | Available |
| 2 | Signal quality indices and windowed waveform features for models | Available |
| 3 | Leakage-safe landmark datasets and mixed-effects models for repeated measures | Planned |
| 4 | A patient timeline workspace | Planned |

Statistical signal processing of a single recording (filters, spectra, R peaks, heart rate
variability, change points) is already part of the [Statistical Studio](statistics.md).

## Early-warning scores

Start with [tutorial 16](../tutorials/16-early-warning.md). The input is long format: one row per
set of observations, with a patient identifier and a time. Columns are found by name, and each
mapping can be checked and changed in the web app, saved as JSON from the **Spec** button and
passed to `rustclinica ews`.

| Spec field | Meaning | Default |
|---|---|---|
| `patient`, `time` | identifier and observation time (date-time, or a number in `time_unit`) | detected |
| `respiratory_rate`, `spo2`, `oxygen`, `systolic_bp`, `pulse`, `consciousness`, `temperature` | the NEWS2 parameters; any may be absent | detected |
| `spo2_scale` | a column holding 1 or 2 per row; without it, scale 1 | detected |
| `low_risk_interval_hours` | the RCP's "4–6 hourly" interval at NEWS2 1–4 used by the audit | 6 |
| `trend_window_hours` | the recent window for trends | 24 |

What the engine does, in order, each as a GlassBox step:

1. **Extract** (`ews_extract`): parse each row, exclude rows with no patient or time, set
   implausible values to missing and list them, and score NEWS2 and qSOFA.
2. **Trajectories** (`ews_trajectories`): sort each patient's observations by time, record the
   first times at medium and high risk and a positive qSOFA, fit least-squares trends, and compare
   the time to the next observations with the interval the score called for.
3. **Cohort** (`ews_cohort`): the NEWS2 distribution over complete sets, patients by highest band,
   and the monitoring audit.

### Reading the results

* An incomplete score is shown with an asterisk. Its band is shown only when the missing values
  could not change it.
* "Late" counts observations followed later than the NEWS2 monitoring frequency. It describes the
  chart, not the care: observations may have been taken and not charted, and a clinician may have
  decided on a different frequency.
* High-risk sets call for continuous monitoring; a charted interval cannot show whether it
  happened, so they are counted separately and not audited.
* Trends are descriptive slopes, not forecasts.

## Signal quality and waveform features

Start with [tutorial 17](../tutorials/17-waveforms.md). The input is one row per sample, in time
order, with an optional record column so that several recordings can share one file. Each
recording is cut into windows, and each window of each signal is scored against the quality
rules for its kind (ECG, PPG, respiration or other) and described by time- and
frequency-domain features.

| Spec field | Meaning | Default |
|---|---|---|
| `record`, `time` | recording identifier and time in seconds | detected |
| `fs` | sampling rate, Hz | from the time column |
| `channels` | `[{column, kind}]`, kind `ecg`, `ppg`, `respiration` or `other` | every other numeric column |
| `window_seconds`, `step_seconds` | window length and the step between starts | 10, no overlap |
| `psd_segment_seconds` | Welch segment length for spectral features | 4 |
| `thresholds` | the quality rules (tutorial 17 lists them with their sources) | published values |

What the engine does, each as a GlassBox step:

1. **Windows** (`waveform_windows`): group rows by record, find the sampling rate, cut windows.
2. **Quality** (`waveform_quality`): missing, flat and clipped samples; kSQI, pSQI and basSQI and
   heart-rate feasibility for ECG; in-band power for PPG and respiration. Each failure is
   recorded as a reason.
3. **Features** (`waveform_features`): the feature table, one row per window.

Quality rules flag windows to exclude or review; they do not interpret the signal. When the
feature table trains or tests a model, split by record, never by window.

## Governance

Early-warning scores support the clinical judgement of trained staff and do not replace it.
NEWS2 is for adults and is not validated in pregnancy; qSOFA is a prompt to consider sepsis, not
a diagnosis. RustClinica makes no regulatory claims. Use synthetic data, or real data only with
the legal, ethical and institutional authorisation it needs, as described in
[Security and data governance](governance.md).
