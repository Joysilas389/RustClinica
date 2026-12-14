# ADR 0021: Visual Workflow Studio

* Status: accepted
* Date: 2026-12-14

## Context

Clinical research studies rarely consist of a single isolated model fit. A realistic analytical
pipeline composes multiple interdependent stages — raw cohort ingestion, automated data quality
assessment, baseline cohort description (Table 1), longitudinal landmark construction, model
training and cross-validation or Clinical AutoML search, and held-out subgroup fairness auditing.

When investigators stitch these stages together manually across separate screens or ad-hoc scripts,
three recurring failure modes arise:

1. **Silent ordering and leakage errors:** modelling runs before data quality review, longitudinal
   repeated observations are split at the row level instead of the patient level, or fairness
   audits are disconnected from the held-out predictions of the model they evaluate.
2. **UI-only visual editors:** browser workflow canvases that execute custom JavaScript logic
   diverge from the CLI and server, breaking cross-platform bit-for-bit reproducibility and
   GlassBox source correspondence.
3. **Unreproducible multi-stage runs:** without a single serialisable graph specification, it is
   hard to export, share, version-control, and deterministically replay a multi-stage study.

RustClinica already enforces a single execution engine across native Rust, CLI, REST API, and
WebAssembly (`rustclinica-engine`), with compile-time GlassBox source inspection (ADR 0004),
leakage-safe longitudinal landmarks (ADR 0017), and governed Clinical AutoML (ADR 0019). Phase 2
(Visual Workflow Studio) introduces a declarative clinical workflow DAG compiled directly onto that
same engine.

## Decision

### 1. Declarative clinical workflow DAG (`rustclinica_engine::workflow`)

* Define a serialisable directed acyclic graph contract in `crates/rustclinica-engine/src/workflow.rs`:
  * `WorkflowSpec { name, description, nodes: Vec<WorkflowNode>, edges: Vec<WorkflowEdge> }`
  * `WorkflowNode { id, label, kind: NodeKind, x, y, params: serde_json::Value }` where `(x, y)`
    stores canvas layout coordinates in `[0..900] × [0..340]` and `params` carries optional
    stage-specific JSON parameters (e.g. `cv_folds`, `preset`, `objective`, `group`, `target`,
    `group_column`, `seed`).
  * `WorkflowEdge { from, to, label? }` representing directed data and artifact flow.
* Support seven typed clinical stage kinds (`NodeKind`):
  * `DataSource` — raw tabular cohort ingestion (CSV or Parquet).
  * `DataQuality` — read-only quality assessment (missingness, duplicates, plausibility, outliers).
  * `TableOne` — baseline cohort characteristics table (stratified by outcome or custom `group`).
  * `Landmarks` — leakage-safe longitudinal landmark dataset builder (`build_landmarks_source`).
  * `TrainEvaluate` — full clinical prediction pipeline (`run_pipeline_source`).
  * `AutoMl` — leakage-safe multi-family Clinical AutoML search (`analyze_automl_source`).
  * `FairnessAudit` — subgroup fairness screening over an upstream trained model's held-out
    predictions.
* Provide three built-in clinical presets (`WorkflowSpec::presets()` / `WorkflowSpec::preset(name)`):
  * `clinical_prediction`: `DataSource -> DataQuality -> {TableOne, TrainEvaluate -> FairnessAudit}`.
  * `governed_automl`: `DataSource -> DataQuality -> AutoMl` (`preset: "quick"`, `cv_folds: 3`).
  * `longitudinal_landmark`: `DataSource -> DataQuality -> Landmarks -> TrainEvaluate`.

### 2. Deterministic Kahn topological validation and clinical ordering invariants

* `validate_workflow(&WorkflowSpec) -> WorkflowValidation` runs deterministically before any stage
  executes:
  * **Structural checks:** non-empty node list, non-empty unique node IDs, valid edge endpoints,
    rejection of self-loops, and deduplication of repeated edges (with a warning).
  * **Cycle detection via deterministic Kahn's topological sort:** nodes with zero in-degree are
    queued in a `BTreeSet<(usize, String)>` keyed by `(declaration_index, id)`, guaranteeing a
    unique, platform-independent `execution_order`. If fewer than all nodes are emitted, validation
    fails cleanly with the cycle-blocked node IDs.
  * **Clinical ordering invariants (blocking errors):**
    * The workflow must include at least one `DataSource` node.
    * Every `DataSource` node must be a root (zero incoming edges).
    * Every `FairnessAudit` node must have an ancestor `TrainEvaluate` node reachable along
      incoming edges.
  * **Methodological advisories (non-blocking warnings):**
    * Multiple `DataSource` nodes (noting all read the same input dataset).
    * Non-`DataSource` nodes with zero incoming edges (noting direct root dataset read).
    * Modelling nodes (`TrainEvaluate`, `AutoMl`) without an upstream `DataQuality` ancestor.

### 3. Leakage-safe downstream dataset and record propagation

* During execution (`execute_workflow_nodes`), each node produces a `WorkflowNodeResult` (`id`,
  `label`, `kind`, `status: NodeStatus`, `summary`, `metrics: Vec<MetricPair>`, `warnings`) and an
  internal `NodeArtifact { derived_csv, experiment }`.
* Downstream nodes resolve their inputs via deterministic upstream breadth-first search:
  * **Derived dataset propagation (`find_upstream_csv`):** when an upstream `Landmarks` node runs,
    it emits its leakage-audited landmark CSV as `derived_csv`. Any downstream `TrainEvaluate`,
    `AutoMl`, `TableOne`, or `DataQuality` node automatically consumes that derived dataset instead
    of the raw root chart. Because `default_config` detects the repeated `patient_id` column on
    the landmark table, downstream `TrainEvaluate` automatically performs patient-grouped
    splitting and cross-validation (`group_column = "patient_id"`), preventing patient leakage
    across train/test partitions and CV folds.
  * **Experiment record propagation (`find_upstream_experiment`):** `TrainEvaluate` stores its
    `ExperimentRecord`; a downstream `FairnessAudit` node retrieves the nearest upstream
    `ExperimentRecord` and inspects its held-out subgroup fairness report (`rec.fairness`),
    surfacing `max_auroc_gap` and flagged subgroup disparities without re-fitting or leaking test
    labels.

### 4. GlassBox provenance, reproducibility, and advisory governance notice

* `run_workflow_source` records three `@glassbox`-instrumented steps under stage `"workflow"` from
  `crates/rustclinica-engine/src/workflow.rs`:
  1. `workflow_validate` (`validate_workflow_graph`) — graph acyclicity and clinical ordering
     invariants.
  2. `workflow_execute` (`execute_workflow_nodes`) — topological execution, artifact propagation,
     and per-node status recording.
  3. `workflow_summarize` (`summarize_workflow_run`) — aggregated succeeded/warning counts,
     warnings, and mandatory governance framing.
* `WorkflowReport` (`WORKFLOW_SCHEMA_VERSION = 1`) carries `report_id` (SHA-256 of dataset hash,
  canonical spec JSON, and engine version), `dataset_sha256`, `spec`, `result: WorkflowResult`,
  `trace: Trace`, and `results_sha256` (timings zeroed via `workflow_hash`).
* Every `WorkflowResult`, Markdown report (`workflow_report_markdown`), publication summary table
  (`render_workflow_summary`), and `workflow_summarize` GlassBox step embeds a mandatory advisory
  governance notice stating that Visual Workflow Studio executes deterministic, auditable research
  pipelines and never auto-deploys models or produces clinical directives; independent external
  validation, calibration review, subgroup fairness audit, and institutional governance approval
  are required before any clinical use.
* The identical engine is exposed across all front doors:
  * **Rust facade (`rustclinica`):** `Study::workflow_preset`, `Study::run_workflow`, `WorkflowRun`,
    and re-exported `validate_workflow`, `WorkflowSpec`, `WorkflowNode`, `WorkflowEdge`,
    `NodeKind`, `NodeStatus`.
  * **CLI (`rustclinica-cli`):** `workflow-preset`, `workflow-validate`, `workflow-run`,
    `workflow-report`.
  * **REST API (`rustclinica-api`):** `POST /api/v1/workflow/validate`, `/api/v1/workflow/run`,
    `/api/v1/workflow/report`.
  * **WebAssembly (`rustclinica-wasm`) & Web UI:** `workflow_preset`, `validate_workflow_json`,
    `run_workflow`, `run_workflow_parquet`, `workflow_markdown`, `workflow_table_export`, powering
    the **Workflow Studio** workspace.

## Consequences

* Multi-stage clinical studies are expressed as portable, version-controllable JSON DAGs that
  validate and execute identically in Rust, the CLI, the REST API, and in-browser WebAssembly.
* Structural bugs (cycles, missing data sources, disconnected fairness audits) fail fast before
  computation starts, while longitudinal landmark workflows automatically propagate patient-grouped
  datasets into downstream modelling without manual CSV export/re-import.
* GlassBox traces link every workflow run to the exact compiled Rust implementation and
  cryptographically hash all deterministic outputs for level-5 reproducibility.
* Current execution runs nodes sequentially in topological order against a single root dataset
  input (with derived CSV propagation from `Landmarks`); parallel branch execution, multi-cohort
  joins, and conditional branching remain future extensions as Phase 5 agentic orchestration
  matures.
