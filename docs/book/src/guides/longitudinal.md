# Longitudinal and signal intelligence

Clinical data is rarely one row per patient. Vital signs are charted many times a day, laboratory
values are repeated, and monitors record continuous waveforms. RustClinica's longitudinal
intelligence works on that data directly and keeps the patient, not the row, as the unit of
analysis. It is being delivered in four parts (ADR 0017):

| Part | What it adds | Status |
|---|---|---|
| 1 | Early-warning scores (NEWS2, qSOFA) at every set of observations, vital-sign trajectories and a monitoring-frequency audit | Available |
| 2 | Signal quality indices and windowed waveform features for models | Available |
| 3 | Leakage-safe landmark datasets and mixed-effects models for repeated measures | Available |
| 4 | A patient timeline workspace | Available |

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

## Landmark datasets

Start with [tutorial 18](../tutorials/18-landmarks-mixed.md). The input is one row per
observation with a patient, a time and an event flag (or an event time). At each landmark time
L, a patient who has not had the event and is still observed contributes one row: features
from the values recorded at or before L (optionally only the last `lookback_hours`), and the
outcome "event in (L, L + H]".

| Spec field | Meaning | Default |
|---|---|---|
| `patient`, `time`, `event` | columns; `event` is `{kind: indicator \| time, column}` | detected |
| `time_unit`, `time_origin` | unit of numeric times; count from zero or the first observation | hours; detected |
| `predictors` | time-varying numeric columns to summarise | detected |
| `baseline` | patient-level columns (constant within a patient) | detected |
| `landmarks`, `horizon_hours` | landmark times and the prediction horizon | 24, 48, 72; 24 |
| `lookback_hours` | only use this much history | all |
| `summaries` | last, hours since last, mean, min, max, slope, count | all |
| `follow_up_end` | a column with the end of observation (discharge) | the last row |
| `censoring` | patients who leave during the horizon: `exclude` or `negative` | exclude |
| `test_fraction`, `seed` | the patient-grouped split | 0.25, 20260101 |

GlassBox steps: `landmark_read` (patients, events, end of follow-up), `landmark_build` (rows,
features, outcomes and the leakage audit) and `split` (whole patients). The audit fails if any
row used a value after its landmark, had its event at or before it, or if a patient is in both
partitions. Train on the dataset with the patient column as the pipeline's group column
(`Study::group_by`, or **Keep each patient together** in Experiment Design): `default_config`
suggests it when an identifier repeats.

## Mixed models

`mixed_model` fits `y = Xβ + Zb + ε` with a random intercept per group and optionally a random
slope on one numeric variable, by REML (default) or ML. Fixed effects have model-based standard
errors and Wald z intervals; the output adds variance components, the intraclass correlation
(intercept-only models), each group's predicted effects (BLUPs) with conditional errors, and
fitted courses for plotting. Estimates, variance components and log-likelihoods match
statsmodels `MixedLM` (`generate_mixed.py`). Kenward–Roger or Satterthwaite small-sample
corrections are not implemented; with few groups the intervals are too narrow, and the result
says so.

## Patient timeline

Start with [tutorial 19](../tutorials/19-timeline.md). The input is long format: one row per
observation with a patient identifier and a time. Columns are classified by name into vital signs,
laboratory measurements, events/interventions, categorical states and early-warning parameters;
when no `patient_id` is given, the engine deterministically selects the highest-acuity patient
(event presence, peak NEWS2, out-of-range count, lexical ID) while returning the full cohort
roster.

| Spec field | Meaning | Default |
|---|---|---|
| `patient`, `time` | identifier and observation time (date-time, or a number in `time_unit`) | detected |
| `patient_id` | target patient to display; `null` selects the highest-acuity patient | `null` |
| `vitals`, `labs` | numeric vital-sign and laboratory track columns | detected |
| `events`, `states` | binary event/intervention indicators and categorical state columns | detected |
| `ews` | optional NEWS2/qSOFA column mapping (`EwsSpec`) | detected if present |
| `landmark_times_hours`, `landmark_horizon_hours` | landmark times and prediction horizon (hours) | detected; 24 |
| `min_segment` | minimum segment length (observations) for PELT mean-shift segmentation | 4 |

What the engine does, each as a GlassBox step:

1. **Roster** (`timeline_roster`): group observations by patient, order by time, exclude rows
   missing a patient or usable timestamp, summarise cohort acuity and select the target patient.
2. **Tracks** (`timeline_tracks`): assemble vital-sign and laboratory time series, flag values
   against built-in general adult reference ranges (`Normal`, `Low`, `High`, `Unknown`), and run
   PELT mean-shift segmentation when a track has at least `2 × min_segment` observations.
3. **Context** (`timeline_context`): score NEWS2 and qSOFA along the patient's stay when an EWS
   mapping is present, extract chronological event, intervention and state-change markers, and
   classify each landmark window `(L, L + H]`.

### Reading the timeline

* Reference ranges are general adult ranges and do not account for pregnancy, paediatrics, or
  individualised clinical targets.
* PELT change points mark statistical shifts in the recorded series; they depend on sampling
  density and `min_segment`, and are descriptive rather than diagnostic.
* Automatic patient selection highlights acuity for initial review; use the cohort roster to
  inspect other patients or audit ward-level patterns.

## Governance

Early-warning scores support the clinical judgement of trained staff and do not replace it.
NEWS2 is for adults and is not validated in pregnancy; qSOFA is a prompt to consider sepsis, not
a diagnosis. RustClinica makes no regulatory claims. Use synthetic data, or real data only with
the legal, ethical and institutional authorisation it needs, as described in
[Security and data governance](governance.md).
