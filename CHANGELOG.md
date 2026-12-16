# Changelog

All notable changes are documented here. The format follows Keep a Changelog; versions follow SemVer.

## [0.2.0] - Unreleased

### Added
* Proteomics and omics module (`rustclinica-omics`, ADR 0023): import, clinical linking, QC,
  normalisation, association testing, protein risk scores by nested cross-validation, engine
  report, workflow nodes, CLI, REST, WebAssembly, facade and the Proteomics & Omics workspace.
  Full notes in [docs/omics/CHANGELOG_v0.2.md](docs/omics/CHANGELOG_v0.2.md).
* Tutorial 25: predicting a pregnancy complication from plasma proteomics.

### Changed
* `rustclinica-stats::regression::fit_matrix` for design-matrix fits, used by the association
  scans; separation is flagged when fitted probabilities reach 1e-8 of 0 or 1.
* `rustclinica-ml::elastic_net::fit_path`: warm-started penalty paths with penalty factors,
  strong rules and KKT checks (matches R glmnet to 1e-6).
* Engine version 0.2.0. Results hashes include the engine version, so they differ from 0.1.0
  for identical inputs.

## [0.1.0] - Unreleased

### Added (after initial merge)
* Phase 4 — Bias Intelligence, Sentinel Monitoring & Model Registry (ADR 0022):
  * **Intersectional subgroup bias intelligence (`rustclinica_bias::intersectional`):**
    `intersectional_audit` evaluates single sensitive attributes and every pairwise intersection
    (auto-binning numeric age into `<50`, `50-69`, `>=70` and other numeric columns into tertiles),
    computing per-stratum AUROC, Brier score, calibration `O:E`, TPR, FPR, selection rate, plus
    `worst_group_auroc`, `auroc_gap`, `equalized_odds_gap`, `disparate_impact_ratio`, and
    `max_calibration_oe_dev` with GlassBox step `intersectional_bias_audit`.
  * **Sentinel post-deployment monitoring (`rustclinica_engine::sentinel`):** monitors a frozen
    `ExperimentRecord` on deployment vs reference cohorts for per-feature covariate shift (10-bin
    PSI, two-sample KS, pooled-SD SMD), prediction drift (PSI, KS), deployment AUROC/Brier/O:E/
    calibration slope, and intersectional bias, synthesizing `SentinelStatus` (`stable`, `watch`,
    `action_required`) and concrete `proposed_actions`. Strictly advisory: never automatically
    retrains, recalibrates, or redeploys clinical models. Records `@glassbox` steps
    `sentinel_covariate_shift`, `sentinel_prediction_and_calibration`, `intersectional_bias_audit`,
    and `sentinel_governance_review` with deterministic `report_id` and `results_sha256`.
  * **Governed Model Registry (`rustclinica_store::registry`):** versioned `ModelCard`s linked to
    `experiment_id` and `results_sha256`, finite-state lifecycle (`draft -> validated -> approved ->
    deployed -> retired`), mandatory human `GovernanceApproval` (`approver`, `role`, `rationale`)
    for `approved` and `deployed`, append-only `audit_trail`, WASM-compatible stateless helpers
    (`create_model_card`, `promote_model_card`), and atomic file-backed `ModelRegistry`
    (`.rustclinica/registry`).
  * **Interfaces:** facade `Study::{sentinel, sentinel_with}`, `SentinelMonitor`, and registry
    re-exports; CLI `sentinel`, `sentinel-report` (with `--format`), `registry list | register |
    promote`; REST `POST /api/v1/sentinel`, `/api/v1/sentinel/report`, `/api/v1/registry/card`,
    `/api/v1/registry/promote`; WASM `analyze_sentinel`, `sentinel_markdown`,
    `sentinel_table_export`, `registry_create_card`, `registry_promote_card`; **Sentinel &
    Registry** web workspace.
  * **Docs:** ADR 0022, tutorial 24, example `24_sentinel_registry`, CLI reference, interface
    registry, architecture, README, and CI updates.
* Visual Workflow Studio (Phase 2) — declarative clinical analysis DAGs compiled onto the unified
  RustClinica engine (`rustclinica_engine::workflow`, ADR 0021):
  * **Declarative DAG & presets:** serialisable `WorkflowSpec` (`WorkflowNode`, `WorkflowEdge`,
    seven typed `NodeKind` stages: `DataSource`, `DataQuality`, `TableOne`, `Landmarks`,
    `TrainEvaluate`, `AutoMl`, `FairnessAudit`) with three built-in clinical presets
    (`clinical_prediction`, `governed_automl`, `longitudinal_landmark`).
  * **Deterministic topological validation (`workflow_validate`):** unique node IDs, valid edge
    endpoints, self-loop rejection, deterministic Kahn's topological sort keyed by declaration
    order for cycle detection, and clinical ordering invariants (`DataSource` root, `FairnessAudit`
    requires an ancestor `TrainEvaluate`) plus methodological advisories.
  * **Leakage-safe downstream propagation (`workflow_execute`):** derived datasets (e.g.
    patient-grouped landmark CSVs from `Landmarks`) and trained `ExperimentRecord`s (from
    `TrainEvaluate` to `FairnessAudit`) flow automatically along DAG edges through the unified
    engine.
  * **GlassBox provenance & advisory governance (`workflow_summarize`):** three `@glassbox` steps
    (`workflow_validate`, `workflow_execute`, `workflow_summarize`), deterministic `report_id` and
    `results_sha256` hashes, publication summary tables (`render_workflow_summary`), Markdown
    reports (`workflow_report_markdown`), and a mandatory research-governance notice.
  * **Interfaces:** facade `Study::{workflow_preset, run_workflow}` and `WorkflowRun`; CLI
    `workflow-preset`, `workflow-validate`, `workflow-run`, `workflow-report` (with `--preset` and
    `--format`); REST `POST /api/v1/workflow/validate`, `/api/v1/workflow/run`,
    `/api/v1/workflow/report`; WASM `workflow_preset`, `validate_workflow_json`,
    `run_workflow[_parquet]`, `workflow_markdown`, `workflow_table_export`; **Workflow Studio** web
    workspace.
  * **Docs:** ADR 0021, tutorial 23, example `23_workflow`, CLI reference, interface registry,
    architecture, and CI updates.
* Clinical Imaging — pure-Rust 2D clinical image quality control and IBSI-inspired radiomics
  feature extraction (new crate `rustclinica-imaging`, ADR 0020):
  * **Image quality control (`imaging_qc`):** high-frequency noise SD via Immerkaer's 3×3
    Laplacian operator, SNR (dB), ROI-vs-background CNR, dynamic range, low/high intensity
    clipping fractions, 4-neighbor Laplacian variance sharpness, and structured `QcStatus`
    (`pass`, `warn`, `fail`) with human-readable flags.
  * **Radiomics extraction (`imaging_radiomics`):** IBSI-inspired first-order intensity
    statistics (`mean`, `sd`, `min`, `max`, `median`, `iqr`, `p10`, `p90`, `skewness`, excess
    `kurtosis`, `energy`, equal-width `histogram`, Shannon `entropy` in bits) and symmetric
    4-orientation (`0°`, `45°`, `90°`, `135°`) GLCM texture features (`contrast`, `dissimilarity`,
    `homogeneity`, `asm`, `energy`, `correlation`) inside each image's optional `RoiBox`.
  * **Synthetic phantoms & tabular bridge (`imaging_cohort_summary`):** deterministic 32×32
    chest-radiograph-like phantoms across four phenotypes (`normal`, `focal_opacity`,
    `cardiomegaly`, `low_quality_noisy`), cohort pass/warn/fail summary, and a 21-column
    `radiomics_csv` that loads directly into `Study` / ML / Clinical AutoML (`ImagingStudy::study`).
  * **GlassBox & interfaces:** `@glassbox` steps `imaging_qc`, `imaging_radiomics`, and
    `imaging_cohort_summary` with deterministic `report_id` and `results_sha256`; engine
    `analyze_imaging_json` and `ImagingReport`; facade `ImagingStudy` and `imaging_sample_dataset`;
    CLI `sample imaging`, `imaging`, `imaging-report` (with `--format`); REST `POST /api/v1/imaging`
    and `/api/v1/imaging/report`; WASM `imaging_sample_dataset`, `analyze_imaging`,
    `imaging_markdown`, `imaging_table_export`; Clinical Imaging web workspace.
  * **Docs:** ADR 0020, tutorial 22, example `22_imaging`, CLI reference, interface registry,
    architecture, and CI updates.
* Clinical AutoML — leakage-safe multi-family model search, calibration- and fairness-aware
  ranking, and advisory-only governance (`rustclinica_engine::automl`, ADR 0019):
  * **Leakage-safe search:** shared cleaning (`default_rules_for`, duplicate removal,
    missing-outcome exclusion), deterministic 75/25 train/test split (patient-grouped via
    `grouped_split`/`grouped_kfold` when `group_column` is set, otherwise outcome-stratified),
    and per-fold preprocessing refit (`Imputation::Median`, missingness indicators,
    `Scaling::Standardize`). Three `SearchPreset` budgets (`Quick` 6, `Standard` 10, `Thorough`
    14 candidates across all six model families), optional `include_neural_net: false`, and
    `custom_candidates` override.
  * **Clinical composite objective & fairness screening:** default `AutoMlObjective::ClinicalComposite`
    (`0.60 * cv_auroc + 0.25 * (1 - cv_brier) + 0.15 * (1 - min(|cv_cal_slope - 1|, 1))`) alongside
    `Auroc` and `Brier`; out-of-fold CV AUROC (with SD), AUPRC, Brier, 10-bin ECE, and calibration
    slope/intercept; held-out test metrics; and subgroup fairness screening
    (`fairness_max_auroc_gap` via `rustclinica-bias`) with automatic calibration, overfitting, and
    fairness warnings.
  * **Advisory-only governance & GlassBox:** strictly advisory ranking that never auto-deploys,
    promotes, or overwrites a model, embedding a mandatory governance notice in every report,
    leaderboard export, and GlassBox trace (`automl_search_space`, `automl_evaluate`,
    `automl_rank` with deterministic `report_id` and `results_sha256`).
  * **Interfaces:** `Study::{automl_spec, automl, automl_with}` and `AutoMl`; CLI `automl-spec`,
    `automl`, `automl-report` (with `--preset` and `--format`); REST `POST /api/v1/automl` and
    `/api/v1/automl/report`; WASM `suggest_automl`, `analyze_automl[_parquet]`, `automl_markdown`,
    `automl_table_export`; Clinical AutoML web workspace.
  * **Docs:** ADR 0019, tutorial 21, example `21_automl`, CLI reference, interface registry,
    architecture, and CI updates.
* Clinical deep learning — deterministic tabular multi-layer perceptron (MLP) and Integrated
  Gradients local attribution (`rustclinica_ml::neural_net`, ADR 0018):
  * **Model engine:** pure-Rust `f64` tabular MLP (`Activation::{Relu, Gelu, Tanh}`, `DenseLayer`,
    `NeuralNet`, `fit_neural_net`) with He/Xavier weight initialisation, mini-batch AdamW with
    decoupled L2 weight decay, inverted dropout, and deterministic stratified 15% internal
    validation early stopping (restoring best validation weights when `n >= 40`). Routes all
    randomness through `rustclinica_core::rng::Rng` and transcendentals through
    `rustclinica_core::math` (`libm`) for bit-identical native and WebAssembly hashes.
  * **Explainability:** exact analytic reverse-mode backpropagation (`NeuralNet::input_gradient`)
    and Integrated Gradients (`NeuralNet::integrated_gradients`, Sundararajan, Taly & Yan 2017)
    on the log-odds scale from the zero baseline, surfaced through
    `LocalExplanation::PathAttribution` (`scale = "log_odds (integrated gradients)"`).
  * **GlassBox & interfaces:** `ModelConfig::NeuralNet`, `TrainedModel::NeuralNet`,
    `Model::neural_net()` (also included in `Model::all()`), embedded `@glassbox` `fit_neural_net`
    source and training artefacts (`epochs_run`, `best_epoch`, `n_params`, `train_loss`,
    `val_loss`), working identically across Rust, CLI, REST API, WebAssembly and the web UI.
  * **Docs:** ADR 0018, tutorial 20, example `20_deep_learning`, interface registry and
    architecture updates.
* Longitudinal intelligence part 4, single-patient clinical timeline
  (`rustclinica_longitudinal::timeline`, ADR 0017):
  * **Clinical tracks:** vital-sign and laboratory time series with built-in general adult
    reference ranges (`Normal`, `Low`, `High`, `Unknown` flags) and PELT mean-shift change-point
    segmentation reporting change-point times and per-segment means, SDs and slopes.
  * **Clinical context:** NEWS2 and qSOFA trajectory strip along the patient's stay, chronological
    event, intervention and categorical state-change markers, landmark risk-window evaluations
    `(L, L + H]`, and a cohort patient roster with deterministic highest-acuity default selection.
  * **GlassBox provenance:** steps `timeline_roster`, `timeline_tracks` and `timeline_context`
    with deterministic `report_id` and `results_sha256`.
  * **Interfaces:** engine `suggest_timeline_source`, `analyze_timeline[_csv|_source]`,
    `timeline_hash`, `timeline_report_markdown`; `Study::{timeline_spec, timeline, timeline_with}`
    and `Timeline`; `rustclinica timeline-spec`, `timeline`, `timeline-report` (with `--patient`
    and `--format`); `POST /api/v1/timeline` and `/api/v1/timeline/report`; WASM
    `suggest_timeline`, `analyze_timeline[_parquet]`, `timeline_markdown`,
    `timeline_table_export`; a **Patient Timeline** web workspace.
  * **Docs:** tutorial 19, example 19, the longitudinal guide, CLI reference, ADR 0017 and
    interface registry.
* Longitudinal intelligence part 3, landmark datasets and mixed models (ADR 0017):
  * **Landmark datasets** (`rustclinica_longitudinal::landmark`): one row per patient at risk at
    each landmark time, with last value, hours since it, mean, minimum, maximum, slope and count
    of each predictor from values at or before the landmark (optional look-back window),
    patient-level baseline columns, and the event in the following horizon as the outcome.
    Patients with the event before, or no longer observed, give no row; those who leave during
    the horizon are excluded (or counted negative). Every row is audited for leakage.
  * **Patient-grouped splitting:** `grouped_split` and `grouped_kfold`; `PipelineConfig.group_column`
    keeps a patient's rows in one partition and fold, suggested when an identifier repeats;
    `Study::group_by` and a control in Experiment Design.
  * **Linear mixed models** (`rustclinica_stats::mixed`): random intercepts and slopes, REML or
    ML by profiled likelihood with Nelder–Mead, fixed effects with model-based errors and Wald
    intervals, variance components, ICC, BLUPs with conditional errors, AIC and BIC. Matches
    statsmodels `MixedLM` (`generate_mixed.py`): estimates to 1e-5, log-likelihood to 1e-8.
  * **Interfaces:** engine `build_landmarks_*` and `analyze_mixed*`; `Study::{landmarks,
    mixed_model}` with `Landmarks` and `MixedModel`; `rustclinica sample inpatient`,
    `landmark[-spec|-report|-data]`, `mixed[-spec|-report]`; `POST /api/v1/landmark`,
    `/report`, `/dataset`, `/api/v1/mixed`, `/report`; WASM bindings; a Landmarks & Mixed Models
    workspace (outcomes at each landmark, audit, missingness, preview, a one-click hand-off to
    Experiment Design; fixed-effect forest, ranked patient effects, observed and fitted courses).
  * **Docs:** tutorial 18, example 18, the longitudinal guide and ADR 0017.
* Longitudinal intelligence part 2, signal quality and waveform features
  (`rustclinica_longitudinal::waveform`, ADR 0017):
  * **Quality:** per window and signal, missing, flat-line and clipped samples; for ECG kurtosis
    (kSQI), the QRS power ratio (pSQI) and the baseline power ratio (basSQI) (Li, Mark and
    Clifford 2008) and heart-rate feasibility rules (Orphanidou et al. 2015); for PPG and
    respiration the power in the physiological band. Every failure is a stated reason;
    thresholds are parameters.
  * **Features:** mean, SD, range, RMS, IQR, line length, zero crossings, Hjorth mobility and
    complexity, dominant frequency, spectral entropy and 95% edge; ECG beats, heart rate, SDNN
    and RMSSD; PPG pulse rate; breathing rate. One row per window, with quality flags, as CSV
    for modelling. Several recordings in one file with a record column.
  * **Checking:** features, moments and band powers match NumPy and SciPy to 1e-9
    (`generate_waveform.py`); synthetic artefacts are caught by the intended rules.
  * **Interfaces:** engine `analyze_waveform[_source]`; `Study::waveforms[_with]` and
    `Waveforms`; `rustclinica sample monitor`, `waveform-spec`, `waveform`, `waveform-report`,
    `waveform-features`; `POST /api/v1/waveform`, `/report` and `/features`; WASM
    `analyze_waveform`, `waveform_features_csv`, `waveform_table_export`; a Signal Quality
    workspace with a quality timeline, recordings with failed windows shaded, window detail and
    features over time (SVG, PNG at 300 or 600 dpi).
  * **Docs:** tutorial 17, example 17, the longitudinal guide and ADR 0017.
* Longitudinal intelligence part 1, early-warning scores and trajectories (new crate
  `rustclinica-longitudinal`, ADR 0017):
  * **Scores:** NEWS2 (RCP 2017) with SpO2 scales 1 and 2, red scores, risk bands and the
    monitoring frequency; a band for an incomplete score only when the missing parameters cannot
    change it; qSOFA (Seymour 2016). ACVPU accepts letters, words or a GCS total.
  * **Trajectories:** per patient, from one row per set of observations with date-time or numeric
    times: first times at medium and high risk and positive qSOFA, least-squares trends of each
    vital sign over the stay and a recent window, and an audit of whether the next observations
    came within the interval the score called for. Implausible values are excluded and listed.
  * **Interfaces:** engine `analyze_ews[_source]`; `Study::early_warning[_with]` and
    `EarlyWarning`; `rustclinica sample ward`, `ews-spec`, `ews`, `ews-report`;
    `POST /api/v1/ews` and `/api/v1/ews/report`; WASM `analyze_ews`, `suggest_ews`,
    `ews_markdown`, `ews_table_export`; an Early Warning workspace with cohort and patient
    tables, the NEWS2 distribution, per-patient NEWS2 and vital-sign charts (SVG, PNG at 300 or
    600 dpi) and CSV of the scored observations.
  * **Docs:** tutorial 16, example 16, the longitudinal guide and ADR 0017.
* Statistical Studio part 6, statistical signal processing (`rustclinica_stats::signal`,
  `signal_analysis`):
  * **Core:** FFT (radix-2 and Bluestein), detrending, Hann window, Welch and periodogram power
    spectra, spectrograms, band power; Butterworth low-pass, high-pass, band-pass and band-stop
    filters as second-order sections with `sosfilt`, zero-phase `sosfiltfilt` and the frequency
    response; autocorrelation with Bartlett's bands and the Ljung–Box test; PELT change points
    (mean, or mean and variance); Pan–Tompkins style R-peak detection; time- and
    frequency-domain heart rate variability (Task Force 1996) with artefact screening.
  * **Plan analyses:** `filter`, `spectrum`, `spectrogram`, `ecg`, `hrv`, `autocorrelation` and
    `change_points`; recordings get a suggested signal plan with the sampling rate read from the
    time column.
  * **Checking:** matches `scipy.signal`, statsmodels and ruptures to 1e-9 or better
    (`generate_signal.py`); R-peak detection is checked on a synthetic ECG with known beats.
  * **Interfaces:** `Analysis::{filter, spectrum, spectrogram, ecg, hrv, autocorrelation,
    change_points}`; `rustclinica sample signal`; WASM `signal_sample_dataset` and table exports;
    web views with the ECG and its R peaks, filter response, PSD with bands, spectrogram,
    tachogram with heart-rate segments, HRV spectrum, autocorrelation and change-point figures
    (SVG, PNG at 300 or 600 dpi) and CSV downloads of the full PSD and spectrogram.
  * **Docs:** tutorial 15 and example 15.
* Statistical Studio part 5, sample size and power (`rustclinica_stats::power`):
  * **Designs:** two independent, paired and one-sample means (exact noncentral t); two
    proportions (Fleiss pooled or Cohen's h) and one proportion (score test); one-way ANOVA
    (exact noncentral F); correlation (Fisher's z); time to event (Schoenfeld or Freedman events,
    with event probabilities); ROC AUC (Hanley–McNeil); precision of sensitivity and specificity
    (Buderer). Unequal allocation and one- or two-sided tests.
  * **Solves** for the sample size, the power or the smallest detectable effect; rounds up per
    group, recomputes the power at the rounded sizes, inflates for dropout, draws the power curve
    and writes a methods sentence.
  * **Distributions:** noncentral t (Lenth's AS 243) and noncentral F in `dist`.
  * **Checking:** matches statsmodels, lifelines, SciPy and R's documented examples
    (`generate_power.py`).
  * **Interfaces:** `rustclinica::power` builders; `rustclinica power`, `power-report`,
    `power-plan`; `POST /api/v1/power` and `/api/v1/power/report`; WASM `plan_power`; a
    **Sample Size & Power** workspace with live results, a protocol plan, GlassBox steps, table
    exports and power-curve figures (SVG, PNG at 300 or 600 dpi).
  * **Docs:** tutorial 14 and example 14.
* Statistical Studio part 4, diagnostic accuracy and agreement (`rustclinica_stats::diagnostic`):
  * **Accuracy at a threshold:** the 2×2 table, sensitivity, specificity, predictive values,
    accuracy and prevalence with Clopper–Pearson intervals; likelihood ratios; diagnostic odds
    ratio; Youden's J; predictive values at a stated prevalence.
  * **ROC:** empirical curves for one or more markers, AUC with DeLong intervals, Youden-optimal
    thresholds and DeLong tests between paired AUCs (joining the plan's adjustment).
  * **Agreement:** Cohen's kappa and linear or quadratic weighted kappa; Bland–Altman bias and
    limits of agreement with their intervals, proportional bias and a relative (%) option; ICC(1),
    ICC(2), ICC(3) and their k-rater forms with F tests.
  * **Checking:** every number matches SciPy, statsmodels and pingouin (`generate_diagnostic.py`).
  * **Data:** a synthetic sepsis diagnostic study with a rapid test, paired lactate devices, two
    triage raters and three repeated respiratory-rate readings (`sample::generate_diagnostic`,
    `rustclinica sample diagnostic`, `diagnostic_sample_dataset`).
  * **Interfaces:** `Analysis::{diagnostic, accuracy_at, roc, kappa, bland_altman, icc}` and
    `Statistics::{accuracy, rocs, kappas, bland_altman, iccs}`; `diagnostic`, `roc`, `kappa`,
    `bland_altman` and `icc` in analysis plans (CLI, REST, WASM).
  * **Exports:** each result as Markdown, HTML, LaTeX or CSV; ROC curves, Bland–Altman plots and an
    ICC forest plot as SVG or PNG at 300 or 600 dpi.
  * **Docs:** tutorial 13 and example 13.
* Statistical Studio part 3, survival analysis (`rustclinica_stats::survival`):
  * **Kaplan–Meier:** survival with log(−log) Greenwood 95% intervals, median survival and its
    interval, survival at chosen times, numbers at risk, overall or by group.
  * **Group tests:** k-group log-rank, Gehan–Breslow (generalised Wilcoxon) and Tarone–Ware, with
    observed and expected events. Log-rank p-values join the plan's multiple-comparison adjustment.
  * **Cox proportional hazards:** Efron's method for ties; hazard ratios with Wald intervals;
    likelihood-ratio test per predictor; model likelihood-ratio, Wald and score tests; Harrell's C;
    AIC; warnings for few events per parameter, monotone likelihood and non-convergence.
  * **Proportional-hazards check:** the Grambsch–Therneau test on scaled Schoenfeld residuals
    (rank of time), with the residuals for plotting and a warning when p < 0.05.
  * **Checking:** every number matches lifelines and statsmodels, including tied event times.
  * **Data:** a synthetic two-year follow-up cohort with known hazard ratios
    (`sample::generate_survival`, `rustclinica sample survival`, `survival_sample_dataset`). The
    suggested plan adds a Kaplan–Meier curve when a dataset looks like survival data.
  * **Interfaces:** `Analysis::{survival, kaplan_meier, cox}`, `Statistics::{survival, cox_models}`
    and `p_text` in the `rustclinica` crate; `kaplan_meier` and `cox` in analysis plans (CLI, REST,
    WASM).
  * **Exports:** Kaplan–Meier summary and hazard-ratio tables as Markdown, HTML, LaTeX or CSV. Studio
    figures (Kaplan–Meier curves with bands, censoring ticks and the number at risk; hazard-ratio
    forest plot; scaled Schoenfeld residuals with a running mean) export as SVG or PNG at 300 or
    600 dpi.
  * **Docs:** tutorial 12.
* Statistical Studio part 2, regression (`rustclinica_stats::regression`):
  * **Models:** linear (OLS), logistic and Poisson (with an exposure offset). Categorical predictors
    are dummy-coded against a chosen reference level, and numeric codes can be forced to categories.
  * **Per coefficient:** estimate, standard error, t or z, p, 95% CI, and odds or rate ratios.
  * **Per predictor:** partial F or likelihood-ratio test.
  * **Overall fit:** F or likelihood-ratio test, R² and adjusted R², McFadden R², c-statistic, Brier
    score, AIC and BIC.
  * **Diagnostics:** Breusch–Pagan (Koenker), Shapiro–Wilk of residuals, Hosmer–Lemeshow with a
    calibration table, Pearson dispersion, VIF, Cook's distance with source rows, and leverage.
    Warnings flag low events per parameter, separation, non-convergence, collinearity and
    overdispersion.
  * **Checking:** every number matches statsmodels.
  * **Interfaces:** `Analysis::{linear, logistic, poisson, regression}` and `Statistics::models` in
    the `rustclinica` crate; `regression` in analysis plans (CLI, REST, WASM).
  * **Exports:** coefficient tables as Markdown, HTML, LaTeX or CSV (WASM `table_export`). Studio
    figures (forest plot, residuals, normal Q–Q and calibration) export as SVG or PNG at 300 or
    600 dpi.
  * **Docs:** tutorial 11.
* Statistical Studio, part 1 of 6 (descriptives and tests), new crate `rustclinica-stats` (ADR 0016):
  * **Tests:**
    * one-sample, paired, Welch and Student t-tests
    * Mann–Whitney (exact or tie-corrected) and Wilcoxon signed-rank
    * one-way and Welch ANOVA, Kruskal–Wallis, Levene (Brown–Forsythe)
    * chi-square (Yates for 2×2) and goodness of fit
    * Fisher's exact test, the exact binomial test (Clopper–Pearson and Wilson intervals) and McNemar
    * Pearson, Spearman and Kendall tau-b correlation
    * Shapiro–Wilk
  * **Results:** estimates and effect sizes with 95% intervals; risk difference, risk ratio and odds
    ratio for 2×2 tables.
  * **Multiple comparisons:** Bonferroni, Holm, Hochberg, Benjamini–Hochberg and
    Benjamini–Yekutieli adjustment.
  * **Table 1:** automatic mean (SD) or median [IQR], descriptive tests, standardised mean
    differences (Yang–Dalton for categories) and missing counts. It renders in Rust as Markdown,
    Word-ready HTML, LaTeX (booktabs) or CSV.
  * **Checking:** every method is checked against SciPy and statsmodels.
  * **Plans:** serialisable analysis plans with disclosed automatic test choice and a GlassBox step
    per analysis. Failed analyses are reported, never dropped.
  * **Interfaces:**
    * Rust: `Study::table_one`, `Study::statistics` and `Analysis::*`.
    * CLI: `stats`, `stats-report`, `stats-plan` and `table1 --format`.
    * REST: `POST /api/v1/statistics` and `/statistics/report`.
    * WASM bindings.
  * **Web app:** a Statistical Studio page with a plan builder, result cards and figures, including a
    covariate-balance plot, group summaries, stacked proportions and a correlation heatmap. Figures
    export as standalone SVG or as PNG at 300 or 600 dpi in journal column widths, with the
    resolution written into the file. GlassBox shows the statistics trace too.
  * **Docs:** tutorial 10 and a Statistical Studio guide.
* Signed experiment records: detached Ed25519 signatures over the experiment id, results and
  dataset hashes and engine version (`rustclinica_engine::signing`). CLI `keygen`, `sign` and
  `verify` (non-zero exit on any failed check); signatures kept per key in the store; a server
  with `RUSTCLINICA_SIGNING_KEY_FILE` signs every experiment it saves and exposes
  `/signing-key`, `/experiments/{id}/signatures` and `/signatures/verify`; the web app verifies
  signature files against trusted key ids (it never signs). `Experiment::sign` and
  `Experiment::verify_signature` in the `rustclinica` crate; tutorial 9. See ADR 0015.
* TLS deployment guide with tested nginx, Caddy and hardened systemd configurations (`deploy/`).
  A server running without tokens now refuses requests that arrive through a reverse proxy (403).
* Web app redesign as a clinical intelligence console: dark sidebar with grouped workspaces and a
  live engine card, a topbar with breadcrumbs, dataset and experiment context and engine status,
  Inter and JetBrains Mono type, and a refreshed card, table and page-header system. The dashboard
  is now Mission Control: the current experiment's headline metrics, every recorded pipeline step
  with timings and warnings, quality and audit-trail tiles, a GlassBox activity feed and recent
  experiments. The ROC curve has a shaded area, and the landing page has a sharper hero with
  codebase facts. Still Bootstrap 5; no new UI framework.
* Browser experiments persist: full records are kept in IndexedDB and the latest reopens after a
  reload; any stored record can be reopened from Experiments. Records from your own data are kept
  only with explicit opt-in, and can all be deleted. Stored and imported records are
  integrity-checked in Rust (`check_record`). Records are stored and downloaded as the engine's
  exact JSON, so a record downloaded from the browser now passes the CLI and store integrity check.
* Penalty tuning by cross-validation: `tuning: {penalties: [...]}` in the plan (or
  `Study::tune_penalty(Model::penalty_grid())`) chooses the ridge `l2` or LASSO / elastic-net
  `lambda` with the lowest mean held-out log loss on the training folds, refitting preprocessing in
  each fold. The search is recorded in the experiment (`tuning`) and as a GlassBox step; the web app
  has a toggle in Experiment Design and a tuning table on Model Evaluation. Plans without `tuning`
  keep their ids. See ADR 0014.
* External validation: apply a developed model, unchanged, to a new cohort (`validate_model` in the
  engine, `Experiment::validate`, `rustclinica validate`, `POST /api/v1/experiments/validate`, WASM
  `validate_experiment` and an External Validation page). The report compares development and
  validation performance, gives the observed/expected ratio, a suggested logistic recalibration
  (never applied), a case-mix comparison with robust standardised differences, subgroup results and
  a GlassBox trace with its own hashes. A second synthetic hospital cohort
  (`synthetic_deterioration_external.csv`) and tutorial 8. See ADR 0013.
* Documentation and tutorials: the `rustclinica` crate, a domain-level entry point (`Study`,
  `Model`, `Experiment`, `Comparison`, `Subgroup`) over the engine; seven runnable tutorial
  examples; an mdBook documentation site (getting started, concepts, tutorials, guides, reference
  and bibliography) published at `/docs/` on GitHub Pages with the rustdoc API reference at
  `/api/`; CI runs every example and builds the book and API docs. See ADR 0012.
* REST API security: bearer tokens (stored only as SHA-256 hashes) with viewer, analyst and admin
  roles; a hash-chained, append-only audit log of every request (no bodies), checked with
  `rustclinica-server audit-verify`; `rustclinica-server token` to create tokens; and a refusal to
  listen on non-loopback addresses without tokens. Parquet over the API (`parquet_base64`, or Parquet
  bytes to `/inspect`). See ADR 0011.
* Three more model families, chosen from those most used and recommended in clinical prediction
  research: LASSO / elastic-net logistic regression (glmnet-style coordinate descent), random forest
  (bootstrap + feature subsampling, out-of-bag AUROC) and gradient-boosted trees (Newton leaves,
  XGBoost-style gain). Exact Saabas path attributions for ensemble predictions, model-specific
  summaries on the Explainability page, and a side-by-side model comparison on Model Evaluation. ADR 0010.
* Subgroup fairness screen (`rustclinica-bias`): test-set AUROC, sensitivity, specificity, PPV,
  calibration-in-the-large and Brier per subgroup with 95% intervals; gaps between comparable groups,
  equalized-odds difference, flags above 0.10 with an interval-overlap note, and small-group warnings.
  `subgroups` in the pipeline config (sex/gender, ethnicity/race and age bands suggested), a GlassBox
  step, a Subgroup Fairness page and a subgroup editor in Experiment Design. See ADR 0009.
* `rustclinica-store`: a file-backed experiment store. Records are saved as JSON with summaries,
  written atomically, and integrity-checked on save and load (a record edited on disk is reported).
  CLI: `run --save`, `experiments list|show|compare|delete`, `reproduce <data> <id>`. REST: list,
  get, delete and compare endpoints, `save` on run and `experiment_id` on reproduce. See ADR 0008.
* Apache Parquet import (flat schemas; uncompressed, Snappy, gzip, LZ4 or Brotli) in the engine,
  the browser Data Studio and the CLI, plus `rustclinica to-parquet`. Zstandard and the REST API
  are not covered yet. See ADR 0007.
* `rustclinica-api`: versioned REST API (`/api/v1`: health, sample, inspect, experiments, reproduce)
  on Axum, calling the same engine as the web app and CLI; binds to localhost by default.
* Stratified k-fold cross-validation on the training partition (`cv_folds`, default 5), refitting
  preprocessing and the model inside each fold, with a GlassBox step and a Results-page table.

### Fixed
* Plausibility-rule cleaning is linear-time, and several rules on one column now compose.

### Added
* Phase 0 architecture report, ADRs 0001–0005 and the shared interface registry.
* Rust workspace: `core`, `glassbox`, `data`, `quality`, `features`, `ml`, `explainability`, `engine`,
  `wasm`, `cli` crates implementing a complete clinical ML workflow with GlassBox execution records.
* Deterministic, platform-independent execution with experiment and results hashes; native and
  WebAssembly runs reproduce identically.
* Synthetic sample dataset with documented generating model and injected quality problems.
* React + TypeScript + Bootstrap 5 web app: animated landing page, Dashboard, Data Studio, Data
  Quality, Experiment Design, Model Evaluation, Explainability, GlassBox, Experiments and Roadmap.
* CI (fmt, clippy, tests, CLI reproduction, WebAssembly build, responsive layout check) and GitHub
  Pages deployment.
