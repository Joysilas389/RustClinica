# 3. Comparing model families

**Goal:** compare logistic regression with machine-learning models fairly: same patients, same
preprocessing, same split. Then choose for the right reasons.

**Program:** `crates/rustclinica/examples/03_compare_models.rs`.

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/03_compare_models.rs:compare}}
```

```text
Model               CV AUROC     AUROC            95% CI    Brier   Slope
Logistic (ridge)       0.762     0.794       0.712–0.876   0.1045   0.973
LASSO                  0.765     0.800       0.719–0.882   0.1025   1.144
Decision tree          0.719     0.727       0.638–0.816   0.1154   0.690
Random forest          0.754     0.769       0.684–0.855   0.1078   1.154
Gradient boosting      0.748     0.776       0.691–0.860   0.1101   0.842

Highest cross-validated AUROC: LASSO
```

## How to choose

1. **Choose on cross-validated performance**, never on the test set. The test set is for the final,
   honest estimate of the chosen model.
2. **Look at the intervals.** Here every test interval overlaps the others: the data cannot
   distinguish the four best models.
3. **Weigh calibration.** The single tree's slope of 0.69 means overconfident risks.
4. **Prefer the simpler model when performance is similar.** Penalised logistic regression is easier
   to validate, explain, implement and update. This matches the finding of a systematic review that
   machine learning did not outperform logistic regression on average for clinical prediction
   (Christodoulou et al., 2019).

## Tuning a model

Each `Model` constructor returns a plain configuration you can change:

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/03_compare_models.rs:tune}}
```

See [Choosing a model](../guides/choosing-a-model.md) for every setting.
