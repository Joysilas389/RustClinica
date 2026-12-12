# Leakage safety

Information leakage, where the model learns from information it would not have at prediction time,
is one of the most common reasons clinical models fail in practice. RustClinica blocks the
mechanical forms of leakage and helps you reason about the rest.

## Enforced by the engine

* **Outcome as predictor:** the run is rejected if the outcome is listed as a feature.
* **Identifiers as predictors:** columns marked as identifiers cannot be features.
* **Preprocessing leakage:** imputation values, category levels and scaling statistics are computed
  from training patients only. They are recomputed inside each cross-validation fold.
* **Test-set reuse:** cross-validation uses training patients only. The test set is evaluated once.

## Your responsibility

The engine cannot know **when** each variable is measured. A lactate ordered *because* a clinician
already suspects deterioration encodes that suspicion. Remove such predictors:

```rust,noplayground
study.drop_features(["lactate"])
```

Ask of every predictor: would this value be available, recorded in the same way, at the moment the
prediction will be made?
