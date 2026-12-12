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

```text
LASSO kept 7 of 20 features
```

## Choosing the penalty by cross-validation

Picking λ by hand is guesswork. `tune_penalty` lets cross-validation on the training partition
choose it: for each candidate, the model is refitted in every fold (with preprocessing refitted
too) and scored by held-out log loss. The candidate with the lowest mean log loss is used for the
final model. The test set plays no part.

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/03_compare_models.rs:cv_tune}}
```

```text
λ =     0.01  CV log loss 0.3622  CV AUROC 0.760  features 19.4
λ =   0.0251  CV log loss 0.3622  CV AUROC 0.760  features 19.4
λ =   0.0631  CV log loss 0.3621  CV AUROC 0.760  features 19.2
λ =   0.1585  CV log loss 0.3618  CV AUROC 0.760  features 17.2
λ =   0.3981  CV log loss 0.3608  CV AUROC 0.761  features 16.2
λ =        1  CV log loss 0.3593  CV AUROC 0.765  features 12.8
λ =   2.5119  CV log loss 0.3577  CV AUROC 0.766  features 10.4
λ =   6.3096  CV log loss 0.3586  CV AUROC 0.765  features 7.4
λ =  15.8489  CV log loss 0.3632  CV AUROC 0.761  features 6.8
λ =  39.8107  CV log loss 0.3832  CV AUROC 0.738  features 3.8
λ =      100  CV log loss 0.4177  CV AUROC 0.500  features 0.0
Selected λ = 2.5119
Test AUROC with the selected λ: 0.800
```

Read the curve, not only the winner: log loss is almost flat from λ = 0.4 to λ = 6, while the
number of features falls from 16 to 7. A researcher who prefers a shorter model can justify a λ in
that flat region. At λ = 100 every coefficient is zero, so the model predicts the same risk for
everyone (AUROC 0.5). The same works for ridge (`Model::logistic()`, tuning `l2`).

Log loss is the criterion because it rewards well-calibrated risks, not just ranking. The search
is recorded as a GlassBox step (`tune_penalty`). The cross-validated AUROC of the selected penalty
is slightly optimistic, because the same folds chose it; the held-out test AUROC is the honest
estimate.

See [Choosing a model](../guides/choosing-a-model.md) for every setting.
