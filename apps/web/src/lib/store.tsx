import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react';
import { engine, loadEngine, type DataInput } from './engine';
import type { ExperimentRecord, HistoryEntry, Inspection, PipelineConfig, ValidationReport } from './types';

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
  loadData: (name: string, data: DataInput) => void;
  setConfig: (c: PipelineConfig) => void;
  runExperiment: () => Promise<ExperimentRecord | null>;
  setRecord: (r: ExperimentRecord) => void;
  clearError: () => void;
  removeHistory: (id: string) => void;
}

const Ctx = createContext<Store | null>(null);
const HISTORY_KEY = 'rustclinica.history.v1';
const SAMPLE_NAME = 'synthetic_deterioration.csv (synthetic sample)';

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
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    loadEngine()
      .then(() => setEngineState('ready'))
      .catch((e) => {
        setEngineState('failed');
        setEngineMessage(String(e));
      });
  }, []);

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
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  const loadSample = useCallback(() => loadData(SAMPLE_NAME, { kind: 'csv', text: engine.sampleDataset() }), [loadData]);

  const runExperiment = useCallback(async () => {
    if (!dataset || !config) return null;
    setBusy(true);
    setError(null);
    await nextFrame();
    try {
      const r = engine.run(dataset.data, config);
      setRecord(r);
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
      loadData,
      setConfig,
      runExperiment,
      setRecord,
      clearError: () => setError(null),
      removeHistory: (id) => setHistory((h) => h.filter((e) => e.experiment_id !== id)),
    }),
    [engineState, engineMessage, dataset, inspection, config, record, validation, history, busy, error, loadSample, loadData, runExperiment, setRecord],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useStore(): Store {
  const s = useContext(Ctx);
  if (!s) throw new Error('useStore outside StoreProvider');
  return s;
}
