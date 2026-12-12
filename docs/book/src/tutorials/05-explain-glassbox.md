# 5. Explanations and GlassBox

**Goal:** understand what the model relies on, explain an individual prediction, and inspect exactly
what the software did.

**Program:** `crates/rustclinica/examples/05_explain_glassbox.rs`.

## Global: permutation importance

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/05_explain_glassbox.rs:global}}
```

```text
systolic_bp    AUROC drop 0.055 ± 0.017
age            AUROC drop 0.053 ± 0.020
creatinine     AUROC drop 0.012 ± 0.006
```

Importance is the fall in **test** AUROC when a predictor's values are shuffled, repeated with
different seeds. Correlated predictors share importance, so a low value does not mean clinically
irrelevant.

## Local: one patient

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/05_explain_glassbox.rs:local}}
```

```text
Source row 1094: predicted risk 84.7%
  lactate        +0.994 log-odds
  systolic_bp    +0.978 log-odds
  spo2           +0.831 log-odds
```

The explanation depends on the model:

| Model | Explanation | Exact? |
|---|---|---|
| Logistic, LASSO, elastic net | `Additive`: βⱼ·xⱼ on the log-odds scale | yes |
| Decision tree | `Path`: the rules followed to the leaf | yes |
| Random forest, gradient boosting | `PathAttribution`: the change in prediction at each split, credited to its feature (Saabas) | sums exactly; not a Shapley value |

## GlassBox: the record of what ran

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/05_explain_glassbox.rs:glassbox}}
```

```text
ingest                       0 ->  1208 rows  Import CSV dataset
quality                   1208 ->  1208 rows  Assess data quality
clean                     1208 ->  1196 rows  Clean dataset by explicit rules
split                     1196 ->  1196 rows  Stratified train/test split
...
local_explanations         299 ->   299 rows  Local explanations for test predictions

Method: Minimise the L2-penalised negative log-likelihood ... by Newton–Raphson / IRLS ...
Source that ran (rustclinica_ml::logistic::fit_logistic):
pub fn fit(x: &[Vec<f64>], y: &[f64], l2: f64, max_iter: usize, tol: f64) -> Result<Self> {
...
```
