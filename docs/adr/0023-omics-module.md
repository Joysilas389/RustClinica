# ADR 0023: Proteomics and omics module

* Status: accepted
* Date: 2026-12-16

## Context

Plasma proteomics (Olink, SomaScan) measures hundreds to thousands of proteins per sample. Used
with a clinical table, it supports discovery (which proteins relate to an outcome?) and
prediction (does a protein score add to clinical risk factors?). The motivating use case is early
prediction of gestational diabetes (GDM) and other pregnancy complications from an early
pregnancy sample, but nothing in the design is specific to pregnancy.

High-dimensional data makes three mistakes easy: leakage (normalising, imputing or selecting
proteins on the whole dataset before cross-validation), untraceable exclusions (samples and
proteins dropped by QC without a record), and plate effects mistaken for biology. RustClinica
already has the pieces this needs: deterministic numerics (ADR 0003), GlassBox steps, regression
with family choice, p-value adjustment, DeLong ROC comparison, elastic-net logistic regression,
grouped and stratified folds, and external validation (ADR 0013).

## Decision

1. **A new crate, `rustclinica-omics`,** at the level of `rustclinica-longitudinal` and
   `rustclinica-imaging`. It depends on core, glassbox, data, features, ml and stats; the engine
   depends on it. No new runtime dependency.
2. **One data model, `OmicsDataset`:** a row-major samples × features `f64` matrix with explicit
   missing values (`Option<f64>`), parallel below-LOD and QC-warning flags, `SampleMeta {sample_id,
   participant_id, plate?, timepoint?}` and `FeatureMeta {id, uniprot?, assay?, panel?,
   lod_by_plate}`, plus `Platform` and `Scale` (log2 or raw). Importers for Olink long exports,
   SomaScan tidy (wide) exports and generic wide matrices all produce it; `link_clinical` joins a
   clinical `Dataset` by sample or participant ID and reports every unmatched ID.
3. **Validation errors, not silent fixes:** duplicate sample–feature pairs, a sample on two plates,
   non-numeric values (named by row and column), non-finite values and non-positive raw values
   are errors. Olink control samples are dropped and counted.
4. **Everything that learns from data is a fitted transformer** (`fit(train) -> params`, then
   `apply`), so cross-validation fits it inside each training fold. Risk-score models use nested
   cross-validation with outer folds grouped by participant.
5. **Sequential loops, no Rayon.** Per-protein testing is embarrassingly parallel, but threads are
   unavailable in the browser build and a fixed order keeps the results hash identical on every
   platform. Thousands of small regressions run in well under a second.
6. **Methods are validated against R** (`validation/omics/make_golden.R`, not run in CI): glm, lm,
   p.adjust, prcomp, glmnet and pROC produce golden files that Rust tests compare with documented
   tolerances. A method without a passing comparison (for example ComBat or limma moderated
   statistics) is listed as planned, not shipped.
7. **A synthetic Olink-like generator** (`sample::synthetic_cohort`) with plate effects, missing
   values, values below LOD, bad samples and planted signal, recording the truth, drives tests and
   the tutorial. No real participant data ships with the project.

## Future work this design keeps open

* **Longitudinal proteomics:** `SampleMeta` separates sample from participant and carries a
  timepoint, so several samples per participant (by trimester) need no schema change; folds are
  already grouped by participant.
* **Multi-omics:** `Platform` and per-feature metadata let several `OmicsDataset`s be linked to
  one clinical table by participant; a later step can concatenate or integrate them.
* **Mendelian randomisation and mediation:** association results keep per-protein estimates,
  standard errors and n in a stable structure that these methods consume.
* **Pathway enrichment:** UniProt accessions are kept on each feature for mapping to gene sets.
* **ADAT and ANML (SomaScan):** an ADAT reader can produce the same `OmicsDataset`; ANML is a
  normalisation transformer like the others.

These are planned, not implemented.

## Consequences

* Users get import, QC, normalisation, association testing and risk scores with every exclusion
  and fitted parameter visible in GlassBox.
* Results are deterministic and hash-identical between native and WebAssembly builds.
* This is research software, not a medical device; protein risk scores are research findings
  that need external validation before any clinical use.
