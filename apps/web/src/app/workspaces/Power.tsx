import { useEffect, useMemo, useState } from 'react';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { PowerCurve } from '../../components/charts';
import { download, shortHash } from '../../lib/format';
import type { PowerDesign, PowerDesignKind, PowerReport, PowerResult, PowerSpec, Sided, SolveFor } from '../../lib/types';

// The sample size planner. Every number on this page is computed in Rust (WebAssembly):
// the page only collects assumptions and draws the results.

interface Field {
  key: string;
  label: string;
  step: number;
  help?: string;
}

interface DesignInfo {
  kind: PowerDesignKind;
  label: string;
  hint: string;
  defaults: PowerDesign;
  fields: Field[];
  ratio?: string;
  method?: { key: 'method'; label: string; options: [string, string][] };
}

const DESIGNS: DesignInfo[] = [
  {
    kind: 'two_means', label: 'Two independent means', hint: 'Randomised trial or cohort comparison of a continuous outcome (t-test).',
    defaults: { design: 'two_means', difference: 5, sd: 12, ratio: 1 },
    fields: [{ key: 'difference', label: 'Difference in means', step: 0.5, help: 'The smallest clinically important difference.' }, { key: 'sd', label: 'Standard deviation', step: 0.5, help: 'From a previous study or pilot.' }],
    ratio: 'Allocation ratio (group 2 : group 1)',
  },
  {
    kind: 'paired_means', label: 'Paired means', hint: 'Before and after, or two measurements on each participant (paired t-test).',
    defaults: { design: 'paired_means', difference: 3, sd_difference: 8 },
    fields: [{ key: 'difference', label: 'Mean difference', step: 0.5 }, { key: 'sd_difference', label: 'SD of the differences', step: 0.5 }],
  },
  {
    kind: 'one_mean', label: 'One mean', hint: 'A mean against a known reference value (one-sample t-test).',
    defaults: { design: 'one_mean', difference: 4, sd: 10 },
    fields: [{ key: 'difference', label: 'Difference from the reference', step: 0.5 }, { key: 'sd', label: 'Standard deviation', step: 0.5 }],
  },
  {
    kind: 'two_proportions', label: 'Two independent proportions', hint: 'A binary outcome compared between two groups.',
    defaults: { design: 'two_proportions', p1: 0.3, p2: 0.2, ratio: 1, method: 'pooled' },
    fields: [{ key: 'p1', label: 'Proportion in group 1 (control)', step: 0.01 }, { key: 'p2', label: 'Proportion in group 2', step: 0.01 }],
    ratio: 'Allocation ratio (group 2 : group 1)',
    method: { key: 'method', label: 'Test', options: [['pooled', 'Chi-square, pooled variance (Fleiss)'], ['arcsine', "Cohen's h (arcsine)"]] },
  },
  {
    kind: 'one_proportion', label: 'One proportion', hint: 'A proportion against a reference value (score test).',
    defaults: { design: 'one_proportion', p0: 0.5, p1: 0.65 },
    fields: [{ key: 'p0', label: 'Reference proportion', step: 0.01 }, { key: 'p1', label: 'Expected proportion', step: 0.01 }],
  },
  {
    kind: 'anova', label: 'One-way ANOVA', hint: 'Three or more groups with a continuous outcome (F-test).',
    defaults: { design: 'anova', means: [10, 12, 14], sd: 6 },
    fields: [{ key: 'sd', label: 'Common standard deviation', step: 0.5 }],
  },
  {
    kind: 'correlation', label: 'Correlation', hint: 'A correlation between two measurements (Fisher z).',
    defaults: { design: 'correlation', r: 0.3, r0: 0 },
    fields: [{ key: 'r', label: 'Expected correlation', step: 0.05 }, { key: 'r0', label: 'Correlation under the null', step: 0.05 }],
  },
  {
    kind: 'survival', label: 'Time to event', hint: 'Log-rank test or Cox model with two groups.',
    defaults: { design: 'survival', hazard_ratio: 0.75, event_probability_1: 0.35, event_probability_2: 0.28, ratio: 1, method: 'schoenfeld' },
    fields: [
      { key: 'hazard_ratio', label: 'Hazard ratio (group 2 vs 1)', step: 0.05 },
      { key: 'event_probability_1', label: 'Event probability, group 1', step: 0.01, help: 'Share with the event by the end of follow-up.' },
      { key: 'event_probability_2', label: 'Event probability, group 2', step: 0.01 },
    ],
    ratio: 'Allocation ratio (group 2 : group 1)',
    method: { key: 'method', label: 'Formula', options: [['schoenfeld', 'Schoenfeld (log hazard ratio)'], ['freedman', 'Freedman']] },
  },
  {
    kind: 'auc', label: 'ROC AUC', hint: 'Discrimination of a test or model against a null AUC.',
    defaults: { design: 'auc', auc: 0.8, auc0: 0.5, ratio: 1 },
    fields: [{ key: 'auc', label: 'Expected AUC', step: 0.01 }, { key: 'auc0', label: 'AUC under the null', step: 0.01 }],
    ratio: 'Without the condition per participant with it',
  },
  {
    kind: 'diagnostic_precision', label: 'Diagnostic precision', hint: 'Estimate sensitivity and specificity to a chosen precision (Buderer).',
    defaults: { design: 'diagnostic_precision', sensitivity: 0.9, specificity: 0.85, prevalence: 0.2, half_width: 0.05 },
    fields: [
      { key: 'sensitivity', label: 'Expected sensitivity', step: 0.01 },
      { key: 'specificity', label: 'Expected specificity', step: 0.01 },
      { key: 'prevalence', label: 'Prevalence in the study population', step: 0.01 },
      { key: 'half_width', label: 'CI half-width (± precision)', step: 0.01 },
    ],
  },
];

const info = (k: PowerDesignKind) => DESIGNS.find((d) => d.kind === k)!;

const STORAGE = 'rustclinica.power.plan.v1';

function initialSpec(kind: PowerDesignKind = 'two_means'): PowerSpec {
  return { ...info(kind).defaults, solve_for: 'sample_size', alpha: 0.05, sided: 'two_sided', power: 0.8, n: 200, dropout: 0.1 } as PowerSpec;
}

/** Spec as sent to the engine: drop `n` unless it is needed. */
function clean(s: PowerSpec): PowerSpec {
  const c = { ...s } as PowerSpec;
  if (c.solve_for === 'sample_size') delete c.n;
  return c;
}

function invalid(s: PowerSpec): string | null {
  for (const [k, v] of Object.entries(s)) {
    if (typeof v === 'number' && !Number.isFinite(v)) return `Enter a number for ${k.replace(/_/g, ' ')}.`;
  }
  if (s.design === 'anova' && s.means.some((m) => !Number.isFinite(m))) return 'Enter the group means as numbers separated by commas.';
  return null;
}

const pct = (v: number) => `${(100 * v).toFixed(1).replace(/\.0$/, '')}%`;
const short = (v: number) => String(Number(v.toPrecision(4)));

function headline(r: PowerResult): string {
  if (r.solve_for === 'power') return pct(r.power);
  if (r.solve_for === 'effect') return short(r.effect[0].value);
  return String(r.n_total);
}

function mainEffect(s: PowerSpec, r: PowerResult): string {
  if (s.design === 'two_proportions' || s.design === 'one_proportion') {
    const [a, b] = [r.effect[0].value, r.effect[1].value];
    return `${pct(a)} → ${pct(b)}`;
  }
  if (s.design === 'diagnostic_precision') return `±${pct(s.half_width)} at prevalence ${pct(s.prevalence)}`;
  if (s.design === 'anova') return `Cohen's f ${short(r.effect[1].value)}`;
  return `${r.effect[0].name} ${short(r.effect[0].value)}`;
}

function NumberInput({ id, label, value, step, help, onChange, min, max }: { id: string; label: string; value: number; step: number; help?: string; onChange: (v: number) => void; min?: number; max?: number }) {
  return (
    <div className="col-sm-6">
      <label className="form-label small mb-1" htmlFor={id}>{label}</label>
      <input id={id} type="number" className="form-control form-control-sm" value={Number.isFinite(value) ? value : ''} step={step} min={min} max={max} onChange={(e) => onChange(e.target.value === '' ? NaN : Number(e.target.value))} />
      {help && <div className="form-text small">{help}</div>}
    </div>
  );
}

function Planner({ spec, setSpec }: { spec: PowerSpec; setSpec: (s: PowerSpec) => void }) {
  const d = info(spec.design);
  const rec = spec as unknown as Record<string, number | string | number[]>;
  const set = (k: string, v: unknown) => setSpec({ ...spec, [k]: v } as PowerSpec);
  const precision = spec.design === 'diagnostic_precision';
  const [meansText, setMeansText] = useState(spec.design === 'anova' ? spec.means.join(', ') : '');
  useEffect(() => {
    if (spec.design === 'anova') setMeansText(spec.means.join(', '));
    // Only when the design changes, so that typing is not overwritten.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [spec.design]);
  return (
    <div className="card h-100">
      <div className="card-body">
        <h2 className="h6 mb-3">Design and assumptions</h2>
        <label className="form-label small mb-1" htmlFor="pw-design">Study design</label>
        <select id="pw-design" className="form-select form-select-sm" value={spec.design} onChange={(e) => {
          const k = e.target.value as PowerDesignKind;
          setSpec({ ...initialSpec(k), alpha: spec.alpha, sided: spec.sided, power: spec.power, n: spec.n, dropout: spec.dropout, solve_for: k === 'diagnostic_precision' ? 'sample_size' : spec.solve_for });
        }}>
          {DESIGNS.map((x) => <option key={x.kind} value={x.kind}>{x.label}</option>)}
        </select>
        <div className="form-text small mb-3">{d.hint}</div>

        <fieldset className="mb-3">
          <legend className="form-label small mb-1">Solve for</legend>
          <div className="btn-group btn-group-sm w-100 flex-wrap" role="group">
            {([['sample_size', 'Sample size'], ['power', 'Power'], ['effect', 'Detectable effect']] as [SolveFor, string][]).map(([v, l]) => (
              <button key={v} type="button" className={`btn ${spec.solve_for === v ? 'btn-primary' : 'btn-outline-primary'}`} aria-pressed={spec.solve_for === v} disabled={precision && v !== 'sample_size'} onClick={() => set('solve_for', v)}>{l}</button>
            ))}
          </div>
        </fieldset>

        <div className="row g-2 mb-3">
          {d.fields.map((f) => (
            <NumberInput key={f.key} id={`pw-${f.key}`} label={f.label} value={rec[f.key] as number} step={f.step} help={f.help} onChange={(v) => set(f.key, v)} />
          ))}
          {spec.design === 'anova' && (
            <div className="col-sm-6">
              <label className="form-label small mb-1" htmlFor="pw-means">Group means</label>
              <input id="pw-means" className="form-control form-control-sm" value={meansText} onChange={(e) => {
                setMeansText(e.target.value);
                set('means', e.target.value.split(',').map((x) => x.trim()).filter((x) => x !== '').map(Number));
              }} />
              <div className="form-text small">Separated by commas, one per group.</div>
            </div>
          )}
          {d.ratio && <NumberInput id="pw-ratio" label={d.ratio} value={rec.ratio as number} step={0.5} min={0.1} onChange={(v) => set('ratio', v)} />}
          {d.method && (
            <div className="col-12">
              <label className="form-label small mb-1" htmlFor="pw-method">{d.method.label}</label>
              <select id="pw-method" className="form-select form-select-sm" value={rec.method as string} onChange={(e) => set('method', e.target.value)}>
                {d.method.options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
              </select>
            </div>
          )}
        </div>

        <h3 className="h6 small text-uppercase text-body-secondary mb-2">Test and target</h3>
        <div className="row g-2">
          <NumberInput id="pw-alpha" label={precision ? 'α (CI level is 1 − α)' : 'Significance level α'} value={spec.alpha} step={0.005} min={0.001} max={0.2} onChange={(v) => set('alpha', v)} />
          {!precision && spec.design !== 'anova' && (
            <div className="col-sm-6">
              <label className="form-label small mb-1" htmlFor="pw-sided">Alternative</label>
              <select id="pw-sided" className="form-select form-select-sm" value={spec.sided} onChange={(e) => set('sided', e.target.value as Sided)}>
                <option value="two_sided">Two-sided</option>
                <option value="one_sided">One-sided (in the stated direction)</option>
              </select>
            </div>
          )}
          {spec.solve_for !== 'power' && !precision && <NumberInput id="pw-power" label="Target power" value={spec.power} step={0.05} min={0.5} max={0.99} onChange={(v) => set('power', v)} />}
          {spec.solve_for !== 'sample_size' && <NumberInput id="pw-n" label="Total sample size n" value={spec.n ?? NaN} step={10} min={4} onChange={(v) => set('n', Number.isFinite(v) ? Math.round(v) : v)} />}
          <NumberInput id="pw-dropout" label="Expected dropout" value={spec.dropout} step={0.05} min={0} max={0.9} help="Inflates the number to enrol." onChange={(v) => set('dropout', v)} />
        </div>
      </div>
    </div>
  );
}

function ResultTables({ report, index, name }: { report: PowerReport; index: number; name: string }) {
  const [copied, setCopied] = useState(false);
  const exp = (format: 'markdown' | 'html' | 'latex' | 'csv', ext: string, type: string) => download(`${name}.${ext}`, engine.powerTableExport(report, index, format), type);
  const copyHtml = async () => {
    const html = engine.powerTableExport(report, index, 'html');
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'text/html': new Blob([html], { type: 'text/html' }), 'text/plain': new Blob([engine.powerTableExport(report, index, 'csv')], { type: 'text/plain' }) })]);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      download(`${name}.html`, html, 'text/html');
    }
  };
  return (
    <div className="d-flex flex-wrap gap-1">
      <button type="button" className="btn btn-sm btn-outline-primary" onClick={copyHtml}><i className="bi bi-clipboard me-1" aria-hidden="true" />{copied ? 'Copied' : 'Copy for Word'}</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('html', 'html', 'text/html')}>HTML</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('latex', 'tex', 'application/x-tex')}>LaTeX</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('csv', 'csv', 'text/csv')}>CSV</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('markdown', 'md', 'text/markdown')}>Markdown</button>
    </div>
  );
}

function ResultCard({ report, index }: { report: PowerReport; index: number }) {
  const r = report.results[index].result;
  const [copied, setCopied] = useState(false);
  const label = r.solve_for === 'power' ? 'Power' : r.solve_for === 'effect' ? `Detectable ${r.effect[0].name.toLowerCase()}` : 'Total sample size';
  const power = r.achieved_power ?? r.power;
  const chosen: [number, number] | null = r.curve.length ? [r.n_total, power] : null;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(r.statement);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      /* clipboard unavailable: the sentence stays selectable */
    }
  };
  return (
    <div className="card">
      <div className="card-body">
        <div className="row g-2 mb-3">
          <div className="col-6 col-xl-3"><Stat label={label} value={headline(r)} icon="bi-bullseye" /></div>
          <div className="col-6 col-xl-3"><Stat label="To enrol" value={r.n_enrol} hint={r.dropout > 0 ? `${pct(r.dropout)} dropout` : 'no dropout'} icon="bi-person-plus" /></div>
          <div className="col-6 col-xl-3"><Stat label={r.achieved_power !== undefined ? 'Power' : 'CI level'} value={r.achieved_power !== undefined ? pct(power) : pct(1 - r.alpha)} hint={r.solve_for === 'sample_size' && r.achieved_power !== undefined ? 'at the rounded sizes' : undefined} icon="bi-lightning" /></div>
          <div className="col-6 col-xl-3"><Stat label={r.events !== undefined ? 'Expected events' : 'Before rounding'} value={r.events !== undefined ? Math.round(r.events) : r.n_exact.toFixed(1)} icon="bi-123" /></div>
        </div>
        <div className="table-responsive mb-3">
          <table className="table table-sm align-middle mb-0">
            <tbody>
              {r.groups.map((g) => <tr key={g.name}><th scope="row" className="fw-normal">{g.name}</th><td className="text-end fw-semibold">{g.n}</td></tr>)}
              {r.effect.map((e) => <tr key={e.name}><th scope="row" className="fw-normal text-body-secondary">{e.name}</th><td className="text-end">{short(e.value)}</td></tr>)}
              <tr><th scope="row" className="fw-normal text-body-secondary">Test</th><td className="text-end">{r.test}</td></tr>
            </tbody>
          </table>
        </div>
        <div className="border rounded p-2 mb-2 bg-body-tertiary">
          <div className="d-flex justify-content-between align-items-start gap-2">
            <p className="small mb-0" data-testid="power-statement">{r.statement}</p>
            <button type="button" className="btn btn-sm btn-outline-secondary flex-shrink-0" onClick={copy} aria-label="Copy the methods sentence"><i className={`bi ${copied ? 'bi-check2' : 'bi-clipboard'}`} aria-hidden="true" /></button>
          </div>
        </div>
        <div className="mb-3"><ResultTables report={report} index={index} name={`sample_size_${r.design.toLowerCase().replace(/[^a-z0-9]+/g, '_')}`} /></div>
        {r.curve.length > 0 && (
          <Figure title="Power by total sample size" filename="power_curve" caption={`${r.test}; α = ${r.alpha} (${r.sided === 'two_sided' ? 'two-sided' : 'one-sided'}). The point marks the ${r.solve_for === 'sample_size' ? 'rounded sample size' : 'given sample size'}.`}>
            <PowerCurve points={r.curve} target={r.solve_for === 'power' ? null : r.power} chosen={chosen} label="Power against total sample size" />
          </Figure>
        )}
        {r.notes.length > 0 && (
          <ul className="small text-body-secondary mt-3 mb-0 ps-3">
            {r.notes.map((n) => <li key={n}>{n}</li>)}
          </ul>
        )}
      </div>
    </div>
  );
}

function loadPlan(): PowerSpec[] {
  try {
    const v = JSON.parse(localStorage.getItem(STORAGE) ?? '[]');
    return Array.isArray(v) ? v : [];
  } catch {
    return [];
  }
}

export default function Power() {
  const { engineState } = useStore();
  const [spec, setSpec] = useState<PowerSpec>(initialSpec);
  const [plan, setPlan] = useState<PowerSpec[]>(loadPlan);
  useEffect(() => {
    localStorage.setItem(STORAGE, JSON.stringify(plan));
  }, [plan]);

  const problem = invalid(spec);
  const current = useMemo(() => {
    if (engineState !== 'ready' || problem) return null;
    try {
      return { report: engine.planPower([clean(spec)]) };
    } catch (e) {
      return { error: e instanceof Error ? e.message : String(e) };
    }
  }, [spec, engineState, problem]);
  const currentError = current && 'error' in current ? current.error : current?.report?.trace.steps[0]?.warnings.find((w) => w.startsWith('Not computed'))?.replace('Not computed: ', '');

  const planReport = useMemo(() => {
    if (engineState !== 'ready' || plan.length === 0) return null;
    try {
      return engine.planPower(plan.map(clean));
    } catch {
      return null;
    }
  }, [plan, engineState]);

  const resultFor = (i: number) => {
    if (!planReport) return null;
    // Results skip calculations that could not be solved: match them by step.
    const step = planReport.trace.steps[i];
    if (!step || step.warnings.some((w) => w.startsWith('Not computed'))) return null;
    const k = planReport.trace.steps.slice(0, i).filter((s) => !s.warnings.some((w) => w.startsWith('Not computed'))).length;
    return planReport.results[k]?.result ?? null;
  };

  return (
    <>
      <PageHeader icon="bi-bullseye" title="Sample Size & Power" subtitle="Plan a study before collecting data: sample size, power or the smallest detectable effect, computed in Rust with a methods sentence for the protocol." />
      {engineState === 'loading' && <p className="text-body-secondary">Loading the engine…</p>}
      {engineState === 'failed' && <div className="alert alert-danger">The engine could not be loaded.</div>}
      <div className="row g-3 mb-3">
        <div className="col-lg-5"><Planner spec={spec} setSpec={setSpec} /></div>
        <div className="col-lg-7">
          {problem && <div className="alert alert-warning mb-0">{problem}</div>}
          {!problem && currentError && <div className="alert alert-warning mb-0" role="status"><b>Not computed.</b> {currentError}</div>}
          {!problem && current && 'report' in current && current.report && current.report.results.length > 0 && <ResultCard report={current.report} index={0} />}
          {!problem && current && 'report' in current && current.report && current.report.results.length > 0 && (
            <div className="d-flex justify-content-end mt-2">
              <button type="button" className="btn btn-sm btn-primary" onClick={() => setPlan([...plan, clean(spec)])}><i className="bi bi-plus-lg me-1" aria-hidden="true" />Add to protocol plan</button>
            </div>
          )}
        </div>
      </div>

      <div className="card mb-3">
        <div className="card-body">
          <div className="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-2">
            <h2 className="h6 mb-0">Protocol plan</h2>
            <div className="d-flex flex-wrap gap-1">
              <button type="button" className="btn btn-sm btn-light border" disabled={engineState !== 'ready'} onClick={() => setPlan(engine.defaultPowerPlan().calculations)}>Load an example plan</button>
              {planReport && (
                <>
                  <button type="button" className="btn btn-sm btn-outline-primary" onClick={() => download('sample_size_report.md', engine.powerMarkdown(planReport), 'text/markdown')}><i className="bi bi-file-earmark-text me-1" aria-hidden="true" />Report (Markdown)</button>
                  <button type="button" className="btn btn-sm btn-light border" onClick={() => download('sample_size_report.json', engine.powerJson(planReport))}>JSON</button>
                </>
              )}
              {plan.length > 0 && <button type="button" className="btn btn-sm btn-outline-danger" onClick={() => setPlan([])}>Clear</button>}
            </div>
          </div>
          {plan.length === 0 ? (
            <p className="small text-body-secondary mb-0">Add the primary and secondary outcomes, and the scenarios you want to compare, to build one reproducible report with a GlassBox step for each calculation.</p>
          ) : (
            <>
              <div className="table-responsive">
                <table className="table table-sm align-middle mb-2">
                  <thead><tr><th>#</th><th>Calculation</th><th>Main effect</th><th className="text-end">Total</th><th className="text-end">Enrol</th><th className="text-end">Power</th><th /></tr></thead>
                  <tbody>
                    {plan.map((s, i) => {
                      const r = resultFor(i);
                      return (
                        <tr key={i}>
                          <td>{i + 1}</td>
                          <td>{info(s.design).label}<div className="small text-body-secondary">{s.solve_for === 'sample_size' ? 'Sample size' : s.solve_for === 'power' ? 'Power' : 'Detectable effect'}</div></td>
                          <td>{r ? mainEffect(s, r) : <span className="text-danger small">Not computed</span>}</td>
                          <td className="text-end">{r?.n_total ?? '–'}</td>
                          <td className="text-end">{r?.n_enrol ?? '–'}</td>
                          <td className="text-end">{r?.achieved_power !== undefined ? pct(r.achieved_power) : '–'}</td>
                          <td className="text-end text-nowrap">
                            <button type="button" className="btn btn-sm btn-link p-0 me-2" onClick={() => setSpec({ ...initialSpec(s.design), ...s })}>Edit</button>
                            <button type="button" className="btn btn-sm btn-link p-0 text-danger" aria-label={`Remove calculation ${i + 1}`} onClick={() => setPlan(plan.filter((_, j) => j !== i))}><i className="bi bi-x-lg" aria-hidden="true" /></button>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
              {planReport && (
                <>
                  <p className="small text-body-secondary mb-2">Report <code>{shortHash(planReport.report_id)}</code> · results <code>{shortHash(planReport.results_sha256)}</code> · engine {planReport.engine_version}</p>
                  <details>
                    <summary className="small fw-semibold">GlassBox: each calculation and the Rust that ran</summary>
                    <div className="mt-2"><TraceView key={planReport.results_sha256} steps={planReport.trace.steps} /></div>
                  </details>
                </>
              )}
            </>
          )}
        </div>
      </div>
      <p className="small text-body-secondary">
        A sample size is only as good as its assumptions. Take the effect from the minimal clinically important difference, and the variability and event rates
        from prior data, and report them with the calculation. Methods are checked against statsmodels, lifelines and R in the test suite.
      </p>
    </>
  );
}
