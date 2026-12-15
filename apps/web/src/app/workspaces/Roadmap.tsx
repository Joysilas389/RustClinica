import { PageHeader } from '../../components/ui';

const PHASES: { phase: string; title: string; status: 'done' | 'active' | 'planned'; items: string[] }[] = [
  { phase: 'Phase 0', title: 'Reconnaissance and architecture', status: 'done', items: ['Repository inspection', 'Architecture report and ADRs', 'Crate boundaries and interface registry'] },
  { phase: 'Phase 1', title: 'Working computational foundation', status: 'done', items: ['Rust workspace and engine (done)', 'CSV ingestion, profiling, data quality (done)', 'Leakage-safe preprocessing (done)', 'Logistic regression (ridge, LASSO / elastic net), CART, random forest, gradient boosting (done)', 'Evaluation with uncertainty, explanations (done)', 'GlassBox records and reproducibility hashes (done)', 'Stratified k-fold cross-validation (done)', 'Versioned REST API over the same engine (done)', 'Apache Parquet import in browser and CLI (done)', 'Persisted, integrity-checked experiment store for CLI and API (done)', 'Subgroup fairness screen (done, brought forward from Phase 4)', 'API tokens with roles, hash-chained audit log, Parquet over the API (done)', 'rustclinica crate with a domain-level Study API, documentation site with seven tutorials and Rust API reference (done)', 'External validation of a developed model on a new cohort, with case-mix shift and a suggested (never automatic) recalibration (done)', 'Penalty (λ) tuning by cross-validation for ridge, LASSO and elastic net (done)', 'Browser experiments kept across visits, integrity-checked, with opt-in for your own data (done)', 'Signed experiment records (Ed25519, detached, verified in the browser) and a tested TLS deployment guide (done)'] },
  { phase: 'Phase 2', title: 'Visual and low-code experience', status: 'done', items: ['Visual Workflow Studio: declarative clinical analysis DAGs with Kahn topological validation, interactive SVG DAG canvas, and unified Rust engine execution (ADR 0021) (done)', 'Workflow serialisation, built-in clinical presets, JSON spec import/export, and publication Markdown/HTML/LaTeX/CSV reporting (done)', 'GlassBox provenance traces and deterministic results hashing across workflow runs (done)'] },
  { phase: 'Phase 3', title: 'Advanced computation', status: 'done', items: ['Statistical Studio part 1: Table 1, hypothesis tests, correlations, multiple-comparison adjustment, publication tables and figures (done)', 'Statistical Studio part 2: linear, logistic and Poisson regression with odds and rate ratios, term tests, diagnostics and publication tables (done)', 'Statistical Studio part 3: Kaplan–Meier curves with numbers at risk, log-rank family tests, Cox proportional hazards with a proportional-hazards check (done)', 'Statistical Studio part 4: diagnostic accuracy, DeLong ROC comparison, kappa, Bland–Altman, ICC (done)', 'Statistical Studio part 5: sample size, power and detectable effect for means, proportions, ANOVA, correlation, survival, AUC and diagnostic precision (done)', 'Statistical Studio part 6: Butterworth filters, Welch spectra and spectrograms, R-peak detection, heart rate variability, autocorrelation and PELT change points (done)', 'Deep learning: tabular clinical neural network (MLP with AdamW, dropout, early stopping and Integrated Gradients, ADR 0018) (done)', 'Longitudinal and Signal Intelligence part 1: NEWS2 and qSOFA at every observation, vital-sign trajectories and a monitoring-frequency audit (done)', 'Longitudinal and Signal Intelligence part 2: signal quality indices (kSQI, pSQI, basSQI, heart-rate feasibility, flat line, clipping) and windowed waveform features for models (done)', 'Longitudinal and Signal Intelligence part 3: leakage-safe landmark datasets with a leakage audit and patient-grouped splits, and linear mixed models (REML/ML, random intercepts and slopes) checked against statsmodels (done)', 'Longitudinal and Signal Intelligence part 4: a patient timeline workspace (done)', 'Clinical AutoML: leakage-safe multi-family model search, calibration- and fairness-aware ranking, and strictly advisory governance (ADR 0019) (done)', 'Clinical Imaging: image quality control (SNR, CNR, clipping, sharpness) and IBSI-inspired first-order & GLCM radiomics (ADR 0020) (done)'] },
  { phase: 'Phase 4', title: 'Model assurance and fairness', status: 'done', items: ['Bias Intelligence: intersectional subgroup bias audit (single-axis & pairwise strata, worst-group AUROC, AUROC gap, equalized odds gap, disparate impact ratio, calibration O:E) (ADR 0022) (done)', 'Sentinel monitoring: post-deployment covariate shift (PSI, KS, SMD), prediction drift, calibration & discrimination monitoring with strictly advisory governance (ADR 0022) (done)', 'Governed Model Registry: versioned immutable model cards, explicit lifecycle transitions, mandatory human approval for approved/deployed stages, and append-only audit trail (ADR 0022) (done)'] },
  { phase: 'Phase 5', title: 'Trials and agentic AI', status: 'planned', items: ['Trials Studio', 'Rust-native agent runtime and Agent Studio: agents that use RustClinica as a tool alongside clinicians, with every action recorded in GlassBox', 'Human approval workflows: the clinician stays in charge of every decision'] },
  { phase: 'Phase 6', title: 'Production maturity', status: 'planned', items: ['Security review', 'Performance', 'Deployment and institutional integration'] },
];

export default function Roadmap() {
  return (
    <>
      <PageHeader icon="bi-signpost-split" title="Roadmap" subtitle="Workspaces are added only when they genuinely work. Planned workspaces are listed here, not shown as empty screens." />
      <div className="row g-3">
        {PHASES.map((p) => (
          <div className="col-md-6 col-xl-4" key={p.phase}>
            <div className={`card h-100 ${p.status === 'active' ? 'border-primary' : ''}`}>
              <div className="card-header d-flex justify-content-between align-items-center">
                <span className="fw-semibold">{p.phase}</span>
                <span className={`badge ${p.status === 'done' ? 'text-bg-success' : p.status === 'active' ? 'text-bg-primary' : 'text-bg-secondary'}`}>{p.status === 'done' ? 'Done' : p.status === 'active' ? 'In progress' : 'Planned'}</span>
              </div>
              <div className="card-body">
                <h2 className="h6">{p.title}</h2>
                <ul className="small mb-0">{p.items.map((i) => <li key={i}>{i}</li>)}</ul>
              </div>
            </div>
          </div>
        ))}
      </div>
    </>
  );
}
