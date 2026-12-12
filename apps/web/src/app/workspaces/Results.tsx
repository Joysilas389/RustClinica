import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { EmptyState, PageHeader, PropCell, Stat } from '../../components/ui';
import { CalibrationChart, RocChart } from '../../components/charts';
import { fmt, pct, shortHash } from '../../lib/format';
import type { Evaluation } from '../../lib/types';
import { modelLabel } from '../../lib/models';
import ModelComparison from './ModelComparison';

function MetricsTable({ train, test }: { train: Evaluation; test: Evaluation }) {
  const rows: [string, (e: Evaluation) => React.ReactNode][] = [
    ['Rows (positive prevalence)', (e) => `${e.n} (${pct(e.prevalence)})`],
    ['AUROC [95% CI]', (e) => <>{fmt(e.auroc)} <span className="small text-body-secondary">[{fmt(e.auroc_ci?.[0])}, {fmt(e.auroc_ci?.[1])}]</span></>],
    ['Sensitivity', (e) => <PropCell p={e.sensitivity} />],
    ['Specificity', (e) => <PropCell p={e.specificity} />],
    ['PPV', (e) => <PropCell p={e.ppv} />],
    ['NPV', (e) => <PropCell p={e.npv} />],
    ['Accuracy', (e) => <PropCell p={e.accuracy} />],
    ['Balanced accuracy', (e) => fmt(e.balanced_accuracy)],
    ['F1', (e) => fmt(e.f1)],
    ['Brier score', (e) => fmt(e.brier, 4)],
    ['Calibration slope', (e) => fmt(e.calibration_slope)],
    ['Calibration intercept', (e) => fmt(e.calibration_intercept)],
    ['Calibration-in-the-large (mean p − mean y)', (e) => fmt(e.calibration_in_the_large, 4)],
  ];
  return (
    <div className="table-responsive">
      <table className="table table-sm align-middle mb-0 data-table">
        <thead><tr><th scope="col">Metric</th><th scope="col">Training</th><th scope="col">Test (held out)</th></tr></thead>
        <tbody>
          {rows.map(([name, f]) => (
            <tr key={name}><th scope="row" className="fw-normal">{name}</th><td>{f(train)}</td><td className="fw-semibold-soft">{f(test)}</td></tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export default function Results() {
  const { record } = useStore();
  if (!record) {
    return (
      <>
        <PageHeader icon="bi-graph-up" title="Model Evaluation" />
        <EmptyState icon="bi-graph-up" title="No experiment yet" to="/app/experiment" cta="Design an experiment">
          Run an experiment to see discrimination, calibration and classification metrics with confidence intervals.
        </EmptyState>
      </>
    );
  }
  const te = record.test_evaluation;
  const c = te.confusion;
  const evalSteps = record.trace.steps.filter((s) => s.stage === 'evaluation' || s.stage === 'training' || s.stage === 'split');
  const warnings = evalSteps.flatMap((s) => s.warnings.map((w) => `${s.title}: ${w}`));
  return (
    <>
      <PageHeader
        icon="bi-graph-up"
        title="Model Evaluation"
        subtitle={<>Experiment <code>{shortHash(record.experiment_id)}</code> · {modelLabel(record.config.model.type)} · threshold {record.config.threshold}</>}
      />
      {warnings.map((w) => <div className="alert alert-warning small py-2" key={w}><i className="bi bi-exclamation-triangle me-1" aria-hidden="true" />{w}</div>)}
      <div className="row g-3 mb-4">
        <div className="col-6 col-lg-3"><Stat label="Test AUROC" value={fmt(te.auroc)} hint={`95% CI ${fmt(te.auroc_ci?.[0])}–${fmt(te.auroc_ci?.[1])}`} /></div>
        <div className="col-6 col-lg-3"><Stat label="Brier score" value={fmt(te.brier, 4)} hint={`prevalence ${pct(te.prevalence)}`} /></div>
        <div className="col-6 col-lg-3"><Stat label="Calibration slope" value={fmt(te.calibration_slope)} hint="ideal 1.0" /></div>
        <div className="col-6 col-lg-3"><Stat label="Sensitivity / specificity" value={`${fmt(te.sensitivity.value, 2)} / ${fmt(te.specificity.value, 2)}`} hint={`at threshold ${te.threshold}`} /></div>
      </div>
      <div className="row g-3 mb-4">
        <div className="col-md-6">
          <div className="card h-100">
            <div className="card-header fw-semibold">ROC curve · test partition</div>
            <div className="card-body"><RocChart points={te.roc_curve} label={`ROC curve, AUROC ${fmt(te.auroc)}`} /></div>
          </div>
        </div>
        <div className="col-md-6">
          <div className="card h-100">
            <div className="card-header fw-semibold">Calibration · test partition</div>
            <div className="card-body"><CalibrationChart bins={te.calibration_bins} label="Calibration plot by decile of predicted risk" /></div>
          </div>
        </div>
      </div>
      <ModelComparison />
      {record.tuning && (
        <div className="card mb-4">
          <div className="card-header fw-semibold d-flex flex-wrap justify-content-between gap-2">
            <span>Penalty chosen by {record.tuning.folds}-fold cross-validation</span>
            <span className="fw-normal small text-body-secondary">selected {record.tuning.parameter} = {record.tuning.selected_penalty}</span>
          </div>
          <div className="table-responsive">
            <table className="table table-sm align-middle mb-0 data-table">
              <thead><tr><th scope="col">{record.tuning.parameter}</th><th scope="col" className="text-end">CV log loss (SD)</th><th scope="col" className="text-end">CV AUROC</th><th scope="col" className="text-end">Features kept</th></tr></thead>
              <tbody>
                {record.tuning.results.map((r) => (
                  <tr key={r.penalty} className={r.penalty === record.tuning!.selected_penalty ? 'table-primary' : ''}>
                    <td>{r.penalty}{r.penalty === record.tuning!.selected_penalty && <span className="badge text-bg-primary ms-2">selected</span>}</td>
                    <td className="text-end">{fmt(r.mean_log_loss, 4)} ({fmt(r.sd_log_loss, 4)})</td>
                    <td className="text-end">{fmt(r.mean_auroc)}</td>
                    <td className="text-end">{r.mean_nonzero.toFixed(1)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="card-footer small text-body-secondary">Training partition only. Lowest mean held-out log loss wins; the cross-validated AUROC of the winner is slightly optimistic because the same folds chose it, so rely on the test set for the final estimate.</div>
        </div>
      )}
      {record.cross_validation && (
        <div className="card mb-4">
          <div className="card-header fw-semibold d-flex flex-wrap justify-content-between gap-2">
            <span>{record.cross_validation.folds}-fold cross-validation · training partition</span>
            <span className="fw-normal small text-body-secondary">
              AUROC {fmt(record.cross_validation.mean_auroc)} ± {fmt(record.cross_validation.sd_auroc)} (SD) · Brier {fmt(record.cross_validation.mean_brier, 4)} ± {fmt(record.cross_validation.sd_brier, 4)}
            </span>
          </div>
          <div className="table-responsive">
            <table className="table table-sm align-middle mb-0 data-table">
              <thead><tr><th scope="col">Fold</th><th scope="col" className="text-end">Fit rows</th><th scope="col" className="text-end">Validation rows (positives)</th><th scope="col" className="text-end">AUROC</th><th scope="col" className="text-end">Brier</th></tr></thead>
              <tbody>
                {record.cross_validation.results.map((f) => (
                  <tr key={f.fold}><td>{f.fold}</td><td className="text-end">{f.train_rows}</td><td className="text-end">{f.validation_rows} ({f.validation_positives})</td><td className="text-end">{fmt(f.auroc)}</td><td className="text-end">{fmt(f.brier, 4)}</td></tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="card-footer small text-body-secondary">Preprocessing and the model are refitted inside every fold. The spread shows how sensitive performance is to which patients are used for training; the test partition is untouched.</div>
        </div>
      )}
      <div className="row g-3">
        <div className="col-lg-8">
          <div className="card">
            <div className="card-header fw-semibold">Metrics with 95% confidence intervals</div>
            <MetricsTable train={record.train_evaluation} test={te} />
            <div className="card-footer small text-body-secondary">Proportions use Wilson score intervals; AUROC uses the Hanley–McNeil approximation. Training metrics are optimistic by construction.</div>
          </div>
        </div>
        <div className="col-lg-4">
          <div className="card mb-3">
            <div className="card-header fw-semibold">Confusion matrix · test</div>
            <div className="card-body">
              <div className="table-responsive"><table className="table table-bordered text-center mb-0 confusion">
                <thead><tr><th scope="col"></th><th scope="col">Pred. +</th><th scope="col">Pred. −</th></tr></thead>
                <tbody>
                  <tr><th scope="row">Actual +</th><td>{c.tp}<div className="small text-body-secondary">TP</div></td><td>{c.fn_}<div className="small text-body-secondary">FN</div></td></tr>
                  <tr><th scope="row">Actual −</th><td>{c.fp}<div className="small text-body-secondary">FP</div></td><td>{c.tn}<div className="small text-body-secondary">TN</div></td></tr>
                </tbody>
              </table></div>
            </div>
          </div>
          <div className="card border-warning-subtle">
            <div className="card-header fw-semibold"><i className="bi bi-exclamation-diamond me-1" aria-hidden="true" />Interpretation limits</div>
            <ul className="list-group list-group-flush small">
              <li className="list-group-item">Good discrimination does not imply good calibration, and neither implies clinical usefulness.</li>
              <li className="list-group-item">One internal split from one source: external validation is needed before any clinical use.</li>
              <li className="list-group-item">{record.fairness ? <>Performance by subgroup is on the <Link to="/app/fairness">Subgroup Fairness</Link> page.</> : 'No subgroup analysis was configured for this experiment.'}</li>
            </ul>
          </div>
        </div>
      </div>
    </>
  );
}
