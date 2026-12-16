import { Link } from 'react-router-dom';
import { useState } from 'react';
import NetworkCanvas from '../components/NetworkCanvas';
import Reveal from '../components/Reveal';
import { siteConfig } from '../config';
import logo from '../components/logo.svg';

type Status = 'available' | 'foundation' | 'planned';
const STATUS: Record<Status, { label: string; cls: string }> = {
  available: { label: 'Working in v0.2', cls: 'text-bg-success' },
  foundation: { label: 'Foundations in v0.2', cls: 'text-bg-primary' },
  planned: { label: 'Planned', cls: 'text-bg-secondary' },
};

const CAPABILITIES: { icon: string; title: string; text: string; status: Status; phase?: string }[] = [
  { icon: 'bi-database-check', title: 'Clinical Data Intelligence', text: 'CSV and Parquet import with explicit missing values, schema inference, profiling and source-row lineage.', status: 'available' },
  { icon: 'bi-shield-check', title: 'Data Quality', text: 'Missingness, duplicates, physiological plausibility rules and outlier flags, without silently changing data.', status: 'available' },
  { icon: 'bi-diagram-3', title: 'Machine Learning', text: 'Ridge and LASSO logistic regression, decision trees, random forests, gradient boosting and tabular neural networks (MLP) on leakage-safe pipelines, with penalties tuned by cross-validation and models compared side by side.', status: 'available' },
  { icon: 'bi-hospital', title: 'External Validation', text: 'Apply a frozen model to a new cohort: discrimination, calibration, observed/expected ratio and case-mix shift, with recalibration flagged and never applied silently.', status: 'available' },
  { icon: 'bi-eye', title: 'GlassBox', text: 'Every step records inputs, method, parameters, the exact Rust source that ran, changes, exclusions and timings.', status: 'available' },
  { icon: 'bi-lightbulb', title: 'Explainability', text: 'Permutation importance on held-out data and exact per-prediction explanations.', status: 'available' },
  { icon: 'bi-calculator', title: 'Statistical Computing', text: 'Statistical Studio: Table 1, t, rank, ANOVA, chi-square, Fisher, McNemar and correlation tests with effect sizes, linear, logistic and Poisson regression, Kaplan–Meier curves and Cox models, diagnostic accuracy, ROC with DeLong comparisons, kappa, Bland–Altman and ICC, sample size and power planning, and statistical signal processing (filters, spectra, spectrograms, R peaks, heart rate variability, autocorrelation, change points), with publication tables and figures.', status: 'foundation', phase: 'Phase 3' },
  { icon: 'bi-bounding-box-circles', title: 'Visual Workflow Studio', text: 'Declarative clinical analysis DAGs with Kahn topological validation, interactive SVG inspection, and full GlassBox provenance on the same Rust engine (ADR 0021).', status: 'available' },
  { icon: 'bi-cpu', title: 'Deep Learning', text: 'Rust-native tabular clinical neural networks (MLP with AdamW, dropout, early stopping and Integrated Gradients, ADR 0018).', status: 'available' },
  { icon: 'bi-stars', title: 'Clinical AutoML', text: 'Leakage-safe multi-family model search with calibration- and fairness-aware ranking and strictly advisory governance (ADR 0019).', status: 'available' },
  { icon: 'bi-activity', title: 'Longitudinal and Signal Intelligence', text: 'NEWS2 and qSOFA at every set of observations, vital-sign trajectories, a monitoring audit, window-by-window signal quality and waveform features, leakage-safe landmark datasets, mixed-effects models and a single-patient clinical timeline workspace.', status: 'foundation', phase: 'Phase 3' },
  { icon: 'bi-image', title: 'Clinical Imaging', text: 'Image quality control (SNR, CNR, clipping, sharpness) and IBSI-inspired first-order & GLCM radiomics feature extraction ready for downstream prediction models (ADR 0020).', status: 'available' },
  { icon: 'bi-diagram-2', title: 'Proteomics & Omics', text: 'Olink, SomaScan and wide import, sample and protein QC, plate normalisation and imputation, protein association with FDR control, and clinical, protein and combined elastic-net risk scores compared under nested cross-validation, validated against R (ADR 0023).', status: 'available' },
  { icon: 'bi-people', title: 'Bias Intelligence', text: 'Marginal and pairwise intersectional subgroup bias audits with worst-group AUROC, equalized odds gap, disparate impact ratio, and stratum calibration O:E (ADR 0022).', status: 'available' },
  { icon: 'bi-broadcast', title: 'Sentinel & Model Registry', text: 'Advisory post-deployment drift monitoring (PSI, KS, SMD, calibration O:E) paired with a governed Model Registry requiring human approval for approved and deployed stages (ADR 0022).', status: 'available' },
  { icon: 'bi-clipboard2-pulse', title: 'Clinical Trials', text: 'Design, power, randomisation and analysis planning aligned with CONSORT and ICH E9(R1).', status: 'planned', phase: 'Phase 5' },
  { icon: 'bi-robot', title: 'Agentic Clinical AI', text: 'A Rust-native agent runtime with typed tools, permissions, approval gates and full traces.', status: 'planned', phase: 'Phase 5' },
];

// Facts about the codebase, not performance claims.
const PROOF: [string, string][] = [
  ['14', 'Rust crates, one engine'],
  ['6', 'clinical model families'],
  ['0', 'Python runtime dependencies'],
  ['Every', 'step traced to its Rust source'],
];

const PIPELINE = ['Import', 'Profile', 'Quality', 'Clean', 'Split', 'Impute', 'Encode', 'Scale', 'Train', 'Evaluate', 'Explain', 'Record'];

export default function Landing() {
  const [menu, setMenu] = useState(false);
  return (
    <div className="landing">
      <nav className="navbar navbar-expand-lg navbar-dark landing-nav fixed-top" aria-label="Main">
        <div className="container">
          <Link className="navbar-brand d-flex align-items-center gap-2 fw-semibold" to="/">
            <img src={logo} width={30} height={30} alt="" />
            RustClinica
          </Link>
          <button className="navbar-toggler" type="button" aria-controls="landingNav" aria-expanded={menu} aria-label="Toggle navigation" onClick={() => setMenu(!menu)}>
            <span className="navbar-toggler-icon" />
          </button>
          <div className={`collapse navbar-collapse ${menu ? 'show' : ''}`} id="landingNav">
            <ul className="navbar-nav ms-auto align-items-lg-center gap-lg-2" onClick={() => setMenu(false)}>
              <li className="nav-item"><a className="nav-link" href="#capabilities">Capabilities</a></li>
              <li className="nav-item"><a className="nav-link" href="#glassbox">GlassBox</a></li>
              <li className="nav-item"><a className="nav-link" href="#architecture">Architecture</a></li>
              <li className="nav-item"><a className="nav-link" href="#agents">Agentic AI</a></li>
              {siteConfig.docsUrl && <li className="nav-item"><a className="nav-link" href={siteConfig.docsUrl}>Docs</a></li>}
              {siteConfig.repoUrl && (
                <li className="nav-item">
                  <a className="nav-link" href={siteConfig.repoUrl} aria-label="GitHub repository"><i className="bi bi-github me-1" aria-hidden="true" />GitHub</a>
                </li>
              )}
              <li className="nav-item ms-lg-2 mt-2 mt-lg-0">
                <Link className="btn btn-accent btn-sm px-3" to="/app">Launch app</Link>
              </li>
            </ul>
          </div>
        </div>
      </nav>

      <header className="hero">
        <div className="container position-relative">
          <div className="row align-items-center g-4">
            <div className="col-lg-6 hero-copy">
              <span className="badge rounded-pill hero-pill mb-3"><i className="bi bi-gear-wide-connected me-1" aria-hidden="true" />Rust-native · open source · v0.2 preview</span>
              <h1 className="display-5 fw-bold lh-sm hero-title">The <span className="text-gradient">Clinical Intelligence</span> Computing Framework</h1>
              <p className="lead hero-lead mt-3">
                RustClinica is a Rust-native ecosystem for clinical machine learning, statistics and research, built so that you can see
                exactly what happened to your data and your models.
              </p>
              <p className="hero-promise"><i className="bi bi-quote me-1" aria-hidden="true" />No black-box workflow, even when the model itself is a black box.</p>
              <div className="d-flex flex-wrap gap-2 mt-4">
                <Link to="/app" className="btn btn-accent btn-lg"><i className="bi bi-play-fill me-1" aria-hidden="true" />Try the live engine</Link>
                {siteConfig.repoUrl && (
                  <a href={siteConfig.repoUrl} className="btn btn-outline-light btn-lg"><i className="bi bi-github me-1" aria-hidden="true" />View source</a>
                )}
                {siteConfig.docsUrl && (
                  <a href={siteConfig.docsUrl} className="btn btn-link link-light btn-lg">Documentation</a>
                )}
              </div>
              <p className="small hero-note mt-3 mb-0">
                The demo runs the Rust engine compiled to WebAssembly entirely in your browser. Data you load never leaves your device.
              </p>
            </div>
            <div className="col-lg-6">
              <div className="hero-visual">
                <NetworkCanvas />
              </div>
            </div>
          </div>
          <dl className="hero-proof row g-0 mt-5 mb-0">
            {PROOF.map(([v, k]) => (
              <div className="col-6 col-md-3" key={k}>
                <dt className="visually-hidden">{k}</dt>
                <dd className="mb-0">
                  <span className="proof-v">{v}</span>
                  <span className="proof-k">{k}</span>
                </dd>
              </div>
            ))}
          </dl>
        </div>
      </header>

      <section className="py-5 border-bottom bg-body">
        <div className="container">
          <Reveal>
            <h2 className="h6 text-uppercase text-body-secondary fw-semibold mb-3">One working pipeline, end to end, today</h2>
            <ol className="pipeline-strip list-unstyled mb-0">
              {PIPELINE.map((s, i) => (
                <li key={s} style={{ animationDelay: `${i * 90}ms` }}>
                  <span className="pipeline-index">{i + 1}</span>
                  {s}
                </li>
              ))}
            </ol>
          </Reveal>
        </div>
      </section>

      <section id="capabilities" className="py-5 section-muted">
        <div className="container">
          <Reveal>
            <h2 className="h1 fw-bold">An ecosystem, built in the open</h2>
            <p className="lead text-body-secondary col-lg-8">
              Each capability shares one Rust engine, one data contract and one execution record. Status labels say what runs today
              and what is on the roadmap.
            </p>
          </Reveal>
          <div className="row g-3 mt-2">
            {CAPABILITIES.map((c, i) => (
              <div className="col-sm-6 col-lg-4 col-xl-3" key={c.title}>
                <Reveal delay={(i % 4) * 60} className="h-100">
                  <div className="card h-100 capability-card">
                    <div className="card-body">
                      <div className="d-flex justify-content-between align-items-start gap-2 mb-3">
                        <span className="capability-icon"><i className={`bi ${c.icon}`} aria-hidden="true" /></span>
                        <span className={`badge ${STATUS[c.status].cls}`}>{STATUS[c.status].label}</span>
                      </div>
                      <h3 className="h6 fw-semibold">{c.title}</h3>
                      <p className="small text-body-secondary mb-0">{c.text}</p>
                      {c.phase && c.status !== 'available' && <p className="small text-body-tertiary mb-0 mt-2">Roadmap: {c.phase}</p>}
                    </div>
                  </div>
                </Reveal>
              </div>
            ))}
          </div>
        </div>
      </section>

      <section id="glassbox" className="py-5 bg-body">
        <div className="container">
          <div className="row g-4 g-lg-5 align-items-center">
            <div className="col-lg-5">
              <Reveal>
                <span className="badge text-bg-warning mb-2">Flagship</span>
                <h2 className="h1 fw-bold">GlassBox</h2>
                <p className="lead text-body-secondary">Select any step of an experiment and see what really happened.</p>
                <ul className="list-unstyled check-list">
                  <li>What entered the step, and what came out</li>
                  <li>Why it ran, and the mathematics it applied</li>
                  <li>Every parameter, and every fitted statistic</li>
                  <li>The <strong>exact Rust source</strong> compiled into the engine, embedded at build time, never generated</li>
                  <li>Each changed value and excluded row, traced to its original source row, with a reason</li>
                  <li>Warnings, limitations and timings</li>
                  <li>A results hash that proves a re-run reproduced the experiment</li>
                </ul>
                <Link to="/app/glassbox" className="btn btn-primary mt-2">Open GlassBox</Link>
              </Reveal>
            </div>
            <div className="col-lg-7">
              <Reveal delay={120}>
                <div className="glassbox-preview card shadow-sm">
                  <div className="card-header d-flex align-items-center gap-2 small">
                    <i className="bi bi-eye text-primary" aria-hidden="true" /> Step 5 · Impute missing numeric values
                  </div>
                  <div className="card-body small">
                    <dl className="row mb-2">
                      <dt className="col-sm-3">Method</dt>
                      <dd className="col-sm-9">Missing values replaced by the training-partition median (type-7 quantile, p = 0.5)</dd>
                      <dt className="col-sm-3">Rust</dt>
                      <dd className="col-sm-9"><code>rustclinica_features::preprocess::fit_imputation</code></dd>
                      <dt className="col-sm-3">Lineage</dt>
                      <dd className="col-sm-9">Source row 24 · lactate · <em>missing</em> → 1.455 · "train partition: filled with training median"</dd>
                    </dl>
                    <pre className="code-block mb-0"><code><span className="tok-keyword">fn</span> fit_imputation(train: &amp;[<span className="tok-type">Option</span>&lt;<span className="tok-type">f64</span>&gt;], method: Imputation) -&gt; <span className="tok-type">Option</span>&lt;<span className="tok-type">f64</span>&gt; {'{'}{'\n'}    <span className="tok-keyword">let</span> s = present_sorted(train);{'\n'}    <span className="tok-keyword">match</span> method {'{'}{'\n'}        Imputation::Median =&gt; quantile_sorted(&amp;s, <span className="tok-number">0.5</span>),{'\n'}        Imputation::Mean =&gt; mean(&amp;s),{'\n'}    {'}'}{'\n'}{'}'}</code></pre>
                  </div>
                  <div className="card-footer small text-body-secondary">Excerpt of the record produced by the default experiment on the synthetic sample. Run it to inspect every step.</div>
                </div>
              </Reveal>
            </div>
          </div>
        </div>
      </section>

      <section id="architecture" className="py-5 section-dark">
        <div className="container">
          <Reveal>
            <h2 className="h1 fw-bold">Rust at the core. One engine everywhere.</h2>
            <p className="lead col-lg-8 opacity-75">
              The browser demo, the command line and the future API server call the same Rust crates through one serialisable
              configuration. No Python runtime is required.
            </p>
          </Reveal>
          <div className="row g-3 mt-2 arch-grid">
            {[
              ['apps/web', 'React · TypeScript · Bootstrap 5', 'bi-window'],
              ['rustclinica-wasm / -cli', 'WebAssembly bindings and command line', 'bi-terminal'],
              ['rustclinica-engine', 'Pipeline execution, experiment records, reproducibility', 'bi-gear'],
              ['data · quality · features', 'Ingestion, profiling, plausibility, leakage-safe preprocessing', 'bi-table'],
              ['ml · explainability', 'Models, metrics with uncertainty, explanations', 'bi-graph-up'],
              ['glassbox · core', 'Execution records, data contracts, deterministic RNG, maths', 'bi-box'],
            ].map(([t, d, icon], i) => (
              <div className="col-md-6 col-lg-4" key={t}>
                <Reveal delay={i * 70} className="h-100">
                  <div className="arch-card h-100">
                    <i className={`bi ${icon} fs-4`} aria-hidden="true" />
                    <div className="fw-semibold mt-2 font-monospace small">{t}</div>
                    <div className="small opacity-75">{d}</div>
                  </div>
                </Reveal>
              </div>
            ))}
          </div>
        </div>
      </section>

      <section id="agents" className="py-5 bg-body">
        <div className="container">
          <div className="row g-4 align-items-center">
            <div className="col-lg-6">
              <Reveal>
                <span className="badge text-bg-secondary mb-2">Planned · Phase 5</span>
                <h2 className="h1 fw-bold">Agentic Clinical AI, in Rust</h2>
                <p className="text-body-secondary">
                  A Rust-native runtime for tool-using research agents: typed tool schemas, permission boundaries, human approval gates,
                  memory policies and complete execution traces that plug into GlassBox. Model-provider independent by design.
                </p>
                <p className="text-body-secondary mb-0">
                  Agents will call the same audited engine tools you can run by hand today, and never take consequential clinical
                  actions without human review.
                </p>
              </Reveal>
            </div>
            <div className="col-lg-6">
              <Reveal delay={120}>
                <div className="agent-diagram" aria-hidden="true">
                  {['Supervisor', 'Data-quality agent', 'Statistics agent', 'Model agent', 'Reporting agent'].map((a, i) => (
                    <div key={a} className={`agent-node ${i === 0 ? 'agent-root' : ''}`}>
                      <i className={`bi ${i === 0 ? 'bi-diagram-2' : 'bi-robot'} me-2`} />
                      {a}
                    </div>
                  ))}
                  <div className="agent-gate"><i className="bi bi-person-check me-2" />Human approval gate</div>
                </div>
              </Reveal>
            </div>
          </div>
        </div>
      </section>

      <section className="py-5 cta-band text-center">
        <div className="container">
          <h2 className="h2 fw-bold">Run a transparent clinical ML experiment now</h2>
          <p className="opacity-75 mb-4">Synthetic sample data included. No installation, no account.</p>
          <Link to="/app" className="btn btn-accent btn-lg">Launch RustClinica</Link>
        </div>
      </section>

      <footer className="py-4 landing-footer">
        <div className="container d-flex flex-column flex-md-row justify-content-between gap-2 small">
          <span>RustClinica · Apache-2.0 · Research software preview</span>
          <span>Not a medical device. Not validated for clinical decision-making.</span>
        </div>
      </footer>
    </div>
  );
}
