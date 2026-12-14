# 23. Visual workflow studio

**Goal:** compose and validate a declarative clinical analysis DAG (`WorkflowSpec`), execute
multi-stage clinical prediction and longitudinal landmark workflows through the unified RustClinica
engine, inspect leakage-safe downstream dataset and experiment propagation, and verify GlassBox
provenance and bit-for-bit reproducibility.

**Program:** `crates/rustclinica/examples/23_workflow.rs`. Run it with
`cargo run --release -p rustclinica --example 23_workflow`.

This tutorial uses RustClinica's bundled synthetic datasets (`sample_dataset()` and
`inpatient_sample_dataset()`). Every record is synthetic; no row comes from a real patient, and
RustClinica is research software — not a medical device.

## Loading a declarative workflow DAG preset

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/23_workflow.rs:preset_dag}}
```

```text
Preset 'Clinical prediction & fairness audit': 5 nodes, 4 edges
```

A `WorkflowSpec` is a serialisable directed acyclic graph of typed clinical stages (`WorkflowNode`
with `NodeKind`) connected by directed `WorkflowEdge`s. RustClinica ships three built-in clinical
presets via `Study::workflow_preset(name)`:

* **`clinical_prediction`:** `DataSource -> DataQuality -> {TableOne, TrainEvaluate -> FairnessAudit}`.
* **`governed_automl`:** `DataSource -> DataQuality -> AutoMl` (advisory quick multi-family search).
* **`longitudinal_landmark`:** `DataSource -> DataQuality -> Landmarks -> TrainEvaluate`.

## Deterministic topological validation and clinical ordering rules

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/23_workflow.rs:validate_dag}}
```

```text
Execution order: data -> quality -> table1 -> train -> fairness
```

Before any stage runs, `validate_workflow(&spec)` checks:

1. **Graph integrity:** non-empty unique node IDs, valid edge endpoints, no self-loops, and cycle
   detection via deterministic Kahn's topological sort keyed by declaration order.
2. **Clinical ordering invariants:** at least one `DataSource` node with zero incoming edges, and
   an ancestor `TrainEvaluate` node for every `FairnessAudit` node.
3. **Methodological advisories:** non-blocking warnings when a modelling node (`TrainEvaluate` or
   `AutoMl`) lacks an upstream `DataQuality` check, or when a non-root node has no incoming edges.

Invalid graphs (such as a cycle or an orphan `FairnessAudit`) return `valid: false` with actionable
error messages and refuse to execute.

## Running a clinical prediction and fairness workflow

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/23_workflow.rs:run_clinical}}
```

```text
| Order | Node | Kind | Status | Key Metrics | Summary |
|---|---|---|---|---|---|
| 1 | Cohort data (data) | Data source | succeeded | rows=1208; columns=14; dataset_sha256=2813cd033d24 | Loaded 1208 rows × 14 columns (SHA-256 2813cd033d24) |
| 2 | Data quality (quality) | Data quality | warning | quality_score=30.0; rows=1208; issues=16; warnings_or_errors=8 | Quality score 30.0/100 across 1208 rows × 14 cols (16 finding(s)) |
| 3 | Baseline Table 1 (table1) | Table 1 | warning | rows_analysed=1200; variables=12; group=outcome | Table 1 stratified by 'outcome': 1200 rows analysed, 12 baseline variables |
| 4 | Train & evaluate (train) | Train & evaluate | warning | target=outcome; split=stratified; test_auroc=0.794; cv_auroc=0.762; test_brier=0.1045; experiment_id=53a1fc9a7fd9 | Outcome 'outcome' (stratified): test AUROC 0.794, CV AUROC 0.762, Brier 0.1045 |
| 5 | Fairness audit (fairness) | Fairness audit | warning | subgroups=age, sex; max_auroc_gap=0.090; flagged_gaps=2 | Audited 2 subgroup column(s) (age, sex): max AUROC gap 0.090, 2 flagged gap(s) |
```

Each stage executes through the same underlying RustClinica engine used by the standalone commands.
Notice how the `fairness` node automatically receives the held-out `ExperimentRecord` from the
upstream `train` node and audits subgroup performance (`age`, `sex`) without re-fitting or touching
training labels. Use `clinical_run.table(TableFormat::Markdown | Html | Latex | Csv)` or
`clinical_run.markdown()` to export publication-ready summaries.

## Longitudinal landmark propagation (leakage-safe patient grouping)

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/23_workflow.rs:run_landmark}}
```

```text
[succeeded] data: Loaded 4026 rows × 10 columns (SHA-256 28bfd9024ea3)
[warning] quality: Quality score 81.0/100 across 4026 rows × 10 cols (10 finding(s))
[warning] landmarks: Built 3 landmarks (453 patient-landmark rows); leakage audit passed
[warning] train: Outcome 'event_within_24h' (patient-grouped (patient_id)): test AUROC 0.836, CV AUROC 0.802, Brier 0.0581
```

When a `Landmarks` node runs on a repeated-observation inpatient chart, it produces a
leakage-audited patient-landmark dataset and propagates that derived CSV downstream along the DAG.
The downstream `TrainEvaluate` node consumes the derived table automatically, detects the repeated
`patient_id` column, and performs patient-grouped train/test splitting and cross-validation
(`patient-grouped (patient_id)`) so no patient's rows ever span both partitions.

## GlassBox provenance and reproducibility

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/23_workflow.rs:provenance}}
```

```text
GlassBox workflow steps: ["workflow_validate", "workflow_execute", "workflow_summarize"]
report_id:      1e756f579fcf
results_sha256: 06519b92f5be
```

Every workflow run records three `@glassbox`-instrumented steps under stage `"workflow"`
(`workflow_validate`, `workflow_execute`, `workflow_summarize`), each embedding its exact compiled
Rust source from `crates/rustclinica-engine/src/workflow.rs`, along with deterministic `report_id`
and `results_sha256` hashes and a mandatory research-governance notice.

## Command line

Four subcommands expose the Visual Workflow Studio engine from the terminal:

```sh
# 1. Print a built-in workflow DAG preset to inspect or edit (clinical_prediction, governed_automl, longitudinal_landmark)
rustclinica workflow-preset clinical_prediction > workflow.json

# 2. Validate graph acyclicity and clinical ordering rules before running
rustclinica workflow-validate workflow.json

# 3. Execute a workflow DAG on a CSV or Parquet dataset (full WorkflowReport JSON + GlassBox trace)
rustclinica workflow-run data.csv workflow.json > workflow_report.json
rustclinica workflow-run inpatient.csv --preset longitudinal_landmark > landmark_workflow.json

# 4. Render a Markdown report or publication summary table (markdown, html, latex, csv)
rustclinica workflow-report data.csv workflow.json > workflow_report.md
rustclinica workflow-report data.csv --preset governed_automl --format latex > workflow.tex
```

The REST API exposes the identical engine at `POST /api/v1/workflow/validate` (taking a
`WorkflowSpec`), `POST /api/v1/workflow/run` (taking `{csv | parquet_base64, spec?, preset?}` and
returning `WorkflowReport` JSON), and `POST /api/v1/workflow/report` (returning `text/markdown`).

## Web workspace

In the browser web app, the **Workflow Studio** workspace runs the identical Rust engine via
WebAssembly (`workflow_preset`, `validate_workflow_json`, `run_workflow`, `run_workflow_parquet`,
`workflow_markdown`, `workflow_table_export`) so datasets remain on your device:

* **Visual DAG canvas:** load any of the three clinical presets (`clinical_prediction`,
  `governed_automl`, `longitudinal_landmark`), add or remove typed clinical nodes, connect or
  disconnect directed edges, and drag nodes to arrange the pipeline layout.
* **Live validation & parameter inspector:** validate graph acyclicity and clinical ordering rules
  in real time (`validate_workflow_json`), inspect blocking errors and methodological warnings, and
  configure stage parameters (such as `cv_folds`, `preset`, `group`, or `group_column`).
* **Import, execute, and export:** import/export portable `WorkflowSpec` JSON files compatible with
  the CLI and REST API, run the DAG against the active CSV or Parquet cohort, review per-node
  statuses, metrics, and warnings, export Markdown/HTML/LaTeX/CSV reports, and audit the
  `workflow_validate`, `workflow_execute`, and `workflow_summarize` GlassBox steps.

## Limitations and disclaimer

All outputs above come from **synthetic datasets** generated for software verification and
teaching. Visual Workflow Studio executes deterministic, auditable research pipelines and never
auto-deploys models or produces clinical directives; independent external validation, calibration
review, subgroup fairness audit, and institutional governance approval are required before any
clinical use (see
[ADR 0021](https://github.com/Joysilas389/RustClinica/blob/main/docs/adr/0021-visual-workflow-studio.md)).
