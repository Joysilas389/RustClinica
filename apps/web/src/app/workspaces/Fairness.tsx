import { useState } from 'react';
import { useStore } from '../../lib/store';
import { EmptyState, PageHeader, PropCell, Stat } from '../../components/ui';
import { ForestPlot, type ForestRow } from '../../components/charts';
import { fmt, pct, shortHash } from '../../lib/format';
import type { Evaluation, GroupMetrics, SubgroupAnalysis } from '../../lib/types';

type MetricKey = 'sensitivity' | 'specificity' | 'ppv' | 'auroc';
const METRICS: { key: MetricKey; label: string }[] = [
  { key: 'sensitivity', label: 'Sensitivity' },
  { key: 'specificity', label: 'Specificity' },
  { key: 'ppv', label: 'PPV' },
  { key: 'auroc', label: 'AUROC' },
];
const GAP_LABEL: Record<string, string> = {
  sensitivity: 'Sensitivity',
  false_positive_rate: 'False-positive rate',
  ppv: 'PPV',
  auroc: 'AUROC',
  calibration_in_the_large: 'Calibration-in-the-large',
};

function estimate(g: GroupMetrics | Evaluation, k: MetricKey): [number | null, number | null, number | null] {
  if (k === 'auroc') return [g.auroc, g.auroc_ci?.[0] ?? null, g.auroc_ci?.[1] ?? null];
  const p = g[k];
  return [p.value, p.lower, p.upper];
}

function Analysis({ a, overall }: { a: SubgroupAnalysis; overall: Evaluation }) {
  const [metric, setMetric] = useState<MetricKey>('sensitivity');
  const label = METRICS.find((m) => m.key === metric)!.label;
  const rows: ForestRow[] = a.groups.map((g) => {
    const [value, lower, upper] = estimate(g, metric);
    return { name: g.group, value, lower, upper, muted: !g.assessable, detail: `n = ${g.n}, ${g.positives} with outcome${g.assessable ? '' : ' (too few to compare)'}` };
  });
  const flagged = a.gaps.filter((g) => g.flagged).length;
  return (
    <div className="card mb-4">
      <div className="card-header d-flex flex-wrap align-items-center justify-content-between gap-2">
        <span className="fw-semibold">By {a.column}</span>
        <span className="small d-flex flex-wrap gap-2 align-items-center">
          {flagged > 0 ? (
            <span className="badge text-bg-warning"><i className="bi bi-exclamation-triangle me-1" aria-hidden="true" />{flagged} gap{flagged > 1 ? 's' : ''} to review</span>
          ) : (
            <span className="badge text-bg-success"><i className="bi bi-check-circle me-1" aria-hidden="true" />No gap above threshold</span>
          )}
          <span className="text-body-secondary">Equalized-odds difference {fmt(a.equalized_odds_difference)}</span>
        </span>
      </div>
      <div className="card-body">
        <div className="row g-4">
          <div className="col-lg-6">
            <div className="btn-group btn-group-sm flex-wrap mb-2" role="group" aria-label="Metric">
              {METRICS.map((m) => (
                <button key={m.key} type="button" className={`btn ${metric === m.key ? 'btn-primary' : 'btn-outline-primary'}`} aria-pressed={metric === m.key} onClick={() => setMetric(m.key)}>{m.label}</button>
              ))}
            </div>
            <ForestPlot rows={rows} reference={estimate(overall, metric)[0]} referenceLabel={`Whole test set: ${fmt(estimate(overall, metric)[0])}`} metric={label} label={`${label} by ${a.column} with 95% intervals; dashed line is the whole test set`} />
            <div className="small text-body-secondary mt-1">Dashed line: whole test set. Hollow markers: groups too small to compare.</div>
          </div>
          <div className="col-lg-6">
            <h3 className="h6 fw-semibold">Largest gaps between comparable groups</h3>
            {a.gaps.length === 0 ? (
              <p className="small text-body-secondary">Fewer than two groups are large enough to compare.</p>
            ) : (
              <ul className="list-group list-group-flush small">
                {a.gaps.map((g) => (
                  <li key={g.metric} className="list-group-item px-0 d-flex gap-2 align-items-start">
                    {g.flagged ? <i className="bi bi-exclamation-triangle-fill text-warning mt-1" aria-label="Review" /> : <i className="bi bi-check-circle text-success mt-1" aria-label="Within threshold" />}
                    <div className="min-w-0">
                      <div><span className="fw-semibold">{GAP_LABEL[g.metric] ?? g.metric}</span>: {fmt(g.gap)} {g.flagged ? <span className="text-warning-emphasis">(review)</span> : <span className="text-body-secondary">(within threshold)</span>}</div>
                      <div className="text-body-secondary">Lowest {g.lowest_group}, highest {g.highest_group}{g.intervals_overlap === true ? '; intervals overlap, may be chance' : g.intervals_overlap === false ? '; intervals do not overlap' : ''}</div>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      </div>
      <div className="table-responsive">
        <table className="table table-sm align-middle mb-0 data-table">
          <thead>
            <tr>
              <th scope="col">Group</th>
              <th scope="col" className="text-end">n (outcome)</th>
              <th scope="col" className="text-end">Prevalence</th>
              <th scope="col">AUROC [95% CI]</th>
              <th scope="col">Sensitivity</th>
              <th scope="col">Specificity</th>
              <th scope="col">PPV</th>
              <th scope="col" className="text-end">Mean p − observed</th>
              <th scope="col" className="text-end">Brier</th>
            </tr>
          </thead>
          <tbody>
            {a.groups.map((g) => (
              <tr key={g.group} className={g.assessable ? '' : 'text-body-secondary'}>
                <th scope="row" className="fw-normal text-nowrap">{g.group}{!g.assessable && <span className="badge text-bg-light border ms-1">small</span>}</th>
                <td className="text-end">{g.n} ({g.positives})</td>
                <td className="text-end">{pct(g.prevalence)}</td>
                <td className="text-nowrap">{fmt(g.auroc)} <span className="small text-body-secondary">[{fmt(g.auroc_ci?.[0])}, {fmt(g.auroc_ci?.[1])}]</span></td>
                <td><PropCell p={g.sensitivity} /></td>
                <td><PropCell p={g.specificity} /></td>
                <td><PropCell p={g.ppv} /></td>
                <td className="text-end">{fmt(g.calibration_in_the_large, 3)}</td>
                <td className="text-end">{fmt(g.brier, 4)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {a.warnings.length > 0 && (
        <div className="card-footer small">
          {a.warnings.map((w) => <div key={w} className="text-body-secondary"><i className="bi bi-info-circle me-1" aria-hidden="true" />{w}</div>)}
        </div>
      )}
    </div>
  );
}

export default function Fairness() {
  const { record } = useStore();
  if (!record) {
    return (
      <>
        <PageHeader icon="bi-people" title="Subgroup Fairness" />
        <EmptyState icon="bi-people" title="No experiment yet" to="/app/experiment" cta="Design an experiment">
          Run an experiment with subgroup columns (for example sex or age bands) to see whether the model performs comparably across patient groups.
        </EmptyState>
      </>
    );
  }
  const f = record.fairness;
  if (!f || f.analyses.length === 0) {
    return (
      <>
        <PageHeader icon="bi-people" title="Subgroup Fairness" />
        <EmptyState icon="bi-people" title="No subgroups configured" to="/app/experiment" cta="Add subgroups">
          This experiment did not include a subgroup analysis. Add subgroup columns in Experiment Design (section 5) and run it again.
        </EmptyState>
      </>
    );
  }
  const flagged = f.analyses.reduce((n, a) => n + a.gaps.filter((g) => g.flagged).length, 0);
  const worstEod = Math.max(...f.analyses.map((a) => a.equalized_odds_difference ?? 0));
  return (
    <>
      <PageHeader
        icon="bi-people"
        title="Subgroup Fairness"
        subtitle={<>Experiment <code>{shortHash(record.experiment_id)}</code> · held-out test partition · threshold {f.threshold}</>}
      />
      <div className="row g-3 mb-4">
        <div className="col-6 col-lg-3"><Stat label="Subgroup columns" value={f.analyses.length} hint={f.analyses.map((a) => a.column).join(', ')} /></div>
        <div className="col-6 col-lg-3"><Stat label="Gaps to review" value={flagged} hint={`above ${f.flag_gap} between comparable groups`} /></div>
        <div className="col-6 col-lg-3"><Stat label="Largest equalized-odds difference" value={fmt(worstEod)} hint="max of sensitivity and FPR gaps" /></div>
        <div className="col-6 col-lg-3"><Stat label="Comparable group size" value={`≥ ${f.min_group_size}`} hint="and ≥ 5 with and without the outcome" /></div>
      </div>
      {f.analyses.map((a) => <Analysis key={a.column} a={a} overall={record.test_evaluation} />)}
      <div className="card border-warning-subtle">
        <div className="card-header fw-semibold"><i className="bi bi-exclamation-diamond me-1" aria-hidden="true" />How to read this screen</div>
        <ul className="list-group list-group-flush small">
          <li className="list-group-item">A flagged gap is a prompt to investigate (sample size, case mix, measurement or label differences), not proof of unfair treatment. No flag is not proof of fairness.</li>
          <li className="list-group-item">Small test groups give wide intervals. Where the intervals of the lowest and highest group overlap, the gap may be chance.</li>
          <li className="list-group-item">Only the configured columns are examined, one at a time; intersections such as older women are not analysed yet.</li>
        </ul>
      </div>
    </>
  );
}
