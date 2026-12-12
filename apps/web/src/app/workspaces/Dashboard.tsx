import type { CSSProperties } from 'react';
import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { PageHeader, Stat } from '../../components/ui';
import { fmt, shortHash } from '../../lib/format';
import { engine } from '../../lib/engine';
import { modelLabel } from '../../lib/models';
import { NAV } from '../nav';
import type { StepRecord } from '../../lib/types';

// The stages every experiment passes through, shown before a run exists.
const STAGES: { stage: string; title: string }[] = [
  { stage: 'ingestion', title: 'Import dataset' },
  { stage: 'quality', title: 'Assess data quality' },
  { stage: 'cleaning', title: 'Clean by explicit rules' },
  { stage: 'split', title: 'Stratified split' },
  { stage: 'preprocessing', title: 'Impute, encode, scale' },
  { stage: 'training', title: 'Train model' },
  { stage: 'evaluation', title: 'Evaluate' },
  { stage: 'explainability', title: 'Explain' },
];

function ms(v: number) {
  return v < 1 ? '<1 ms' : v < 1000 ? `${v.toFixed(0)} ms` : `${(v / 1000).toFixed(2)} s`;
}

function Pipeline({ steps, datasetLoaded }: { steps: StepRecord[] | null; datasetLoaded: boolean }) {
  if (steps) {
    return (
      <ol className="pipeline" aria-label="Pipeline stages from the last run">
        {steps.map((s, i) => (
          <li key={`${s.id}-${i}`} className={s.warnings.length ? 'warn' : 'done'}>
            <div className="stage-k d-flex align-items-center gap-1">
              <i className={`bi ${s.warnings.length ? 'bi-exclamation-triangle-fill' : 'bi-check-circle-fill'}`} aria-hidden="true" />
              {String(i + 1).padStart(2, '0')} · {s.stage}
            </div>
            <div className="stage-t text-truncate" title={s.title}>{s.title}</div>
            <div className="stage-m">
              {ms(s.duration_ms)}
              {s.warnings.length > 0 && ` · ${s.warnings.length} warning${s.warnings.length > 1 ? 's' : ''}`}
            </div>
          </li>
        ))}
      </ol>
    );
  }
  return (
    <ol className="pipeline" aria-label="Pipeline stages, not yet run">
      {STAGES.map((s, i) => {
        const done = datasetLoaded && i < 2;
        return (
          <li key={s.stage} className={done ? 'done' : 'pending'}>
            <div className="stage-k d-flex align-items-center gap-1">
              <i className={`bi ${done ? 'bi-check-circle-fill' : 'bi-circle'}`} aria-hidden="true" />
              {String(i + 1).padStart(2, '0')} · {s.stage}
            </div>
            <div className="stage-t">{s.title}</div>
            <div className="stage-m">{done ? 'complete' : 'waiting'}</div>
          </li>
        );
      })}
    </ol>
  );
}

export default function Dashboard() {
  const { engineState, dataset, inspection, record, history, loadSample, busy } = useStore();
  const test = record?.test_evaluation;
  const steps = record?.trace.steps ?? null;
  const totalMs = steps?.reduce((a, s) => a + s.duration_ms, 0) ?? 0;
  const warnings = steps?.flatMap((s) => s.warnings.map((w) => ({ step: s.title, w }))) ?? [];
  const changed = steps?.reduce((a, s) => a + s.value_changes_total, 0) ?? 0;
  const excluded = steps?.reduce((a, s) => a + s.excluded_rows.length, 0) ?? 0;
  const score = inspection?.quality.score ?? null;
  const quick = NAV.filter((g) => g.group === 'Workflow' || g.group === 'Transparency').flatMap((g) => g.items);

  return (
    <>
      <PageHeader
        icon="bi-grid-1x2"
        title="Mission Control"
        subtitle="The state of your study at a glance: every stage below is computed by the Rust engine on this device and recorded in GlassBox."
      />

      <section className="mission-hero mb-4" aria-labelledby="mission-title">
        <div className="row g-4 align-items-center position-relative">
          <div className="col-lg-6 min-w-0">
            <div className="eyebrow mb-2">{record ? 'Current experiment' : dataset ? 'Dataset ready' : 'No study loaded'}</div>
            <h2 id="mission-title" className="mb-2">
              {record ? `${modelLabel(record.config.model.type)} predicting ${record.config.target}` : dataset ? 'Design an experiment' : 'Start with the synthetic cohort'}
            </h2>
            <p className="muted mb-3">
              {record ? (
                <>
                  Experiment <code>{shortHash(record.experiment_id)}</code> · results <code>{shortHash(record.results_sha256)}</code> ·{' '}
                  {steps?.length} recorded steps in {ms(totalMs)}
                </>
              ) : dataset ? (
                'Choose the outcome, features, cleaning rules, split and model. The engine records every decision.'
              ) : (
                'A fully synthetic hospital admissions cohort with deliberate quality problems. No patient data.'
              )}
            </p>
            <div className="d-flex flex-wrap gap-2">
              {!dataset && (
                <button className="btn btn-glow" disabled={engineState !== 'ready' || busy} onClick={loadSample}>
                  <i className="bi bi-lightning-charge-fill me-1" aria-hidden="true" />
                  Load synthetic sample
                </button>
              )}
              {dataset && !record && (
                <Link className="btn btn-glow" to="/app/experiment">
                  <i className="bi bi-sliders me-1" aria-hidden="true" />
                  Design experiment
                </Link>
              )}
              {record && (
                <Link className="btn btn-glow" to="/app/results">
                  <i className="bi bi-graph-up me-1" aria-hidden="true" />
                  Evaluate model
                </Link>
              )}
              <Link className="btn btn-ghost-light" to="/app/glassbox">
                <i className="bi bi-eye me-1" aria-hidden="true" />
                Open GlassBox
              </Link>
            </div>
          </div>
          <div className="col-lg-6 min-w-0">
            <div className="row g-2">
              <div className="col-6">
                <div className="hero-metric">
                  <div className="k">Test AUROC</div>
                  <div className="v">{test ? fmt(test.auroc) : '—'}</div>
                  <div className="s">{test?.auroc_ci ? `95% CI ${fmt(test.auroc_ci[0])}–${fmt(test.auroc_ci[1])}` : 'discrimination'}</div>
                </div>
              </div>
              <div className="col-6">
                <div className="hero-metric">
                  <div className="k">Calibration slope</div>
                  <div className="v">{test ? fmt(test.calibration_slope, 2) : '—'}</div>
                  <div className="s">{test ? `intercept ${fmt(test.calibration_intercept, 2)}` : 'ideal 1.00'}</div>
                </div>
              </div>
              <div className="col-6">
                <div className="hero-metric">
                  <div className="k">Brier score</div>
                  <div className="v">{test ? fmt(test.brier) : '—'}</div>
                  <div className="s">{test ? `prevalence ${fmt(test.prevalence, 3)}` : 'lower is better'}</div>
                </div>
              </div>
              <div className="col-6">
                <div className="hero-metric">
                  <div className="k">Cross-validation</div>
                  <div className="v">{record?.cross_validation ? fmt(record.cross_validation.mean_auroc) : '—'}</div>
                  <div className="s">
                    {record?.cross_validation ? `${record.cross_validation.folds}-fold mean AUROC ± ${fmt(record.cross_validation.sd_auroc)}` : 'not run'}
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>

      <div className="row g-3 mb-4">
        <div className="col-6 col-xl-3">
          <Stat icon="bi-cpu" label="Engine" value={engineState === 'ready' ? `v${engine.version()}` : engineState} hint="Rust → WebAssembly, deterministic" />
        </div>
        <div className="col-6 col-xl-3">
          <Stat
            icon="bi-table"
            label="Cohort"
            value={inspection ? inspection.profile.rows.toLocaleString() : '—'}
            hint={inspection ? `rows · ${inspection.profile.columns} columns` : 'no dataset loaded'}
            accent="linear-gradient(90deg, #3fd0c9, #19b37b)"
          />
        </div>
        <div className="col-6 col-xl-3">
          <div className="card h-100 stat-card" style={{ '--stat-accent': 'linear-gradient(90deg, #e0a106, #f08a4b)' } as CSSProperties}>
            <div className="card-body">
              <div className="d-flex align-items-start justify-content-between gap-2">
                <div className="stat-label">Data quality</div>
                <span className="stat-icon" aria-hidden="true">
                  <i className="bi bi-shield-check" />
                </span>
              </div>
              <div className="stat-value mt-1">{score === null ? '—' : `${score.toFixed(0)}`}<span className="fs-6 text-body-secondary fw-semibold">{score === null ? '' : '/100'}</span></div>
              {score !== null && (
                <div className="meter mt-2" role="img" aria-label={`Heuristic quality score ${score.toFixed(0)} of 100`}>
                  <span style={{ width: `${Math.max(0, Math.min(100, score))}%` }} />
                </div>
              )}
              <div className="stat-hint mt-1">{inspection ? `${inspection.quality.issues.length} issues found` : 'heuristic score'}</div>
            </div>
          </div>
        </div>
        <div className="col-6 col-xl-3">
          <Stat
            icon="bi-journal-check"
            label="Audit trail"
            value={steps ? changed.toLocaleString() : '—'}
            hint={steps ? `values changed · ${excluded} rows excluded` : `${history.length} experiments in history`}
            accent="linear-gradient(90deg, #6f42c1, #1f6fc5)"
          />
        </div>
      </div>

      <div className="card mb-4">
        <div className="card-header d-flex flex-wrap align-items-center justify-content-between gap-2">
          <span className="fw-semibold d-flex align-items-center gap-2">
            <i className="bi bi-diagram-3 text-primary" aria-hidden="true" />
            Pipeline
          </span>
          <span className="small text-body-secondary">
            {steps ? `${steps.length} steps · ${warnings.length} warnings · ${ms(totalMs)}` : 'run an experiment to fill every stage'}
          </span>
        </div>
        <div className="card-body">
          <Pipeline steps={steps} datasetLoaded={!!dataset} />
        </div>
      </div>

      <div className="row g-3">
        <div className="col-xl-7">
          <div className="card h-100">
            <div className="card-header fw-semibold d-flex align-items-center gap-2">
              <i className="bi bi-compass text-primary" aria-hidden="true" />
              Workspaces
            </div>
            <div className="card-body">
              <div className="row g-2">
                {quick.map((n) => (
                  <div className="col-sm-6" key={n.to}>
                    <Link className="quick-link" to={n.to}>
                      <span className="ql-icon" aria-hidden="true">
                        <i className={`bi ${n.icon}`} />
                      </span>
                      <span className="min-w-0">
                        <span className="ql-t d-block">{n.label}</span>
                        <span className="ql-h d-block">{n.hint}</span>
                      </span>
                    </Link>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </div>
        <div className="col-xl-5">
          <div className="card mb-3">
            <div className="card-header fw-semibold d-flex align-items-center gap-2">
              <i className="bi bi-activity text-primary" aria-hidden="true" />
              GlassBox activity
            </div>
            <div className="card-body py-2">
              {steps ? (
                <ul className="feed">
                  {warnings.slice(0, 4).map((x, i) => (
                    <li key={`w${i}`}>
                      <span className="dot warn" aria-hidden="true" />
                      <span className="min-w-0">
                        <span className="fw-semibold d-block">{x.step}</span>
                        <span className="text-body-secondary">{x.w}</span>
                      </span>
                    </li>
                  ))}
                  {steps.slice(-Math.max(0, 5 - Math.min(4, warnings.length))).map((s, i) => (
                    <li key={`s${i}`}>
                      <span className="dot" aria-hidden="true" />
                      <span className="min-w-0 flex-grow-1">
                        <span className="fw-semibold d-block text-truncate">{s.title}</span>
                        <span className="text-body-secondary">
                          {s.input.rows.toLocaleString()} → {s.output.rows.toLocaleString()} rows · {ms(s.duration_ms)}
                        </span>
                      </span>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="small text-body-secondary my-2">No steps recorded yet. Every engine call will appear here with its inputs, outputs and warnings.</p>
              )}
            </div>
          </div>
          <div className="card">
            <div className="card-header fw-semibold d-flex align-items-center justify-content-between gap-2">
              <span className="d-flex align-items-center gap-2">
                <i className="bi bi-clock-history text-primary" aria-hidden="true" />
                Recent experiments
              </span>
              <Link className="small" to="/app/experiments">All</Link>
            </div>
            {history.length ? (
              <ul className="list-group list-group-flush">
                {history.slice(0, 4).map((h) => (
                  <li key={h.experiment_id} className="list-group-item d-flex justify-content-between gap-2 small">
                    <span className="min-w-0">
                      <span className="fw-semibold">{modelLabel(h.model)}</span>{' '}
                      <code className="text-body-secondary">{shortHash(h.experiment_id)}</code>
                    </span>
                    <span className="text-nowrap fw-semibold">AUROC {fmt(h.test_auroc)}</span>
                  </li>
                ))}
              </ul>
            ) : (
              <div className="card-body small text-body-secondary">No experiments yet.</div>
            )}
          </div>
        </div>
      </div>
    </>
  );
}
