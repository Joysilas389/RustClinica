import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { CaterpillarChart, CoefficientForest, GroupTrajectoryChart, HBarChart, StackedProportions, type GroupTrajectory } from '../../components/charts';
import { download, fmt, shortHash } from '../../lib/format';
import type { LandmarkReport, LandmarkSpec, LandmarkSummaryKind, MixedReport, MixedSpec } from '../../lib/types';

// Leakage-safe landmark datasets and linear mixed models for repeated observations. Every
// number comes from crates/rustclinica-longitudinal/src/landmark.rs and
// crates/rustclinica-stats/src/mixed.rs via WebAssembly.

type Format = 'markdown' | 'html' | 'latex' | 'csv';
const SUMMARY_LABEL: Record<LandmarkSummaryKind, string> = {
  last: 'Last value',
  hours_since_last: 'Hours since last',
  mean: 'Mean',
  min: 'Minimum',
  max: 'Maximum',
  slope: 'Slope per hour',
  count: 'Count',
};
const hrs = (v: number) => (Number.isInteger(v) ? `${v}` : v.toFixed(1));

function ExportButtons({ get, name }: { get: (f: Format) => string; name: string }) {
  const [copied, setCopied] = useState(false);
  const exp = (format: Format, ext: string, type: string) => download(`${name}.${ext}`, get(format), type);
  const copy = async () => {
    const html = get('html');
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'text/html': new Blob([html], { type: 'text/html' }), 'text/plain': new Blob([get('csv')], { type: 'text/plain' }) })]);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      download(`${name}.html`, html, 'text/html');
    }
  };
  return (
    <div className="d-flex flex-wrap gap-1 mb-2">
      <button type="button" className="btn btn-sm btn-outline-primary" onClick={copy}><i className="bi bi-clipboard me-1" aria-hidden="true" />{copied ? 'Copied' : 'Copy for Word'}</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('html', 'html', 'text/html')}>HTML</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('latex', 'tex', 'application/x-tex')}>LaTeX</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('csv', 'csv', 'text/csv')}>CSV</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('markdown', 'md', 'text/markdown')}>Markdown</button>
    </div>
  );
}

function Field({ id, label, children, col = 'col-6' }: { id: string; label: string; children: ReactNode; col?: string }) {
  return (
    <div className={col}>
      <label className="form-label small mb-1" htmlFor={id}>{label}</label>
      {children}
    </div>
  );
}

function Checks({ idPrefix, options, chosen, onChange, labels }: { idPrefix: string; options: string[]; chosen: string[]; onChange: (v: string[]) => void; labels?: Record<string, string> }) {
  return (
    <div className="d-flex flex-wrap column-gap-3">
      {options.map((o) => (
        <div key={o} className="form-check mb-0">
          <input className="form-check-input" type="checkbox" id={`${idPrefix}-${o}`} checked={chosen.includes(o)} onChange={(e) => onChange(e.target.checked ? options.filter((x) => x === o || chosen.includes(x)) : chosen.filter((x) => x !== o))} />
          <label className="form-check-label small" htmlFor={`${idPrefix}-${o}`}>{labels?.[o] ?? o}</label>
        </div>
      ))}
    </div>
  );
}

function ListField({ id, label, value, onChange }: { id: string; label: string; value: number[]; onChange: (v: number[]) => void }) {
  const [text, setText] = useState(value.join(', '));
  useEffect(() => setText(value.join(', ')), [value]);
  const parsed = text.split(',').map((t) => t.trim()).filter(Boolean).map(Number);
  const valid = parsed.length > 0 && parsed.every((n) => Number.isFinite(n) && n >= 0);
  return (
    <Field id={id} label={label} col="col-12">
      <input id={id} className={`form-control form-control-sm ${valid ? '' : 'is-invalid'}`} value={text} onChange={(e) => setText(e.target.value)} onBlur={() => valid && onChange(parsed)} />
      <div className="form-text">Hours after the origin, separated by commas.</div>
    </Field>
  );
}

function DesignCard({ spec, setSpec, names, numeric }: { spec: LandmarkSpec; setSpec: (s: LandmarkSpec) => void; names: string[]; numeric: string[] }) {
  const used = [spec.patient, spec.time, spec.event.column];
  const candidates = names.filter((n) => !used.includes(n));
  return (
    <div className="card">
      <div className="card-header"><h2 className="h6 mb-0"><i className="bi bi-signpost-2 me-2" aria-hidden="true" />Landmark design</h2></div>
      <div className="card-body">
        <p className="small text-body-secondary">One row per observation. Found by column name; check each one.</p>
        <div className="row g-2 mb-2">
          <Field id="lm-patient" label="Patient">
            <select id="lm-patient" className="form-select form-select-sm" value={spec.patient} onChange={(e) => setSpec({ ...spec, patient: e.target.value })}>
              {names.map((n) => <option key={n} value={n}>{n}</option>)}
            </select>
          </Field>
          <Field id="lm-time" label="Time">
            <select id="lm-time" className="form-select form-select-sm" value={spec.time} onChange={(e) => setSpec({ ...spec, time: e.target.value })}>
              {names.map((n) => <option key={n} value={n}>{n}</option>)}
            </select>
          </Field>
          <Field id="lm-unit" label="Numeric time unit">
            <select id="lm-unit" className="form-select form-select-sm" value={spec.time_unit} onChange={(e) => setSpec({ ...spec, time_unit: e.target.value as LandmarkSpec['time_unit'] })}>
              <option value="minutes">Minutes</option>
              <option value="hours">Hours</option>
              <option value="days">Days</option>
            </select>
          </Field>
          <Field id="lm-origin" label="Hours count from">
            <select id="lm-origin" className="form-select form-select-sm" value={spec.time_origin} onChange={(e) => setSpec({ ...spec, time_origin: e.target.value as LandmarkSpec['time_origin'] })}>
              <option value="as_recorded">Zero (as recorded)</option>
              <option value="first_observation">First observation</option>
            </select>
          </Field>
          <Field id="lm-event" label="Event column">
            <select id="lm-event" className="form-select form-select-sm" value={spec.event.column} onChange={(e) => setSpec({ ...spec, event: { ...spec.event, column: e.target.value } })}>
              {names.map((n) => <option key={n} value={n}>{n}</option>)}
            </select>
          </Field>
          <Field id="lm-event-kind" label="It holds">
            <select id="lm-event-kind" className="form-select form-select-sm" value={spec.event.kind} onChange={(e) => setSpec({ ...spec, event: { kind: e.target.value as 'indicator' | 'time', column: spec.event.column } })}>
              <option value="indicator">A 0/1 flag per row</option>
              <option value="time">The event time</option>
            </select>
          </Field>
        </div>
        <hr className="my-2" />
        <div className="row g-2 mb-2">
          <ListField id="lm-landmarks" label="Landmarks (h)" value={spec.landmarks} onChange={(v) => setSpec({ ...spec, landmarks: v })} />
          <Field id="lm-horizon" label="Horizon (h)">
            <input id="lm-horizon" type="number" min={1} className="form-control form-control-sm" value={spec.horizon_hours} onChange={(e) => Number(e.target.value) > 0 && setSpec({ ...spec, horizon_hours: Number(e.target.value) })} />
          </Field>
          <Field id="lm-lookback" label="Look back (h; blank = all)">
            <input id="lm-lookback" type="number" min={1} className="form-control form-control-sm" value={spec.lookback_hours ?? ''} onChange={(e) => setSpec({ ...spec, lookback_hours: e.target.value === '' || Number(e.target.value) <= 0 ? null : Number(e.target.value) })} />
          </Field>
          <Field id="lm-censor" label="Left during the horizon" col="col-12">
            <select id="lm-censor" className="form-select form-select-sm" value={spec.censoring} onChange={(e) => setSpec({ ...spec, censoring: e.target.value as LandmarkSpec['censoring'] })}>
              <option value="exclude">Exclude (outcome unknown)</option>
              <option value="negative">Count as no event (e.g. discharged alive)</option>
            </select>
          </Field>
        </div>
        <div className="small fw-semibold mb-1">Time-varying predictors</div>
        <Checks idPrefix="lm-pred" options={candidates.filter((n) => numeric.includes(n))} chosen={spec.predictors} onChange={(v) => setSpec({ ...spec, predictors: v, baseline: spec.baseline.filter((b) => !v.includes(b)) })} />
        <div className="small fw-semibold mt-2 mb-1">Baseline (patient-level) columns</div>
        <Checks idPrefix="lm-base" options={candidates} chosen={spec.baseline} onChange={(v) => setSpec({ ...spec, baseline: v, predictors: spec.predictors.filter((p) => !v.includes(p)) })} />
        <div className="small fw-semibold mt-2 mb-1">Summaries of each predictor</div>
        <Checks idPrefix="lm-sum" options={Object.keys(SUMMARY_LABEL)} labels={SUMMARY_LABEL} chosen={spec.summaries} onChange={(v) => setSpec({ ...spec, summaries: v as LandmarkSummaryKind[] })} />
        <hr className="my-2" />
        <div className="row g-2">
          <Field id="lm-tf" label="Patients held out">
            <input id="lm-tf" type="number" step={0.05} min={0.05} max={0.5} className="form-control form-control-sm" value={spec.test_fraction} onChange={(e) => setSpec({ ...spec, test_fraction: Number(e.target.value) })} />
          </Field>
          <Field id="lm-seed" label="Seed">
            <input id="lm-seed" type="number" className="form-control form-control-sm" value={spec.seed} onChange={(e) => setSpec({ ...spec, seed: Math.max(0, Math.floor(Number(e.target.value))) })} />
          </Field>
        </div>
      </div>
    </div>
  );
}

function AuditTable({ report }: { report: LandmarkReport }) {
  const a = report.result.audit;
  const s = report.result.split;
  const check = (ok: boolean) => ok
    ? <span className="badge text-bg-success"><i className="bi bi-check-lg me-1" aria-hidden="true" />pass</span>
    : <span className="badge text-bg-danger"><i className="bi bi-x-lg me-1" aria-hidden="true" />fail</span>;
  const rows: [string, ReactNode, ReactNode][] = [
    ['Rows using a value recorded after the landmark', a.rows_using_future_values, check(a.rows_using_future_values === 0)],
    ['Rows with the outcome at or before the landmark', a.rows_with_outcome_before_landmark, check(a.rows_with_outcome_before_landmark === 0)],
    ['Patients in both training and test', a.patients_in_both_partitions, check(a.patients_in_both_partitions === 0)],
    ['Latest value used, hours after its landmark', fmt(a.latest_used_minus_landmark, 2), check(a.latest_used_minus_landmark <= 0)],
    ['Observations summarised', a.observations_used, null],
    ['Observations after the landmark, ignored', a.observations_after_landmark, null],
    ['Observations before the look-back window, ignored', a.observations_before_lookback, null],
    ['Training: rows, patients, events', `${s.train_rows}, ${s.train_patients}, ${s.train_events}`, null],
    ['Test: rows, patients, events', `${s.test_rows}, ${s.test_patients}, ${s.test_events}`, null],
  ];
  return (
    <div className="table-responsive">
      <table className="table table-sm small mb-0 stat-figure">
        <thead><tr><th scope="col">Check</th><th scope="col">Value</th><th scope="col">Result</th></tr></thead>
        <tbody>{rows.map(([k, v, c]) => <tr key={k}><td>{k}</td><td>{v}</td><td>{c}</td></tr>)}</tbody>
      </table>
    </div>
  );
}

function LandmarkPanel() {
  const { dataset, inspection, engineState, loadData } = useStore();
  const navigate = useNavigate();
  const [spec, setSpec] = useState<LandmarkSpec | null>(null);
  const [view, setView] = useState<'results' | 'trace'>('results');
  const names = useMemo(() => inspection?.profile.column_profiles.map((c) => c.name) ?? [], [inspection]);
  const numeric = useMemo(() => inspection?.profile.column_profiles.filter((c) => c.kind === 'numeric').map((c) => c.name) ?? [], [inspection]);
  useEffect(() => setSpec(dataset ? engine.suggestLandmark(dataset.data) : null), [dataset]);
  const { out, error } = useMemo(() => {
    if (!dataset || !spec || engineState !== 'ready') return { out: null, error: null };
    try {
      return { out: engine.buildLandmarks(dataset.data, spec), error: null };
    } catch (e) {
      return { out: null, error: e instanceof Error ? e.message : String(e) };
    }
  }, [dataset, spec, engineState]);
  if (!dataset) return null;
  if (!spec) {
    return (
      <EmptyState icon="bi-table" title="No patient, time and event columns found">
        A landmark dataset needs repeated rows per patient with a time and an event flag (or event time). Load the synthetic inpatient courses to see one.
      </EmptyState>
    );
  }
  const report = out?.report;
  const res = report?.result;
  const events = res?.landmarks.reduce((a, l) => a + l.events, 0) ?? 0;
  const missingItems = (res?.missing ?? []).filter((m) => m.missing > 0).sort((a, b) => b.fraction - a.fraction).slice(0, 10).map((m) => ({ name: m.column, value: Math.round(100 * m.fraction) }));
  const modelIt = () => {
    if (!out || !report) return;
    loadData(`landmark_dataset_${shortHash(report.report_id)}.csv`, { kind: 'csv', text: out.dataset_csv });
    navigate('/app/experiment');
  };
  return (
    <div className="row g-3">
      <div className="col-xl-3">
        <DesignCard spec={spec} setSpec={setSpec} names={names} numeric={numeric} />
      </div>
      <div className="col-xl-9 min-w-0">
        {error && <div className="alert alert-danger small">{error}</div>}
        {report && res && out && (
          <>
            <div className="d-flex flex-wrap gap-2 mb-3">
              <button type="button" className="btn btn-primary" onClick={modelIt} title="Open the landmark dataset in Experiment Design; the split keeps each patient's rows together"><i className="bi bi-sliders me-1" aria-hidden="true" />Model this dataset</button>
              <Link to="/app/timeline" className="btn btn-outline-primary"><i className="bi bi-person-lines-fill me-1" aria-hidden="true" />Patient timeline</Link>
              <button type="button" className="btn btn-outline-secondary" onClick={() => download(`landmark_dataset_${shortHash(report.report_id)}.csv`, out.dataset_csv, 'text/csv')}><i className="bi bi-table me-1" aria-hidden="true" />Dataset CSV</button>
              <button type="button" className="btn btn-outline-secondary" onClick={() => download(`landmark_${shortHash(report.report_id)}.md`, engine.landmarkMarkdown(report), 'text/markdown')}><i className="bi bi-markdown me-1" aria-hidden="true" />Report</button>
              <button type="button" className="btn btn-outline-secondary" onClick={() => download('landmark_spec.json', JSON.stringify(spec, null, 2))} title="Build the same dataset with: rustclinica landmark-data data.csv landmark_spec.json"><i className="bi bi-filetype-json me-1" aria-hidden="true" />Spec</button>
            </div>
            {res.notes.map((n) => <div key={n} className="alert alert-light border small py-2"><i className="bi bi-info-circle me-1" aria-hidden="true" />{n}</div>)}
            <div className="row g-3 mb-3">
              <div className="col-6 col-lg-3"><Stat label="Landmark rows" value={res.rows} hint={`${res.patients} patients at ${res.landmarks.map((l) => hrs(l.landmark_hours)).join(', ')} h`} icon="bi-signpost-2" /></div>
              <div className="col-6 col-lg-3"><Stat label={`Events within ${hrs(res.spec.horizon_hours)} h`} value={events} hint={res.rows ? `${((100 * events) / res.rows).toFixed(1)}% of rows` : undefined} icon="bi-exclamation-diamond" /></div>
              <div className="col-6 col-lg-3"><Stat label="Leakage audit" value={res.audit.passed ? 'Passed' : 'Failed'} hint={`${res.audit.observations_after_landmark} later values ignored`} icon={res.audit.passed ? 'bi-shield-check' : 'bi-shield-x'} accent={res.audit.passed ? 'var(--viz-good)' : 'var(--viz-critical)'} /></div>
              <div className="col-6 col-lg-3"><Stat label="Report" value={<code className="fs-6">{shortHash(report.report_id)}</code>} hint={<>dataset {shortHash(report.landmark_csv_sha256)}</>} icon="bi-fingerprint" /></div>
            </div>
            <div className="btn-group mb-3" role="group" aria-label="Show">
              <button type="button" className={`btn btn-sm ${view === 'results' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setView('results')} aria-pressed={view === 'results'}><i className="bi bi-clipboard-data me-1" aria-hidden="true" />Results</button>
              <button type="button" className={`btn btn-sm ${view === 'trace' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setView('trace')} aria-pressed={view === 'trace'}><i className="bi bi-eye me-1" aria-hidden="true" />GlassBox trace</button>
            </div>
            {view === 'trace' ? (
              <>
                <p className="small text-body-secondary">Each step with its parameters and the Rust source that computed it. Also in <Link to="/app/glassbox">GlassBox</Link>.</p>
                <TraceView key={report.report_id} steps={report.trace.steps} />
              </>
            ) : (
              <div className="d-grid gap-3" style={{ gridTemplateColumns: "minmax(0, 1fr)" }}>
                <section className="card" aria-labelledby="lm-at-risk">
                  <div className="card-header"><h2 className="h6 mb-0" id="lm-at-risk"><i className="bi bi-people me-2 text-primary" aria-hidden="true" />Patients at each landmark</h2></div>
                  <div className="card-body">
                    <ExportButtons get={(f) => engine.landmarkTableExport(report, 'landmarks', f)} name="landmark_table" />
                    <div className="row g-3">
                      <div className="col-xxl-6">
                        <Figure title="Outcome of the patients at risk" filename={`landmark_outcomes_${shortHash(report.report_id)}`} caption={`Patients still at risk at each landmark (no event yet, still observed), by what happened in the next ${hrs(res.spec.horizon_hours)} hours. ${res.spec.censoring === 'exclude' ? 'Those who left during the horizon are excluded from the dataset.' : 'Those who left during the horizon count as no event.'}`}>
                          <StackedProportions rows={res.landmarks.map((l) => ({ name: `${hrs(l.landmark_hours)} h`, counts: res.spec.censoring === 'exclude' ? [l.events, l.negatives, l.censored] : [l.events, l.negatives - l.censored, l.censored] }))} levels={['Event', 'No event', 'Left']} label="Outcome of the patients at risk at each landmark" legendTitle="Outcome" />
                        </Figure>
                      </div>
                      <div className="col-xxl-6 min-w-0">
                        <div className="table-responsive">
                          <table className="table table-sm small mb-0 stat-figure">
                            <thead><tr><th scope="col">Landmark</th><th scope="col">Rows</th><th scope="col">Events</th><th scope="col">Rate</th><th scope="col">Left</th><th scope="col">Event before</th><th scope="col">Not observed</th></tr></thead>
                            <tbody>
                              {res.landmarks.map((l) => (
                                <tr key={l.landmark_hours}><td>{hrs(l.landmark_hours)} h</td><td>{l.rows}</td><td>{l.events}</td><td>{l.prevalence === null || l.prevalence === undefined ? '—' : `${(100 * l.prevalence).toFixed(1)}%`}</td><td>{l.censored}</td><td>{l.event_before}</td><td>{l.left_before}</td></tr>
                              ))}
                            </tbody>
                          </table>
                        </div>
                        <p className="small text-body-secondary mt-2 mb-0">A patient contributes a row at every landmark they reach event-free and still observed. "Event before" and "Not observed" patients are not at risk and give no row.</p>
                      </div>
                    </div>
                  </div>
                </section>
                <section className="card" aria-labelledby="lm-audit">
                  <div className="card-header"><h2 className="h6 mb-0" id="lm-audit"><i className="bi bi-shield-check me-2 text-primary" aria-hidden="true" />Leakage audit and patient-grouped split</h2></div>
                  <div className="card-body">
                    <ExportButtons get={(f) => engine.landmarkTableExport(report, 'audit', f)} name="leakage_audit" />
                    <AuditTable report={report} />
                    <p className="small text-body-secondary mt-2 mb-0">Each row is checked as it is built. The split assigns whole patients ({Math.round(100 * res.spec.test_fraction)}% held out, stratified by whether a patient ever has the event); <strong>Model this dataset</strong> keeps the same grouping in training and cross-validation.</p>
                  </div>
                </section>
                <div className="row g-3">
                  {missingItems.length > 0 && (
                    <div className="col-lg-6">
                      <section className="card h-100" aria-labelledby="lm-missing">
                        <div className="card-header"><h2 className="h6 mb-0" id="lm-missing"><i className="bi bi-question-square me-2 text-primary" aria-hidden="true" />Features with missing values</h2></div>
                        <div className="card-body">
                          <Figure title="Missing feature values" filename={`landmark_missing_${shortHash(report.report_id)}`} caption="Share of landmark rows without a value (no measurement in the window, or a slope from fewer than two times). The model pipeline imputes them from training rows and can add missingness indicators.">
                            <HBarChart items={missingItems} label="Share of landmark rows missing each feature" valueLabel="% of rows" />
                          </Figure>
                        </div>
                      </section>
                    </div>
                  )}
                  <div className={missingItems.length > 0 ? 'col-lg-6 min-w-0' : 'col-12'}>
                    <section className="card h-100" aria-labelledby="lm-preview">
                      <div className="card-header"><h2 className="h6 mb-0" id="lm-preview"><i className="bi bi-table me-2 text-primary" aria-hidden="true" />First rows</h2></div>
                      <div className="card-body">
                        <div className="table-responsive" style={{ maxHeight: 340 }}>
                          <table className="table table-sm small mb-0 text-nowrap">
                            <thead className="sticky-top bg-body"><tr>{res.columns.map((c) => <th scope="col" key={c}>{c}</th>)}</tr></thead>
                            <tbody>
                              {res.preview.map((r, i) => (
                                <tr key={i}>
                                  {r.map((v, j) => (
                                    <td key={j}>
                                      {v === '' ? '—' : j === 0 ? <Link to={`/app/timeline?patient=${encodeURIComponent(v)}`}>{v}</Link> : v}
                                    </td>
                                  ))}
                                </tr>
                              ))}
                            </tbody>
                          </table>
                        </div>
                        <p className="small text-body-secondary mt-2 mb-0">{res.columns.length} columns: the patient, the landmark, {res.spec.baseline.length} baseline, {res.feature_columns.length} features, the outcome <code>{res.outcome_column}</code> and the split.</p>
                      </div>
                    </section>
                  </div>
                </div>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function MixedCard({ spec, setSpec, names, numeric }: { spec: MixedSpec; setSpec: (s: MixedSpec) => void; names: string[]; numeric: string[] }) {
  const candidates = names.filter((n) => n !== spec.outcome && n !== spec.group);
  return (
    <div className="card">
      <div className="card-header"><h2 className="h6 mb-0"><i className="bi bi-diagram-3 me-2" aria-hidden="true" />Model</h2></div>
      <div className="card-body">
        <p className="small text-body-secondary">One row per measurement. A suggestion from the column names; check it.</p>
        <div className="row g-2 mb-2">
          <Field id="mx-outcome" label="Outcome (numeric)">
            <select id="mx-outcome" className="form-select form-select-sm" value={spec.outcome} onChange={(e) => setSpec({ ...spec, outcome: e.target.value, fixed: spec.fixed.filter((f) => f !== e.target.value), random_slope: spec.random_slope === e.target.value ? null : spec.random_slope })}>
              {numeric.map((n) => <option key={n} value={n}>{n}</option>)}
            </select>
          </Field>
          <Field id="mx-group" label="Group (patient)">
            <select id="mx-group" className="form-select form-select-sm" value={spec.group} onChange={(e) => setSpec({ ...spec, group: e.target.value, fixed: spec.fixed.filter((f) => f !== e.target.value) })}>
              {names.map((n) => <option key={n} value={n}>{n}</option>)}
            </select>
          </Field>
          <Field id="mx-slope" label="Random slope on">
            <select id="mx-slope" className="form-select form-select-sm" value={spec.random_slope ?? ''} onChange={(e) => setSpec({ ...spec, random_slope: e.target.value || null, fixed: e.target.value && !spec.fixed.includes(e.target.value) ? [...spec.fixed, e.target.value] : spec.fixed })}>
              <option value="">None (random intercept)</option>
              {candidates.filter((n) => numeric.includes(n)).map((n) => <option key={n} value={n}>{n}</option>)}
            </select>
          </Field>
          <Field id="mx-method" label="Estimation">
            <select id="mx-method" className="form-select form-select-sm" value={spec.method} onChange={(e) => setSpec({ ...spec, method: e.target.value as MixedSpec['method'] })}>
              <option value="reml">REML</option>
              <option value="ml">ML (to compare fixed effects)</option>
            </select>
          </Field>
        </div>
        <div className="small fw-semibold mb-1">Fixed effects</div>
        <Checks idPrefix="mx-fixed" options={candidates} chosen={spec.fixed} onChange={(v) => setSpec({ ...spec, fixed: v, random_slope: spec.random_slope && !v.includes(spec.random_slope) ? null : spec.random_slope })} />
        <p className="small text-body-secondary mt-2 mb-0">Text columns are dummy-coded against their first level. Use only columns that describe the patient or the time of measurement, not ones affected by the outcome.</p>
      </div>
    </div>
  );
}

function MixedPanel() {
  const { dataset, inspection, engineState } = useStore();
  const [spec, setSpec] = useState<MixedSpec | null>(null);
  const [view, setView] = useState<'results' | 'trace'>('results');
  const [effect, setEffect] = useState<'intercept' | 'slope'>('intercept');
  const names = useMemo(() => inspection?.profile.column_profiles.map((c) => c.name) ?? [], [inspection]);
  const numeric = useMemo(() => inspection?.profile.column_profiles.filter((c) => c.kind === 'numeric').map((c) => c.name) ?? [], [inspection]);
  useEffect(() => setSpec(dataset ? engine.suggestMixed(dataset.data) : null), [dataset]);
  const { report, error } = useMemo((): { report: MixedReport | null; error: string | null } => {
    if (!dataset || !spec || engineState !== 'ready') return { report: null, error: null };
    try {
      return { report: engine.analyzeMixed(dataset.data, spec), error: null };
    } catch (e) {
      return { report: null, error: e instanceof Error ? e.message : String(e) };
    }
  }, [dataset, spec, engineState]);
  const res = report?.result;
  const trajectories: GroupTrajectory[] = useMemo(() => {
    if (!res?.plot_x) return [];
    const by = new Map<string, GroupTrajectory>();
    for (const r of res.rows) {
      if (r.x === null || r.x === undefined) continue;
      const g = by.get(r.group) ?? { name: r.group, observed: [], fitted: [] };
      g.observed.push([r.x, r.y]);
      g.fitted.push([r.x, r.fitted]);
      by.set(r.group, g);
    }
    return [...by.values()].map((g) => ({ ...g, fitted: [...g.fitted].sort((a, b) => a[0] - b[0]) }));
  }, [res]);
  if (!dataset) return null;
  if (!spec) {
    return (
      <EmptyState icon="bi-table" title="No group and outcome columns found">
        A mixed model needs repeated rows per patient (a patient column) and a numeric outcome. Load the synthetic inpatient courses to see one.
      </EmptyState>
    );
  }
  const slope = !!res?.spec.random_slope;
  const which = slope ? effect : 'intercept';
  return (
    <div className="row g-3">
      <div className="col-xl-3">
        <MixedCard spec={spec} setSpec={setSpec} names={names} numeric={numeric} />
      </div>
      <div className="col-xl-9 min-w-0">
        {error && <div className="alert alert-danger small">{error}</div>}
        {report && res && (
          <>
            <div className="d-flex flex-wrap gap-2 mb-3">
              <button type="button" className="btn btn-outline-secondary" onClick={() => download(`mixed_model_${shortHash(report.report_id)}.md`, engine.mixedMarkdown(report), 'text/markdown')}><i className="bi bi-markdown me-1" aria-hidden="true" />Report</button>
              <button type="button" className="btn btn-outline-secondary" onClick={() => download('mixed_spec.json', JSON.stringify(spec, null, 2))} title="Fit the same model with: rustclinica mixed data.csv mixed_spec.json"><i className="bi bi-filetype-json me-1" aria-hidden="true" />Spec</button>
            </div>
            {res.notes.map((n) => <div key={n} className="alert alert-light border small py-2"><i className="bi bi-info-circle me-1" aria-hidden="true" />{n}</div>)}
            {!res.converged && <div className="alert alert-warning small py-2">The optimiser did not converge; treat the estimates with caution.</div>}
            <div className="row g-3 mb-3">
              <div className="col-6 col-lg-3"><Stat label="Observations" value={res.n_obs} hint={`${res.excluded_rows} incomplete rows left out`} icon="bi-collection" /></div>
              <div className="col-6 col-lg-3"><Stat label={`Groups (${res.spec.group})`} value={res.n_groups} hint={`${res.group_size[0]} to ${res.group_size[2]} rows each (mean ${res.group_size[1].toFixed(1)})`} icon="bi-people" /></div>
              <div className="col-6 col-lg-3">
                {res.icc !== null && res.icc !== undefined
                  ? <Stat label="Intraclass correlation" value={res.icc.toFixed(3)} hint="Share of variance between groups" icon="bi-pie-chart" />
                  : <Stat label="Intercept–slope correlation" value={res.re_correlation === null || res.re_correlation === undefined ? '—' : res.re_correlation.toFixed(2)} hint="Between groups" icon="bi-arrow-left-right" />}
              </div>
              <div className="col-6 col-lg-3"><Stat label="Report" value={<code className="fs-6">{shortHash(report.report_id)}</code>} hint={<>results {shortHash(report.results_sha256)}</>} icon="bi-fingerprint" /></div>
            </div>
            <div className="btn-group mb-3" role="group" aria-label="Show">
              <button type="button" className={`btn btn-sm ${view === 'results' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setView('results')} aria-pressed={view === 'results'}><i className="bi bi-clipboard-data me-1" aria-hidden="true" />Results</button>
              <button type="button" className={`btn btn-sm ${view === 'trace' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setView('trace')} aria-pressed={view === 'trace'}><i className="bi bi-eye me-1" aria-hidden="true" />GlassBox trace</button>
            </div>
            {view === 'trace' ? (
              <TraceView key={report.report_id} steps={report.trace.steps} />
            ) : (
              <div className="d-grid gap-3" style={{ gridTemplateColumns: "minmax(0, 1fr)" }}>
                <section className="card" aria-labelledby="mx-fixed-h">
                  <div className="card-header"><h2 className="h6 mb-0" id="mx-fixed-h"><i className="bi bi-list-columns-reverse me-2 text-primary" aria-hidden="true" />Fixed effects and variance components</h2></div>
                  <div className="card-body">
                    <ExportButtons get={(f) => engine.mixedTableExport(report, f)} name="mixed_model" />
                    <div className="row g-3">
                      <div className="col-xxl-6 min-w-0">
                        <div className="table-responsive">
                          <table className="table table-sm small mb-2 stat-figure">
                            <thead><tr><th scope="col">Term</th><th scope="col">Estimate (95% CI)</th><th scope="col">SE</th><th scope="col">p</th></tr></thead>
                            <tbody>
                              {res.fixed.map((f) => (
                                <tr key={f.name}><td>{f.name}</td><td>{fmt(f.estimate, 4)} ({fmt(f.ci_low, 4)} to {fmt(f.ci_high, 4)})</td><td>{fmt(f.se, 4)}</td><td>{f.p < 0.001 ? '<0.001' : f.p.toFixed(3)}</td></tr>
                              ))}
                            </tbody>
                          </table>
                          <table className="table table-sm small mb-0 stat-figure">
                            <thead><tr><th scope="col">Variance component</th><th scope="col">Variance</th><th scope="col">SD</th></tr></thead>
                            <tbody>
                              {res.variance_components.map((v) => <tr key={v.name}><td>{v.name === 'Residual' ? 'Residual' : `${v.name} (${res.spec.group})`}</td><td>{fmt(v.variance, 4)}</td><td>{fmt(v.sd, 4)}</td></tr>)}
                            </tbody>
                          </table>
                        </div>
                        <p className="small text-body-secondary mt-2 mb-0">{res.spec.method === 'reml' ? 'REML' : 'ML'} log-likelihood {res.loglik.toFixed(2)}, AIC {res.aic.toFixed(1)}, BIC {res.bic.toFixed(1)}. Wald z tests; errors are model-based.</p>
                      </div>
                      <div className="col-xxl-6">
                        <Figure title={`Fixed effects on ${res.spec.outcome}`} filename={`mixed_fixed_${shortHash(report.report_id)}`} caption={`Change in ${res.spec.outcome} per unit of each term, with 95% Wald intervals. The intercept is not shown. Terms are in their own units.`}>
                          <CoefficientForest rows={res.fixed.filter((f) => f.term !== '(Intercept)').map((f) => ({ name: f.name, value: f.estimate, lower: f.ci_low, upper: f.ci_high, p: f.p }))} ratio={false} label={`Fixed effects on ${res.spec.outcome} with 95% intervals`} metric="Estimate" />
                        </Figure>
                      </div>
                    </div>
                  </div>
                </section>
                <section className="card" aria-labelledby="mx-groups-h">
                  <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                    <h2 className="h6 mb-0" id="mx-groups-h"><i className="bi bi-bar-chart-line me-2 text-primary" aria-hidden="true" />Each patient's own effect</h2>
                    {slope && (
                      <div className="btn-group btn-group-sm" role="group" aria-label="Random effect">
                        <button type="button" className={`btn ${which === 'intercept' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setEffect('intercept')} aria-pressed={which === 'intercept'}>Intercept</button>
                        <button type="button" className={`btn ${which === 'slope' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setEffect('slope')} aria-pressed={which === 'slope'}>Slope on {res.spec.random_slope}</button>
                      </div>
                    )}
                  </div>
                  <div className="card-body">
                    <Figure title={`Patient ${which === 'slope' ? `slopes on ${res.spec.random_slope}` : 'intercepts'}, ranked`} filename={`mixed_caterpillar_${which}_${shortHash(report.report_id)}`} caption="Each patient's predicted deviation from the average (best linear unbiased prediction) with a 95% interval from its conditional error. Predictions shrink toward zero, more so for patients with few measurements.">
                      <CaterpillarChart items={res.groups.map((g) => ({ name: g.group, value: which === 'slope' ? g.slope ?? 0 : g.intercept, se: which === 'slope' ? g.slope_se ?? 0 : g.intercept_se }))} yLabel={which === 'slope' ? `Slope deviation (${res.spec.outcome} per ${res.spec.random_slope})` : `Intercept deviation (${res.spec.outcome})`} label="Ranked patient random effects with 95% intervals" />
                    </Figure>
                  </div>
                </section>
                {trajectories.length > 0 && res.plot_x && (
                  <section className="card" aria-labelledby="mx-traj-h">
                    <div className="card-header"><h2 className="h6 mb-0" id="mx-traj-h"><i className="bi bi-graph-up me-2 text-primary" aria-hidden="true" />Observed and fitted courses</h2></div>
                    <div className="card-body">
                      <Figure title={`${res.spec.outcome} against ${res.plot_x}`} filename={`mixed_trajectories_${shortHash(report.report_id)}`} caption={`Measurements (hollow points) and the model's line for each of ${trajectories.length} patients spread across the data: fixed effects plus the patient's own ${slope ? 'intercept and slope' : 'intercept'}. Other fixed effects at the patient's values.`}>
                        <GroupTrajectoryChart groups={trajectories} xLabel={res.plot_x} yLabel={res.spec.outcome} label={`Observed and fitted ${res.spec.outcome} by ${res.plot_x} for selected patients`} />
                      </Figure>
                    </div>
                  </section>
                )}
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}

export default function Landmarks() {
  const { dataset, engineState, loadInpatientSample } = useStore();
  const [tab, setTab] = useState<'landmark' | 'mixed'>('landmark');
  const sampleLink = (
    <button type="button" className="btn btn-link btn-sm p-0 align-baseline" disabled={engineState !== 'ready'} onClick={loadInpatientSample}>synthetic inpatient courses</button>
  );
  if (!dataset) {
    return (
      <>
        <PageHeader icon="bi-signpost-2" title="Landmarks & Mixed Models" />
        <EmptyState icon="bi-signpost-2" title="Load repeated observations" to="/app/data" cta="Open Data Studio">
          Leakage-safe landmark datasets for prediction models, and linear mixed models for measurements repeated within patients, computed in Rust.
        </EmptyState>
        <p className="text-center small">Or start from the {sampleLink}: 300 inpatients observed for up to five days.</p>
      </>
    );
  }
  return (
    <>
      <PageHeader
        icon="bi-signpost-2"
        title="Landmarks & Mixed Models"
        subtitle={<>Repeated observations in <span className="fw-semibold">{dataset.name}</span>, computed in Rust</>}
      />
      <div className="alert alert-light border small py-2">
        <i className="bi bi-info-circle me-1" aria-hidden="true" />A landmark model answers "for a patient observed until now, what is the chance of the event in the next hours?". Use synthetic or properly authorised data only.
        {!dataset.name.startsWith('synthetic_inpatient') && <> Or try the {sampleLink}.</>}
      </div>
      <ul className="nav nav-tabs mb-3" role="tablist">
        <li className="nav-item" role="presentation">
          <button type="button" role="tab" className={`nav-link ${tab === 'landmark' ? 'active' : ''}`} aria-selected={tab === 'landmark'} onClick={() => setTab('landmark')}><i className="bi bi-signpost-2 me-1" aria-hidden="true" />Landmark dataset</button>
        </li>
        <li className="nav-item" role="presentation">
          <button type="button" role="tab" className={`nav-link ${tab === 'mixed' ? 'active' : ''}`} aria-selected={tab === 'mixed'} onClick={() => setTab('mixed')}><i className="bi bi-diagram-3 me-1" aria-hidden="true" />Mixed model</button>
        </li>
      </ul>
      {tab === 'landmark' ? <LandmarkPanel /> : <MixedPanel />}
    </>
  );
}
