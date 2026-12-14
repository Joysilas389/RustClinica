import { useMemo, useState } from 'react';
import { useStore } from '../../lib/store';
import { EmptyState, PageHeader } from '../../components/ui';
import { HBarChart } from '../../components/charts';
import { fmt, pct } from '../../lib/format';
import type { TrainedModel } from '../../lib/types';

function Coefficients({ intercept, coefficients, names, hideZero }: { intercept: number; coefficients: number[]; names: string[]; hideZero?: boolean }) {
  return (
    <div className="table-responsive param-scroll">
      <table className="table table-sm mb-0 data-table">
        <thead className="sticky-top"><tr><th scope="col">Feature</th><th scope="col" className="text-end">β</th><th scope="col" className="text-end">exp(β)</th></tr></thead>
        <tbody>
          <tr><td className="font-monospace small">(intercept)</td><td className="text-end">{fmt(intercept)}</td><td className="text-end">—</td></tr>
          {names.map((n, i) => (hideZero && coefficients[i] === 0 ? null : (
            <tr key={n}><td className="font-monospace small text-break">{n}</td><td className="text-end">{fmt(coefficients[i])}</td><td className="text-end">{fmt(Math.exp(coefficients[i]))}</td></tr>
          )))}
        </tbody>
      </table>
    </div>
  );
}

function ModelSummary({ m, names }: { m: TrainedModel; names: string[] }) {
  const foot = (t: string) => <div className="card-footer small text-body-secondary">{t}</div>;
  switch (m.type) {
    case 'logistic_regression':
      return (
        <>
          <Coefficients intercept={m.intercept} coefficients={m.coefficients} names={names} />
          {foot(`exp(β) is the model's odds multiplier per 1 SD (numeric, if standardised) or for the indicated category vs. reference. With L2 = ${m.l2} these are shrunk and adjusted for all other features; they are not causal effects.`)}
        </>
      );
    case 'elastic_net_logistic':
      return (
        <>
          <div className="card-body small pb-0">{m.selected} of {names.length} features selected (non-zero β) with λ = {m.lambda}, α = {m.alpha}.</div>
          <Coefficients intercept={m.intercept} coefficients={m.coefficients} names={names} hideZero />
          {foot('Coefficients are shrunk towards zero. A feature dropped by the LASSO may still be associated with the outcome, especially when it is correlated with a selected feature.')}
        </>
      );
    case 'decision_tree':
      return <div className="card-body small">Decision tree with max depth {m.max_depth}. Its full structure is in the GlassBox “Train model” step.</div>;
    case 'random_forest':
      return (
        <>
          <div className="card-body small">
            <p className="mb-2">{m.trees.length} trees, {m.max_features} of {m.n_features} features tried per split.</p>
            <p className="mb-0">Out-of-bag AUROC <strong>{fmt(m.oob_auroc)}</strong> ({m.oob_rows} training rows each scored only by trees that did not see them).</p>
          </div>
          {foot('Impurity importance is in the GlassBox “Train model” step; the permutation importance on the left, measured on held-out data, is the more reliable global view.')}
        </>
      );
    case 'gradient_boosting': {
      const l = m.training_log_loss;
      return (
        <>
          <div className="card-body small">
            <p className="mb-2">{m.trees.length} boosting rounds at learning rate {m.learning_rate}, starting from log-odds {fmt(m.init)}.</p>
            <p className="mb-0">Training log-loss fell from {fmt(l[0], 4)} to {fmt(l[l.length - 1], 4)}. Compare with test performance: a large gap means overfitting.</p>
          </div>
          {foot('Gain importance per feature is in the GlassBox “Train model” step.')}
        </>
      );
    }
    case 'neural_net': {
      const widths = [m.feature_names.length, ...m.layers.map((l) => l.bias.length)].join(' → ');
      const actLabel = m.activation === 'relu' ? 'ReLU' : m.activation === 'gelu' ? 'GELU' : 'tanh';
      return (
        <>
          <div className="card-body small">
            <p className="mb-2">
              MLP architecture <span className="font-monospace">{widths}</span> ({actLabel} hidden activation, <strong>{m.n_params.toLocaleString()}</strong> parameters).
            </p>
            <p className="mb-2">
              Ran <strong>{m.epochs_run}</strong> epochs (best weights from epoch <strong>{m.best_epoch}</strong>).
            </p>
            <p className="mb-0">
              Train BCE loss <strong>{fmt(m.train_loss, 4)}</strong>
              {m.val_loss !== null ? <> · internal validation BCE loss <strong>{fmt(m.val_loss, 4)}</strong></> : ' · no internal validation split (n < 40)'}.
            </p>
          </div>
          {foot('Trained with AdamW, inverted dropout and stratified 15% internal validation early stopping. Local attributions use Integrated Gradients.')}
        </>
      );
    }
  }
}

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
            <ModelSummary m={m} names={names} />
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
              {ex?.type === 'path_attribution' && (
                <>
                  <p className="small">
                    Predicted risk <strong>{pct(ex.probability)}</strong>.{' '}
                    {ex.scale === 'probability'
                      ? <>Probability {fmt(ex.prediction)} = average-patient baseline {fmt(ex.baseline)} + the contributions below.</>
                      : <>Log-odds {fmt(ex.prediction)} = baseline {fmt(ex.baseline)} + the contributions below.</>}{' '}
                    {m.type === 'neural_net'
                      ? 'Feature attributions are computed by Integrated Gradients from the zero (average-patient) baseline along a straight-line path to the patient’s inputs.'
                      : "Each split on a feature along the trees' decision paths is credited with the change in prediction it caused (Saabas attribution). The sum is exact, but it is not a Shapley value."}
                  </p>
                  <HBarChart items={ex.contributions.slice(0, 12).map(([n, v]) => ({ name: n, value: v }))} label={`Contribution to ${ex.scale === 'probability' ? 'probability' : 'log-odds'}`} valueLabel={`Contribution to ${ex.scale === 'probability' ? 'probability' : 'log-odds'}`} />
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
