import { useState } from 'react';
import { useStore } from '../../lib/store';
import { EmptyState, Json, PageHeader } from '../../components/ui';
import CodeBlock from '../../components/CodeBlock';
import { siteConfig } from '../../config';
import { shortHash } from '../../lib/format';
import type { CellValue } from '../../lib/types';

type Tab = 'overview' | 'code' | 'parameters' | 'lineage' | 'artifacts';
const STAGE_ICON: Record<string, string> = {
  ingestion: 'bi-box-arrow-in-down',
  quality: 'bi-shield-check',
  cleaning: 'bi-funnel',
  split: 'bi-scissors',
  preprocessing: 'bi-sliders2',
  training: 'bi-cpu',
  evaluation: 'bi-clipboard-data',
  explainability: 'bi-lightbulb',
};
const show = (v: CellValue) => (v === null ? 'missing' : String(v));

export default function GlassBox() {
  const { record } = useStore();
  const [idx, setIdx] = useState(0);
  const [tab, setTab] = useState<Tab>('overview');
  if (!record) {
    return (
      <>
        <PageHeader icon="bi-eye" title="GlassBox" />
        <EmptyState icon="bi-eye" title="Nothing to inspect yet" to="/app/experiment" cta="Run an experiment">
          GlassBox records every step of an experiment: inputs, method, parameters, the Rust source that executed, changed values,
          excluded rows, warnings and timings.
        </EmptyState>
      </>
    );
  }
  const steps = record.trace.steps;
  const s = steps[Math.min(idx, steps.length - 1)];
  const total = steps.reduce((a, b) => a + b.duration_ms, 0);
  const tabs: [Tab, string, number?][] = [
    ['overview', 'Overview'],
    ['code', 'Rust source', s.implementation.length],
    ['parameters', 'Parameters'],
    ['lineage', 'Lineage', s.value_changes_total + s.excluded_rows.length],
    ['artifacts', 'Outputs'],
  ];
  return (
    <>
      <PageHeader
        icon="bi-eye"
        title="GlassBox"
        subtitle={<>Execution record of experiment <code>{shortHash(record.experiment_id)}</code> · {steps.length} steps · {total.toFixed(1)} ms in the Rust engine</>}
      />
      <div className="row g-3">
        <div className="col-lg-4 col-xl-3">
          <label className="form-label small fw-semibold d-lg-none" htmlFor="step-select">Step</label>
          <select id="step-select" className="form-select d-lg-none mb-2" value={idx} onChange={(e) => setIdx(Number(e.target.value))}>
            {steps.map((st, i) => <option key={st.id} value={i}>{i + 1}. {st.title}</option>)}
          </select>
          <div className="list-group step-list d-none d-lg-flex" role="tablist" aria-label="Execution steps">
            {steps.map((st, i) => (
              <button key={st.id} role="tab" aria-selected={i === idx} className={`list-group-item list-group-item-action d-flex gap-2 align-items-start ${i === idx ? 'active' : ''}`} onClick={() => setIdx(i)}>
                <i className={`bi ${STAGE_ICON[st.stage] ?? 'bi-dot'} mt-1`} aria-hidden="true" />
                <span className="flex-grow-1 min-w-0">
                  <span className="d-block small fw-semibold text-truncate">{i + 1}. {st.title}</span>
                  <span className="d-block small opacity-75">{st.stage} · {st.duration_ms.toFixed(2)} ms</span>
                </span>
                {st.warnings.length > 0 && <i className="bi bi-exclamation-triangle-fill text-warning" title={`${st.warnings.length} warning(s)`} />}
              </button>
            ))}
          </div>
        </div>
        <div className="col-lg-8 col-xl-9 min-w-0">
          <div className="card">
            <div className="card-header">
              <div className="d-flex flex-wrap justify-content-between gap-2 align-items-center mb-2">
                <h2 className="h5 mb-0">{s.title}</h2>
                <span className="badge text-bg-light border">{s.stage}</span>
              </div>
              <ul className="nav nav-tabs card-header-tabs flex-nowrap overflow-x-auto overflow-y-hidden">
                {tabs.map(([t, label, n]) => (
                  <li className="nav-item" key={t}>
                    <button className={`nav-link text-nowrap ${tab === t ? 'active' : ''}`} onClick={() => setTab(t)} aria-current={tab === t}>
                      {label}{n !== undefined && n > 0 && <span className="badge rounded-pill text-bg-secondary ms-1">{n}</span>}
                    </button>
                  </li>
                ))}
              </ul>
            </div>
            <div className="card-body glassbox-body">
              {tab === 'overview' && (
                <>
                  <dl className="row mb-0">
                    <dt className="col-sm-3">Why</dt><dd className="col-sm-9">{s.purpose}</dd>
                    <dt className="col-sm-3">Method</dt><dd className="col-sm-9">{s.method}</dd>
                    <dt className="col-sm-3">Input</dt><dd className="col-sm-9">{s.input.description}{s.input.rows ? ` · ${s.input.rows} rows` : ''}{s.input.columns ? ` × ${s.input.columns} columns` : ''}</dd>
                    <dt className="col-sm-3">Output</dt><dd className="col-sm-9">{s.output.description} · {s.output.rows} rows{s.output.columns ? ` × ${s.output.columns} columns` : ''}</dd>
                    <dt className="col-sm-3">Executed by</dt>
                    <dd className="col-sm-9">{s.implementation.length ? s.implementation.map((i) => <code className="d-block text-break" key={i.function}>{i.function}</code>) : '—'}</dd>
                    <dt className="col-sm-3">Duration</dt><dd className="col-sm-9">{s.duration_ms.toFixed(3)} ms</dd>
                  </dl>
                  {s.warnings.length > 0 && (
                    <div className="alert alert-warning small mt-3 mb-0">
                      <strong>Warnings</strong>
                      <ul className="mb-0">{s.warnings.map((w) => <li key={w}>{w}</li>)}</ul>
                    </div>
                  )}
                  {s.limitations.length > 0 && (
                    <div className="alert alert-light border small mt-3 mb-0">
                      <strong>Limitations</strong>
                      <ul className="mb-0">{s.limitations.map((w) => <li key={w}>{w}</li>)}</ul>
                    </div>
                  )}
                </>
              )}
              {tab === 'code' && (
                <>
                  <p className="small text-body-secondary">
                    This is the source of the function that executed, embedded into the engine at compile time with <code>include_str!</code>
                    from the file below. It is not generated.
                  </p>
                  {s.implementation.map((i) => (
                    <div className="mb-3" key={i.function}>
                      <div className="small mb-1 d-flex flex-wrap gap-2 justify-content-between">
                        <code className="text-break">{i.function}</code>
                        {siteConfig.repoUrl ? (
                          <a href={`${siteConfig.repoUrl}/blob/main/${i.source_file}`} className="small text-break">{i.source_file}</a>
                        ) : (
                          <span className="small text-body-secondary text-break">{i.source_file}</span>
                        )}
                      </div>
                      <CodeBlock code={i.source} label={`Source of ${i.function}`} />
                    </div>
                  ))}
                  {s.implementation.length === 0 && <p className="text-body-secondary">No implementation reference recorded.</p>}
                </>
              )}
              {tab === 'parameters' && <Json value={s.parameters} />}
              {tab === 'artifacts' && <Json value={s.artifacts} />}
              {tab === 'lineage' && (
                <>
                  <h3 className="h6">Changed values ({s.value_changes_total}{s.value_changes.length < s.value_changes_total ? `, first ${s.value_changes.length} shown` : ''})</h3>
                  {s.value_changes.length === 0 ? <p className="small text-body-secondary">No values changed in this step.</p> : (
                    <div className="table-responsive lineage-scroll mb-3">
                      <table className="table table-sm small mb-0 data-table">
                        <thead className="sticky-top"><tr><th scope="col">Source row</th><th scope="col">Column</th><th scope="col">Original</th><th scope="col">New</th><th scope="col">Reason</th></tr></thead>
                        <tbody>{s.value_changes.map((c, k) => <tr key={k}><td>{c.row_id}</td><td className="font-monospace">{c.column}</td><td>{show(c.original)}</td><td>{typeof c.new === 'number' ? c.new.toFixed(4) : show(c.new)}</td><td>{c.reason}</td></tr>)}</tbody>
                      </table>
                    </div>
                  )}
                  <h3 className="h6">Excluded rows ({s.excluded_rows.length})</h3>
                  {s.excluded_rows.length === 0 ? <p className="small text-body-secondary mb-0">No rows excluded in this step.</p> : (
                    <div className="table-responsive lineage-scroll">
                      <table className="table table-sm small mb-0 data-table">
                        <thead className="sticky-top"><tr><th scope="col">Source row</th><th scope="col">Reason</th></tr></thead>
                        <tbody>{s.excluded_rows.map((r) => <tr key={r.row_id}><td>{r.row_id}</td><td>{r.reason}</td></tr>)}</tbody>
                      </table>
                    </div>
                  )}
                </>
              )}
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
