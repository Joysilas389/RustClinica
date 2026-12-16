# Shared interface registry

Every crate's public contract. Changing a serialised shape requires bumping the crate version and, for
`ExperimentRecord`, `RECORD_SCHEMA_VERSION` (currently **1**). TypeScript mirrors live in
`apps/web/src/lib/types.ts`.

| Contract | Crate | Shape (serde) | Produced by → consumed by |
|---|---|---|---|
| `Dataset` | core | `{names, columns: [{kind: numeric|categorical, values}], row_ids}`; `None` = explicit missing | ingest → quality, features |
| `Error` | core | variants `Ingestion`, `UnknownColumn`, `Config`, `InsufficientData`, `Numerical`; message shown verbatim | all |
| `StepRecord` | glassbox | id, stage, title, purpose, method, implementation[], parameters, input, output, artifacts, value_changes[], value_changes_total, excluded_rows[], warnings[], limitations[], duration_ms | every step → engine → UI |
| `Implementation` | glassbox | `{function, source_file, source}`; source extracted from `include_str!` between `@glassbox` markers | step functions |
| `IngestOptions` | data | `{missing_tokens, delimiter}` | engine → ingest |
| `DatasetProfile` | data | rows, columns, missing_cells, column_profiles[], preview | engine → UI |
| `PlausibilityRule` | quality | `{column, min, max, unit, rationale}` | config → assess, clean |
| `QualityReport` | quality | `{rows, columns, issues[{check, severity, column, message, rows, affected_count}], score}` | assess → UI |
| `CleaningConfig` | quality | drop_duplicates, ignore_for_duplicates, plausibility_rules, implausible_action, require_present | engine → clean |
| `PreprocessConfig` | features | `{imputation: median|mean, add_missing_indicators, scaling: standardize|none}` | config → fit_transform |
| `FittedPreprocessor` | features | config, transforms[], feature_names[] | fit_transform → record |
| `DesignMatrix` | features | `{feature_names, rows, row_ids}` | fit_transform → ml |
| `ModelConfig` | ml | `{type: logistic_regression, l2, max_iter, tol}`, `{type: elastic_net_logistic, lambda, alpha, max_iter, tol}`, `{type: decision_tree, max_depth, min_samples_leaf}`, `{type: random_forest, n_trees, max_depth, min_samples_leaf, max_features?, seed}`, `{type: gradient_boosting, n_estimators, learning_rate, max_depth, min_samples_leaf, subsample, seed}` or `{type: neural_net, hidden_layers, activation: relu|gelu|tanh, learning_rate, weight_decay, dropout, epochs, batch_size, patience, seed}` | config → train |
| `Activation` | ml | `relu | gelu | tanh` (with `apply`, exact `derivative`) | `ModelConfig::NeuralNet`, `NeuralNet` |
| `DenseLayer` | ml | `{weights: [[f64]], bias: [f64]}` (`in_dim`, `out_dim`, `n_params`) | `NeuralNet` |
| `NeuralNet` | ml | `{layers: [DenseLayer], activation, feature_names, epochs_run, best_epoch, train_loss, val_loss?, n_params}` with `logit`, `input_gradient`, `integrated_gradients(xi, steps)` | `fit_neural_net` → `TrainedModel::NeuralNet`, explain |
| `LocalExplanation` | explainability | `additive` (logistic models: βⱼxⱼ on log-odds), `path` (decision tree rules) or `path_attribution {scale, baseline, contributions, prediction, probability}` (tree ensembles: Saabas exact sum, not Shapley; neural nets: Integrated Gradients on `scale: "log_odds (integrated gradients)"`, 50 midpoint steps from zero baseline) | explain_instance → engine → UI |
| `TrainedModel` | ml | tagged `logistic_regression`, `elastic_net_logistic`, `decision_tree`, `random_forest`, `gradient_boosting` or `neural_net` (`NeuralNet`) | train → explain, record |
| `Evaluation` | ml | n, prevalence, threshold, auroc(+ci), confusion, sensitivity/specificity/ppv/npv/accuracy (Wilson), balanced_accuracy, f1, brier, calibration slope/intercept/in-the-large, calibration_bins, roc_curve | evaluate → UI |
| `FeatureImportance` | explainability | `{feature, mean_decrease, sd_decrease, repeats}` | permutation → UI |
| `CrossValidation` | engine | `{folds, results[{fold, train_rows, validation_rows, validation_positives, auroc, brier}], mean_auroc, sd_auroc, mean_brier, sd_brier}` | cv → record → UI |
| `PipelineConfig` | engine | target, positive_label, features, id_columns, plausibility_rules, implausible_action, drop_duplicates, preprocess, test_fraction, seed, model, threshold, permutation_repeats, cv_folds (default 0 when absent), subgroups?, tuning? `{penalties}`, group_column? (all three omitted when unset; with group_column the split and folds keep each group's rows together) | UI/CLI → engine |
| `Inspection` | engine | dataset_sha256, profile, quality, suggested_config | engine → UI |
| `ExperimentRecord` | engine | schema_version, engine_version, experiment_id, dataset_sha256, config, profile, quality, preprocessor, model, train/test evaluation, importance, cross_validation (optional), test_predictions, trace, results_sha256 | engine → UI, files |
| `Tuning` | engine | `{parameter: l2|lambda, criterion, folds, results[{penalty, mean_log_loss, sd_log_loss, mean_auroc, mean_nonzero}], selected_penalty}`; `ExperimentRecord.tuning` (omitted when unset) | engine → UI |
| `ValidationReport` | engine | schema_version, engine_version, validation_id, experiment_id, model_results_sha256, model_name, dataset_sha256, profile, quality, evaluation, comparison[{metric, development, validation}], case_mix{development_prevalence, validation_prevalence, features[FeatureShift]}, recalibration{observed_expected_ratio, intercept, slope, recommended, note}, transform{imputed, unseen_categories}, fairness?, warnings, predictions, trace, results_sha256 | engine → UI/CLI/API |
| `RecordSignature` | engine (`signing`) | statement{scheme `rustclinica.record-signature.v1`, experiment_id, results_sha256, dataset_sha256, engine_version, signer, signed_at}, algorithm `ed25519`, public_key (hex), key_id (16 hex of SHA-256 of the key), signature (hex over the statement's compact JSON). Detached: the record is unchanged | CLI/API → files, store, UI |
| `SignatureCheck` | engine (`signing`) | record_intact, statement_matches, signature_valid, trusted (null when no trusted keys), key_id, signer, signed_at, valid, problems | engine → UI/CLI/API |
| `ReproductionReport` | engine | dataset_matches, engine_version_matches, original/reproduced hashes, reproduced | engine → UI/CLI |

## Binding interfaces

* **Rust** (`rustclinica`): `Study::from_csv | from_parquet | from_path`, builder methods that edit
  the `PipelineConfig` (`outcome`, `id_columns`, `features`, `drop_features`, `plausibility_rule`,
  `on_implausible`, `test_fraction`, `seed`, `cv_folds`, `threshold`, `subgroups`), then `inspect`,
  `run(ModelConfig)`, `compare(Vec<ModelConfig>)`, `reproduce(&ExperimentRecord)`; `Model::{logistic,
  lasso, elastic_net, decision_tree, random_forest, gradient_boosting, neural_net, all}` (`Model::neural_net()`
  returns `[32, 16]`, ReLU, AdamW `lr=0.01`, `weight_decay=1e-3`, `dropout=0.1`, `epochs=120`,
  `batch_size=32`, `patience=15`, `seed=42`). `Experiment` wraps an `ExperimentRecord` without
  changing it, so records from Rust, the CLI, the API and the browser are interchangeable.

* **WebAssembly** (`rustclinica-wasm`): `engine_version()`, `sample_dataset()`, `inspect_dataset(csv)`,
  `suggest_config(csv)`, `run_experiment(csv, config_json)`, `reproduce_experiment(csv, record_json)`,
  and the Parquet forms `inspect_parquet(bytes)`, `run_experiment_parquet(bytes, config_json)`,
  `reproduce_experiment_parquet(bytes, record_json)`, `external_sample_dataset()`,
  `validate_experiment(csv, record_json)`, `validate_experiment_parquet(bytes, record_json)` and
  `check_record(record_json)` (`{intact, results_sha256, recomputed}`) and
  `verify_signature(record_json, signature_json, trusted_json)` (`SignatureCheck`; verification only). All return JSON; failures return `{"error": "..."}`.
* **CLI** (`rustclinica`): `sample`, `inspect <data>`, `config <data>`, `run <data> [config.json]`,
  `reproduce <data> <record.json>`, `to-parquet <csv> <out.parquet>`, `version`. `<data>` is CSV, or
  Parquet when the file name ends in `.parquet`.
* **Engine** (`rustclinica_engine`): `DataSource::{Csv(&str), Parquet(&[u8])}` with `inspect_source`,
  `run_pipeline_source` and `verify_reproduction_source`; the CSV functions delegate to these. The
  dataset hash is over the file bytes, so the same table as CSV and as Parquet has different
  `dataset_sha256` and `results_sha256` (the ingestion step differs) but trains the same model.
* **Subgroup fairness** (`rustclinica-bias`): `PipelineConfig.subgroups: [SubgroupSpec {column, cut_points?}]`
  (numeric columns need increasing `cut_points`; omitted from the serialised config when empty, so
  older configs keep their experiment ids). `ExperimentRecord.fairness: FairnessReport {threshold,
  min_group_size, flag_gap, analyses: [SubgroupAnalysis {column, groups: [GroupMetrics], gaps: [Gap
  {metric, gap, lowest_group, highest_group, intervals_overlap, flagged}], equalized_odds_difference,
  warnings}]}`, present only when subgroups are configured. GlassBox step id `subgroup_performance`.
* **Experiment store** (`rustclinica-store`): `Store::{open, open_default, save, list, load, delete,
  resolve}` and `compare(a, b)`. One directory (`$RUSTCLINICA_STORE`, default
  `.rustclinica/experiments`) holding `<id>.record.json` and `<id>.summary.json`. Ids are 64-char hex;
  prefixes of 6+ characters are accepted. `save` and `load` recompute `results_sha256` and refuse a
  record that does not match it.
* **CLI store commands**: `run <data> [config.json] --save`, `reproduce <data> <id>`,
  `experiments list | show <id> | compare <a> <b> | delete <id>`.
* **REST** (`rustclinica-api`, binary `rustclinica-server`): `GET /api/v1/health`, `GET /api/v1/sample`,
  `POST /api/v1/inspect` (CSV body → `Inspection`), `POST /api/v1/experiments`
  (`{csv, config?, save?, dataset_name?}` → `ExperimentRecord`), `POST /api/v1/experiments/reproduce`
  (`{csv, record}` or `{csv, experiment_id}` → `ReproductionReport`), and, with a store,
  `GET /api/v1/experiments` (`[ExperimentSummary]`), `GET|DELETE /api/v1/experiments/{id}` and
  `GET /api/v1/experiments/{a}/compare/{b}` (`ExperimentComparison`). Store errors: 404 not found or no
  store, 400 bad id, 409 integrity failure. Data: `csv` or `parquet_base64` in JSON bodies; `/inspect` takes CSV text or Parquet bytes
  (`Content-Type: application/vnd.apache.parquet`). Auth: `Authorization: Bearer <token>` on everything
  but `/health` when a tokens file is configured (401 missing/unknown, 403 role too low; GET = viewer,
  POST = analyst, DELETE = admin). Audit entries: `{seq, time_unix_ms, principal, role, method, path,
  status, duration_ms, prev_sha256, entry_sha256}`, one JSON object per line. Errors: `{"error": "..."}` with 400/422. Body limit 64 MiB. Breaking changes go to `/api/v2`.
* **Longitudinal intelligence** (`rustclinica-longitudinal`, ADR 0017). Part 1, early-warning
  scores and trajectories:
  * `ews::{news2(&Vitals, Spo2Scale) -> News2, qsofa(&Vitals) -> Qsofa}`; `Vitals
    {respiratory_rate, spo2, on_oxygen, systolic_bp, pulse, consciousness: Acvpu, temperature}`
    (all optional); `Acvpu::parse` (letters, words or a GCS total); `Spo2Scale: scale1 | scale2`;
    `Risk: low | low_medium | medium | high`; `News2 {parts, total, complete, missing, red_score,
    risk?, scale}` with `max_interval_hours(low_hours)` (`None` = continuous); `Qsofa {score,
    complete, positive?}`. `risk` is present for an incomplete score only when the missing
    parameters cannot change the band.
  * `trajectory::run_ews(&Dataset, &EwsSpec) -> (EwsResult, steps)`; `EwsSpec {patient, time,
    time_unit: minutes | hours | days, respiratory_rate?, spo2?, oxygen?, systolic_bp?, pulse?,
    consciousness?, temperature?, spo2_scale?, low_risk_interval_hours (6), trend_window_hours
    (24)}` with `EwsSpec::detect`; `EwsResult {spec, cohort: CohortSummary, patients:
    [PatientTrajectory], notes}`; `render_cohort`, `render_patients`, `ews_markdown`.
    GlassBox step ids `ews_extract`, `ews_trajectories`, `ews_cohort`, stage `longitudinal`.
  * Engine (`rustclinica_engine::longitudinal`): `EwsReport {schema_version (1), engine_version,
    report_id, dataset_sha256, spec, result, trace, results_sha256}`; `analyze_ews(csv, spec?)`,
    `analyze_ews_source`, `suggest_ews_source`, `ews_hash`, `ews_report_markdown`.
  * CLI: `sample ward`, `ews-spec <data>`, `ews <data> [spec.json]`, `ews-report <data>
    [spec.json] [--format F]`.
  * REST: `POST /api/v1/ews` (`{csv | parquet_base64, spec?}` → `EwsReport`) and
    `POST /api/v1/ews/report` (→ `text/markdown`).
  * WASM: `ward_sample_dataset`, `suggest_ews(csv)`, `analyze_ews(csv, spec_json)` (empty spec =
    detect), `analyze_ews_parquet`, `ews_markdown`, `ews_table_export(report_json, "cohort" |
    "patients", format)`.
  * Facade: `Study::{early_warning_spec, early_warning, early_warning_with}`, `EarlyWarning::{report,
    spec, cohort, patients, patient, markdown, cohort_table, patient_table}`,
    `ward_sample_dataset`, `rustclinica::longitudinal`.
  Part 2, signal quality and waveform features (`waveform`):
  * `run_waveform(&Dataset, &WaveformSpec) -> (WaveformResult, steps)`; `WaveformSpec {record?,
    time?, fs?, channels: [Channel {column, kind: ecg | ppg | respiration | other}],
    window_seconds (10), step_seconds?, psd_segment_seconds (4), thresholds: QualityThresholds
    {max_missing (0.1), flat_seconds (0.2), max_flat (0.05), max_clipped (0.01),
    ecg_min_kurtosis (5), ecg_psqi ([0.5, 0.8]), ecg_min_bassqi (0.95), ecg_heart_rate ([40,
    180]), ecg_max_rr_s (3), ecg_max_rr_ratio (2.2), min_band_purity (0.5)}}` with
    `WaveformSpec::detect`; `WaveformResult {spec, fs, channels: [ChannelInfo {column, kind,
    features}], records: [RecordSummary], summary: [ChannelSummary {column, windows, acceptable,
    reasons}], windows: [WindowRow {record?, index, start_s, end_s, acceptable, channels:
    [WindowChannel {quality: Quality {missing, flat, clipped, kurtosis?, skewness?, psqi?,
    bassqi?, purity?, acceptable, reasons}, values}]}], previews, notes}`; `feature_names(kind)`,
    `feature_table_csv`, `render_records`, `render_quality`, `render_features`,
    `waveform_markdown`. GlassBox step ids `waveform_windows`, `waveform_quality`,
    `waveform_features`, stage `longitudinal`.
  * Engine (`rustclinica_engine::waveform`): `WaveformReport {schema_version (1), engine_version,
    report_id, dataset_sha256, spec, result, trace, results_sha256}`; `analyze_waveform(csv,
    spec?)`, `analyze_waveform_source`, `suggest_waveform_source`, `waveform_hash`,
    `waveform_report_markdown`.
  * CLI: `sample monitor`, `waveform-spec <data>`, `waveform <data> [spec.json]`,
    `waveform-report <data> [spec.json] [--format F]`, `waveform-features <data> [spec.json]`.
  * REST: `POST /api/v1/waveform` (`{csv | parquet_base64, spec?}` → `WaveformReport`),
    `/api/v1/waveform/report` (→ `text/markdown`), `/api/v1/waveform/features` (→ `text/csv`).
  * WASM: `monitor_sample_dataset`, `suggest_waveform(csv)`, `analyze_waveform(csv, spec_json)`,
    `analyze_waveform_parquet`, `waveform_markdown`, `waveform_features_csv`,
    `waveform_table_export(report_json, "records" | "quality" | "features", format)`.
  * Facade: `Study::{waveform_spec, waveforms, waveforms_with}`, `Waveforms::{report, spec, fs,
    channels, records, quality, windows, feature, feature_csv, markdown, quality_table,
    record_table, feature_summary_table}`, `monitor_sample_dataset`.
  Part 3, landmark datasets (`landmark`) and mixed models (`rustclinica_stats::mixed`):
  * `build_landmarks(&Dataset, &LandmarkSpec) -> (Dataset, LandmarkResult, steps)`;
    `LandmarkSpec {patient, time, time_unit, time_origin: first_observation | as_recorded,
    predictors, baseline, event: {kind: indicator | time, column}, landmarks, horizon_hours,
    lookback_hours?, summaries: [last | hours_since_last | mean | min | max | slope | count],
    follow_up_end?, censoring: exclude | negative, test_fraction (0.25), seed (20260101)}` with
    `LandmarkSpec::detect` and `classify_columns`; `LandmarkResult {spec, patients,
    patients_with_event, rows, columns, outcome_column, feature_columns, landmarks:
    [LandmarkSummary {landmark_hours, rows, events, negatives, censored, event_before,
    left_before, prevalence?}], audit: LeakageAudit {observations_used,
    observations_after_landmark, observations_before_lookback, rows_using_future_values,
    rows_with_outcome_before_landmark, patients_in_both_partitions, latest_used_minus_landmark,
    passed}, split, missing, preview, notes}`; `dataset_csv`, `render_landmarks`, `render_audit`,
    `landmark_markdown`. GlassBox step ids `landmark_read`, `landmark_build`, `split`.
    Dataset columns: patient, `landmark_hours`, baseline, `<predictor>_<summary>`,
    `event_within_<H>h`, `split`.
  * `rustclinica_features::{grouped_split, grouped_kfold}`: patient-grouped split and folds,
    stratified by whether a group has any positive row.
  * `mixed::mixed_model(&Dataset, &MixedSpec) -> MixedResult`; `MixedSpec {outcome, fixed, group,
    random_slope?, method: reml | ml, categorical, reference}`; `MixedResult {spec, n_obs,
    n_groups, group_size, excluded_rows, fixed: [FixedEffect {name, term, estimate, se, z, p,
    ci_low, ci_high}], variance_components, re_correlation?, re_covariance, residual_variance,
    icc?, loglik, aic, bic, converged, iterations, groups: [GroupEffect {group, n, intercept,
    intercept_se, slope?, slope_se?}], rows: [FittedRow], plot_x?, notes}`; `render_mixed`,
    `mixed_markdown`, `nelder_mead`. Checked against statsmodels `MixedLM`.
  * Engine: `LandmarkReport {schema_version (1), engine_version, report_id, dataset_sha256, spec,
    result, landmark_csv_sha256, trace, results_sha256}`, `build_landmarks_csv`,
    `build_landmarks_source` (→ report and dataset CSV), `suggest_landmark_source`,
    `landmark_hash`, `landmark_report_markdown`; `MixedReport {…, spec, result, trace,
    results_sha256}`, `analyze_mixed`, `analyze_mixed_source`, `suggest_mixed`,
    `suggest_mixed_source`, `mixed_hash`, `mixed_report_markdown`; `sample::generate_inpatient`.
  * CLI: `sample inpatient`, `landmark-spec`, `landmark`, `landmark-report [--format F]`,
    `landmark-data`, `mixed-spec`, `mixed`, `mixed-report [--format F]`.
  * REST: `POST /api/v1/landmark` (→ `LandmarkReport`), `/api/v1/landmark/report`
    (→ `text/markdown`), `/api/v1/landmark/dataset` (→ `text/csv`), `POST /api/v1/mixed`
    (→ `MixedReport`), `/api/v1/mixed/report` (→ `text/markdown`).
  * WASM: `inpatient_sample_dataset`, `suggest_landmark`, `build_landmarks[_parquet]`
    (→ `{report, dataset_csv}`), `landmark_markdown`, `landmark_table_export(report_json,
    "landmarks" | "audit", format)`, `suggest_mixed`, `analyze_mixed[_parquet]`,
    `mixed_markdown`, `mixed_table_export(report_json, format)`.
  * Facade: `Study::{group_by, landmark_spec, landmarks, landmarks_with, mixed_spec,
    mixed_model}`, `Landmarks::{report, spec, landmarks, audit, split, rows, outcome_column,
    feature_columns, csv, study, markdown, table, audit_table}`, `MixedModel::{report, result,
    fixed, coefficient, variance_components, icc, group_effects, markdown, table}`,
    `inpatient_sample_dataset`.
  Part 4, single-patient clinical timeline (`timeline`):
  * `build_timeline(&Dataset, &TimelineSpec) -> (TimelineResult, steps)`; `TimelineSpec {patient,
    time, time_unit, patient_id?, vitals, labs, events, states, ews?, landmark_times_hours,
    landmark_horizon_hours (24), min_segment (4)}` with `TimelineSpec::detect`;
    `reference_range_for(column, values) -> Option<ReferenceRange>`; `TrackRole: vital | lab`;
    `RangeFlag: normal | low | high | unknown`; `ReferenceRange {low, high, unit, note}`;
    `TrackPoint {time_hours, timestamp?, value, flag}`; `TrendSegment {start_hours, end_hours, n,
    mean, sd, slope_per_hour?}`; `TimelineTrack {column, role, reference_range?, points, min?,
    max?, last?, out_of_range, change_points_hours, segments}`; `EwsPoint {time_hours, timestamp?,
    news2?, risk?, qsofa?, qsofa_high?, measured_components, any_red_score}`; `EventKind: event |
    intervention | state_change`; `EventMarker {time_hours, timestamp?, column, label, kind}`;
    `LandmarkStatus: at_risk_event | at_risk_event_free | at_risk_censored |
    event_before_landmark | not_yet_observed | no_event_column`; `LandmarkContext {landmark_hours,
    horizon_hours, at_risk, status, event_hours?, last_observation_hours?}`; `KeyValue {key,
    value}`; `PatientSummary {patient_id, observations, first_hours, last_hours, span_hours,
    peak_news2?, peak_risk?, event_count, out_of_range_count, baseline}`; `TimelineResult
    {patient_id, n_patients, observations, first_hours, last_hours, span_hours, baseline, tracks,
    ews, peak_news2?, peak_risk?, ews_slope_per_hour?, events, landmarks, patients, warnings}`;
    `render_tracks`, `render_events`, `render_patients`, `timeline_markdown`. GlassBox step ids
    `timeline_roster`, `timeline_tracks`, `timeline_context`, stage `longitudinal`.
  * Engine (`rustclinica_engine::timeline`): `TIMELINE_SCHEMA_VERSION (1)`, `TimelineReport
    {schema_version, engine_version, report_id, dataset_sha256, spec, result, trace,
    results_sha256}`; `suggest_timeline_source`, `analyze_timeline_source`,
    `analyze_timeline_csv`, `timeline_hash`, `timeline_report_markdown`.
  * CLI: `timeline-spec <data>`, `timeline <data> [spec.json] [--patient ID]`,
    `timeline-report <data> [spec.json] [--patient ID] [--format F]`.
  * REST: `POST /api/v1/timeline` (`{csv | parquet_base64, spec?, patient_id?}` →
    `TimelineReport`) and `POST /api/v1/timeline/report` (→ `text/markdown`).
  * WASM: `suggest_timeline(csv)`, `analyze_timeline(csv, spec_json)`,
    `analyze_timeline_parquet(bytes, spec_json)`, `timeline_markdown(report_json)`,
    `timeline_table_export(report_json, "tracks" | "events" | "patients", format)`.
  * Facade: `Study::{timeline_spec, timeline, timeline_with}`, `Timeline::{report, spec, result,
    patient_id, patients, tracks, ews, events, landmarks, markdown, tracks_table, events_table,
    patients_table}`.
* **Clinical AutoML** (`rustclinica_engine::automl`, ADR 0019):
  * `AutoMlObjective: clinical_composite | auroc | brier` (default `clinical_composite`:
    `0.60 * cv_auroc + 0.25 * (1 - cv_brier) + 0.15 * (1 - min(|cv_cal_slope - 1|, 1))`);
    `SearchPreset: quick | standard | thorough` (6, 10, or 14 candidates across all six model
    families); `AutoMlCandidateSpec {name, config: ModelConfig}`; `AutoMlSpec {outcome,
    positive_class, id_columns, group_column?, sensitive_columns, cv_folds (5), seed (42),
    preset (standard), objective (clinical_composite), include_neural_net (true),
    custom_candidates}` with `AutoMlSpec::detect`.
  * `CandidateResult {rank, name, family, config, cv_auroc, cv_auroc_sd, cv_auprc, cv_brier,
    cv_ece, cv_cal_slope, cv_cal_intercept, test_auroc, test_brier, test_ece, test_cal_slope,
    fairness_max_auroc_gap?, objective_score, warnings}`; `AutoMlResult {n_rows, n_features,
    n_candidates, cv_folds, grouped, objective, leaderboard, recommended_index,
    recommendation_summary, governance_notice, warnings}`; `AUTOML_SCHEMA_VERSION (1)`;
    `AutoMlReport {schema_version, engine_version, report_id, dataset_sha256, spec, result,
    trace, results_sha256}`. Strictly advisory: never auto-deploys or overwrites a model.
    GlassBox step ids `automl_search_space`, `automl_evaluate`, `automl_rank`, stage `automl`.
  * Engine: `suggest_automl_source`, `analyze_automl_source`, `analyze_automl_csv`,
    `automl_hash`, `render_leaderboard`, `automl_report_markdown`.
  * CLI: `automl-spec <data>`, `automl <data> [spec.json] [--preset P]`, `automl-report <data>
    [spec.json] [--preset P] [--format F]`.
  * REST: `POST /api/v1/automl` (`{csv | parquet_base64, spec?, preset?}` → `AutoMlReport`) and
    `POST /api/v1/automl/report` (→ `text/markdown`).
  * WASM: `suggest_automl(csv)`, `analyze_automl(csv, spec_json)`,
    `analyze_automl_parquet(bytes, spec_json)`, `automl_markdown(report_json)`,
    `automl_table_export(report_json, format)`.
  * Facade: `Study::{automl_spec, automl, automl_with}`, `AutoMl::{report, spec, result,
    leaderboard, recommended, markdown, leaderboard_table}`.
* **Clinical Imaging** (`rustclinica-imaging`, ADR 0020):
  * `RoiBox {x, y, width, height}`; `ClinicalImage {id, modality, label?, width, height,
    pixel_spacing_mm, pixels, roi?}`; `ImagingSpec {histogram_bins (16), glcm_levels (16),
    min_snr_db (8.0), max_clip_fraction (0.15), min_sharpness (0.0005)}`; `QcStatus: pass | warn |
    fail`; `ImageQc {snr_db, cnr, dynamic_range, clipped_low_fraction, clipped_high_fraction,
    sharpness, status, flags}`; `HistogramBin {low, high, count, proportion}`;
    `FirstOrderFeatures {n_pixels, mean, sd, min, max, median, iqr, p10, p90, skewness, kurtosis,
    energy, entropy, histogram}`; `GlcmFeatures {levels, contrast, dissimilarity, homogeneity, asm,
    energy, correlation}` (symmetric 4-orientation 0°/45°/90°/135° averaged); `ImageAnalysis {id,
    modality, label?, width, height, pixel_spacing_mm, roi?, qc, first_order, glcm}`;
    `ImagingResult {n_images, n_pass, n_warn, n_fail, pass_rate, images, radiomics_csv, warnings}`.
    `analyze_images(&[ClinicalImage], &ImagingSpec) -> (ImagingResult, steps)`, `render_qc`,
    `render_features`, `imaging_markdown`; `sample::{imaging_sample_cohort, imaging_sample_json}`.
    GlassBox step ids `imaging_qc`, `imaging_radiomics`, `imaging_cohort_summary`, stage `imaging`.
  * Engine (`rustclinica_engine::imaging`): `IMAGING_SCHEMA_VERSION (1)`, `ImagingReport
    {schema_version, engine_version, report_id, input_sha256, spec, result, trace,
    results_sha256}`; `imaging_sample_dataset`, `analyze_imaging_json`, `imaging_hash`,
    `imaging_report_markdown`.
  * CLI: `sample imaging`, `imaging <images.json> [spec.json]`, `imaging-report <images.json>
    [spec.json] [--format F]`.
  * REST: `POST /api/v1/imaging` (`{images, spec?}` → `ImagingReport`) and
    `POST /api/v1/imaging/report` (→ `text/markdown`).
  * WASM: `imaging_sample_dataset()`, `analyze_imaging(images_json, spec_json)`,
    `imaging_markdown(report_json)`, `imaging_table_export(report_json, "qc" | "features", format)`.
  * Facade: `ImagingStudy::{from_json, from_json_with, report, result, radiomics_csv, study,
    markdown, qc_table, features_table}`, `imaging_sample_dataset`, `rustclinica::imaging`.
* **Omics** (`rustclinica-omics`, ADR 0023):
  * Data model: `OmicsDataset {platform: olink | soma_scan | generic, scale: log2 | raw, samples:
    [SampleMeta {sample_id, participant_id, plate?, timepoint?}], features: [FeatureMeta {id,
    uniprot?, assay?, panel?, lod_by_plate}], values (row-major, null = missing), below_lod,
    qc_warning}` with `validate`, `subset`, `to_wide_csv`.
  * Import: `import_olink_long(dataset, OlinkColumns)` (defaults `SampleID, OlinkID, NPX, UniProt,
    Assay, Panel, PlateID, QC_Warning, LOD`; `OlinkColumns::detect`), `import_somascan_tidy` and
    `import_wide` (`WideColumns {sample_id, features (empty = auto), plate?, participant?,
    timepoint?, metadata, scale}`); `link_clinical(omics, clinical, id_column, LinkBy::{Sample,
    Participant}, strict) -> Linked {omics, clinical, id_column, unmatched_omics,
    unmatched_clinical}`. GlassBox step ids `omics_import`, `omics_link`, stage `omics`.
  * QC: `run_qc(omics, QcSpec {sample_max_missing (0.2), sample_max_below_lod (0.5),
    exclude_qc_warning (true), protein_max_missing (0.2), protein_max_below_lod (0.5),
    protein_min_sd (1e-6), protein_max_mode_share (0.95), pca_sd (4), median_iqr_sd (3)}) ->
    QcResult {spec, samples [SampleQc {sample_id, plate?, missing_share, below_lod_share,
    qc_warning, pc1?, pc2?, panels [PanelStats {panel, median, iqr, outlier}], reasons,
    excluded}], proteins [ProteinQc {id, panel?, missing_share, below_lod_share, sd, reasons,
    excluded}], pca? {n_samples, n_proteins, sdev, variance_explained, converged}, kept_samples,
    kept_proteins, summary}` with `QcResult::apply`; `pca_scores`. GlassBox step id `omics_qc`.
  * Normalisation: `NormaliseSpec {plate_centring (false), lod: {method: keep | lod |
    lod_over_sqrt2 | exclude_above, max_share?}, imputation: {method: none | half_min | knn, k?},
    unseen_plate: centre_on_itself | error}`; `fit_normaliser(omics, train_rows, spec) ->
    NormaliseParams {spec, features, log2, excluded, plate_medians, overall_medians, half_min,
    knn_reference?, n_train}`; `NormaliseParams::apply(omics) -> (OmicsDataset, StepRecord)`;
    `normalise(omics, spec)` (fit on all, apply); `plate_diagnostics -> PlateDiagnostics {plates
    [PlateSummary {plate, n_samples, median, iqr}], r_squared, median_r_squared,
    proteins_over_10_percent}`. GlassBox step id `omics_normalise`.
  * Association: `AssocSpec {variable, covariates, categorical, direction: outcome_on_protein |
    protein_on_exposure, family: linear | logistic, positive_level?, standardise (true),
    plate_covariate (true), fdr (0.05)}`; `associate(linked, spec) -> AssocResult {spec, family,
    terms, proteins [ProteinAssoc {id, assay?, panel?, n, events?, estimate, std_error, ci,
    p_value, q_value, p_bonferroni, odds_ratio?, significant, notes}], failed [{id, reason}],
    n_tested, n_significant_fdr, n_significant_bonferroni, inflation, bonferroni_line, volcano
    [{id, label, estimate, neg_log10_p, significant}], manhattan [{id, panel, position,
    neg_log10_p, significant}]}`. GlassBox step id `omics_association`. Uses
    `rustclinica_stats::regression::fit_matrix -> MatrixFit {beta, std_error, residual_df, sigma?,
    deviance, converged, iterations, separation}`.
  * Risk scores: `RiskSpec {outcome, positive_level?, clinical, outer_folds (5), inner_folds (5),
    alphas ([0.5, 1]), n_lambda (25), lambda_min_ratio (0.01), normalise: NormaliseSpec,
    penalise_clinical (false), bootstrap (2000), seed}`; `risk_scores(linked, spec) -> RiskResult
    {spec, n, events, n_dropped, n_proteins, performance [Performance {kind: clinical | proteins |
    combined, auroc, auroc_ci, brier, calibration_in_the_large, calibration_intercept?,
    calibration_slope?, calibration_curve [{n, mean_predicted, observed}], roc}], comparisons
    [AurocDifference {a, b, difference, delong_ci, delong_p, bootstrap_ci, bootstrap_resamples}],
    folds [FoldFit {fold, kind, n_train, n_test, alpha?, lambda?, proteins_selected, auroc?}],
    selection [SelectedProtein {id, label, frequency_proteins, frequency_combined,
    final_coefficient}], out_of_fold [{sample_id, fold, outcome, clinical, proteins, combined}],
    tuning {kind: [TuningCurve {alpha, lambdas, deviance}]}, models [RiskModel]}`;
    `RiskModel {kind, clinical, normaliser?, columns, means, sds, intercept, coefficients, alpha?,
    lambda?, n_train}` with `predict(linked)`; `fit_risk_model(linked, spec, kind, rows)`;
    `validate_risk_model(model, linked, outcome, positive_level) -> ExternalValidation {kind, n,
    events, n_missing, performance}`. GlassBox step ids `omics_risk`, `omics_risk_validation`.
    Uses `rustclinica_ml::elastic_net::ElasticNetLogistic::{fit_path, lambda_max}` (warm-started
    path with penalty factors, strong rules and KKT checks).
  * Golden validation: `validation/omics/make_golden.R` (R: prcomp, lm, glm, p.adjust, glmnet, pROC) and `make_golden_knn.py` (scikit-learn), not run in CI, write
    `crates/rustclinica-omics/tests/golden/*.json` from `fixture.csv`; `tests/golden.rs`
    compares.
  * Synthetic data: `sample::{synthetic_cohort(SyntheticSpec), SyntheticCohort {omics, clinical,
    truth}, Truth {signal, bad_samples, low_detection, plate_offsets, intercept}}` with
    `olink_long_csv` and `clinical_csv`.
  * Engine (`rustclinica_engine::omics`): `OmicsFormat: olink_long | somascan_tidy | wide`;
    `OmicsStage: qc | association | risk | all`; `OmicsSpec {format, olink?, wide?, id_column
    ("sample_id"), link_by, strict_link, qc, normalise, association?, risk?}` with
    `OmicsSpec::{sample, for_stage}`; `OmicsReport {schema_version, engine_version, report_id,
    omics_sha256, clinical_sha256, spec, platform, scale, samples_imported, proteins_imported,
    samples_linked, unmatched_omics, unmatched_clinical, plates_before, plates_after, qc,
    association?, risk?, trace, results_sha256}`; `run_omics(omics_csv, clinical_csv, spec)`,
    `omics_hash`, `omics_report_markdown`, `omics_sample_dataset(participants, proteins, null) ->
    (olink_csv, clinical_csv)`. `results_sha256` is identical natively and in WebAssembly
    (`validation/omics/wasm_native_hash.json`, checked by an engine test and by
    `apps/web/scripts/omics-hash-check.mjs` in CI).
  * Workflow nodes: `omics_import` (params `{"sample": {participants, proteins, null}}` or
    `{omics_csv, format, id_column, link_by}` linked to the root data), `omics_qc`,
    `omics_normalise`, `omics_association`, `omics_risk_score`; each needs an upstream
    `omics_import`. Preset `omics_biomarker`.
  * CLI: `sample omics | omics-clinical [--null]`, `omics-spec`, `omics | omics-qc | omics-assoc |
    omics-risk | omics-report <omics.csv> <clinical.csv> [spec.json]`.
  * REST: `POST /api/v1/omics`, `/api/v1/omics/qc`, `/api/v1/omics/assoc`, `/api/v1/omics/risk`
    (`{omics_csv, clinical_csv, spec?}` → `OmicsReport`) and `/api/v1/omics/report`
    (→ `text/markdown`).
  * WASM: `omics_sample_dataset(participants, proteins, null)` (→ `{omics_csv, clinical_csv}`),
    `omics_default_spec()`, `run_omics(omics_csv, clinical_csv, spec_json)`,
    `omics_markdown(report_json)`, `omics_check(report_json)`.
  * Facade: `OmicsStudy::{from_csv, synthetic, format, link, qc, normalise, associate,
    association, risk_score, risk, with_spec, spec, run}` → `OmicsRun::{report, qc, association,
    risk, significant_proteins, markdown}`; `rustclinica::omics` re-exports the crate.
  * Web: the Proteomics & Omics workspace (`/app/omics`): QC with PCA, volcano and top proteins,
    model comparison (AUROC with CIs, ΔAUROC by DeLong and bootstrap, ROC, calibration),
    selection frequencies, GlassBox trace.
* **Visual Workflow Studio** (`rustclinica_engine::workflow`, ADR 0021):
  * `NodeKind: data_source | data_quality | table_one | landmarks | train_evaluate | auto_ml |
    fairness_audit | omics_import | omics_qc | omics_normalise | omics_association |
    omics_risk_score`; `NodeStatus: succeeded | warning | skipped | failed`; `WorkflowNode {id,
    label, kind, x, y, params}`; `WorkflowEdge {from, to, label?}`; `WorkflowSpec {name,
    description, nodes, edges}` with `WorkflowSpec::{presets, preset}` (`clinical_prediction`,
    `governed_automl`, `longitudinal_landmark`, `omics_biomarker`).
  * `WorkflowValidation {valid, execution_order, errors, warnings}` via `validate_workflow`
    (deterministic Kahn's topological sort keyed by declaration order, `DataSource` root check,
    `FairnessAudit` ancestor `TrainEvaluate` check).
  * `MetricPair {key, value}`; `WorkflowNodeResult {id, label, kind, status, summary, metrics,
    warnings}`; `WorkflowResult {name, execution_order, nodes, n_succeeded, n_warnings, warnings,
    governance_notice}`; `WORKFLOW_SCHEMA_VERSION (1)`; `WorkflowReport {schema_version,
    engine_version, report_id, dataset_sha256, spec, result, trace, results_sha256}`. Derived CSVs
    (`Landmarks`) and `ExperimentRecord`s (`TrainEvaluate`) propagate downstream via upstream BFS.
    GlassBox step ids `workflow_validate`, `workflow_execute`, `workflow_summarize`, stage
    `workflow`.
  * Engine: `validate_workflow`, `run_workflow_source`, `run_workflow_csv`, `workflow_hash`,
    `render_workflow_summary`, `workflow_report_markdown`.
  * CLI: `workflow-preset [NAME]`, `workflow-validate <spec.json>`, `workflow-run <data>
    [spec.json] [--preset NAME]`, `workflow-report <data> [spec.json] [--preset NAME] [--format F]`.
  * REST: `POST /api/v1/workflow/validate` (`WorkflowSpec` → `WorkflowValidation`),
    `POST /api/v1/workflow/run` (`{csv | parquet_base64, spec?, preset?}` → `WorkflowReport`),
    `POST /api/v1/workflow/report` (→ `text/markdown`).
  * WASM: `workflow_preset(name)`, `validate_workflow_json(spec_json)`,
    `run_workflow(csv, spec_json)`, `run_workflow_parquet(bytes, spec_json)`,
    `workflow_markdown(report_json)`, `workflow_table_export(report_json, format)`.
  * Facade: `Study::{workflow_preset, run_workflow}`, `WorkflowRun::{report, spec, result, nodes,
    markdown, table}`, re-exported `validate_workflow`, `WorkflowSpec`, `WorkflowNode`,
    `WorkflowEdge`, `NodeKind`, `NodeStatus`.
* **Bias Intelligence, Sentinel Monitoring & Model Registry** (ADR 0022):
  * **Intersectional bias** (`rustclinica_bias::intersectional`): `IntersectionalStratum {axes,
    label, n, events, prevalence, mean_predicted, calibration_oe?, auroc?, brier, tpr?, fpr?,
    selection_rate}`; `IntersectionalAudit {threshold, min_group_size, axes, strata,
    worst_group_auroc?, auroc_gap?, equalized_odds_gap?, disparate_impact_ratio?,
    max_calibration_oe_dev?, warnings}`; `intersectional_audit(dataset, row_indices, y_true, y_prob,
    sensitive_columns, threshold, min_group_size) -> (IntersectionalAudit, StepRecord)`. Age
    columns binned into `<50`, `50-69`, `>=70`; other numeric columns into tertiles; categorical
    columns by level. GlassBox step id `intersectional_bias_audit`, stage `fairness`.
  * **Sentinel monitoring** (`rustclinica_engine::sentinel`): `DriftLevel: stable | moderate |
    significant`; `SentinelStatus: stable | watch | action_required`; `SentinelSpec {psi_warn
    (0.10), psi_alert (0.25), max_auroc_drop (0.05), calibration_oe_tolerance (0.20),
    min_group_size (15)}`; `FeatureDrift {column, ref_mean, ref_sd, dep_mean, dep_sd, smd, ks_stat,
    psi, level}`; `SentinelResult {status, n_reference, n_deployment, feature_drift,
    max_feature_psi, n_shifted_features, prediction_psi, prediction_ks, ref_mean_pred,
    dep_mean_pred, dev_auroc, dep_auroc?, auroc_delta?, dev_brier, dep_brier?, calibration_oe?,
    calibration_slope?, intersectional_bias?, proposed_actions, governance_notice, warnings}`;
    `SENTINEL_SCHEMA_VERSION (1)`; `SentinelReport {schema_version, engine_version, report_id,
    reference_sha256, deployment_sha256, spec, result, trace, results_sha256}`. Strictly advisory:
    never automatically retrains, recalibrates, or redeploys models. GlassBox step ids
    `sentinel_covariate_shift`, `sentinel_prediction_and_calibration`, `intersectional_bias_audit`,
    `sentinel_governance_review`, stage `monitoring` (and `fairness` for the bias step). Engine:
    `analyze_sentinel_source`, `analyze_sentinel_csv`, `sentinel_hash`, `render_drift_table`,
    `render_intersectional_table`, `sentinel_report_markdown`.
  * **Model Registry** (`rustclinica_store::registry`): `ModelStage: draft | validated | approved |
    deployed | retired`; `GovernanceApproval {approver, role, decision, rationale, recorded_at,
    signature_hex?}`; `RegistryEvent {timestamp, action, from_stage?, to_stage, actor, note}`;
    `ModelCard {model_id, name, version, stage, experiment_id, results_sha256, model_family,
    intended_use, test_auroc, test_brier, approvals, audit_trail}`; stateless WASM-compatible
    `create_model_card`, `promote_model_card` (mandatory non-empty `approver`, `role`, `rationale`
    for `approved` and `deployed`; no stage skipping; `retired` is terminal); file-backed
    `ModelRegistry::{open, dir, register, list, get, promote}` storing atomic
    `<model_id>.card.json` files (default `DEFAULT_REGISTRY_DIR = ".rustclinica/registry"`).
  * CLI: `sentinel <record.json> <reference_data> <deployment_data> [spec.json]`,
    `sentinel-report <record.json> <reference_data> <deployment_data> [spec.json] [--format F]`,
    `registry list [--dir DIR]`, `registry register <record.json> --name NAME --intended-use TEXT
    [--version N] [--actor NAME] [--dir DIR]`, `registry promote <model_id> --to <stage>
    [--approver NAME --role ROLE --rationale TEXT] [--decision TEXT] [--actor NAME] [--dir DIR]`.
  * REST: `POST /api/v1/sentinel` (`{record, reference_csv, deployment_csv, spec?}` →
    `SentinelReport`), `POST /api/v1/sentinel/report` (→ `text/markdown`),
    `POST /api/v1/registry/card` (`{record, name, version?, intended_use, actor?, timestamp?}` →
    `ModelCard`), `POST /api/v1/registry/promote` (`{card, target, approval?, actor?, timestamp?}`
    → `ModelCard`, 422 when approval is missing for `approved`/`deployed`).
  * WASM: `analyze_sentinel(record_json, reference_csv, deployment_csv, spec_json)`,
    `sentinel_markdown(report_json)`, `sentinel_table_export(report_json, "drift" |
    "intersectional", format)`, `registry_create_card(record_json, name, version, intended_use,
    actor, timestamp)`, `registry_promote_card(card_json, target_stage, approval_json, actor,
    timestamp)`.
  * Facade: `Study::{sentinel, sentinel_with}`, `SentinelMonitor::{report, result, status, drift,
    intersectional_bias, markdown, drift_table, intersectional_table}`, and re-exported
    `SentinelSpec`, `SentinelStatus`, `DriftLevel`, `IntersectionalAudit`, `ModelCard`,
    `ModelStage`, `GovernanceApproval`, `RegistryEvent`, `ModelRegistry`, `create_model_card`,
    `promote_model_card`.
* **Statistical Studio** (`rustclinica-stats`, ADR 0016). Public API:
  * `tests::*`, each returning `TestResult {test, statistic_name, statistic, df, df2, p_value,
    null_hypothesis, estimate: Estimate?, effect_size: Estimate?, n, notes, p_adjusted?}` with
    `Estimate {name, value, ci: [lo, hi]?}`.
  * `tests::adjust_p(p, Adjustment)`, where `Adjustment` is `none | bonferroni | holm | hochberg |
    benjamini_hochberg | benjamini_yekutieli`.
  * `table_one::{table_one(dataset, TableOneSpec) -> TableOne, render(&TableOne, TableFormat)}`,
    where `TableFormat` is `markdown | html | latex | csv`.
  * `analysis::run_plan(dataset, AnalysisPlan) -> (Vec<AnalysisResult>, Vec<StepRecord>)`.
  * `regression::{regression(dataset, RegressionSpec) -> RegressionResult, render(&RegressionResult,
    TableFormat), to_markdown}`. `RegressionSpec {outcome, predictors, family: linear | logistic |
    poisson, positive_level?, exposure?, categorical?, reference?}`.
  * `survival::{kaplan_meier(dataset, SurvivalSpec) -> SurvivalResult, cox(dataset, CoxSpec) ->
    CoxResult, render_km, render_cox, km_markdown, cox_markdown}`. `SurvivalSpec {time, event,
    event_level?, group?, weight: log_rank | wilcoxon | tarone_ware, times?}`; `CoxSpec {time,
    event, event_level?, predictors, categorical?, reference?}`.
  * `diagnostic::{diagnostic_accuracy(dataset, DiagnosticSpec) -> DiagnosticResult, roc(dataset, RocSpec) ->
    RocResult, cohen_kappa(dataset, KappaSpec) -> KappaResult, bland_altman(dataset, BlandAltmanSpec) ->
    BlandAltmanResult, icc(dataset, IccSpec) -> IccResult}`, with `render_*` and `*_markdown` for
    each. `DiagnosticSpec {test, reference, test_positive?, threshold?, direction: higher | lower,
    reference_positive?, prevalence?}`; `RocSpec {reference, reference_positive?, markers,
    directions?}`; `KappaSpec {a, b, weights: none | linear | quadratic, levels?}`;
    `BlandAltmanSpec {a, b, relative}`; `IccSpec {raters}`.
  * `dist::{f_quantile(p, d1, d2), nct_cdf(t, df, delta), ncf_sf(f, d1, d2, lambda)}`.
  * `power::{solve(PowerSpec) -> PowerResult, power_at(design, sizes, alpha, sided),
    run_power_plan(PowerPlan) -> (Vec<PowerAnalysis>, Vec<StepRecord>), render_power,
    power_markdown}`. `PowerSpec {design (flattened, tagged by `design`), solve_for: sample_size |
    power | effect, alpha (0.05), sided: two_sided | one_sided, power (0.8), n?, dropout (0)}`;
    designs `two_means {difference, sd, ratio} | paired_means {difference, sd_difference} |
    one_mean {difference, sd} | two_proportions {p1, p2, ratio, method: pooled | arcsine} |
    one_proportion {p0, p1} | anova {means, sd} | correlation {r, r0} | survival {hazard_ratio,
    event_probability_1, event_probability_2, ratio, method: schoenfeld | freedman} | auc {auc,
    auc0, ratio} | diagnostic_precision {sensitivity, specificity, prevalence, half_width}`.
    `PowerResult {design, test, solve_for, alpha, sided, power, achieved_power?, n_exact, groups:
    [{name, n}], n_total, dropout, n_enrol, events?, effect: [Estimate], curve: [[n, power]],
    statement, notes}`. `PowerPlan {calculations}`; `PowerAnalysis {title, spec, result}`.
  * `signal::{fft, rfft, detrend, hann, welch, periodogram, spectrogram, band_power, butterworth
    (order, kind, cutoffs, fs) -> Sos, sosfilt, sosfilt_zi, sosfiltfilt, sos_response,
    autocorrelation, pelt(x, cost, min_size, penalty), default_penalty, noise_sd, r_peaks(ecg, fs),
    hrv(rr_ms) -> Hrv, synthetic_ecg}`. `Sos {sections: [[b0, b1, b2, 1, a1, a2]]}`.
  * `signal_analysis::{filter_signal, spectrum, spectrogram_signal, ecg_analysis, hrv_analysis,
    autocorrelation_signal, change_points}`, with `render_*` and `*_markdown`. `FilterSpec {signal,
    fs, kind: lowpass | highpass | bandpass | bandstop, low?, high?, order (4), zero_phase
    (true)}`; `SpectrumSpec {signal, fs, method: welch | periodogram, segment_seconds (4), overlap
    (0.5), detrend: constant | linear | none, bands: [{name, low, high}]}`; `SpectrogramSpec
    {signal, fs, segment_seconds (2), overlap (0.5), max_frequency?}`; `EcgSpec {signal, fs,
    rate_changes (true)}`; `HrvSpec {rr}`; `AutocorrelationSpec {signal, max_lag (40), fs?}`;
    `ChangePointSpec {signal, fs?, cost: mean | mean_variance, penalty?, min_size (5)}`.
    `FilterResult` serialises its filter type as `filter_kind`.

  Plan types:
  * `AnalysisPlan {analyses: [AnalysisSpec], adjustment}`. `AnalysisSpec` is tagged by `type`:
    `table_one | compare_groups | paired | one_sample | association | mcnemar | correlation |
    normality | equal_variances | proportion | goodness_of_fit | regression | kaplan_meier | cox |
    diagnostic | roc | kappa | bland_altman | icc | filter | spectrum | spectrogram | ecg | hrv |
    autocorrelation | change_points`.
  * `AnalysisResult {title, spec, output, warnings?}`. `output` is tagged by `kind`:
    `table_one | test {test, groups?, table?, measures?, checks?} | correlation {method, variables,
    pairs} | tests {tests: [[name, TestResult]]} | regression (RegressionResult) | survival
    (SurvivalResult) | cox (CoxResult) | diagnostic | roc | kappa | bland_altman | icc | filter |
    spectrum | spectrogram | ecg | hrv | autocorrelation | change_points`. ROC DeLong comparisons
    are adjusted with the plan's tests; signal results (including Ljung–Box) are not.
  * A failed analysis has no result. Its step carries a warning starting "Not computed:".

  Engine (`rustclinica_engine::statistics`):
  * `StatisticsConfig {cleaning?: StatisticsCleaning, ...AnalysisPlan (flattened)}`.
  * `StatisticsReport {schema_version (1), engine_version, report_id, dataset_sha256, config,
    profile, rows_analysed, results, trace, results_sha256}`.
  * `analyze(csv, cfg)`, `analyze_source`, `default_statistics_config`, `statistics_hash`,
    `statistics_markdown`. GlassBox step ids are `analysis_{n}` and `adjust`, with stage
    `statistics`.
  * Power (`rustclinica_engine::power`): `PowerReport {schema_version (1), engine_version,
    report_id, plan, results, trace, results_sha256}`; `plan_power`, `power_hash`,
    `default_power_plan`, `power_report_markdown`. Step ids `power_{n}`, stage `power`.

  Interfaces:
  * CLI: `stats <data> [plan.json]`, `stats-report`, `stats-plan`, `table1 <data> [group]
    [--format F]`, `power [plan.json]`, `power-report`, `power-plan`.
  * REST: `POST /api/v1/statistics` (`{csv | parquet_base64, config?}` → `StatisticsReport`) and
    `POST /api/v1/statistics/report` (→ `text/markdown`); `POST /api/v1/power` (`{plan?}` →
    `PowerReport`) and `POST /api/v1/power/report` (→ `text/markdown`).
  * WASM: `suggest_statistics[_parquet]`, `analyze_statistics[_parquet]`, `statistics_markdown`,
    `table_export(report_json, index, format)` (Table 1, regression, Kaplan–Meier, Cox,
    diagnostic accuracy, ROC, kappa, Bland–Altman, ICC, filter, spectrum, ECG, HRV,
    autocorrelation or change points), `survival_sample_dataset`, `diagnostic_sample_dataset`,
    `signal_sample_dataset`, `default_power_plan`, `plan_power`, `power_markdown`,
    `power_table_export(report_json, index, format)`.
  * Facade: `Study::{table_one, statistics}`, `Analysis::*`, and
    `Statistics::{report, results, table_one, table_one_markdown, table_one_as, markdown, tests,
    models, survival, cox_models, accuracy, rocs, kappas, bland_altman, iccs, summary, warnings}`,
    `Analysis::{linear, logistic, poisson, regression, survival, kaplan_meier, cox, diagnostic,
    accuracy_at, roc, kappa, bland_altman, icc}`, `p_text`, `survival_sample_dataset`,
    `diagnostic_sample_dataset`; `power::{two_means, paired_means, one_mean, two_proportions,
    one_proportion, anova, correlation, survival, auc, diagnostic_precision, with_ratio, plan}`
    with `PowerSpecExt::{with_alpha, with_power, with_dropout, one_sided, power_with, effect_with,
    solve}`.
