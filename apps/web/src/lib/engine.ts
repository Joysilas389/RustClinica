// Typed access to the Rust engine compiled to WebAssembly (crates/rustclinica-wasm).
// All computation happens in Rust; this file only loads the module and parses JSON.
import init, * as wasm from '../wasm-pkg/rustclinica_wasm.js';
import wasmUrl from '../wasm-pkg/rustclinica_wasm_bg.wasm?url';
import type { OmicsReport, OmicsSpec, AutoMlReport, AutoMlSpec, EwsReport, EwsSpec, GovernanceApproval, ImagingReport, ImagingSpec, LandmarkReport, LandmarkSpec, MixedReport, MixedSpec, ModelCard, ModelStage, SentinelReport, SentinelSpec, TableFormat, TimelineReport, TimelineSpec, WaveformReport, WaveformSpec, WorkflowReport, WorkflowSpec, WorkflowValidation, ExperimentRecord, Inspection, PipelineConfig, PowerReport, PowerSpec, ReproductionReport, SignatureCheck, StatisticsConfig, StatisticsReport, ValidationReport } from './types';

let ready: Promise<void> | null = null;

/** Thrown when the engine file the page asks for is no longer published (see `loadEngine`). */
export class StaleEngineError extends Error {}

const RELOAD_KEY = 'rustclinica.engine-reload';
const session = {
  get: (): string | null => {
    try {
      return sessionStorage.getItem(RELOAD_KEY);
    } catch {
      return null;
    }
  },
  set: (v: string | null) => {
    try {
      if (v === null) sessionStorage.removeItem(RELOAD_KEY);
      else sessionStorage.setItem(RELOAD_KEY, v);
    } catch {
      // Storage blocked: no automatic reload, the message below still explains.
    }
  },
};

async function start(): Promise<void> {
  try {
    await init({ module_or_path: wasmUrl });
    session.set(null);
  } catch (e) {
    // Every deploy publishes the engine under a new hashed name. A page kept from before a
    // deploy (an open or restored tab, a cached index) asks for the old name, and GitHub Pages
    // answers with its HTML "not found" page, which is not WebAssembly ("expected magic word
    // 00 61 73 6d, found 3c 21 44 4f", i.e. "<!DO"). Reload once to fetch the current site.
    const stale = /magic word|404|Incorrect response MIME type|Failed to fetch/i.test(String(e));
    if (stale && session.get() === null && typeof location !== 'undefined') {
      session.set(String(Date.now()));
      location.reload();
      await new Promise<never>(() => {});
    }
    if (stale) throw new StaleEngineError('this page is older than the published site, so the engine file it asks for no longer exists. Reload the page (or clear the browser cache for this site) to get the current version');
    throw e;
  }
}

export function loadEngine(): Promise<void> {
  ready ??= start();
  return ready;
}

export class EngineError extends Error {}

function parse<T>(json: string): T {
  const v = JSON.parse(json);
  if (v && typeof v === 'object' && 'error' in v && Object.keys(v).length === 1) {
    throw new EngineError(String(v.error));
  }
  return v as T;
}

// Functions that return text on success and a JSON {"error": ...} object on failure.
function textOrThrow(s: string): string {
  if (s.startsWith('{"error"')) parse<unknown>(s);
  return s;
}

// The exact JSON text the engine produced for each record. Re-serialising a parsed record in
// JavaScript is not byte-identical (1.0 becomes 1, −0 becomes 0), which would break the results
// hash check, so storage and downloads use the original text.
const rawJson = new WeakMap<object, string>();

/** The engine's own JSON for a record (falls back to JSON.stringify for records built elsewhere). */
export function recordJson(r: ExperimentRecord): string {
  return rawJson.get(r) ?? JSON.stringify(r);
}

/** Parse a record from JSON text and remember the text. */
export function parseRecord(json: string): ExperimentRecord {
  const r = parse<ExperimentRecord>(json);
  rawJson.set(r, json);
  return r;
}

/** A dataset as the engine reads it: CSV text or the raw bytes of an Apache Parquet file. */
export type DataInput = { kind: 'csv'; text: string } | { kind: 'parquet'; bytes: Uint8Array };

export const engine = {
  version: () => wasm.engine_version(),
  sampleDataset: () => wasm.sample_dataset(),
  externalSampleDataset: () => wasm.external_sample_dataset(),
  survivalSampleDataset: () => wasm.survival_sample_dataset(),
  diagnosticSampleDataset: () => wasm.diagnostic_sample_dataset(),
  signalSampleDataset: () => wasm.signal_sample_dataset(),
  wardSampleDataset: () => wasm.ward_sample_dataset(),
  monitorSampleDataset: () => wasm.monitor_sample_dataset(),
  inpatientSampleDataset: () => wasm.inpatient_sample_dataset(),
  inspect: (d: DataInput) =>
    parse<Inspection>(d.kind === 'csv' ? wasm.inspect_dataset(d.text) : wasm.inspect_parquet(d.bytes)),
  run: (d: DataInput, cfg: PipelineConfig) => {
    const c = JSON.stringify(cfg);
    return parseRecord(d.kind === 'csv' ? wasm.run_experiment(d.text, c) : wasm.run_experiment_parquet(d.bytes, c));
  },
  reproduce: (d: DataInput, record: ExperimentRecord) => {
    const r = recordJson(record);
    return parse<ReproductionReport>(
      d.kind === 'csv' ? wasm.reproduce_experiment(d.text, r) : wasm.reproduce_experiment_parquet(d.bytes, r),
    );
  },
  /** Recompute a record's results hash in Rust to check it has not changed. */
  verifySignature: (r: ExperimentRecord, signatureJson: string, trusted: string[]) =>
    parse<SignatureCheck>(wasm.verify_signature(recordJson(r), signatureJson, JSON.stringify(trusted))),
  checkRecord: (json: string) => parse<{ intact: boolean; results_sha256: string; recomputed: string }>(wasm.check_record(json)),
  /** Statistical Studio: the suggested plan (Table 1 by the likely outcome) for a dataset. */
  suggestStatistics: (d: DataInput) =>
    parse<StatisticsConfig>(d.kind === 'csv' ? wasm.suggest_statistics(d.text) : wasm.suggest_statistics_parquet(d.bytes)),
  /** Statistical Studio: run an analysis plan in Rust. */
  analyzeStatistics: (d: DataInput, cfg: StatisticsConfig) => {
    const c = JSON.stringify(cfg);
    const json = d.kind === 'csv' ? wasm.analyze_statistics(d.text, c) : wasm.analyze_statistics_parquet(d.bytes, c);
    const r = parse<StatisticsReport>(json);
    rawJson.set(r, json);
    return r;
  },
  /** The engine's own JSON for a statistics report. */
  reportJson: (r: StatisticsReport) => rawJson.get(r) ?? JSON.stringify(r),
  /** The whole report as Markdown, rendered in Rust. */
  statisticsMarkdown: (r: StatisticsReport) => textOrThrow(wasm.statistics_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  /** A Table 1 or regression table in a publication format, rendered in Rust. */
  tableExport: (r: StatisticsReport, index: number, format: 'markdown' | 'html' | 'latex' | 'csv') =>
    textOrThrow(wasm.table_export(rawJson.get(r) ?? JSON.stringify(r), index, format)),
  /** Early warning: the detected column mapping of an observation table (null when none fits). */
  suggestEws: (d: DataInput): EwsSpec | null => {
    if (d.kind !== 'csv') return null;
    try {
      return parse<EwsSpec>(wasm.suggest_ews(d.text));
    } catch {
      return null;
    }
  },
  /** Early warning: NEWS2, qSOFA and trajectories, computed in Rust. */
  analyzeEws: (d: DataInput, spec: EwsSpec) => {
    const s = JSON.stringify(spec);
    const json = d.kind === 'csv' ? wasm.analyze_ews(d.text, s) : wasm.analyze_ews_parquet(d.bytes, s);
    const r = parse<EwsReport>(json);
    rawJson.set(r, json);
    return r;
  },
  ewsJson: (r: EwsReport) => rawJson.get(r) ?? JSON.stringify(r),
  ewsMarkdown: (r: EwsReport) => textOrThrow(wasm.ews_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  ewsTableExport: (r: EwsReport, table: 'cohort' | 'patients', format: 'markdown' | 'html' | 'latex' | 'csv') =>
    textOrThrow(wasm.ews_table_export(rawJson.get(r) ?? JSON.stringify(r), table, format)),
  /** Waveforms: the detected recording layout (null when none fits). */
  suggestWaveform: (d: DataInput): WaveformSpec | null => {
    if (d.kind !== 'csv') return null;
    try {
      return parse<WaveformSpec>(wasm.suggest_waveform(d.text));
    } catch {
      return null;
    }
  },
  /** Waveforms: signal quality indices and window features, computed in Rust. */
  analyzeWaveform: (d: DataInput, spec: WaveformSpec) => {
    const s = JSON.stringify(spec);
    const json = d.kind === 'csv' ? wasm.analyze_waveform(d.text, s) : wasm.analyze_waveform_parquet(d.bytes, s);
    const r = parse<WaveformReport>(json);
    rawJson.set(r, json);
    return r;
  },
  waveformMarkdown: (r: WaveformReport) => textOrThrow(wasm.waveform_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  waveformFeaturesCsv: (r: WaveformReport) => textOrThrow(wasm.waveform_features_csv(rawJson.get(r) ?? JSON.stringify(r))),
  waveformTableExport: (r: WaveformReport, table: 'records' | 'quality' | 'features', format: 'markdown' | 'html' | 'latex' | 'csv') =>
    textOrThrow(wasm.waveform_table_export(rawJson.get(r) ?? JSON.stringify(r), table, format)),
  /** Landmarks: the detected design of a table of repeated observations (null when none fits). */
  suggestLandmark: (d: DataInput): LandmarkSpec | null => {
    if (d.kind !== 'csv') return null;
    try {
      return parse<LandmarkSpec>(wasm.suggest_landmark(d.text));
    } catch {
      return null;
    }
  },
  /** Landmarks: build the leakage-safe dataset in Rust; returns the report and the dataset CSV. */
  buildLandmarks: (d: DataInput, spec: LandmarkSpec) => {
    const s = JSON.stringify(spec);
    const json = d.kind === 'csv' ? wasm.build_landmarks(d.text, s) : wasm.build_landmarks_parquet(d.bytes, s);
    const out = parse<{ report: LandmarkReport; dataset_csv: string }>(json);
    rawJson.set(out.report, JSON.stringify(out.report));
    return out;
  },
  landmarkMarkdown: (r: LandmarkReport) => textOrThrow(wasm.landmark_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  landmarkTableExport: (r: LandmarkReport, table: 'landmarks' | 'audit', format: 'markdown' | 'html' | 'latex' | 'csv') =>
    textOrThrow(wasm.landmark_table_export(rawJson.get(r) ?? JSON.stringify(r), table, format)),
  /** Mixed models: a suggested model for a long table (null when none fits). */
  suggestMixed: (d: DataInput): MixedSpec | null => {
    if (d.kind !== 'csv') return null;
    try {
      return parse<MixedSpec>(wasm.suggest_mixed(d.text));
    } catch {
      return null;
    }
  },
  /** Mixed models: fit a linear mixed model in Rust. */
  analyzeMixed: (d: DataInput, spec: MixedSpec) => {
    const s = JSON.stringify(spec);
    const json = d.kind === 'csv' ? wasm.analyze_mixed(d.text, s) : wasm.analyze_mixed_parquet(d.bytes, s);
    const r = parse<MixedReport>(json);
    rawJson.set(r, json);
    return r;
  },
  mixedMarkdown: (r: MixedReport) => textOrThrow(wasm.mixed_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  mixedTableExport: (r: MixedReport, format: 'markdown' | 'html' | 'latex' | 'csv') =>
    textOrThrow(wasm.mixed_table_export(rawJson.get(r) ?? JSON.stringify(r), format)),
  /** Patient timeline: detected specification for a longitudinal table (null when none fits). */
  suggestTimeline: (d: DataInput): TimelineSpec | null => {
    if (d.kind !== 'csv') return null;
    try {
      return parse<TimelineSpec>(wasm.suggest_timeline(d.text));
    } catch {
      return null;
    }
  },
  /** Patient timeline: build a single-patient clinical timeline in Rust. */
  analyzeTimeline: (d: DataInput, spec?: TimelineSpec) => {
    const s = spec ? JSON.stringify(spec) : '';
    const json = d.kind === 'csv' ? wasm.analyze_timeline(d.text, s) : wasm.analyze_timeline_parquet(d.bytes, s);
    const r = parse<TimelineReport>(json);
    rawJson.set(r, json);
    return r;
  },
  timelineMarkdown: (r: TimelineReport) => textOrThrow(wasm.timeline_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  timelineTableExport: (r: TimelineReport, table: 'tracks' | 'events' | 'patients', format: TableFormat) =>
    textOrThrow(wasm.timeline_table_export(rawJson.get(r) ?? JSON.stringify(r), table, format)),
  /** Sample size and power: solve a plan of calculations in Rust. */
  planPower: (calculations: PowerSpec[]) => {
    const json = wasm.plan_power(JSON.stringify({ calculations }));
    const r = parse<PowerReport>(json);
    rawJson.set(r, json);
    return r;
  },
  defaultPowerPlan: () => parse<{ calculations: PowerSpec[] }>(wasm.default_power_plan()),
  powerMarkdown: (r: PowerReport) => textOrThrow(wasm.power_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  powerJson: (r: PowerReport) => rawJson.get(r) ?? JSON.stringify(r),
  powerTableExport: (r: PowerReport, index: number, format: 'markdown' | 'html' | 'latex' | 'csv') =>
    textOrThrow(wasm.power_table_export(rawJson.get(r) ?? JSON.stringify(r), index, format)),
  /** Clinical AutoML: detected specification for a tabular dataset (null when none fits). */
  suggestAutoMl: (d: DataInput): AutoMlSpec | null => {
    if (d.kind !== 'csv') return null;
    try {
      return parse<AutoMlSpec>(wasm.suggest_automl(d.text));
    } catch {
      return null;
    }
  },
  /** Clinical AutoML: leakage-safe multi-family model search in Rust. */
  analyzeAutoMl: (d: DataInput, spec?: AutoMlSpec) => {
    const s = spec ? JSON.stringify(spec) : '';
    const json = d.kind === 'csv' ? wasm.analyze_automl(d.text, s) : wasm.analyze_automl_parquet(d.bytes, s);
    const r = parse<AutoMlReport>(json);
    rawJson.set(r, json);
    return r;
  },
  automlMarkdown: (r: AutoMlReport) => textOrThrow(wasm.automl_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  automlTableExport: (r: AutoMlReport, format: TableFormat) =>
    textOrThrow(wasm.automl_table_export(rawJson.get(r) ?? JSON.stringify(r), format)),
  /** Clinical Imaging: bundled synthetic cohort (24 32×32 chest-radiograph-like phantoms) as JSON. */
  imagingSampleDataset: () => wasm.imaging_sample_dataset(),
  /** Clinical Imaging: image QC and IBSI-inspired radiomics in Rust. */
  analyzeImaging: (imagesJson: string, spec?: ImagingSpec) => {
    const s = spec ? JSON.stringify(spec) : '';
    const json = wasm.analyze_imaging(imagesJson, s);
    const r = parse<ImagingReport>(json);
    rawJson.set(r, json);
    return r;
  },
  imagingMarkdown: (r: ImagingReport) => textOrThrow(wasm.imaging_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  imagingTableExport: (r: ImagingReport, table: 'qc' | 'features', format: TableFormat) =>
    textOrThrow(wasm.imaging_table_export(rawJson.get(r) ?? JSON.stringify(r), table, format)),
  /** Omics: the synthetic Olink-like pregnancy cohort (long-format proteomics and its clinical table). */
  omicsSampleDataset: (participants: number, proteins: number, isNull: boolean) =>
    parse<{ omics_csv: string; clinical_csv: string }>(wasm.omics_sample_dataset(participants, proteins, isNull)),
  /** Omics: the default analysis of the synthetic cohort. */
  omicsDefaultSpec: () => parse<OmicsSpec>(wasm.omics_default_spec()),
  /** Omics: import, link, QC, normalisation, association and risk scores, computed in Rust. */
  runOmics: (omicsCsv: string, clinicalCsv: string, spec: OmicsSpec) => {
    const json = wasm.run_omics(omicsCsv, clinicalCsv, JSON.stringify(spec));
    const r = parse<OmicsReport>(json);
    rawJson.set(r, json);
    return r;
  },
  omicsMarkdown: (r: OmicsReport) => textOrThrow(wasm.omics_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  /** The engine's own JSON for an omics report, for download. */
  omicsJson: (r: OmicsReport) => rawJson.get(r) ?? JSON.stringify(r),
  /** Visual Workflow Studio: return one of the built-in clinical DAG presets. */
  workflowPreset: (name: string) => parse<WorkflowSpec>(wasm.workflow_preset(name)),
  /** Visual Workflow Studio: validate a workflow DAG specification in Rust. */
  validateWorkflow: (spec: WorkflowSpec) => parse<WorkflowValidation>(wasm.validate_workflow_json(JSON.stringify(spec))),
  /** Visual Workflow Studio: execute a clinical DAG on CSV or Parquet data in Rust. */
  runWorkflow: (d: DataInput, spec?: WorkflowSpec) => {
    const s = spec ? JSON.stringify(spec) : '';
    const json = d.kind === 'csv' ? wasm.run_workflow(d.text, s) : wasm.run_workflow_parquet(d.bytes, s);
    const r = parse<WorkflowReport>(json);
    rawJson.set(r, json);
    return r;
  },
  workflowMarkdown: (r: WorkflowReport) => textOrThrow(wasm.workflow_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  workflowTableExport: (r: WorkflowReport, format: TableFormat) =>
    textOrThrow(wasm.workflow_table_export(rawJson.get(r) ?? JSON.stringify(r), format)),
  /** Sentinel Monitoring (ADR 0022): advisory covariate, prediction, calibration & bias monitoring in Rust. */
  analyzeSentinel: (record: ExperimentRecord, refCsv: string, depCsv: string, spec?: SentinelSpec) => {
    const s = spec ? JSON.stringify(spec) : '';
    const json = wasm.analyze_sentinel(recordJson(record), refCsv, depCsv, s);
    const r = parse<SentinelReport>(json);
    rawJson.set(r, json);
    return r;
  },
  sentinelMarkdown: (r: SentinelReport) => textOrThrow(wasm.sentinel_markdown(rawJson.get(r) ?? JSON.stringify(r))),
  sentinelTableExport: (r: SentinelReport, table: 'drift' | 'intersectional', format: TableFormat) =>
    textOrThrow(wasm.sentinel_table_export(rawJson.get(r) ?? JSON.stringify(r), table, format)),
  /** Governed Model Registry (ADR 0022): create a draft ModelCard from a trained ExperimentRecord. */
  registryCreateCard: (record: ExperimentRecord, name: string, version: number, intendedUse: string, actor: string, timestamp: string) => {
    const json = wasm.registry_create_card(recordJson(record), name, version, intendedUse, actor, timestamp);
    return parse<ModelCard>(json);
  },
  /** Governed Model Registry (ADR 0022): promote a ModelCard with mandatory human approval for approved/deployed. */
  registryPromoteCard: (card: ModelCard, targetStage: ModelStage, approval: GovernanceApproval | null, actor: string, timestamp: string) => {
    const appJson = approval ? JSON.stringify(approval) : '';
    const json = wasm.registry_promote_card(JSON.stringify(card), targetStage, appJson, actor, timestamp);
    return parse<ModelCard>(json);
  },
  /** External validation: the recorded model, unchanged, on new patients. */
  validate: (d: DataInput, record: ExperimentRecord) => {
    const r = recordJson(record);
    return parse<ValidationReport>(
      d.kind === 'csv' ? wasm.validate_experiment(d.text, r) : wasm.validate_experiment_parquet(d.bytes, r),
    );
  },
};
