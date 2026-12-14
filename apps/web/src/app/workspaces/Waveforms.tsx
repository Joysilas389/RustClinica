import { useEffect, useMemo, useState } from 'react';
import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { HBarChart, QualityTimeline, TraceChart, WindowFeatureChart, type QualityLane } from '../../components/charts';
import { download, fmt, shortHash } from '../../lib/format';
import type { QualityThresholds, SignalKind, SignalQuality, WaveformReport, WaveformSpec, WindowRow } from '../../lib/types';

// Signal quality and windowed waveform features. Every number comes from
// crates/rustclinica-longitudinal/src/waveform.rs via WebAssembly.

const KIND_LABEL: Record<SignalKind, string> = { ecg: 'ECG', ppg: 'PPG', respiration: 'Respiration', other: 'Other' };
const pct = (v: number) => `${(100 * v).toFixed(v > 0 && v < 0.01 ? 1 : 0)}%`;
const opt = (v?: number | null, d = 2) => (v === undefined || v === null ? '—' : v.toFixed(d));
const recName = (r?: string | null) => r ?? 'Recording';
const winKey = (w: WindowRow) => `${w.record ?? ''}|${w.index}`;
// Short names for the engine's rule labels, so chart labels stay readable.
const SHORT_RULE: Record<string, string> = {
  'missing samples': 'missing',
  'flat line': 'flat line',
  clipped: 'clipped',
  'low kurtosis (kSQI)': 'kSQI low',
  'constant signal': 'constant',
  'QRS power ratio (pSQI)': 'pSQI out of range',
  'baseline wander (basSQI)': 'basSQI low',
  'implausible heart rate': 'heart rate',
  'long RR interval': 'long RR',
  'irregular RR intervals': 'RR irregular',
  'no beats detected': 'no beats',
  'power outside the band': 'out of band',
};

function NumberField({ id, label, value, onChange, step = 1, min }: { id: string; label: string; value: number | null | undefined; onChange: (v: number | null) => void; step?: number; min?: number }) {
  return (
    <div className="col-6">
      <label className="form-label small mb-1" htmlFor={id}>{label}</label>
      <input id={id} type="number" step={step} min={min} className="form-control form-control-sm" value={value ?? ''} onChange={(e) => onChange(e.target.value === '' ? null : Number(e.target.value))} />
    </div>
  );
}

function LayoutCard({ spec, setSpec, names }: { spec: WaveformSpec; setSpec: (s: WaveformSpec) => void; names: string[] }) {
  const t = spec.thresholds;
  const setT = (patch: Partial<QualityThresholds>) => setSpec({ ...spec, thresholds: { ...t, ...patch } });
  const candidates = names.filter((n) => n !== spec.record && n !== spec.time);
  const channel = (n: string) => spec.channels.find((c) => c.column === n);
  const toggle = (n: string, on: boolean) =>
    setSpec({ ...spec, channels: on ? [...spec.channels, { column: n, kind: 'other' as SignalKind }].sort((a, b) => names.indexOf(a.column) - names.indexOf(b.column)) : spec.channels.filter((c) => c.column !== n) });
  const setKind = (n: string, kind: SignalKind) => setSpec({ ...spec, channels: spec.channels.map((c) => (c.column === n ? { ...c, kind } : c)) });
  return (
    <div className="card">
      <div className="card-header"><h2 className="h6 mb-0"><i className="bi bi-diagram-2 me-2" aria-hidden="true" />Recording layout</h2></div>
      <div className="card-body">
        <p className="small text-body-secondary">One row per sample, in time order. Found by column name; check each one.</p>
        <div className="mb-2">
          <label className="form-label small mb-1" htmlFor="wf-record">Record (patient or session)</label>
          <select id="wf-record" className="form-select form-select-sm" value={spec.record ?? ''} onChange={(e) => setSpec({ ...spec, record: e.target.value || null, channels: spec.channels.filter((c) => c.column !== e.target.value) })}>
            <option value="">One recording</option>
            {names.map((n) => <option key={n} value={n}>{n}</option>)}
          </select>
        </div>
        <div className="mb-2">
          <label className="form-label small mb-1" htmlFor="wf-time">Time (seconds)</label>
          <select id="wf-time" className="form-select form-select-sm" value={spec.time ?? ''} onChange={(e) => setSpec({ ...spec, time: e.target.value || null, channels: spec.channels.filter((c) => c.column !== e.target.value) })}>
            <option value="">None</option>
            {names.map((n) => <option key={n} value={n}>{n}</option>)}
          </select>
        </div>
        <div className="row g-2 mb-2">
          <NumberField id="wf-fs" label="Sampling rate (Hz)" value={spec.fs} min={1} onChange={(v) => setSpec({ ...spec, fs: v })} />
          <NumberField id="wf-window" label="Window (s)" value={spec.window_seconds} min={1} onChange={(v) => v && v > 0 && setSpec({ ...spec, window_seconds: v })} />
          <NumberField id="wf-step" label="Step (s; blank = window)" value={spec.step_seconds} min={0.5} onChange={(v) => setSpec({ ...spec, step_seconds: v && v > 0 ? v : null })} />
          <NumberField id="wf-seg" label="Spectrum segment (s)" value={spec.psd_segment_seconds} min={0.5} onChange={(v) => v && v > 0 && setSpec({ ...spec, psd_segment_seconds: v })} />
        </div>
        <hr className="my-2" />
        <div className="small fw-semibold mb-1">Signals</div>
        {candidates.map((n) => {
          const c = channel(n);
          return (
            <div key={n} className="d-flex align-items-center gap-2 mb-1">
              <input className="form-check-input mt-0" type="checkbox" id={`wf-ch-${n}`} checked={!!c} onChange={(e) => toggle(n, e.target.checked)} />
              <label className="form-check-label small text-truncate flex-grow-1" htmlFor={`wf-ch-${n}`} title={n}>{n}</label>
              <select className="form-select form-select-sm w-auto" aria-label={`Kind of ${n}`} disabled={!c} value={c?.kind ?? 'other'} onChange={(e) => setKind(n, e.target.value as SignalKind)}>
                {(Object.keys(KIND_LABEL) as SignalKind[]).map((k) => <option key={k} value={k}>{KIND_LABEL[k]}</option>)}
              </select>
            </div>
          );
        })}
        <details className="mt-2">
          <summary className="small fw-semibold">Quality thresholds</summary>
          <div className="row g-2 mt-1">
            <NumberField id="wf-t-miss" label="Most missing (fraction)" step={0.01} value={t.max_missing} onChange={(v) => v !== null && setT({ max_missing: v })} />
            <NumberField id="wf-t-flat" label="Most flat (fraction)" step={0.01} value={t.max_flat} onChange={(v) => v !== null && setT({ max_flat: v })} />
            <NumberField id="wf-t-flats" label="Flat run from (s)" step={0.05} value={t.flat_seconds} onChange={(v) => v !== null && setT({ flat_seconds: v })} />
            <NumberField id="wf-t-clip" label="Most clipped (fraction)" step={0.01} value={t.max_clipped} onChange={(v) => v !== null && setT({ max_clipped: v })} />
            <NumberField id="wf-t-k" label="ECG least kurtosis" step={0.5} value={t.ecg_min_kurtosis} onChange={(v) => v !== null && setT({ ecg_min_kurtosis: v })} />
            <NumberField id="wf-t-bas" label="ECG least basSQI" step={0.01} value={t.ecg_min_bassqi} onChange={(v) => v !== null && setT({ ecg_min_bassqi: v })} />
            <NumberField id="wf-t-p0" label="ECG pSQI from" step={0.05} value={t.ecg_psqi[0]} onChange={(v) => v !== null && setT({ ecg_psqi: [v, t.ecg_psqi[1]] })} />
            <NumberField id="wf-t-p1" label="ECG pSQI to" step={0.05} value={t.ecg_psqi[1]} onChange={(v) => v !== null && setT({ ecg_psqi: [t.ecg_psqi[0], v] })} />
            <NumberField id="wf-t-pur" label="PPG/resp. least in-band power" step={0.05} value={t.min_band_purity} onChange={(v) => v !== null && setT({ min_band_purity: v })} />
          </div>
          <p className="small text-body-secondary mt-2 mb-0">Defaults follow Li, Mark and Clifford (2008) and Orphanidou et al. (2015). They were derived on adult recordings; check them against windows you have labelled by eye.</p>
        </details>
      </div>
    </div>
  );
}

function TableButtons({ report, table, name }: { report: WaveformReport; table: 'records' | 'quality' | 'features'; name: string }) {
  const [copied, setCopied] = useState(false);
  const exp = (format: 'markdown' | 'html' | 'latex' | 'csv', ext: string, type: string) => download(`${name}.${ext}`, engine.waveformTableExport(report, table, format), type);
  const copy = async () => {
    const html = engine.waveformTableExport(report, table, 'html');
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'text/html': new Blob([html], { type: 'text/html' }), 'text/plain': new Blob([engine.waveformTableExport(report, table, 'csv')], { type: 'text/plain' }) })]);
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

function QualityBadge({ q }: { q: SignalQuality }) {
  return q.acceptable
    ? <span className="badge text-bg-success"><i className="bi bi-check-lg me-1" aria-hidden="true" />acceptable</span>
    : <span className="badge text-bg-danger"><i className="bi bi-x-lg me-1" aria-hidden="true" />not acceptable</span>;
}

function WindowDetail({ report, w }: { report: WaveformReport; w: WindowRow }) {
  const chans = report.result.channels;
  const features = [...new Set(chans.flatMap((c) => c.features))];
  return (
    <div>
      <h3 className="h6">{recName(w.record)}, window {w.index + 1}: {fmt(w.start_s, 1)}–{fmt(w.end_s, 1)} s</h3>
      <div className="table-responsive">
        <table className="table table-sm small mb-2 stat-figure">
          <thead><tr><th scope="col">Signal</th><th scope="col">Quality</th><th scope="col">Missing</th><th scope="col">Flat</th><th scope="col">Clipped</th><th scope="col">kSQI</th><th scope="col">sSQI</th><th scope="col">pSQI</th><th scope="col">basSQI</th><th scope="col">In band</th></tr></thead>
          <tbody>
            {chans.map((c, j) => {
              const q = w.channels[j].quality;
              return (
                <tr key={c.column}>
                  <td>{c.column} <span className="text-body-secondary">({KIND_LABEL[c.kind]})</span></td>
                  <td><QualityBadge q={q} /></td>
                  <td>{pct(q.missing)}</td>
                  <td>{pct(q.flat)}</td>
                  <td>{pct(q.clipped)}</td>
                  <td>{opt(q.kurtosis, 1)}</td>
                  <td>{opt(q.skewness, 2)}</td>
                  <td>{opt(q.psqi)}</td>
                  <td>{opt(q.bassqi)}</td>
                  <td>{q.purity === undefined || q.purity === null ? '—' : pct(q.purity)}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {w.channels.some((c) => c.quality.reasons.length) && (
        <ul className="small mb-2 ps-3">
          {chans.flatMap((c, j) => w.channels[j].quality.reasons.map((r) => <li key={`${c.column}-${r}`}><span className="fw-semibold">{c.column}</span>: {r}</li>))}
        </ul>
      )}
      <div className="table-responsive" style={{ maxHeight: 300 }}>
        <table className="table table-sm small mb-0 stat-figure">
          <thead className="sticky-top bg-body"><tr><th scope="col">Feature</th>{chans.map((c) => <th scope="col" key={c.column}>{c.column}</th>)}</tr></thead>
          <tbody>
            {features.map((f) => (
              <tr key={f}>
                <td>{f}</td>
                {chans.map((c, j) => {
                  const k = c.features.indexOf(f);
                  const v = k < 0 ? null : w.channels[j].values[k];
                  return <td key={c.column}>{v === null || v === undefined ? '—' : fmt(v, Math.abs(v) >= 100 ? 1 : 3)}</td>;
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export default function Waveforms() {
  const { dataset, inspection, engineState, loadMonitorSample } = useStore();
  const [spec, setSpec] = useState<WaveformSpec | null>(null);
  const [view, setView] = useState<'results' | 'trace'>('results');
  const [selected, setSelected] = useState<string | null>(null);
  const [record, setRecord] = useState<string | null>(null);
  const [featChannel, setFeatChannel] = useState(0);
  const [feature, setFeature] = useState<string | null>(null);
  const names = useMemo(() => inspection?.profile.column_profiles.map((c) => c.name) ?? [], [inspection]);
  useEffect(() => {
    setSpec(dataset ? engine.suggestWaveform(dataset.data) : null);
    setSelected(null);
    setRecord(null);
    setFeatChannel(0);
    setFeature(null);
  }, [dataset]);
  const { report, error } = useMemo(() => {
    if (!dataset || !spec || engineState !== 'ready') return { report: null, error: null };
    try {
      return { report: engine.analyzeWaveform(dataset.data, spec), error: null };
    } catch (e) {
      return { report: null, error: e instanceof Error ? e.message : String(e) };
    }
  }, [dataset, spec, engineState]);

  const res = report?.result;
  const recs = res?.records ?? [];
  const curRecord = recs.find((r) => (r.record ?? null) === record) ?? recs[0];
  const recWindows = useMemo(() => res?.windows.filter((w) => (w.record ?? null) === (curRecord?.record ?? null)) ?? [], [res, curRecord]);
  const selWindow = res?.windows.find((w) => winKey(w) === selected) ?? recWindows.find((w) => !w.acceptable) ?? recWindows[0];
  const lanes: QualityLane[] = useMemo(() => {
    if (!res) return [];
    return res.records.flatMap((r) =>
      res.channels.map((c, j) => ({
        group: recName(r.record),
        label: c.column,
        cells: res.windows
          .filter((w) => (w.record ?? null) === (r.record ?? null))
          .map((w) => ({ from: w.start_s, to: w.end_s, ok: w.channels[j].quality.acceptable, key: winKey(w), detail: w.channels[j].quality.acceptable ? 'acceptable' : w.channels[j].quality.reasons.join('; ') })),
      })),
    );
  }, [res]);
  const reasonItems = useMemo(() => {
    if (!res) return [];
    const m = new Map<string, number>();
    for (const s of res.summary) for (const [k, n] of s.reasons) m.set(`${SHORT_RULE[k] ?? k} · ${s.column}`, n);
    return [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, 8).map(([name, value]) => ({ name, value }));
  }, [res]);

  const sampleLink = (
    <button type="button" className="btn btn-link btn-sm p-0 align-baseline" disabled={engineState !== 'ready'} onClick={loadMonitorSample}>synthetic monitor recordings</button>
  );
  if (!dataset) {
    return (
      <>
        <PageHeader icon="bi-soundwave" title="Signal Quality & Waveform Features" />
        <EmptyState icon="bi-soundwave" title="Load physiological recordings" to="/app/data" cta="Open Data Studio">
          Window-by-window signal quality for ECG, PPG and respiration, the reasons a window fails, and a feature table with one row per window for modelling, computed in Rust.
        </EmptyState>
        <p className="text-center small">Or start from the {sampleLink}: four one-minute recordings, three of them with artefacts.</p>
      </>
    );
  }
  const total = res?.windows.length ?? 0;
  const okAll = res?.windows.filter((w) => w.acceptable).length ?? 0;
  const fc = res?.channels[Math.min(featChannel, (res?.channels.length ?? 1) - 1)];
  const fj = fc ? res!.channels.indexOf(fc) : 0;
  const fname = fc && feature && fc.features.includes(feature) ? feature : fc?.features.find((f) => f.endsWith('_bpm')) ?? fc?.features[0];
  const fk = fc && fname ? fc.features.indexOf(fname) : -1;
  return (
    <>
      <PageHeader
        icon="bi-soundwave"
        title="Signal Quality & Waveform Features"
        subtitle={<>Window-by-window quality and features of <span className="fw-semibold">{dataset.name}</span>, computed in Rust</>}
        actions={report && (
          <>
            <button type="button" className="btn btn-primary" onClick={() => download(`waveform_features_${shortHash(report.report_id)}.csv`, engine.waveformFeaturesCsv(report), 'text/csv')} title="One row per window, with quality flags, for modelling"><i className="bi bi-table me-1" aria-hidden="true" />Feature table</button>
            <button type="button" className="btn btn-outline-secondary" onClick={() => download(`waveform_${shortHash(report.report_id)}.md`, engine.waveformMarkdown(report), 'text/markdown')}><i className="bi bi-markdown me-1" aria-hidden="true" />Report</button>
            <button type="button" className="btn btn-outline-secondary" onClick={() => download('waveform_spec.json', JSON.stringify(spec, null, 2))} title="Run the same analysis with: rustclinica waveform data.csv waveform_spec.json"><i className="bi bi-filetype-json me-1" aria-hidden="true" />Spec</button>
          </>
        )}
      />
      <div className="alert alert-light border small py-2">
        <i className="bi bi-info-circle me-1" aria-hidden="true" />Quality indices flag windows to exclude or review; they do not interpret the signal. Use synthetic or properly authorised recordings only.
      </div>
      {!spec ? (
        <EmptyState icon="bi-table" title="No recording found">
          This analysis needs numeric signal columns and a sampling rate (a regular time column in seconds, or a rate you enter). Try the {sampleLink}.
        </EmptyState>
      ) : (
        <div className="row g-3">
          <div className="col-xl-3">
            <LayoutCard spec={spec} setSpec={setSpec} names={names} />
            {!dataset.name.startsWith('synthetic_monitor') && <p className="small mt-2">Or try the {sampleLink}.</p>}
          </div>
          <div className="col-xl-9 min-w-0">
            {error && <div className="alert alert-danger small">{error}</div>}
            {report && res && (
              <>
                {res.notes.map((n) => <div key={n} className="alert alert-warning small py-2">{n}</div>)}
                <div className="row g-3 mb-3">
                  <div className="col-6 col-lg-3"><Stat label="Recordings" value={recs.length} hint={`${res.channels.length} signal(s) at ${res.fs} Hz`} icon="bi-collection" /></div>
                  <div className="col-6 col-lg-3"><Stat label="Windows" value={total} hint={`${res.spec.window_seconds} s every ${res.spec.step_seconds ?? res.spec.window_seconds} s`} icon="bi-grid-3x2" /></div>
                  <div className="col-6 col-lg-3"><Stat label="Fully acceptable" value={total ? `${Math.round((100 * okAll) / total)}%` : '—'} hint={`${okAll} of ${total} windows, every signal`} icon="bi-check2-circle" /></div>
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
                    <section className="card" aria-labelledby="wf-quality">
                      <div className="card-header"><h2 className="h6 mb-0" id="wf-quality"><i className="bi bi-clipboard2-check me-2 text-primary" aria-hidden="true" />Signal quality</h2></div>
                      <div className="card-body">
                        <TableButtons report={report} table="quality" name="signal_quality" />
                        <Figure title="Quality of every window" filename={`signal_quality_timeline_${shortHash(report.report_id)}`} caption="One lane per recording and signal, one cell per window. Hatched red: the window failed at least one quality rule. Select a cell to inspect it.">
                          <QualityTimeline lanes={lanes} xMax={Math.max(...recs.map((r) => r.duration_s))} label="Signal quality of every window" selected={selWindow ? winKey(selWindow) : null} onSelect={(k) => { setSelected(k); setRecord(k.split('|')[0] || null); }} />
                        </Figure>
                        {reasonItems.length > 0 && (
                          <div className="row g-3 mt-1">
                            <div className="col-lg-7">
                              <Figure title="Why windows failed" filename={`signal_quality_reasons_${shortHash(report.report_id)}`} caption="Windows failing each rule, by signal. A window can fail more than one rule. kSQI: kurtosis; pSQI: QRS power ratio; basSQI: baseline power ratio.">
                                <HBarChart items={reasonItems} label="Windows failing each quality rule" valueLabel="Windows" />
                              </Figure>
                            </div>
                            <div className="col-lg-5 min-w-0">
                              <h3 className="h6">Recordings</h3>
                              <TableButtons report={report} table="records" name="recordings" />
                              <div className="table-responsive">
                                <table className="table table-sm small mb-0 stat-figure">
                                  <thead><tr><th scope="col">Record</th><th scope="col">Seconds</th><th scope="col">Windows</th><th scope="col">All acceptable</th><th scope="col">Timeline</th></tr></thead>
                                  <tbody>{recs.map((r) => (
                                    <tr key={recName(r.record)}>
                                      <td>{recName(r.record)}</td>
                                      <td>{fmt(r.duration_s, 1)}</td>
                                      <td>{r.windows}</td>
                                      <td>{r.acceptable}</td>
                                      <td>{r.record ? <Link to={`/app/timeline?patient=${encodeURIComponent(r.record)}`} className="btn btn-link btn-sm p-0 text-nowrap">Timeline</Link> : '—'}</td>
                                    </tr>
                                  ))}</tbody>
                                </table>
                              </div>
                            </div>
                          </div>
                        )}
                      </div>
                    </section>
                    {curRecord && (
                      <section className="card" aria-labelledby="wf-record">
                        <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                          <h2 className="h6 mb-0" id="wf-record"><i className="bi bi-activity me-2 text-primary" aria-hidden="true" />{recName(curRecord.record)}</h2>
                          <div className="d-flex flex-wrap gap-2 align-items-center">
                            {curRecord.record && (
                              <Link to={`/app/timeline?patient=${encodeURIComponent(curRecord.record)}`} className="btn btn-sm btn-outline-primary"><i className="bi bi-person-lines-fill me-1" aria-hidden="true" />Timeline</Link>
                            )}
                            {recs.length > 1 && (
                              <select className="form-select form-select-sm w-auto" aria-label="Recording" value={curRecord.record ?? ''} onChange={(e) => { setRecord(e.target.value || null); setSelected(null); }}>
                                {recs.map((r) => <option key={recName(r.record)} value={r.record ?? ''}>{recName(r.record)}</option>)}
                              </select>
                            )}
                          </div>
                        </div>
                        <div className="card-body">
                          <div className="row g-3">
                            {res.channels.map((c, j) => {
                              const pv = res.previews.find((p) => p.column === c.column && (p.record ?? null) === (curRecord.record ?? null));
                              const bad = recWindows.filter((w) => !w.channels[j].quality.acceptable).map((w) => ({ name: '✕', from: w.start_s, to: w.end_s }));
                              const marks = selWindow && (selWindow.record ?? null) === (curRecord.record ?? null) ? [{ x: selWindow.start_s, label: 'selected' }, { x: selWindow.end_s }] : [];
                              return (
                                <div key={c.column} className="col-12">
                                  <Figure title={`${c.column}: ${recName(curRecord.record)}`} filename={`waveform_${c.column}_${recName(curRecord.record)}`} caption={`${KIND_LABEL[c.kind]} at ${res.fs} Hz. Shaded (✕): windows that failed a quality rule for this signal. Dashed: the selected window.`}>
                                    <TraceChart series={[{ name: c.column, points: pv?.points ?? [] }]} bands={bad} vlines={marks} xLabel="Seconds" yLabel={c.column} label={`${c.column} of ${recName(curRecord.record)}`} height={200} digits={3} />
                                  </Figure>
                                </div>
                              );
                            })}
                          </div>
                          <div className="d-flex flex-wrap gap-1 my-2" role="group" aria-label="Windows">
                            {recWindows.map((w) => (
                              <button key={winKey(w)} type="button" className={`btn btn-sm ${selWindow && winKey(selWindow) === winKey(w) ? 'btn-dark' : w.acceptable ? 'btn-outline-success' : 'btn-outline-danger'}`} onClick={() => setSelected(winKey(w))} aria-pressed={!!selWindow && winKey(selWindow) === winKey(w)}>
                                {!w.acceptable && <i className="bi bi-x-lg me-1" aria-hidden="true" />}{fmt(w.start_s, 0)}–{fmt(w.end_s, 0)} s
                              </button>
                            ))}
                          </div>
                          {selWindow && <WindowDetail report={report} w={selWindow} />}
                        </div>
                      </section>
                    )}
                    <section className="card" aria-labelledby="wf-features">
                      <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                        <h2 className="h6 mb-0" id="wf-features"><i className="bi bi-bar-chart-steps me-2 text-primary" aria-hidden="true" />Features over time</h2>
                        <div className="d-flex flex-wrap gap-2">
                          <select className="form-select form-select-sm w-auto" aria-label="Signal" value={fj} onChange={(e) => { setFeatChannel(Number(e.target.value)); setFeature(null); }}>
                            {res.channels.map((c, j) => <option key={c.column} value={j}>{c.column}</option>)}
                          </select>
                          <select className="form-select form-select-sm w-auto" aria-label="Feature" value={fname ?? ''} onChange={(e) => setFeature(e.target.value)}>
                            {fc?.features.map((f) => <option key={f} value={f}>{f}</option>)}
                          </select>
                        </div>
                      </div>
                      <div className="card-body">
                        {fc && fname && (
                          <Figure title={`${fname} of ${fc.column} by window`} filename={`feature_${fc.column}_${fname}_${shortHash(report.report_id)}`} caption="One line per recording through acceptable windows; hollow markers: windows that failed a quality rule. x: window start.">
                            <WindowFeatureChart
                              series={recs.map((r) => ({
                                name: recName(r.record),
                                points: res.windows
                                  .filter((w) => (w.record ?? null) === (r.record ?? null) && w.channels[fj].values[fk] !== null)
                                  .map((w) => ({ x: w.start_s, y: w.channels[fj].values[fk] as number, ok: w.channels[fj].quality.acceptable })),
                              }))}
                              xLabel="Window start (s)"
                              yLabel={fname}
                              label={`${fname} of ${fc.column} by window and recording`}
                            />
                          </Figure>
                        )}
                        <h3 className="h6 mt-3">Feature summary</h3>
                        <TableButtons report={report} table="features" name="window_features_summary" />
                        <p className="small text-body-secondary mb-0">Medians and IQRs over acceptable windows. The <strong>Feature table</strong> button downloads every window with its quality flags; when it trains or tests a model, split by record, never by window.</p>
                      </div>
                    </section>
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
