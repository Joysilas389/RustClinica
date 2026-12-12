# 1. Your first prediction model

**Goal:** predict in-hospital deterioration within 24 hours from admission data, and read the
results the way a clinical prediction paper would report them.

**Program:** `crates/rustclinica/examples/01_quickstart.rs`. Run it with
`cargo run -p rustclinica --example 01_quickstart`.

## The data

The synthetic sample has 1,208 admissions, with age, sex, admission type, diabetes, vital signs
(heart rate, systolic blood pressure, respiratory rate, temperature, SpO₂) and labs (white cell
count, lactate, creatinine). About 15% of patients deteriorate. It was generated from a documented
logistic model, and deliberately includes data problems: implausible values, duplicates, missing
outcomes and about 17% missing lactate. No real patient is represented.

## Define and run the study

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/01_quickstart.rs:load}}

{{#include ../../../../crates/rustclinica/examples/01_quickstart.rs:run}}
```

## Read the summary

```text
Logistic (ridge) · experiment c9a16f6acd82
Test patients: 299 (outcome prevalence 14.7%)
AUROC:             0.794 (95% CI 0.712–0.876)
CV AUROC (train):  0.762
Brier score:       0.1045
Calibration slope: 0.973
Sensitivity:       0.205 (0.112–0.345) at threshold 0.5
Specificity:       0.980 (0.955–0.992)
Top features:      systolic_bp, age, creatinine, wbc, diabetes=yes
```

* **AUROC 0.794 (0.712–0.876):** good discrimination, with a wide interval because the test set has
  only 44 events.
* **CV AUROC 0.762:** cross-validation on training patients agrees, so this is not one lucky split.
* **Calibration slope 0.97:** predicted risks are about right in spread (1 is ideal).
* **Sensitivity 0.205 at threshold 0.5:** at this threshold the model flags few patients. For a rare
  outcome a lower threshold is usually needed (see tutorial 7).

## Access results programmatically

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/01_quickstart.rs:metrics}}
```

`Experiment` also gives you `train()` and `test()` (the full `Evaluation`, including the ROC curve
and calibration table), `top_features(n)`, `fairness()`, `warnings()`, `steps()` and `to_json()`.
