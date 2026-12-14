# ADR 0019: Clinical AutoML

* Status: accepted
* Date: 2026-12-14

## Context

Developing a clinical prediction model involves comparing multiple model families (penalised linear
models, decision trees, tree ensembles, and tabular neural networks) and regularisation settings.
In practice, ad-hoc model selection introduces three recurring clinical research failures:

1. **Data leakage during model comparison:** imputing, scaling, or tuning on the full dataset — or
   splitting repeated patient observations across train and validation folds — inflates apparent
   discrimination and invalidates model rankings.
2. **AUROC-only optimisation:** ranking candidates solely by discrimination rewards overconfident,
   poorly calibrated models and ignores large performance disparities across demographic or clinical
   subgroups.
3. **Opaque auto-deployment:** conventional AutoML tools treat the top-ranked model as a
   production-ready artefact, silently promoting or overwriting models without human clinical,
   statistical, or institutional governance review.

RustClinica already provides six deterministic clinical model families in `rustclinica-ml` (ADR
0010, ADR 0018), leakage-safe stratified and patient-grouped splitting (`rustclinica-features`),
calibration and Brier evaluation, subgroup fairness screening (`rustclinica-bias`), and compile-time
GlassBox source inspection (ADR 0004). Clinical AutoML builds directly on these primitives inside
`rustclinica-engine::automl` with zero new external dependencies.

## Decision

### 1. Leakage-safe multi-family search (`rustclinica_engine::automl`)

* Every candidate in a search shares the exact same cleaning (`CleaningConfig` with
  `default_rules_for`, duplicate removal ignoring `id_columns`, and missing-outcome exclusion),
  deterministic 75/25 train/test split, and `k`-fold cross-validation partition on the training set
  (`cv_folds` in `2..=20`, default `5`).
* When `group_column` is set (or auto-detected for repeated patient identifiers), both the
  train/test split and cross-validation folds use `grouped_split` and `grouped_kfold` so no patient
  appears in both training and validation/test partitions. Otherwise outcome-stratified splits
  (`stratified_split`, `stratified_kfold`) are used.
* Preprocessing (`Imputation::Median`, `add_missing_indicators: true`, `Scaling::Standardize`) is
  refitted **strictly inside each training fold** before transforming validation rows, and refitted
  once on the full training partition before scoring the held-out test set.
* Three deterministic `SearchPreset` grids span all six model families (`LogisticRegression`,
  `ElasticNetLogistic`, `DecisionTree`, `RandomForest`, `GradientBoosting`, `NeuralNet`):
  * `Quick`: 6 fast candidates (one per family; suited for browser WebAssembly and tests).
  * `Standard` (default): 10 balanced candidates across all six families.
  * `Thorough`: 14 candidates exploring wider regularisation, tree depths, and MLP architectures.
* Callers can exclude neural networks (`include_neural_net: false`) or supply an explicit
  `custom_candidates` list to override the preset grid.

### 2. Clinical composite objective (discrimination + calibration)

* `AutoMlObjective` supports three ranking criteria:
  * `ClinicalComposite` (default):
    $$\text{score} = 0.60 \cdot \text{CV AUROC} + 0.25 \cdot (1 - \text{CV Brier}) + 0.15 \cdot (1 - \min(|\text{CV cal slope} - 1|, 1))$$
  * `Auroc`: mean cross-validated AUROC (discrimination only).
  * `Brier`: $1 - \text{CV Brier}$ (overall probabilistic accuracy and calibration).
* Out-of-fold predictions additionally report `cv_auroc_sd`, `cv_auprc`, 10-bin expected calibration
  error (`cv_ece`), and logistic recalibration intercept (`cv_cal_intercept`). Each candidate is
  also refitted on the full training partition and evaluated on the held-out test set (`test_auroc`,
  `test_brier`, `test_ece`, `test_cal_slope`).
* Candidate ranking is strictly deterministic: descending by `objective_score`, tie-broken by
  `cv_auroc` (descending), `cv_brier` (ascending), and `name` (lexicographic).
* Automatic candidate warnings are emitted when out-of-fold calibration slope falls outside
  `[0.70, 1.30]`, when `cv_auroc - test_auroc > 0.05` (potential overfitting), or when logistic
  recalibration fails to converge.

### 3. Subgroup fairness screening

* When `sensitive_columns` are configured (or auto-detected by `AutoMlSpec::detect`, e.g. `age` and
  `sex`), each refitted candidate is screened on the held-out test set via
  `rustclinica_bias::subgroup_analysis` (using clinical age brackets `[40, 65, 80]` for `age` /
  `age_years` and empirical quartiles for other numeric columns).
* The largest assessable subgroup AUROC gap is surfaced directly on the leaderboard as
  `fairness_max_auroc_gap`. Whenever that gap exceeds `rustclinica_bias::FLAG_GAP`, candidate-level
  and (for the rank-1 model) study-level warnings are emitted.

### 4. Strict advisory-only governance boundary

* Clinical AutoML is **strictly advisory**. It ranks candidates and surfaces discrimination,
  calibration, and subgroup fairness trade-offs for human review; it **never** auto-deploys,
  promotes, registers, or overwrites a model, and never mutates the experiment store or production
  configuration.
* Every `AutoMlResult`, Markdown report, leaderboard export, and `automl_rank` GlassBox step embeds
  the mandatory governance notice stating that human clinical, statistical, and institutional
  governance approval — including external validation, calibration audit, and subgroup fairness
  review — is required before any clinical or operational use.

### 5. GlassBox provenance and cross-surface parity

* Execution emits three `@glassbox`-instrumented steps under stage `"automl"`:
  `automl_search_space`, `automl_evaluate`, and `automl_rank`, each embedding its exact compiled
  Rust source from `crates/rustclinica-engine/src/automl.rs`.
* `AutoMlReport` (`AUTOML_SCHEMA_VERSION = 1`) carries deterministic `report_id` and
  `results_sha256` (timings zeroed) that match bit-for-bit across native Rust (`Study::automl`,
  `Study::automl_with`), CLI (`automl-spec`, `automl`, `automl-report`), REST API
  (`/api/v1/automl`, `/api/v1/automl/report`), and WebAssembly (`suggest_automl`,
  `analyze_automl[_parquet]`, `automl_markdown`, `automl_table_export`).

## Consequences

* Researchers can benchmark all six clinical model families in a single reproducible, leakage-safe
  run across native Rust, the CLI, the REST API, and the browser with zero additional crate
  dependencies.
* Calibration and subgroup fairness are elevated alongside AUROC in the default leaderboard rather
  than hidden as an afterthought.
* AutoML stops at an auditable advisory report: selecting a candidate for a full experiment,
  external validation (Tutorial 8), Ed25519 signing (Tutorial 9), or institutional deployment
  remains an explicit human decision.
* Held-out test metrics in `AutoMlReport` remain internal validation on a single 75/25 split;
  external validation on an independent cohort is still required before any clinical claims.
