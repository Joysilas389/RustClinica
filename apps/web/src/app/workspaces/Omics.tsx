import { useEffect, useMemo, useState } from 'react';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { CalibrationChart, GroupedScatter, HBarChart, RocCurves, formatPValue, type GroupedPoint } from '../../components/charts';
import { download, fmt, shortHash } from '../../lib/format';
import type { OmicsModelKind, OmicsReport, OmicsSpec } from '../../lib/types';

// Proteomics: import, sample linkage, QC, normalisation, protein-by-protein association and
// elastic-net risk scores under nested cross-validation. Every number comes from
// crates/rustclinica-omics (via crates/rustclinica-engine/src/omics.rs) compiled to WebAssembly.

const MODEL_LABEL: Record<OmicsModelKind, string> = { clinical: 'Clinical only', proteins: 'Proteins only', combined: 'Clinical + proteins' };
const pct = (v: number) => `${(100 * v).toFixed(1)}%`;
type Tab = 'qc' | 'association' | 'risk' | 'trace';

interface Settings {
  participants: number;
  proteins: number;
  isNull: boolean;
  plateCentring: boolean;
  imputation: 'none' | 'half_min' | 'knn';
  fdr: number;
  outerFolds: number;
  alphas: 'lasso' | 'both';
  bootstrap: number;
}

const DEFAULTS: Settings = { participants: 300, proteins: 200, isNull: false, plateCentring: false, imputation: 'none', fdr: 0.05, outerFolds: 5, alphas: 'lasso', bootstrap: 500 };

function buildSpec(base: OmicsSpec, s: Settings): OmicsSpec {
  const imputation = s.imputation === 'knn' ? { method: 'knn' as const, k: 10 } : { method: s.imputation };
  const normalise = { ...base.normalise, plate_centring: s.plateCentring, imputation };
  return {
    ...base,
    normalise,
    association: base.association ? { ...base.association, fdr: s.fdr } : base.association,
    risk: base.risk ? { ...base.risk, normalise, outer_folds: s.outerFolds, alphas: s.alphas === 'lasso' ? [1] : [0.5, 1], bootstrap: s.bootstrap } : base.risk,
  };
}

function Field({ id, label, children }: { id: string; label: string; children: React.ReactNode }) {
  return (
    <div className="mb-2">
      <label className="form-label small mb-1" htmlFor={id}>{label}</label>
      {children}
    </div>
  );
}

function SettingsCard({ s, set, onRun, running, ready }: { s: Settings; set: (s: Settings) => void; onRun: () => void; running: boolean; ready: boolean }) {
  const num = (k: keyof Settings) => (e: React.ChangeEvent<HTMLInputElement | HTMLSelectElement>) => set({ ...s, [k]: Number(e.target.value) });
  return (
    <div className="card">
      <div className="card-header"><h2 className="h6 mb-0"><i className="bi bi-sliders me-2" aria-hidden="true" />Synthetic study</h2></div>
      <div className="card-body">
        <p className="small text-body-secondary">A synthetic Olink-like pregnancy cohort generated in Rust: four plates, a planted plate effect, a few bad samples, and eight proteins that raise the risk of gestational diabetes (GDM). No real participants.</p>
        <div className="row g-2">
          <div className="col-6">
            <Field id="om-n" label="Participants">
              <input id="om-n" type="number" min={60} max={1000} step={20} className="form-control form-control-sm" value={s.participants} onChange={num('participants')} />
            </Field>
          </div>
          <div className="col-6">
            <Field id="om-p" label="Proteins">
              <input id="om-p" type="number" min={20} max={1500} step={20} className="form-control form-control-sm" value={s.proteins} onChange={num('proteins')} />
            </Field>
          </div>
        </div>
        <div className="form-check mb-2">
          <input className="form-check-input" type="checkbox" id="om-null" checked={s.isNull} onChange={(e) => set({ ...s, isNull: e.target.checked })} />
          <label className="form-check-label small" htmlFor="om-null">Null data (no protein carries signal)</label>
        </div>
        <hr className="my-2" />
        <div className="small fw-semibold mb-1">Normalisation</div>
        <div className="form-check mb-2">
          <input className="form-check-input" type="checkbox" id="om-plate" checked={s.plateCentring} onChange={(e) => set({ ...s, plateCentring: e.target.checked })} />
          <label className="form-check-label small" htmlFor="om-plate">Centre each plate on its median</label>
        </div>
        <Field id="om-imp" label="Missing values">
          <select id="om-imp" className="form-select form-select-sm" value={s.imputation} onChange={(e) => set({ ...s, imputation: e.target.value as Settings['imputation'] })}>
            <option value="none">Leave missing (complete cases per protein)</option>
            <option value="half_min">Half the minimum (1 log2 unit below)</option>
            <option value="knn">k nearest samples (k = 10)</option>
          </select>
        </Field>
        <hr className="my-2" />
        <div className="small fw-semibold mb-1">Association and risk scores</div>
        <div className="row g-2">
          <div className="col-6">
            <Field id="om-fdr" label="False discovery rate">
              <select id="om-fdr" className="form-select form-select-sm" value={s.fdr} onChange={num('fdr')}>
                {[0.01, 0.05, 0.1].map((v) => <option key={v} value={v}>{v}</option>)}
              </select>
            </Field>
          </div>
          <div className="col-6">
            <Field id="om-folds" label="Outer folds">
              <select id="om-folds" className="form-select form-select-sm" value={s.outerFolds} onChange={num('outerFolds')}>
                {[3, 5, 10].map((v) => <option key={v} value={v}>{v}</option>)}
              </select>
            </Field>
          </div>
          <div className="col-12">
            <Field id="om-alpha" label="Penalty">
              <select id="om-alpha" className="form-select form-select-sm" value={s.alphas} onChange={(e) => set({ ...s, alphas: e.target.value as Settings['alphas'] })}>
                <option value="lasso">Lasso (α = 1)</option>
                <option value="both">Tune α ∈ {'{0.5, 1}'}</option>
              </select>
            </Field>
          </div>
          <div className="col-12">
            <Field id="om-boot" label="Bootstrap resamples">
              <select id="om-boot" className="form-select form-select-sm" value={s.bootstrap} onChange={num('bootstrap')}>
                {[200, 500, 1000, 2000].map((v) => <option key={v} value={v}>{v}</option>)}
              </select>
            </Field>
          </div>
        </div>
        <button type="button" className="btn btn-primary w-100 mt-2" onClick={onRun} disabled={!ready || running}>
          {running ? <><span className="spinner-border spinner-border-sm me-2" aria-hidden="true" />Running in Rust…</> : <><i className="bi bi-play-fill me-1" aria-hidden="true" />Run analysis</>}
        </button>
        <p className="small text-body-secondary mt-2 mb-0">Nested cross-validation fits every model many times; larger studies take longer. The CLI and REST API run the same analysis on your own files.</p>
      </div>
    </div>
  );
}

function QcView({ report }: { report: OmicsReport }) {
  const qc = report.qc;
  const pts: GroupedPoint[] = qc.samples
    .filter((s) => s.pc1 !== null && s.pc1 !== undefined && s.pc2 !== null && s.pc2 !== undefined)
    .map((s) => ({ x: s.pc1!, y: s.pc2!, group: s.excluded ? 1 : 0, label: s.sample_id, labelled: s.excluded && s.reasons.some((r) => r.startsWith('PCA')) }));
  const ve = qc.pca?.variance_explained ?? [];
  const excludedSamples = qc.samples.filter((s) => s.excluded);
  const excludedProteins = qc.proteins.filter((p) => p.excluded);
  const reasons = Object.entries(qc.summary).filter(([, n]) => n > 0).map(([name, value]) => ({ name: name.replace(/_/g, ' '), value }));
  return (
    <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
      <section className="card" aria-labelledby="om-qc-pca">
        <div className="card-header"><h2 className="h6 mb-0" id="om-qc-pca"><i className="bi bi-bullseye me-2 text-primary" aria-hidden="true" />Sample QC</h2></div>
        <div className="card-body">
          <div className="row g-3">
            <div className="col-lg-6">
              <Figure title="Principal components of every sample" filename={`omics_pca_${shortHash(report.report_id)}`} caption={`PC1 explains ${ve[0] !== undefined ? pct(ve[0]) : '—'} and PC2 ${ve[1] !== undefined ? pct(ve[1]) : '—'} of the variance (${qc.pca?.n_proteins ?? 0} proteins with no missing values, centred and scaled). Squares: samples excluded by QC; PCA outliers are named.`}>
                <GroupedScatter points={pts} groups={['Kept', 'Excluded']} xLabel="PC1" yLabel="PC2" label="PCA scores of every sample, excluded samples marked" />
              </Figure>
            </div>
            <div className="col-lg-6 min-w-0">
              {reasons.length > 0 && (
                <Figure title="Exclusions by rule" filename={`omics_qc_rules_${shortHash(report.report_id)}`} caption="Samples and proteins failing each QC rule. One sample can fail several rules.">
                  <HBarChart items={reasons} label="Samples and proteins failing each QC rule" valueLabel="Count" />
                </Figure>
              )}
            </div>
          </div>
          <h3 className="h6 mt-3">Excluded samples ({excludedSamples.length})</h3>
          <div className="table-responsive" style={{ maxHeight: 260 }}>
            <table className="table table-sm small mb-0 stat-figure">
              <thead className="sticky-top bg-body"><tr><th scope="col">Sample</th><th scope="col">Plate</th><th scope="col">Missing</th><th scope="col">Below LOD</th><th scope="col">Reasons</th></tr></thead>
              <tbody>
                {excludedSamples.map((s) => (
                  <tr key={s.sample_id}>
                    <td>{s.sample_id}</td>
                    <td>{s.plate ?? '—'}</td>
                    <td>{pct(s.missing_share)}</td>
                    <td>{pct(s.below_lod_share)}</td>
                    <td>{s.reasons.join('; ')}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <h3 className="h6 mt-3">Excluded proteins ({excludedProteins.length})</h3>
          <div className="table-responsive" style={{ maxHeight: 220 }}>
            <table className="table table-sm small mb-0 stat-figure">
              <thead className="sticky-top bg-body"><tr><th scope="col">Protein</th><th scope="col">Panel</th><th scope="col">Missing</th><th scope="col">Below LOD</th><th scope="col">Reasons</th></tr></thead>
              <tbody>
                {excludedProteins.map((p) => (
                  <tr key={p.id}>
                    <td>{p.id}</td>
                    <td>{p.panel ?? '—'}</td>
                    <td>{pct(p.missing_share)}</td>
                    <td>{pct(p.below_lod_share)}</td>
                    <td>{p.reasons.join('; ')}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </section>
      <section className="card" aria-labelledby="om-qc-plates">
        <div className="card-header"><h2 className="h6 mb-0" id="om-qc-plates"><i className="bi bi-grid-3x3 me-2 text-primary" aria-hidden="true" />Plate effects</h2></div>
        <div className="card-body">
          <p className="small">Share of each protein's variance explained by plate (R²), before and after normalisation. A large plate effect confounds associations when plates differ in case mix.</p>
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure">
              <thead><tr><th scope="col" /><th scope="col">Median R²</th><th scope="col">Proteins with R² &gt; 10%</th><th scope="col">Plates</th></tr></thead>
              <tbody>
                <tr><th scope="row">Before</th><td>{fmt(report.plates_before.median_r_squared, 3)}</td><td>{report.plates_before.proteins_over_10_percent}</td><td>{report.plates_before.plates.length}</td></tr>
                <tr><th scope="row">After</th><td>{fmt(report.plates_after.median_r_squared, 3)}</td><td>{report.plates_after.proteins_over_10_percent}</td><td>{report.plates_after.plates.length}</td></tr>
              </tbody>
            </table>
          </div>
        </div>
      </section>
    </div>
  );
}

function AssociationView({ report }: { report: OmicsReport }) {
  const a = report.association;
  if (!a) return <div className="alert alert-light border small">No association analysis in this run.</div>;
  const logistic = a.family === 'logistic';
  const top = [...a.proteins].sort((x, y) => x.p_value - y.p_value).slice(0, 20);
  const labelled = new Set(top.filter((p) => p.significant).slice(0, 8).map((p) => p.id));
  const pts: GroupedPoint[] = a.volcano.map((v) => ({ x: v.estimate, y: v.neg_log10_p, group: v.significant ? 1 : 0, label: v.label, labelled: labelled.has(v.id) }));
  const xLabel = logistic ? 'log odds ratio per SD' : 'Estimate per SD';
  return (
    <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
      {a.inflation > 1.1 && (
        <div className="alert alert-warning small py-2 mb-0"><i className="bi bi-exclamation-triangle me-1" aria-hidden="true" />Genomic inflation λ = {fmt(a.inflation, 2)}. Above about 1.1, test statistics are inflated beyond what a few true signals explain; look for residual confounding (plate, batch, sample handling) before trusting the hits.</div>
      )}
      <section className="card" aria-labelledby="om-volcano">
        <div className="card-header"><h2 className="h6 mb-0" id="om-volcano"><i className="bi bi-droplet-half me-2 text-primary" aria-hidden="true" />Volcano plot</h2></div>
        <div className="card-body">
          <div className="row g-3">
            <div className="col-lg-7">
              <Figure title={`Association of each protein with ${a.spec.variable}`} filename={`omics_volcano_${shortHash(report.report_id)}`} caption={`${a.n_tested} proteins, each in its own ${logistic ? 'logistic' : 'linear'} regression adjusted for ${[...a.spec.covariates, ...(a.spec.plate_covariate ? ['plate'] : [])].join(', ') || 'nothing'}; proteins standardised. Squares: significant at FDR ${a.spec.fdr} (Benjamini–Hochberg). Dashed: the Bonferroni threshold.`}>
                <GroupedScatter points={pts} groups={['Not significant', `FDR < ${a.spec.fdr}`]} xLabel={xLabel} yLabel="−log10 p" label="Volcano plot of protein associations" hlines={[{ y: a.bonferroni_line, name: 'Bonferroni' }]} vlines={[0]} yFromZero />
              </Figure>
            </div>
            <div className="col-lg-5">
              <div className="row g-2">
                <div className="col-6"><Stat label="Tested" value={a.n_tested} hint={a.failed.length ? `${a.failed.length} failed` : 'none failed'} /></div>
                <div className="col-6"><Stat label="FDR significant" value={a.n_significant_fdr} hint={`Bonferroni: ${a.n_significant_bonferroni}`} /></div>
                <div className="col-6"><Stat label="Inflation λ" value={fmt(a.inflation, 2)} hint="median χ² / 0.455" /></div>
                <div className="col-6"><Stat label="Model" value={logistic ? 'Logistic' : 'Linear'} hint={a.terms.length ? `${a.terms.length} terms` : undefined} /></div>
              </div>
              {a.failed.length > 0 && (
                <ul className="small mt-2 ps-3">{a.failed.slice(0, 6).map((f) => <li key={f.id}><span className="fw-semibold">{f.id}</span>: {f.reason}</li>)}</ul>
              )}
            </div>
          </div>
          <h3 className="h6 mt-3">Top proteins</h3>
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure">
              <thead><tr><th scope="col">Protein</th><th scope="col">Panel</th><th scope="col">n</th><th scope="col">{logistic ? 'OR per SD (95% CI)' : 'β per SD (95% CI)'}</th><th scope="col">p</th><th scope="col">q (FDR)</th><th scope="col">Bonferroni p</th></tr></thead>
              <tbody>
                {top.map((p) => (
                  <tr key={p.id} className={p.significant ? 'fw-semibold' : undefined}>
                    <td>{p.assay ?? p.id}</td>
                    <td>{p.panel ?? '—'}</td>
                    <td>{p.n}{p.events !== null && p.events !== undefined ? ` (${p.events} events)` : ''}</td>
                    <td>{logistic && p.odds_ratio ? `${fmt(p.odds_ratio[0], 2)} (${fmt(p.odds_ratio[1], 2)}–${fmt(p.odds_ratio[2], 2)})` : `${fmt(p.estimate, 3)} (${fmt(p.ci[0], 3)} to ${fmt(p.ci[1], 3)})`}</td>
                    <td>{formatPValue(p.p_value)}</td>
                    <td>{formatPValue(p.q_value)}</td>
                    <td>{formatPValue(p.p_bonferroni)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </section>
    </div>
  );
}

function RiskView({ report }: { report: OmicsReport }) {
  const r = report.risk;
  const [cal, setCal] = useState<OmicsModelKind>('combined');
  if (!r) return <div className="alert alert-light border small">No risk-score analysis in this run.</div>;
  const perf = r.performance.find((p) => p.kind === cal) ?? r.performance[0];
  const sel = [...r.selection].sort((a, b) => b.frequency_combined - a.frequency_combined).slice(0, 15);
  return (
    <div className="d-grid gap-3" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
      <section className="card" aria-labelledby="om-models">
        <div className="card-header"><h2 className="h6 mb-0" id="om-models"><i className="bi bi-bar-chart-line me-2 text-primary" aria-hidden="true" />Model comparison</h2></div>
        <div className="card-body">
          <p className="small">
            {r.n} participants, {r.events} with {r.spec.outcome}. Every number below is out-of-fold: each participant was predicted by models fitted without them ({r.spec.outer_folds} outer folds), and the penalty was tuned in {r.spec.inner_folds} inner folds of the training part only.
          </p>
          <div className="table-responsive">
            <table className="table table-sm small stat-figure">
              <thead><tr><th scope="col">Model</th><th scope="col">AUROC (95% CI)</th><th scope="col">Brier</th><th scope="col">Calibration slope</th><th scope="col">Calibration intercept</th></tr></thead>
              <tbody>
                {r.performance.map((p) => (
                  <tr key={p.kind}>
                    <td>{MODEL_LABEL[p.kind]}</td>
                    <td>{fmt(p.auroc, 3)} ({fmt(p.auroc_ci[0], 3)}–{fmt(p.auroc_ci[1], 3)})</td>
                    <td>{fmt(p.brier, 3)}</td>
                    <td>{p.calibration_slope === null || p.calibration_slope === undefined ? '—' : fmt(p.calibration_slope, 2)}</td>
                    <td>{p.calibration_intercept === null || p.calibration_intercept === undefined ? '—' : fmt(p.calibration_intercept, 2)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <h3 className="h6">Differences in AUROC</h3>
          <div className="table-responsive">
            <table className="table table-sm small stat-figure">
              <thead><tr><th scope="col">Comparison</th><th scope="col">ΔAUROC</th><th scope="col">DeLong 95% CI</th><th scope="col">DeLong p</th><th scope="col">Bootstrap 95% CI</th></tr></thead>
              <tbody>
                {r.comparisons.map((c) => (
                  <tr key={`${c.a}-${c.b}`}>
                    <td>{MODEL_LABEL[c.a]} vs {MODEL_LABEL[c.b].toLowerCase()}</td>
                    <td>{fmt(c.difference, 3)}</td>
                    <td>{fmt(c.delong_ci[0], 3)} to {fmt(c.delong_ci[1], 3)}</td>
                    <td>{formatPValue(c.delong_p)}</td>
                    <td>{fmt(c.bootstrap_ci[0], 3)} to {fmt(c.bootstrap_ci[1], 3)} <span className="text-body-secondary">({c.bootstrap_resamples} resamples)</span></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="row g-3">
            <div className="col-lg-6">
              <Figure title="Out-of-fold ROC curves" filename={`omics_roc_${shortHash(report.report_id)}`} caption="Each participant's risk from the outer fold that held them out.">
                <RocCurves series={r.performance.map((p) => ({ name: MODEL_LABEL[p.kind], auc: p.auroc, points: p.roc as [number, number, number][] }))} label="ROC curves of the three models" />
              </Figure>
            </div>
            <div className="col-lg-6">
              <div className="d-flex justify-content-end mb-2">
                <select className="form-select form-select-sm w-auto" aria-label="Model for the calibration plot" value={cal} onChange={(e) => setCal(e.target.value as OmicsModelKind)}>
                  {r.performance.map((p) => <option key={p.kind} value={p.kind}>{MODEL_LABEL[p.kind]}</option>)}
                </select>
              </div>
              <Figure title={`Calibration: ${MODEL_LABEL[perf.kind]}`} filename={`omics_calibration_${perf.kind}_${shortHash(report.report_id)}`} caption="Observed against predicted risk in deciles of out-of-fold predicted risk.">
                <CalibrationChart bins={perf.calibration_curve.map((c) => [c.mean_predicted, c.observed, c.n] as [number, number, number])} label={`Calibration of the ${MODEL_LABEL[perf.kind]} model`} />
              </Figure>
            </div>
          </div>
        </div>
      </section>
      <section className="card" aria-labelledby="om-selection">
        <div className="card-header"><h2 className="h6 mb-0" id="om-selection"><i className="bi bi-funnel me-2 text-primary" aria-hidden="true" />Protein selection</h2></div>
        <div className="card-body">
          <p className="small">How often each protein was kept by the penalty across the outer folds, and its coefficient in the final model fitted on everyone (for reporting, not for estimating performance). Selection is unstable when proteins are correlated; read frequencies, not single fits.</p>
          <div className="row g-3">
            <div className="col-lg-6">
              <Figure title="Selection frequency (combined model)" filename={`omics_selection_${shortHash(report.report_id)}`} caption="Share of outer folds whose combined model kept the protein.">
                <HBarChart items={sel.map((s) => ({ name: s.label, value: s.frequency_combined }))} label="Protein selection frequency in the combined model" valueLabel="Share of folds" />
              </Figure>
            </div>
            <div className="col-lg-6 min-w-0">
              <div className="table-responsive">
                <table className="table table-sm small mb-0 stat-figure">
                  <thead><tr><th scope="col">Protein</th><th scope="col">Proteins only</th><th scope="col">Combined</th><th scope="col">Final coefficient</th></tr></thead>
                  <tbody>
                    {sel.map((s) => (
                      <tr key={s.id}>
                        <td>{s.label}</td>
                        <td>{pct(s.frequency_proteins)}</td>
                        <td>{pct(s.frequency_combined)}</td>
                        <td>{fmt(s.final_coefficient, 3)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}

export default function Omics() {
  const { engineState } = useStore();
  const ready = engineState === 'ready';
  const [settings, setSettings] = useState<Settings>(DEFAULTS);
  const [report, setReport] = useState<OmicsReport | null>(null);
  const [spec, setSpec] = useState<OmicsSpec | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [tab, setTab] = useState<Tab>('qc');

  const run = (s: Settings) => {
    setRunning(true);
    setError(null);
    // Let the spinner paint before the (synchronous) WebAssembly call.
    setTimeout(() => {
      try {
        const data = engine.omicsSampleDataset(s.participants, s.proteins, s.isNull);
        const sp = buildSpec(engine.omicsDefaultSpec(), s);
        setSpec(sp);
        setReport(engine.runOmics(data.omics_csv, data.clinical_csv, sp));
      } catch (e) {
        setReport(null);
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        setRunning(false);
      }
    }, 30);
  };
  useEffect(() => {
    if (ready && !report && !running && !error) run(DEFAULTS);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready]);

  const kept = report?.qc.kept_samples.length ?? 0;
  const keptProteins = report?.qc.kept_proteins.length ?? 0;
  const best = useMemo(() => report?.risk?.performance.find((p) => p.kind === 'combined'), [report]);
  return (
    <>
      <PageHeader
        icon="bi-diagram-2"
        title="Proteomics & Omics"
        subtitle={<>Quality control, normalisation, protein associations and risk scores under nested cross-validation, computed in Rust</>}
        actions={report && (
          <>
            <button type="button" className="btn btn-outline-secondary" onClick={() => download(`omics_${shortHash(report.report_id)}.md`, engine.omicsMarkdown(report), 'text/markdown')}><i className="bi bi-markdown me-1" aria-hidden="true" />Report</button>
            <button type="button" className="btn btn-outline-secondary" onClick={() => download(`omics_${shortHash(report.report_id)}.json`, engine.omicsJson(report), 'application/json')}><i className="bi bi-filetype-json me-1" aria-hidden="true" />Results</button>
            <button type="button" className="btn btn-outline-secondary" onClick={() => spec && download('omics_spec.json', JSON.stringify(spec, null, 2))} title="Run the same analysis with: rustclinica omics omics.csv clinical.csv omics_spec.json"><i className="bi bi-braces me-1" aria-hidden="true" />Spec</button>
          </>
        )}
      />
      <div className="alert alert-light border small py-2">
        <i className="bi bi-info-circle me-1" aria-hidden="true" />Research software, not a medical device. Associations are not causal and risk scores need external validation before any use. Use synthetic or properly authorised data only.
      </div>
      <div className="row g-3">
        <div className="col-xl-3">
          <SettingsCard s={settings} set={setSettings} onRun={() => run(settings)} running={running} ready={ready} />
        </div>
        <div className="col-xl-9 min-w-0">
          {error && <div className="alert alert-danger small">{error}</div>}
          {!report && !error && (
            <div className="card"><div className="card-body text-center text-body-secondary small py-5"><span className="spinner-border spinner-border-sm me-2" aria-hidden="true" />Generating the synthetic cohort and running the analysis…</div></div>
          )}
          {report && (
            <>
              <div className="row g-3 mb-3">
                <div className="col-6 col-lg-3"><Stat label="Samples" value={`${kept} / ${report.samples_imported}`} hint={`linked ${report.samples_linked}, kept after QC`} icon="bi-people" /></div>
                <div className="col-6 col-lg-3"><Stat label="Proteins" value={`${keptProteins} / ${report.proteins_imported}`} hint={`${report.platform}, ${report.scale}`} icon="bi-diagram-2" /></div>
                <div className="col-6 col-lg-3"><Stat label="Combined AUROC" value={best ? fmt(best.auroc, 3) : '—'} hint={best ? `95% CI ${fmt(best.auroc_ci[0], 3)}–${fmt(best.auroc_ci[1], 3)}, out-of-fold` : undefined} icon="bi-graph-up" /></div>
                <div className="col-6 col-lg-3"><Stat label="Report" value={<code className="fs-6">{shortHash(report.report_id)}</code>} hint={<>results {shortHash(report.results_sha256)}</>} icon="bi-fingerprint" /></div>
              </div>
              {(report.unmatched_omics.length > 0 || report.unmatched_clinical.length > 0) && (
                <div className="alert alert-warning small py-2">{report.unmatched_omics.length} omics samples and {report.unmatched_clinical.length} clinical rows did not link and were left out.</div>
              )}
              <div className="btn-group mb-3 flex-wrap" role="group" aria-label="Show">
                {([['qc', 'bi-clipboard2-check', 'Quality control'], ['association', 'bi-droplet-half', 'Associations'], ['risk', 'bi-bar-chart-line', 'Risk scores'], ['trace', 'bi-eye', 'GlassBox trace']] as [Tab, string, string][]).map(([id, icon, label]) => (
                  <button key={id} type="button" className={`btn btn-sm ${tab === id ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setTab(id)} aria-pressed={tab === id}><i className={`bi ${icon} me-1`} aria-hidden="true" />{label}</button>
                ))}
              </div>
              {tab === 'qc' && <QcView report={report} />}
              {tab === 'association' && <AssociationView report={report} />}
              {tab === 'risk' && <RiskView report={report} />}
              {tab === 'trace' && (
                <>
                  <p className="small text-body-secondary">Each step with its parameters, every exclusion and the Rust source that computed it.</p>
                  <TraceView key={report.report_id} steps={report.trace.steps} />
                </>
              )}
            </>
          )}
        </div>
      </div>
    </>
  );
}
