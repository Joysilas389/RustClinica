import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react';
import { StaleEngineError, engine, loadEngine, parseRecord, type DataInput } from './engine';
import { keepOwnData, recordStore } from './recordStore';
import type { ExperimentRecord, HistoryEntry, Inspection, PipelineConfig, StatisticsConfig, StatisticsReport, ValidationReport } from './types';

interface Dataset {
  name: string;
  data: DataInput;
}

interface Store {
  engineState: 'loading' | 'ready' | 'failed';
  engineMessage: string | null;
  dataset: Dataset | null;
  inspection: Inspection | null;
  config: PipelineConfig | null;
  record: ExperimentRecord | null;
  /** External validation of the current experiment's model, with the cohort's name. */
  validation: { name: string; report: ValidationReport } | null;
  setValidation: (v: { name: string; report: ValidationReport } | null) => void;
  history: HistoryEntry[];
  busy: boolean;
  error: string | null;
  loadSample: () => void;
  loadSurvivalSample: () => void;
  loadDiagnosticSample: () => void;
  loadSignalSample: () => void;
  loadWardSample: () => void;
  loadMonitorSample: () => void;
  loadInpatientSample: () => void;
  loadData: (name: string, data: DataInput) => void;
  setConfig: (c: PipelineConfig) => void;
  runExperiment: () => Promise<ExperimentRecord | null>;
  setRecord: (r: ExperimentRecord) => void;
  clearError: () => void;
  removeHistory: (id: string) => void;
  /** Reopen a record kept in this browser; resolves to an error message, or null on success. */
  openStored: (id: string) => Promise<string | null>;
  /** Delete every record kept in this browser (the history list stays, marked not stored). */
  clearStored: () => Promise<void>;
  keepOwn: boolean;
  setKeepOwn: (v: boolean) => void;
  /** Statistical Studio: the analysis plan for the current dataset and its last report. */
  statsConfig: StatisticsConfig | null;
  setStatsConfig: (c: StatisticsConfig) => void;
  statsReport: StatisticsReport | null;
  /** The plan (as JSON) that produced statsReport, to tell when results are out of date. */
  statsReportPlan: string | null;
  runStatistics: () => Promise<StatisticsReport | null>;
}

const Ctx = createContext<Store | null>(null);
const HISTORY_KEY = 'rustclinica.history.v1';
const SAMPLE_NAME = 'synthetic_deterioration.csv (synthetic sample)';
const SURVIVAL_SAMPLE_NAME = 'synthetic_follow_up.csv (synthetic sample)';
const DIAGNOSTIC_SAMPLE_NAME = 'synthetic_diagnostic_study.csv (synthetic sample)';
const SIGNAL_SAMPLE_NAME = 'synthetic_ecg_recording.csv (synthetic sample)';
const WARD_SAMPLE_NAME = 'synthetic_ward_chart.csv (synthetic sample)';
const MONITOR_SAMPLE_NAME = 'synthetic_monitor_recordings.csv (synthetic sample)';
const INPATIENT_SAMPLE_NAME = 'synthetic_inpatient_course.csv (synthetic sample)';

function readHistory(): HistoryEntry[] {
  try {
    return JSON.parse(localStorage.getItem(HISTORY_KEY) ?? '[]');
  } catch {
    return [];
  }
}

// Yield to the browser so spinners paint before synchronous engine work.
const nextFrame = () => new Promise((r) => setTimeout(r, 30));

export function StoreProvider({ children }: { children: ReactNode }) {
  const [engineState, setEngineState] = useState<Store['engineState']>('loading');
  const [engineMessage, setEngineMessage] = useState<string | null>(null);
  const [dataset, setDataset] = useState<Dataset | null>(null);
  const [inspection, setInspection] = useState<Inspection | null>(null);
  const [config, setConfig] = useState<PipelineConfig | null>(null);
  const [record, setRecordState] = useState<ExperimentRecord | null>(null);
  const [validation, setValidation] = useState<Store['validation']>(null);
  // A validation belongs to one model: changing the experiment clears it.
  const setRecord = useCallback((r: ExperimentRecord | null) => {
    setRecordState(r);
    setValidation((v) => (v && r && v.report.experiment_id === r.experiment_id ? v : null));
  }, []);
  const [history, setHistory] = useState<HistoryEntry[]>(readHistory);
  const [statsConfig, setStatsConfig] = useState<StatisticsConfig | null>(null);
  const [statsReport, setStatsReport] = useState<StatisticsReport | null>(null);
  const [statsReportPlan, setStatsReportPlan] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [keepOwn, setKeepOwnState] = useState(keepOwnData.get);
  const setKeepOwn = useCallback((v: boolean) => {
    keepOwnData.set(v);
    setKeepOwnState(v);
  }, []);

  const openStored = useCallback(async (id: string) => {
    try {
      const json = await recordStore.load(id);
      if (!json) return 'This record is no longer stored in this browser.';
      const check = engine.checkRecord(json);
      if (!check.intact) return `Integrity check failed: the stored record's results hash (${check.results_sha256.slice(0, 12)}) does not match its contents (${check.recomputed.slice(0, 12)}). It was not opened.`;
      const r = parseRecord(json);
      setRecord(r);
      setConfig(r.config);
      return null;
    } catch (e) {
      return `Could not open the stored record: ${e instanceof Error ? e.message : e}`;
    }
  }, [setRecord]);

  useEffect(() => {
    loadEngine()
      .then(() => setEngineState('ready'))
      .catch((e) => {
        setEngineState('failed');
        setEngineMessage(e instanceof StaleEngineError ? e.message : String(e));
      });
  }, []);

  // Continue where the user left off: reopen the most recent stored record after a reload.
  const [restored, setRestored] = useState(false);
  useEffect(() => {
    if (engineState !== 'ready' || restored) return;
    setRestored(true);
    const last = history.find((h) => h.stored);
    if (last && !record) void openStored(last.experiment_id);
  }, [engineState, restored, history, record, openStored]);

  useEffect(() => {
    try {
      localStorage.setItem(HISTORY_KEY, JSON.stringify(history.slice(0, 50)));
    } catch {
      /* storage full or disabled: history stays in memory */
    }
  }, [history]);

  const loadData = useCallback((name: string, data: DataInput) => {
    setError(null);
    try {
      const ins = engine.inspect(data);
      setDataset({ name, data });
      setInspection(ins);
      setConfig(ins.suggested_config);
      setRecord(null);
      setStatsReport(null);
      try {
        setStatsConfig(engine.suggestStatistics(data));
      } catch {
        setStatsConfig(null);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  const loadSample = useCallback(() => loadData(SAMPLE_NAME, { kind: 'csv', text: engine.sampleDataset() }), [loadData]);
  const loadSurvivalSample = useCallback(() => loadData(SURVIVAL_SAMPLE_NAME, { kind: 'csv', text: engine.survivalSampleDataset() }), [loadData]);
  const loadDiagnosticSample = useCallback(() => loadData(DIAGNOSTIC_SAMPLE_NAME, { kind: 'csv', text: engine.diagnosticSampleDataset() }), [loadData]);
  const loadSignalSample = useCallback(() => loadData(SIGNAL_SAMPLE_NAME, { kind: 'csv', text: engine.signalSampleDataset() }), [loadData]);
  const loadWardSample = useCallback(() => loadData(WARD_SAMPLE_NAME, { kind: 'csv', text: engine.wardSampleDataset() }), [loadData]);
  const loadMonitorSample = useCallback(() => loadData(MONITOR_SAMPLE_NAME, { kind: 'csv', text: engine.monitorSampleDataset() }), [loadData]);
  const loadInpatientSample = useCallback(() => loadData(INPATIENT_SAMPLE_NAME, { kind: 'csv', text: engine.inpatientSampleDataset() }), [loadData]);

  const runExperiment = useCallback(async () => {
    if (!dataset || !config) return null;
    setBusy(true);
    setError(null);
    await nextFrame();
    try {
      const r = engine.run(dataset.data, config);
      setRecord(r);
      let stored = false;
      if (dataset.name === SAMPLE_NAME || keepOwnData.get()) {
        try {
          await recordStore.save(r);
          stored = true;
        } catch {
          /* storage unavailable or full: the record stays in memory */
        }
      }
      setHistory((h) => [
        {
          experiment_id: r.experiment_id,
          results_sha256: r.results_sha256,
          dataset_sha256: r.dataset_sha256,
          dataset_name: dataset.name,
          created_at: new Date().toISOString(),
          model: r.config.model.type,
          test_auroc: r.test_evaluation.auroc,
          config: r.config,
          stored,
        },
        ...h.filter((e) => e.experiment_id !== r.experiment_id),
      ]);
      return r;
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      return null;
    } finally {
      setBusy(false);
    }
  }, [dataset, config]);

  const runStatistics = useCallback(async () => {
    if (!dataset || !statsConfig) return null;
    setBusy(true);
    setError(null);
    await nextFrame();
    try {
      const r = engine.analyzeStatistics(dataset.data, statsConfig);
      setStatsReport(r);
      setStatsReportPlan(JSON.stringify(statsConfig));
      return r;
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      return null;
    } finally {
      setBusy(false);
    }
  }, [dataset, statsConfig]);

  const value = useMemo<Store>(
    () => ({
      engineState,
      engineMessage,
      dataset,
      inspection,
      config,
      record,
      validation,
      setValidation,
      history,
      busy,
      error,
      loadSample,
      loadSurvivalSample,
      loadDiagnosticSample,
      loadSignalSample,
      loadWardSample,
      loadMonitorSample,
      loadInpatientSample,
      loadData,
      setConfig,
      runExperiment,
      setRecord,
      clearError: () => setError(null),
      removeHistory: (id) => {
        void recordStore.remove(id).catch(() => undefined);
        setHistory((h) => h.filter((e) => e.experiment_id !== id));
      },
      openStored,
      clearStored: async () => {
        await recordStore.clear().catch(() => undefined);
        setHistory((h) => h.map((e) => ({ ...e, stored: false })));
      },
      keepOwn,
      setKeepOwn,
      statsConfig,
      setStatsConfig,
      statsReport,
      statsReportPlan,
      runStatistics,
    }),
    [engineState, engineMessage, dataset, inspection, config, record, validation, history, busy, error, loadSample, loadSurvivalSample, loadDiagnosticSample, loadSignalSample, loadWardSample, loadMonitorSample, loadInpatientSample, loadData, runExperiment, setRecord, openStored, keepOwn, setKeepOwn, statsConfig, statsReport, statsReportPlan, runStatistics],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useStore(): Store {
  const s = useContext(Ctx);
  if (!s) throw new Error('useStore outside StoreProvider');
  return s;
}
