# ADR 0014: Choosing the penalty by cross-validation

* Status: accepted (2026-12-12)

## Context
Penalised logistic regression is the recommended starting point for clinical prediction models,
but the amount of shrinkage was set by hand. glmnet-style practice chooses it by cross-validation
(Friedman, Hastie and Tibshirani, 2010), and TRIPOD+AI asks that tuning use only development data.

## Decision
* `PipelineConfig.tuning: Option<TuningConfig { penalties }>`, omitted from JSON when unset so
  existing experiment ids are unchanged. It applies to `logistic_regression` (`l2`) and
  `elastic_net_logistic` (`lambda`); other models, or `cv_folds` < 2, are a configuration error.
* `cv::tune_penalty` uses the same outcome-stratified folds as cross-validation. In each fold,
  preprocessing is refitted, then the model is fitted once per candidate and scored on the held-out
  fold by **log loss**, which rewards calibrated risks rather than ranking alone. The lowest mean log
  loss wins (ties go to the larger penalty, the simpler model). A warning is raised when the
  winner is at the edge of the grid.
* The final model is refitted on the whole training partition with the selected penalty; the
  reported cross-validation then describes that model. `ExperimentRecord.tuning` holds the full
  curve (log loss with SD, AUROC, mean number of non-zero coefficients); a GlassBox step
  `tune_penalty` embeds the search code.
* Default grid: eleven values, 10^−2 … 10^2, evenly spaced in log10.

## Consequences
* The cross-validated AUROC of the selected penalty is slightly optimistic (the same folds chose
  it); this is stated in the step's limitations and the UI. Nested cross-validation and the
  one-standard-error rule are possible future options.
* Tuning multiplies training cost by the grid size (11 × k fits); fine for penalised regression,
  not offered for ensembles.
