# CLI reference

```text
rustclinica sample [external|survival|diagnostic|signal|ward|monitor|inpatient|imaging]
                                                     Print the synthetic sample dataset (CSV; `imaging` is JSON);
                                                     `external` prints a second hospital's cohort for validation,
                                                     `survival` a two-year follow-up cohort, `diagnostic`
                                                     a diagnostic accuracy and agreement study, `signal`
                                                     a two-minute ECG and respiration recording (250 Hz),
                                                     `ward` a ward chart of repeated vital signs,
                                                     `monitor` four bedside-monitor recordings (ECG,
                                                     PPG, respiration at 125 Hz) with artefacts,
                                                     `inpatient` five-day courses of 300 inpatients,
                                                     `imaging` 24 synthetic 32x32 chest-radiograph phantoms
rustclinica inspect <data>                           Profile + quality report + suggested config (JSON)
rustclinica config <data>                            Print a suggested pipeline config (JSON)
rustclinica run <data> [config.json] [--save]        Run the pipeline, print the experiment record (JSON);
                                                     --save also stores it in the experiment store
rustclinica reproduce <data> <record.json | id>      Re-run a recorded or saved experiment and compare hashes
rustclinica validate <data> <record.json | id>       Externally validate a developed model on new patients (JSON)
rustclinica stats <data> [plan.json]                 Statistical analyses (Table 1, tests, correlations…) as JSON;
                                                     without a plan, Table 1 by the likely outcome
rustclinica stats-report <data> [plan.json]          The same analyses as a Markdown report
rustclinica stats-plan <data>                        Print the suggested statistics plan (JSON) to edit
rustclinica power [plan.json]                       Sample size and power calculations (JSON); without a
                                                     plan, a starting plan of common designs
rustclinica power-report [plan.json]                The same calculations as a Markdown report
rustclinica power-plan                               Print the starting power plan (JSON) to edit
rustclinica ews-spec <data>                          Print the detected early-warning column mapping (JSON)
rustclinica ews <data> [spec.json]                   NEWS2, qSOFA and vital-sign trajectories (JSON)
rustclinica ews-report <data> [spec.json] [--format F]
                                                     The same as a Markdown report; with --format, the
                                                     patient table in F
rustclinica waveform-spec <data>                     Print the detected recording layout (JSON)
rustclinica waveform <data> [spec.json]              Signal quality and window features (JSON)
rustclinica waveform-report <data> [spec.json] [--format F]
                                                     The same as Markdown; with --format, the quality
                                                     table in F
rustclinica waveform-features <data> [spec.json]     The window feature table (CSV) for modelling
rustclinica landmark-spec <data>                     Print the detected landmark design (JSON)
rustclinica landmark <data> [spec.json]              Landmark summary, leakage audit and split (JSON)
rustclinica landmark-report <data> [spec.json] [--format F]
                                                     The same as Markdown; with --format, the landmark
                                                     table in F
rustclinica landmark-data <data> [spec.json]         The landmark dataset (CSV), ready for `run`
rustclinica mixed-spec <data>                        Print a suggested mixed model (JSON)
rustclinica mixed <data> [spec.json]                 Linear mixed model for repeated measures (JSON)
rustclinica mixed-report <data> [spec.json] [--format F]
                                                     The same as Markdown; with --format, the model
                                                     table in F
rustclinica timeline-spec <data>                     Print the detected timeline spec (JSON)
rustclinica timeline <data> [spec.json] [--patient ID]
                                                     Single-patient clinical timeline: tracks, EWS, events
                                                     and landmark windows (JSON)
rustclinica timeline-report <data> [spec.json] [--patient ID] [--format F]
                                                     The same as Markdown; with --format, the tracks
                                                     table in F
rustclinica automl-spec <data>                       Print the detected AutoML spec (JSON) to edit
rustclinica automl <data> [spec.json] [--preset P]   Clinical AutoML: leakage-safe multi-family search and
                                                     advisory leaderboard (JSON); P = quick, standard, thorough
rustclinica automl-report <data> [spec.json] [--preset P] [--format F]
                                                     The same as Markdown, or the leaderboard table in F
rustclinica imaging <images.json> [spec.json]        Clinical imaging QC and radiomics extraction (JSON)
rustclinica imaging-report <images.json> [spec.json] [--format F]
                                                     The same as Markdown, or the radiomics feature table in F
rustclinica workflow-preset [NAME]                   Print a built-in Visual Workflow Studio DAG preset (JSON):
                                                     clinical_prediction (default), governed_automl,
                                                     or longitudinal_landmark
rustclinica workflow-validate <spec.json>            Validate a workflow DAG (JSON): cycles and clinical ordering
rustclinica workflow-run <data> [spec.json] [--preset NAME]
                                                     Execute a clinical workflow DAG on <data> (JSON);
                                                     defaults to --preset clinical_prediction without spec.json
rustclinica workflow-report <data> [spec.json] [--preset NAME] [--format F]
                                                     The same as Markdown, or the node summary table in F
rustclinica sentinel <record.json> <reference_data> <deployment_data> [spec.json]
                                                     Post-deployment covariate shift, calibration, and
                                                     intersectional bias monitoring (JSON, advisory only)
rustclinica sentinel-report <record.json> <reference_data> <deployment_data> [spec.json] [--format F]
                                                     The same as Markdown, or the drift table in F
rustclinica registry list [--dir DIR]                List governed model cards in the Model Registry
rustclinica registry register <record.json> --name NAME --intended-use TEXT [--dir DIR]
                                                     Register a Draft model card from an experiment record
rustclinica registry promote <model_id> --to <stage> [--approver NAME --role ROLE --rationale TEXT] [--dir DIR]
                                                     Promote a model card (approved/deployed require human approval)
rustclinica table1 <data> [group] [--format F]       Print Table 1 (group defaults to the outcome);
                                                     F = markdown (default), html, latex or csv
rustclinica experiments list                         Saved experiments, newest first
rustclinica experiments show <id>                    Print a saved record (integrity-checked)
rustclinica experiments compare <id> <id>            Configuration and test-metric differences
rustclinica experiments delete <id>                  Remove a saved experiment
rustclinica keygen <secret.key>                      Create an Ed25519 signing key (file mode 600); prints
                                                     the public key and key id to share with verifiers
rustclinica sign <record.json | id> [--signer NAME]  Sign a record with the key in $RUSTCLINICA_SIGNING_KEY_FILE
                                                     (or --key FILE); prints the detached signature (JSON) and,
                                                     for a saved experiment, also keeps it in the store
rustclinica verify <record.json | id> [sig.json] [--trusted-key KEY]...
                                                     Check signatures: record intact, signature valid and for
                                                     this record, key trusted (KEY: public key or key id).
                                                     Without sig.json, checks the store's signatures.
                                                     Exits non-zero unless every check passes
rustclinica to-parquet <data.csv> <out.parquet>      Convert a CSV file to Parquet
rustclinica version
```

* `<data>` is a `.csv` or `.parquet` file, chosen by extension.
* `<id>` is a saved experiment id or a unique prefix of at least six hex characters.
* JSON goes to standard output; progress and summaries go to standard error, so output can be
  piped (`rustclinica run data.csv plan.json | jq .test_evaluation`).
* `run` without a configuration file uses the suggested configuration. Always review it first with
  `rustclinica config`.
* `reproduce` prints a report; its `reproduced` field is `true` only when the results hash matches
  (`dataset_matches` and `engine_version_matches` explain a mismatch).
* `verify` exits non-zero when any signature fails any check, including an untrusted key when
  `--trusted-key` is given. See [tutorial 9](../tutorials/09-signed-records.md).

## Environment

| Variable | Default | Meaning |
|---|---|---|
| `RUSTCLINICA_STORE` | `.rustclinica/experiments` | Experiment store directory. |
| `RUSTCLINICA_SIGNING_KEY_FILE` | – | File holding the hex secret key used by `sign` (and by the server). |
| `RUSTCLINICA_SIGNER` | – | Signer name written into signatures, unless `--signer` is given. |

## Server

The REST server is a separate binary, `rustclinica-server`:

```text
rustclinica-server                          serve (see RUSTCLINICA_* variables)
rustclinica-server token <name> <role>      create a client token (viewer, analyst, admin)
rustclinica-server audit-verify [file]      check the audit log's hash chain
```

See [REST API and deployment](../guides/rest-api.md) and
[Deploying the server behind TLS](../guides/deployment-tls.md).

## Statistics

`stats`, `stats-report` and `table1` print warnings to standard error. These include automatic
test choices, dropped rows and analyses that were not computed. The report and results hashes
are also printed there, so the output can be redirected cleanly. The plan format is described in
the [Statistical Studio guide](../guides/statistics.md).

```sh
rustclinica stats-plan data.csv > plan.json
rustclinica stats data.csv plan.json > report.json
rustclinica table1 data.csv outcome --format latex > table1.tex
```

## Early-warning scores

`ews` and `ews-report` take one row per set of observations. Without a spec the columns are
found by name; print the mapping with `ews-spec`, check it and pass it back. Excluded values and
other warnings go to standard error. See [tutorial 16](../tutorials/16-early-warning.md).

```sh
rustclinica ews-spec ward.csv > ews.json
rustclinica ews-report ward.csv ews.json > ews_report.md
rustclinica ews-report ward.csv ews.json --format latex > patients.tex
```

## Signal quality and waveform features

`waveform`, `waveform-report` and `waveform-features` take one row per sample, optionally with
a record column for several recordings. Without a spec the layout is found by name; print it
with `waveform-spec`, check it and pass it back. See
[tutorial 17](../tutorials/17-waveforms.md).

```sh
rustclinica waveform-spec monitor.csv > waveform.json
rustclinica waveform-features monitor.csv waveform.json > features.csv
```

## Landmark datasets and mixed models

`landmark`, `landmark-report` and `landmark-data` take one row per observation. Without a spec
the design is found by name; print it with `landmark-spec`, check it and pass it back. The
dataset from `landmark-data` goes straight to `run`: the suggested configuration keeps each
patient's rows together (`group_column`). See [tutorial 18](../tutorials/18-landmarks-mixed.md).

```sh
rustclinica sample inpatient > inpatient.csv
rustclinica landmark-spec inpatient.csv > landmark.json
rustclinica landmark-data inpatient.csv landmark.json > landmarks.csv
rustclinica run landmarks.csv
rustclinica mixed-spec inpatient.csv > mixed.json
rustclinica mixed-report inpatient.csv mixed.json --format latex > mixed.tex
```

## Patient timeline

`timeline` and `timeline-report` build a single-patient clinical timeline from a longitudinal
observation table. Without a spec the columns are detected by name and the highest-acuity patient
is selected deterministically; pass `--patient ID` to inspect a specific patient, or print and
edit the detected specification with `timeline-spec`. With `--format F`, `timeline-report` outputs
the tracks table in Markdown, HTML, LaTeX or CSV. See [tutorial 19](../tutorials/19-timeline.md).

```sh
rustclinica sample inpatient > inpatient.csv
rustclinica timeline-spec inpatient.csv > timeline.json
rustclinica timeline inpatient.csv timeline.json > timeline.json.out
rustclinica timeline-report inpatient.csv --patient A0188 > patient_A0188.md
rustclinica timeline-report inpatient.csv --patient A0188 --format latex > tracks.tex
```

## Clinical AutoML

`automl` and `automl-report` run a leakage-safe multi-family search across all six clinical model
families using shared cleaning, a deterministic 75/25 split (patient-grouped when `group_column`
is set), per-fold preprocessing refitting, a clinical composite objective (discrimination +
calibration), and held-out subgroup fairness screening. Without a spec the outcome, identifier,
grouping, and sensitive columns are detected automatically; print and edit the specification with
`automl-spec`. Pass `--preset quick|standard|thorough` to choose the candidate budget, and
`--format markdown|html|latex|csv` on `automl-report` to emit the leaderboard table directly.
Rankings are strictly advisory and never auto-deploy or overwrite a model. See
[tutorial 21](../tutorials/21-automl.md).

```sh
rustclinica automl-spec data.csv > automl.json
rustclinica automl data.csv automl.json --preset quick > automl_report.json
rustclinica automl-report data.csv --preset quick > automl_report.md
rustclinica automl-report data.csv --preset quick --format latex > leaderboard.tex
```

## Clinical imaging

`imaging` and `imaging-report` run automated 2D clinical image quality control (SNR, CNR,
clipping, Laplacian sharpness) and IBSI-inspired first-order and symmetric 4-orientation GLCM
radiomics extraction on a JSON array of `ClinicalImage` records. Without a spec, default
thresholds (`min_snr_db = 8.0`, `max_clip_fraction = 0.15`, `min_sharpness = 0.0005`,
`histogram_bins = 16`, `glcm_levels = 16`) are used. Pass `--format markdown|html|latex|csv` on
`imaging-report` to emit the radiomics feature table directly. `sample imaging` prints 24
deterministic synthetic 32×32 chest-radiograph phantoms as JSON. See
[tutorial 22](../tutorials/22-imaging.md).

```sh
rustclinica sample imaging > phantoms.json
rustclinica imaging phantoms.json > imaging_report.json
rustclinica imaging-report phantoms.json > imaging_report.md
rustclinica imaging-report phantoms.json --format latex > radiomics.tex
```

## Visual workflow studio

`workflow-preset`, `workflow-validate`, `workflow-run` and `workflow-report` compose, validate and
execute declarative clinical analysis DAGs (`WorkflowSpec`) through the unified RustClinica engine.
Built-in presets are `clinical_prediction` (default), `governed_automl`, and
`longitudinal_landmark`. `workflow-validate` checks unique node IDs, edge endpoints, cycle freedom
via deterministic Kahn's topological sort, and clinical ordering invariants (`DataSource` root,
`FairnessAudit` requires an upstream `TrainEvaluate`). Derived datasets (such as patient-grouped
landmark tables from `Landmarks`) and trained `ExperimentRecord`s flow downstream automatically.
Pass `--format markdown|html|latex|csv` on `workflow-report` to emit the per-node execution summary
table directly. Every report embeds a mandatory research-governance notice. See
[tutorial 23](../tutorials/23-workflow.md).

```sh
rustclinica workflow-preset clinical_prediction > workflow.json
rustclinica workflow-validate workflow.json
rustclinica workflow-run data.csv workflow.json > workflow_report.json
rustclinica workflow-run inpatient.csv --preset longitudinal_landmark > landmark_workflow.json
rustclinica workflow-report data.csv workflow.json > workflow_report.md
rustclinica workflow-report data.csv --preset governed_automl --format latex > workflow.tex
```

## Sentinel monitoring and model registry

`sentinel` and `sentinel-report` compare a deployment cohort against a reference cohort under a
frozen `ExperimentRecord` without refitting the preprocessor or model. Sentinel computes
per-feature covariate shift (10-bin PSI, two-sample KS, pooled-SD SMD), predicted-risk drift,
deployment AUROC, Brier score, calibration `O:E`, calibration slope, and an intersectional
subgroup bias audit (single sensitive attributes and pairwise intersections), synthesizing an
advisory status (`stable`, `watch`, or `action_required`) and concrete review actions. Sentinel is
strictly advisory and never automatically retrains, recalibrates, or redeploys a model. Pass
`--format markdown|html|latex|csv` on `sentinel-report` to emit the covariate-shift table directly.

`registry list`, `registry register`, and `registry promote` manage versioned `ModelCard`s stored
atomically in `.rustclinica/registry` (override with `--dir DIR`). Promotions follow
`draft -> validated -> approved -> deployed -> retired` (any non-retired stage can also be retired).
Promoting to `approved` or `deployed` strictly requires human governance approval (`--approver`,
`--role`, and `--rationale`). See [tutorial 24](../tutorials/24-sentinel-registry.md).

```sh
rustclinica sample > ref.csv
rustclinica sample external > dep.csv
rustclinica run ref.csv > record.json
rustclinica sentinel record.json ref.csv dep.csv > sentinel_report.json
rustclinica sentinel-report record.json ref.csv dep.csv > sentinel_report.md
rustclinica sentinel-report record.json ref.csv dep.csv --format latex > drift.tex
rustclinica registry register record.json \
  --name "Inpatient Deterioration Risk" \
  --intended-use "Adult inpatient deterioration risk stratification (research use only)"
rustclinica registry list
rustclinica registry promote <model_id> --to validated
rustclinica registry promote <model_id> --to approved \
  --approver "Dr. Grace Hopper" \
  --role "Clinical Safety Officer" \
  --rationale "Reviewed external Sentinel drift, calibration O:E, and intersectional bias."
```

## Sample size and power

`power` and `power-report` need no data. Calculations that cannot be solved are reported on
standard error with the reason. See [tutorial 14](../tutorials/14-power.md) for the plan format.

```sh
rustclinica power-plan > power.json
rustclinica power-report power.json > sample_size.md
```
