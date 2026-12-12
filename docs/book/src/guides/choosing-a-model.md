# Choosing a model

RustClinica deliberately offers a small set of model families: the ones most used, compared and
reported in clinical prediction research. It is not a general model zoo. Every family produces
predicted risks, is evaluated the same way (AUROC with a confidence interval, Brier score,
calibration slope and intercept, cross-validated AUROC) and records the real Rust source that ran
in its GlassBox step.

| Family | Constructor | Interpretable as | When it is a good default |
|---|---|---|---|
| Ridge logistic regression | `Model::logistic()` | odds ratios | Almost always: the reference model |
| LASSO / elastic net | `Model::lasso(λ)`, `Model::elastic_net(λ, α)` | odds ratios, with variable selection | Many candidate predictors, a shorter model is wanted |
| Decision tree (CART) | `Model::decision_tree()` | a flowchart of rules | Communicating a simple rule; rarely the most accurate |
| Random forest | `Model::random_forest()` | path attributions, permutation importance | Interactions and non-linear effects are expected |
| Gradient boosting | `Model::gradient_boosting()` | path attributions, permutation importance | Larger datasets with complex structure |

## What the literature says

* **Start with penalised logistic regression.** Systematic reviews have found no average
  performance benefit of machine learning over logistic regression for clinical prediction
  models (Christodoulou et al., 2019). TRIPOD+AI (Collins et al., 2024) applies the same reporting
  standard to every family, so a regression benchmark is the honest comparison point.
* **Shrinkage reduces overfitting.** Ridge and LASSO penalties shrink coefficients towards zero,
  which improves calibration in new patients, particularly when events per candidate predictor
  are few (Riley et al., 2019).
* **Tree ensembles** (Breiman, 2001; Friedman, 2001; Chen and Guestrin, 2016) can capture
  interactions without them being specified, but need more data, and their calibration must be
  checked: look at the calibration slope, not only AUROC.
* **Single trees** are easy to read but unstable: small changes to the data can change the tree.

Full references are in the [bibliography](../reference/bibliography.md).

## Settings

Every constructor returns a `ModelConfig`, a plain enum you can adjust with struct-update syntax
or by matching on it. In JSON plans (CLI, REST API, web app) the same settings appear under
`"model"` with a `"type"` tag.

### Ridge logistic regression — `"type": "logistic_regression"`

Fitted by Newton–Raphson. The objective is the negative log-likelihood plus (λ/2)‖β‖², with the
intercept unpenalised, on standardised features.

| Field | Default | Meaning |
|---|---|---|
| `l2` | 1.0 | Ridge penalty λ. 0 gives unpenalised maximum likelihood. |
| `max_iter` | 100 | Newton iterations before giving up (the record says if it converged). |
| `tol` | 1e-8 | Convergence tolerance on the change in coefficients. |

### LASSO and elastic net — `"type": "elastic_net_logistic"`

Fitted by IRLS with coordinate descent (Friedman, Hastie and Tibshirani, 2010). The penalty is
λ·[α‖β‖₁ + (1 − α)/2·‖β‖²] on the same scale as the ridge model, so α = 0 reproduces the ridge
fit.

| Field | Default | Meaning |
|---|---|---|
| `lambda` | (you choose) | Penalty strength. Larger values keep fewer features. `Model::all()` uses 5.0. |
| `alpha` | 1.0 for `lasso` | Mixing: 1 is the LASSO, 0 is ridge. |
| `max_iter` | 100 | Outer IRLS iterations. |
| `tol` | 1e-7 | Convergence tolerance. |

The experiment's GlassBox step reports how many coefficients are non-zero. To choose λ (or the
ridge `l2`), use `Study::tune_penalty(Model::penalty_grid())`, or `"tuning": {"penalties": [...]}`
in a JSON plan: cross-validation on the training partition picks the value with the lowest held-out
log loss ([tutorial 3](../tutorials/03-compare-models.md#choosing-the-penalty-by-cross-validation)).
Never tune on the test set.

### Decision tree — `"type": "decision_tree"`

CART with Gini impurity.

| Field | Default | Meaning |
|---|---|---|
| `max_depth` | 4 | Maximum number of splits from root to leaf. |
| `min_samples_leaf` | 20 | Fewest training patients in any leaf. |

### Random forest — `"type": "random_forest"`

Bootstrap samples of patients and a random subset of features at each split. The record includes
the out-of-bag AUROC, an internal estimate that uses no test data.

| Field | Default | Meaning |
|---|---|---|
| `n_trees` | 100 | Number of trees. |
| `max_depth` | 6 | Depth of each tree. |
| `min_samples_leaf` | 5 | Fewest training patients in any leaf. |
| `max_features` | round(√p) | Features tried at each split (omit for the default). |
| `seed` | 20260101 | Seed for bootstrap and feature sampling; part of the experiment id. |

### Gradient boosting — `"type": "gradient_boosting"`

Shallow trees fitted in sequence to the logistic-loss gradient, with Newton leaf values
(L2 leaf penalty 1) and row subsampling.

| Field | Default | Meaning |
|---|---|---|
| `n_estimators` | 100 | Boosting rounds. |
| `learning_rate` | 0.05 | Shrinkage applied to each tree. Lower needs more rounds. |
| `max_depth` | 2 | Depth of each tree (2 allows pairwise interactions). |
| `min_samples_leaf` | 20 | Fewest training patients in any leaf. |
| `subsample` | 0.8 | Fraction of training rows used per round. |
| `seed` | 20260101 | Seed for row sampling. |

## Explanations by family

* Logistic models report coefficients on the standardised scale; a local explanation splits the
  log-odds exactly into intercept plus coefficient × value for each feature.
* A single tree explains a prediction by the rules on the path to its leaf.
* Random forests and gradient boosting report path attributions (the change in predicted value
  along each decision path, summed over trees). Global importance for every family is permutation
  importance on the test set, which measures reliance on a feature, not causation.

See [Explanations and GlassBox](../tutorials/05-explain-glassbox.md).
