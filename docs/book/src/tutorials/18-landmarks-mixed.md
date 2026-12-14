# 18. Landmark datasets and mixed models

**Goal:** turn repeated observations into a dataset that a deterioration model can learn from
without seeing the future, train on it with each patient kept whole, and describe a laboratory
value measured again and again in the same patients.

**Program:** `crates/rustclinica/examples/18_landmarks_mixed.rs`. Run it with
`cargo run -p rustclinica --example 18_landmarks_mixed`.

The data is a synthetic inpatient course: 300 adults observed every 4–8 hours (every 2–3 hours
once they start to worsen) for up to five days from admission. The columns are `patient_id`,
`hours` since admission, `age`, `sex`, `heart_rate`, `resp_rate`, `sbp`, `lactate` (measured on
about a third of rounds, most rounds once a patient is unwell), `creatinine` and
`deteriorated`, which is 1 on the row where a patient deteriorates; observation stops there.
Everyone else is observed until discharge. Get the file with
`rustclinica sample inpatient > inpatient.csv`, or open **Landmarks & Mixed Models** in the web
app and choose **synthetic inpatient courses**. No row is a real person.

## Why landmarks

A model that uses a whole stay to predict an event in that stay learns from values recorded
after the event began: it looks excellent and is useless at the bedside. A landmark dataset
asks the bedside question instead: *at 24 hours after admission, for a patient who has not
deteriorated and is still here, what is the chance of deterioration in the next 24 hours?*
Each row uses only what was known at its landmark, and the outcome comes from the window after
it (van Houwelingen 2007).

## The design

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/18_landmarks_mixed.rs:design}}
```

```text
patient: patient_id, time: hours, event: deteriorated
predictors: ["heart_rate", "resp_rate", "sbp", "lactate", "creatinine"]
baseline: ["age", "sex"]
```

`landmark_spec` finds the patient, time and event columns by name. Columns that never change
within a patient become baseline columns; the other numeric columns are time-varying
predictors. Numeric times are used as recorded (here, hours since admission); date-times count
from each patient's first observation (`time_origin`). With an event-time column instead of a
flag, set `event` to `EventSource::Time`.

## Building the rows

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/18_landmarks_mixed.rs:build}}
```

```text
 24 h: 243 rows, 25 events; 17 had the event before, 0 had left, 40 left during the horizon
 48 h: 144 rows, 20 events; 42 had the event before, 40 had left, 74 left during the horizon
 72 h:  66 rows, 10 events; 62 had the event before, 114 had left, 58 left during the horizon
leakage audit passed: 2002 values used, 4097 later values ignored, latest used 0.0 h after its landmark
```

At each landmark L:

* a patient whose event came at or before L is **not at risk** and gives no row;
* a patient no longer observed at L (discharged) gives no row;
* everyone else gives one row. Its features summarise each predictor over the values recorded
  at or before L (here only the last 24 hours): the last value and the hours since it, the
  mean, minimum, maximum, least-squares slope per hour and the number of values. A blank is not
  a value. Baseline columns come from the first row with a value;
* the outcome is 1 if the event falls in (L, L + 24 h], 0 if the patient is still observed at
  L + 24 h without it. A patient who leaves during the horizon has an unknown outcome and is
  excluded and counted (`Censoring::Exclude`). If leaving means the event can no longer happen
  (discharge alive, for in-hospital deterioration), `Censoring::Negative` counts them as 0.

The **leakage audit** is computed as the rows are built: no row may use a value after its
landmark, no row may have its event at or before its landmark, and no patient may sit in both
the training and the test partition. It is in the GlassBox trace as step `landmark_build`, and
the web app shows it as a table of checks.

The dataset has 41 columns: `patient_id`, `landmark_hours`, `age`, `sex`, 35 features named
`<predictor>_<summary>` (`heart_rate_last`, `lactate_slope_per_hour`, …), the outcome
`event_within_24h` and `split`, a patient-grouped train/test assignment for use in other tools.
`rustclinica landmark-data inpatient.csv > landmarks.csv` writes it.

## Training with patients kept whole

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/18_landmarks_mixed.rs:model}}
```

```text
AUROC on held-out patients: 0.815
```

A patient contributes up to three rows, and rows of one patient are alike. If they were split
at random, the test set would contain patients the model had already seen. `Landmarks::study`
returns a study on the landmark dataset with the patient column as the **group column**
(`Study::group_by`): the train/test split holds out whole patients and the cross-validation
folds keep each patient in one fold. The GlassBox `split` step reports `groups_in_both: 0`.
`inspect` and the CLI suggest the group column whenever an identifier repeats, and the web app's
**Model this dataset** button opens Experiment Design with it set.

Counts and hours since the last value reflect how often staff measured, which follows clinical
concern. They are legitimate at the bedside but differ between hospitals; check how much a
model leans on them before taking it elsewhere.

## A mixed model of creatinine

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/18_landmarks_mixed.rs:mixed}}
```

```text
(Intercept)    0.55159 (95% CI 0.43631 to 0.66686)
hours          0.00113 (95% CI 0.00059 to 0.00168)
age            0.00631 (95% CI 0.00457 to 0.00805)
SD of Intercept  0.2358
SD of hours      0.0045
SD of Residual   0.0885
```

Creatinine is measured about 13 times per patient. An ordinary regression would treat those as
independent observations and overstate its precision. The linear mixed model gives each
patient their own level (random intercept) and, here, their own rate of change per hour
(random slope):

* **fixed effects** describe the average patient: creatinine is 0.0063 mg/dL higher per year of
  age (the simulation used 0.006);
* **variance components** describe how patients differ: the SD of patient levels is 0.24 mg/dL,
  of slopes 0.0045 per hour, and the measurement-to-measurement SD is 0.09;
* each patient's own deviation (a BLUP) has a conditional error, shown in the web app as a
  ranked caterpillar plot; predictions are shrunk toward the average, more so for patients with
  few measurements.

Estimation is by restricted maximum likelihood (REML) by default, which gives unbiased variance
components. Use `MixedMethod::Ml` to compare models that differ in their fixed effects by
likelihood, AIC or BIC. Tests and intervals are Wald z; with fewer than about 50 groups they are
too narrow and the result says so.

## The intraclass correlation

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/18_landmarks_mixed.rs:icc}}
```

```text
ICC: 0.824
```

With a random intercept only, 82% of the variation in creatinine lies between patients. The
average change per hour also differs between the two models (negative here, positive with
random slopes): the deteriorating patients, whose creatinine rises, are observed for shorter
times, and how the model treats each patient's own trend changes the average. When a time
effect is the question, let it vary by patient.

## Checking against statsmodels

`crates/rustclinica-stats/reference/generate_mixed.py` fits the same random-intercept and
random-slope models with statsmodels `MixedLM` by REML and ML. RustClinica matches the fixed
effects to 1e-5, the random-effect covariance and residual variance to 2e-4 and the
log-likelihood to 1e-8. Fixed-effect standard errors are the model-based
σ²(XᵀV⁻¹X)⁻¹ (as lme4 reports them), checked to 1e-4.

## Reproduce from the command line

```sh
rustclinica sample inpatient > inpatient.csv
rustclinica landmark-spec inpatient.csv > landmark.json   # edit landmarks, horizon, look-back
rustclinica landmark-report inpatient.csv landmark.json
rustclinica landmark-data inpatient.csv landmark.json > landmarks.csv
rustclinica run landmarks.csv
rustclinica mixed-spec inpatient.csv > mixed.json
rustclinica mixed-report inpatient.csv mixed.json
```

Every report has a deterministic id and a results hash, so the same data and specification give
the same numbers in the CLI, the API and the browser.
