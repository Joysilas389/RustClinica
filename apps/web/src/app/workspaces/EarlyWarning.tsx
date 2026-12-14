import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { HBarChart, ScoreBars, TraceChart } from '../../components/charts';
import { download, shortHash } from '../../lib/format';
import type { EwsReport, EwsSpec, PatientTrajectory, Risk, ScoredObservation, Vitals } from '../../lib/types';

// Early warning: NEWS2 and qSOFA on repeated observations, each patient's trajectory and a
// monitoring audit. Every number comes from crates/rustclinica-longitudinal via WebAssembly.

const RISK_LABEL: Record<Risk, string> = { low: 'Low', low_medium: 'Low-medium (red score)', medium: 'Medium', high: 'High' };
const RISK_CLASS: Record<Risk, string> = { low: 'text-bg-light border', low_medium: 'text-bg-warning', medium: 'text-bg-warning', high: 'text-bg-danger' };
const NEWS2_BANDS = [
  { name: 'high (7+)', from: 6.5, to: 21 },
  { name: 'medium (5–6)', from: 4.5, to: 6.5 },
];

function RiskBadge({ r }: { r?: Risk | null }) {
  if (!r) return <span className="badge text-bg-light border text-body-secondary">unknown</span>;
  return <span className={`badge ${RISK_CLASS[r]}`}>{RISK_LABEL[r]}</span>;
}

const hours = (v?: number | null) => (v === undefined || v === null ? '—' : `${v.toFixed(1)} h`);
const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '').slice(0, 50) || 'patient';

const FIELDS: [keyof EwsSpec, string][] = [
  ['respiratory_rate', 'Respiratory rate (/min)'],
  ['spo2', 'SpO2 (%)'],
  ['oxygen', 'Supplemental oxygen (yes/no or L/min)'],
  ['systolic_bp', 'Systolic BP (mmHg)'],
  ['pulse', 'Pulse (/min)'],
  ['consciousness', 'Consciousness (ACVPU or GCS)'],
  ['temperature', 'Temperature (°C)'],
  ['spo2_scale', 'SpO2 scale (1 or 2), optional'],
];

function ColumnSelect({ id, label, value, names, onChange, optional = true }: { id: string; label: string; value: string | null | undefined; names: string[]; onChange: (v: string | null) => void; optional?: boolean }) {
  return (
    <div className="mb-2">
      <label className="form-label small mb-1" htmlFor={id}>{label}</label>
      <select id={id} className="form-select form-select-sm" value={value ?? ''} onChange={(e) => onChange(e.target.value === '' ? null : e.target.value)}>
        {optional && <option value="">Not recorded</option>}
        {names.map((n) => <option key={n} value={n}>{n}</option>)}
      </select>
    </div>
  );
}

function MappingCard({ spec, setSpec, names }: { spec: EwsSpec; setSpec: (s: EwsSpec) => void; names: string[] }) {
  return (
    <div className="card">
      <div className="card-header"><h2 className="h6 mb-0"><i className="bi bi-diagram-2 me-2" aria-hidden="true" />Columns</h2></div>
      <div className="card-body">
        <p className="small text-body-secondary">One row per set of observations. Found by column name; check each one.</p>
        <ColumnSelect id="ews-patient" label="Patient" value={spec.patient} names={names} optional={false} onChange={(v) => v && setSpec({ ...spec, patient: v })} />
        <ColumnSelect id="ews-time" label="Time (date-time or number)" value={spec.time} names={names} optional={false} onChange={(v) => v && setSpec({ ...spec, time: v })} />
        <div className="mb-2">
          <label className="form-label small mb-1" htmlFor="ews-unit">Unit of a numeric time</label>
          <select id="ews-unit" className="form-select form-select-sm" value={spec.time_unit} onChange={(e) => setSpec({ ...spec, time_unit: e.target.value as EwsSpec['time_unit'] })}>
            <option value="minutes">Minutes</option>
            <option value="hours">Hours</option>
            <option value="days">Days</option>
          </select>
        </div>
        <hr className="my-2" />
        {FIELDS.map(([k, label]) => (
          <ColumnSelect key={k} id={`ews-${k}`} label={label} value={spec[k] as string | null | undefined} names={names} onChange={(v) => setSpec({ ...spec, [k]: v })} />
        ))}
        <hr className="my-2" />
        <div className="row g-2">
          <div className="col">
            <label className="form-label small mb-1" htmlFor="ews-low">Repeat at NEWS2 1–4 within (h)</label>
            <input id="ews-low" type="number" min={4} max={12} step={1} className="form-control form-control-sm" value={spec.low_risk_interval_hours} onChange={(e) => setSpec({ ...spec, low_risk_interval_hours: Number(e.target.value) || 6 })} />
          </div>
          <div className="col">
            <label className="form-label small mb-1" htmlFor="ews-win">Trend window (h)</label>
            <input id="ews-win" type="number" min={1} step={1} className="form-control form-control-sm" value={spec.trend_window_hours} onChange={(e) => setSpec({ ...spec, trend_window_hours: Number(e.target.value) || 24 })} />
          </div>
        </div>
        <p className="small text-body-secondary mt-2 mb-0">The RCP recommends observations at least 12-hourly at NEWS2 0, 4–6-hourly at 1–4, hourly at 5–6 or a red score, and continuous monitoring at 7 or more.</p>
      </div>
    </div>
  );
}

function TableButtons({ report, table, name }: { report: EwsReport; table: 'cohort' | 'patients'; name: string }) {
  const [copied, setCopied] = useState(false);
  const exp = (format: 'markdown' | 'html' | 'latex' | 'csv', ext: string, type: string) => download(`${name}.${ext}`, engine.ewsTableExport(report, table, format), type);
  const copy = async () => {
    const html = engine.ewsTableExport(report, table, 'html');
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'text/html': new Blob([html], { type: 'text/html' }), 'text/plain': new Blob([engine.ewsTableExport(report, table, 'csv')], { type: 'text/plain' }) })]);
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

const VITALS: { key: keyof Vitals; name: string; unit: string; bands: { name: string; from: number; to: number }[] }[] = [
  { key: 'respiratory_rate', name: 'Respiratory rate', unit: '/min', bands: [{ name: 'scores 2–3', from: 20.5, to: 80 }] },
  { key: 'spo2', name: 'SpO2', unit: '%', bands: [{ name: 'scale 1 scores 2–3', from: 40, to: 93.5 }] },
  { key: 'systolic_bp', name: 'Systolic BP', unit: 'mmHg', bands: [{ name: 'scores 2–3', from: 30, to: 100.5 }] },
  { key: 'pulse', name: 'Pulse', unit: '/min', bands: [{ name: 'scores 2–3', from: 110.5, to: 300 }] },
  { key: 'temperature', name: 'Temperature', unit: '°C', bands: [{ name: 'scores 2', from: 39.05, to: 45 }] },
];

function PatientView({ p, report }: { p: PatientTrajectory; report: EwsReport }) {
  const news = p.observations.filter((o) => o.news2.complete).map((o) => [o.hours, o.news2.total] as [number, number]);
  const partial = p.observations.filter((o) => !o.news2.complete).map((o) => [o.hours, o.news2.total] as [number, number]);
  const red = p.observations.filter((o) => o.news2.red_score).map((o) => [o.hours, o.news2.total] as [number, number]);
  const marks = [
    ...(p.first_medium_hours !== undefined ? [{ x: p.first_medium_hours, label: 'medium' }] : []),
    ...(p.first_high_hours !== undefined && p.first_high_hours !== p.first_medium_hours ? [{ x: p.first_high_hours, label: 'high' }] : []),
  ];
  const head: [string, ReactNode][] = [
    ['Observation sets', `${p.observations.length} over ${p.duration_hours.toFixed(1)} h`],
    ['Highest NEWS2', <>{p.max_news2} <RiskBadge r={p.max_risk} /></>],
    ['First medium / high', `${hours(p.first_medium_hours)} / ${hours(p.first_high_hours)}`],
    ['Positive qSOFA', hours(p.first_qsofa_hours)],
    ['Late repeats', `${p.late} of ${p.due}`],
  ];
  const csv = () => {
    const cols = ['time', 'hours', 'respiratory_rate', 'spo2', 'on_oxygen', 'systolic_bp', 'pulse', 'consciousness', 'temperature', 'news2', 'complete', 'red_score', 'risk', 'qsofa', 'due_within_hours', 'next_after_hours'];
    const v = (x: unknown) => (x === null || x === undefined ? '' : String(x));
    const rows = p.observations.map((o) => [o.time, o.hours.toFixed(2), v(o.vitals.respiratory_rate), v(o.vitals.spo2), v(o.vitals.on_oxygen), v(o.vitals.systolic_bp), v(o.vitals.pulse), v(o.vitals.consciousness), v(o.vitals.temperature), o.news2.total, o.news2.complete, o.news2.red_score, v(o.news2.risk), o.qsofa.score, v(o.due_within_hours), v(o.next_after_hours?.toFixed(2))].join(','));
    download(`ews_${slug(p.patient)}.csv`, [cols.join(','), ...rows].join('\n'), 'text/csv');
  };
  return (
    <section className="card" aria-labelledby="ews-patient-title">
      <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
        <h2 className="h6 mb-0" id="ews-patient-title"><i className="bi bi-person-lines-fill me-2 text-primary" aria-hidden="true" />Patient {p.patient}</h2>
        <div className="d-flex flex-wrap gap-2">
          <Link to={`/app/timeline?patient=${encodeURIComponent(p.patient)}`} className="btn btn-sm btn-outline-primary"><i className="bi bi-person-lines-fill me-1" aria-hidden="true" />View timeline</Link>
          <button type="button" className="btn btn-sm btn-light border" onClick={csv}><i className="bi bi-filetype-csv me-1" aria-hidden="true" />Scored observations (CSV)</button>
        </div>
      </div>
      <div className="card-body">
        <div className="result-headline mb-3">
          {head.map(([k, v]) => (
            <div key={k}><div className="k text-truncate" title={k}>{k}</div><div className="v">{v}</div></div>
          ))}
        </div>
        <div className="mb-3">
          <Figure title={`NEWS2 over time: patient ${p.patient}`} filename={`news2_${slug(p.patient)}_${shortHash(report.report_id)}`} caption={`Aggregate NEWS2 at each set of observations, from the first (0 h). Shaded: medium (5–6) and high (7+) bands; open circles: a single parameter scoring 3; gray: incomplete sets (missing parameters not scored). Dashed lines: first medium and high scores.`}>
            <TraceChart series={[{ name: 'NEWS2', points: news }, ...(partial.length ? [{ name: 'Incomplete', points: partial, tone: 'muted' as const, dots: true }] : [])]} markers={red} xLabel="Hours since first observation" yLabel="NEWS2" label={`NEWS2 over time for patient ${p.patient}`} yRange={[0, Math.max(10, p.max_news2 + 1)]} yBands={NEWS2_BANDS} vlines={marks} digits={2} />
          </Figure>
        </div>
        <div className="row g-3 mb-3">
          {VITALS.map((v) => {
            const pts = p.observations.filter((o) => o.vitals[v.key] !== null).map((o) => [o.hours, o.vitals[v.key] as number] as [number, number]);
            const t = p.trends.find((x) => x.name.toLowerCase() === v.name.toLowerCase() || (v.key === 'spo2' && x.name === 'SpO2'));
            if (pts.length === 0) return null;
            return (
              <div className="col-lg-6" key={v.key}>
                <Figure title={`${v.name}: patient ${p.patient}`} filename={`${v.key}_${slug(p.patient)}`} caption={`${v.name} (${v.unit}). Shaded: values scoring 2 or more on NEWS2.${t?.recent_slope_per_hour !== undefined ? ` Trend over the last ${report.spec.trend_window_hours} h: ${(24 * t.recent_slope_per_hour).toFixed(1)} ${v.unit} per day.` : ''}`}>
                  <TraceChart series={[{ name: v.name, points: pts }]} xLabel="Hours since first observation" yLabel={`${v.name} (${v.unit})`} label={`${v.name} over time for patient ${p.patient}`} yBands={v.bands} height={210} digits={3} />
                </Figure>
              </div>
            );
          })}
        </div>
        <ObservationTable obs={p.observations} />
      </div>
    </section>
  );
}

function ObservationTable({ obs }: { obs: ScoredObservation[] }) {
  const v = (x: number | null | undefined, d = 0) => (x === null || x === undefined ? '—' : x.toFixed(d));
  return (
    <div className="table-responsive" style={{ maxHeight: 420 }}>
      <table className="table table-sm small mb-0 stat-figure">
        <thead className="sticky-top bg-body"><tr><th scope="col">Time</th><th scope="col">RR</th><th scope="col">SpO2</th><th scope="col">O2</th><th scope="col">SBP</th><th scope="col">Pulse</th><th scope="col">ACVPU</th><th scope="col">Temp</th><th scope="col">NEWS2</th><th scope="col">qSOFA</th><th scope="col">Next</th></tr></thead>
        <tbody>
          {obs.map((o) => {
            const late = o.due_within_hours !== undefined && o.next_after_hours !== undefined && o.next_after_hours > o.due_within_hours + 1e-9;
            return (
              <tr key={o.row}>
                <td className="text-nowrap">{o.time || `${o.hours.toFixed(1)} h`}</td>
                <td>{v(o.vitals.respiratory_rate)}</td>
                <td>{v(o.vitals.spo2)}{o.news2.scale === 'scale2' && <span className="text-body-secondary"> (s2)</span>}</td>
                <td>{o.vitals.on_oxygen === null ? '—' : o.vitals.on_oxygen ? 'O2' : 'air'}</td>
                <td>{v(o.vitals.systolic_bp)}</td>
                <td>{v(o.vitals.pulse)}</td>
                <td>{o.vitals.consciousness ? o.vitals.consciousness[0].toUpperCase() : '—'}</td>
                <td>{v(o.vitals.temperature, 1)}</td>
                <td className="text-nowrap fw-semibold">{o.news2.total}{!o.news2.complete && <span className="fw-normal text-body-secondary" title={`Missing: ${o.news2.missing.join(', ')}`}>*</span>} <RiskBadge r={o.news2.risk} /></td>
                <td>{o.qsofa.score}{o.qsofa.positive ? ' +' : ''}</td>
                <td className={late ? 'text-danger fw-semibold' : ''}>{o.next_after_hours === undefined ? '—' : `${o.next_after_hours.toFixed(1)} h`}{late && ` (due ${o.due_within_hours} h)`}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <p className="small text-body-secondary mt-1 mb-0">* incomplete: a missing parameter was not scored. Next: hours to the next observations, red when later than NEWS2 recommends.</p>
    </div>
  );
}

export default function EarlyWarning() {
  const { dataset, inspection, engineState, loadWardSample } = useStore();
  const [spec, setSpec] = useState<EwsSpec | null>(null);
  const [view, setView] = useState<'results' | 'trace'>('results');
  const [selected, setSelected] = useState<string | null>(null);
  const [sort, setSort] = useState<'risk' | 'patient'>('risk');
  const names = useMemo(() => inspection?.profile.column_profiles.map((c) => c.name) ?? [], [inspection]);
  useEffect(() => {
    setSpec(dataset ? engine.suggestEws(dataset.data) : null);
    setSelected(null);
  }, [dataset]);
  const { report, error } = useMemo(() => {
    if (!dataset || !spec || engineState !== 'ready') return { report: null, error: null };
    try {
      return { report: engine.analyzeEws(dataset.data, spec), error: null };
    } catch (e) {
      return { report: null, error: e instanceof Error ? e.message : String(e) };
    }
  }, [dataset, spec, engineState]);
  const patients = useMemo(() => {
    const ps = [...(report?.result.patients ?? [])];
    if (sort === 'risk') ps.sort((a, b) => b.max_news2 - a.max_news2 || (a.first_high_hours ?? 1e9) - (b.first_high_hours ?? 1e9));
    return ps;
  }, [report, sort]);
  const current = patients.find((p) => p.patient === selected) ?? patients[0];

  const sampleLink = (
    <button type="button" className="btn btn-link btn-sm p-0 align-baseline" disabled={engineState !== 'ready'} onClick={loadWardSample}>synthetic ward chart</button>
  );
  if (!dataset) {
    return (
      <>
        <PageHeader icon="bi-activity" title="Early Warning & Trajectories" />
        <EmptyState icon="bi-activity" title="Load repeated observations" to="/app/data" cta="Open Data Studio">
          NEWS2 and qSOFA for every set of vital signs, each patient's trajectory and escalations, and an audit of how often observations were repeated, computed in Rust.
        </EmptyState>
        <p className="text-center small">Or start from the {sampleLink}: 40 inpatients over two to three days, some of whom deteriorate.</p>
      </>
    );
  }
  const c = report?.result.cohort;
  return (
    <>
      <PageHeader
        icon="bi-activity"
        title="Early Warning & Trajectories"
        subtitle={<>NEWS2, qSOFA and vital-sign trajectories on <span className="fw-semibold">{dataset.name}</span>, computed in Rust</>}
        actions={report && (
          <>
            <button type="button" className="btn btn-outline-secondary" onClick={() => download(`early_warning_${shortHash(report.report_id)}.md`, engine.ewsMarkdown(report), 'text/markdown')}><i className="bi bi-markdown me-1" aria-hidden="true" />Report</button>
            <button type="button" className="btn btn-outline-secondary" onClick={() => download('ews_spec.json', JSON.stringify(spec, null, 2))} title="Run the same analysis with: rustclinica ews data.csv ews_spec.json"><i className="bi bi-filetype-json me-1" aria-hidden="true" />Spec</button>
          </>
        )}
      />
      <div className="alert alert-light border small py-2">
        <i className="bi bi-info-circle me-1" aria-hidden="true" />NEWS2 and qSOFA support the judgement of trained staff; they do not replace it. NEWS2 is for adults and not for pregnancy. Use synthetic or properly authorised data only.
      </div>
      {!spec ? (
        <EmptyState icon="bi-table" title="No patient and time columns found">
          This analysis needs one row per set of observations, with a patient identifier and an observation time. Try the {sampleLink}.
        </EmptyState>
      ) : (
        <div className="row g-3">
          <div className="col-xl-3">
            <MappingCard spec={spec} setSpec={setSpec} names={names} />
            {!dataset.name.startsWith('synthetic_ward_chart') && <p className="small mt-2">Or try the {sampleLink}.</p>}
          </div>
          <div className="col-xl-9 min-w-0">
            {error && <div className="alert alert-danger small">{error}</div>}
            {report && c && (
              <>
                {report.result.notes.map((n) => <div key={n} className="alert alert-warning small py-2">{n}</div>)}
                <div className="row g-3 mb-3">
                  <div className="col-6 col-lg-3"><Stat label="Patients" value={c.patients} hint={`${c.observations} observation sets`} icon="bi-people" /></div>
                  <div className="col-6 col-lg-3"><Stat label="Reached high risk" value={c.patients_high} hint={`${c.patients_medium_or_above} reached medium or a red score`} icon="bi-exclamation-triangle" /></div>
                  <div className="col-6 col-lg-3"><Stat label="Repeated on time" value={c.audit.due ? `${Math.round((100 * c.audit.on_time) / c.audit.due)}%` : '—'} hint={`${c.audit.late} late of ${c.audit.due}`} icon="bi-clock-history" /></div>
                  <div className="col-6 col-lg-3"><Stat label="Report" value={<code className="fs-6">{shortHash(report.report_id)}</code>} hint={<>results {shortHash(report.results_sha256)}</>} icon="bi-fingerprint" /></div>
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
                  <div className="d-grid gap-3">
                    <section className="card" aria-labelledby="ews-cohort">
                      <div className="card-header"><h2 className="h6 mb-0" id="ews-cohort"><i className="bi bi-hospital me-2 text-primary" aria-hidden="true" />Cohort</h2></div>
                      <div className="card-body">
                        <TableButtons report={report} table="cohort" name="ews_cohort" />
                        <div className="row g-3">
                          <div className="col-lg-7">
                            <Figure title="NEWS2 at each set of observations" filename={`news2_distribution_${shortHash(report.report_id)}`} caption={`Complete observation sets (${c.complete} of ${c.observations}) by aggregate NEWS2. Shaded: medium (5–6) and high (7+).`}>
                              <ScoreBars counts={c.news2_counts} bands={[{ name: 'medium', from: 5, to: 6 }, { name: 'high', from: 7, to: 20 }]} xLabel="NEWS2" yLabel="Observation sets" label="Distribution of NEWS2 across observation sets" />
                            </Figure>
                          </div>
                          <div className="col-lg-5">
                            <Figure title="Patients by highest risk band" filename={`news2_highest_band_${shortHash(report.report_id)}`} caption="Each patient counted once, at the highest NEWS2 band reached.">
                              <HBarChart items={c.max_risk_counts.filter(([k, n]) => k !== 'unknown' || n > 0).map(([k, n]) => ({ name: k, value: n }))} label="Patients by highest NEWS2 band" valueLabel="Patients" />
                            </Figure>
                            <ul className="small mt-2 mb-0 ps-3">
                              <li>Median {hours(c.median_hours_to_medium)} from the first observation to the first medium score (patients who were not medium at the start).</li>
                              <li>{c.patients_qsofa_positive} patient(s) had a positive qSOFA.</li>
                              <li>When late, observations were a median {hours(c.audit.median_hours_late)} late. {c.audit.high_risk} high-risk set(s) called for continuous monitoring and are not audited.</li>
                            </ul>
                          </div>
                        </div>
                      </div>
                    </section>
                    <section className="card" aria-labelledby="ews-patients">
                      <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                        <h2 className="h6 mb-0" id="ews-patients"><i className="bi bi-people me-2 text-primary" aria-hidden="true" />Patients</h2>
                        <select className="form-select form-select-sm w-auto" aria-label="Sort patients" value={sort} onChange={(e) => setSort(e.target.value as 'risk' | 'patient')}>
                          <option value="risk">Highest NEWS2 first</option>
                          <option value="patient">By identifier</option>
                        </select>
                      </div>
                      <div className="card-body">
                        <TableButtons report={report} table="patients" name="ews_patients" />
                        <div className="table-responsive" style={{ maxHeight: 360 }}>
                          <table className="table table-sm table-hover small mb-0 stat-figure">
                            <thead className="sticky-top bg-body"><tr><th scope="col">Patient</th><th scope="col">Sets</th><th scope="col">Hours</th><th scope="col">Max NEWS2</th><th scope="col">Highest band</th><th scope="col">To medium</th><th scope="col">To high</th><th scope="col">Late</th><th scope="col">Timeline</th></tr></thead>
                            <tbody>
                              {patients.map((p) => (
                                <tr key={p.patient} className={p.patient === current?.patient ? 'table-active' : ''} style={{ cursor: 'pointer' }} onClick={() => setSelected(p.patient)}>
                                  <td><button type="button" className="btn btn-link btn-sm p-0" onClick={() => setSelected(p.patient)} aria-pressed={p.patient === current?.patient}>{p.patient}</button></td>
                                  <td>{p.observations.length}</td>
                                  <td>{p.duration_hours.toFixed(1)}</td>
                                  <td className="fw-semibold">{p.max_news2}</td>
                                  <td><RiskBadge r={p.max_risk} /></td>
                                  <td>{hours(p.first_medium_hours)}</td>
                                  <td>{hours(p.first_high_hours)}</td>
                                  <td>{p.late}/{p.due}</td>
                                  <td><Link to={`/app/timeline?patient=${encodeURIComponent(p.patient)}`} onClick={(e) => e.stopPropagation()} className="btn btn-link btn-sm p-0 text-nowrap">View timeline</Link></td>
                                </tr>
                              ))}
                            </tbody>
                          </table>
                        </div>
                      </div>
                    </section>
                    {current && <PatientView key={current.patient} p={current} report={report} />}
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      )}
    </>
  );
}
