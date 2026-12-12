# The clinical prediction workflow

Every RustClinica experiment runs the same ordered pipeline. Each step is a GlassBox record with
the step id shown here.

| # | Step id | What happens | Fitted on |
|---|---|---|---|
| 1 | `ingest` | Read CSV or Parquet. Infer numeric or categorical columns and make missing values explicit. | – |
| 2 | `quality` | Find missingness, duplicates, plausibility violations and far-out values. Nothing is changed. | – |
| 3 | `clean` | Apply the cleaning plan: implausible values become missing (or rows are excluded), duplicates and rows without an outcome are excluded. | – |
| 4 | `split` | Stratified train/test split by outcome, seeded. | – |
| 5 | `impute` | Median (or mean) imputation, optional missing-value indicators. | training patients |
| 6 | `encode` | One-hot encoding of categorical predictors, with an explicit missing level. | training patients |
| 7 | `scale` | Standardisation of numeric predictors. | training patients |
| 8a | `tune_penalty` | Optional: choose the penalty by cross-validated log loss. | training folds |
| 8b | `train` | Fit the chosen model. | training patients |
| 9 | `cross_validate` | k-fold CV on training patients, refitting steps 5 to 8 inside each fold. | training folds |
| 10 | `evaluate_train`, `evaluate_test` | Discrimination, classification at a threshold and calibration, with intervals. | – |
| 11 | `subgroup_performance` | Fairness screen on test patients. | – |
| 12 | `permutation_importance` | Global importance on test patients. | – |
| 13 | `local_explanations` | An explanation for every test prediction. | – |

The order is fixed on purpose. Data cannot be split after preprocessing, and the test set cannot
influence any fitted statistic. Prediction-study guidance (TRIPOD+AI) requires exactly this
separation.

## External validation

After development, the same frozen pipeline can be applied to a new cohort with
`Experiment::validate` (or `rustclinica validate`). It runs `ingest`, `quality` and `clean` with the
development rules, then `apply_frozen_preprocessing` (the development fill values, encodings and
scaling; nothing re-fitted), `evaluate_validation`, `case_mix` and, when subgroup columns exist,
`subgroup_performance`. See [tutorial 8](../tutorials/08-external-validation.md).

## Analysis plan

The plan is a `PipelineConfig`: plain, serialisable data. Everything that affects results is in it,
including the seed. The same plan on the same data always gives the same results. See the
[configuration reference](../guides/configuration.md).
