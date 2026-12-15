import { useState, type ChangeEvent } from 'react';
import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { SentinelDriftChart } from '../../components/charts';
import { download, fmt, pct, shortHash } from '../../lib/format';
import type {
  DriftLevel,
  ExperimentRecord,
  GovernanceApproval,
  ModelCard,
  ModelStage,
  SentinelReport,
  SentinelSpec,
  SentinelStatus,
  TableFormat,
} from '../../lib/types';

// Sentinel Monitoring & Governed Model Registry (ADR 0022):
// Strictly advisory post-deployment drift, calibration, and intersectional bias monitoring
// paired with a versioned Model Registry that enforces human approval for `approved`/`deployed`.

type TabId = 'drift' | 'intersectional' | 'registry' | 'export' | 'trace';

const DEFAULT_SPEC: SentinelSpec = {
  psi_warn: 0.10,
  psi_alert: 0.25,
  max_auroc_drop: 0.05,
  calibration_oe_tolerance: 0.20,
  min_group_size: 15,
};

const STATUS_META: Record<SentinelStatus, { label: string; cls: string; icon: string }> = {
  stable: { label: 'Stable', cls: 'text-bg-success', icon: 'bi-check-circle-fill' },
  watch: { label: 'Watch', cls: 'text-bg-warning', icon: 'bi-exclamation-triangle-fill' },
  action_required: { label: 'Action required', cls: 'text-bg-danger', icon: 'bi-shield-exclamation' },
};

const DRIFT_BADGE: Record<DriftLevel, { label: string; cls: string }> = {
  stable: { label: 'Stable', cls: 'text-bg-success' },
  moderate: { label: 'Moderate', cls: 'text-bg-warning' },
  significant: { label: 'Significant', cls: 'text-bg-danger' },
};

const STAGE_ORDER: ModelStage[] = ['draft', 'validated', 'approved', 'deployed', 'retired'];

const STAGE_META: Record<ModelStage, { label: string; cls: string }> = {
  draft: { label: 'Draft', cls: 'text-bg-secondary' },
  validated: { label: 'Validated', cls: 'text-bg-info' },
  approved: { label: 'Approved', cls: 'text-bg-primary' },
  deployed: { label: 'Deployed', cls: 'text-bg-success' },
  retired: { label: 'Retired', cls: 'text-bg-dark' },
};

const VALID_NEXT_STAGES: Record<ModelStage, ModelStage[]> = {
  draft: ['validated', 'retired'],
  validated: ['approved', 'retired'],
  approved: ['deployed', 'retired'],
  deployed: ['retired'],
  retired: [],
};

const nextFrame = () => new Promise((r) => setTimeout(r, 30));

function TableExportButtons({
  report,
  table,
  name,
}: {
  report: SentinelReport;
  table: 'drift' | 'intersectional';
  name: string;
}) {
  const [copied, setCopied] = useState(false);
  const exp = (format: TableFormat, ext: string, type: string) =>
    download(`${name}.${ext}`, engine.sentinelTableExport(report, table, format), type);
  const copy = async () => {
    const html = engine.sentinelTableExport(report, table, 'html');
    try {
      await navigator.clipboard.write([
        new ClipboardItem({
          'text/html': new Blob([html], { type: 'text/html' }),
          'text/plain': new Blob([engine.sentinelTableExport(report, table, 'csv')], { type: 'text/plain' }),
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

export default function Sentinel() {
  const { dataset, record, setRecord, loadSample, engineState } = useStore();

  const [spec, setSpec] = useState<SentinelSpec>(DEFAULT_SPEC);
  const [refCsv, setRefCsv] = useState<string | null>(null);
  const [refName, setRefName] = useState<string>('');
  const [depCsv, setDepCsv] = useState<string | null>(null);
  const [depName, setDepName] = useState<string>('');
  const [monitoredRecord, setMonitoredRecord] = useState<ExperimentRecord | null>(null);
  const [report, setReport] = useState<SentinelReport | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<TabId>('drift');

  // Model Registry state
  const [card, setCard] = useState<ModelCard | null>(null);
  const [cardName, setCardName] = useState('Clinical Deterioration Risk');
  const [cardVersion, setCardVersion] = useState(1);
  const [intendedUse, setIntendedUse] = useState('Adult inpatient deterioration risk stratification (research use only)');
  const [regActor, setRegActor] = useState('dr.clinician');
  const [targetStage, setTargetStage] = useState<ModelStage>('validated');
  const [approver, setApprover] = useState('');
  const [approverRole, setApproverRole] = useState('');
  const [decision, setDecision] = useState('approved');
  const [rationale, setRationale] = useState('');
  const [regError, setRegError] = useState<string | null>(null);
  const [regNotice, setRegNotice] = useState<string | null>(null);

  const activeRecord = monitoredRecord ?? record;

  const runMonitor = async (
    rec: ExperimentRecord,
    reference: string,
    deployment: string,
    currentSpec: SentinelSpec,
  ) => {
    setRunning(true);
    setError(null);
    await nextFrame();
    try {
      const r = engine.analyzeSentinel(rec, reference, deployment, currentSpec);
      setReport(r);
      setMonitoredRecord(rec);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  };

  const handleRunDemo = async () => {
    if (engineState !== 'ready') return;
    setRunning(true);
    setError(null);
    await nextFrame();
    try {
      const sampleCsv = engine.sampleDataset();
      const externalCsv = engine.externalSampleDataset();
      let rec: ExperimentRecord;
      let referenceText = sampleCsv;
      let referenceLabel = 'synthetic_deterioration.csv (dev cohort)';

      if (record && dataset?.data.kind === 'csv') {
        rec = record;
        referenceText = dataset.data.text;
        referenceLabel = dataset.name;
      } else {
        loadSample();
        const ins = engine.inspect({ kind: 'csv', text: sampleCsv });
        rec = engine.run({ kind: 'csv', text: sampleCsv }, ins.suggested_config);
        setRecord(rec);
      }

      setRefCsv(referenceText);
      setRefName(referenceLabel);
      setDepCsv(externalCsv);
      setDepName('synthetic_external_hospital.csv (deployment cohort)');

      const r = engine.analyzeSentinel(rec, referenceText, externalCsv, spec);
      setMonitoredRecord(rec);
      setReport(r);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  };

  const handleDepUpload = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setError(null);
    try {
      const text = await file.text();
      setDepCsv(text);
      setDepName(file.name);
      if (activeRecord) {
        const refText = refCsv ?? (dataset?.data.kind === 'csv' ? dataset.data.text : engine.sampleDataset());
        const rName = refName || (dataset?.name ?? 'reference_cohort.csv');
        setRefCsv(refText);
        setRefName(rName);
        await runMonitor(activeRecord, refText, text, spec);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      e.target.value = '';
    }
  };

  const handleRerunWithSpec = async () => {
    if (!activeRecord || !refCsv || !depCsv || engineState !== 'ready') return;
    await runMonitor(activeRecord, refCsv, depCsv, spec);
  };

  const handleRegisterCard = () => {
    if (!activeRecord || engineState !== 'ready') return;
    setRegError(null);
    setRegNotice(null);
    try {
      const created = engine.registryCreateCard(
        activeRecord,
        cardName,
        Math.max(1, Math.floor(cardVersion) || 1),
        intendedUse,
        regActor,
        new Date().toISOString(),
      );
      setCard(created);
      setTargetStage('validated');
      setRegNotice(`Registered model card ${created.model_id} in draft stage.`);
    } catch (e) {
      setRegError(e instanceof Error ? e.message : String(e));
    }
  };

  const handlePromoteCard = () => {
    if (!card || engineState !== 'ready') return;
    setRegError(null);
    setRegNotice(null);
    const hasAnyApprovalField =
      approver.trim().length > 0 || approverRole.trim().length > 0 || rationale.trim().length > 0;
    const approvalPayload: GovernanceApproval | null = hasAnyApprovalField
      ? {
          approver: approver.trim(),
          role: approverRole.trim(),
          decision: decision.trim() || 'approved',
          rationale: rationale.trim(),
          recorded_at: new Date().toISOString(),
        }
      : null;

    try {
      const updated = engine.registryPromoteCard(
        card,
        targetStage,
        approvalPayload,
        regActor,
        new Date().toISOString(),
      );
      setCard(updated);
      const nextAllowed = VALID_NEXT_STAGES[updated.stage];
      if (nextAllowed.length > 0) {
        setTargetStage(nextAllowed[0]);
      }
      setRegNotice(`Promoted ${updated.model_id} to ${STAGE_META[updated.stage].label.toLowerCase()}.`);
    } catch (e) {
      setRegError(e instanceof Error ? e.message : String(e));
    }
  };

  const res = report?.result ?? null;
  const bias = res?.intersectional_bias ?? null;
  const statusMeta = res ? STATUS_META[res.status] : null;
  const needsApproval = targetStage === 'approved' || targetStage === 'deployed';

  return (
    <>
      <PageHeader
        icon="bi-shield-check"
        title="Sentinel & Registry"
        subtitle="Advisory post-deployment drift, calibration, intersectional bias monitoring, and governed Model Registry (ADR 0022)."
        actions={
          <>
            <button
              type="button"
              className="btn btn-primary"
              disabled={running || engineState !== 'ready'}
              onClick={handleRunDemo}
            >
              {running ? (
                <>
                  <span className="spinner-border spinner-border-sm me-2" role="status" aria-hidden="true" />
                  Running Sentinel…
                </>
              ) : (
                <>
                  <i className="bi bi-play-fill me-1" aria-hidden="true" />
                  Run Sentinel demo (Dev vs External cohort)
                </>
              )}
            </button>
            {report && (
              <button
                type="button"
                className="btn btn-outline-secondary"
                onClick={() =>
                  download(
                    `sentinel_${shortHash(report.report_id)}.md`,
                    engine.sentinelMarkdown(report),
                    'text/markdown',
                  )
                }
              >
                <i className="bi bi-markdown me-1" aria-hidden="true" />
                Report
              </button>
            )}
          </>
        }
      />

      {error && <div className="alert alert-danger small">{error}</div>}

      <div className="row g-3">
        {/* Left configuration & threshold panel */}
        <div className="col-xl-3">
          <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
            <div className="card">
              <div className="card-header">
                <h2 className="h6 mb-0">
                  <i className="bi bi-broadcast me-2" aria-hidden="true" />
                  Monitoring cohorts
                </h2>
              </div>
              <div className="card-body small">
                <div className="mb-2">
                  <div className="text-body-secondary">Frozen model</div>
                  {activeRecord ? (
                    <div className="fw-semibold text-break">
                      {activeRecord.config.model.type}{' '}
                      <code className="fw-normal">{shortHash(activeRecord.experiment_id)}</code>
                    </div>
                  ) : (
                    <div className="text-body-secondary">None yet — demo trains a baseline model automatically.</div>
                  )}
                </div>

                {refName && (
                  <div className="mb-2">
                    <div className="text-body-secondary">Reference cohort</div>
                    <div className="fw-semibold text-break">{refName}</div>
                  </div>
                )}

                {depName && (
                  <div className="mb-3">
                    <div className="text-body-secondary">Deployment cohort</div>
                    <div className="fw-semibold text-break">{depName}</div>
                  </div>
                )}

                <div className="mb-3">
                  <label className="form-label small mb-1" htmlFor="sentinel-dep-csv">
                    Upload custom deployment CSV
                  </label>
                  <input
                    id="sentinel-dep-csv"
                    type="file"
                    accept=".csv,text/csv"
                    className="form-control form-control-sm"
                    disabled={running || engineState !== 'ready'}
                    onChange={handleDepUpload}
                  />
                  <div className="form-text">
                    Scored with the frozen preprocessor &amp; model without refitting.
                  </div>
                </div>

                <button
                  type="button"
                  className="btn btn-primary btn-sm w-100"
                  disabled={running || engineState !== 'ready'}
                  onClick={handleRunDemo}
                >
                  <i className="bi bi-shield-check me-1" aria-hidden="true" />
                  Run Sentinel demo
                </button>
              </div>
            </div>

            <div className="card">
              <div className="card-header d-flex justify-content-between align-items-center gap-2">
                <h2 className="h6 mb-0">
                  <i className="bi bi-sliders2 me-2" aria-hidden="true" />
                  Sentinel thresholds
                </h2>
                <button
                  type="button"
                  className="btn btn-sm btn-link p-0 text-decoration-none"
                  onClick={() => setSpec(DEFAULT_SPEC)}
                >
                  Reset
                </button>
              </div>
              <div className="card-body small">
                <div className="mb-2">
                  <label className="form-label small mb-1" htmlFor="sp-psi-warn">
                    PSI warning threshold
                  </label>
                  <input
                    id="sp-psi-warn"
                    type="number"
                    step="0.01"
                    min="0.01"
                    max="1"
                    className="form-control form-control-sm"
                    value={spec.psi_warn}
                    onChange={(e) => setSpec({ ...spec, psi_warn: Math.max(0.01, Number(e.target.value) || 0.1) })}
                  />
                </div>
                <div className="mb-2">
                  <label className="form-label small mb-1" htmlFor="sp-psi-alert">
                    PSI alert threshold
                  </label>
                  <input
                    id="sp-psi-alert"
                    type="number"
                    step="0.01"
                    min="0.05"
                    max="2"
                    className="form-control form-control-sm"
                    value={spec.psi_alert}
                    onChange={(e) => setSpec({ ...spec, psi_alert: Math.max(0.05, Number(e.target.value) || 0.25) })}
                  />
                </div>
                <div className="mb-2">
                  <label className="form-label small mb-1" htmlFor="sp-auroc-drop">
                    Max AUROC drop
                  </label>
                  <input
                    id="sp-auroc-drop"
                    type="number"
                    step="0.01"
                    min="0.01"
                    max="0.5"
                    className="form-control form-control-sm"
                    value={spec.max_auroc_drop}
                    onChange={(e) => setSpec({ ...spec, max_auroc_drop: Math.max(0.01, Number(e.target.value) || 0.05) })}
                  />
                </div>
                <div className="mb-2">
                  <label className="form-label small mb-1" htmlFor="sp-oe-tol">
                    Calibration O:E tolerance (±)
                  </label>
                  <input
                    id="sp-oe-tol"
                    type="number"
                    step="0.02"
                    min="0.05"
                    max="1"
                    className="form-control form-control-sm"
                    value={spec.calibration_oe_tolerance}
                    onChange={(e) =>
                      setSpec({ ...spec, calibration_oe_tolerance: Math.max(0.05, Number(e.target.value) || 0.2) })
                    }
                  />
                </div>
                <div className="mb-3">
                  <label className="form-label small mb-1" htmlFor="sp-min-grp">
                    Min intersectional stratum size
                  </label>
                  <input
                    id="sp-min-grp"
                    type="number"
                    step="1"
                    min="5"
                    max="500"
                    className="form-control form-control-sm"
                    value={spec.min_group_size}
                    onChange={(e) =>
                      setSpec({ ...spec, min_group_size: Math.max(5, Math.floor(Number(e.target.value) || 15)) })
                    }
                  />
                </div>
                <button
                  type="button"
                  className="btn btn-outline-primary btn-sm w-100"
                  disabled={running || engineState !== 'ready' || !activeRecord || !refCsv || !depCsv}
                  onClick={handleRerunWithSpec}
                >
                  <i className="bi bi-arrow-clockwise me-1" aria-hidden="true" />
                  Re-run with thresholds
                </button>
              </div>
            </div>
          </div>
        </div>

        {/* Right results & governance panel */}
        <div className="col-xl-9 min-w-0">
          {/* 4 KPI Stat cards */}
          <div className="row g-3 mb-3">
            <div className="col-6 col-lg-3">
              <Stat
                label="Sentinel status"
                value={statusMeta ? statusMeta.label : '—'}
                hint={
                  res
                    ? `${res.n_reference} ref → ${res.n_deployment} dep patients`
                    : 'Run Sentinel to evaluate'
                }
                icon={statusMeta ? statusMeta.icon : 'bi-shield-check'}
              />
            </div>
            <div className="col-6 col-lg-3">
              <Stat
                label="Max feature PSI"
                value={res ? fmt(res.max_feature_psi, 3) : '—'}
                hint={
                  res
                    ? `Pred PSI ${fmt(res.prediction_psi, 3)} · ${res.n_shifted_features} shifted`
                    : `Warn ≥ ${spec.psi_warn.toFixed(2)} · Alert ≥ ${spec.psi_alert.toFixed(2)}`
                }
                icon="bi-bar-chart-steps"
              />
            </div>
            <div className="col-6 col-lg-3">
              <Stat
                label="Deployment AUROC"
                value={res?.dep_auroc !== null && res?.dep_auroc !== undefined ? fmt(res.dep_auroc, 3) : '—'}
                hint={
                  res
                    ? `Dev ${fmt(res.dev_auroc, 3)}${
                        res.auroc_delta !== null ? ` (Δ ${res.auroc_delta >= 0 ? '+' : ''}${fmt(res.auroc_delta, 3)})` : ''
                      }`
                    : 'Compared to frozen dev test'
                }
                icon="bi-graph-up"
              />
            </div>
            <div className="col-6 col-lg-3">
              <Stat
                label="Calibration O:E"
                value={res?.calibration_oe !== null && res?.calibration_oe !== undefined ? fmt(res.calibration_oe, 3) : '—'}
                hint={
                  bias?.worst_group_auroc !== null && bias?.worst_group_auroc !== undefined
                    ? `Worst stratum AUROC ${fmt(bias.worst_group_auroc, 3)}`
                    : 'Target 1.000 ± tolerance'
                }
                icon="bi-bullseye"
              />
            </div>
          </div>

          {/* Advisory Governance Notice card */}
          {res && (
            <div className="card border-info mb-3">
              <div className="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                <span className="fw-semibold small d-inline-flex align-items-center gap-2">
                  <i className="bi bi-shield-exclamation text-info" aria-hidden="true" />
                  Advisory Governance Notice
                </span>
                {statusMeta && (
                  <span className={`badge ${statusMeta.cls}`}>
                    <i className={`bi ${statusMeta.icon} me-1`} aria-hidden="true" />
                    {statusMeta.label}
                  </span>
                )}
              </div>
              <div className="card-body small">
                <p className="mb-2">{res.governance_notice}</p>
                {res.proposed_actions.length > 0 && (
                  <>
                    <div className="fw-semibold mb-1">Proposed human governance actions</div>
                    <ul className="mb-0 ps-3">
                      {res.proposed_actions.map((action) => (
                        <li key={action}>{action}</li>
                      ))}
                    </ul>
                  </>
                )}
              </div>
            </div>
          )}

          {/* Workspace tabs */}
          <ul className="nav nav-tabs flex-nowrap overflow-x-auto overflow-y-hidden mb-3" role="tablist">
            <li className="nav-item" role="presentation">
              <button
                type="button"
                role="tab"
                className={`nav-link text-nowrap ${tab === 'drift' ? 'active' : ''}`}
                aria-selected={tab === 'drift'}
                onClick={() => setTab('drift')}
              >
                <i className="bi bi-bar-chart-steps me-1" aria-hidden="true" />
                Drift &amp; calibration
              </button>
            </li>
            <li className="nav-item" role="presentation">
              <button
                type="button"
                role="tab"
                className={`nav-link text-nowrap ${tab === 'intersectional' ? 'active' : ''}`}
                aria-selected={tab === 'intersectional'}
                onClick={() => setTab('intersectional')}
              >
                <i className="bi bi-people me-1" aria-hidden="true" />
                Intersectional bias
              </button>
            </li>
            <li className="nav-item" role="presentation">
              <button
                type="button"
                role="tab"
                className={`nav-link text-nowrap ${tab === 'registry' ? 'active' : ''}`}
                aria-selected={tab === 'registry'}
                onClick={() => setTab('registry')}
              >
                <i className="bi bi-journal-check me-1" aria-hidden="true" />
                Model registry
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
                <i className="bi bi-download me-1" aria-hidden="true" />
                Tables &amp; export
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
                <i className="bi bi-eye me-1" aria-hidden="true" />
                GlassBox trace
              </button>
            </li>
          </ul>

          {/* Tab 1: Drift & calibration */}
          {tab === 'drift' && (
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              {!report || !res ? (
                <div className="card">
                  <div className="card-body small d-flex flex-wrap align-items-center justify-content-between gap-2">
                    <span className="text-body-secondary">
                      Run the Sentinel demo (or upload a deployment CSV) to inspect covariate shift (PSI, KS, SMD), prediction drift, and calibration stability.
                    </span>
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={running || engineState !== 'ready'}
                      onClick={handleRunDemo}
                    >
                      <i className="bi bi-play-fill me-1" aria-hidden="true" />
                      Run Sentinel demo
                    </button>
                  </div>
                </div>
              ) : (
                <>
                  <section className="card" aria-labelledby="sentinel-psi-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="sentinel-psi-h">
                        <i className="bi bi-bar-chart-steps me-2 text-primary" aria-hidden="true" />
                        Covariate shift (PSI) across numeric features
                      </h2>
                      <span className="small text-body-secondary">
                        {res.feature_drift.length} features · {res.n_shifted_features} above warning
                      </span>
                    </div>
                    <div className="card-body">
                      <Figure
                        title={`Feature Population Stability Index (${res.feature_drift.length} features)`}
                        filename={`sentinel_drift_${shortHash(report.report_id)}`}
                        caption={`Horizontal PSI bars sorted descending against reference-cohort decile bins. Dashed vertical reference lines mark moderate (${report.spec.psi_warn.toFixed(2)}) and significant (${report.spec.psi_alert.toFixed(2)}) shift thresholds. Hover any bar for KS, SMD, and mean ± SD.`}
                      >
                        <SentinelDriftChart
                          features={res.feature_drift}
                          psiWarn={report.spec.psi_warn}
                          psiAlert={report.spec.psi_alert}
                        />
                      </Figure>
                    </div>
                  </section>

                  <section className="card" aria-labelledby="sentinel-predcal-h">
                    <div className="card-header">
                      <h2 className="h6 mb-0" id="sentinel-predcal-h">
                        <i className="bi bi-activity me-2 text-primary" aria-hidden="true" />
                        Prediction drift &amp; calibration summary
                      </h2>
                    </div>
                    <div className="card-body small">
                      <div className="row g-3">
                        <div className="col-sm-6 col-md-4">
                          <div className="border rounded p-2 h-100 bg-body-tertiary">
                            <div className="text-body-secondary">Prediction PSI / KS</div>
                            <div className="fw-semibold fs-6">
                              {fmt(res.prediction_psi, 3)} / {fmt(res.prediction_ks, 3)}
                            </div>
                            <div className="text-body-secondary">
                              Mean risk {pct(res.ref_mean_pred)} → {pct(res.dep_mean_pred)}
                            </div>
                          </div>
                        </div>
                        <div className="col-sm-6 col-md-4">
                          <div className="border rounded p-2 h-100 bg-body-tertiary">
                            <div className="text-body-secondary">Discrimination (AUROC)</div>
                            <div className="fw-semibold fs-6">
                              {fmt(res.dev_auroc, 3)} → {fmt(res.dep_auroc, 3)}
                            </div>
                            <div className="text-body-secondary">
                              Delta:{' '}
                              {res.auroc_delta !== null
                                ? `${res.auroc_delta >= 0 ? '+' : ''}${fmt(res.auroc_delta, 3)}`
                                : 'No outcome labels'}
                            </div>
                          </div>
                        </div>
                        <div className="col-sm-6 col-md-4">
                          <div className="border rounded p-2 h-100 bg-body-tertiary">
                            <div className="text-body-secondary">Calibration &amp; Brier</div>
                            <div className="fw-semibold fs-6">
                              O:E {fmt(res.calibration_oe, 3)} · Slope {fmt(res.calibration_slope, 2)}
                            </div>
                            <div className="text-body-secondary">
                              Brier {fmt(res.dev_brier, 3)} → {fmt(res.dep_brier, 3)}
                            </div>
                          </div>
                        </div>
                      </div>
                    </div>
                  </section>

                  <section className="card" aria-labelledby="sentinel-drift-tbl-h">
                    <div className="card-header">
                      <h2 className="h6 mb-0" id="sentinel-drift-tbl-h">
                        <i className="bi bi-table me-2 text-primary" aria-hidden="true" />
                        Covariate drift table
                      </h2>
                    </div>
                    <div className="card-body">
                      <div className="table-responsive">
                        <table className="table table-sm table-hover align-middle small mb-0 stat-figure">
                          <thead>
                            <tr>
                              <th scope="col">Feature</th>
                              <th scope="col" className="text-end">Ref mean ± SD</th>
                              <th scope="col" className="text-end">Dep mean ± SD</th>
                              <th scope="col" className="text-end">SMD</th>
                              <th scope="col" className="text-end">KS</th>
                              <th scope="col" className="text-end">PSI</th>
                              <th scope="col">Level</th>
                            </tr>
                          </thead>
                          <tbody>
                            {[...res.feature_drift]
                              .sort((a, b) => b.psi - a.psi)
                              .map((f) => {
                                const badge = DRIFT_BADGE[f.level];
                                return (
                                  <tr key={f.column}>
                                    <td className="font-monospace fw-semibold">{f.column}</td>
                                    <td className="text-end text-nowrap">
                                      {fmt(f.ref_mean, 2)} ± {fmt(f.ref_sd, 2)}
                                    </td>
                                    <td className="text-end text-nowrap">
                                      {fmt(f.dep_mean, 2)} ± {fmt(f.dep_sd, 2)}
                                    </td>
                                    <td className="text-end text-nowrap">
                                      {f.smd >= 0 ? '+' : ''}
                                      {fmt(f.smd, 3)}
                                    </td>
                                    <td className="text-end">{fmt(f.ks_stat, 3)}</td>
                                    <td className="text-end fw-semibold">{fmt(f.psi, 3)}</td>
                                    <td>
                                      <span className={`badge ${badge.cls}`}>{badge.label}</span>
                                    </td>
                                  </tr>
                                );
                              })}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  </section>
                </>
              )}
            </div>
          )}

          {/* Tab 2: Intersectional bias */}
          {tab === 'intersectional' && (
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              {!bias ? (
                <div className="card">
                  <div className="card-body small d-flex flex-wrap align-items-center justify-content-between gap-2">
                    <span className="text-body-secondary">
                      {report
                        ? 'No intersectional bias audit was produced (deployment cohort requires outcome labels and sensitive attribute columns such as sex or age).'
                        : 'Run Sentinel monitoring to evaluate single-axis and pairwise intersectional subgroup disparities.'}
                    </span>
                    {!report && (
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={running || engineState !== 'ready'}
                        onClick={handleRunDemo}
                      >
                        <i className="bi bi-play-fill me-1" aria-hidden="true" />
                        Run Sentinel demo
                      </button>
                    )}
                  </div>
                </div>
              ) : (
                <>
                  {/* Disparity summary cards */}
                  <div className="row g-3">
                    <div className="col-6 col-md-4 col-lg">
                      <div className="card h-100">
                        <div className="card-body p-2 small">
                          <div className="text-body-secondary">Worst-group AUROC</div>
                          <div className="fw-bold fs-5">{fmt(bias.worst_group_auroc, 3)}</div>
                          <div className="text-body-secondary">n ≥ {bias.min_group_size}</div>
                        </div>
                      </div>
                    </div>
                    <div className="col-6 col-md-4 col-lg">
                      <div className="card h-100">
                        <div className="card-body p-2 small">
                          <div className="text-body-secondary">AUROC gap</div>
                          <div className="fw-bold fs-5">{fmt(bias.auroc_gap, 3)}</div>
                          <div className="text-body-secondary">Flag &gt; 0.100</div>
                        </div>
                      </div>
                    </div>
                    <div className="col-6 col-md-4 col-lg">
                      <div className="card h-100">
                        <div className="card-body p-2 small">
                          <div className="text-body-secondary">Equalized odds gap</div>
                          <div className="fw-bold fs-5">{fmt(bias.equalized_odds_gap, 3)}</div>
                          <div className="text-body-secondary">max(ΔTPR, ΔFPR)</div>
                        </div>
                      </div>
                    </div>
                    <div className="col-6 col-md-6 col-lg">
                      <div className="card h-100">
                        <div className="card-body p-2 small">
                          <div className="text-body-secondary">Disparate impact ratio</div>
                          <div className="fw-bold fs-5">{fmt(bias.disparate_impact_ratio, 3)}</div>
                          <div className="text-body-secondary">Flag &lt; 0.800</div>
                        </div>
                      </div>
                    </div>
                    <div className="col-12 col-md-6 col-lg">
                      <div className="card h-100">
                        <div className="card-body p-2 small">
                          <div className="text-body-secondary">Max O:E deviation</div>
                          <div className="fw-bold fs-5">{fmt(bias.max_calibration_oe_dev, 3)}</div>
                          <div className="text-body-secondary">Flag &gt; 0.200</div>
                        </div>
                      </div>
                    </div>
                  </div>

                  {bias.warnings.length > 0 && (
                    <div className="alert alert-warning small mb-0">
                      <div className="fw-semibold mb-1">Advisory intersectional screening warnings</div>
                      <ul className="mb-0 ps-3">
                        {bias.warnings.map((w) => (
                          <li key={w}>{w}</li>
                        ))}
                      </ul>
                    </div>
                  )}

                  <section className="card" aria-labelledby="sentinel-strata-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="sentinel-strata-h">
                        <i className="bi bi-people me-2 text-primary" aria-hidden="true" />
                        Intersectional strata ({bias.strata.length})
                      </h2>
                      <span className="small text-body-secondary">
                        Axes: {bias.axes.join(', ')} · Threshold {bias.threshold.toFixed(2)}
                      </span>
                    </div>
                    <div className="card-body">
                      <div className="table-responsive">
                        <table className="table table-sm table-hover align-middle small mb-0 stat-figure">
                          <thead>
                            <tr>
                              <th scope="col">Stratum</th>
                              <th scope="col">Type</th>
                              <th scope="col" className="text-end">n</th>
                              <th scope="col" className="text-end">Events</th>
                              <th scope="col" className="text-end">Prevalence</th>
                              <th scope="col" className="text-end">Mean pred</th>
                              <th scope="col" className="text-end">Cal O:E</th>
                              <th scope="col" className="text-end">AUROC</th>
                              <th scope="col" className="text-end">Brier</th>
                              <th scope="col" className="text-end">TPR</th>
                              <th scope="col" className="text-end">FPR</th>
                              <th scope="col" className="text-end">Sel. rate</th>
                            </tr>
                          </thead>
                          <tbody>
                            {bias.strata.map((s) => {
                              const small = s.n < bias.min_group_size;
                              return (
                                <tr key={s.label} className={small ? 'opacity-75' : undefined}>
                                  <td className="font-monospace fw-semibold text-nowrap">{s.label}</td>
                                  <td>
                                    <span className="badge text-bg-light border">
                                      {s.axes.length === 1 ? 'Marginal' : 'Pairwise'}
                                    </span>
                                  </td>
                                  <td className="text-end">
                                    {s.n}
                                    {small && <span className="text-warning-emphasis ms-1" title="Below min_group_size">*</span>}
                                  </td>
                                  <td className="text-end">{s.events}</td>
                                  <td className="text-end">{pct(s.prevalence)}</td>
                                  <td className="text-end">{pct(s.mean_predicted)}</td>
                                  <td className="text-end">{fmt(s.calibration_oe, 3)}</td>
                                  <td className="text-end fw-semibold">{fmt(s.auroc, 3)}</td>
                                  <td className="text-end">{fmt(s.brier, 3)}</td>
                                  <td className="text-end">{fmt(s.tpr, 3)}</td>
                                  <td className="text-end">{fmt(s.fpr, 3)}</td>
                                  <td className="text-end">{pct(s.selection_rate)}</td>
                                </tr>
                              );
                            })}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  </section>
                </>
              )}
            </div>
          )}

          {/* Tab 3: Model Registry */}
          {tab === 'registry' && (
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              <section className="card" aria-labelledby="reg-create-h">
                <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                  <h2 className="h6 mb-0" id="reg-create-h">
                    <i className="bi bi-journal-plus me-2 text-primary" aria-hidden="true" />
                    Register active model card
                  </h2>
                  {activeRecord && (
                    <span className="small text-body-secondary">
                      Experiment <code>{shortHash(activeRecord.experiment_id)}</code> · Test AUROC{' '}
                      <strong>{fmt(activeRecord.test_evaluation.auroc, 3)}</strong>
                    </span>
                  )}
                </div>
                <div className="card-body small">
                  {!activeRecord ? (
                    <div className="d-flex flex-wrap align-items-center justify-content-between gap-2">
                      <span className="text-body-secondary">
                        Train a model (or click <strong>Run Sentinel demo</strong>) before registering a governed model card.
                      </span>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={running || engineState !== 'ready'}
                        onClick={handleRunDemo}
                      >
                        <i className="bi bi-play-fill me-1" aria-hidden="true" />
                        Run Sentinel demo
                      </button>
                    </div>
                  ) : (
                    <>
                      <div className="row g-2 mb-3">
                        <div className="col-md-5">
                          <label className="form-label small mb-1" htmlFor="reg-name">Model name</label>
                          <input
                            id="reg-name"
                            type="text"
                            className="form-control form-control-sm"
                            value={cardName}
                            onChange={(e) => setCardName(e.target.value)}
                          />
                        </div>
                        <div className="col-6 col-md-2">
                          <label className="form-label small mb-1" htmlFor="reg-ver">Version</label>
                          <input
                            id="reg-ver"
                            type="number"
                            min={1}
                            step={1}
                            className="form-control form-control-sm"
                            value={cardVersion}
                            onChange={(e) => setCardVersion(Math.max(1, Number(e.target.value) || 1))}
                          />
                        </div>
                        <div className="col-6 col-md-5">
                          <label className="form-label small mb-1" htmlFor="reg-actor">Actor</label>
                          <input
                            id="reg-actor"
                            type="text"
                            className="form-control form-control-sm"
                            value={regActor}
                            onChange={(e) => setRegActor(e.target.value)}
                          />
                        </div>
                        <div className="col-12">
                          <label className="form-label small mb-1" htmlFor="reg-use">Intended clinical use &amp; scope</label>
                          <input
                            id="reg-use"
                            type="text"
                            className="form-control form-control-sm"
                            value={intendedUse}
                            onChange={(e) => setIntendedUse(e.target.value)}
                          />
                        </div>
                      </div>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={engineState !== 'ready'}
                        onClick={handleRegisterCard}
                      >
                        <i className="bi bi-plus-circle me-1" aria-hidden="true" />
                        Register active model card
                      </button>
                    </>
                  )}
                </div>
              </section>

              {regNotice && (
                <div className="alert alert-success small py-2 mb-0 d-flex align-items-center gap-2">
                  <i className="bi bi-check-circle-fill" aria-hidden="true" />
                  <span>{regNotice}</span>
                </div>
              )}

              {regError && (
                <div className="alert alert-warning border-danger small py-2 mb-0 d-flex align-items-start gap-2" role="alert">
                  <i className="bi bi-shield-lock-fill text-danger flex-shrink-0 mt-1" aria-hidden="true" />
                  <div className="min-w-0">
                    <div className="fw-semibold">Governance gate rejected transition</div>
                    <div>{regError}</div>
                  </div>
                </div>
              )}

              {card && (
                <>
                  {/* Lifecycle stage progress & card metadata */}
                  <section className="card" aria-labelledby="reg-card-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="reg-card-h">
                        <i className="bi bi-card-checklist me-2 text-primary" aria-hidden="true" />
                        {card.name} <span className="text-body-secondary fw-normal">v{card.version}</span>
                      </h2>
                      <div className="d-flex align-items-center gap-2">
                        <span className={`badge ${STAGE_META[card.stage].cls}`}>
                          {STAGE_META[card.stage].label}
                        </span>
                        <button
                          type="button"
                          className="btn btn-sm btn-outline-secondary"
                          onClick={() => download(`${card.model_id}.card.json`, JSON.stringify(card, null, 2))}
                        >
                          <i className="bi bi-filetype-json me-1" aria-hidden="true" />
                          Card JSON
                        </button>
                      </div>
                    </div>
                    <div className="card-body small">
                      {/* Stage progression strip */}
                      <div className="d-flex flex-wrap align-items-center gap-2 mb-3">
                        {STAGE_ORDER.map((st, idx) => {
                          const currentIdx = STAGE_ORDER.indexOf(card.stage);
                          const isCurrent = st === card.stage;
                          const isPast = idx < currentIdx && card.stage !== 'retired';
                          return (
                            <div key={st} className="d-inline-flex align-items-center gap-2">
                              <span
                                className={`badge ${
                                  isCurrent
                                    ? STAGE_META[st].cls
                                    : isPast
                                      ? 'text-bg-success bg-opacity-75'
                                      : 'text-bg-light border text-body-secondary'
                                }`}
                              >
                                {isPast && <i className="bi bi-check me-1" aria-hidden="true" />}
                                {STAGE_META[st].label}
                              </span>
                              {idx < STAGE_ORDER.length - 1 && (
                                <i className="bi bi-arrow-right text-body-tertiary" aria-hidden="true" />
                              )}
                            </div>
                          );
                        })}
                      </div>

                      <dl className="row g-1 mb-0">
                        <dt className="col-sm-3 text-body-secondary">Model ID</dt>
                        <dd className="col-sm-9 font-monospace text-break mb-1">{card.model_id}</dd>
                        <dt className="col-sm-3 text-body-secondary">Model family</dt>
                        <dd className="col-sm-9 mb-1">{card.model_family}</dd>
                        <dt className="col-sm-3 text-body-secondary">Experiment / Hash</dt>
                        <dd className="col-sm-9 font-monospace text-break mb-1">
                          {shortHash(card.experiment_id)} · {shortHash(card.results_sha256)}
                        </dd>
                        <dt className="col-sm-3 text-body-secondary">Dev test metrics</dt>
                        <dd className="col-sm-9 mb-1">
                          AUROC <strong>{fmt(card.test_auroc, 3)}</strong> · Brier <strong>{fmt(card.test_brier, 3)}</strong>
                        </dd>
                        <dt className="col-sm-3 text-body-secondary">Intended use</dt>
                        <dd className="col-sm-9 mb-0">{card.intended_use}</dd>
                      </dl>
                    </div>
                  </section>

                  {/* Governance Promotion form */}
                  <section className="card" aria-labelledby="reg-promote-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="reg-promote-h">
                        <i className="bi bi-person-check me-2 text-primary" aria-hidden="true" />
                        Governance promotion
                      </h2>
                      <span className="small text-body-secondary">
                        Human approver, role &amp; rationale enforced in Rust for Approved / Deployed
                      </span>
                    </div>
                    <div className="card-body small">
                      {card.stage === 'retired' ? (
                        <p className="text-body-secondary mb-0">
                          This model card is in the terminal <strong>Retired</strong> stage and cannot be promoted further.
                        </p>
                      ) : (
                        <>
                          <div className="row g-2 mb-3">
                            <div className="col-md-4">
                              <label className="form-label small mb-1" htmlFor="reg-target-stage">
                                Target stage
                              </label>
                              <select
                                id="reg-target-stage"
                                className="form-select form-select-sm"
                                value={targetStage}
                                onChange={(e) => setTargetStage(e.target.value as ModelStage)}
                              >
                                <option value="validated">Validated</option>
                                <option value="approved">Approved (requires human sign-off)</option>
                                <option value="deployed">Deployed (requires human sign-off)</option>
                                <option value="retired">Retired</option>
                              </select>
                            </div>
                            <div className="col-md-4">
                              <label className="form-label small mb-1" htmlFor="reg-approver">
                                Human approver {needsApproval && <span className="text-danger">*</span>}
                              </label>
                              <input
                                id="reg-approver"
                                type="text"
                                className="form-control form-control-sm"
                                placeholder="e.g. Dr. Grace Hopper"
                                value={approver}
                                onChange={(e) => setApprover(e.target.value)}
                              />
                            </div>
                            <div className="col-md-4">
                              <label className="form-label small mb-1" htmlFor="reg-role">
                                Governance role {needsApproval && <span className="text-danger">*</span>}
                              </label>
                              <input
                                id="reg-role"
                                type="text"
                                className="form-control form-control-sm"
                                placeholder="e.g. Clinical Safety Officer"
                                value={approverRole}
                                onChange={(e) => setApproverRole(e.target.value)}
                              />
                            </div>
                            <div className="col-md-4">
                              <label className="form-label small mb-1" htmlFor="reg-decision">
                                Decision
                              </label>
                              <select
                                id="reg-decision"
                                className="form-select form-select-sm"
                                value={decision}
                                onChange={(e) => setDecision(e.target.value)}
                              >
                                <option value="approved">approved</option>
                                <option value="conditional_approval">conditional_approval</option>
                              </select>
                            </div>
                            <div className="col-md-8">
                              <label className="form-label small mb-1" htmlFor="reg-rationale">
                                Clinical &amp; statistical rationale {needsApproval && <span className="text-danger">*</span>}
                              </label>
                              <input
                                id="reg-rationale"
                                type="text"
                                className="form-control form-control-sm"
                                placeholder="e.g. External AUROC verified, calibration O:E acceptable, subgroup audit reviewed."
                                value={rationale}
                                onChange={(e) => setRationale(e.target.value)}
                              />
                            </div>
                          </div>

                          <div className="d-flex flex-wrap align-items-center gap-2">
                            <button
                              type="button"
                              className="btn btn-primary btn-sm"
                              disabled={engineState !== 'ready'}
                              onClick={handlePromoteCard}
                            >
                              <i className="bi bi-arrow-up-right-circle me-1" aria-hidden="true" />
                              Promote to {STAGE_META[targetStage].label}
                            </button>
                            <span className="text-body-secondary">
                              Allowed from {STAGE_META[card.stage].label}:{' '}
                              {VALID_NEXT_STAGES[card.stage].map((s) => STAGE_META[s].label).join(', ')}
                            </span>
                          </div>
                        </>
                      )}
                    </div>
                  </section>

                  {/* Append-only Audit Trail */}
                  <section className="card" aria-labelledby="reg-audit-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="reg-audit-h">
                        <i className="bi bi-clock-history me-2 text-primary" aria-hidden="true" />
                        Append-only audit trail ({card.audit_trail.length})
                      </h2>
                      <span className="small text-body-secondary">
                        {card.approvals.length} recorded governance approval(s)
                      </span>
                    </div>
                    <div className="card-body">
                      <div className="table-responsive">
                        <table className="table table-sm align-middle small mb-0 stat-figure">
                          <thead>
                            <tr>
                              <th scope="col">Timestamp</th>
                              <th scope="col">Action</th>
                              <th scope="col">Transition</th>
                              <th scope="col">Actor</th>
                              <th scope="col">Governance note</th>
                            </tr>
                          </thead>
                          <tbody>
                            {card.audit_trail.map((ev, i) => (
                              <tr key={`${ev.timestamp}-${i}`}>
                                <td className="font-monospace text-nowrap">{ev.timestamp}</td>
                                <td>
                                  <span className="badge text-bg-light border">{ev.action}</span>
                                </td>
                                <td className="text-nowrap">
                                  {ev.from_stage ? `${ev.from_stage} → ${ev.to_stage}` : `→ ${ev.to_stage}`}
                                </td>
                                <td className="text-nowrap">{ev.actor}</td>
                                <td>{ev.note}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  </section>
                </>
              )}
            </div>
          )}

          {/* Tab 4: Tables & export */}
          {tab === 'export' && (
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              {!report ? (
                <div className="card">
                  <div className="card-body small text-body-secondary">
                    Run Sentinel monitoring to export publication-ready covariate drift tables, intersectional bias tables, and the full Markdown report.
                  </div>
                </div>
              ) : (
                <>
                  <section className="card" aria-labelledby="exp-report-h">
                    <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                      <h2 className="h6 mb-0" id="exp-report-h">
                        <i className="bi bi-file-earmark-text me-2 text-primary" aria-hidden="true" />
                        Full Sentinel monitoring report
                      </h2>
                      <div className="d-flex flex-wrap gap-2">
                        <button
                          type="button"
                          className="btn btn-sm btn-outline-primary"
                          onClick={() =>
                            download(
                              `sentinel_${shortHash(report.report_id)}.md`,
                              engine.sentinelMarkdown(report),
                              'text/markdown',
                            )
                          }
                        >
                          <i className="bi bi-markdown me-1" aria-hidden="true" />
                          Markdown report
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm btn-outline-secondary"
                          onClick={() =>
                            download(`sentinel_${shortHash(report.report_id)}.json`, JSON.stringify(report, null, 2))
                          }
                        >
                          <i className="bi bi-filetype-json me-1" aria-hidden="true" />
                          Report JSON
                        </button>
                      </div>
                    </div>
                    <div className="card-body small">
                      <p className="text-body-secondary mb-0">
                        Report ID <code>{shortHash(report.report_id)}</code> · Results SHA-256{' '}
                        <code>{shortHash(report.results_sha256)}</code> · Engine {report.engine_version}
                      </p>
                    </div>
                  </section>

                  <section className="card" aria-labelledby="exp-drift-h">
                    <div className="card-header">
                      <h2 className="h6 mb-0" id="exp-drift-h">
                        <i className="bi bi-table me-2 text-primary" aria-hidden="true" />
                        Covariate drift table export
                      </h2>
                    </div>
                    <div className="card-body">
                      <TableExportButtons
                        report={report}
                        table="drift"
                        name={`sentinel_drift_${shortHash(report.report_id)}`}
                      />
                      <pre className="code-block small mb-0" tabIndex={0}>
                        {engine.sentinelTableExport(report, 'drift', 'markdown')}
                      </pre>
                    </div>
                  </section>

                  {bias && (
                    <section className="card" aria-labelledby="exp-bias-h">
                      <div className="card-header">
                        <h2 className="h6 mb-0" id="exp-bias-h">
                          <i className="bi bi-people me-2 text-primary" aria-hidden="true" />
                          Intersectional bias table export
                        </h2>
                      </div>
                      <div className="card-body">
                        <TableExportButtons
                          report={report}
                          table="intersectional"
                          name={`sentinel_intersectional_${shortHash(report.report_id)}`}
                        />
                        <pre className="code-block small mb-0" tabIndex={0}>
                          {engine.sentinelTableExport(report, 'intersectional', 'markdown')}
                        </pre>
                      </div>
                    </section>
                  )}
                </>
              )}
            </div>
          )}

          {/* Tab 5: GlassBox trace */}
          {tab === 'trace' && (
            <>
              {report ? (
                <>
                  <p className="small text-body-secondary">
                    Every Sentinel covariate-shift, prediction-drift, intersectional-bias, and governance-synthesis step with its parameters and embedded Rust source. Also in{' '}
                    <Link to="/app/glassbox">GlassBox</Link>.
                  </p>
                  <TraceView key={report.report_id} steps={report.trace.steps} />
                </>
              ) : (
                <div className="card">
                  <div className="card-body small d-flex flex-wrap align-items-center justify-content-between gap-2">
                    <span className="text-body-secondary">
                      Run Sentinel monitoring to inspect its GlassBox provenance trace.
                    </span>
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={running || engineState !== 'ready'}
                      onClick={handleRunDemo}
                    >
                      <i className="bi bi-play-fill me-1" aria-hidden="true" />
                      Run Sentinel demo
                    </button>
                  </div>
                </div>
              )}
            </>
          )}
        </div>
      </div>
    </>
  );
}
