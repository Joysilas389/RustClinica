import { useEffect, useMemo, useState } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { AutoMlLeaderboardChart } from '../../components/charts';
import { download, fmt, shortHash } from '../../lib/format';
import type { AutoMlObjective, AutoMlReport, AutoMlSpec, CandidateResult, SearchPreset, TableFormat } from '../../lib/types';

// Clinical AutoML workspace (ADR 0019): leakage-safe multi-family model search,
// calibration- and fairness-aware ranking, and strictly advisory governance UX.
// All computation runs in crates/rustclinica-engine::automl via WASM.

const OBJECTIVE_LABELS: Record<AutoMlObjective, string> = {
  clinical_composite: 'Clinical composite (AUROC + Brier + Cal slope)',
  auroc: 'CV AUROC (discrimination)',
  brier: 'CV Brier (1 − Brier)',
};

const PRESET_LABELS: Record<SearchPreset, string> = {
  quick: 'Quick (6 candidates · fast in browser)',
  standard: 'Standard (10 candidates)',
  thorough: 'Thorough (14 candidates)',
};

const FAMILY_BADGE: Record<string, string> = {
  'Logistic regression': 'text-bg-primary',
  'Elastic net': 'text-bg-info',
  'Decision tree': 'text-bg-success',
  'Random forest': 'text-bg-warning',
  'Gradient boosting': 'text-bg-secondary',
  'Neural network': 'text-bg-dark',
};

const nextFrame = () => new Promise((r) => setTimeout(r, 30));

function TableExportButtons({ report, name }: { report: AutoMlReport; name: string }) {
  const [copied, setCopied] = useState(false);
  const exp = (format: TableFormat, ext: string, type: string) =>
    download(`${name}.${ext}`, engine.automlTableExport(report, format), type);
  const copy = async () => {
    const html = engine.automlTableExport(report, 'html');
    try {
      await navigator.clipboard.write([
        new ClipboardItem({
          'text/html': new Blob([html], { type: 'text/html' }),
          'text/plain': new Blob([engine.automlTableExport(report, 'csv')], { type: 'text/plain' }),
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
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('markdown', 'md', 'text/markdown')}>Markdown</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('html', 'html', 'text/html')}>HTML</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('latex', 'tex', 'application/x-tex')}>LaTeX</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('csv', 'csv', 'text/csv')}>CSV</button>
    </div>
  );
}

type TabId = 'leaderboard' | 'tables' | 'trace';

export default function AutoMl() {
  const { dataset, inspection, config, setConfig, engineState, loadSample } = useStore();
  const navigate = useNavigate();

  const [spec, setSpec] = useState<AutoMlSpec | null>(null);
  const [report, setReport] = useState<AutoMlReport | null>(null);
  const [lastRunSpec, setLastRunSpec] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<TabId>('leaderboard');

  const columns = useMemo(() => inspection?.profile.column_profiles ?? [], [inspection]);
  const columnNames = useMemo(() => columns.map((c) => c.name), [columns]);

  // Initialize default AutoML specification whenever the loaded dataset changes.
  useEffect(() => {
    setReport(null);
    setLastRunSpec(null);
    setError(null);
    setTab('leaderboard');
    if (!dataset) {
      setSpec(null);
      return;
    }
    const suggested = engine.suggestAutoMl(dataset.data);
    if (suggested) {
      // Default to 'quick' preset in browser WASM for responsive interactive search.
      setSpec({ ...suggested, preset: 'quick' });
      return;
    }
    if (inspection) {
      const s = inspection.suggested_config;
      setSpec({
        outcome: s.target,
        positive_class: s.positive_label,
        id_columns: s.id_columns,
        group_column: s.group_column ?? null,
        sensitive_columns: (s.subgroups ?? []).map((g) => g.column),
        cv_folds: 5,
        seed: 42,
        preset: 'quick',
        objective: 'clinical_composite',
        include_neural_net: true,
        custom_candidates: [],
      });
    } else {
      setSpec(null);
    }
  }, [dataset, inspection]);

  // Candidate positive-class values for the selected outcome column.
  const positiveOptions = useMemo(() => {
    if (!spec) return [];
    const col = columns.find((c) => c.name === spec.outcome);
    if (!col) return [];
    const vals = col.top_values.map(([v]) => v);
    if (spec.positive_class && !vals.includes(spec.positive_class)) {
      return [spec.positive_class, ...vals];
    }
    return vals;
  }, [columns, spec]);

  const handleOutcomeChange = (nextOutcome: string) => {
    if (!spec) return;
    const col = columns.find((c) => c.name === nextOutcome);
    const vals = col ? col.top_values.map(([v]) => v) : [];
    const preferred = vals.find((v) => ['1', 'yes', 'true', 'positive', 'event'].includes(v.toLowerCase())) ?? vals[0] ?? '1';
    setSpec({
      ...spec,
      outcome: nextOutcome,
      positive_class: preferred,
      group_column: spec.group_column === nextOutcome ? null : spec.group_column,
    });
  };

  const runSearch = async () => {
    if (!dataset || !spec || engineState !== 'ready') return;
    setRunning(true);
    setError(null);
    await nextFrame();
    try {
      const r = engine.analyzeAutoMl(dataset.data, spec);
      setReport(r);
      setLastRunSpec(JSON.stringify(spec));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  };

  const sendToExperiment = (row: CandidateResult) => {
    if (config) {
      setConfig({ ...config, model: row.config });
    }
    navigate('/app/experiment');
  };

  if (!dataset) {
    return (
      <>
        <PageHeader
          icon="bi-stars"
          title="Clinical AutoML"
          subtitle="Leakage-safe multi-family model search with calibration- and fairness-aware ranking and strictly advisory governance."
        />
        <EmptyState icon="bi-stars" title="Load a clinical dataset for AutoML" to="/app/data" cta="Open Data Studio">
          Compare logistic regression, elastic net, decision trees, random forests, gradient boosting, and clinical neural networks on one shared leakage-safe cross-validation pipeline.
        </EmptyState>
        <div className="d-flex flex-wrap justify-content-center gap-2 mt-3">
          <button type="button" className="btn btn-primary btn-sm" disabled={engineState !== 'ready'} onClick={loadSample}>
            <i className="bi bi-database-fill-add me-1" aria-hidden="true" />Load synthetic clinical dataset
          </button>
        </div>
      </>
    );
  }

  const res = report?.result ?? null;
  const topCandidate = res && res.leaderboard.length > 0 ? res.leaderboard[res.recommended_index] ?? res.leaderboard[0] : null;
  const specDirty = Boolean(report && spec && lastRunSpec && JSON.stringify(spec) !== lastRunSpec);

  return (
    <>
      <PageHeader
        icon="bi-stars"
        title="Clinical AutoML"
        subtitle={<>Governed multi-family model search on <span className="fw-semibold">{dataset.name}</span>, computed in Rust</>}
        actions={report && (
          <>
            <button
              type="button"
              className="btn btn-outline-secondary"
              onClick={() => download(`automl_${shortHash(report.report_id)}.md`, engine.automlMarkdown(report), 'text/markdown')}
            >
              <i className="bi bi-markdown me-1" aria-hidden="true" />Report
            </button>
            <button
              type="button"
              className="btn btn-outline-secondary"
              onClick={() => download('automl_spec.json', JSON.stringify(report.spec, null, 2))}
              title="Run the same search from the CLI: rustclinica automl data.csv automl_spec.json"
            >
              <i className="bi bi-filetype-json me-1" aria-hidden="true" />Spec
            </button>
          </>
        )}
      />

      {!spec ? (
        <EmptyState icon="bi-table" title="No binary outcome column detected" to="/app/data" cta="Inspect dataset">
          Clinical AutoML requires a tabular dataset with a binary outcome column and at least one predictor column.
        </EmptyState>
      ) : (
        <div className="row g-3">
          {/* Left configuration panel */}
          <div className="col-xl-3">
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              <div className="card">
                <div className="card-header">
                  <h2 className="h6 mb-0"><i className="bi bi-sliders2 me-2" aria-hidden="true" />Search configuration</h2>
                </div>
                <div className="card-body">
                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="am-outcome">Outcome column</label>
                    <select
                      id="am-outcome"
                      className="form-select form-select-sm"
                      value={spec.outcome}
                      onChange={(e) => handleOutcomeChange(e.target.value)}
                    >
                      {columnNames.map((n) => (
                        <option key={n} value={n}>{n}</option>
                      ))}
                    </select>
                  </div>

                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="am-pos">Positive class</label>
                    {positiveOptions.length > 0 ? (
                      <select
                        id="am-pos"
                        className="form-select form-select-sm"
                        value={spec.positive_class}
                        onChange={(e) => setSpec({ ...spec, positive_class: e.target.value })}
                      >
                        {positiveOptions.map((v) => (
                          <option key={v} value={v}>{v}</option>
                        ))}
                      </select>
                    ) : (
                      <input
                        id="am-pos"
                        type="text"
                        className="form-control form-control-sm"
                        value={spec.positive_class}
                        onChange={(e) => setSpec({ ...spec, positive_class: e.target.value })}
                      />
                    )}
                  </div>

                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="am-group">Patient / cluster group column</label>
                    <select
                      id="am-group"
                      className="form-select form-select-sm"
                      value={spec.group_column ?? ''}
                      onChange={(e) => setSpec({ ...spec, group_column: e.target.value || null })}
                    >
                      <option value="">None (stratified split &amp; CV)</option>
                      {columnNames
                        .filter((n) => n !== spec.outcome)
                        .map((n) => (
                          <option key={n} value={n}>{n}</option>
                        ))}
                    </select>
                  </div>

                  <hr className="my-2" />

                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="am-preset">Search preset</label>
                    <select
                      id="am-preset"
                      className="form-select form-select-sm"
                      value={spec.preset}
                      onChange={(e) => setSpec({ ...spec, preset: e.target.value as SearchPreset })}
                    >
                      {(Object.keys(PRESET_LABELS) as SearchPreset[]).map((p) => (
                        <option key={p} value={p}>{PRESET_LABELS[p]}</option>
                      ))}
                    </select>
                  </div>

                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="am-obj">Clinical objective</label>
                    <select
                      id="am-obj"
                      className="form-select form-select-sm"
                      value={spec.objective}
                      onChange={(e) => setSpec({ ...spec, objective: e.target.value as AutoMlObjective })}
                    >
                      {(Object.keys(OBJECTIVE_LABELS) as AutoMlObjective[]).map((o) => (
                        <option key={o} value={o}>{OBJECTIVE_LABELS[o]}</option>
                      ))}
                    </select>
                  </div>

                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="am-folds">CV folds (3–10)</label>
                    <input
                      id="am-folds"
                      type="number"
                      min={3}
                      max={10}
                      step={1}
                      className="form-control form-control-sm"
                      value={spec.cv_folds}
                      onChange={(e) => {
                        const v = Math.floor(Number(e.target.value) || 5);
                        setSpec({ ...spec, cv_folds: Math.max(3, Math.min(10, v)) });
                      }}
                    />
                  </div>

                  <div className="form-check mb-3">
                    <input
                      id="am-nn"
                      className="form-check-input"
                      type="checkbox"
                      checked={spec.include_neural_net}
                      onChange={(e) => setSpec({ ...spec, include_neural_net: e.target.checked })}
                    />
                    <label className="form-check-label small" htmlFor="am-nn">
                      Include clinical neural net (MLP)
                    </label>
                  </div>

                  <button
                    type="button"
                    className="btn btn-primary w-100"
                    disabled={running || engineState !== 'ready'}
                    onClick={runSearch}
                  >
                    {running ? (
                      <>
                        <span className="spinner-border spinner-border-sm me-2" role="status" aria-hidden="true" />
                        Running AutoML search…
                      </>
                    ) : (
                      <>
                        <i className="bi bi-play-fill me-1" aria-hidden="true" />
                        Run AutoML search
                      </>
                    )}
                  </button>

                  {specDirty && !running && (
                    <p className="small text-body-secondary mt-2 mb-0">
                      Settings changed — click <strong>Run AutoML search</strong> to update results.
                    </p>
                  )}
                </div>
              </div>
            </div>
          </div>

          {/* Right results panel */}
          <div className="col-xl-9 min-w-0">
            {error && <div className="alert alert-danger small">{error}</div>}

            {!report && !running && (
              <div className="card">
                <div className="card-body py-4">
                  <div className="d-flex align-items-start gap-3">
                    <span className="page-icon flex-shrink-0" aria-hidden="true">
                      <i className="bi bi-stars" />
                    </span>
                    <div className="min-w-0">
                      <h2 className="h5 mb-1">Ready to evaluate candidate models</h2>
                      <p className="small text-body-secondary mb-3">
                        Every candidate shares the exact same data cleaning, {spec.group_column ? `patient-grouped (${spec.group_column})` : 'stratified'} train/test split, and per-fold preprocessing refit so no validation or test information leaks.
                        Ranking is strictly advisory — select any candidate to send it to Experiment Design for full review.
                      </p>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={engineState !== 'ready'}
                        onClick={runSearch}
                      >
                        <i className="bi bi-play-fill me-1" aria-hidden="true" />Run AutoML search
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            )}

            {report && res && (
              <>
                {/* Mandatory Advisory Governance Notice */}
                <div className="alert alert-info small d-flex align-items-start gap-2 mb-3" role="note">
                  <i className="bi bi-shield-exclamation fs-5 flex-shrink-0 mt-1" aria-hidden="true" />
                  <div className="min-w-0">
                    <div className="fw-semibold mb-1">Advisory Governance Notice</div>
                    <div>{res.governance_notice}</div>
                  </div>
                </div>

                {res.warnings.map((w) => (
                  <div key={w} className="alert alert-warning small py-2">{w}</div>
                ))}

                {/* Top KPI row */}
                <div className="row g-3 mb-3">
                  <div className="col-6 col-lg-3">
                    <Stat
                      label="Recommended candidate"
                      value={topCandidate ? topCandidate.name : '—'}
                      hint={topCandidate ? `${topCandidate.family} · score ${fmt(topCandidate.objective_score, 3)}` : 'No candidates'}
                      icon="bi-award"
                    />
                  </div>
                  <div className="col-6 col-lg-3">
                    <Stat
                      label="CV AUROC ± SD"
                      value={topCandidate ? `${fmt(topCandidate.cv_auroc, 3)} ± ${fmt(topCandidate.cv_auroc_sd, 3)}` : '—'}
                      hint={topCandidate ? `Test AUROC ${fmt(topCandidate.test_auroc, 3)} · ${res.cv_folds}-fold ${res.grouped ? 'grouped' : 'stratified'}` : undefined}
                      icon="bi-graph-up"
                    />
                  </div>
                  <div className="col-6 col-lg-3">
                    <Stat
                      label="CV Brier & cal slope"
                      value={topCandidate ? `${fmt(topCandidate.cv_brier, 3)} / ${fmt(topCandidate.cv_cal_slope, 2)}` : '—'}
                      hint={topCandidate ? `CV ECE ${fmt(topCandidate.cv_ece, 3)} · ideal slope 1.00` : undefined}
                      icon="bi-bullseye"
                    />
                  </div>
                  <div className="col-6 col-lg-3">
                    <Stat
                      label="Candidates evaluated"
                      value={res.n_candidates}
                      hint={`${res.n_rows} rows · ${res.n_features} features`}
                      icon="bi-layers"
                    />
                  </div>
                </div>

                {/* View tabs */}
                <ul className="nav nav-tabs mb-3" role="tablist">
                  <li className="nav-item" role="presentation">
                    <button
                      type="button"
                      role="tab"
                      className={`nav-link ${tab === 'leaderboard' ? 'active' : ''}`}
                      aria-selected={tab === 'leaderboard'}
                      onClick={() => setTab('leaderboard')}
                    >
                      <i className="bi bi-bar-chart-steps me-1" aria-hidden="true" />Leaderboard
                    </button>
                  </li>
                  <li className="nav-item" role="presentation">
                    <button
                      type="button"
                      role="tab"
                      className={`nav-link ${tab === 'tables' ? 'active' : ''}`}
                      aria-selected={tab === 'tables'}
                      onClick={() => setTab('tables')}
                    >
                      <i className="bi bi-table me-1" aria-hidden="true" />Tables &amp; export
                    </button>
                  </li>
                  <li className="nav-item" role="presentation">
                    <button
                      type="button"
                      role="tab"
                      className={`nav-link ${tab === 'trace' ? 'active' : ''}`}
                      aria-selected={tab === 'trace'}
                      onClick={() => setTab('trace')}
                    >
                      <i className="bi bi-eye me-1" aria-hidden="true" />GlassBox trace
                    </button>
                  </li>
                </ul>

                {tab === 'leaderboard' && (
                  <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
                    <section className="card" aria-labelledby="am-chart-h">
                      <div className="card-header">
                        <h2 className="h6 mb-0" id="am-chart-h">
                          <i className="bi bi-bar-chart-steps me-2 text-primary" aria-hidden="true" />
                          Candidate discrimination comparison
                        </h2>
                      </div>
                      <div className="card-body">
                        <Figure
                          title={`Clinical AutoML leaderboard (${res.n_candidates} candidates · ${res.cv_folds}-fold ${res.grouped ? 'grouped' : 'stratified'} CV)`}
                          filename={`automl_leaderboard_${shortHash(report.report_id)}`}
                          caption="Candidates ranked by the selected clinical objective. Solid circles and horizontal bars show cross-validated mean AUROC ± 1 SD; hollow diamonds show held-out test AUROC. Colours denote model family. Hover any row for calibration, fairness, and objective details."
                        >
                          <AutoMlLeaderboardChart
                            candidates={res.leaderboard}
                            recommendedIndex={res.recommended_index}
                            label="Clinical AutoML ranked candidate leaderboard"
                          />
                        </Figure>
                      </div>
                    </section>

                    <section className="card" aria-labelledby="am-rec-h">
                      <div className="card-header">
                        <h2 className="h6 mb-0" id="am-rec-h">
                          <i className="bi bi-clipboard2-check me-2 text-primary" aria-hidden="true" />
                          Advisory recommendation summary
                        </h2>
                      </div>
                      <div className="card-body">
                        <p className="small mb-0">{res.recommendation_summary}</p>
                      </div>
                    </section>

                    <section className="card" aria-labelledby="am-tbl-h">
                      <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                        <h2 className="h6 mb-0" id="am-tbl-h">
                          <i className="bi bi-list-ol me-2 text-primary" aria-hidden="true" />
                          Candidate leaderboard ({res.leaderboard.length})
                        </h2>
                        <span className="small text-body-secondary">
                          Objective: {OBJECTIVE_LABELS[res.objective]}
                        </span>
                      </div>
                      <div className="card-body">
                        <div className="table-responsive">
                          <table className="table table-sm table-hover align-middle small mb-0 stat-figure">
                            <thead>
                              <tr>
                                <th scope="col">Rank</th>
                                <th scope="col">Candidate</th>
                                <th scope="col">Family</th>
                                <th scope="col">CV AUROC (± SD)</th>
                                <th scope="col">Test AUROC</th>
                                <th scope="col">CV Brier</th>
                                <th scope="col">CV ECE</th>
                                <th scope="col">Cal slope</th>
                                <th scope="col">Fairness gap</th>
                                <th scope="col">Score</th>
                                <th scope="col" className="text-end">Action</th>
                              </tr>
                            </thead>
                            <tbody>
                              {res.leaderboard.map((row, idx) => {
                                const isTop = idx === res.recommended_index;
                                return (
                                  <tr key={`${row.rank}-${row.name}`} className={isTop ? 'table-primary' : undefined}>
                                    <td className="fw-semibold">#{row.rank}</td>
                                    <td>
                                      <div className="fw-semibold">{row.name}</div>
                                      {row.warnings.length > 0 && (
                                        <div className="text-warning-emphasis" style={{ fontSize: '0.78rem' }}>
                                          <i className="bi bi-exclamation-triangle me-1" aria-hidden="true" />
                                          {row.warnings[0]}
                                        </div>
                                      )}
                                    </td>
                                    <td>
                                      <span className={`badge ${FAMILY_BADGE[row.family] ?? 'text-bg-secondary'}`}>
                                        {row.family}
                                      </span>
                                    </td>
                                    <td className="text-nowrap">{fmt(row.cv_auroc, 3)} ± {fmt(row.cv_auroc_sd, 3)}</td>
                                    <td>{fmt(row.test_auroc, 3)}</td>
                                    <td>{fmt(row.cv_brier, 3)}</td>
                                    <td>{fmt(row.cv_ece, 3)}</td>
                                    <td>{fmt(row.cv_cal_slope, 2)}</td>
                                    <td>
                                      {row.fairness_max_auroc_gap !== null && row.fairness_max_auroc_gap !== undefined
                                        ? fmt(row.fairness_max_auroc_gap, 3)
                                        : '—'}
                                    </td>
                                    <td className="fw-semibold">{fmt(row.objective_score, 3)}</td>
                                    <td className="text-end">
                                      <button
                                        type="button"
                                        className="btn btn-sm btn-outline-primary text-nowrap"
                                        onClick={() => sendToExperiment(row)}
                                      >
                                        <i className="bi bi-sliders me-1" aria-hidden="true" />
                                        Send to Experiment Design
                                      </button>
                                    </td>
                                  </tr>
                                );
                              })}
                            </tbody>
                          </table>
                        </div>
                      </div>
                    </section>
                  </div>
                )}

                {tab === 'tables' && (
                  <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
                    <section className="card" aria-labelledby="am-exp-h">
                      <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                        <h2 className="h6 mb-0" id="am-exp-h">
                          <i className="bi bi-download me-2 text-primary" aria-hidden="true" />
                          Leaderboard table &amp; full report export
                        </h2>
                        <button
                          type="button"
                          className="btn btn-sm btn-outline-primary"
                          onClick={() => download(`automl_${shortHash(report.report_id)}.md`, engine.automlMarkdown(report), 'text/markdown')}
                        >
                          <i className="bi bi-markdown me-1" aria-hidden="true" />Full Markdown report
                        </button>
                      </div>
                      <div className="card-body">
                        <TableExportButtons report={report} name={`automl_leaderboard_${shortHash(report.report_id)}`} />
                        <p className="small text-body-secondary mb-2">
                          Report ID <code>{shortHash(report.report_id)}</code> · Results SHA-256 <code>{shortHash(report.results_sha256)}</code> · Engine {report.engine_version}
                        </p>
                        <pre className="code-block small mb-0" tabIndex={0}>
                          {engine.automlTableExport(report, 'markdown')}
                        </pre>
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
