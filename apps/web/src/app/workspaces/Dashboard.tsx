import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { PageHeader, Stat } from '../../components/ui';
import { fmt, shortHash } from '../../lib/format';
import { engine } from '../../lib/engine';

export default function Dashboard() {
  const { engineState, dataset, inspection, record, history, loadSample } = useStore();
  const steps = [
    { done: !!dataset, label: 'Import a dataset', to: '/app/data', icon: 'bi-database' },
    { done: !!inspection, label: 'Review data quality', to: '/app/quality', icon: 'bi-shield-check' },
    { done: !!record, label: 'Configure and run an experiment', to: '/app/experiment', icon: 'bi-sliders' },
    { done: !!record, label: 'Evaluate the model', to: '/app/results', icon: 'bi-graph-up' },
    { done: !!record, label: 'Inspect explanations and GlassBox', to: '/app/glassbox', icon: 'bi-eye' },
  ];
  return (
    <>
      <PageHeader
        icon="bi-speedometer2"
        title="Research dashboard"
        subtitle="A complete clinical ML workflow, executed by the Rust engine in your browser."
        actions={
          !dataset && (
            <button className="btn btn-primary" disabled={engineState !== 'ready'} onClick={loadSample}>
              <i className="bi bi-lightning-charge me-1" aria-hidden="true" />
              Load synthetic sample
            </button>
          )
        }
      />
      <div className="row g-3 mb-4">
        <div className="col-6 col-xl-3">
          <Stat icon="bi-cpu" label="Engine" value={engineState === 'ready' ? `v${engine.version()}` : engineState} hint="Rust → WebAssembly" />
        </div>
        <div className="col-6 col-xl-3">
          <Stat icon="bi-table" label="Dataset" value={inspection ? `${inspection.profile.rows.toLocaleString()} rows` : '—'} hint={inspection ? `${inspection.profile.columns} columns` : 'none loaded'} />
        </div>
        <div className="col-6 col-xl-3">
          <Stat icon="bi-shield-check" label="Quality issues" value={inspection ? inspection.quality.issues.length : '—'} hint={inspection ? `heuristic score ${inspection.quality.score.toFixed(0)}/100` : undefined} />
        </div>
        <div className="col-6 col-xl-3">
          <Stat icon="bi-graph-up" label="Test AUROC" value={record ? fmt(record.test_evaluation.auroc) : '—'} hint={record ? `experiment ${shortHash(record.experiment_id)}` : `${history.length} experiments in history`} />
        </div>
      </div>
      <div className="row g-3">
        <div className="col-lg-7">
          <div className="card h-100">
            <div className="card-header fw-semibold">Workflow</div>
            <ol className="list-group list-group-flush list-group-numbered">
              {steps.map((s) => (
                <li key={s.label} className="list-group-item d-flex align-items-center gap-2">
                  <i className={`bi ${s.done ? 'bi-check-circle-fill text-success' : `${s.icon} text-body-tertiary`}`} aria-hidden="true" />
                  <span className="flex-grow-1">{s.label}</span>
                  <span className="visually-hidden">{s.done ? 'done' : 'not done'}</span>
                  <Link to={s.to} className="btn btn-sm btn-outline-primary">Open</Link>
                </li>
              ))}
            </ol>
          </div>
        </div>
        <div className="col-lg-5">
          <div className="card h-100">
            <div className="card-header fw-semibold">How this works</div>
            <div className="card-body small">
              <p>
                Every computation on this site runs in the <strong>RustClinica Rust engine</strong>, compiled to WebAssembly. The
                interface only sends a dataset and a configuration and displays the returned experiment record.
              </p>
              <p>
                Each step leaves a <Link to="/app/glassbox">GlassBox</Link> record with the method, parameters, the Rust source that
                ran, and every changed value or excluded row.
              </p>
              <p className="mb-0">
                The sample dataset is <strong>fully synthetic</strong>: generated from a documented model, with deliberate quality
                problems. It contains no patient data.
              </p>
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
