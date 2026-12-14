# ADR 0017: Longitudinal and Signal Intelligence

* Status: accepted
* Date: 2026-12-13
* Progress: all 4 parts delivered — parts 1 (early-warning scores and trajectories), 2 (signal
  quality and waveform features), 3 (landmark datasets and mixed models) and 4 (patient timeline)

## Context

Most clinical data is repeated over time: vital signs charted through a stay, repeated
laboratory values and continuous waveforms. The engine and Statistical Studio worked on one row
per patient, or on one recording. Researchers need to score and follow patients over time, turn
waveforms into features, and build prediction datasets from repeated measures without leaking
the future into the past.

## Decision

* A new crate, `rustclinica-longitudinal`, holds time handling, early-warning scores and
  per-patient trajectories. It depends on `rustclinica-core`, `-glassbox` and `-stats` (for table
  rendering) and has no Python and no other runtime dependency.
* Input is long format: one row per set of observations, with a patient identifier and a time.
  Times are date-times (ISO 8601, with or without a zone) or numbers in minutes, hours or days.
* Scores follow their published definitions exactly (NEWS2: RCP 2017; qSOFA: Seymour 2016), and
  every band edge has a unit test. A missing parameter never scores 0 silently: the score is
  marked incomplete, and it gets a band only when the missing parameters cannot change it.
* Implausible values are set to missing and listed as GlassBox exclusions.
* The report follows the engine's pattern: a content-derived `report_id`, a `results_sha256` that
  excludes timings, and the same JSON from Rust, the CLI, REST and the browser.
* Results describe the chart. Nothing here alerts, recommends treatment or changes a model.
* The work is delivered in four parts, each end to end (engine, CLI, API, WASM, web, docs,
  tests) and merged when complete:
  1. early-warning scores (NEWS2, qSOFA) and vital-sign trajectories (this ADR)
  2. signal quality indices and windowed waveform features for models: kSQI, pSQI and basSQI
     (Li, Mark and Clifford 2008), heart-rate feasibility (Orphanidou et al. 2015), flat-line,
     clipping and missing-sample checks, in-band power for PPG and respiration, and a feature
     table with one row per window. Quality thresholds are parameters with published defaults.
  3. leakage-safe landmark datasets and mixed-effects models for repeated measures, checked
     against statsmodels: one row per patient at risk at each landmark (van Houwelingen 2007),
     features only from values at or before it, the outcome from the horizon after it, a leakage
     audit of every row, and patient-grouped splits that the model pipeline also uses
     (`PipelineConfig.group_column`); linear mixed models with random intercepts and slopes by
     REML or ML (profiled likelihood as in lme4, Bates et al. 2015)
  4. a single-patient clinical timeline (`timeline`): auto-detected vital-sign and laboratory
     tracks with general adult reference ranges, out-of-range flags and PELT mean-shift
     change-point segmentation (per-segment means, SDs and slopes), overlaid NEWS2/qSOFA
     trajectory strip, chronological event, intervention and categorical state-change markers,
     landmark risk-window evaluations `(L, L + H]`, and a cohort patient roster with deterministic
     highest-acuity default selection (`timeline_roster`, `timeline_tracks`, `timeline_context`
     GlassBox steps)

## Consequences

* Repeated-measures work has one home and one spec format, so later parts (landmark datasets,
  mixed models, the timeline) can reuse the same time handling and patient grouping.
* Adding a score means a pure function with band-edge tests, a GlassBox marker and an optional
  `EwsSpec` field; existing specs keep working.
* The monitoring audit can only see what was charted; the documentation says so wherever the
  audit is shown.
