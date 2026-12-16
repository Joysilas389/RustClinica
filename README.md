# RustClinica

**The Clinical Intelligence Computing Framework.** A Rust-native computational ecosystem for clinical
machine learning, statistical research and transparent experimentation.

> No black-box workflow, even when the model itself is a black box.

**Live demo:** https://joysilas389.github.io/RustClinica/ (the Rust engine runs in your browser as
WebAssembly; data you load stays on your device).

RustClinica is research software in early development (v0.1). It is **not a medical device** and is not
validated for clinical decision-making.

## What works today (v0.1)

A complete, tested clinical ML workflow, executed by Rust:

1. **Import** a CSV or Apache Parquet file with explicit missing-value handling and type inference
2. **Profile** every column (distribution, missingness, summary statistics)
3. **Assess data quality**: missingness, duplicates, physiological plausibility rules, outliers
4. **Clean** by explicit rules, recording every changed value and excluded row
5. **Split** train/test, stratified and seeded
6. **Impute, encode and scale**, fitted on training data only
7. **Train** one of six clinical prediction model families: ridge logistic regression,
   LASSO / elastic-net logistic regression, a CART decision tree, a random forest, gradient-boosted
   trees, or a deterministic tabular neural network (MLP with AdamW, dropout and early stopping),
   and compare them side by side
8. **Cross-validate** with stratified k-fold on the training partition
9. **Evaluate** AUROC with CI, sensitivity, specificity, PPV, NPV (Wilson CIs), Brier score, calibration
10. **Explain** with permutation importance and per-prediction explanations (additive log-odds, tree paths, Saabas attributions and Integrated Gradients for MLPs)
11. **Record** a reproducible experiment with a GlassBox trace and a results hash
12. **Validate externally**: test the unchanged model on another hospital's patients, with case-mix
    shift, observed/expected ratio and a suggested recalibration that is never applied automatically
13. **Screen models with Clinical AutoML**: leakage-safe multi-family search across all six model
    families ranked by a clinical composite objective (discrimination + calibration) with held-out
    subgroup fairness screening and a strict advisory-only governance boundary (never auto-deploys)
14. **Analyze clinical imaging**: pure-Rust 2D image quality control (SNR, CNR, clipping, Laplacian
    sharpness), IBSI-inspired first-order and 4-orientation GLCM radiomics extraction, synthetic
    chest-radiograph phantoms, and a direct tabular `radiomics_csv` bridge into `Study` and AutoML
15. **Compose clinical workflows in Visual Workflow Studio**: declarative clinical analysis DAGs
    with deterministic Kahn topological validation, clinical ordering invariants, automatic
    leakage-safe downstream dataset and experiment propagation, GlassBox provenance, and portable
    JSON import/export across Rust, CLI, REST API, and WebAssembly
16. **Monitor deployed models, audit intersectional bias, and govern promotions**: advisory
    Sentinel post-deployment monitoring (per-feature PSI/KS/SMD covariate shift, prediction drift,
    calibration `O:E` and slope, never auto-retraining/recalibrating/redeploying), single-axis and
    pairwise intersectional subgroup bias audits, and a versioned Model Registry enforcing
    mandatory human governance approval for `Approved` and `Deployed` stages
17. **Analyse proteomics (v0.2)**: Olink, SomaScan and wide import linked to clinical data,
    sample and protein QC with every exclusion logged, plate normalisation and imputation fitted
    on training folds only, protein-by-protein association with FDR control, and clinical,
    protein and combined elastic-net risk scores compared under nested cross-validation, all
    validated against R (`glm`, `glmnet`, `pROC`, `prcomp`) and scikit-learn. See the
    [tutorial](docs/book/src/tutorials/25-omics-proteomics.md) and
    [docs/omics](docs/omics/README.md)

**GlassBox** shows, for every step, why it ran, the mathematics, parameters, fitted values, warnings,
limitations, timings, each changed value and excluded row traced back to its original row, and the
**exact Rust source** that executed. That source is embedded at compile time, not generated.

## Documentation and tutorials

**[Read the documentation](https://joysilas389.github.io/RustClinica/docs/)**: installation, the
clinical prediction workflow, eight runnable tutorials (first model, data quality, comparing model
families, subgroup fairness, explanations and GlassBox, reproducibility, your own data, external
validation), guides and
the [Rust API reference](https://joysilas389.github.io/RustClinica/api/rustclinica/). The book's
source is in [`docs/book`](docs/book); every tutorial runs in CI.

In Rust, the `rustclinica` crate is the entry point:

```rust
use rustclinica::prelude::*;

let study = Study::from_csv(&rustclinica::sample_dataset())?
    .outcome("outcome", "1")?
    .id_columns(["patient_id"])?;
let experiment = study.run(Model::logistic())?;
println!("{}", experiment.summary());
```

## Quick start

Requirements: Rust (stable). For the web app also: Node 22, the `wasm32-unknown-unknown` target and
`wasm-bindgen-cli` 0.2.100.

```sh
# Engine and tests
cargo test --workspace

# Command line: run the full workflow on the synthetic sample
cargo run --release -p rustclinica-cli -- run examples/data/synthetic_deterioration.csv > record.json
cargo run --release -p rustclinica-cli -- reproduce examples/data/synthetic_deterioration.csv record.json

# External validation on a second (synthetic) hospital
cargo run --release -p rustclinica-cli -- validate examples/data/synthetic_deterioration_external.csv record.json > validation.json

# Parquet works the same way (chosen by the .parquet extension)
cargo run --release -p rustclinica-cli -- to-parquet examples/data/synthetic_deterioration.csv sample.parquet
cargo run --release -p rustclinica-cli -- run sample.parquet > record.json

# Save experiments, then list, compare and reproduce them by id (store: $RUSTCLINICA_STORE,
# default .rustclinica/experiments)
cargo run --release -p rustclinica-cli -- run examples/data/synthetic_deterioration.csv --save > /dev/null
cargo run --release -p rustclinica-cli -- experiments list
cargo run --release -p rustclinica-cli -- experiments compare <id-a> <id-b>

# Sign a record (Ed25519, detached) and verify it; keep the key file out of the repository
cargo run --release -p rustclinica-cli -- keygen ~/.config/rustclinica/signing.key
RUSTCLINICA_SIGNING_KEY_FILE=~/.config/rustclinica/signing.key \
  cargo run --release -p rustclinica-cli -- sign record.json --signer "Your name" > record.sig.json
cargo run --release -p rustclinica-cli -- verify record.json record.sig.json --trusted-key <key id>

# REST API (binds 127.0.0.1:8080). For any other address, create tokens first:
#   cargo run --release -p rustclinica-api --bin rustclinica-server -- token alice analyst
# put the printed hash line in a file outside the repository, then set RUSTCLINICA_TOKENS_FILE.
cargo run --release -p rustclinica-api --bin rustclinica-server
curl -s localhost:8080/api/v1/health
# For other machines, put it behind TLS: deploy/ has tested nginx, Caddy and systemd configs
# (guide: docs/book/src/guides/deployment-tls.md)

# Web app
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.100
cd apps/web
npm ci
npm run build:wasm   # compile the Rust engine to WebAssembly
npm run dev          # http://localhost:5173
```

Copy `apps/web/.env.example` to `apps/web/.env` to set the repository and documentation links shown on
the landing page.

## Repository layout

```
crates/
  rustclinica                 The entry point: Study, Model, Experiment, ImagingStudy, WorkflowRun, SentinelMonitor, ModelRegistry (re-exports every crate)
  rustclinica-core            Dataset contract, errors, deterministic RNG, maths, linear algebra, hashing
  rustclinica-glassbox        Execution records (StepRecord, lineage, source embedding)
  rustclinica-data            CSV and Parquet ingestion, descriptive statistics, profiling
  rustclinica-quality         Quality assessment and recorded cleaning
  rustclinica-features        Stratified split, imputation, encoding, scaling
  rustclinica-ml              Logistic (ridge, elastic net), CART, random forest, gradient boosting, tabular MLP (AdamW, early stopping), metrics
  rustclinica-explainability  Permutation importance, local explanations (additive, tree path, Saabas, Integrated Gradients)
  rustclinica-engine          Pipeline execution, Clinical AutoML, imaging reports, Visual Workflow Studio DAGs, Sentinel monitoring, experiment records, reproducibility
  rustclinica-wasm            WebAssembly bindings
  rustclinica-cli             Command-line interface
  rustclinica-api             Versioned REST API (Axum) over the same engine
  rustclinica-store           Persisted, integrity-checked experiment records and governed Model Registry
  rustclinica-bias            Subgroup performance, marginal fairness screen, and intersectional bias intelligence
  rustclinica-stats           Statistical Studio: tests, Table 1, regression, mixed models, survival, diagnostic accuracy, agreement, sample size and power, signal processing, plans, exports
  rustclinica-longitudinal    Longitudinal intelligence: NEWS2 and qSOFA, vital-sign trajectories, monitoring audit, signal quality and waveform features, landmark datasets, single-patient clinical timelines
  rustclinica-imaging         Clinical imaging: 2D image QC (SNR, CNR, clipping, Laplacian sharpness), IBSI-inspired first-order and 4-orientation GLCM radiomics, synthetic phantoms, radiomics CSV bridge
  rustclinica-omics           Proteomics and omics: Olink, SomaScan and wide import, clinical linking, sample and protein QC, normalisation, protein association testing with FDR, protein risk scores by nested cross-validation, synthetic Olink-like cohort
apps/web                      React + TypeScript + Bootstrap 5 frontend
examples/data                 Synthetic sample dataset (documented, no real patients)
docs/                         Documentation book (docs/book), architecture report, ADRs, interface registry
```

## Design documents

* [Documentation site](https://joysilas389.github.io/RustClinica/docs/) (source in [docs/book](docs/book))
* [Architecture report (Phase 0) and Phase 1 design](docs/ARCHITECTURE.md)
* [Shared interface registry](docs/INTERFACES.md)
* [Architecture decision records](docs/adr/)
* [Sample dataset](examples/data/README.md)
* [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

## Roadmap

Phase 2 Visual Workflow Studio (declarative clinical analysis DAGs, deterministic Kahn topological validation, leakage-safe downstream propagation, GlassBox provenance, visual canvas, and CLI/REST/WASM parity done; ADR 0021) · Phase 3 Statistical Studio (all six parts done: descriptives, tests, regression, survival, diagnostic accuracy and agreement, sample size and power, statistical signal processing), Longitudinal and Signal Intelligence (all four parts done: early-warning
scores and trajectories, signal quality and waveform features, landmark datasets and mixed models, single-patient clinical timelines), Clinical Deep Learning (tabular MLP with AdamW, early stopping and Integrated Gradients done; ADR 0018), Clinical AutoML (leakage-safe multi-family search, clinical composite objective, subgroup fairness screening and advisory-only governance done; ADR 0019), and Clinical Imaging (2D image QC, IBSI-inspired first-order and 4-orientation GLCM radiomics, synthetic phantoms, and radiomics CSV bridge done; ADR 0020) · Phase 4 Governance, Bias Intelligence, Sentinel Monitoring, and Model Registry (pairwise intersectional subgroup bias audit, strictly advisory Sentinel covariate/prediction/calibration drift monitoring, versioned Model Registry with mandatory human governance approval for `Approved` and `Deployed`, and CLI/REST/WASM/web parity done; ADR 0022) · v0.2 Proteomics and omics (import, QC, normalisation, association, risk scores by nested cross-validation, CLI/REST/WASM/web parity; ADR 0023; Mendelian randomisation, mediation, longitudinal proteomics, multi-omics, pathway enrichment and ADAT/ANML import planned) · Phase 5 Trials Studio and
a Rust-native agentic AI runtime · Phase 6 production maturity. See the architecture report.

## Licence

Apache License 2.0. See [LICENSE](LICENSE).
