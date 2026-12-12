# ADR 0013: External validation of a frozen model

* Status: accepted (2026-12-12)

## Context
Internal validation (a held-out split, cross-validation) overstates how a clinical prediction model
will perform elsewhere. TRIPOD+AI expects performance in new data, and external validation studies
usually find preserved discrimination with miscalibration caused by differences in case mix and
baseline risk (Debray et al., 2015; Van Calster et al., 2019). RustClinica could develop and
reproduce models, but could not apply one to a new cohort.

## Decision
* `rustclinica_engine::validate_model_source(data, record)` applies the development record **without
  re-fitting anything**: the recorded cleaning plan, the `FittedPreprocessor` (new
  `FittedPreprocessor::transform`), and the trained model. Missing feature or outcome columns are an
  error; categories unseen in development map to the reference level and are reported.
* The `ValidationReport` contains the full `Evaluation`, a development-versus-validation comparison,
  the observed/expected ratio, a logistic recalibration (intercept and slope) marked `recommended`
  when O/E is outside 0.8–1.25 or the slope outside 0.8–1.2, a case-mix comparison, the subgroup
  screen when subgroup columns exist, predictions with explanations and a GlassBox trace.
* **Recalibration is never applied.** Updating a model for a new setting is a governance decision;
  the master prompt forbids automatic modification or redeployment.
* **Case mix** is compared on raw-data profiles (both cohorts before cleaning, so like with like) by
  a robust standardised difference: median difference over the pooled IQR/1.349. This avoids the
  distortion that implausible values cause in means and standard deviations, at the cost of
  sensitivity to shifts that leave medians unchanged. Flag threshold 0.10 (Austin, 2009); missing
  fraction changes over 10 percentage points are also flagged.
* A warning is raised with fewer than 100 events or non-events (Collins et al., 2016; Riley et al., 2021).
* Reports have `validation_id` = SHA-256(model results hash, validation dataset hash, engine version)
  and their own `results_sha256`; native and WebAssembly results are identical.
* A second synthetic cohort (`generate_external`, seed 2027) simulates another hospital with a known
  shift in age, admission type, lactate testing and baseline risk.
* Exposed through the CLI (`validate`), REST (`POST /experiments/validate`), WASM, the `rustclinica`
  crate (`Experiment::validate`) and an External Validation page.

## Consequences
* Validation reports are not saved in the experiment store yet; they are returned and can be
  archived as JSON.
* A membership model (Debray et al., 2015) and model updating methods beyond logistic
  recalibration are future work.
