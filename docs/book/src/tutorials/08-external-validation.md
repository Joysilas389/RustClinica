# 8. External validation

**Goal:** test a model you developed in one hospital on patients from another hospital, without
changing it, and read the result the way a validation study would report it.

**Program:** `crates/rustclinica/examples/08_external_validation.rs`. Run it with
`cargo run -p rustclinica --example 08_external_validation`.

A model's performance on its own held-out test set is only internal validation. Patients in another
hospital, or in the same hospital a few years later, differ in age, illness severity, how often
tests are ordered and how care is delivered. TRIPOD+AI asks for performance in new data before any
claim about usefulness, and external validation usually shows that a model still ranks patients
reasonably well but predicts the wrong level of risk.

## Develop a model in hospital A

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/08_external_validation.rs:develop}}
```

```text
Development test AUROC: 0.794
```

## Validate it in hospital B

RustClinica ships a second synthetic cohort, `synthetic_deterioration_external.csv`: 800 simulated
patients who are older, more often admitted as emergencies, with lactate measured more often and a
higher baseline risk (see `examples/data/README.md`).

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/08_external_validation.rs:validate}}
```

```text
Logistic regression (ridge) · validated on 800 patients (23.8% with the outcome)
AUROC:             0.774 (95% CI 0.732–0.816)
Calibration slope: 1.011
Observed/expected: 1.415
Case-mix shift:    age, admission_type, temperature, lactate, creatinine
Recalibration:     suggested (intercept 0.541, slope 1.011), not applied
```

Only the new cohort's **data** are used. The development record supplies everything else: the
plausibility rules and cleaning, the imputation fill values and missingness indicators, the category
encodings, the scaling, and the model coefficients. Nothing is re-fitted, so this is the model as it
would actually be used. Categories never seen in development (a new admission type, say) are
mapped to the reference level and reported as warnings.

The new data must contain the outcome and every feature column, with the same names and **units**.
A cohort that records creatinine in µmol/L instead of mg/dL would look like a catastrophic case-mix
shift; convert units before validating.

## Development versus validation

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/08_external_validation.rs:compare}}
```

```text
Metric                       Development  Validation
AUROC                              0.794       0.774
Brier score                        0.104       0.155
Calibration slope                  0.973       1.011
Calibration intercept             -0.151       0.541
Mean predicted − observed          0.012      -0.070
Sensitivity                        0.205       0.121
Specificity                        0.980       0.984
Outcome prevalence                 0.147       0.237
```

Read it in this order:

1. **Discrimination held up.** AUROC fell only from 0.794 to 0.774, and the confidence interval is
   reasonably narrow because the cohort has 190 events.
2. **Calibration did not.** The observed/expected ratio is 1.415: 41% more patients deteriorated
   than the model predicted. The calibration intercept (0.541, ideal 0) says the same thing, while
   the slope near 1 says the *spread* of risks is about right. This pattern, a shift in baseline
   risk, is the most common finding when a model moves between hospitals.
3. **Threshold metrics moved.** At the same 0.5 threshold, sensitivity dropped because predicted
   risks are too low. Thresholds chosen in development rarely transfer unchanged.

## Why: case mix

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/08_external_validation.rs:case_mix}}
```

```text
shifted: age             difference +0.29
shifted: admission_type  difference +0.18  largest change: 'emergency' +18 percentage points
shifted: temperature     difference +0.18
shifted: lactate         difference +0.05  missing 17% → 4%
shifted: creatinine      difference +0.20
```

Numeric features are compared by a robust standardised difference (the difference in medians divided
by a pooled standard deviation estimated from the interquartile ranges), categorical features by the
largest change in a category's share, and every feature by its missing fraction. Values above 0.10
are flagged, following the usual convention for covariate balance. Both cohorts are profiled before
cleaning, so the medians are robust to the implausible values that cleaning would remove.

A shift explains a change in performance; it does not by itself make a model unusable. Here the
patients are older and sicker, which raises baseline risk, and lactate is now measured in almost
everyone, which changes what a missing value means.

## Recalibration: suggested, never applied

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/08_external_validation.rs:recalibration}}
```

```text
recalibration suggested: true
Predicted risks do not match observed rates in this cohort (O/E outside 0.8–1.25 or slope outside 0.8–1.2). Recalibrating with the intercept and slope above would keep the ranking of patients and correct the risk levels. RustClinica does not apply it: updating a model for a new setting is a decision for the research team and governance.
```

The recalibration is `logit(p_new) = a + b·logit(p)`, fitted on the validation cohort. It would fix
the risk level while keeping the model's ranking, but adopting it creates a new, locally updated
model that itself needs evaluating. RustClinica reports the numbers and leaves the decision to you.

## Other ways to run it

```sh
rustclinica validate examples/data/synthetic_deterioration_external.csv record.json
rustclinica validate new_cohort.parquet 4993fd      # a saved experiment, by id prefix
```

Over the REST API, `POST /api/v1/experiments/validate` takes `{csv | parquet_base64, record}` or
`{…, experiment_id}`. In the web app, open **External Validation** after running an experiment and
load a cohort or the synthetic second hospital.

Every validation report carries a `validation_id` (model results hash + validation dataset hash +
engine version) and its own `results_sha256`, and the WebAssembly and native engines produce the
same hash. Archive it alongside the development record.

## Before you rely on a validation

* Aim for at least 100 events and 100 non-events; RustClinica warns below that. Riley et al. (2021)
  give formal sample size calculations for validation studies.
* Validate in each setting where the model would be used. One external validation is evidence about
  one population.
* Check subgroup results again: if the development plan had subgroup columns that exist in the new
  data, the report includes the fairness screen for the validation cohort.
