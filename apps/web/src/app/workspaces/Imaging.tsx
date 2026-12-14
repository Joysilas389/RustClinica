import { useRef, useState, type ChangeEvent } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { ClinicalImageView, IntensityHistogramChart } from '../../components/charts';
import { download, fmt, shortHash } from '../../lib/format';
import type { ClinicalImage, ImagingReport, ImagingSpec, QcStatus, TableFormat } from '../../lib/types';

// Clinical Imaging workspace (ADR 0020): image quality control (SNR, CNR, clipping, sharpness)
// and IBSI-inspired first-order & GLCM radiomics feature extraction, computed in Rust via WASM.

const DEFAULT_SPEC: ImagingSpec = {
  histogram_bins: 16,
  glcm_levels: 16,
  min_snr_db: 8.0,
  max_clip_fraction: 0.15,
  min_sharpness: 0.0005,
};

const QC_BADGE: Record<QcStatus, { cls: string; label: string; icon: string }> = {
  pass: { cls: 'text-bg-success', label: 'Pass', icon: 'bi-check-circle' },
  warn: { cls: 'text-bg-warning', label: 'Warn', icon: 'bi-exclamation-triangle' },
  fail: { cls: 'text-bg-danger', label: 'Fail', icon: 'bi-x-octagon' },
};

const nextFrame = () => new Promise((r) => setTimeout(r, 30));

function QcBadge({ status }: { status: QcStatus }) {
  const b = QC_BADGE[status];
  return (
    <span className={`badge ${b.cls} d-inline-flex align-items-center gap-1`}>
      <i className={`bi ${b.icon}`} aria-hidden="true" />
      {b.label}
    </span>
  );
}

function TableExportButtons({
  report,
  table,
  name,
}: {
  report: ImagingReport;
  table: 'qc' | 'features';
  name: string;
}) {
  const [copied, setCopied] = useState(false);
  const exp = (format: TableFormat, ext: string, type: string) =>
    download(`${name}.${ext}`, engine.imagingTableExport(report, table, format), type);
  const copy = async () => {
    const html = engine.imagingTableExport(report, table, 'html');
    try {
      await navigator.clipboard.write([
        new ClipboardItem({
          'text/html': new Blob([html], { type: 'text/html' }),
          'text/plain': new Blob([engine.imagingTableExport(report, table, 'csv')], { type: 'text/plain' }),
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

type TabId = 'viewer' | 'cohort' | 'tables' | 'trace';

export default function Imaging() {
  const { engineState, loadData } = useStore();
  const navigate = useNavigate();
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const [cohortName, setCohortName] = useState<string | null>(null);
  const [rawJson, setRawJson] = useState<string | null>(null);
  const [rawImages, setRawImages] = useState<ClinicalImage[]>([]);
  const [spec, setSpec] = useState<ImagingSpec>(DEFAULT_SPEC);
  const [lastRunSpec, setLastRunSpec] = useState<string | null>(null);
  const [report, setReport] = useState<ImagingReport | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [tab, setTab] = useState<TabId>('viewer');
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const runAnalysis = async (jsonText: string, nextSpec: ImagingSpec, sourceName: string) => {
    setRunning(true);
    setError(null);
    await nextFrame();
    try {
      const parsed = JSON.parse(jsonText) as ClinicalImage[];
      if (!Array.isArray(parsed) || parsed.length === 0) {
        throw new Error('Imaging cohort JSON must be a non-empty array of ClinicalImage records.');
      }
      const r = engine.analyzeImaging(jsonText, nextSpec);
      setCohortName(sourceName);
      setRawJson(jsonText);
      setRawImages(parsed);
      setReport(r);
      setLastRunSpec(JSON.stringify(nextSpec));
      setSelectedId((prev) => (prev && r.result.images.some((im) => im.id === prev) ? prev : r.result.images[0]?.id ?? null));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  };

  const handleLoadSynthetic = async () => {
    if (engineState !== 'ready') return;
    const json = engine.imagingSampleDataset();
    await runAnalysis(json, spec, 'synthetic_imaging_cohort.json (24 phantoms)');
  };

  const handleFileChange = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    try {
      const text = await file.text();
      await runAnalysis(text, spec, file.name);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleReanalyze = async () => {
    if (!rawJson || !cohortName || engineState !== 'ready') return;
    await runAnalysis(rawJson, spec, cohortName);
  };

  const sendToDataStudio = () => {
    if (!report) return;
    loadData('imaging_radiomics.csv', { kind: 'csv', text: report.result.radiomics_csv });
    navigate('/app/data');
  };

  const hiddenFileInput = (
    <input
      ref={fileInputRef}
      type="file"
      accept=".json,application/json"
      className="d-none"
      onChange={handleFileChange}
    />
  );

  if (!report) {
    return (
      <>
        {hiddenFileInput}
        <PageHeader
          icon="bi-image"
          title="Clinical Imaging"
          subtitle="Image quality control (SNR, CNR, clipping, sharpness) and IBSI-inspired first-order & GLCM radiomics computed in Rust."
        />
        {error && <div className="alert alert-danger small">{error}</div>}
        <EmptyState icon="bi-image" title="Load a clinical imaging cohort">
          Inspect grayscale clinical images with ROI overlays, run deterministic quality-control checks (SNR, CNR, saturation clipping, Laplacian sharpness), and extract IBSI-inspired first-order and 4-orientation GLCM radiomics features ready for Data Studio and downstream prediction models.
        </EmptyState>
        <div className="d-flex flex-wrap justify-content-center gap-2 mt-3">
          <button
            type="button"
            className="btn btn-primary btn-sm"
            disabled={engineState !== 'ready' || running}
            onClick={handleLoadSynthetic}
          >
            {running ? (
              <>
                <span className="spinner-border spinner-border-sm me-2" role="status" aria-hidden="true" />
                Analyzing phantoms…
              </>
            ) : (
              <>
                <i className="bi bi-images me-1" aria-hidden="true" />
                Load synthetic imaging cohort (24 phantoms)
              </>
            )}
          </button>
          <button
            type="button"
            className="btn btn-outline-secondary btn-sm"
            disabled={engineState !== 'ready' || running}
            onClick={() => fileInputRef.current?.click()}
          >
            <i className="bi bi-upload me-1" aria-hidden="true" />
            Upload imaging JSON
          </button>
        </div>
      </>
    );
  }

  const res = report.result;
  const selectedAnalysis = res.images.find((im) => im.id === selectedId) ?? res.images[0];
  const selectedRaw = rawImages.find((im) => im.id === selectedAnalysis?.id) ?? rawImages[0];
  const specDirty = Boolean(lastRunSpec && JSON.stringify(spec) !== lastRunSpec);

  return (
    <>
      {hiddenFileInput}
      <PageHeader
        icon="bi-image"
        title="Clinical Imaging"
        subtitle={
          <>
            QC &amp; IBSI-inspired radiomics on <span className="fw-semibold">{cohortName}</span>, computed in Rust
          </>
        }
        actions={
          <>
            <button type="button" className="btn btn-primary" onClick={sendToDataStudio}>
              <i className="bi bi-database-up me-1" aria-hidden="true" />
              Send radiomics to Data Studio
            </button>
            <button
              type="button"
              className="btn btn-outline-secondary"
              onClick={() => download(`imaging_${shortHash(report.report_id)}.md`, engine.imagingMarkdown(report), 'text/markdown')}
            >
              <i className="bi bi-markdown me-1" aria-hidden="true" />
              Report
            </button>
            <button
              type="button"
              className="btn btn-outline-secondary"
              onClick={() => download('imaging_spec.json', JSON.stringify(report.spec, null, 2))}
              title="Run the same analysis from the CLI: rustclinica imaging cohort.json imaging_spec.json"
            >
              <i className="bi bi-filetype-json me-1" aria-hidden="true" />
              Spec
            </button>
          </>
        }
      />

      <div className="row g-3">
        {/* Left configuration & image selector panel */}
        <div className="col-xl-3">
          <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
            {/* Cohort & image selector */}
            <div className="card">
              <div className="card-header d-flex justify-content-between align-items-center gap-2">
                <h2 className="h6 mb-0">
                  <i className="bi bi-images me-2" aria-hidden="true" />
                  Cohort ({res.n_images})
                </h2>
                <span className="badge text-bg-light border">
                  {res.n_pass}/{res.n_images} pass
                </span>
              </div>
              <div className="card-body">
                <div className="d-flex flex-wrap gap-2 mb-3">
                  <button
                    type="button"
                    className="btn btn-sm btn-outline-primary flex-grow-1"
                    disabled={engineState !== 'ready' || running}
                    onClick={() => fileInputRef.current?.click()}
                  >
                    <i className="bi bi-upload me-1" aria-hidden="true" />
                    Upload JSON
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm btn-outline-secondary flex-grow-1"
                    disabled={engineState !== 'ready' || running}
                    onClick={handleLoadSynthetic}
                  >
                    <i className="bi bi-arrow-repeat me-1" aria-hidden="true" />
                    Synthetic
                  </button>
                </div>

                <label className="form-label small mb-1" htmlFor="img-select">
                  Selected image
                </label>
                <select
                  id="img-select"
                  className="form-select form-select-sm mb-2"
                  value={selectedAnalysis?.id ?? ''}
                  onChange={(e) => setSelectedId(e.target.value)}
                >
                  {res.images.map((im) => (
                    <option key={im.id} value={im.id}>
                      {im.id} · {im.qc.status.toUpperCase()}
                      {im.label ? ` · ${im.label}` : ''}
                    </option>
                  ))}
                </select>

                <div className="list-group list-group-flush border rounded overflow-auto" style={{ maxHeight: 260 }}>
                  {res.images.map((im) => {
                    const active = im.id === selectedAnalysis?.id;
                    return (
                      <button
                        key={im.id}
                        type="button"
                        className={`list-group-item list-group-item-action py-2 px-2 d-flex justify-content-between align-items-center gap-2 ${active ? 'active' : ''}`}
                        onClick={() => setSelectedId(im.id)}
                      >
                        <span className="min-w-0 text-start">
                          <span className="d-block small fw-semibold text-truncate">{im.id}</span>
                          <span className={`d-block text-truncate ${active ? 'opacity-75' : 'text-body-secondary'}`} style={{ fontSize: '0.75rem' }}>
                            {im.modality}
                            {im.label ? ` · ${im.label}` : ''}
                          </span>
                        </span>
                        <span className="flex-shrink-0">
                          <QcBadge status={im.qc.status} />
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>
            </div>

            {/* QC & Radiomics parameters */}
            <div className="card">
              <div className="card-header">
                <h2 className="h6 mb-0">
                  <i className="bi bi-sliders2 me-2" aria-hidden="true" />
                  QC &amp; radiomics settings
                </h2>
              </div>
              <div className="card-body">
                <div className="mb-2">
                  <label className="form-label small mb-1" htmlFor="img-bins">
                    Histogram bins
                  </label>
                  <input
                    id="img-bins"
                    type="number"
                    min={2}
                    max={128}
                    step={1}
                    className="form-control form-control-sm"
                    value={spec.histogram_bins}
                    onChange={(e) => {
                      const v = Math.floor(Number(e.target.value) || 16);
                      setSpec({ ...spec, histogram_bins: Math.max(2, Math.min(128, v)) });
                    }}
                  />
                </div>

                <div className="mb-2">
                  <label className="form-label small mb-1" htmlFor="img-glcm">
                    GLCM grey levels
                  </label>
                  <input
                    id="img-glcm"
                    type="number"
                    min={2}
                    max={64}
                    step={1}
                    className="form-control form-control-sm"
                    value={spec.glcm_levels}
                    onChange={(e) => {
                      const v = Math.floor(Number(e.target.value) || 16);
                      setSpec({ ...spec, glcm_levels: Math.max(2, Math.min(64, v)) });
                    }}
                  />
                </div>

                <div className="mb-2">
                  <label className="form-label small mb-1" htmlFor="img-snr">
                    Min SNR (dB)
                  </label>
                  <input
                    id="img-snr"
                    type="number"
                    step={0.5}
                    className="form-control form-control-sm"
                    value={spec.min_snr_db}
                    onChange={(e) => setSpec({ ...spec, min_snr_db: Number(e.target.value) })}
                  />
                </div>

                <div className="mb-2">
                  <label className="form-label small mb-1" htmlFor="img-clip">
                    Max clip fraction (0–1)
                  </label>
                  <input
                    id="img-clip"
                    type="number"
                    min={0}
                    max={1}
                    step={0.01}
                    className="form-control form-control-sm"
                    value={spec.max_clip_fraction}
                    onChange={(e) => {
                      const v = Number(e.target.value);
                      setSpec({ ...spec, max_clip_fraction: Number.isFinite(v) ? Math.max(0, Math.min(1, v)) : 0.15 });
                    }}
                  />
                </div>

                <div className="mb-3">
                  <label className="form-label small mb-1" htmlFor="img-sharp">
                    Min Laplacian sharpness
                  </label>
                  <input
                    id="img-sharp"
                    type="number"
                    min={0}
                    step={0.0001}
                    className="form-control form-control-sm"
                    value={spec.min_sharpness}
                    onChange={(e) => {
                      const v = Number(e.target.value);
                      setSpec({ ...spec, min_sharpness: Number.isFinite(v) ? Math.max(0, v) : 0.0005 });
                    }}
                  />
                </div>

                <button
                  type="button"
                  className="btn btn-primary btn-sm w-100"
                  disabled={running || engineState !== 'ready'}
                  onClick={handleReanalyze}
                >
                  {running ? (
                    <>
                      <span className="spinner-border spinner-border-sm me-2" role="status" aria-hidden="true" />
                      Re-analyzing…
                    </>
                  ) : (
                    <>
                      <i className="bi bi-play-fill me-1" aria-hidden="true" />
                      Apply &amp; re-analyze
                    </>
                  )}
                </button>

                {specDirty && !running && (
                  <p className="small text-body-secondary mt-2 mb-0">
                    Parameters changed — click <strong>Apply &amp; re-analyze</strong> to update QC and radiomics.
                  </p>
                )}
              </div>
            </div>
          </div>
        </div>

        {/* Right results panel */}
        <div className="col-xl-9 min-w-0">
          {error && <div className="alert alert-danger small">{error}</div>}

          {res.warnings.map((w) => (
            <div key={w} className="alert alert-warning small py-2">
              <i className="bi bi-exclamation-triangle me-2" aria-hidden="true" />
              {w}
            </div>
          ))}

          {/* 4 KPI Stat cards */}
          <div className="row g-3 mb-3">
            <div className="col-6 col-lg-3">
              <Stat
                label="Cohort QC pass rate"
                value={`${(res.pass_rate * 100).toFixed(1)}%`}
                hint={`${res.n_pass} pass · ${res.n_warn} warn · ${res.n_fail} fail`}
                icon="bi-shield-check"
              />
            </div>
            <div className="col-6 col-lg-3">
              <Stat
                label="Selected SNR / CNR"
                value={selectedAnalysis ? `${fmt(selectedAnalysis.qc.snr_db, 1)} dB / ${fmt(selectedAnalysis.qc.cnr, 2)}` : '—'}
                hint={selectedAnalysis ? `${selectedAnalysis.id} · sharpness ${selectedAnalysis.qc.sharpness.toExponential(2)}` : undefined}
                icon="bi-reception-4"
              />
            </div>
            <div className="col-6 col-lg-3">
              <Stat
                label="First-order mean & entropy"
                value={selectedAnalysis ? `${fmt(selectedAnalysis.first_order.mean, 3)} / ${fmt(selectedAnalysis.first_order.entropy, 2)} b` : '—'}
                hint={selectedAnalysis ? `SD ${fmt(selectedAnalysis.first_order.sd, 3)} · median ${fmt(selectedAnalysis.first_order.median, 3)}` : undefined}
                icon="bi-bar-chart"
              />
            </div>
            <div className="col-6 col-lg-3">
              <Stat
                label="GLCM contrast & homogeneity"
                value={selectedAnalysis ? `${fmt(selectedAnalysis.glcm.contrast, 2)} / ${fmt(selectedAnalysis.glcm.homogeneity, 3)}` : '—'}
                hint={selectedAnalysis ? `Corr ${fmt(selectedAnalysis.glcm.correlation, 3)} · ASM ${fmt(selectedAnalysis.glcm.asm, 3)}` : undefined}
                icon="bi-grid-3x3"
              />
            </div>
          </div>

          {/* Navigation tabs */}
          <ul className="nav nav-tabs mb-3" role="tablist">
            <li className="nav-item" role="presentation">
              <button
                type="button"
                role="tab"
                className={`nav-link ${tab === 'viewer' ? 'active' : ''}`}
                aria-selected={tab === 'viewer'}
                onClick={() => setTab('viewer')}
              >
                <i className="bi bi-image me-1" aria-hidden="true" />
                Viewer &amp; QC
              </button>
            </li>
            <li className="nav-item" role="presentation">
              <button
                type="button"
                role="tab"
                className={`nav-link ${tab === 'cohort' ? 'active' : ''}`}
                aria-selected={tab === 'cohort'}
                onClick={() => setTab('cohort')}
              >
                <i className="bi bi-table me-1" aria-hidden="true" />
                Cohort radiomics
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
                <i className="bi bi-download me-1" aria-hidden="true" />
                Tables &amp; export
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
                <i className="bi bi-eye me-1" aria-hidden="true" />
                GlassBox trace
              </button>
            </li>
          </ul>

          {/* Tab 1: Viewer & QC */}
          {tab === 'viewer' && selectedAnalysis && selectedRaw && (
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              <div className="row g-3">
                <div className="col-lg-6 min-w-0">
                  <section className="card h-100" aria-labelledby="img-view-h">
                    <div className="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                      <h2 className="h6 mb-0" id="img-view-h">
                        <i className="bi bi-aspect-ratio me-2 text-primary" aria-hidden="true" />
                        Image viewer &amp; ROI
                      </h2>
                      <QcBadge status={selectedAnalysis.qc.status} />
                    </div>
                    <div className="card-body">
                      <Figure
                        title={`${selectedAnalysis.id} (${selectedAnalysis.modality}${selectedAnalysis.label ? ` · ${selectedAnalysis.label}` : ''})`}
                        filename={`imaging_${selectedAnalysis.id}_${shortHash(report.report_id)}`}
                        caption={
                          selectedAnalysis.roi
                            ? `Grayscale pixel grid (${selectedAnalysis.width}×${selectedAnalysis.height}) with dashed ROI box at (${selectedAnalysis.roi.x}, ${selectedAnalysis.roi.y}) size ${selectedAnalysis.roi.width}×${selectedAnalysis.roi.height}. Hover any pixel to inspect coordinates, intensity, and ROI membership.`
                            : `Grayscale pixel grid (${selectedAnalysis.width}×${selectedAnalysis.height}). Radiomics computed over full image. Hover any pixel to inspect intensity.`
                        }
                      >
                        <ClinicalImageView image={selectedRaw} analysis={selectedAnalysis} />
                      </Figure>
                    </div>
                  </section>
                </div>

                <div className="col-lg-6 min-w-0">
                  <section className="card h-100" aria-labelledby="img-hist-h">
                    <div className="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                      <h2 className="h6 mb-0" id="img-hist-h">
                        <i className="bi bi-bar-chart-fill me-2 text-primary" aria-hidden="true" />
                        Intensity distribution
                      </h2>
                      <span className="small text-body-secondary">
                        n = {selectedAnalysis.first_order.n_pixels} px · {selectedAnalysis.first_order.histogram.length} bins
                      </span>
                    </div>
                    <div className="card-body">
                      <Figure
                        title={`First-order intensity histogram · ${selectedAnalysis.id}`}
                        filename={`imaging_hist_${selectedAnalysis.id}_${shortHash(report.report_id)}`}
                        caption="Equal-width ROI intensity histogram with mean (solid orange) and median (dashed green) markers. Hover any bar for exact intensity bounds and pixel share."
                      >
                        <IntensityHistogramChart
                          bins={selectedAnalysis.first_order.histogram}
                          mean={selectedAnalysis.first_order.mean}
                          median={selectedAnalysis.first_order.median}
                        />
                      </Figure>
                    </div>
                  </section>
                </div>
              </div>

              {/* QC flags & detailed metrics card */}
              <div className="row g-3">
                <div className="col-lg-5 min-w-0">
                  <section className="card h-100" aria-labelledby="img-qc-h">
                    <div className="card-header d-flex justify-content-between align-items-center gap-2">
                      <h2 className="h6 mb-0" id="img-qc-h">
                        <i className="bi bi-shield-check me-2 text-primary" aria-hidden="true" />
                        Quality control metrics
                      </h2>
                      <QcBadge status={selectedAnalysis.qc.status} />
                    </div>
                    <div className="card-body small">
                      {selectedAnalysis.qc.flags.length === 0 ? (
                        <div className="alert alert-success py-2 small mb-3">
                          <i className="bi bi-check-circle me-1" aria-hidden="true" />
                          All QC thresholds satisfied.
                        </div>
                      ) : (
                        <div className={`alert ${selectedAnalysis.qc.status === 'fail' ? 'alert-warning' : 'alert-info'} py-2 small mb-3`}>
                          <div className="fw-semibold mb-1">Triggered QC flags</div>
                          <ul className="mb-0 ps-3">
                            {selectedAnalysis.qc.flags.map((f) => (
                              <li key={f}>{f}</li>
                            ))}
                          </ul>
                        </div>
                      )}
                      <dl className="row mb-0">
                        <dt className="col-7 text-body-secondary">SNR (dB)</dt>
                        <dd className="col-5 text-end fw-semibold mb-1">{fmt(selectedAnalysis.qc.snr_db, 2)} dB</dd>
                        <dt className="col-7 text-body-secondary">CNR</dt>
                        <dd className="col-5 text-end fw-semibold mb-1">{fmt(selectedAnalysis.qc.cnr, 3)}</dd>
                        <dt className="col-7 text-body-secondary">Dynamic range</dt>
                        <dd className="col-5 text-end fw-semibold mb-1">{fmt(selectedAnalysis.qc.dynamic_range, 4)}</dd>
                        <dt className="col-7 text-body-secondary">Clipped low</dt>
                        <dd className="col-5 text-end fw-semibold mb-1">{(selectedAnalysis.qc.clipped_low_fraction * 100).toFixed(1)}%</dd>
                        <dt className="col-7 text-body-secondary">Clipped high</dt>
                        <dd className="col-5 text-end fw-semibold mb-1">{(selectedAnalysis.qc.clipped_high_fraction * 100).toFixed(1)}%</dd>
                        <dt className="col-7 text-body-secondary">Laplacian sharpness</dt>
                        <dd className="col-5 text-end fw-semibold mb-0">{selectedAnalysis.qc.sharpness.toExponential(3)}</dd>
                      </dl>
                    </div>
                  </section>
                </div>

                <div className="col-lg-7 min-w-0">
                  <section className="card h-100" aria-labelledby="img-rad-h">
                    <div className="card-header">
                      <h2 className="h6 mb-0" id="img-rad-h">
                        <i className="bi bi-grid-3x3-gap me-2 text-primary" aria-hidden="true" />
                        First-order &amp; GLCM radiomics ({selectedAnalysis.glcm.levels} levels)
                      </h2>
                    </div>
                    <div className="card-body small">
                      <div className="row g-3">
                        <div className="col-sm-6 min-w-0">
                          <div className="fw-semibold text-uppercase text-body-secondary mb-2" style={{ fontSize: '0.72rem' }}>
                            First-order intensity
                          </div>
                          <dl className="row mb-0">
                            <dt className="col-6 text-body-secondary">Mean / SD</dt>
                            <dd className="col-6 text-end mb-1">{fmt(selectedAnalysis.first_order.mean, 3)} ± {fmt(selectedAnalysis.first_order.sd, 3)}</dd>
                            <dt className="col-6 text-body-secondary">Median / IQR</dt>
                            <dd className="col-6 text-end mb-1">{fmt(selectedAnalysis.first_order.median, 3)} ({fmt(selectedAnalysis.first_order.iqr, 3)})</dd>
                            <dt className="col-6 text-body-secondary">P10 – P90</dt>
                            <dd className="col-6 text-end mb-1">{fmt(selectedAnalysis.first_order.p10, 3)} – {fmt(selectedAnalysis.first_order.p90, 3)}</dd>
                            <dt className="col-6 text-body-secondary">Min – Max</dt>
                            <dd className="col-6 text-end mb-1">{fmt(selectedAnalysis.first_order.min, 3)} – {fmt(selectedAnalysis.first_order.max, 3)}</dd>
                            <dt className="col-6 text-body-secondary">Skewness</dt>
                            <dd className="col-6 text-end mb-1">{fmt(selectedAnalysis.first_order.skewness, 3)}</dd>
                            <dt className="col-6 text-body-secondary">Excess kurtosis</dt>
                            <dd className="col-6 text-end mb-1">{fmt(selectedAnalysis.first_order.kurtosis, 3)}</dd>
                            <dt className="col-6 text-body-secondary">Energy</dt>
                            <dd className="col-6 text-end mb-1">{fmt(selectedAnalysis.first_order.energy, 2)}</dd>
                            <dt className="col-6 text-body-secondary">Entropy (bits)</dt>
                            <dd className="col-6 text-end mb-0">{fmt(selectedAnalysis.first_order.entropy, 3)}</dd>
                          </dl>
                        </div>

                        <div className="col-sm-6 min-w-0">
                          <div className="fw-semibold text-uppercase text-body-secondary mb-2" style={{ fontSize: '0.72rem' }}>
                            GLCM texture (0°, 45°, 90°, 135°)
                          </div>
                          <dl className="row mb-0">
                            <dt className="col-7 text-body-secondary">Contrast</dt>
                            <dd className="col-5 text-end mb-1">{fmt(selectedAnalysis.glcm.contrast, 3)}</dd>
                            <dt className="col-7 text-body-secondary">Dissimilarity</dt>
                            <dd className="col-5 text-end mb-1">{fmt(selectedAnalysis.glcm.dissimilarity, 3)}</dd>
                            <dt className="col-7 text-body-secondary">Homogeneity</dt>
                            <dd className="col-5 text-end mb-1">{fmt(selectedAnalysis.glcm.homogeneity, 4)}</dd>
                            <dt className="col-7 text-body-secondary">ASM</dt>
                            <dd className="col-5 text-end mb-1">{fmt(selectedAnalysis.glcm.asm, 4)}</dd>
                            <dt className="col-7 text-body-secondary">GLCM Energy</dt>
                            <dd className="col-5 text-end mb-1">{fmt(selectedAnalysis.glcm.energy, 4)}</dd>
                            <dt className="col-7 text-body-secondary">Correlation</dt>
                            <dd className="col-5 text-end mb-0">{fmt(selectedAnalysis.glcm.correlation, 4)}</dd>
                          </dl>
                        </div>
                      </div>
                    </div>
                  </section>
                </div>
              </div>
            </div>
          )}

          {/* Tab 2: Cohort radiomics */}
          {tab === 'cohort' && (
            <section className="card" aria-labelledby="img-cohort-h">
              <div className="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                <h2 className="h6 mb-0" id="img-cohort-h">
                  <i className="bi bi-table me-2 text-primary" aria-hidden="true" />
                  Cohort QC &amp; radiomics ({res.images.length} images)
                </h2>
                <span className="small text-body-secondary">Click any row to inspect that image in the viewer</span>
              </div>
              <div className="card-body">
                <div className="table-responsive">
                  <table className="table table-sm table-hover align-middle small mb-0 stat-figure">
                    <thead>
                      <tr>
                        <th scope="col">ID</th>
                        <th scope="col">Modality</th>
                        <th scope="col">Label</th>
                        <th scope="col">QC</th>
                        <th scope="col">SNR (dB)</th>
                        <th scope="col">CNR</th>
                        <th scope="col">Mean</th>
                        <th scope="col">SD</th>
                        <th scope="col">Entropy</th>
                        <th scope="col">GLCM Contrast</th>
                        <th scope="col">Homogeneity</th>
                        <th scope="col">Flags</th>
                      </tr>
                    </thead>
                    <tbody>
                      {res.images.map((im) => {
                        const isSel = im.id === selectedAnalysis?.id;
                        return (
                          <tr
                            key={im.id}
                            className={isSel ? 'table-primary' : undefined}
                            style={{ cursor: 'pointer' }}
                            onClick={() => {
                              setSelectedId(im.id);
                              setTab('viewer');
                            }}
                          >
                            <td className="fw-semibold text-nowrap">{im.id}</td>
                            <td>{im.modality}</td>
                            <td>{im.label ?? '—'}</td>
                            <td><QcBadge status={im.qc.status} /></td>
                            <td>{fmt(im.qc.snr_db, 2)}</td>
                            <td>{fmt(im.qc.cnr, 2)}</td>
                            <td>{fmt(im.first_order.mean, 3)}</td>
                            <td>{fmt(im.first_order.sd, 3)}</td>
                            <td>{fmt(im.first_order.entropy, 3)}</td>
                            <td>{fmt(im.glcm.contrast, 2)}</td>
                            <td>{fmt(im.glcm.homogeneity, 3)}</td>
                            <td className="text-body-secondary">
                              {im.qc.flags.length > 0 ? im.qc.flags.join('; ') : '—'}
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

          {/* Tab 3: Tables & export */}
          {tab === 'tables' && (
            <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              <section className="card" aria-labelledby="img-exp-qc-h">
                <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
                  <h2 className="h6 mb-0" id="img-exp-qc-h">
                    <i className="bi bi-shield-check me-2 text-primary" aria-hidden="true" />
                    Quality control table
                  </h2>
                  <div className="d-flex flex-wrap gap-1">
                    <button
                      type="button"
                      className="btn btn-sm btn-outline-primary"
                      onClick={() => download(`imaging_${shortHash(report.report_id)}.md`, engine.imagingMarkdown(report), 'text/markdown')}
                    >
                      <i className="bi bi-markdown me-1" aria-hidden="true" />
                      Full Markdown report
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-outline-secondary"
                      onClick={() => download(`imaging_radiomics_${shortHash(report.report_id)}.csv`, res.radiomics_csv, 'text/csv')}
                    >
                      <i className="bi bi-filetype-csv me-1" aria-hidden="true" />
                      Radiomics CSV
                    </button>
                  </div>
                </div>
                <div className="card-body">
                  <TableExportButtons report={report} table="qc" name={`imaging_qc_${shortHash(report.report_id)}`} />
                  <p className="small text-body-secondary mb-2">
                    Report ID <code>{shortHash(report.report_id)}</code> · Results SHA-256 <code>{shortHash(report.results_sha256)}</code> · Engine {report.engine_version}
                  </p>
                  <pre className="code-block small mb-0" tabIndex={0}>
                    {engine.imagingTableExport(report, 'qc', 'markdown')}
                  </pre>
                </div>
              </section>

              <section className="card" aria-labelledby="img-exp-feat-h">
                <div className="card-header">
                  <h2 className="h6 mb-0" id="img-exp-feat-h">
                    <i className="bi bi-grid-3x3 me-2 text-primary" aria-hidden="true" />
                    Radiomics features table
                  </h2>
                </div>
                <div className="card-body">
                  <TableExportButtons report={report} table="features" name={`imaging_features_${shortHash(report.report_id)}`} />
                  <pre className="code-block small mb-0" tabIndex={0}>
                    {engine.imagingTableExport(report, 'features', 'markdown')}
                  </pre>
                </div>
              </section>
            </div>
          )}

          {/* Tab 4: GlassBox trace */}
          {tab === 'trace' && (
            <>
              <p className="small text-body-secondary">
                Each step with its parameters and the Rust source that computed it. Also in <Link to="/app/glassbox">GlassBox</Link>.
              </p>
              <TraceView key={report.report_id} steps={report.trace.steps} />
            </>
          )}
        </div>
      </div>
    </>
  );
}
