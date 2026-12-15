# ADR 0022: Phase 4 — Bias Intelligence, Sentinel Monitoring & Model Registry

* Status: accepted
* Date: 2026-12-15

## Context

Clinical prediction models do not remain valid merely because they achieved strong held-out
discrimination during development. Once a model is evaluated on a new site or temporal window,
three governance and safety failure modes routinely emerge:

1. **Hidden intersectional subgroup failures:** marginal subgroup checks (for example, `sex` alone
   or `age` alone) can mask severe performance degradation in a pairwise intersection (such as older
   female patients, `sex=F & age=>=70`) when opposing disparities cancel out across marginal groups.
2. **Silent post-deployment drift and miscalibration:** shifts in patient case-mix, clinical coding,
   or laboratory protocols alter covariate distributions, predicted risk distributions, and
   observed-to-expected (`O:E`) event calibration. Automated "self-healing" pipelines that silently
   retrain, recalibrate, or redeploy clinical models violate clinical safety governance and
   regulatory traceability.
3. **Uncontrolled model promotion:** without versioned model cards, explicit lifecycle states,
   human sign-off gates, and an append-only audit trail, research models can drift into clinical
   use without documented intended use, validation evidence, or accountable clinical governance
   approval.

RustClinica already enforces a single deterministic execution engine across Rust, CLI, REST API,
and WebAssembly (`rustclinica-engine`), marginal subgroup fairness screening (`rustclinica-bias`),
compile-time GlassBox source inspection (ADR 0004), and integrity-checked experiment storage
(`rustclinica-store`). Phase 4 extends these foundations with intersectional bias intelligence,
strictly advisory Sentinel post-deployment monitoring, and a governed Model Registry.

## Decision

### 1. Intersectional subgroup bias intelligence (`rustclinica_bias::intersectional`)

* Add `crates/rustclinica-bias/src/intersectional.rs` to evaluate clinical model discrimination,
  calibration, equalized odds, and disparate impact across both single sensitive attributes and
  every pairwise intersection of sensitive attributes (`intersectional_audit`).
* Define structured contracts:
  * `IntersectionalStratum { axes, label, n, events, prevalence, mean_predicted, calibration_oe?,
    auroc?, brier, tpr?, fpr?, selection_rate }`.
  * `IntersectionalAudit { threshold, min_group_size, axes, strata, worst_group_auroc?, auroc_gap?,
    equalized_odds_gap?, disparate_impact_ratio?, max_calibration_oe_dev?, warnings }`.
* Stratification rules:
  * Numeric columns whose names contain `"age"` (case-insensitive) are binned into `<50`, `50-69`,
    and `>=70`; other numeric columns are split at empirical tertiles; categorical columns are
    stratified directly by observed level (with explicit missing-value grouping).
  * Disparity summaries (`worst_group_auroc`, `auroc_gap`, `equalized_odds_gap = max(TPR gap,
    FPR gap)`, `disparate_impact_ratio = min(selection_rate) / max(selection_rate)`, and
    `max_calibration_oe_dev`) are computed only over assessable strata with `n >= min_group_size`,
    while smaller strata remain visible in `strata` with an advisory warning.
  * Advisory screening thresholds emit warnings when `auroc_gap > 0.10`,
    `equalized_odds_gap > 0.10`, `disparate_impact_ratio < 0.80` (four-fifths guideline), or
    `max_calibration_oe_dev > 0.20`.
* Record a `@glassbox`-instrumented step (`intersectional_bias_audit`, stage `"fairness"`) backed
  by `compute_intersectional_audit` in `crates/rustclinica-bias/src/intersectional.rs`. Flagged
  disparities are strictly advisory prompts for clinical and data investigation, never automated
  pass/fail gates or model modifications.

### 2. Sentinel post-deployment monitoring (`rustclinica_engine::sentinel`)

* Implement `crates/rustclinica-engine/src/sentinel.rs` to monitor a **frozen** `ExperimentRecord`
  by comparing a `reference` cohort against a `deployment` cohort (`analyze_sentinel_source`,
  `analyze_sentinel_csv`) without refitting the preprocessor or model.
* Configurable thresholds (`SentinelSpec`, with defaults):
  * `psi_warn = 0.10` (`DriftLevel::Moderate`), `psi_alert = 0.25` (`DriftLevel::Significant`).
  * `max_auroc_drop = 0.05` relative to development test AUROC.
  * `calibration_oe_tolerance = 0.20` (deviation of `O:E` from `1.0`).
  * `min_group_size = 15` for intersectional bias gap calculations.
* Monitoring signals (`SentinelResult`):
  * **Covariate shift (`FeatureDrift`):** per numeric model feature, reference/deployment mean and
    SD, pooled-SD standardized mean difference (`smd`), two-sample Kolmogorov–Smirnov distance
    (`ks_stat`), 10-bin reference-quantile Population Stability Index (`psi`), and `DriftLevel`
    (`stable`, `moderate`, `significant`).
  * **Prediction & calibration drift:** 10-bin prediction `prediction_psi`, `prediction_ks`,
    reference vs deployment mean predicted risk, and — when deployment outcome labels are present
    — deployment AUROC, `auroc_delta`, Brier score, observed-to-expected ratio `calibration_oe`,
    and logistic `calibration_slope`.
  * **Intersectional bias audit:** when deployment outcomes and sensitive columns are present
    (configured `record.config.subgroups` or auto-detected `sex`, `gender`, `age`, `ethnicity`,
    `race`), runs `intersectional_audit` directly on the deployment predictions.
  * **Advisory status synthesis (`SentinelStatus`):**
    * `action_required` if any feature PSI ≥ `psi_alert`, `prediction_psi` ≥ `psi_alert`,
      `auroc_delta < -max_auroc_drop`, or `|calibration_oe - 1.0| > calibration_oe_tolerance`.
    * `watch` if moderate covariate/prediction shift or intersectional bias flags are present.
    * `stable` otherwise.
* **Strict governance boundary:** Sentinel is **strictly advisory**. It proposes concrete review
  actions (`proposed_actions`) and embeds a mandatory `governance_notice` in every `SentinelResult`
  and Markdown report (`sentinel_report_markdown`). It **never** automatically retrains,
  recalibrates, or redeploys a clinical model.
* **GlassBox provenance & determinism:** `SentinelReport` (`SENTINEL_SCHEMA_VERSION = 1`) carries
  `report_id` (SHA-256 of frozen model `results_sha256`, reference/deployment hashes, canonical
  `SentinelSpec`, and `ENGINE_VERSION`), `results_sha256` (`sentinel_hash` with timings zeroed),
  and four `@glassbox`-instrumented steps: `sentinel_covariate_shift`,
  `sentinel_prediction_and_calibration`, `intersectional_bias_audit` (when outcomes & sensitive
  columns exist), and `sentinel_governance_review`.

### 3. Governed Model Registry (`rustclinica_store::registry`)

* Add `crates/rustclinica-store/src/registry.rs` providing versioned `ModelCard`s linked to their
  source `experiment_id`, `results_sha256`, `model_family`, `intended_use`, and held-out test
  metrics (`test_auroc`, `test_brier`), plus `approvals: Vec<GovernanceApproval>` and an
  append-only `audit_trail: Vec<RegistryEvent>`.
* Enforce an explicit finite-state lifecycle (`ModelStage`):
  * Allowed transitions: `Draft -> Validated`, `Validated -> Approved`, `Approved -> Deployed`, and
    retirement (`Draft | Validated | Approved | Deployed -> Retired`). `Retired` is terminal; stage
    skipping (e.g. `Draft -> Approved`) and backward transitions are rejected.
* **Mandatory human governance approval:** promoting a `ModelCard` to `ModelStage::Approved` or
  `ModelStage::Deployed` **requires** a `GovernanceApproval` containing non-empty `approver`,
  `role`, and `rationale` (plus `decision`, `recorded_at`, and optional detached `signature_hex`).
  Unapproved or incomplete promotions are rejected without mutating registry state.
* **Cross-platform architecture:**
  * Stateless pure-Rust helpers (`create_model_card`, `promote_model_card`) compile to
    `wasm32-unknown-unknown` for browser governance workflows and stateless REST endpoints.
  * `ModelRegistry` persists each card atomically (`<model_id>.card.json` via write-then-rename)
    under `.rustclinica/registry` (`DEFAULT_REGISTRY_DIR`) for CLI and server deployments, refusing
    to overwrite existing model IDs.

### 4. Unified interfaces across all front doors

* **Rust facade (`rustclinica`):** `Study::{sentinel, sentinel_with}`, `SentinelMonitor`, and
  re-exported `SentinelSpec`, `SentinelStatus`, `DriftLevel`, `IntersectionalAudit`,
  `ModelCard`, `ModelStage`, `GovernanceApproval`, `RegistryEvent`, `ModelRegistry`,
  `create_model_card`, `promote_model_card`.
* **CLI (`rustclinica-cli`):** `sentinel`, `sentinel-report` (with `--format`), and
  `registry list | register | promote`.
* **REST API (`rustclinica-api`):** `POST /api/v1/sentinel`, `/api/v1/sentinel/report`,
  `/api/v1/registry/card`, and `/api/v1/registry/promote` (returns HTTP 422 when mandatory
  governance approval is missing for `approved`/`deployed`).
* **WebAssembly (`rustclinica-wasm`) & Web UI:** `analyze_sentinel`, `sentinel_markdown`,
  `sentinel_table_export`, `registry_create_card`, and `registry_promote_card`, powering the
  **Sentinel & Registry** workspace.

## Consequences

* Intersectional subgroup disparities, post-deployment covariate/prediction/calibration drift, and
  versioned model governance share one deterministic Rust implementation across native, CLI, REST,
  and browser WebAssembly.
* No automated path exists for Sentinel to mutate, retrain, recalibrate, or redeploy a model; every
  promotion to `Approved` or `Deployed` leaves an accountable human `GovernanceApproval` and
  append-only `RegistryEvent` in the model card's audit trail.
* File-backed JSON cards (`ModelRegistry`) provide atomic, human-inspectable persistence for single
  nodes and CI; a relational database backend (SQLite/PostgreSQL) remains a planned extension when
  multi-institution deployments require concurrent transactional registry access.
