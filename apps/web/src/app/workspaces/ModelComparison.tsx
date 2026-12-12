import { useState } from 'react';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { MODEL_FAMILIES } from '../../lib/models';
import { fmt, shortHash } from '../../lib/format';
import type { ExperimentRecord } from '../../lib/types';

interface Row {
  label: string;
  record?: ExperimentRecord;
  error?: string;
  ms?: number;
}

const yieldFrame = () => new Promise((r) => setTimeout(r, 20));

/** Runs every model family on the current dataset and configuration (same split, preprocessing and seed). */
export default function ModelComparison() {
  const { dataset, config, record, setRecord } = useStore();
  const [rows, setRows] = useState<Row[] | null>(null);
  const [running, setRunning] = useState<string | null>(null);
  if (!dataset || !config) return null;

  const run = async () => {
    const out: Row[] = [];
    for (const m of MODEL_FAMILIES) {
      setRunning(m.short);
      await yieldFrame();
      const t0 = performance.now();
      try {
        out.push({ label: m.short, record: engine.run(dataset.data, { ...config, model: m.defaults, tuning: m.type === 'logistic_regression' || m.type === 'elastic_net_logistic' ? config.tuning : undefined }), ms: performance.now() - t0 });
      } catch (e) {
        out.push({ label: m.short, error: e instanceof Error ? e.message : String(e) });
      }
      setRows([...out]);
    }
    setRunning(null);
  };

  const cvBest = rows ? Math.max(...rows.map((r) => r.record?.cross_validation?.mean_auroc ?? -1)) : -1;
  return (
    <div className="card mb-4">
      <div className="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
        <span className="fw-semibold">Compare model families</span>
        <button className="btn btn-sm btn-outline-primary" onClick={run} disabled={running !== null}>
          {running ? <><span className="spinner-border spinner-border-sm me-1" aria-hidden="true" />Running {running}…</> : <><i className="bi bi-collection me-1" aria-hidden="true" />Run all {MODEL_FAMILIES.length} with default settings</>}
        </button>
      </div>
      {!rows ? (
        <div className="card-body small text-body-secondary">
          Trains logistic regression, LASSO, a decision tree, a random forest and gradient boosting on this dataset with the current
          cleaning, split, preprocessing and seed, so the only difference is the model.
        </div>
      ) : (
        <div className="table-responsive">
          <table className="table table-sm align-middle mb-0 data-table">
            <thead>
              <tr>
                <th scope="col">Model</th>
                <th scope="col" className="text-end">CV AUROC (mean ± SD)</th>
                <th scope="col">Test AUROC [95% CI]</th>
                <th scope="col" className="text-end">Brier</th>
                <th scope="col" className="text-end">Calibration slope</th>
                <th scope="col" className="text-end">Time</th>
                <th scope="col"><span className="visually-hidden">Open</span></th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => {
                const t = r.record?.test_evaluation;
                const cv = r.record?.cross_validation;
                const best = cv?.mean_auroc != null && cv.mean_auroc === cvBest;
                return (
                  <tr key={r.label} className={record && r.record && record.experiment_id === r.record.experiment_id ? 'table-active' : ''}>
                    <th scope="row" className="fw-normal text-nowrap">{r.label}{best && <span className="badge text-bg-light border ms-1" title="Highest cross-validated AUROC">best CV</span>}</th>
                    {r.error ? (
                      <td colSpan={6} className="text-danger small">{r.error}</td>
                    ) : (
                      <>
                        <td className="text-end text-nowrap">{cv ? <>{fmt(cv.mean_auroc)} ± {fmt(cv.sd_auroc)}</> : '—'}</td>
                        <td className="text-nowrap">{fmt(t?.auroc)} <span className="small text-body-secondary">[{fmt(t?.auroc_ci?.[0])}, {fmt(t?.auroc_ci?.[1])}]</span></td>
                        <td className="text-end">{fmt(t?.brier, 4)}</td>
                        <td className="text-end">{fmt(t?.calibration_slope)}</td>
                        <td className="text-end text-nowrap small">{r.ms !== undefined ? `${(r.ms / 1000).toFixed(1)} s` : ''}</td>
                        <td className="text-end"><button className="btn btn-sm btn-link p-0 text-nowrap" onClick={() => r.record && setRecord(r.record)} title={r.record ? shortHash(r.record.experiment_id) : ''}>Open</button></td>
                      </>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      {rows && (
        <div className="card-footer small text-body-secondary">
          Choose between models on cross-validated performance, not on the test set, and weigh calibration and interpretability as well as
          AUROC. Overlapping test intervals mean the data cannot distinguish the models. Systematic reviews often find flexible models no
          better than penalised logistic regression on tabular clinical data.
        </div>
      )}
    </div>
  );
}
