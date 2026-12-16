// TypeScript mirrors of the Rust engine's serde contracts (crates/rustclinica-*/src).
// Keep in sync with docs/INTERFACES.md.

export type ColumnKind = 'numeric' | 'categorical';
export type CellValue = number | string | null;

export interface ColumnProfile {
  name: string;
  kind: ColumnKind;
  n: number;
  missing: number;
  missing_pct: number;
  unique: number;
  mean: number | null;
  sd: number | null;
  min: number | null;
  q1: number | null;
  median: number | null;
  q3: number | null;
  max: number | null;
  top_values: [string, number][];
  histogram: [number, number, number][];
}

export interface DatasetProfile {
  rows: number;
  columns: number;
  missing_cells: number;
  column_profiles: ColumnProfile[];
  preview: [number, string[]][];
}

export type Severity = 'info' | 'warning' | 'error';
export interface Issue {
  check: string;
  severity: Severity;
  column: string | null;
  message: string;
  rows: number[];
  affected_count: number;
}
export interface QualityReport {
  rows: number;
  columns: number;
  issues: Issue[];
  score: number;
}

export interface PlausibilityRule {
  column: string;
  min: number;
  max: number;
  unit: string;
  rationale: string;
}

export type Activation = 'relu' | 'gelu' | 'tanh';

export type ModelConfig =
  | { type: 'logistic_regression'; l2: number; max_iter: number; tol: number }
  | { type: 'decision_tree'; max_depth: number; min_samples_leaf: number }
  | { type: 'elastic_net_logistic'; lambda: number; alpha: number; max_iter: number; tol: number }
  | { type: 'random_forest'; n_trees: number; max_depth: number; min_samples_leaf: number; max_features?: number; seed: number }
  | { type: 'gradient_boosting'; n_estimators: number; learning_rate: number; max_depth: number; min_samples_leaf: number; subsample: number; seed: number }
  | { type: 'neural_net'; hidden_layers: number[]; activation: Activation; learning_rate: number; weight_decay: number; dropout: number; epochs: number; batch_size: number; patience: number; seed: number };

export interface PipelineConfig {
  target: string;
  positive_label: string;
  features: string[];
  id_columns: string[];
  plausibility_rules: PlausibilityRule[];
  implausible_action: 'set_missing' | 'exclude_row' | 'keep';
  drop_duplicates: boolean;
  preprocess: {
    imputation: 'median' | 'mean';
    add_missing_indicators: boolean;
    scaling: 'standardize' | 'none';
  };
  test_fraction: number;
  seed: number;
  model: ModelConfig;
  threshold: number;
  permutation_repeats: number;
  /** Stratified k-fold cross-validation on the training partition; 0 = off. */
  cv_folds: number;
  /** Columns for the subgroup fairness screen (omitted when empty). */
  subgroups?: SubgroupSpec[];
  /** Choose the ridge / LASSO penalty by cross-validation (omitted when unset). */
  tuning?: { penalties: number[] } | null;
  /** Keep each patient's rows in one partition and fold (omitted when unset). */
  group_column?: string | null;
}

export interface Tuning {
  parameter: string;
  criterion: string;
  folds: number;
  results: { penalty: number; mean_log_loss: number; sd_log_loss: number | null; mean_auroc: number | null; mean_nonzero: number }[];
  selected_penalty: number;
}

export interface SubgroupSpec {
  column: string;
  /** Bands for numeric columns, e.g. [40, 65, 80]; absent for categorical columns. */
  cut_points?: number[];
}

export interface GroupMetrics {
  group: string;
  n: number;
  positives: number;
  prevalence: number;
  mean_predicted: number;
  calibration_in_the_large: number;
  auroc: number | null;
  auroc_ci: [number, number] | null;
  sensitivity: Proportion;
  specificity: Proportion;
  ppv: Proportion;
  brier: number;
  assessable: boolean;
}

export interface Gap {
  metric: string;
  gap: number;
  lowest_group: string;
  highest_group: string;
  intervals_overlap: boolean | null;
  flagged: boolean;
}

export interface SubgroupAnalysis {
  column: string;
  groups: GroupMetrics[];
  gaps: Gap[];
  equalized_odds_difference: number | null;
  warnings: string[];
}

export interface FairnessReport {
  threshold: number;
  min_group_size: number;
  flag_gap: number;
  analyses: SubgroupAnalysis[];
}

export interface Inspection {
  dataset_sha256: string;
  profile: DatasetProfile;
  quality: QualityReport;
  suggested_config: PipelineConfig;
}

export interface Implementation {
  function: string;
  source_file: string;
  source: string;
}
export interface ValueChange {
  row_id: number;
  column: string;
  original: CellValue;
  new: CellValue;
  reason: string;
}
export interface StepRecord {
  id: string;
  stage: string;
  title: string;
  purpose: string;
  method: string;
  implementation: Implementation[];
  parameters: unknown;
  input: { rows: number; columns: number; description: string };
  output: { rows: number; columns: number; description: string };
  artifacts: unknown;
  value_changes: ValueChange[];
  value_changes_total: number;
  excluded_rows: { row_id: number; reason: string }[];
  warnings: string[];
  limitations: string[];
  duration_ms: number;
}

export interface Proportion {
  value: number | null;
  lower: number | null;
  upper: number | null;
  numerator: number;
  denominator: number;
}
export interface Evaluation {
  n: number;
  prevalence: number;
  threshold: number;
  auroc: number | null;
  auroc_ci: [number, number] | null;
  confusion: { tp: number; fp: number; tn: number; fn_: number };
  sensitivity: Proportion;
  specificity: Proportion;
  ppv: Proportion;
  npv: Proportion;
  accuracy: Proportion;
  balanced_accuracy: number | null;
  f1: number | null;
  brier: number;
  calibration_in_the_large: number;
  calibration_slope: number | null;
  calibration_intercept: number | null;
  calibration_bins: [number, number, number][];
  roc_curve: [number, number, number | null][];
}

export interface FoldResult {
  fold: number;
  train_rows: number;
  validation_rows: number;
  validation_positives: number;
  auroc: number | null;
  brier: number;
}
export interface CrossValidation {
  folds: number;
  results: FoldResult[];
  mean_auroc: number | null;
  sd_auroc: number | null;
  mean_brier: number;
  sd_brier: number | null;
}

export interface FeatureImportance {
  feature: string;
  mean_decrease: number;
  sd_decrease: number;
  repeats: number;
}

export type LocalExplanation =
  | { type: 'additive'; intercept: number; contributions: [string, number][]; log_odds: number; probability: number }
  | { type: 'path'; rules: string[]; leaf_samples: number; probability: number }
  | { type: 'path_attribution'; scale: 'probability' | 'log_odds'; baseline: number; contributions: [string, number][]; prediction: number; probability: number };

export interface Prediction {
  row_id: number;
  outcome: number;
  probability: number;
  explanation: LocalExplanation;
}

export type TrainedModel =
  | { type: 'logistic_regression'; intercept: number; coefficients: number[]; l2: number; iterations: number; converged: boolean; objective: number }
  | { type: 'decision_tree'; root: unknown; max_depth: number; min_samples_leaf: number; n_features: number }
  | { type: 'elastic_net_logistic'; intercept: number; coefficients: number[]; lambda: number; alpha: number; iterations: number; converged: boolean; objective: number; selected: number }
  | { type: 'random_forest'; trees: unknown[]; max_features: number; n_features: number; oob_auroc: number | null; oob_rows: number }
  | { type: 'gradient_boosting'; init: number; learning_rate: number; trees: unknown[]; n_features: number; training_log_loss: number[] }
  | { type: 'neural_net'; layers: { weights: number[][]; bias: number[] }[]; activation: Activation; feature_names: string[]; epochs_run: number; best_epoch: number; train_loss: number; val_loss: number | null; n_params: number };

export interface ExperimentRecord {
  schema_version: number;
  engine_version: string;
  experiment_id: string;
  dataset_sha256: string;
  config: PipelineConfig;
  profile: DatasetProfile;
  quality: QualityReport;
  preprocessor: { feature_names: string[]; transforms: unknown[]; config: unknown };
  model: TrainedModel;
  train_evaluation: Evaluation;
  test_evaluation: Evaluation;
  importance: FeatureImportance[];
  cross_validation?: CrossValidation | null;
  tuning?: Tuning | null;
  fairness?: FairnessReport | null;
  test_predictions: Prediction[];
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

export interface ReproductionReport {
  dataset_matches: boolean;
  engine_version_matches: boolean;
  original_results_sha256: string;
  reproduced_results_sha256: string;
  reproduced: boolean;
}

export interface FeatureShift {
  feature: string;
  kind: ColumnKind;
  development_missing: number;
  validation_missing: number;
  development_median: number | null;
  validation_median: number | null;
  difference: number | null;
  flagged: boolean;
  note: string;
}

export interface ValidationReport {
  schema_version: number;
  engine_version: string;
  validation_id: string;
  experiment_id: string;
  model_results_sha256: string;
  model_name: string;
  dataset_sha256: string;
  profile: DatasetProfile;
  quality: QualityReport;
  evaluation: Evaluation;
  comparison: { metric: string; development: number | null; validation: number | null }[];
  case_mix: { development_prevalence: number; validation_prevalence: number; features: FeatureShift[] };
  recalibration: { observed_expected_ratio: number | null; intercept: number | null; slope: number | null; recommended: boolean; note: string };
  transform: { imputed: Record<string, number>; unseen_categories: Record<string, [string, number][]> };
  fairness?: FairnessReport | null;
  warnings: string[];
  predictions: Prediction[];
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

/** Lightweight entry kept in browser storage for the experiment history. */
export interface HistoryEntry {
  experiment_id: string;
  results_sha256: string;
  dataset_sha256: string;
  dataset_name: string;
  created_at: string;
  model: string;
  test_auroc: number | null;
  config: PipelineConfig;
  /** The full record is kept in this browser (IndexedDB) and can be reopened. */
  stored?: boolean;
}

/** A detached Ed25519 signature over an experiment (made with the CLI or server, never in the browser). */
export interface RecordSignature {
  statement: {
    scheme: string;
    experiment_id: string;
    results_sha256: string;
    dataset_sha256: string;
    engine_version: string;
    signer: string;
    signed_at: string;
  };
  algorithm: string;
  public_key: string;
  key_id: string;
  signature: string;
}

export interface SignatureCheck {
  record_intact: boolean;
  statement_matches: boolean;
  signature_valid: boolean;
  trusted: boolean | null;
  key_id: string;
  signer: string;
  signed_at: string;
  valid: boolean;
  problems: string[];
}

// ---- Statistical Studio (crates/rustclinica-stats, crates/rustclinica-engine/src/statistics.rs) ----

export interface Estimate {
  name: string;
  value: number;
  ci: [number, number] | null;
}
export interface TestResult {
  test: string;
  statistic_name: string;
  statistic: number;
  df: number | null;
  df2: number | null;
  p_value: number;
  null_hypothesis: string;
  estimate: Estimate | null;
  effect_size: Estimate | null;
  n: number[];
  notes: string[];
  /** Present when the plan asks for a multiple-comparison adjustment. */
  p_adjusted?: number;
}
export type Adjustment = 'none' | 'bonferroni' | 'holm' | 'hochberg' | 'benjamini_hochberg' | 'benjamini_yekutieli';
export type GroupMethod = 'auto' | 'welch_t' | 'student_t' | 'mann_whitney' | 'anova' | 'welch_anova' | 'kruskal_wallis';
export type PairedMethod = 'paired_t' | 'wilcoxon';
export type AssociationMethod = 'auto' | 'chi_square' | 'fisher';
export type CorrelationMethod = 'pearson' | 'spearman' | 'kendall';

export interface TableOneSpec {
  group: string | null;
  variables: string[];
  exclude: string[];
  nonnormal: string[];
  normal: string[];
  tests: boolean;
  smd: boolean;
}
export type AnalysisSpec =
  | ({ type: 'table_one' } & TableOneSpec)
  | { type: 'compare_groups'; variable: string; group: string; method: GroupMethod }
  | { type: 'paired'; first: string; second: string; method: PairedMethod }
  | { type: 'one_sample'; variable: string; mu: number; method: PairedMethod }
  | { type: 'association'; row: string; column: string; method: AssociationMethod }
  | { type: 'mcnemar'; first: string; second: string }
  | { type: 'correlation'; variables: string[]; method: CorrelationMethod }
  | { type: 'normality'; variables: string[]; group?: string | null }
  | { type: 'equal_variances'; variable: string; group: string }
  | { type: 'proportion'; variable: string; level: string; p0: number }
  | { type: 'goodness_of_fit'; variable: string; proportions: Record<string, number> }
  | ({ type: 'regression' } & RegressionSpec)
  | ({ type: 'kaplan_meier' } & SurvivalSpec)
  | ({ type: 'cox' } & CoxSpec)
  | ({ type: 'diagnostic' } & DiagnosticSpec)
  | ({ type: 'roc' } & RocSpec)
  | ({ type: 'kappa' } & KappaSpec)
  | ({ type: 'bland_altman' } & BlandAltmanSpec)
  | ({ type: 'icc' } & IccSpec)
  | ({ type: 'filter' } & FilterSpec)
  | ({ type: 'spectrum' } & SpectrumSpec)
  | ({ type: 'spectrogram' } & SpectrogramSpec)
  | { type: 'ecg'; signal: string; fs: number; rate_changes: boolean }
  | { type: 'hrv'; rr: string }
  | { type: 'autocorrelation'; signal: string; max_lag: number; fs?: number | null }
  | ({ type: 'change_points' } & ChangePointSpec);
export type AnalysisType = AnalysisSpec['type'];

export interface StatisticsCleaning {
  drop_duplicates: boolean;
  id_columns: string[];
  plausibility_rules: PlausibilityRule[];
  implausible_action: 'set_missing' | 'exclude_row' | 'keep';
}
export interface StatisticsConfig {
  cleaning?: StatisticsCleaning;
  analyses: AnalysisSpec[];
  adjustment: Adjustment;
}

export interface TableCell {
  n: number;
  text: string;
  mean?: number | null;
  sd?: number | null;
  median?: number | null;
  q1?: number | null;
  q3?: number | null;
  count?: number | null;
  percent?: number | null;
}
export interface VariableRow {
  variable: string;
  summary: 'mean_sd' | 'median_iqr' | 'categorical';
  reason: string;
  missing: number;
  missing_by_group: number[];
  overall: TableCell;
  by_group: TableCell[];
  levels: { level: string; overall: TableCell; by_group: TableCell[] }[];
  test: TestResult | null;
  smd: number | null;
}
export interface TableOne {
  group: string | null;
  n: number;
  groups: { label: string; n: number }[];
  rows: VariableRow[];
  notes: string[];
}
export interface GroupStats {
  label: string;
  n: number;
  mean: number | null;
  sd: number | null;
  median: number | null;
  q1: number | null;
  q3: number | null;
  min: number | null;
  max: number | null;
}
export interface Contingency {
  row_variable: string;
  column_variable: string;
  row_levels: string[];
  column_levels: string[];
  counts: number[][];
}
export type AnalysisOutput =
  | ({ kind: 'table_one' } & TableOne)
  | { kind: 'test'; test: TestResult; groups?: GroupStats[]; table?: Contingency; measures?: Estimate[]; checks?: TestResult[] }
  | { kind: 'correlation'; method: CorrelationMethod; variables: string[]; pairs: { a: string; b: string; result: TestResult }[] }
  | { kind: 'tests'; tests: [string, TestResult][] }
  | ({ kind: 'regression' } & RegressionResult)
  | ({ kind: 'survival' } & SurvivalResult)
  | ({ kind: 'cox' } & CoxResult)
  | ({ kind: 'diagnostic' } & DiagnosticResult)
  | ({ kind: 'roc' } & RocResult)
  | ({ kind: 'kappa' } & KappaResult)
  | ({ kind: 'bland_altman' } & BlandAltmanResult)
  | ({ kind: 'icc' } & IccResult)
  | ({ kind: 'filter' } & FilterResult)
  | ({ kind: 'spectrum' } & SpectrumResult)
  | ({ kind: 'spectrogram' } & SpectrogramResult)
  | ({ kind: 'ecg' } & EcgResult)
  | ({ kind: 'hrv' } & Hrv)
  | ({ kind: 'autocorrelation' } & AutocorrelationResult)
  | ({ kind: 'change_points' } & ChangePointResult);
export interface AnalysisResult {
  title: string;
  spec: AnalysisSpec;
  output: AnalysisOutput;
  warnings?: string[];
}
export interface StatisticsReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  dataset_sha256: string;
  config: StatisticsConfig;
  profile: DatasetProfile;
  rows_analysed: number;
  results: AnalysisResult[];
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

export type Family = 'linear' | 'logistic' | 'poisson';
export interface RegressionSpec {
  outcome: string;
  predictors: string[];
  family: Family;
  positive_level?: string | null;
  exposure?: string | null;
  categorical?: string[];
  reference?: Record<string, string>;
}
export interface Coefficient {
  name: string;
  term: string;
  level?: string;
  estimate: number;
  std_error: number;
  statistic: number;
  p_value: number;
  ci: [number, number];
  ratio?: Estimate;
}
export interface TermTest {
  term: string;
  df: number;
  statistic_name: string;
  statistic: number;
  p_value: number;
}
export interface RegressionResult {
  family: Family;
  outcome: string;
  positive_level?: string;
  exposure?: string;
  n: number;
  n_excluded: number;
  events?: number;
  coefficients: Coefficient[];
  term_tests: TermTest[];
  fit: {
    log_likelihood: number;
    aic: number;
    bic: number;
    r_squared?: number;
    adj_r_squared?: number;
    sigma?: number;
    overall: TermTest;
    deviance?: number;
    null_deviance?: number;
    pseudo_r_squared?: number;
    dispersion?: number;
    c_statistic?: number;
    brier?: number;
    residual_df: number;
    iterations: number;
    converged: boolean;
  };
  diagnostics: TestResult[];
  vif: [string, number][];
  influence: { max_cooks_distance: number; n_influential: number; top_rows: [number, number][]; max_leverage: number };
  calibration?: { n: number; mean_predicted: number; observed: number; expected: number }[];
  residuals: [number, number][];
  qq?: [number, number][];
  notes: string[];
}

export type LogRankWeight = 'log_rank' | 'wilcoxon' | 'tarone_ware';
export interface SurvivalSpec {
  time: string;
  event: string;
  event_level?: string | null;
  group?: string | null;
  weight: LogRankWeight;
  times?: number[];
}
export interface KmStep {
  time: number;
  at_risk: number;
  events: number;
  censored: number;
  survival: number;
  lower: number | null;
  upper: number | null;
}
export interface KmCurve {
  label: string;
  n: number;
  events: number;
  median: number | null;
  median_ci: [number | null, number | null];
  steps: KmStep[];
  at_times: { time: number; survival: number | null; lower: number | null; upper: number | null; at_risk: number }[];
  observed_expected?: [number, number];
}
export interface SurvivalResult {
  time: string;
  event: string;
  event_level: string;
  group?: string;
  n: number;
  n_excluded: number;
  curves: KmCurve[];
  test?: TestResult;
  notes: string[];
}
export interface CoxSpec {
  time: string;
  event: string;
  event_level?: string | null;
  predictors: string[];
  categorical?: string[];
  reference?: Record<string, string>;
}
export interface HazardRatio {
  name: string;
  term: string;
  level?: string;
  coefficient: number;
  std_error: number;
  z: number;
  p_value: number;
  hazard_ratio: number;
  ci: [number, number];
}
export interface CoxResult {
  time: string;
  event: string;
  event_level: string;
  n: number;
  n_excluded: number;
  events: number;
  coefficients: HazardRatio[];
  log_likelihood: number;
  null_log_likelihood: number;
  tests: TestResult[];
  term_tests: TestResult[];
  concordance: number | null;
  aic: number;
  ph_tests: { name: string; statistic: number; p_value: number }[];
  schoenfeld: [number, number[]][];
  iterations: number;
  converged: boolean;
  notes: string[];
}

export type Direction = 'higher' | 'lower';
export type KappaWeights = 'none' | 'linear' | 'quadratic';
export interface DiagnosticSpec {
  test: string;
  reference: string;
  test_positive?: string | null;
  threshold?: number | null;
  direction?: Direction;
  reference_positive?: string | null;
  prevalence?: number | null;
}
export interface DiagnosticResult {
  test: string;
  reference: string;
  rule: string;
  reference_positive: string;
  true_positive: number;
  false_positive: number;
  false_negative: number;
  true_negative: number;
  n: number;
  n_excluded: number;
  measures: Estimate[];
  at_prevalence?: Estimate[];
  notes: string[];
}
export interface RocSpec {
  reference: string;
  reference_positive?: string | null;
  markers: string[];
  directions?: Direction[];
}
export interface RocMarker {
  name: string;
  direction: Direction;
  auc: number;
  se: number;
  ci: [number, number];
  points: [number, number, number | null][];
  youden_threshold: number;
  youden_sensitivity: number;
  youden_specificity: number;
}
export interface RocResult {
  reference: string;
  reference_positive: string;
  n: number;
  n_positive: number;
  n_negative: number;
  n_excluded: number;
  markers: RocMarker[];
  comparisons: { a: string; b: string; difference: Estimate; test: TestResult }[];
  notes: string[];
}
export interface KappaSpec {
  a: string;
  b: string;
  weights: KappaWeights;
  levels?: string[];
}
export interface KappaResult {
  a: string;
  b: string;
  weights: KappaWeights;
  levels: string[];
  table: number[][];
  n: number;
  n_excluded: number;
  observed: number;
  expected: number;
  kappa: Estimate;
  se: number;
  test: TestResult;
  notes: string[];
}
export interface BlandAltmanSpec {
  a: string;
  b: string;
  relative: boolean;
}
export interface BlandAltmanResult {
  a: string;
  b: string;
  relative: boolean;
  n: number;
  n_excluded: number;
  bias: Estimate;
  sd: number;
  lower: Estimate;
  upper: Estimate;
  proportional_bias: TestResult;
  normality?: TestResult;
  points: [number, number][];
  notes: string[];
}
export interface IccSpec {
  raters: string[];
}
export interface IccResult {
  raters: string[];
  n: number;
  k: number;
  n_excluded: number;
  rows: { kind: string; description: string; value: number; ci: [number, number]; f: number; df1: number; df2: number; p_value: number }[];
  notes: string[];
}

// ---- Sample size and power (rustclinica_stats::power) ----
export type Sided = 'two_sided' | 'one_sided';
export type SolveFor = 'sample_size' | 'power' | 'effect';
export type ProportionMethod = 'pooled' | 'arcsine';
export type SurvivalMethod = 'schoenfeld' | 'freedman';
export type PowerDesign =
  | { design: 'two_means'; difference: number; sd: number; ratio: number }
  | { design: 'paired_means'; difference: number; sd_difference: number }
  | { design: 'one_mean'; difference: number; sd: number }
  | { design: 'two_proportions'; p1: number; p2: number; ratio: number; method: ProportionMethod }
  | { design: 'one_proportion'; p0: number; p1: number }
  | { design: 'anova'; means: number[]; sd: number }
  | { design: 'correlation'; r: number; r0: number }
  | { design: 'survival'; hazard_ratio: number; event_probability_1: number; event_probability_2: number; ratio: number; method: SurvivalMethod }
  | { design: 'auc'; auc: number; auc0: number; ratio: number }
  | { design: 'diagnostic_precision'; sensitivity: number; specificity: number; prevalence: number; half_width: number };
export type PowerDesignKind = PowerDesign['design'];
export type PowerSpec = PowerDesign & { solve_for: SolveFor; alpha: number; sided: Sided; power: number; n?: number; dropout: number };
export interface PowerResult {
  design: string;
  test: string;
  solve_for: SolveFor;
  alpha: number;
  sided: Sided;
  power: number;
  achieved_power?: number;
  n_exact: number;
  groups: { name: string; n: number }[];
  n_total: number;
  dropout: number;
  n_enrol: number;
  events?: number;
  effect: Estimate[];
  curve: [number, number][];
  statement: string;
  notes: string[];
}
export interface PowerAnalysis {
  title: string;
  spec: PowerSpec;
  result: PowerResult;
}
export interface PowerReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  plan: { calculations: PowerSpec[] };
  results: PowerAnalysis[];
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

// ---- Statistical signal processing (rustclinica_stats::signal, signal_analysis) ----
export type FilterKind = 'lowpass' | 'highpass' | 'bandpass' | 'bandstop';
export type Detrend = 'none' | 'constant' | 'linear';
export type ChangeCost = 'mean' | 'mean_variance';
export interface FilterSpec { signal: string; fs: number; kind: FilterKind; low?: number | null; high?: number | null; order: number; zero_phase: boolean }
export interface Band { name: string; low: number; high: number }
export interface SpectrumSpec { signal: string; fs: number; method: 'welch' | 'periodogram'; segment_seconds: number; overlap: number; detrend: Detrend; bands: Band[] }
export interface SpectrogramSpec { signal: string; fs: number; segment_seconds: number; overlap: number; max_frequency?: number | null }
export interface ChangePointSpec { signal: string; fs?: number | null; cost: ChangeCost; penalty?: number | null; min_size: number }
export interface Psd { frequencies: number[]; power: number[] }
export interface FilterResult {
  signal: string; fs: number; filter_kind: FilterKind; cutoffs: number[]; order: number; zero_phase: boolean; n: number;
  sections: number[][]; response: [number, number][]; preview: [number, number, number][]; rms_raw: number; rms_filtered: number; notes: string[];
}
export interface SpectrumResult {
  signal: string; fs: number; n: number; method: 'welch' | 'periodogram'; segment: number; segments: number; resolution_hz: number;
  psd: Psd; peak_hz: number; total_power: number; bands: { name: string; low: number; high: number; power: number; relative: number }[]; notes: string[];
}
export interface SpectrogramResult { signal: string; fs: number; n: number; segment: number; times: number[]; frequencies: number[]; power_db: number[][]; notes: string[] }
export interface HrvFrequency { vlf_ms2: number; lf_ms2: number; hf_ms2: number; total_ms2: number; lf_hf: number; lf_nu: number; hf_nu: number; lf_peak_hz: number; hf_peak_hz: number; psd: Psd }
export interface Hrv {
  beats: number; nn_intervals: number; excluded: number; duration_s: number; mean_nn_ms: number; sdnn_ms: number; rmssd_ms: number; sdsd_ms: number;
  nn50: number; pnn50: number; mean_hr_bpm: number; sd_hr_bpm: number; frequency?: HrvFrequency; tachogram: [number, number][]; notes: string[];
}
export interface EcgResult {
  signal: string; fs: number; n: number; peaks: number[]; hrv: Hrv; preview: [number, number][]; preview_peaks: [number, number][];
  rate_segments: { start_s: number; end_s: number; mean_hr_bpm: number }[]; notes: string[];
}
export interface AutocorrelationResult { signal: string; n: number; fs?: number; acf: number[]; band: number[]; ljung_box: TestResult; notes: string[] }
export interface ChangePointResult {
  signal: string; n: number; fs?: number; cost: ChangeCost; penalty: number; change_points: number[];
  segments: { start: number; end: number; mean: number; sd: number }[]; preview: [number, number][]; notes: string[];
}

// ---- Longitudinal intelligence: early-warning scores (rustclinica_longitudinal) ----
export type Acvpu = 'alert' | 'confusion' | 'voice' | 'pain' | 'unresponsive';
export type Risk = 'low' | 'low_medium' | 'medium' | 'high';
export type Spo2Scale = 'scale1' | 'scale2';
export interface EwsSpec {
  patient: string;
  time: string;
  time_unit: 'minutes' | 'hours' | 'days';
  respiratory_rate?: string | null;
  spo2?: string | null;
  oxygen?: string | null;
  systolic_bp?: string | null;
  pulse?: string | null;
  consciousness?: string | null;
  temperature?: string | null;
  spo2_scale?: string | null;
  low_risk_interval_hours: number;
  trend_window_hours: number;
}
export interface Vitals {
  respiratory_rate: number | null;
  spo2: number | null;
  on_oxygen: boolean | null;
  systolic_bp: number | null;
  pulse: number | null;
  consciousness: Acvpu | null;
  temperature: number | null;
}
export interface News2 {
  parts: { respiratory_rate: number | null; spo2: number | null; air_or_oxygen: number | null; systolic_bp: number | null; pulse: number | null; consciousness: number | null; temperature: number | null };
  total: number;
  complete: boolean;
  missing: string[];
  red_score: boolean;
  risk: Risk | null;
  scale: Spo2Scale;
}
export interface ScoredObservation {
  row: number;
  hours: number;
  time: string;
  vitals: Vitals;
  news2: News2;
  qsofa: { score: number; complete: boolean; positive: boolean | null };
  due_within_hours?: number;
  next_after_hours?: number;
}
export interface VitalTrend { name: string; n: number; first: number; last: number; min: number; max: number; slope_per_hour?: number; recent_slope_per_hour?: number }
export interface PatientTrajectory {
  patient: string;
  observations: ScoredObservation[];
  duration_hours: number;
  max_news2: number;
  max_risk?: Risk;
  first_medium_hours?: number;
  first_high_hours?: number;
  first_qsofa_hours?: number;
  late: number;
  due: number;
  trends: VitalTrend[];
}
export interface CohortSummary {
  patients: number;
  observations: number;
  complete: number;
  news2_counts: number[];
  max_risk_counts: [string, number][];
  patients_medium_or_above: number;
  patients_high: number;
  patients_qsofa_positive: number;
  median_hours_to_medium?: number;
  audit: { due: number; on_time: number; late: number; median_hours_late?: number; high_risk: number; unknown: number };
}
export interface EwsReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  dataset_sha256: string;
  spec: EwsSpec;
  result: { spec: EwsSpec; cohort: CohortSummary; patients: PatientTrajectory[]; notes: string[] };
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

// Signal quality and waveform features (crates/rustclinica-longitudinal/src/waveform.rs).
export type SignalKind = 'ecg' | 'ppg' | 'respiration' | 'other';
export interface WaveformChannel { column: string; kind: SignalKind }
export interface QualityThresholds {
  max_missing: number;
  flat_seconds: number;
  max_flat: number;
  max_clipped: number;
  ecg_min_kurtosis: number;
  ecg_psqi: [number, number];
  ecg_min_bassqi: number;
  ecg_heart_rate: [number, number];
  ecg_max_rr_s: number;
  ecg_max_rr_ratio: number;
  min_band_purity: number;
}
export interface WaveformSpec {
  record?: string | null;
  time?: string | null;
  fs?: number | null;
  channels: WaveformChannel[];
  window_seconds: number;
  step_seconds?: number | null;
  psd_segment_seconds: number;
  thresholds: QualityThresholds;
}
export interface SignalQuality {
  missing: number;
  flat: number;
  clipped: number;
  kurtosis: number | null;
  skewness: number | null;
  psqi?: number | null;
  bassqi?: number | null;
  purity?: number | null;
  acceptable: boolean;
  reasons: string[];
}
export interface WindowChannel { quality: SignalQuality; values: (number | null)[] }
export interface WindowRow { record?: string | null; index: number; start_s: number; end_s: number; acceptable: boolean; channels: WindowChannel[] }
export interface ChannelInfo { column: string; kind: SignalKind; features: string[] }
export interface ChannelSummary { column: string; windows: number; acceptable: number; reasons: [string, number][] }
export interface RecordSummary { record?: string | null; samples: number; duration_s: number; windows: number; acceptable: number }
export interface WaveformPreview { record?: string | null; column: string; points: [number, number][] }
export interface WaveformResult {
  spec: WaveformSpec;
  fs: number;
  channels: ChannelInfo[];
  records: RecordSummary[];
  summary: ChannelSummary[];
  windows: WindowRow[];
  previews: WaveformPreview[];
  notes: string[];
}
export interface WaveformReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  dataset_sha256: string;
  spec: WaveformSpec;
  result: WaveformResult;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

// Landmark datasets (crates/rustclinica-longitudinal/src/landmark.rs).
export type LandmarkSummaryKind = 'last' | 'hours_since_last' | 'mean' | 'min' | 'max' | 'slope' | 'count';
export type EventSource = { kind: 'indicator'; column: string } | { kind: 'time'; column: string };
export interface LandmarkSpec {
  patient: string;
  time: string;
  time_unit: 'minutes' | 'hours' | 'days';
  time_origin: 'first_observation' | 'as_recorded';
  predictors: string[];
  baseline: string[];
  event: EventSource;
  landmarks: number[];
  horizon_hours: number;
  lookback_hours?: number | null;
  summaries: LandmarkSummaryKind[];
  follow_up_end?: string | null;
  censoring: 'exclude' | 'negative';
  test_fraction: number;
  seed: number;
}
export interface LandmarkRowSummary {
  landmark_hours: number;
  rows: number;
  events: number;
  negatives: number;
  censored: number;
  event_before: number;
  left_before: number;
  prevalence?: number | null;
}
export interface LeakageAudit {
  observations_used: number;
  observations_after_landmark: number;
  observations_before_lookback: number;
  rows_using_future_values: number;
  rows_with_outcome_before_landmark: number;
  patients_in_both_partitions: number;
  latest_used_minus_landmark: number;
  passed: boolean;
}
export interface LandmarkResult {
  spec: LandmarkSpec;
  patients: number;
  patients_with_event: number;
  rows: number;
  columns: string[];
  outcome_column: string;
  feature_columns: string[];
  landmarks: LandmarkRowSummary[];
  audit: LeakageAudit;
  split: { train_rows: number; test_rows: number; train_patients: number; test_patients: number; train_events: number; test_events: number };
  missing: { column: string; missing: number; fraction: number }[];
  preview: string[][];
  notes: string[];
}
export interface LandmarkReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  dataset_sha256: string;
  spec: LandmarkSpec;
  result: LandmarkResult;
  landmark_csv_sha256: string;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

// Linear mixed models (crates/rustclinica-stats/src/mixed.rs).
export interface MixedSpec {
  outcome: string;
  fixed: string[];
  group: string;
  random_slope?: string | null;
  method: 'reml' | 'ml';
  categorical?: string[];
  reference?: Record<string, string>;
}
export interface MixedFixedEffect { name: string; term: string; estimate: number; se: number; z: number; p: number; ci_low: number; ci_high: number }
export interface MixedGroupEffect { group: string; n: number; intercept: number; intercept_se: number; slope?: number | null; slope_se?: number | null }
export interface MixedFittedRow { group: string; x?: number | null; y: number; fitted: number; residual: number }
export interface MixedResult {
  spec: MixedSpec;
  n_obs: number;
  n_groups: number;
  group_size: [number, number, number];
  excluded_rows: number;
  fixed: MixedFixedEffect[];
  variance_components: { name: string; variance: number; sd: number }[];
  re_correlation?: number | null;
  re_covariance: number[];
  residual_variance: number;
  icc?: number | null;
  loglik: number;
  aic: number;
  bic: number;
  converged: boolean;
  iterations: number;
  groups: MixedGroupEffect[];
  rows: MixedFittedRow[];
  plot_x?: string | null;
  notes: string[];
}
export interface MixedReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  dataset_sha256: string;
  spec: MixedSpec;
  result: MixedResult;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

export type TableFormat = 'markdown' | 'html' | 'latex' | 'csv';

// Patient clinical timeline (crates/rustclinica-longitudinal/src/timeline.rs, crates/rustclinica-engine/src/timeline.rs).
export type TrackRole = 'vital' | 'lab';
export type RangeFlag = 'normal' | 'low' | 'high' | 'unknown';
export type EventKind = 'event' | 'intervention' | 'state_change';
export type LandmarkStatus =
  | 'at_risk_event'
  | 'at_risk_event_free'
  | 'at_risk_censored'
  | 'event_before_landmark'
  | 'not_yet_observed'
  | 'no_event_column';

export interface TimelineSpec {
  patient: string;
  time: string;
  time_unit: 'minutes' | 'hours' | 'days';
  patient_id?: string | null;
  vitals: string[];
  labs: string[];
  events: string[];
  states: string[];
  ews?: EwsSpec | null;
  landmark_times_hours: number[];
  landmark_horizon_hours: number;
  min_segment: number;
}
export interface ReferenceRange {
  low: number;
  high: number;
  unit: string;
  note: string;
}
export interface TrackPoint {
  time_hours: number;
  timestamp?: string | null;
  value: number;
  flag: RangeFlag;
}
export interface TrendSegment {
  start_hours: number;
  end_hours: number;
  n: number;
  mean: number;
  sd: number;
  slope_per_hour?: number | null;
}
export interface TimelineTrack {
  column: string;
  role: TrackRole;
  reference_range?: ReferenceRange | null;
  points: TrackPoint[];
  min?: number | null;
  max?: number | null;
  last?: number | null;
  out_of_range: number;
  change_points_hours: number[];
  segments: TrendSegment[];
}
export interface EwsPoint {
  time_hours: number;
  timestamp?: string | null;
  news2?: number | null;
  risk?: Risk | null;
  qsofa?: number | null;
  qsofa_high?: boolean | null;
  measured_components: number;
  any_red_score: boolean;
}
export interface EventMarker {
  time_hours: number;
  timestamp?: string | null;
  column: string;
  label: string;
  kind: EventKind;
}
export interface LandmarkContext {
  landmark_hours: number;
  horizon_hours: number;
  at_risk: boolean;
  status: LandmarkStatus;
  event_hours?: number | null;
  last_observation_hours?: number | null;
}
export interface KeyValue {
  key: string;
  value: string;
}
export interface PatientSummary {
  patient_id: string;
  observations: number;
  first_hours: number;
  last_hours: number;
  span_hours: number;
  peak_news2?: number | null;
  peak_risk?: Risk | null;
  event_count: number;
  out_of_range_count: number;
  baseline: KeyValue[];
}
export interface TimelineResult {
  patient_id: string;
  n_patients: number;
  observations: number;
  first_hours: number;
  last_hours: number;
  span_hours: number;
  baseline: KeyValue[];
  tracks: TimelineTrack[];
  ews: EwsPoint[];
  peak_news2?: number | null;
  peak_risk?: Risk | null;
  ews_slope_per_hour?: number | null;
  events: EventMarker[];
  landmarks: LandmarkContext[];
  patients: PatientSummary[];
  warnings: string[];
}
export interface TimelineReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  dataset_sha256: string;
  spec: TimelineSpec;
  result: TimelineResult;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

// ---- Clinical AutoML (crates/rustclinica-engine/src/automl.rs, ADR 0019) ----
export type AutoMlObjective = 'auroc' | 'brier' | 'clinical_composite';
export type SearchPreset = 'quick' | 'standard' | 'thorough';

export interface AutoMlCandidateSpec {
  name: string;
  config: ModelConfig;
}

export interface AutoMlSpec {
  outcome: string;
  positive_class: string;
  id_columns: string[];
  group_column?: string | null;
  sensitive_columns: string[];
  cv_folds: number;
  seed: number;
  preset: SearchPreset;
  objective: AutoMlObjective;
  include_neural_net: boolean;
  custom_candidates: AutoMlCandidateSpec[];
}

export interface CandidateResult {
  rank: number;
  name: string;
  family: string;
  config: ModelConfig;
  cv_auroc: number;
  cv_auroc_sd: number;
  cv_auprc: number;
  cv_brier: number;
  cv_ece: number;
  cv_cal_slope: number;
  cv_cal_intercept: number;
  test_auroc: number;
  test_brier: number;
  test_ece: number;
  test_cal_slope: number;
  fairness_max_auroc_gap?: number | null;
  objective_score: number;
  warnings: string[];
}

export interface AutoMlResult {
  n_rows: number;
  n_features: number;
  n_candidates: number;
  cv_folds: number;
  grouped: boolean;
  objective: AutoMlObjective;
  leaderboard: CandidateResult[];
  recommended_index: number;
  recommendation_summary: string;
  governance_notice: string;
  warnings: string[];
}

export interface AutoMlReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  dataset_sha256: string;
  spec: AutoMlSpec;
  result: AutoMlResult;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

// ---- Clinical Imaging (crates/rustclinica-imaging, crates/rustclinica-engine/src/imaging.rs, ADR 0020) ----
export interface RoiBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ClinicalImage {
  id: string;
  modality: string;
  label?: string | null;
  width: number;
  height: number;
  pixel_spacing_mm: [number, number];
  pixels: number[];
  roi?: RoiBox | null;
}

export interface ImagingSpec {
  histogram_bins: number;
  glcm_levels: number;
  min_snr_db: number;
  max_clip_fraction: number;
  min_sharpness: number;
}

export type QcStatus = 'pass' | 'warn' | 'fail';

export interface ImageQc {
  snr_db: number;
  cnr: number;
  dynamic_range: number;
  clipped_low_fraction: number;
  clipped_high_fraction: number;
  sharpness: number;
  status: QcStatus;
  flags: string[];
}

export interface HistogramBin {
  low: number;
  high: number;
  count: number;
  proportion: number;
}

export interface FirstOrderFeatures {
  n_pixels: number;
  mean: number;
  sd: number;
  min: number;
  max: number;
  median: number;
  iqr: number;
  p10: number;
  p90: number;
  skewness: number;
  kurtosis: number;
  energy: number;
  entropy: number;
  histogram: HistogramBin[];
}

export interface GlcmFeatures {
  levels: number;
  contrast: number;
  dissimilarity: number;
  homogeneity: number;
  asm: number;
  energy: number;
  correlation: number;
}

export interface ImageAnalysis {
  id: string;
  modality: string;
  label?: string | null;
  width: number;
  height: number;
  pixel_spacing_mm: [number, number];
  roi?: RoiBox | null;
  qc: ImageQc;
  first_order: FirstOrderFeatures;
  glcm: GlcmFeatures;
}

export interface ImagingResult {
  n_images: number;
  n_pass: number;
  n_warn: number;
  n_fail: number;
  pass_rate: number;
  images: ImageAnalysis[];
  radiomics_csv: string;
  warnings: string[];
}

export interface ImagingReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  input_sha256: string;
  spec: ImagingSpec;
  result: ImagingResult;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

// ---- Visual Workflow Studio (crates/rustclinica-engine/src/workflow.rs, ADR 0021) ----

export type NodeKind =
  | 'data_source'
  | 'data_quality'
  | 'table_one'
  | 'landmarks'
  | 'train_evaluate'
  | 'auto_ml'
  | 'fairness_audit'
  | 'omics_import'
  | 'omics_qc'
  | 'omics_normalise'
  | 'omics_association'
  | 'omics_risk_score';

export type NodeStatus = 'succeeded' | 'warning' | 'skipped' | 'failed';

export interface WorkflowNode {
  id: string;
  label: string;
  kind: NodeKind;
  x: number;
  y: number;
  params: Record<string, unknown>;
}

export interface WorkflowEdge {
  from: string;
  to: string;
  label?: string | null;
}

export interface WorkflowSpec {
  name: string;
  description: string;
  nodes: WorkflowNode[];
  edges: WorkflowEdge[];
}

export interface WorkflowValidation {
  valid: boolean;
  execution_order: string[];
  errors: string[];
  warnings: string[];
}

export interface MetricPair {
  key: string;
  value: string;
}

export interface WorkflowNodeResult {
  id: string;
  label: string;
  kind: NodeKind;
  status: NodeStatus;
  summary: string;
  metrics: MetricPair[];
  warnings: string[];
}

export interface WorkflowResult {
  name: string;
  execution_order: string[];
  nodes: WorkflowNodeResult[];
  n_succeeded: number;
  n_warnings: number;
  warnings: string[];
  governance_notice: string;
}

export interface WorkflowReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  dataset_sha256: string;
  spec: WorkflowSpec;
  result: WorkflowResult;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}

// ---- Intersectional Bias Audit (crates/rustclinica-bias/src/intersectional.rs, ADR 0022) ----

export interface IntersectionalStratum {
  axes: string[];
  label: string;
  n: number;
  events: number;
  prevalence: number;
  mean_predicted: number;
  calibration_oe: number | null;
  auroc: number | null;
  brier: number;
  tpr: number | null;
  fpr: number | null;
  selection_rate: number;
}

export interface IntersectionalAudit {
  threshold: number;
  min_group_size: number;
  axes: string[];
  strata: IntersectionalStratum[];
  worst_group_auroc: number | null;
  auroc_gap: number | null;
  equalized_odds_gap: number | null;
  disparate_impact_ratio: number | null;
  max_calibration_oe_dev: number | null;
  warnings: string[];
}

// ---- Governed Model Registry (crates/rustclinica-store/src/registry.rs, ADR 0022) ----

export type ModelStage = 'draft' | 'validated' | 'approved' | 'deployed' | 'retired';

export interface GovernanceApproval {
  approver: string;
  role: string;
  decision: string;
  rationale: string;
  recorded_at: string;
  signature_hex?: string | null;
}

export interface RegistryEvent {
  timestamp: string;
  action: string;
  from_stage: ModelStage | null;
  to_stage: ModelStage;
  actor: string;
  note: string;
}

export interface ModelCard {
  model_id: string;
  name: string;
  version: number;
  stage: ModelStage;
  experiment_id: string;
  results_sha256: string;
  model_family: string;
  intended_use: string;
  test_auroc: number;
  test_brier: number;
  approvals: GovernanceApproval[];
  audit_trail: RegistryEvent[];
}

// ---- Sentinel Monitoring (crates/rustclinica-engine/src/sentinel.rs, ADR 0022) ----

export type DriftLevel = 'stable' | 'moderate' | 'significant';
export type SentinelStatus = 'stable' | 'watch' | 'action_required';

export interface SentinelSpec {
  psi_warn: number;
  psi_alert: number;
  max_auroc_drop: number;
  calibration_oe_tolerance: number;
  min_group_size: number;
}

export interface FeatureDrift {
  column: string;
  ref_mean: number;
  ref_sd: number;
  dep_mean: number;
  dep_sd: number;
  smd: number;
  ks_stat: number;
  psi: number;
  level: DriftLevel;
}

export interface SentinelResult {
  status: SentinelStatus;
  n_reference: number;
  n_deployment: number;
  feature_drift: FeatureDrift[];
  max_feature_psi: number;
  n_shifted_features: number;
  prediction_psi: number;
  prediction_ks: number;
  ref_mean_pred: number;
  dep_mean_pred: number;
  dev_auroc: number;
  dep_auroc: number | null;
  auroc_delta: number | null;
  dev_brier: number;
  dep_brier: number | null;
  calibration_oe: number | null;
  calibration_slope: number | null;
  intersectional_bias?: IntersectionalAudit | null;
  proposed_actions: string[];
  governance_notice: string;
  warnings: string[];
}

export interface SentinelReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  reference_sha256: string;
  deployment_sha256: string;
  spec: SentinelSpec;
  result: SentinelResult;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}



// ---- Proteomics and omics (crates/rustclinica-omics, engine/src/omics.rs) ----

export type OmicsModelKind = 'clinical' | 'proteins' | 'combined';

export interface OmicsQcSpec {
  sample_max_missing: number;
  sample_max_below_lod: number;
  exclude_qc_warning: boolean;
  protein_max_missing: number;
  protein_max_below_lod: number;
  protein_min_sd: number;
  protein_max_mode_share: number;
  pca_sd: number | null;
  median_iqr_sd: number | null;
}

export interface OmicsNormaliseSpec {
  plate_centring: boolean;
  lod: { method: 'keep' | 'lod' | 'lod_over_sqrt2' | 'exclude_above'; max_share?: number };
  imputation: { method: 'none' | 'half_min' | 'knn'; k?: number };
  unseen_plate: string;
}

export interface OmicsAssocSpec {
  variable: string;
  covariates: string[];
  categorical?: string[];
  direction: 'outcome_on_protein' | 'protein_on_exposure';
  family: Family;
  positive_level?: string | null;
  standardise: boolean;
  plate_covariate: boolean;
  fdr: number;
}

export interface OmicsRiskSpec {
  outcome: string;
  positive_level?: string | null;
  clinical: string[];
  outer_folds: number;
  inner_folds: number;
  alphas: number[];
  n_lambda: number;
  lambda_min_ratio: number;
  normalise: OmicsNormaliseSpec;
  penalise_clinical: boolean;
  bootstrap: number;
  seed: number;
}

export interface OmicsSpec {
  format: 'olink_long' | 'somascan_tidy' | 'wide';
  olink?: unknown;
  wide?: unknown;
  id_column: string;
  link_by: 'sample' | 'participant';
  strict_link: boolean;
  qc: OmicsQcSpec;
  normalise: OmicsNormaliseSpec;
  association?: OmicsAssocSpec | null;
  risk?: OmicsRiskSpec | null;
}

export interface OmicsSampleQc {
  sample_id: string;
  plate?: string | null;
  missing_share: number;
  below_lod_share: number;
  qc_warning: boolean;
  pc1?: number | null;
  pc2?: number | null;
  panels: { panel: string; median: number; iqr: number; outlier: boolean }[];
  reasons: string[];
  excluded: boolean;
}

export interface OmicsProteinQc {
  id: string;
  panel?: string | null;
  missing_share: number;
  below_lod_share: number;
  sd: number;
  reasons: string[];
  excluded: boolean;
}

export interface OmicsQcResult {
  spec: OmicsQcSpec;
  samples: OmicsSampleQc[];
  proteins: OmicsProteinQc[];
  pca?: { n_samples: number; n_proteins: number; sdev: number[]; variance_explained: number[]; converged: boolean } | null;
  kept_samples: number[];
  kept_proteins: number[];
  summary: Record<string, number>;
}

export interface OmicsPlateDiagnostics {
  plates: { plate: string; n_samples: number; median: number; iqr: number }[];
  r_squared: number[];
  median_r_squared: number;
  proteins_over_10_percent: number;
}

export interface OmicsProteinAssoc {
  id: string;
  assay?: string | null;
  panel?: string | null;
  n: number;
  events?: number | null;
  estimate: number;
  std_error: number;
  ci: [number, number];
  p_value: number;
  q_value: number;
  p_bonferroni: number;
  odds_ratio?: [number, number, number] | null;
  significant: boolean;
  notes?: string[];
}

export interface OmicsAssocResult {
  spec: OmicsAssocSpec;
  family: Family;
  terms: string[];
  proteins: OmicsProteinAssoc[];
  failed: { id: string; reason: string }[];
  n_tested: number;
  n_significant_fdr: number;
  n_significant_bonferroni: number;
  inflation: number;
  bonferroni_line: number;
  volcano: { id: string; label: string; estimate: number; neg_log10_p: number; significant: boolean }[];
  manhattan: { id: string; panel: string; position: number; neg_log10_p: number; significant: boolean }[];
}

export interface OmicsPerformance {
  kind: OmicsModelKind;
  auroc: number;
  auroc_ci: [number, number];
  brier: number;
  calibration_in_the_large: number;
  calibration_intercept?: number | null;
  calibration_slope?: number | null;
  calibration_curve: { n: number; mean_predicted: number; observed: number }[];
  roc: [number, number, number | null][];
}

export interface OmicsRiskResult {
  spec: OmicsRiskSpec;
  n: number;
  events: number;
  n_dropped: number;
  n_proteins: number;
  performance: OmicsPerformance[];
  comparisons: { a: OmicsModelKind; b: OmicsModelKind; difference: number; delong_ci: [number, number]; delong_p: number; bootstrap_ci: [number, number]; bootstrap_resamples: number }[];
  folds: { fold: number; kind: OmicsModelKind; n_train: number; n_test: number; alpha?: number | null; lambda?: number | null; proteins_selected: number; auroc?: number | null }[];
  selection: { id: string; label: string; frequency_proteins: number; frequency_combined: number; final_coefficient: number }[];
  out_of_fold: { sample_id: string; fold: number; outcome: number; clinical: number; proteins: number; combined: number }[];
  tuning: Record<string, { alpha: number; lambdas: number[]; deviance: number[] }[]>;
  models: unknown[];
}

export interface OmicsReport {
  schema_version: number;
  engine_version: string;
  report_id: string;
  omics_sha256: string;
  clinical_sha256: string;
  spec: OmicsSpec;
  platform: string;
  scale: string;
  samples_imported: number;
  proteins_imported: number;
  samples_linked: number;
  unmatched_omics: string[];
  unmatched_clinical: string[];
  plates_before: OmicsPlateDiagnostics;
  plates_after: OmicsPlateDiagnostics;
  qc: OmicsQcResult;
  association?: OmicsAssocResult | null;
  risk?: OmicsRiskResult | null;
  trace: { steps: StepRecord[] };
  results_sha256: string;
}
