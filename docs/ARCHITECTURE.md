# RustClinica architecture report (Phase 0) and Phase 1 design

Status: accepted for v0.1 · Owner: Chief Systems Architect (Agent 01) · Last updated: 2026-12-12

This document is the Phase 0 deliverable required before significant changes: what the repository
contained, the target architecture, and how Phase 1 implements a working end-to-end clinical ML
workflow. Decisions with lasting consequences are recorded as ADRs in [`docs/adr/`](adr/); public data
contracts are registered in [`docs/INTERFACES.md`](INTERFACES.md).

---

## 1. Repository reconnaissance

Inspected on 2026-12-12 (`git clone` of `Joysilas389/RustClinica`, default branch `main`).

| Item | Finding |
|---|---|
| Commits | None. The repository was created empty ("You appear to have cloned an empty repository"). |
| Source files, README, docs | None |
| Dependencies / build configuration | None |
| CI, Pages, secrets, configuration | None |
| Visibility | Public, so GitHub Pages is available on the free plan |

## 2. Existing implementation assessment

There was no existing code, so there was nothing to preserve, migrate or refactor, and no destructive
change was involved. A clean foundation was established: an initial commit (README, `.gitignore`) on
`main`, then all Phase 1 work in a reviewable pull request.

Development environment available to the engineering team: Rust 1.97 stable with the
`wasm32-unknown-unknown` target, `wasm-bindgen` 0.2.100, Node 22, and headless Chrome for browser tests.

## 3. Target architecture

```
                 ┌────────────────────────────────────────────────────────┐
                 │ apps/web   React · TypeScript · Bootstrap 5 (UI only)   │
                 └───────────────▲────────────────────────────────────────┘
                                 │ JSON (serde contracts)
     ┌───────────────────────────┼──────────────────────────────┐
     │ rustclinica-wasm          │ rustclinica-cli    (future) rustclinica-api (Axum)
     └───────────────────────────┼──────────────────────────────┘
                                 ▼
                 ┌────────────────────────────────────────────────┐
                 │ rustclinica-engine   one execution path,        │
                 │   PipelineConfig → ExperimentRecord             │
                 └──┬──────────┬───────────┬──────────┬───────────┘
                    ▼          ▼           ▼          ▼
                 data      quality     features     ml ──► explainability
                    └──────────┴─────┬─────┴──────────┘
                                     ▼
                         glassbox (execution records)
                                     ▼
                         core (Dataset, Error, Rng, math, linalg, hash)
```

Principles:

* **One engine, many front doors.** The browser (WebAssembly), the CLI and the future REST API all call
  `rustclinica_engine::run_pipeline` with the same serialisable `PipelineConfig`. There is no second
  implementation of any computation in TypeScript.
* **Rust computes, the frontend presents.** The web app never calculates a statistic; it renders the
  `ExperimentRecord` returned by Rust.
* **GlassBox by construction.** Each computational function returns its result *and* a `StepRecord`;
  the engine cannot run a step without producing its record.
* **Three data layers.** Layer 1 (original `Dataset` from ingestion, never mutated), Layer 2 (cleaned,
  every change recorded as a `ValueChange`/`RowExclusion` keyed by original row number), Layer 3
  (model-ready `DesignMatrix` with `row_ids` lineage).
* **Deterministic and reproducible.** Seeded in-house PRNG, platform-independent `libm` maths, and a
  results hash over all deterministic output (ADR 0004).
* **No Python at runtime.** Python is used nowhere in the build or runtime.

### Deployment model for v0.1

GitHub Pages is static hosting, so the v0.1 demo compiles the engine to WebAssembly and runs it in the
visitor's browser (ADR 0002). Data loaded in the demo never leaves the device. A server deployment
(Axum REST API over the same engine, with authentication, RBAC and audit storage) is planned for
institutional use, where datasets cannot be handled in a browser.

## 4. Thirty-specialist responsibility and coordination plan

This work is carried out by a single AI engineering agent, not 30 concurrent agents. The 30 roles
are used as explicit **workstreams and review lenses**: each change is attributed to an owning role
and reviewed against the Chief Architect's contracts before integration.

| Role(s) | Phase 1 ownership | Status |
|---|---|---|
| 01 Chief Systems Architect | This report, ADRs, interface registry, crate boundaries | Done |
| 02 Rust Core Systems | `rustclinica-core`: `Dataset`, `Error`, workspace rules | Done |
| 03 Computational Engine | `core::rng`, `core::math`, `core::linalg` (Cholesky) | Done |
| 04 Clinical Data Engineering | `rustclinica-data::ingest` (CSV) | Done (CSV only) |
| 05 Data Quality | `rustclinica-quality` assess/clean, plausibility rules | Done |
| 07 Preprocessing & Features | `rustclinica-features` split/impute/encode/scale | Done |
| 08 Statistical Computing | descriptive stats, Wilson, Hanley–McNeil, calibration; Statistical Studio parts 1–6 (`rustclinica-stats`: tests, Table 1, regression, survival, diagnostic accuracy and agreement, sample size and power, statistical signal processing, plans, exports) | Parts 1–6 done (Phase 3) |
| 09 Classical ML | logistic regression (IRLS), elastic net, CART, random forest, gradient boosting | Done |
| 10 Clinical Deep Learning | `rustclinica-ml::neural_net`: deterministic tabular MLP (AdamW, inverted dropout, stratified early stopping) and Integrated Gradients local attribution (ADR 0018) | Tabular MLP done (Phase 3) |
| 11 Clinical AutoML | `rustclinica-engine::automl`: leakage-safe multi-family search, clinical composite objective, held-out subgroup fairness screening, advisory-only governance boundary (ADR 0019) | Done (Phase 3) |
| 12–13 Longitudinal and Signal Intelligence | `rustclinica-longitudinal`: NEWS2, qSOFA, vital-sign trajectories, monitoring audit; signal quality indices and windowed waveform features; landmark datasets; single-patient clinical timeline (ADR 0017); mixed models in `rustclinica-stats` | Parts 1–4 done (Phase 3) |
| 14 Clinical Imaging | `rustclinica-imaging`: 2D clinical image QC (SNR, CNR, clipping, Laplacian sharpness), IBSI-inspired first-order and 4-orientation GLCM radiomics, deterministic synthetic phantoms, tabular radiomics CSV bridge (ADR 0020) | Done (Phase 3) |
| 14b Omics | `rustclinica-omics`: proteomics data model and import (Olink, SomaScan, wide), clinical linking, synthetic Olink-like cohort, sample and protein QC with PCA and median/IQR outliers, normalisation (log2, LOD handling, plate centring, half-min and kNN imputation as fitted transformers), per-protein association testing (logistic or linear, covariate and plate adjustment, BH and Bonferroni, volcano and Manhattan data), protein risk scores (clinical, proteins and combined elastic-net models by nested cross-validation, DeLong and bootstrap AUROC comparison, calibration, external validation), all validated against R or scikit-learn; engine report, workflow nodes, CLI, REST, WASM (hash identical to native), facade and the web Proteomics & Omics view (ADR 0023) | M1–M6 done (v0.2) |
| 15 Explainable AI | permutation importance, local explanations (additive, tree path, Saabas, Integrated Gradients) | Done |
| 16 GlassBox | `rustclinica-glassbox`, source embedding, UI inspector | Done |
| 17–18 Bias Intelligence & Sentinel Monitoring | `rustclinica-bias::intersectional` (pairwise intersectional subgroup audit) and `rustclinica-engine::sentinel` (strictly advisory covariate/prediction/calibration drift monitoring, ADR 0022) | Done (Phase 4) |
| 21 Workflow | `rustclinica-engine::workflow`: declarative clinical workflow DAG, deterministic Kahn topological validation, leakage-safe downstream propagation, GlassBox provenance, and visual editor (ADR 0021) | Done (Phase 2) |
| 22 Frontend & UX | Bootstrap design system, landing page, app shell, workspaces | Done |
| 25 API & Integration | WASM, CLI and REST (`/api/v1`) JSON contracts | Done |
| 26–27 Governance & Model Registry | `rustclinica-store::registry`: versioned `ModelCard`, explicit lifecycle (`draft -> validated -> approved -> deployed -> retired`), mandatory human governance approval for `approved`/`deployed`, append-only audit trail (ADR 0022) | Done (Phase 4) |
| 28 Testing & Verification | Rust unit/integration tests, reference values, layout tests | Done |
| 29 Documentation | README, this report, ADRs, data docs | Done |
| 30 Integration & Release | CI, Pages deployment, CHANGELOG | Done |
| 06, 19–20, 23, 24 | Standards, trials, agents, code studio, database storage backend | Planned (Phases 5–6) |

Coordination rules: a new crate needs an entry in `INTERFACES.md` (purpose, public API, inputs/outputs,
errors, dependencies, tests, integration points, versioning) before code lands; crates depend only
"downwards" in the diagram; shared types live in `core`; any breaking contract change bumps
`RECORD_SCHEMA_VERSION` or the crate's minor version and is noted in the CHANGELOG.

## 5. Rust workspace and crate structure

Only crates with real, tested responsibilities exist. Planned crates are created when their first
working feature lands (no empty crates).

| Crate | Responsibility | Key public API |
|---|---|---|
| `rustclinica-core` | Data contracts and primitives | `Dataset`, `Column`, `Value`, `Error`, `rng::Rng`, `math`, `linalg::cholesky_solve`, `hash::sha256_hex` |
| `rustclinica-glassbox` | Execution records | `StepRecord`, `StepBuilder`, `Implementation`, `Trace`, `ValueChange`, `RowExclusion` |
| `rustclinica-data` | Ingestion, statistics, profiling | `read_csv`, `profile_dataset`, `stats::*` |
| `rustclinica-quality` | Assessment and recorded cleaning | `assess`, `clean`, `PlausibilityRule`, `default_rules_for` |
| `rustclinica-features` | Leakage-safe preparation | `binary_target`, `stratified_split`, `fit_transform` |
| `rustclinica-ml` | Models and evaluation | `train`, `Classifier`, `ModelConfig`, `TrainedModel`, `Activation`, `DenseLayer`, `NeuralNet`, `evaluate`, `metrics::{auroc, wilson, calibration}` |
| `rustclinica-explainability` | Explanations | `permutation_importance`, `explain_instance` |
| `rustclinica` | Domain-level entry point for users | `Study`, `Model`, `Experiment`, `Comparison`, `Subgroup`, `ImagingStudy`, `WorkflowRun`, `SentinelMonitor`, `ModelRegistry`, `prelude` |
| `rustclinica-engine` | Orchestration, AutoML, imaging reports, Visual Workflow Studio DAGs, Sentinel monitoring, and records | `run_pipeline`, `inspect`, `verify_reproduction`, `default_config`, `PipelineConfig`, `ExperimentRecord`, `automl::{AutoMlSpec, AutoMlReport, analyze_automl_source}`, `imaging::{ImagingReport, analyze_imaging_json}`, `workflow::{WorkflowSpec, validate_workflow, run_workflow_source, WorkflowReport}`, `sentinel::{SentinelSpec, SentinelReport, analyze_sentinel_source}` |
| `rustclinica-wasm` | Browser bindings | `inspect_dataset`, `run_experiment`, `reproduce_experiment`, `sample_dataset`, `analyze_imaging`, `run_workflow`, `analyze_sentinel`, `registry_create_card`, `registry_promote_card` |
| `rustclinica-cli` | Command line | `rustclinica sample | inspect | config | run | reproduce | automl | imaging | workflow-run | sentinel | registry` |
| `rustclinica-api` | Versioned REST API (Axum, Tokio) | `app() -> Router`, `app_with_store`; binary `rustclinica-server` |
| `rustclinica-store` | Persisted, integrity-checked experiment records and governed Model Registry | `Store`, `ExperimentSummary`, `compare`, `ModelRegistry`, `ModelCard`, `ModelStage`, `GovernanceApproval`, `create_model_card`, `promote_model_card` |
| `rustclinica-bias` | Subgroup performance, marginal fairness screen, and intersectional subgroup bias intelligence | `SubgroupSpec`, `subgroup_analysis`, `FairnessReport`, `intersectional_audit`, `IntersectionalAudit`, `IntersectionalStratum` |
| `rustclinica-stats` | Statistical Studio: distributions, hypothesis tests, Table 1, regression, survival, diagnostic accuracy, power, signal processing, analysis plans | `tests::*`, `table_one::{table_one, render}`, `analysis::{run_plan, AnalysisPlan, AnalysisSpec}`, `power::solve`, `signal::*`, `signal_analysis::*` |
| `rustclinica-longitudinal` | Longitudinal intelligence: early-warning scores, vital-sign trajectories, signal quality and waveform features, landmark datasets, single-patient clinical timelines | `news2`, `qsofa`, `run_ews`, `EwsSpec`, `EwsResult`, `run_waveform`, `WaveformSpec`, `feature_table_csv`, `build_landmarks`, `LandmarkSpec`, `build_timeline`, `TimelineSpec`, `TimelineResult` |
| `rustclinica-imaging` | Clinical imaging quality control and IBSI-inspired radiomics | `ClinicalImage`, `RoiBox`, `ImagingSpec`, `ImagingResult`, `analyze_images`, `render_qc`, `render_features`, `imaging_markdown`, `sample::{imaging_sample_cohort, imaging_sample_json}` |
| `rustclinica-omics` | Proteomics and omics: data model, importers, clinical linking, QC, synthetic cohort | `OmicsDataset`, `import_olink_long`, `import_somascan_tidy`, `import_wide`, `link_clinical`, `run_qc`, `QcSpec`, `fit_normaliser`, `NormaliseSpec`, `plate_diagnostics`, `associate`, `AssocSpec`, `risk_scores`, `RiskSpec`, `validate_risk_model`, `sample::synthetic_cohort` |

The Statistical Studio (ADR 0016) is complete in `rustclinica-stats`, including statistical signal
processing (`signal`, `signal_analysis`). Longitudinal and Signal Intelligence (ADR 0017) is
complete in `rustclinica-longitudinal` (with mixed models in `rustclinica-stats`): parts 1
(early-warning scores and trajectories), 2 (signal quality and waveform features), 3 (landmark
datasets and mixed models) and 4 (single-patient clinical timeline) are all delivered. Clinical
Deep Learning (ADR 0018) delivers deterministic tabular MLPs with AdamW, early stopping and
Integrated Gradients natively in `rustclinica-ml::neural_net`. Clinical AutoML (ADR 0019) delivers
leakage-safe multi-family search, clinical composite (discrimination + calibration) ranking,
held-out subgroup fairness screening and a strict advisory-only governance boundary in
`rustclinica-engine::automl`. Clinical Imaging (ADR 0020) delivers pure-Rust 2D clinical image QC,
IBSI-inspired first-order and 4-orientation GLCM radiomics, deterministic synthetic phantoms, and a
tabular radiomics CSV bridge in `rustclinica-imaging`. Phase 2 Visual Workflow Studio (ADR 0021) is
complete in `rustclinica-engine::workflow`, providing declarative clinical analysis DAGs,
deterministic Kahn topological validation, leakage-safe downstream dataset and experiment
propagation, GlassBox provenance, and a visual editor sharing the same JSON contract across Rust,
CLI, REST API, and WebAssembly. Phase 4 Governance, Bias Intelligence, Sentinel Monitoring, and
Model Registry (ADR 0022) is complete across `rustclinica-bias::intersectional`,
`rustclinica-engine::sentinel`, and `rustclinica-store::registry`, delivering pairwise
intersectional bias auditing, strictly advisory post-deployment covariate/prediction/calibration
drift monitoring (never auto-retraining, recalibrating, or redeploying), and versioned model cards
with mandatory human governance approval for `Approved` and `Deployed` stages. Planned after that,
in order: a database backend for `rustclinica-store` (SQLite/PostgreSQL metadata) when multi-user
deployments need it, and Phase 5 Trials Studio and `rustclinica-agents`.

Dependency policy (ADR 0003): small, mature, permissively licensed crates only (`serde`, `serde_json`,
`csv`, `thiserror`, `sha2`, `libm`, `web-time`, `wasm-bindgen`). All transitive licences are Apache-2.0,
MIT, BSL-1.0, Unlicense or Unicode-3.0, compatible with Apache-2.0 (ADR 0005). Heavier numerical
libraries (`faer`, `ndarray`, `polars`, `linfa`, `burn`/`candle`) are evaluated against MSRV 1.80,
WASM portability, determinism and GlassBox visibility before adoption (see ADR 0018 for the
Burn/Candle evaluation for tabular MLPs).

## 6. Bootstrap frontend architecture

* **Stack:** React 19, TypeScript (strict), Vite, Bootstrap 5.3, Bootstrap Icons. No other UI framework.
* **Design system:** `src/styles.css` sets brand tokens (navy/teal/orange, primary blue) by overriding
  Bootstrap CSS variables; shared components in `src/components/ui.tsx` (`PageHeader`, `Stat`,
  `EmptyState`, `SeverityBadge`, `PropCell`, `Json`), `CodeBlock`, and responsive SVG charts in
  `charts.tsx` (viewBox-scaled, one series per chart, reference lines in neutral grey, hover tooltips).
* **Routes:** hash routing for static hosting. `/` landing page; `/app/*` application shell with
  Dashboard, Data Studio, Data Quality, Experiment Design, Model Evaluation, Explainability, GlassBox,
  Experiments and Roadmap. Planned workspaces appear on the Roadmap, not as empty screens.
* **Shell:** sticky top bar; fixed sidebar at ≥ 992 px, Bootstrap offcanvas below; wide tables live in
  `.table-responsive` containers; multi-column layouts stack on small screens.
* **Landing page:** canvas animation of data flowing through pipeline stages into GlassBox with an
  ECG-like trace; scroll reveals; honours `prefers-reduced-motion`; pauses when off-screen. The GitHub
  link is read from `VITE_REPO_URL` (set by the Pages workflow), never hard-coded.
* **Layout verification:** `scripts/layout-check.mjs` runs the full workflow in headless Chrome at 360,
  390, 768, 1024, 1280 and 1920 px and fails on horizontal overflow, console errors, engine errors, or
  an offcanvas that does not close. Runs in CI.

## 7. GlassBox architecture

`StepRecord` (crate `rustclinica-glassbox`) holds: id, stage, title, purpose (*why*), method (*the
mathematics*), implementation(s), parameters, input/output summaries, artifacts (fitted statistics,
coefficients, encodings), value changes (capped at 500 stored, exact total kept), excluded rows,
warnings, limitations and duration.

**Source correspondence.** Each implementing module embeds its own source with
`const SOURCE: &str = include_str!("module.rs")`, and functions are delimited by
`// @glassbox:begin name` / `// @glassbox:end name`. `Implementation::new` extracts that region at run
time from the string compiled into the binary, so the code displayed is byte-for-byte the code that was
compiled. A missing marker produces an explicit "not found" message (never invented code), and the
engine integration test fails if any step lacks its source.

**Lineage.** `Dataset::row_ids` carries the 1-based original row number through every filter, so every
change and exclusion is reported against the user's original file.

**Reproducibility (level 5).** `ExperimentRecord` carries `experiment_id` = SHA-256(dataset hash, canonical
config, engine version) and `results_sha256` over all deterministic content (timings zeroed).
`verify_reproduction` re-runs and compares hashes. Native and WebAssembly runs produce identical hashes
(verified for the sample with the default configuration, which includes the subgroup screen: `6911f5ee…`).

## 8. Rust-native agentic AI architecture (design for Phase 5)

Not implemented in v0.1. Design intent, so Phase 1 contracts do not block it:

* **Tools are engine functions.** Each tool = typed input schema (serde + JSON Schema), typed output,
  permission policy, and a GlassBox `StepRecord` per call. The Phase 1 functions (`inspect`,
  `run_pipeline`, `verify_reproduction`) are the first tool candidates.
* **Runtime:** Tokio-based task scheduler with agent state machines, message routing between agents,
  cancellation, budgets (tokens, wall time, tool calls) and retry policies.
* **Orchestration patterns:** single agent, supervisor–worker, planner–executor, sequential/parallel
  graphs, all expressed in the same workflow graph representation as Workflow Studio (Phase 2).
* **Memory:** working/task/session/project/long-term stores behind one trait, access-controlled and
  audited, with retention policies.
* **Providers:** a `ModelProvider` trait with adapters for hosted APIs and local inference; no lock-in.
* **Safety:** scope classes (research, data analysis, documentation, decision support, administrative,
  educational); human approval gates for consequential actions; untrusted-input isolation and
  prompt-injection defences on tool outputs; output validation against schemas; full traces with replay.

## 9. First-release end-to-end clinical ML workflow (implemented)

| # | Step (GlassBox id) | Implementation |
|---|---|---|
| 1 | Import CSV (`ingest`) | `rustclinica_data::ingest::infer_columns` |
| 2 | Assess quality (`quality`) | `assess::{find_duplicates, check_plausibility, tukey_far_out}` |
| 3 | Clean (`clean`) | `clean::apply_cleaning`: duplicates, implausible values, missing outcomes |
| 4 | Stratified split (`split`) | `split::stratify`, seeded xoshiro256** |
| 5 | Impute (`impute`) | `preprocess::fit_imputation` (training median/mean, missingness indicators) |
| 6 | Encode (`encode`) | `preprocess::fit_encoding` (one-hot, most frequent = reference, explicit missing level) |
| 7 | Scale (`scale`) | `preprocess::fit_standardizer` (training mean/SD) |
| 8 | Train (`train`) | `logistic::fit_logistic`, `elastic_net::ElasticNetLogistic::fit`, `tree::build`, `ensemble::{RandomForest, GradientBoosting}`, or `neural_net::fit_neural_net` (tabular MLP, AdamW, early stopping) |
| 8b | Cross-validate (`cross_validate`) | `split::stratified_kfold` + `cv::cross_validate_folds`: whole pipeline refitted per fold on the training partition |
| 9–10 | Evaluate train/test | `metrics::{auroc, wilson, calibration}` |
| 11 | Permutation importance | `permutation::importance_for_feature` |
| 12 | Local explanations | `local::explain_instance` |

Leakage controls: split before any fitting; all statistics fitted on training rows only; outcome and
identifier columns rejected as features; unseen test categories mapped to the reference with a warning.

On the synthetic sample with the default configuration: 1208 rows → 1196 after cleaning (8 duplicates,
4 missing outcomes; 6 implausible values set to missing), test AUROC 0.794 (95% CI 0.712–0.876),
calibration slope 0.97; 5-fold cross-validated AUROC on the training partition 0.762 ± 0.048 (SD). These are results on simulated data and say nothing about clinical validity.

## 10. Milestones and acceptance criteria

| Milestone | Acceptance criteria | Status |
|---|---|---|
| M0 Reconnaissance | This report, ADRs, interface registry | Done |
| M1 Engine | Workflow above runs natively; unit, integration and reference-value tests pass | Done |
| M2 Browser | Same engine in WebAssembly; identical results hash to native | Done |
| M3 Interface | Landing page + workspaces; responsive check passes at 6 widths | Done |
| M4 Delivery | CI green; site deployed on GitHub Pages | Pending first merge |
| M5a Cross-validation | Stratified k-fold on the training partition with per-fold refitting | Done |
| M5b REST API | `rustclinica-api` exposes inspect/run/reproduce with the same contracts; results identical to direct engine calls | Done |
| M5c Parquet import | Browser and CLI read Parquet through the same engine path | Done |
| M5d Experiment store | `rustclinica-store`: save, list, load, compare, delete, with integrity checks; CLI and REST | Done |
| M5e Subgroup fairness screen | `rustclinica-bias`: test-set metrics per subgroup with intervals, gaps, equalized-odds difference, flags; GlassBox step and web page (brought forward from Phase 4) | Done |
| M5f Model families | Elastic-net logistic, random forest, gradient boosting; path attributions; side-by-side comparison | Done |
| M5g API security and Parquet | Bearer tokens with viewer/analyst/admin roles, hash-chained audit log, loopback-only without tokens; Parquet over the REST API | Done |
| M5h Documentation | `rustclinica` crate, seven tutorial examples run in CI, mdBook site and rustdoc on Pages | Done |
| M5i External validation | Frozen pipeline applied to a new cohort: comparison, O/E, suggested recalibration (not applied), case-mix shift; CLI, REST, WASM, web page, tutorial | Done |
| M5j Penalty tuning | Ridge / LASSO / elastic-net penalty chosen by cross-validated log loss on the training partition, recorded and shown | Done |
| M5k Browser persistence | Full records in IndexedDB, restored after reload, Rust integrity check, opt-in for own data | Done |
| M5l Signed records | Detached Ed25519 signatures over experiment id, results and dataset hashes and engine version; CLI keygen/sign/verify, store, server signing, browser verification | Done |
| M5m TLS deployment | Tested nginx, Caddy and systemd configurations in `deploy/`; unauthenticated server refuses proxied requests | Done |
| M5 Phase 1 completion | All Phase 1 milestones done | Done |
| Phase 2 | Visual Workflow Studio: declarative clinical workflow DAG in Rust (`rustclinica-engine::workflow`, ADR 0021) shared by the visual editor, CLI, REST API, and WASM; deterministic Kahn validation, leakage-safe downstream propagation, GlassBox provenance, import/export | Done |
| Phase 4 | Governance, Bias Intelligence, Sentinel Monitoring, and Model Registry (ADR 0022): pairwise intersectional subgroup bias audit (`rustclinica-bias::intersectional`), strictly advisory Sentinel covariate/prediction/calibration drift monitoring (`rustclinica-engine::sentinel`, never auto-retrains/recalibrates/redeploys), and versioned Model Registry (`rustclinica-store::registry`) with mandatory human governance approval for `Approved` and `Deployed` | Done |

Initial-release acceptance criteria from the master prompt, as of v0.1: open the app ✔, import a dataset
✔, inspect it ✔, detect quality issues ✔, configure preprocessing ✔, generate features ✔, train ✔,
evaluate ✔, visualise ✔, explain ✔, save the experiment (download record, browser history) ✔,
reproduce it ✔, GlassBox ✔, responsive ✔.

## 11. Risks, technical uncertainties and dependency decisions

| Risk | Mitigation |
|---|---|
| Browser memory and speed for large datasets | v0.1 targets datasets up to ~50 MB; the REST API path handles larger data. |
| Cross-platform numeric drift | `libm` for transcendental functions; IEEE arithmetic elsewhere; hashes verified native vs WASM. Future SIMD or GPU code must preserve this or be flagged non-reproducible. |
| Misinterpretation of results as clinical evidence | Limitations recorded on each step and shown in the UI; "not a medical device" notices; no causal language. |
| Single train/test split variance | Warning when fewer than 10 test positives; k-fold cross-validation reports the spread across resamples. |
| Repeated patients across partitions | Documented limitation; group-aware splitting planned. |
| Hanley–McNeil CI is approximate | Documented; DeLong/bootstrap planned. |
| Default plausibility rules are heuristic | Shown, editable, and labelled as non-validated. |
| Penalised logistic regression can fail on perfect separation | Cholesky failure surfaces as a clear error; L2 > 0 by default. |
| Hand-written numerics (Cholesky, IRLS, CART) | Covered by first-order-condition, coefficient-recovery and reference-value tests; replace with `faer` when matrix sizes grow (ADR 0003). |
| Storing records in the browser | Only summaries in localStorage; full records are downloaded explicitly. |
| Clinical data governance | Demo processes data locally only; server mode will require authentication, RBAC, audit and institutional approval workflows (Agent 26). |
