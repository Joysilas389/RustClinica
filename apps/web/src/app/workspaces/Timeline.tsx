import { useEffect, useMemo, useState } from 'react';
import { Link, useSearchParams } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { PatientTimelineChart } from '../../components/charts';
import { download, fmt, shortHash } from '../../lib/format';
import type { EventKind, LandmarkStatus, Risk, TableFormat, TimelineReport, TimelineSpec } from '../../lib/types';

// Single-patient clinical timeline: NEWS2 risk strip, vital-sign and laboratory small multiples
// with reference ranges and PELT change points, event/state markers, landmark risk context,
// and cohort patient roster. All computation runs in crates/rustclinica-longitudinal via WASM.

const RISK_LABEL: Record<Risk, string> = {
  low: 'Low',
  low_medium: 'Low-medium',
  medium: 'Medium',
  high: 'High',
};
const RISK_CLASS: Record<Risk, string> = {
  low: 'text-bg-success',
  low_medium: 'text-bg-warning',
  medium: 'text-bg-warning',
  high: 'text-bg-danger',
};
const EVENT_KIND_LABEL: Record<EventKind, string> = {
  event: 'Event',
  intervention: 'Intervention',
  state_change: 'State change',
};
const EVENT_KIND_CLASS: Record<EventKind, string> = {
  event: 'text-bg-danger',
  intervention: 'text-bg-primary',
  state_change: 'text-bg-secondary',
};
const LANDMARK_STATUS_LABEL: Record<LandmarkStatus, string> = {
  at_risk_event: 'At risk (event in horizon)',
  at_risk_event_free: 'At risk (event-free)',
  at_risk_censored: 'At risk (censored)',
  event_before_landmark: 'Event before landmark',
  not_yet_observed: 'Not observed at landmark',
  no_event_column: 'No event column',
};
const LANDMARK_STATUS_CLASS: Record<LandmarkStatus, string> = {
  at_risk_event: 'text-bg-danger',
  at_risk_event_free: 'text-bg-success',
  at_risk_censored: 'text-bg-secondary',
  event_before_landmark: 'text-bg-warning',
  not_yet_observed: 'text-bg-light border text-body-secondary',
  no_event_column: 'text-bg-light border text-body-secondary',
};

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '').slice(0, 50) || 'patient';
const hrs = (v: number) => (Number.isInteger(v) ? `${v} h` : `${v.toFixed(1)} h`);

function RiskBadge({ risk }: { risk?: Risk | null }) {
  if (!risk) return <span className="badge text-bg-light border text-body-secondary">—</span>;
  return <span className={`badge ${RISK_CLASS[risk]}`}>{RISK_LABEL[risk]}</span>;
}

function TableButtons({ report, table, name }: { report: TimelineReport; table: 'tracks' | 'events' | 'patients'; name: string }) {
  const [copied, setCopied] = useState(false);
  const exp = (format: TableFormat, ext: string, type: string) =>
    download(`${name}.${ext}`, engine.timelineTableExport(report, table, format), type);
  const copy = async () => {
    const html = engine.timelineTableExport(report, table, 'html');
    try {
      await navigator.clipboard.write([
        new ClipboardItem({
          'text/html': new Blob([html], { type: 'text/html' }),
          'text/plain': new Blob([engine.timelineTableExport(report, table, 'csv')], { type: 'text/plain' }),
        }),
      ]);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      download(`${name}.html`, html, 'text/html');
    }
  };
  return (
    <div className="d-flex flex-wrap gap-1 mb-2">
      <button type="button" className="btn btn-sm btn-outline-primary" onClick={copy}>
        <i className="bi bi-clipboard me-1" aria-hidden="true" />
        {copied ? 'Copied' : 'Copy for Word'}
      </button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('html', 'html', 'text/html')}>HTML</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('latex', 'tex', 'application/x-tex')}>LaTeX</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('csv', 'csv', 'text/csv')}>CSV</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('markdown', 'md', 'text/markdown')}>Markdown</button>
    </div>
  );
}

function RoleChecks({
  idPrefix,
  options,
  chosen,
  onChange,
}: {
  idPrefix: string;
  options: string[];
  chosen: string[];
  onChange: (next: string[]) => void;
}) {
  if (options.length === 0) return <p className="small text-body-secondary mb-0">None available.</p>;
  return (
    <div className="d-flex flex-wrap column-gap-3 row-gap-1">
      {options.map((col) => (
        <div key={col} className="form-check mb-0">
          <input
            className="form-check-input"
            type="checkbox"
            id={`${idPrefix}-${col}`}
            checked={chosen.includes(col)}
            onChange={(e) =>
              onChange(
                e.target.checked
                  ? options.filter((x) => x === col || chosen.includes(x))
                  : chosen.filter((x) => x !== col),
              )
            }
          />
          <label className="form-check-label small" htmlFor={`${idPrefix}-${col}`}>
            {col}
          </label>
        </div>
      ))}
    </div>
  );
}

type TabId = 'timeline' | 'roster' | 'tables' | 'trace';
type RosterSort = 'acuity' | 'events' | 'oor' | 'span' | 'id';

export default function Timeline() {
  const { dataset, inspection, engineState, loadInpatientSample, loadWardSample } = useStore();
  const [searchParams, setSearchParams] = useSearchParams();
  const urlPatient = searchParams.get('patient');

  const [spec, setSpec] = useState<TimelineSpec | null>(null);
  const [tab, setTab] = useState<TabId>('timeline');
  const [patientFilter, setPatientFilter] = useState('');
  const [rosterSort, setRosterSort] = useState<RosterSort>('acuity');
  const [zoom, setZoom] = useState<[number, number] | null>(null);
  const [hiddenTracks, setHiddenTracks] = useState<string[]>([]);

  const names = useMemo(() => inspection?.profile.column_profiles.map((c) => c.name) ?? [], [inspection]);
  const numeric = useMemo(
    () => inspection?.profile.column_profiles.filter((c) => c.kind === 'numeric').map((c) => c.name) ?? [],
    [inspection],
  );

  // Detect default timeline specification whenever the loaded dataset changes.
  useEffect(() => {
    setZoom(null);
    setHiddenTracks([]);
    setPatientFilter('');
    if (!dataset) {
      setSpec(null);
      return;
    }
    const suggested = engine.suggestTimeline(dataset.data);
    if (!suggested) {
      setSpec(null);
      return;
    }
    setSpec(urlPatient ? { ...suggested, patient_id: urlPatient } : suggested);
  }, [dataset]);

  // Sync external URL ?patient= changes into spec.patient_id.
  useEffect(() => {
    if (!urlPatient) return;
    setSpec((prev) => (prev && prev.patient_id !== urlPatient ? { ...prev, patient_id: urlPatient } : prev));
  }, [urlPatient]);

  const { report, error } = useMemo((): { report: TimelineReport | null; error: string | null } => {
    if (!dataset || !spec || engineState !== 'ready') return { report: null, error: null };
    try {
      return { report: engine.analyzeTimeline(dataset.data, spec), error: null };
    } catch (e) {
      // If a stale ?patient= ID from another dataset is not found in this dataset, fall back to auto-selected patient.
      if (spec.patient_id) {
        try {
          return { report: engine.analyzeTimeline(dataset.data, { ...spec, patient_id: null }), error: null };
        } catch (e2) {
          return { report: null, error: e2 instanceof Error ? e2.message : String(e2) };
        }
      }
      return { report: null, error: e instanceof Error ? e.message : String(e) };
    }
  }, [dataset, spec, engineState]);

  const res = report?.result ?? null;

  const selectPatient = (id: string, switchToTimeline = false) => {
    setZoom(null);
    setSpec((prev) => (prev ? { ...prev, patient_id: id } : prev));
    setSearchParams({ patient: id }, { replace: true });
    if (switchToTimeline) setTab('timeline');
  };

  const handleLoadInpatient = () => {
    setSearchParams({}, { replace: true });
    loadInpatientSample();
  };

  const handleLoadWard = () => {
    setSearchParams({}, { replace: true });
    loadWardSample();
  };

  const filteredPatients = useMemo(() => {
    const ps = res?.patients ?? [];
    const q = patientFilter.trim().toLowerCase();
    return q ? ps.filter((p) => p.patient_id.toLowerCase().includes(q)) : ps;
  }, [res, patientFilter]);

  const sortedRoster = useMemo(() => {
    const ps = [...filteredPatients];
    ps.sort((a, b) => {
      if (rosterSort === 'id') return a.patient_id.localeCompare(b.patient_id);
      if (rosterSort === 'events') return b.event_count - a.event_count || b.out_of_range_count - a.out_of_range_count;
      if (rosterSort === 'oor') return b.out_of_range_count - a.out_of_range_count || b.event_count - a.event_count;
      if (rosterSort === 'span') return b.span_hours - a.span_hours;
      // acuity: highest peak NEWS2, then events, then out-of-range
      return (
        (b.peak_news2 ?? -1) - (a.peak_news2 ?? -1) ||
        b.event_count - a.event_count ||
        b.out_of_range_count - a.out_of_range_count ||
        a.patient_id.localeCompare(b.patient_id)
      );
    });
    return ps;
  }, [filteredPatients, rosterSort]);

  if (!dataset) {
    return (
      <>
        <PageHeader
          icon="bi-person-lines-fill"
          title="Patient Timeline"
          subtitle="Single-patient clinical course with aligned NEWS2 risk strip, vitals, labs, PELT change points, events and landmark windows."
        />
        <EmptyState icon="bi-person-lines-fill" title="Load a longitudinal patient table" to="/app/data" cta="Open Data Studio">
          Inspect one patient's full clinical trajectory: adult reference-range bands, PELT mean-shift change points, NEWS2/qSOFA risk strip, clinical events and landmark horizons, computed in Rust.
        </EmptyState>
        <div className="d-flex flex-wrap justify-content-center gap-2 mt-3">
          <button type="button" className="btn btn-primary btn-sm" disabled={engineState !== 'ready'} onClick={handleLoadInpatient}>
            <i className="bi bi-hospital me-1" aria-hidden="true" />Load inpatient course sample (300 patients)
          </button>
          <button type="button" className="btn btn-outline-primary btn-sm" disabled={engineState !== 'ready'} onClick={handleLoadWard}>
            <i className="bi bi-activity me-1" aria-hidden="true" />Load ward observations sample (40 patients, NEWS2)
          </button>
        </div>
      </>
    );
  }

  const totalChangePoints = res ? res.tracks.reduce((acc, t) => acc + t.change_points_hours.length, 0) : 0;
  const totalOutOfRange = res ? res.tracks.reduce((acc, t) => acc + t.out_of_range, 0) : 0;
  const atRiskLandmarks = res ? res.landmarks.filter((l) => l.at_risk).length : 0;
  const visibleTrackNames = res ? res.tracks.map((t) => t.column).filter((c) => !hiddenTracks.includes(c)) : undefined;

  const tMin = res?.first_hours ?? 0;
  const tMax = res?.last_hours ?? 24;
  const zStart = zoom ? zoom[0] : tMin;
  const zEnd = zoom ? zoom[1] : tMax;

  const applyZoom = (lo: number, hi: number) => {
    const a = Math.max(tMin, Math.min(tMax, lo));
    const b = Math.max(tMin, Math.min(tMax, hi));
    if (b <= a + 1e-6) return;
    setZoom([a, b]);
  };

  const candidates = spec ? names.filter((n) => n !== spec.patient && n !== spec.time) : [];
  const numericCandidates = candidates.filter((n) => numeric.includes(n));

  return (
    <>
      <PageHeader
        icon="bi-person-lines-fill"
        title="Patient Timeline"
        subtitle={<>Single-patient clinical course on <span className="fw-semibold">{dataset.name}</span>, computed in Rust</>}
        actions={report && (
          <>
            <button
              type="button"
              className="btn btn-outline-secondary"
              onClick={() => download(`timeline_${slug(report.result.patient_id)}_${shortHash(report.report_id)}.md`, engine.timelineMarkdown(report), 'text/markdown')}
            >
              <i className="bi bi-markdown me-1" aria-hidden="true" />Report
            </button>
            <button
              type="button"
              className="btn btn-outline-secondary"
              onClick={() => download('timeline_spec.json', JSON.stringify(spec, null, 2))}
              title="Run the same timeline with: rustclinica timeline data.csv timeline_spec.json"
            >
              <i className="bi bi-filetype-json me-1" aria-hidden="true" />Spec
            </button>
          </>
        )}
      />

      {!spec ? (
        <>
          <EmptyState icon="bi-table" title="No patient and time columns found">
            A patient timeline needs repeated rows per patient with a patient identifier and an observation time column.
          </EmptyState>
          <div className="d-flex flex-wrap justify-content-center gap-2 mt-3">
            <button type="button" className="btn btn-primary btn-sm" disabled={engineState !== 'ready'} onClick={handleLoadInpatient}>
              Load inpatient sample
            </button>
            <button type="button" className="btn btn-outline-primary btn-sm" disabled={engineState !== 'ready'} onClick={handleLoadWard}>
              Load ward sample
            </button>
          </div>
        </>
      ) : (
        <div className="row g-3">
          {/* Left configuration & patient picker panel */}
          <div className="col-xl-3">
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              {/* Patient selector card */}
              <div className="card">
                <div className="card-header">
                  <h2 className="h6 mb-0"><i className="bi bi-person-badge me-2" aria-hidden="true" />Patient</h2>
                </div>
                <div className="card-body">
                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="tl-filter">Filter roster</label>
                    <input
                      id="tl-filter"
                      type="search"
                      className="form-control form-control-sm"
                      placeholder="Search patient ID…"
                      value={patientFilter}
                      onChange={(e) => setPatientFilter(e.target.value)}
                    />
                  </div>
                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="tl-patient">Selected patient ({filteredPatients.length})</label>
                    <select
                      id="tl-patient"
                      className="form-select form-select-sm"
                      value={res?.patient_id ?? spec.patient_id ?? ''}
                      onChange={(e) => selectPatient(e.target.value)}
                    >
                      {filteredPatients.map((p) => (
                        <option key={p.patient_id} value={p.patient_id}>
                          {p.patient_id} ({p.observations} obs{p.peak_news2 !== null && p.peak_news2 !== undefined ? `, peak NEWS2 ${p.peak_news2}` : ''})
                        </option>
                      ))}
                    </select>
                  </div>
                  {res && (
                    <div className="d-flex flex-wrap gap-1 mb-2">
                      <span className="badge text-bg-light border text-body">{res.observations} obs</span>
                      <span className="badge text-bg-light border text-body">{hrs(res.span_hours)}</span>
                      {res.baseline.map((kv) => (
                        <span key={kv.key} className="badge text-bg-light border text-body">
                          {kv.key}: {kv.value}
                        </span>
                      ))}
                    </div>
                  )}
                  <div className="d-flex flex-wrap gap-1 pt-1 border-top">
                    <button type="button" className="btn btn-sm btn-outline-secondary flex-grow-1" disabled={engineState !== 'ready'} onClick={handleLoadInpatient}>
                      Load inpatient sample
                    </button>
                    <button type="button" className="btn btn-sm btn-outline-secondary flex-grow-1" disabled={engineState !== 'ready'} onClick={handleLoadWard}>
                      Load ward sample
                    </button>
                  </div>
                </div>
              </div>

              {/* Time-window zoom card */}
              {res && (
                <div className="card">
                  <div className="card-header d-flex justify-content-between align-items-center">
                    <h2 className="h6 mb-0"><i className="bi bi-zoom-in me-2" aria-hidden="true" />Time window</h2>
                    {zoom && (
                      <button type="button" className="btn btn-link btn-sm p-0" onClick={() => setZoom(null)}>
                        Reset zoom
                      </button>
                    )}
                  </div>
                  <div className="card-body">
                    <div className="row g-2 mb-2">
                      <div className="col-6">
                        <label className="form-label small mb-1" htmlFor="tl-z0">Start (h)</label>
                        <input
                          id="tl-z0"
                          type="number"
                          step={1}
                          className="form-control form-control-sm"
                          value={Number(zStart.toFixed(1))}
                          onChange={(e) => applyZoom(Number(e.target.value), zEnd)}
                        />
                      </div>
                      <div className="col-6">
                        <label className="form-label small mb-1" htmlFor="tl-z1">End (h)</label>
                        <input
                          id="tl-z1"
                          type="number"
                          step={1}
                          className="form-control form-control-sm"
                          value={Number(zEnd.toFixed(1))}
                          onChange={(e) => applyZoom(zStart, Number(e.target.value))}
                        />
                      </div>
                    </div>
                    <div className="d-flex flex-wrap gap-1">
                      <button type="button" className={`btn btn-sm ${!zoom ? 'btn-primary' : 'btn-light border'}`} onClick={() => setZoom(null)}>Full</button>
                      <button type="button" className="btn btn-sm btn-light border" onClick={() => applyZoom(tMin, Math.min(tMax, tMin + 24))}>First 24h</button>
                      <button type="button" className="btn btn-sm btn-light border" onClick={() => applyZoom(Math.max(tMin, tMax - 24), tMax)}>Last 24h</button>
                    </div>
                  </div>
                </div>
              )}

              {/* Column roles & PELT settings card */}
              <div className="card">
                <div className="card-header">
                  <h2 className="h6 mb-0"><i className="bi bi-sliders2 me-2" aria-hidden="true" />Columns &amp; segmentation</h2>
                </div>
                <div className="card-body">
                  <div className="row g-2 mb-2">
                    <div className="col-6">
                      <label className="form-label small mb-1" htmlFor="tl-col-patient">Patient</label>
                      <select
                        id="tl-col-patient"
                        className="form-select form-select-sm"
                        value={spec.patient}
                        onChange={(e) => setSpec({ ...spec, patient: e.target.value, patient_id: null })}
                      >
                        {names.map((n) => <option key={n} value={n}>{n}</option>)}
                      </select>
                    </div>
                    <div className="col-6">
                      <label className="form-label small mb-1" htmlFor="tl-col-time">Time</label>
                      <select
                        id="tl-col-time"
                        className="form-select form-select-sm"
                        value={spec.time}
                        onChange={(e) => setSpec({ ...spec, time: e.target.value })}
                      >
                        {names.map((n) => <option key={n} value={n}>{n}</option>)}
                      </select>
                    </div>
                    <div className="col-6">
                      <label className="form-label small mb-1" htmlFor="tl-unit">Time unit</label>
                      <select
                        id="tl-unit"
                        className="form-select form-select-sm"
                        value={spec.time_unit}
                        onChange={(e) => setSpec({ ...spec, time_unit: e.target.value as TimelineSpec['time_unit'] })}
                      >
                        <option value="minutes">Minutes</option>
                        <option value="hours">Hours</option>
                        <option value="days">Days</option>
                      </select>
                    </div>
                    <div className="col-6">
                      <label className="form-label small mb-1" htmlFor="tl-min-seg">Min PELT seg.</label>
                      <input
                        id="tl-min-seg"
                        type="number"
                        min={2}
                        max={20}
                        step={1}
                        className="form-control form-control-sm"
                        value={spec.min_segment}
                        onChange={(e) => setSpec({ ...spec, min_segment: Math.max(2, Math.floor(Number(e.target.value) || 4)) })}
                      />
                    </div>
                  </div>
                  <hr className="my-2" />
                  <div className="small fw-semibold mb-1">Vitals</div>
                  <RoleChecks
                    idPrefix="tl-v"
                    options={numericCandidates}
                    chosen={spec.vitals}
                    onChange={(vitals) => setSpec({ ...spec, vitals, labs: spec.labs.filter((c) => !vitals.includes(c)) })}
                  />
                  <div className="small fw-semibold mt-2 mb-1">Labs</div>
                  <RoleChecks
                    idPrefix="tl-l"
                    options={numericCandidates}
                    chosen={spec.labs}
                    onChange={(labs) => setSpec({ ...spec, labs, vitals: spec.vitals.filter((c) => !labs.includes(c)) })}
                  />
                  <div className="small fw-semibold mt-2 mb-1">Events &amp; interventions</div>
                  <RoleChecks
                    idPrefix="tl-e"
                    options={candidates}
                    chosen={spec.events}
                    onChange={(events) => setSpec({ ...spec, events, states: spec.states.filter((c) => !events.includes(c)) })}
                  />
                  <div className="small fw-semibold mt-2 mb-1">Clinical states</div>
                  <RoleChecks
                    idPrefix="tl-s"
                    options={candidates}
                    chosen={spec.states}
                    onChange={(states) => setSpec({ ...spec, states, events: spec.events.filter((c) => !states.includes(c)) })}
                  />
                </div>
              </div>
            </div>
          </div>

          {/* Right results panel */}
          <div className="col-xl-9 min-w-0">
            {error && <div className="alert alert-danger small">{error}</div>}
            {report && res && (
              <>
                {res.warnings.map((w) => (
                  <div key={w} className="alert alert-warning small py-2">{w}</div>
                ))}

                {/* Top KPI row */}
                <div className="row g-3 mb-3">
                  <div className="col-6 col-lg-3">
                    <Stat
                      label="Selected patient"
                      value={res.patient_id}
                      hint={`${res.observations} obs · ${hrs(res.span_hours)}`}
                      icon="bi-person-lines-fill"
                    />
                  </div>
                  <div className="col-6 col-lg-3">
                    {res.peak_news2 !== null && res.peak_news2 !== undefined ? (
                      <Stat
                        label="Peak NEWS2"
                        value={res.peak_news2}
                        hint={res.peak_risk ? `Risk band: ${RISK_LABEL[res.peak_risk]}` : 'Aggregate NEWS2'}
                        icon="bi-activity"
                        accent={res.peak_risk === 'high' ? 'var(--viz-critical)' : undefined}
                      />
                    ) : (
                      <Stat
                        label="Out-of-range readings"
                        value={totalOutOfRange}
                        hint={`Across ${res.tracks.length} tracks`}
                        icon="bi-exclamation-circle"
                      />
                    )}
                  </div>
                  <div className="col-6 col-lg-3">
                    <Stat
                      label="Change points"
                      value={totalChangePoints}
                      hint={`PELT shifts (min seg ${report.spec.min_segment})`}
                      icon="bi-bezier2"
                    />
                  </div>
                  <div className="col-6 col-lg-3">
                    <Stat
                      label="Events & landmarks"
                      value={res.events.length}
                      hint={res.landmarks.length > 0 ? `${atRiskLandmarks} of ${res.landmarks.length} landmarks at risk` : `${res.n_patients} patients in cohort`}
                      icon="bi-signpost-2"
                    />
                  </div>
                </div>

                {/* View tabs */}
                <ul className="nav nav-tabs mb-3" role="tablist">
                  <li className="nav-item" role="presentation">
                    <button type="button" role="tab" className={`nav-link ${tab === 'timeline' ? 'active' : ''}`} aria-selected={tab === 'timeline'} onClick={() => setTab('timeline')}>
                      <i className="bi bi-graph-up me-1" aria-hidden="true" />Timeline
                    </button>
                  </li>
                  <li className="nav-item" role="presentation">
                    <button type="button" role="tab" className={`nav-link ${tab === 'roster' ? 'active' : ''}`} aria-selected={tab === 'roster'} onClick={() => setTab('roster')}>
                      <i className="bi bi-people me-1" aria-hidden="true" />Patient roster ({res.patients.length})
                    </button>
                  </li>
                  <li className="nav-item" role="presentation">
                    <button type="button" role="tab" className={`nav-link ${tab === 'tables' ? 'active' : ''}`} aria-selected={tab === 'tables'} onClick={() => setTab('tables')}>
                      <i className="bi bi-table me-1" aria-hidden="true" />Tables &amp; export
                    </button>
                  </li>
                  <li className="nav-item" role="presentation">
                    <button type="button" role="tab" className={`nav-link ${tab === 'trace' ? 'active' : ''}`} aria-selected={tab === 'trace'} onClick={() => setTab('trace')}>
                      <i className="bi bi-eye me-1" aria-hidden="true" />GlassBox trace
                    </button>
                  </li>
                </ul>

                {tab === 'timeline' && (
                  <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
                    <section className="card" aria-labelledby="tl-chart-h">
                      <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                        <h2 className="h6 mb-0" id="tl-chart-h">
                          <i className="bi bi-person-lines-fill me-2 text-primary" aria-hidden="true" />
                          Clinical timeline: {res.patient_id}
                        </h2>
                        <div className="d-flex flex-wrap gap-1 align-items-center">
                          {res.tracks.map((tr) => {
                            const active = !hiddenTracks.includes(tr.column);
                            return (
                              <button
                                key={tr.column}
                                type="button"
                                className={`btn btn-sm chip-toggle ${active ? 'btn-primary' : 'btn-outline-secondary'}`}
                                aria-pressed={active}
                                onClick={() =>
                                  setHiddenTracks((prev) =>
                                    prev.includes(tr.column) ? prev.filter((x) => x !== tr.column) : [...prev, tr.column],
                                  )
                                }
                              >
                                {tr.column}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                      <div className="card-body">
                        <Figure
                          title={`Patient ${res.patient_id} clinical course (${hrs(zStart)} – ${hrs(zEnd)})`}
                          filename={`patient_timeline_${slug(res.patient_id)}_${shortHash(report.report_id)}`}
                          caption="Aligned multi-lane clinical timeline sharing one time axis. Green bands indicate built-in adult reference ranges; red/amber rings mark out-of-range measurements; purple dashed lines mark PELT mean shifts. Hover anywhere on the chart to inspect synchronized values across all lanes."
                        >
                          <PatientTimelineChart
                            result={res}
                            window={zoom}
                            visibleColumns={visibleTrackNames}
                            label={`Clinical timeline for patient ${res.patient_id}`}
                          />
                        </Figure>
                      </div>
                    </section>

                    {res.landmarks.length > 0 && (
                      <section className="card" aria-labelledby="tl-lm-h">
                        <div className="card-header">
                          <h2 className="h6 mb-0" id="tl-lm-h">
                            <i className="bi bi-signpost-2 me-2 text-primary" aria-hidden="true" />
                            Landmark risk-window context
                          </h2>
                        </div>
                        <div className="card-body">
                          <div className="table-responsive">
                            <table className="table table-sm small mb-0 stat-figure">
                              <thead>
                                <tr>
                                  <th scope="col">Landmark</th>
                                  <th scope="col">Horizon</th>
                                  <th scope="col">At risk</th>
                                  <th scope="col">Status</th>
                                  <th scope="col">Event time</th>
                                  <th scope="col">Last observation</th>
                                </tr>
                              </thead>
                              <tbody>
                                {res.landmarks.map((lm) => (
                                  <tr key={lm.landmark_hours}>
                                    <td>{hrs(lm.landmark_hours)}</td>
                                    <td>+{hrs(lm.horizon_hours)}</td>
                                    <td>{lm.at_risk ? 'Yes' : 'No'}</td>
                                    <td>
                                      <span className={`badge ${LANDMARK_STATUS_CLASS[lm.status]}`}>
                                        {LANDMARK_STATUS_LABEL[lm.status]}
                                      </span>
                                    </td>
                                    <td>{lm.event_hours !== null && lm.event_hours !== undefined ? hrs(lm.event_hours) : '—'}</td>
                                    <td>{lm.last_observation_hours !== null && lm.last_observation_hours !== undefined ? hrs(lm.last_observation_hours) : '—'}</td>
                                  </tr>
                                ))}
                              </tbody>
                            </table>
                          </div>
                        </div>
                      </section>
                    )}

                    {res.events.length > 0 && (
                      <section className="card" aria-labelledby="tl-ev-h">
                        <div className="card-header">
                          <h2 className="h6 mb-0" id="tl-ev-h">
                            <i className="bi bi-flag me-2 text-primary" aria-hidden="true" />
                            Event &amp; state-change strip ({res.events.length})
                          </h2>
                        </div>
                        <div className="card-body">
                          <div className="d-flex flex-wrap gap-2">
                            {res.events.map((ev, idx) => (
                              <div key={`${ev.time_hours}-${ev.column}-${idx}`} className="border rounded px-2 py-1 small bg-body-tertiary">
                                <span className={`badge me-1 ${EVENT_KIND_CLASS[ev.kind]}`}>{EVENT_KIND_LABEL[ev.kind]}</span>
                                <span className="fw-semibold">{ev.label}</span>
                                <span className="text-body-secondary ms-1">at {hrs(ev.time_hours)}</span>
                              </div>
                            ))}
                          </div>
                        </div>
                      </section>
                    )}

                    <div className="alert alert-light border small py-2 mb-0">
                      <i className="bi bi-info-circle me-1" aria-hidden="true" />
                      Descriptive timeline of recorded observations; does not alert, recommend treatment, or replace clinical judgement.
                    </div>
                  </div>
                )}

                {tab === 'roster' && (
                  <section className="card" aria-labelledby="tl-roster-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="tl-roster-h">
                        <i className="bi bi-people me-2 text-primary" aria-hidden="true" />
                        Cohort patient roster
                      </h2>
                      <select
                        className="form-select form-select-sm w-auto"
                        aria-label="Sort patient roster"
                        value={rosterSort}
                        onChange={(e) => setRosterSort(e.target.value as RosterSort)}
                      >
                        <option value="acuity">Highest acuity first</option>
                        <option value="events">Most events first</option>
                        <option value="oor">Most out-of-range first</option>
                        <option value="span">Longest stay first</option>
                        <option value="id">By patient ID</option>
                      </select>
                    </div>
                    <div className="card-body">
                      <TableButtons report={report} table="patients" name={`timeline_patients_${shortHash(report.report_id)}`} />
                      <div className="table-responsive" style={{ maxHeight: 480 }}>
                        <table className="table table-sm table-hover small mb-0 stat-figure">
                          <thead className="sticky-top bg-body">
                            <tr>
                              <th scope="col">Patient</th>
                              <th scope="col">Obs</th>
                              <th scope="col">Span</th>
                              <th scope="col">Peak NEWS2</th>
                              <th scope="col">Peak risk</th>
                              <th scope="col">Events</th>
                              <th scope="col">Out of range</th>
                              <th scope="col">Baseline</th>
                            </tr>
                          </thead>
                          <tbody>
                            {sortedRoster.map((p) => {
                              const active = p.patient_id === res.patient_id;
                              return (
                                <tr
                                  key={p.patient_id}
                                  className={active ? 'table-active' : ''}
                                  style={{ cursor: 'pointer' }}
                                  onClick={() => selectPatient(p.patient_id, true)}
                                >
                                  <td>
                                    <button
                                      type="button"
                                      className="btn btn-link btn-sm p-0 fw-semibold"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        selectPatient(p.patient_id, true);
                                      }}
                                    >
                                      {p.patient_id}
                                    </button>
                                  </td>
                                  <td>{p.observations}</td>
                                  <td>{hrs(p.span_hours)}</td>
                                  <td className="fw-semibold">{p.peak_news2 ?? '—'}</td>
                                  <td><RiskBadge risk={p.peak_risk} /></td>
                                  <td>{p.event_count}</td>
                                  <td>{p.out_of_range_count}</td>
                                  <td className="text-body-secondary">
                                    {p.baseline.length ? p.baseline.map((kv) => `${kv.key}=${kv.value}`).join(', ') : '—'}
                                  </td>
                                </tr>
                              );
                            })}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  </section>
                )}

                {tab === 'tables' && (
                  <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
                    <section className="card" aria-labelledby="tl-tracks-tbl">
                      <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                        <h2 className="h6 mb-0" id="tl-tracks-tbl">
                          <i className="bi bi-list-ul me-2 text-primary" aria-hidden="true" />
                          Tracks summary ({res.tracks.length})
                        </h2>
                        <button
                          type="button"
                          className="btn btn-sm btn-outline-primary"
                          onClick={() => download(`timeline_${slug(res.patient_id)}_${shortHash(report.report_id)}.md`, engine.timelineMarkdown(report), 'text/markdown')}
                        >
                          <i className="bi bi-markdown me-1" aria-hidden="true" />Full Markdown report
                        </button>
                      </div>
                      <div className="card-body">
                        <TableButtons report={report} table="tracks" name={`timeline_tracks_${slug(res.patient_id)}`} />
                        <div className="table-responsive">
                          <table className="table table-sm small mb-0 stat-figure">
                            <thead>
                              <tr>
                                <th scope="col">Column</th>
                                <th scope="col">Role</th>
                                <th scope="col">N</th>
                                <th scope="col">Min</th>
                                <th scope="col">Max</th>
                                <th scope="col">Last</th>
                                <th scope="col">Ref. range</th>
                                <th scope="col">Out of range</th>
                                <th scope="col">PELT shifts</th>
                              </tr>
                            </thead>
                            <tbody>
                              {res.tracks.map((tr) => (
                                <tr key={tr.column}>
                                  <td className="fw-semibold">{tr.column}</td>
                                  <td><span className="badge text-bg-light border text-body">{tr.role}</span></td>
                                  <td>{tr.points.length}</td>
                                  <td>{tr.min !== null && tr.min !== undefined ? fmt(tr.min, 3) : '—'}</td>
                                  <td>{tr.max !== null && tr.max !== undefined ? fmt(tr.max, 3) : '—'}</td>
                                  <td>{tr.last !== null && tr.last !== undefined ? fmt(tr.last, 3) : '—'}</td>
                                  <td>
                                    {tr.reference_range
                                      ? `${tr.reference_range.low}–${tr.reference_range.high} ${tr.reference_range.unit}`
                                      : '—'}
                                  </td>
                                  <td className={tr.out_of_range > 0 ? 'text-danger fw-semibold' : ''}>{tr.out_of_range}</td>
                                  <td>
                                    {tr.change_points_hours.length
                                      ? tr.change_points_hours.map((h) => hrs(h)).join(', ')
                                      : '—'}
                                  </td>
                                </tr>
                              ))}
                            </tbody>
                          </table>
                        </div>
                      </div>
                    </section>

                    <section className="card" aria-labelledby="tl-events-tbl">
                      <div className="card-header">
                        <h2 className="h6 mb-0" id="tl-events-tbl">
                          <i className="bi bi-flag me-2 text-primary" aria-hidden="true" />
                          Events &amp; state changes ({res.events.length})
                        </h2>
                      </div>
                      <div className="card-body">
                        <TableButtons report={report} table="events" name={`timeline_events_${slug(res.patient_id)}`} />
                        {res.events.length === 0 ? (
                          <p className="small text-body-secondary mb-0">No event, intervention, or state-change markers recorded for this patient.</p>
                        ) : (
                          <div className="table-responsive">
                            <table className="table table-sm small mb-0 stat-figure">
                              <thead>
                                <tr>
                                  <th scope="col">Time</th>
                                  <th scope="col">Kind</th>
                                  <th scope="col">Column</th>
                                  <th scope="col">Label</th>
                                </tr>
                              </thead>
                              <tbody>
                                {res.events.map((ev, idx) => (
                                  <tr key={`${ev.time_hours}-${ev.column}-${idx}`}>
                                    <td className="text-nowrap">{ev.timestamp ? `${ev.timestamp} (${hrs(ev.time_hours)})` : hrs(ev.time_hours)}</td>
                                    <td><span className={`badge ${EVENT_KIND_CLASS[ev.kind]}`}>{EVENT_KIND_LABEL[ev.kind]}</span></td>
                                    <td><code>{ev.column}</code></td>
                                    <td>{ev.label}</td>
                                  </tr>
                                ))}
                              </tbody>
                            </table>
                          </div>
                        )}
                      </div>
                    </section>
                  </div>
                )}

                {tab === 'trace' && (
                  <>
                    <p className="small text-body-secondary">
                      Each step with its parameters and the Rust source that computed it. Also in <Link to="/app/glassbox">GlassBox</Link>.
                    </p>
                    <TraceView key={report.report_id} steps={report.trace.steps} />
                  </>
                )}
              </>
            )}
          </div>
        </div>
      )}
    </>
  );
}
