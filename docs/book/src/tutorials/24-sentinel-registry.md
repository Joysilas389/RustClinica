# 24. Sentinel monitoring, intersectional bias, and model registry

**Goal:** monitor a frozen clinical prediction model on a shifted external deployment cohort with
Sentinel (covariate shift, prediction drift, calibration, and discrimination), audit single-axis
and pairwise intersectional subgroup disparities, enforce mandatory human governance approval in
the Model Registry, and verify GlassBox provenance and deterministic hashes.

**Program:** `crates/rustclinica/examples/24_sentinel_registry.rs`. Run it with
`cargo run --release -p rustclinica --example 24_sentinel_registry`.

This tutorial uses RustClinica's bundled synthetic datasets (`sample_dataset()` and
`external_sample_dataset()`). Every record is synthetic; no row comes from a real patient, and
RustClinica is research software — not a medical device.

## Training a baseline model on the development cohort

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/24_sentinel_registry.rs:train_baseline}}
```

```text
Baseline test AUROC: 0.794  Brier: 0.104  experiment: c9a16f6acd82
```

First we train a frozen baseline model (`ExperimentRecord`) on the development cohort. Sentinel
never modifies or refits this model or its fitted preprocessor; all deployment scoring uses the
frozen pipeline exactly as developed.

## Running advisory Sentinel post-deployment monitoring

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/24_sentinel_registry.rs:run_sentinel}}
```

```text
Sentinel status: action_required  (max feature PSI: 0.203, prediction PSI: 0.047, cal O:E: 1.415)

| Feature | Ref Mean (SD) | Dep Mean (SD) | SMD | KS | PSI | Level |
|---|---|---|---|---|---|---|
| age | 56.87 (19.61) | 64.12 (18.50) | +0.381 | 0.143 | 0.203 | moderate |
| heart_rate | 84.69 (13.83) | 84.67 (13.81) | -0.002 | 0.019 | 0.011 | stable |
| systolic_bp | 126.27 (16.72) | 127.80 (16.46) | +0.092 | 0.058 | 0.021 | stable |
| resp_rate | 17.72 (3.56) | 17.79 (3.39) | +0.020 | 0.022 | 0.022 | stable |
| temperature | 37.02 (0.55) | 37.05 (0.54) | +0.058 | 0.032 | 0.017 | stable |
| spo2 | 95.21 (1.35) | 95.18 (1.28) | -0.024 | 0.040 | 0.010 | stable |
| wbc | 8.75 (3.33) | 8.82 (3.38) | +0.019 | 0.030 | 0.017 | stable |
| lactate | 1.55 (0.60) | 1.56 (0.57) | +0.019 | 0.042 | 0.009 | stable |
| creatinine | 1.37 (0.31) | 1.42 (0.29) | +0.165 | 0.091 | 0.049 | stable |
```

`study.sentinel(baseline.record(), &deployment_csv)` compares the reference cohort against the
deployment cohort across three dimensions:

1. **Covariate shift:** per numeric feature, pooled-SD standardized mean difference (`SMD`),
   two-sample Kolmogorov–Smirnov distance (`KS`), and 10-bin reference-quantile Population
   Stability Index (`PSI`), classified as `stable` (`PSI < 0.10`), `moderate` (`0.10 <= PSI < 0.25`),
   or `significant` (`PSI >= 0.25`). Here `age` shifts older (`56.87 -> 64.12`, `PSI = 0.203`).
2. **Prediction drift & calibration:** 10-bin prediction PSI/KS plus, when deployment outcomes are
   present, deployment AUROC, AUROC delta vs development, Brier score, observed-to-expected ratio
   (`O:E`), and logistic calibration slope. Here `O:E = 1.415` falls outside the default
   `1.0 +/- 0.20` tolerance, escalating the advisory status to `action_required`.
3. **Strict advisory boundary:** Sentinel proposes concrete review actions in `proposed_actions`
   and embeds a mandatory `governance_notice`, but it **never** automatically retrains,
   recalibrates, or redeploys the model. Use `study.sentinel_with(record, deployment_csv, &spec)`
   to customize `SentinelSpec` thresholds.

## Auditing intersectional subgroup bias

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/24_sentinel_registry.rs:intersectional_bias}}
```

```text
Intersectional axes: ["age", "sex"] (11 strata)
Worst-group AUROC: 0.744  AUROC gap: 0.040  Equalized odds gap: 0.224  Disparate impact: 0.097
```

When deployment outcomes and sensitive attributes are present, Sentinel automatically runs
`rustclinica_bias::intersectional_audit` across both single sensitive attributes (`age`, `sex`) and
every pairwise intersection (such as `age=>=70 & sex=F`). Numeric age columns are binned into
`<50`, `50-69`, and `>=70` (other numeric columns into empirical tertiles), while categorical
columns are stratified by observed level. Disparity metrics (`worst_group_auroc`, `auroc_gap`,
`equalized_odds_gap`, `disparate_impact_ratio`, and `max_calibration_oe_dev`) are computed over
strata with at least `min_group_size` patients, surfacing hidden intersectional gaps (here an
equalized odds gap of `0.224` and disparate impact ratio of `0.097`) for clinical review. Use
`monitor.intersectional_table(TableFormat::Markdown | Html | Latex | Csv)` or `monitor.markdown()`
to export publication tables.

## Governing model promotions in the Model Registry

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/24_sentinel_registry.rs:registry_governance}}
```

```text
Unapproved promotion blocked: Governance approval (approver, role, and rationale) is required to promote a model to approved or deployed
Model 'inpatient-deterioration-risk-v1-c9a16f6a' promoted to approved (1 approval(s), 3 audit event(s))
```

`rustclinica_store::registry` tracks versioned `ModelCard`s tied to their `experiment_id`,
`results_sha256`, `intended_use`, and held-out test metrics across an explicit lifecycle:
`draft -> validated -> approved -> deployed -> retired` (any non-retired stage can also be retired).
Two invariants are enforced unconditionally:

* **No stage skipping:** a `draft` model must be promoted to `validated` before `approved`, and
  `approved` before `deployed`; `retired` is terminal.
* **Mandatory human governance approval:** promoting to `approved` or `deployed` without a
  `GovernanceApproval` carrying non-empty `approver`, `role`, and `rationale` is rejected, leaving
  the card unchanged. Every accepted promotion appends an immutable `RegistryEvent` to
  `audit_trail`.

For persistent storage on disk, `ModelRegistry::open(dir)` saves each card atomically as
`<model_id>.card.json` (default `.rustclinica/registry`).

## GlassBox provenance and deterministic reproducibility

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/24_sentinel_registry.rs:provenance}}
```

```text
GlassBox steps: ["sentinel_covariate_shift", "sentinel_prediction_and_calibration", "intersectional_bias_audit", "sentinel_governance_review"]
report_id:      116434508872
results_sha256: 69d303d0fc6b
```

Every Sentinel run records `@glassbox`-instrumented steps (`sentinel_covariate_shift`,
`sentinel_prediction_and_calibration`, `intersectional_bias_audit`, and
`sentinel_governance_review`) with compile-time embedded Rust source and deterministic `report_id`
and `results_sha256` hashes.

## Command line

Sentinel monitoring and the file-backed Model Registry are available directly from `rustclinica`:

```sh
# 1. Train a baseline model and save the experiment record
rustclinica sample > ref.csv
rustclinica sample external > dep.csv
rustclinica run ref.csv > record.json

# 2. Run advisory Sentinel monitoring (full SentinelReport JSON with GlassBox trace)
rustclinica sentinel record.json ref.csv dep.csv > sentinel_report.json

# 3. Render a Markdown report or publication covariate-shift table (markdown, html, latex, csv)
rustclinica sentinel-report record.json ref.csv dep.csv > sentinel_report.md
rustclinica sentinel-report record.json ref.csv dep.csv --format latex > drift_table.tex

# 4. Register a Draft model card in the Model Registry (default dir: .rustclinica/registry)
rustclinica registry register record.json \
  --name "Inpatient Deterioration Risk" \
  --intended-use "Adult inpatient deterioration risk stratification (research use only)"

# 5. List registered cards and promote Draft -> Validated -> Approved (human approval required)
rustclinica registry list
rustclinica registry promote <model_id> --to validated
rustclinica registry promote <model_id> --to approved \
  --approver "Dr. Grace Hopper" \
  --role "Clinical Safety Officer" \
  --rationale "Reviewed external Sentinel drift, calibration O:E, and intersectional bias."
```

The REST API exposes the identical engine at `POST /api/v1/sentinel`,
`POST /api/v1/sentinel/report`, `POST /api/v1/registry/card`, and `POST /api/v1/registry/promote`
(returning HTTP 422 when mandatory approval is omitted for `approved` or `deployed`).

## Web workspace

In the browser web app, the **Sentinel & Registry** workspace executes the identical Rust engine
via WebAssembly (`analyze_sentinel`, `sentinel_markdown`, `sentinel_table_export`,
`registry_create_card`, `registry_promote_card`) so patient cohorts stay on your device:

* **Sentinel drift & calibration monitor:** compare the active trained model's reference cohort
  against an uploaded or bundled external deployment cohort, configure `SentinelSpec` thresholds,
  inspect per-feature PSI/KS/SMD shift tables, prediction drift, `O:E` calibration, and advisory
  proposed actions, and export Markdown/HTML/LaTeX/CSV reports.
* **Intersectional bias explorer:** inspect single-axis and pairwise intersectional strata
  (AUROC, Brier, `O:E`, TPR, FPR, selection rate), worst-group AUROC, equalized odds gap, and
  disparate impact warnings, with direct table export and GlassBox step inspection.
* **Governed Model Registry:** register a `Draft` `ModelCard` from the active experiment, advance
  it through `Validated`, `Approved`, `Deployed`, and `Retired` with mandatory human approver
  name, role, and rationale for `Approved`/`Deployed`, and inspect the append-only audit trail.

## Limitations and disclaimer

All outputs above come from **synthetic datasets** generated for software verification and
teaching. Sentinel monitoring and intersectional bias screening are strictly advisory and never
automatically retrain, recalibrate, or redeploy clinical models; any model update or clinical
deployment requires independent validation and documented human governance approval (see
[ADR 0022](https://github.com/Joysilas389/RustClinica/blob/main/docs/adr/0022-phase4-bias-sentinel-registry.md)).
