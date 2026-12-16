import { useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { WorkflowDagChart } from '../../components/charts';
import { download, shortHash } from '../../lib/format';
import type {
  NodeKind,
  NodeStatus,
  TableFormat,
  WorkflowReport,
  WorkflowSpec,
  WorkflowValidation,
} from '../../lib/types';

// Visual Workflow Studio (ADR 0021): declarative clinical analysis DAGs validated and
// executed on the single RustClinica engine via WASM with full GlassBox provenance.

type PresetId = 'clinical_prediction' | 'governed_automl' | 'longitudinal_landmark' | 'omics_biomarker';
type TabId = 'dag' | 'stages' | 'export' | 'trace';

const PRESET_OPTIONS: { id: PresetId; label: string; sampleHint: string }[] = [
  {
    id: 'clinical_prediction',
    label: 'Clinical prediction & fairness audit',
    sampleHint: 'Works with the synthetic clinical cohort (deterioration)',
  },
  {
    id: 'governed_automl',
    label: 'Governed Clinical AutoML',
    sampleHint: 'Works with the synthetic clinical cohort (deterioration)',
  },
  {
    id: 'longitudinal_landmark',
    label: 'Longitudinal landmark prediction',
    sampleHint: 'Works with the synthetic inpatient longitudinal cohort',
  },
  {
    id: 'omics_biomarker',
    label: 'Proteomics biomarker discovery',
    sampleHint: 'Generates its own synthetic proteomics cohort; the loaded dataset is not linked',
  },
];

const KIND_LABELS: Record<NodeKind, string> = {
  data_source: 'Data source',
  data_quality: 'Data quality',
  table_one: 'Table 1',
  landmarks: 'Landmarks',
  train_evaluate: 'Train & evaluate',
  auto_ml: 'Clinical AutoML',
  fairness_audit: 'Fairness audit',
  omics_import: 'Omics import',
  omics_qc: 'Omics QC',
  omics_normalise: 'Omics normalisation',
  omics_association: 'Protein association',
  omics_risk_score: 'Protein risk score',
};

const STATUS_BADGE: Record<NodeStatus | 'idle', { label: string; cls: string }> = {
  succeeded: { label: 'Succeeded', cls: 'text-bg-success' },
  warning: { label: 'Warning', cls: 'text-bg-warning' },
  failed: { label: 'Failed', cls: 'text-bg-danger' },
  skipped: { label: 'Skipped', cls: 'text-bg-secondary' },
  idle: { label: 'Idle', cls: 'text-bg-secondary' },
};

const DEFAULT_GOVERNANCE_NOTICE =
  'Research workflow output only — RustClinica Visual Workflow Studio executes deterministic, auditable research pipelines and never auto-deploys models or produces clinical directives. Independent external validation, calibration review, subgroup fairness audit, and institutional governance approval are required before any clinical use.';

const nextFrame = () => new Promise((r) => setTimeout(r, 30));

function TableExportButtons({ report, name }: { report: WorkflowReport; name: string }) {
  const [copied, setCopied] = useState(false);
  const exp = (format: TableFormat, ext: string, type: string) =>
    download(`${name}.${ext}`, engine.workflowTableExport(report, format), type);
  const copy = async () => {
    const html = engine.workflowTableExport(report, 'html');
    try {
      await navigator.clipboard.write([
        new ClipboardItem({
          'text/html': new Blob([html], { type: 'text/html' }),
          'text/plain': new Blob([engine.workflowTableExport(report, 'csv')], { type: 'text/plain' }),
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

export default function Workflow() {
  const { dataset, engineState, loadSample, loadInpatientSample } = useStore();

  const [presetId, setPresetId] = useState<PresetId>('clinical_prediction');
  const [spec, setSpec] = useState<WorkflowSpec | null>(null);
  const [validation, setValidation] = useState<WorkflowValidation | null>(null);
  const [report, setReport] = useState<WorkflowReport | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<TabId>('dag');

  const applyPreset = (name: PresetId) => {
    setPresetId(name);
    setReport(null);
    setError(null);
    if (engineState !== 'ready') return;
    try {
      const s = engine.workflowPreset(name);
      setSpec(s);
      setValidation(engine.validateWorkflow(s));
      setSelectedId(s.nodes[0]?.id ?? null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  // Load initial preset once the WASM engine is ready.
  useEffect(() => {
    if (engineState !== 'ready' || spec) return;
    try {
      const s = engine.workflowPreset(presetId);
      setSpec(s);
      setValidation(engine.validateWorkflow(s));
      setSelectedId(s.nodes[0]?.id ?? null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, [engineState, spec, presetId]);

  // Clear previous execution report when the loaded dataset changes.
  useEffect(() => {
    setReport(null);
    setError(null);
  }, [dataset]);

  const updateNodeLabel = (id: string, nextLabel: string) => {
    if (!spec) return;
    const nextSpec: WorkflowSpec = {
      ...spec,
      nodes: spec.nodes.map((n) => (n.id === id ? { ...n, label: nextLabel } : n)),
    };
    setSpec(nextSpec);
    if (engineState === 'ready') {
      try {
        setValidation(engine.validateWorkflow(nextSpec));
      } catch {
        /* keep previous validation on unexpected error */
      }
    }
  };

  const handleRun = async () => {
    if (!dataset || !spec || engineState !== 'ready') return;
    setRunning(true);
    setError(null);
    await nextFrame();
    try {
      const r = engine.runWorkflow(dataset.data, spec);
      setReport(r);
      if (!selectedId || !spec.nodes.some((n) => n.id === selectedId)) {
        setSelectedId(spec.nodes[0]?.id ?? null);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  };

  if (!dataset) {
    return (
      <>
        <PageHeader
          icon="bi-diagram-3"
          title="Visual Workflow Studio"
          subtitle="Declarative clinical analysis DAGs validated and executed on the unified Rust engine with GlassBox provenance."
        />
        <EmptyState icon="bi-diagram-3" title="Load a clinical dataset to run a workflow" to="/app/data" cta="Open Data Studio">
          Select a clinical workflow preset (prediction &amp; fairness audit, governed AutoML, or longitudinal landmarks), inspect the DAG, and execute every stage reproducibly in your browser.
        </EmptyState>
        <div className="d-flex flex-wrap justify-content-center gap-2 mt-3">
          <button type="button" className="btn btn-primary btn-sm" disabled={engineState !== 'ready'} onClick={loadSample}>
            <i className="bi bi-database-fill-add me-1" aria-hidden="true" />Load clinical sample
          </button>
          <button type="button" className="btn btn-outline-primary btn-sm" disabled={engineState !== 'ready'} onClick={loadInpatientSample}>
            <i className="bi bi-activity me-1" aria-hidden="true" />Load inpatient sample
          </button>
        </div>
      </>
    );
  }

  const res = report?.result ?? null;
  const selectedNode = spec?.nodes.find((n) => n.id === selectedId) ?? spec?.nodes[0] ?? null;
  const selectedResult = selectedNode ? res?.nodes.find((r) => r.id === selectedNode.id) ?? null : null;
  const selectedStatus: NodeStatus | 'idle' = selectedResult ? selectedResult.status : 'idle';
  const presetMeta = PRESET_OPTIONS.find((p) => p.id === presetId);

  return (
    <>
      <PageHeader
        icon="bi-diagram-3"
        title="Visual Workflow Studio"
        subtitle={<>Visual clinical DAG on <span className="fw-semibold">{dataset.name}</span>, executed in Rust</>}
        actions={
          <>
            {spec && (
              <button
                type="button"
                className="btn btn-outline-secondary"
                onClick={() => download(`workflow_${presetId}.json`, JSON.stringify(spec, null, 2))}
                title="Run the same DAG from the CLI: rustclinica workflow run data.csv workflow.json"
              >
                <i className="bi bi-filetype-json me-1" aria-hidden="true" />Spec JSON
              </button>
            )}
            {report && (
              <button
                type="button"
                className="btn btn-outline-secondary"
                onClick={() => download(`workflow_${shortHash(report.report_id)}.md`, engine.workflowMarkdown(report), 'text/markdown')}
              >
                <i className="bi bi-markdown me-1" aria-hidden="true" />Report
              </button>
            )}
          </>
        }
      />

      {!spec ? (
        <div className="card">
          <div className="card-body small text-body-secondary">Initialising workflow engine…</div>
        </div>
      ) : (
        <div className="row g-3">
          {/* Left configuration & node inspector panel */}
          <div className="col-xl-3">
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              <div className="card">
                <div className="card-header">
                  <h2 className="h6 mb-0"><i className="bi bi-sliders2 me-2" aria-hidden="true" />Workflow setup</h2>
                </div>
                <div className="card-body">
                  <div className="mb-2">
                    <label className="form-label small mb-1" htmlFor="wf-preset">Clinical preset</label>
                    <select
                      id="wf-preset"
                      className="form-select form-select-sm"
                      value={presetId}
                      onChange={(e) => applyPreset(e.target.value as PresetId)}
                    >
                      {PRESET_OPTIONS.map((p) => (
                        <option key={p.id} value={p.id}>{p.label}</option>
                      ))}
                    </select>
                    {presetMeta && (
                      <div className="form-text">{presetMeta.sampleHint}</div>
                    )}
                  </div>

                  <p className="small text-body-secondary mb-2">{spec.description}</p>

                  <div className="d-flex flex-wrap gap-1 mb-3">
                    <button
                      type="button"
                      className="btn btn-sm btn-outline-secondary flex-grow-1"
                      disabled={engineState !== 'ready'}
                      onClick={loadSample}
                    >
                      Load clinical sample
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-outline-secondary flex-grow-1"
                      disabled={engineState !== 'ready'}
                      onClick={loadInpatientSample}
                    >
                      Load inpatient sample
                    </button>
                  </div>

                  {/* DAG validation status */}
                  {validation && (
                    <div className="mb-3">
                      {validation.valid ? (
                        <span className="badge text-bg-success d-inline-flex align-items-center gap-1">
                          <i className="bi bi-check-circle" aria-hidden="true" />
                          Valid DAG · {spec.nodes.length} stages
                        </span>
                      ) : (
                        <div className="alert alert-danger small py-2 mb-0">
                          <div className="fw-semibold mb-1">Invalid DAG</div>
                          <ul className="mb-0 ps-3">
                            {validation.errors.map((err) => <li key={err}>{err}</li>)}
                          </ul>
                        </div>
                      )}
                      {validation.warnings.length > 0 && (
                        <ul className="small text-warning-emphasis mt-2 mb-0 ps-3">
                          {validation.warnings.map((w) => <li key={w}>{w}</li>)}
                        </ul>
                      )}
                    </div>
                  )}

                  <button
                    type="button"
                    className="btn btn-primary w-100"
                    disabled={running || engineState !== 'ready' || !validation?.valid}
                    onClick={handleRun}
                  >
                    {running ? (
                      <>
                        <span className="spinner-border spinner-border-sm me-2" role="status" aria-hidden="true" />
                        Running workflow…
                      </>
                    ) : (
                      <>
                        <i className="bi bi-play-fill me-1" aria-hidden="true" />
                        Run workflow
                      </>
                    )}
                  </button>
                </div>
              </div>

              {/* Selected node inspector card */}
              {selectedNode && (
                <div className="card">
                  <div className="card-header d-flex justify-content-between align-items-center gap-2">
                    <h2 className="h6 mb-0"><i className="bi bi-node-plus me-2" aria-hidden="true" />Node inspector</h2>
                    <span className={`badge ${STATUS_BADGE[selectedStatus].cls}`}>
                      {STATUS_BADGE[selectedStatus].label}
                    </span>
                  </div>
                  <div className="card-body small">
                    <div className="d-flex justify-content-between align-items-center mb-2">
                      <span className="text-body-secondary">ID</span>
                      <code>{selectedNode.id}</code>
                    </div>
                    <div className="d-flex justify-content-between align-items-center mb-2">
                      <span className="text-body-secondary">Stage kind</span>
                      <span className="fw-semibold">{KIND_LABELS[selectedNode.kind]}</span>
                    </div>
                    <div className="mb-2">
                      <label className="form-label small mb-1" htmlFor="wf-node-label">Label</label>
                      <input
                        id="wf-node-label"
                        type="text"
                        className="form-control form-control-sm"
                        value={selectedNode.label}
                        onChange={(e) => updateNodeLabel(selectedNode.id, e.target.value)}
                      />
                    </div>

                    {selectedResult ? (
                      <>
                        <hr className="my-2" />
                        <div className="text-body-secondary mb-1">Summary</div>
                        <p className="mb-2">{selectedResult.summary}</p>

                        {selectedResult.metrics.length > 0 && (
                          <>
                            <div className="text-body-secondary mb-1">Metrics</div>
                            <dl className="row g-1 mb-2">
                              {selectedResult.metrics.map((m) => (
                                <div key={m.key} className="d-flex justify-content-between gap-2 border-bottom py-1">
                                  <dt className="fw-normal text-body-secondary text-truncate">{m.key}</dt>
                                  <dd className="mb-0 fw-semibold text-end text-nowrap">{m.value}</dd>
                                </div>
                              ))}
                            </dl>
                          </>
                        )}

                        {selectedResult.warnings.length > 0 && (
                          <div className="alert alert-warning small py-2 mb-0">
                            <div className="fw-semibold mb-1">Warnings</div>
                            <ul className="mb-0 ps-3">
                              {selectedResult.warnings.map((w) => <li key={w}>{w}</li>)}
                            </ul>
                          </div>
                        )}
                      </>
                    ) : (
                      <p className="text-body-secondary mb-0">
                        Click <strong>Run workflow</strong> to execute this stage and populate metrics.
                      </p>
                    )}
                  </div>
                </div>
              )}
            </div>
          </div>

          {/* Right results panel */}
          <div className="col-xl-9 min-w-0">
            {error && <div className="alert alert-danger small">{error}</div>}

            {/* 4 KPI Stat cards */}
            <div className="row g-3 mb-3">
              <div className="col-6 col-lg-3">
                <Stat
                  label="Workflow stages"
                  value={spec.nodes.length}
                  hint={`${spec.edges.length} directed edges`}
                  icon="bi-diagram-3"
                />
              </div>
              <div className="col-6 col-lg-3">
                <Stat
                  label="Succeeded / Warnings"
                  value={res ? `${res.n_succeeded} / ${res.n_warnings}` : '—'}
                  hint={res ? `${res.nodes.length} stages executed` : 'Pending execution'}
                  icon="bi-check2-circle"
                />
              </div>
              <div className="col-6 col-lg-3">
                <Stat
                  label="Execution order"
                  value={validation ? validation.execution_order.length : 0}
                  hint={validation?.valid ? 'Kahn topological sort' : 'Invalid DAG'}
                  icon="bi-list-ol"
                />
              </div>
              <div className="col-6 col-lg-3">
                <Stat
                  label="Governance status"
                  value="Advisory"
                  hint="Research only · no auto-deploy"
                  icon="bi-shield-check"
                />
              </div>
            </div>

            {/* Workspace tabs */}
            <ul className="nav nav-tabs flex-nowrap overflow-x-auto overflow-y-hidden mb-3" role="tablist">
              <li className="nav-item" role="presentation">
                <button
                  type="button"
                  role="tab"
                  className={`nav-link text-nowrap ${tab === 'dag' ? 'active' : ''}`}
                  aria-selected={tab === 'dag'}
                  onClick={() => setTab('dag')}
                >
                  <i className="bi bi-diagram-3 me-1" aria-hidden="true" />DAG &amp; execution
                </button>
              </li>
              <li className="nav-item" role="presentation">
                <button
                  type="button"
                  role="tab"
                  className={`nav-link text-nowrap ${tab === 'stages' ? 'active' : ''}`}
                  aria-selected={tab === 'stages'}
                  onClick={() => setTab('stages')}
                >
                  <i className="bi bi-table me-1" aria-hidden="true" />Stage summary
                </button>
              </li>
              <li className="nav-item" role="presentation">
                <button
                  type="button"
                  role="tab"
                  className={`nav-link text-nowrap ${tab === 'export' ? 'active' : ''}`}
                  aria-selected={tab === 'export'}
                  onClick={() => setTab('export')}
                >
                  <i className="bi bi-download me-1" aria-hidden="true" />Tables &amp; export
                </button>
              </li>
              <li className="nav-item" role="presentation">
                <button
                  type="button"
                  role="tab"
                  className={`nav-link text-nowrap ${tab === 'trace' ? 'active' : ''}`}
                  aria-selected={tab === 'trace'}
                  onClick={() => setTab('trace')}
                >
                  <i className="bi bi-eye me-1" aria-hidden="true" />GlassBox trace
                </button>
              </li>
            </ul>

            {tab === 'dag' && (
              <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
                <section className="card" aria-labelledby="wf-dag-h">
                  <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                    <h2 className="h6 mb-0" id="wf-dag-h">
                      <i className="bi bi-diagram-3 me-2 text-primary" aria-hidden="true" />
                      Clinical workflow DAG
                    </h2>
                    {validation?.valid && (
                      <span className="small text-body-secondary">
                        Order: {validation.execution_order.join(' → ')}
                      </span>
                    )}
                  </div>
                  <div className="card-body">
                    <Figure
                      title={`${spec.name} (${spec.nodes.length} stages)`}
                      filename={`workflow_dag_${report ? shortHash(report.report_id) : presetId}`}
                      caption="Directed acyclic clinical workflow compiled onto the RustClinica engine. Accent bars encode stage kind; pills show execution status. Click any node to inspect its configuration, summary, and metrics, or hover for a quick readout."
                    >
                      <WorkflowDagChart
                        spec={spec}
                        result={res}
                        selectedId={selectedNode?.id ?? null}
                        onSelect={setSelectedId}
                      />
                    </Figure>
                  </div>
                </section>

                {/* Selected node detail panel */}
                {selectedNode && (
                  <section className="card" aria-labelledby="wf-detail-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="wf-detail-h">
                        <i className="bi bi-info-circle me-2 text-primary" aria-hidden="true" />
                        Stage details: {selectedNode.label}
                      </h2>
                      <div className="d-flex align-items-center gap-2">
                        <span className="badge text-bg-light border">{KIND_LABELS[selectedNode.kind]}</span>
                        <span className={`badge ${STATUS_BADGE[selectedStatus].cls}`}>
                          {STATUS_BADGE[selectedStatus].label}
                        </span>
                      </div>
                    </div>
                    <div className="card-body small">
                      {selectedResult ? (
                        <>
                          <p className="mb-3">{selectedResult.summary}</p>
                          {selectedResult.metrics.length > 0 && (
                            <div className="d-flex flex-wrap gap-2 mb-3">
                              {selectedResult.metrics.map((m) => (
                                <div key={m.key} className="border rounded px-2 py-1 bg-body-tertiary">
                                  <span className="text-body-secondary me-1">{m.key}:</span>
                                  <span className="fw-semibold">{m.value}</span>
                                </div>
                              ))}
                            </div>
                          )}
                          {selectedResult.warnings.length > 0 && (
                            <div className="alert alert-warning small py-2 mb-0">
                              <ul className="mb-0 ps-3">
                                {selectedResult.warnings.map((w) => <li key={w}>{w}</li>)}
                              </ul>
                            </div>
                          )}
                        </>
                      ) : (
                        <div className="d-flex flex-wrap align-items-center justify-content-between gap-2">
                          <span className="text-body-secondary">
                            Stage <code>{selectedNode.id}</code> ({KIND_LABELS[selectedNode.kind]}) has not executed yet on <strong>{dataset.name}</strong>.
                          </span>
                          <button
                            type="button"
                            className="btn btn-primary btn-sm"
                            disabled={running || engineState !== 'ready' || !validation?.valid}
                            onClick={handleRun}
                          >
                            <i className="bi bi-play-fill me-1" aria-hidden="true" />Run workflow
                          </button>
                        </div>
                      )}
                    </div>
                  </section>
                )}

                {/* Governance notice */}
                <div className="alert alert-info small d-flex align-items-start gap-2 mb-0" role="note">
                  <i className="bi bi-shield-exclamation fs-5 flex-shrink-0 mt-1" aria-hidden="true" />
                  <div className="min-w-0">
                    <div className="fw-semibold mb-1">Advisory Governance Notice</div>
                    <div>{res?.governance_notice ?? DEFAULT_GOVERNANCE_NOTICE}</div>
                  </div>
                </div>
              </div>
            )}

            {tab === 'stages' && (
              <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
                {!res ? (
                  <div className="card">
                    <div className="card-body small d-flex flex-wrap align-items-center justify-content-between gap-2">
                      <span className="text-body-secondary">Run the workflow to view stage-by-stage execution summaries.</span>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={running || engineState !== 'ready' || !validation?.valid}
                        onClick={handleRun}
                      >
                        <i className="bi bi-play-fill me-1" aria-hidden="true" />Run workflow
                      </button>
                    </div>
                  </div>
                ) : (
                  <section className="card" aria-labelledby="wf-stages-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="wf-stages-h">
                        <i className="bi bi-list-check me-2 text-primary" aria-hidden="true" />
                        Stage execution summary ({res.nodes.length})
                      </h2>
                      <span className="small text-body-secondary">Click any row to highlight the stage on the DAG</span>
                    </div>
                    <div className="card-body">
                      <div className="table-responsive">
                        <table className="table table-sm table-hover align-middle small mb-0 stat-figure">
                          <thead>
                            <tr>
                              <th scope="col">#</th>
                              <th scope="col">Stage</th>
                              <th scope="col">Kind</th>
                              <th scope="col">Status</th>
                              <th scope="col">Summary</th>
                              <th scope="col">Key metrics</th>
                            </tr>
                          </thead>
                          <tbody>
                            {res.nodes.map((row, idx) => {
                              const active = row.id === selectedNode?.id;
                              const badge = STATUS_BADGE[row.status];
                              return (
                                <tr
                                  key={row.id}
                                  className={active ? 'table-primary' : undefined}
                                  style={{ cursor: 'pointer' }}
                                  onClick={() => setSelectedId(row.id)}
                                >
                                  <td className="fw-semibold">{idx + 1}</td>
                                  <td>
                                    <div className="fw-semibold">{row.label}</div>
                                    <code className="text-body-secondary">{row.id}</code>
                                  </td>
                                  <td className="text-nowrap">{KIND_LABELS[row.kind]}</td>
                                  <td>
                                    <span className={`badge ${badge.cls}`}>{badge.label}</span>
                                  </td>
                                  <td>{row.summary}</td>
                                  <td>
                                    {row.metrics.length > 0 ? (
                                      <div className="d-flex flex-wrap gap-1">
                                        {row.metrics.slice(0, 3).map((m) => (
                                          <span key={m.key} className="badge text-bg-light border fw-normal">
                                            {m.key}: <strong>{m.value}</strong>
                                          </span>
                                        ))}
                                      </div>
                                    ) : (
                                      '—'
                                    )}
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
              </div>
            )}

            {tab === 'export' && (
              <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
                <section className="card" aria-labelledby="wf-spec-exp-h">
                  <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                    <h2 className="h6 mb-0" id="wf-spec-exp-h">
                      <i className="bi bi-filetype-json me-2 text-primary" aria-hidden="true" />
                      Workflow specification (JSON)
                    </h2>
                    <button
                      type="button"
                      className="btn btn-sm btn-outline-primary"
                      onClick={() => download(`workflow_${presetId}.json`, JSON.stringify(spec, null, 2))}
                    >
                      <i className="bi bi-download me-1" aria-hidden="true" />Download Spec JSON
                    </button>
                  </div>
                  <div className="card-body">
                    <p className="small text-body-secondary mb-2">
                      Execute this exact DAG from the CLI or REST API without changing a single parameter.
                    </p>
                    <pre className="code-block small mb-0" tabIndex={0}>
                      {JSON.stringify(spec, null, 2)}
                    </pre>
                  </div>
                </section>

                <section className="card" aria-labelledby="wf-tbl-exp-h">
                  <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                    <h2 className="h6 mb-0" id="wf-tbl-exp-h">
                      <i className="bi bi-table me-2 text-primary" aria-hidden="true" />
                      Stage summary table &amp; Markdown report
                    </h2>
                    {report && (
                      <button
                        type="button"
                        className="btn btn-sm btn-outline-primary"
                        onClick={() => download(`workflow_${shortHash(report.report_id)}.md`, engine.workflowMarkdown(report), 'text/markdown')}
                      >
                        <i className="bi bi-markdown me-1" aria-hidden="true" />Full Markdown report
                      </button>
                    )}
                  </div>
                  <div className="card-body">
                    {report ? (
                      <>
                        <TableExportButtons report={report} name={`workflow_stages_${shortHash(report.report_id)}`} />
                        <p className="small text-body-secondary mb-2">
                          Report ID <code>{shortHash(report.report_id)}</code> · Results SHA-256 <code>{shortHash(report.results_sha256)}</code> · Engine {report.engine_version}
                        </p>
                        <pre className="code-block small mb-0" tabIndex={0}>
                          {engine.workflowTableExport(report, 'markdown')}
                        </pre>
                      </>
                    ) : (
                      <p className="small text-body-secondary mb-0">
                        Run the workflow to generate publication-ready Markdown, HTML, LaTeX, and CSV stage summary tables.
                      </p>
                    )}
                  </div>
                </section>
              </div>
            )}

            {tab === 'trace' && (
              <>
                {report ? (
                  <>
                    <p className="small text-body-secondary">
                      Each workflow validation, execution, and summarisation step with its parameters and embedded Rust source. Also in <Link to="/app/glassbox">GlassBox</Link>.
                    </p>
                    <TraceView key={report.report_id} steps={report.trace.steps} />
                  </>
                ) : (
                  <div className="card">
                    <div className="card-body small d-flex flex-wrap align-items-center justify-content-between gap-2">
                      <span className="text-body-secondary">Run the workflow to inspect its GlassBox provenance trace.</span>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={running || engineState !== 'ready' || !validation?.valid}
                        onClick={handleRun}
                      >
                        <i className="bi bi-play-fill me-1" aria-hidden="true" />Run workflow
                      </button>
                    </div>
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
