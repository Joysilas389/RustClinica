import { useState } from 'react';
import { useStore } from '../../lib/store';
import { EmptyState, PageHeader, SeverityBadge, Stat } from '../../components/ui';
import type { Severity } from '../../lib/types';

export default function Quality() {
  const { inspection } = useStore();
  const [filter, setFilter] = useState<Severity | 'all'>('all');
  if (!inspection) {
    return (
      <>
        <PageHeader icon="bi-shield-check" title="Data Quality" />
        <EmptyState icon="bi-shield-check" title="No dataset to assess" to="/app/data" cta="Go to Data Studio">
          Load a dataset first. The assessment reports problems; it never changes your data.
        </EmptyState>
      </>
    );
  }
  const q = inspection.quality;
  const counts = { error: 0, warning: 0, info: 0 } as Record<Severity, number>;
  q.issues.forEach((i) => counts[i.severity]++);
  const shown = q.issues.filter((i) => filter === 'all' || i.severity === filter);
  return (
    <>
      <PageHeader icon="bi-shield-check" title="Data Quality" subtitle="Read-only assessment of the original data with the suggested plausibility rules. Cleaning is configured in Experiment Design and recorded in GlassBox." />
      <div className="row g-3 mb-4">
        <div className="col-6 col-lg-3"><Stat label="Heuristic score" value={`${q.score.toFixed(0)}/100`} hint="100 − 10·errors − 4·warnings − 1·info" /></div>
        <div className="col-6 col-lg-3"><Stat label="Errors" value={counts.error} icon="bi-x-octagon" /></div>
        <div className="col-6 col-lg-3"><Stat label="Warnings" value={counts.warning} icon="bi-exclamation-triangle" /></div>
        <div className="col-6 col-lg-3"><Stat label="Info" value={counts.info} icon="bi-info-circle" /></div>
      </div>
      <div className="card mb-4">
        <div className="card-header d-flex flex-wrap gap-2 align-items-center justify-content-between">
          <span className="fw-semibold">Findings</span>
          <div className="btn-group btn-group-sm" role="group" aria-label="Filter by severity">
            {(['all', 'error', 'warning', 'info'] as const).map((s) => (
              <button key={s} type="button" className={`btn ${filter === s ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setFilter(s)} aria-pressed={filter === s}>
                {s === 'all' ? 'All' : s[0].toUpperCase() + s.slice(1)}
              </button>
            ))}
          </div>
        </div>
        <div className="table-responsive">
          <table className="table table-sm align-middle mb-0 data-table">
            <thead>
              <tr>
                <th scope="col">Severity</th>
                <th scope="col">Check</th>
                <th scope="col">Column</th>
                <th scope="col">Finding</th>
                <th scope="col">Source rows</th>
              </tr>
            </thead>
            <tbody>
              {shown.length === 0 && (
                <tr><td colSpan={5} className="text-center text-body-secondary py-4">No findings at this severity.</td></tr>
              )}
              {shown.map((i, k) => (
                <tr key={k}>
                  <td><SeverityBadge s={i.severity} /></td>
                  <td className="text-nowrap">{i.check}</td>
                  <td className="font-monospace small">{i.column ?? '—'}</td>
                  <td>{i.message}</td>
                  <td className="small text-body-secondary" style={{ minWidth: 160 }}>
                    {i.rows.length ? i.rows.slice(0, 8).join(', ') + (i.affected_count > 8 ? ` … (+${i.affected_count - 8})` : '') : '—'}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
      <div className="card">
        <div className="card-header fw-semibold">Plausibility rules applied</div>
        <div className="table-responsive">
          <table className="table table-sm mb-0 data-table">
            <thead><tr><th scope="col">Column</th><th scope="col" className="text-end">Min</th><th scope="col" className="text-end">Max</th><th scope="col">Unit</th><th scope="col">Rationale</th></tr></thead>
            <tbody>
              {inspection.suggested_config.plausibility_rules.map((r) => (
                <tr key={r.column}><td className="font-monospace small">{r.column}</td><td className="text-end">{r.min}</td><td className="text-end">{r.max}</td><td>{r.unit}</td><td className="small">{r.rationale}</td></tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="card-footer small text-body-secondary">
          Default rules are wide physiological-possibility heuristics matched by column name. They are not validated reference ranges:
          review them for your units and population in Experiment Design.
        </div>
      </div>
    </>
  );
}
