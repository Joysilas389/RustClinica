# 21. Clinical AutoML

**Goal:** run a leakage-safe, multi-family Clinical AutoML search across all six model families,
rank candidates with a calibration-aware clinical composite objective, screen held-out subgroup
fairness gaps, and verify GlassBox provenance and bit-for-bit reproducibility — within a strict
advisory-only governance boundary.

**Program:** `crates/rustclinica/examples/21_automl.rs`. Run it with
`cargo run --release -p rustclinica --example 21_automl`.

This tutorial uses RustClinica's built-in synthetic inpatient deterioration dataset
(`rustclinica::sample_dataset()`, 1,208 simulated rows before cleaning). Every row is synthetic;
no row is a real person, and RustClinica is research software — not a medical device.

## Detecting and configuring a search specification

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/21_automl.rs:detect_spec}}
```

```text
Outcome: outcome (positive=1), preset=Quick, objective=ClinicalComposite, sensitive=["age", "sex"]
```

`Study::automl_spec()` inspects the dataset and proposes a starting `AutoMlSpec`:

* **Outcome and identifiers:** detects the binary outcome column, its positive class, and
  identifier columns excluded from predictors and duplicate checks.
* **Patient grouping:** when a patient or cluster identifier repeats across rows, `group_column` is
  populated automatically so both the 75/25 train/test split and the `k`-fold cross-validation
  splits keep each patient's rows together (`grouped_split` and `grouped_kfold`).
* **Fairness screening:** populates `sensitive_columns` (here `["age", "sex"]`) so every candidate
  is screened on the held-out test set via `rustclinica-bias`.
* **Search budget (`SearchPreset`):** `Quick` (6 candidates, one per model family), `Standard` (10
  candidates, default), or `Thorough` (14 candidates). You can also set `include_neural_net =
  false` or provide `custom_candidates` to evaluate an explicit grid.

## Running the leakage-safe search

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/21_automl.rs:run_search}}
```

```text
Top advisory candidate: Clinical MLP [16] ReLU (Neural network) — Clinical composite score 0.8144 (CV AUROC 0.765 ± 0.065, CV Brier 0.1128, cal slope 0.89, test AUROC 0.775; max subgroup AUROC gap 0.182). Review calibration, subgroup gaps, and clinical interpretability before selecting a model.
Governance: Advisory ranking only — RustClinica Clinical AutoML never auto-deploys, promotes, or overwrites a model. Human clinical, statistical, and institutional governance approval (including external validation, calibration audit, and subgroup fairness review) is required before any clinical or operational use.
Advisory #1: Clinical MLP [16] ReLU (Neural network) — CV AUROC 0.765 ± 0.065, Brier 0.1128, cal slope 0.89, test AUROC 0.775
```

Every candidate is evaluated under identical, leakage-safe conditions:

1. **Shared cleaning and split:** default physiological plausibility rules, duplicate removal, and
   a deterministic 75/25 split (patient-grouped when `group_column` is set, otherwise
   outcome-stratified).
2. **Per-fold preprocessing refit:** median imputation, missingness indicators, and standardisation
   are fitted strictly inside each training fold before scoring validation rows.
3. **Clinical composite objective:** by default (`AutoMlObjective::ClinicalComposite`), candidates
   are ranked by:
   `0.60 * cv_auroc + 0.25 * (1 - cv_brier) + 0.15 * (1 - min(|cv_cal_slope - 1|, 1))`
   so discrimination, probabilistic accuracy, and calibration slope are balanced together. You can
   also choose `AutoMlObjective::Auroc` or `AutoMlObjective::Brier`.
4. **Advisory-only governance:** Clinical AutoML never auto-deploys, promotes, or overwrites a
   model. Every report and leaderboard carries the mandatory governance notice, and candidates
   receive automatic warnings when calibration slope falls outside `[0.70, 1.30]`, when
   `cv_auroc - test_auroc > 0.05`, or when the held-out subgroup AUROC gap exceeds `0.10`.

## Inspecting the candidate leaderboard

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/21_automl.rs:leaderboard}}
```

```text
| Rank | Candidate | Family | Score | CV AUROC (SD) | CV AUPRC | CV Brier | CV ECE | Cal Slope | Test AUROC | Max Fairness Gap |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Clinical MLP [16] ReLU | Neural network | 0.8144 | 0.765 (0.065) | 0.344 | 0.1128 | 0.0221 | 0.89 | 0.775 | 0.182 |
| 2 | Random Forest (30 trees) | Random forest | 0.7975 | 0.734 (0.057) | 0.330 | 0.1129 | 0.0235 | 0.90 | 0.771 | 0.182 |
| 3 | Logistic (L2=1.0) | Logistic regression | 0.7966 | 0.764 (0.055) | 0.379 | 0.1105 | 0.0219 | 0.77 | 0.761 | 0.181 |
| 4 | ElasticNet (λ=0.05, α=0.5) | Elastic net | 0.7910 | 0.759 (0.052) | 0.375 | 0.1110 | 0.0226 | 0.75 | 0.762 | 0.183 |
| 5 | Gradient Boosting (25 trees) | Gradient boosting | 0.7811 | 0.736 (0.046) | 0.318 | 0.1155 | 0.0297 | 0.79 | 0.794 | 0.126 |
| 6 | CART (depth 4) | Decision tree | 0.7149 | 0.701 (0.027) | 0.277 | 0.1257 | 0.0642 | 0.51 | 0.746 | 0.109 |

Objective: Clinical composite.

Advisory ranking only — RustClinica Clinical AutoML never auto-deploys, promotes, or overwrites a model. Human clinical, statistical, and institutional governance approval (including external validation, calibration audit, and subgroup fairness review) is required before any clinical or operational use.
```

Notice how the leaderboard exposes trade-offs that a single metric would hide: `Logistic (L2=1.0)`
achieves the lowest CV Brier (`0.1105`) and highest CV AUPRC (`0.379`) with full linear
interpretability, `Gradient Boosting` achieves the highest held-out test AUROC (`0.794`) with a
smaller subgroup fairness gap (`0.126`), while `Clinical MLP [16] ReLU` leads on the composite
score (`0.8144`) because its out-of-fold calibration slope (`0.89`) is closer to `1.0`. Use
`automl.leaderboard_table(TableFormat::Latex | TableFormat::Html | TableFormat::Csv)` or
`automl.markdown()` to export publication-ready tables.

## GlassBox provenance and reproducibility

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/21_automl.rs:provenance}}
```

```text
GlassBox automl steps: ["automl_search_space", "automl_evaluate", "automl_rank"]
report_id:      4b9f260bd282
results_sha256: 1e9a03d58cf6
```

Every Clinical AutoML run records three `@glassbox` steps under stage `"automl"`
(`automl_search_space`, `automl_evaluate`, `automl_rank`), each embedding the exact compiled Rust
source from `crates/rustclinica-engine/src/automl.rs`, plus deterministic `report_id` and
`results_sha256` hashes that match bit-for-bit across native Rust, the CLI, the REST API, and
WebAssembly.

## Command line

Three subcommands expose the same engine from the terminal (accepting `.csv` or `.parquet`):

```sh
# 1. Inspect and optionally edit the auto-detected AutoML specification
rustclinica automl-spec examples/data/synthetic_deterioration.csv > automl.json

# 2. Run Clinical AutoML and write the full JSON report (including GlassBox trace)
rustclinica automl examples/data/synthetic_deterioration.csv automl.json --preset quick > automl_report.json

# 3. Render a Markdown report or a publication-ready leaderboard table (markdown, html, latex, csv)
rustclinica automl-report examples/data/synthetic_deterioration.csv --preset quick > automl_report.md
rustclinica automl-report examples/data/synthetic_deterioration.csv --preset quick --format latex > leaderboard.tex
```

The REST API exposes the same workflow at `POST /api/v1/automl` (returning `AutoMlReport` JSON)
and `POST /api/v1/automl/report` (returning `text/markdown`).

## Web workspace

In the browser web app, the **Clinical AutoML** workspace executes the identical Rust engine via
WebAssembly (`suggest_automl`, `analyze_automl`, `analyze_automl_parquet`, `automl_markdown`,
`automl_table_export`) so loaded datasets never leave your device:

* **Configure the search:** choose a search preset (`Quick`, `Standard`, or `Thorough`), ranking
  objective (`Clinical composite`, `CV AUROC`, or `CV Brier`), number of cross-validation folds,
  sensitive subgroup columns, and whether to include tabular neural networks.
* **Review the advisory leaderboard:** compare CV AUROC (with SD), CV AUPRC, Brier score, ECE,
  calibration slope, held-out test AUROC, and maximum subgroup fairness gap side by side, together
  with candidate warnings and the persistent advisory-only governance banner.
* **Export and audit:** download the full Markdown report or leaderboard table (Markdown, HTML,
  LaTeX, CSV) and inspect the `automl_search_space`, `automl_evaluate`, and `automl_rank` GlassBox
  steps.

## Limitations and disclaimer

The numbers above come from a **synthetic dataset** generated for software verification and
teaching. They do not represent clinical performance on real patients. Held-out test metrics inside
an AutoML report are internal validation on a single split; before using any candidate model in a
clinical research study, run a full experiment with external validation, calibration audit, and
institutional governance review (see [Tutorial 8](08-external-validation.md) and
[ADR 0019](https://github.com/Joysilas389/RustClinica/blob/main/docs/adr/0019-clinical-automl.md)).
