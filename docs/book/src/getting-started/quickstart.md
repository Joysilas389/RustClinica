# Quick start in Rust

This page trains, evaluates and summarises a model for **in-hospital deterioration within 24 hours**
using the synthetic sample dataset that ships with RustClinica. The full program is
`crates/rustclinica/examples/01_quickstart.rs`.

## 1. Define the study

A `Study` is one dataset, one outcome and one analysis plan.

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/01_quickstart.rs:load}}
```

* `outcome("outcome", "1")` names the binary outcome column and the value that means "the event
  happened".
* `id_columns` marks record identifiers. They are never used as predictors.
* `cv_folds(5)` adds 5-fold cross-validation on the training patients.

When you create a study, RustClinica proposes a plan for the dataset: plausibility rules for
recognised vital signs and labs, the suggested outcome, features, and fairness subgroups. Always
check the plan; [tutorial 7](../tutorials/07-your-own-data.md) shows how.

## 2. Run a model

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/01_quickstart.rs:run}}
```

Output:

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
Fairness flag:     age: sensitivity gap 0.300 (40 to <65 vs 65 to <80)
Fairness flag:     sex: sensitivity gap 0.175 (F vs M)
```

In one call, RustClinica:

1. assessed data quality,
2. set six implausible values to missing, and excluded eight duplicate rows and four rows with no recorded outcome,
3. split the patients 75/25, stratified by outcome,
4. imputed, encoded and scaled using training patients only,
5. trained the model and cross-validated it,
6. evaluated it on the held-out patients,
7. screened performance by sex and age band,
8. explained every prediction.

Each of these steps is a GlassBox record you can inspect.

## 3. Read individual results

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/01_quickstart.rs:metrics}}
```

## What next

* Sensitivity is low at the default threshold of 0.5 because only about 15% of patients deteriorate.
  [Tutorial 7](../tutorials/07-your-own-data.md) shows how to choose a threshold.
* The fairness flags say the intervals overlap, so the gaps may be chance. [Tutorial 4](../tutorials/04-fairness.md)
  explains how to read them.
* Compare model families in [tutorial 3](../tutorials/03-compare-models.md).
