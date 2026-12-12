import { useMemo, useState } from 'react';
import { useStore } from '../../lib/store';
import { EmptyState, PageHeader } from '../../components/ui';
import { HBarChart } from '../../components/charts';
import { fmt, pct } from '../../lib/format';

export default function Explain() {
  const { record } = useStore();
  const [sel, setSel] = useState<number | null>(null);
  const [sort, setSort] = useState<'risk' | 'row'>('risk');
  const preds = useMemo(() => {
    if (!record) return [];
    const p = record.test_predictions.map((x, i) => ({ ...x, i }));
    return sort === 'risk' ? p.sort((a, b) => b.probability - a.probability) : p.sort((a, b) => a.row_id - b.row_id);
  }, [record, sort]);
  if (!record) {
    return (
      <>
        <PageHeader icon="bi-lightbulb" title="Explainability" />
        <EmptyState icon="bi-lightbulb" title="No experiment yet" to="/app/experiment" cta="Design an experiment">
          Global and per-prediction explanations appear here after a run.
        </EmptyState>
      </>
    );
  }
  const names = record.preprocessor.feature_names;
  const m = record.model;
  const current = sel !== null ? record.test_predictions[sel] : preds[0];
  const ex = current?.explanation;
  return (
    <>
      <PageHeader icon="bi-lightbulb" title="Explainability" subtitle="How the model uses its inputs. These are learned associations, not causal effects." />
      <div className="row g-3 mb-4">
        <div className="col-lg-7">
          <div className="card h-100">
            <div className="card-header fw-semibold">Global: permutation importance (test AUROC decrease)</div>
            <div className="card-body">
              <HBarChart
                items={record.importance.slice(0, 15).map((i) => ({ name: i.feature, value: i.mean_decrease, err: i.sd_decrease }))}
                label="Permutation importance by feature"
                valueLabel={`Mean AUROC decrease over ${record.config.permutation_repeats} permutations (± 1 SD)`}
              />
            </div>
            <div className="card-footer small text-body-secondary">Correlated features share importance; a low value does not mean a variable is clinically irrelevant.</div>
          </div>
        </div>
        <div className="col-lg-5">
          <div className="card h-100">
            <div className="card-header fw-semibold">Model parameters</div>
            {m.type === 'logistic_regression' ? (
              <div className="table-responsive param-scroll">
                <table className="table table-sm mb-0 data-table">
                  <thead className="sticky-top"><tr><th scope="col">Feature</th><th scope="col" className="text-end">β</th><th scope="col" className="text-end">exp(β)</th></tr></thead>
                  <tbody>
                    <tr><td className="font-monospace small">(intercept)</td><td className="text-end">{fmt(m.intercept)}</td><td className="text-end">—</td></tr>
                    {names.map((n, i) => (
                      <tr key={n}><td className="font-monospace small text-break">{n}</td><td className="text-end">{fmt(m.coefficients[i])}</td><td className="text-end">{fmt(Math.exp(m.coefficients[i]))}</td></tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : (
              <div className="card-body small">Decision tree with max depth {m.max_depth}. Its full structure is in the GlassBox “Train model” step.</div>
            )}
            {m.type === 'logistic_regression' && (
              <div className="card-footer small text-body-secondary">
                exp(β) is the model's odds multiplier per 1 SD (numeric, if standardised) or for the indicated category vs. reference. With L2 = {m.l2} these are shrunk and adjusted for all other features; they are not causal effects.
              </div>
            )}
          </div>
        </div>
      </div>
      <div className="row g-3">
        <div className="col-lg-5">
          <div className="card">
            <div className="card-header d-flex justify-content-between align-items-center">
              <span className="fw-semibold">Test predictions</span>
              <select className="form-select form-select-sm w-auto" value={sort} aria-label="Sort predictions" onChange={(e) => setSort(e.target.value as 'risk' | 'row')}>
                <option value="risk">Highest risk first</option>
                <option value="row">By source row</option>
              </select>
            </div>
            <div className="table-responsive pred-scroll">
              <table className="table table-sm table-hover mb-0 data-table">
                <thead className="sticky-top"><tr><th scope="col">Source row</th><th scope="col" className="text-end">Predicted risk</th><th scope="col" className="text-end">Outcome</th></tr></thead>
                <tbody>
                  {preds.map((p) => (
                    <tr key={p.row_id} className={current?.row_id === p.row_id ? 'table-active' : ''} onClick={() => setSel(p.i)} style={{ cursor: 'pointer' }}>
                      <td><button className="btn btn-link btn-sm p-0" onClick={() => setSel(p.i)}>{p.row_id}</button></td>
                      <td className="text-end">{pct(p.probability)}</td>
                      <td className="text-end">{p.outcome === 1 ? <span className="badge text-bg-danger">positive</span> : <span className="badge text-bg-light border">negative</span>}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
        <div className="col-lg-7">
          <div className="card h-100">
            <div className="card-header fw-semibold">Local explanation · source row {current?.row_id}</div>
            <div className="card-body">
              {ex?.type === 'additive' && (
                <>
                  <p className="small">
                    Predicted risk <strong>{pct(ex.probability)}</strong>. Log-odds {fmt(ex.log_odds)} = intercept {fmt(ex.intercept)} + the
                    contributions below (β × standardised value). Positive values push risk up relative to an average training patient.
                  </p>
                  <HBarChart items={ex.contributions.slice(0, 12).map(([n, v]) => ({ name: n, value: v }))} label="Contribution to log-odds" valueLabel="Contribution to log-odds" />
                </>
              )}
              {ex?.type === 'path' && (
                <>
                  <p className="small">Predicted risk <strong>{pct(ex.probability)}</strong> from a leaf of {ex.leaf_samples} training rows, reached by:</p>
                  <ol className="small font-monospace">{ex.rules.map((r) => <li key={r}>{r}</li>)}</ol>
                  <p className="small text-body-secondary mb-0">Values are on the preprocessed (standardised) scale.</p>
                </>
              )}
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
