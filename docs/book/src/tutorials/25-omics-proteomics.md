# 25. Predicting a pregnancy complication from plasma proteomics

**Goal:** take a proteomics study from raw export to a validated risk score: quality control,
plate normalisation, protein-by-protein association testing with false-discovery control, and
clinical, protein and combined risk models compared under nested cross-validation, with a null
dataset to show that the pipeline does not leak.

**Program:** `crates/rustclinica/examples/25_omics_proteomics.rs`. Run it with
`cargo run --release -p rustclinica --example 25_omics_proteomics` (about a minute; CI runs it
on every change).

Every number on this page comes from a **synthetic** Olink-like cohort generated in Rust. No
participant is real, and RustClinica is research software, not a medical device. The methods
are explained in more depth in
[METHODS_EXPLAINED](https://github.com/Joysilas389/RustClinica/blob/main/docs/omics/METHODS_EXPLAINED.md).

## The cohort

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/25_omics_proteomics.rs:data}}
```

```text
Olink long export: 900000 rows; clinical table: 600 participants
```

600 pregnancies with 1,500 proteins each, on three plates. The generator plants a plate
offset, six bad samples (platform QC warnings, shifted and noisy profiles), proteins mostly
below the limit of detection, and eight proteins that truly change the odds of gestational
diabetes (GDM; about 20% prevalence), alongside age, BMI and parity. Because the generator also
returns the answer key (`cohort.truth`), the tutorial can check what the analysis recovers.

## Specifying the study

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/25_omics_proteomics.rs:spec}}
```

`OmicsStudy` builds an `OmicsSpec` and runs it with `rustclinica_engine::omics::run_omics`, the
same function behind the CLI, the REST API, the web view and the workflow nodes. Plate centring
subtracts each plate's median per protein. Inside cross-validation it is a fitted transformer:
the plate medians are learnt from the training folds and applied to the held-out fold.

## Quality control

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/25_omics_proteomics.rs:qc}}
```

```text
QC kept 591 of 600 samples and 1392 of 1500 proteins
  excluded S0023: platform QC warning
  excluded S0082: IQR outlier in Panel D: +3.1 SD from the mean (limit 3)
  excluded S0211: IQR outlier in Panel A: +9.1 SD from the mean (limit 3)
  excluded S0327: IQR outlier in Panel A: +3.1 SD from the mean (limit 3)
  excluded S0341: IQR outlier in Panel B: -3.1 SD from the mean (limit 3)
  excluded S0405: PCA outlier: PC1 +6.4 SD from the mean (limit 4)
  excluded S0420: IQR outlier in Panel A: +5.0 SD from the mean (limit 3)
  excluded S0485: PCA outlier: PC1 +4.2 SD from the mean (limit 4)
  excluded S0564: platform QC warning
  6 of the 6 planted bad samples were caught
Plate R² (median across proteins): 0.106 before, 0.001 after centring
```

Samples are excluded for a platform QC warning, too many missing or below-LOD values, an
outlying PCA score (beyond 4 SD) or an outlying median or IQR within a panel (beyond 3 SD).
Proteins are excluded when most values are below the LOD, missing, or constant. Every exclusion
is written to the GlassBox trace with the rule it failed. All six planted bad samples were
caught; three good samples were also flagged by the IQR rule, the usual price of a 3 SD limit
across four panels. Plate centring removes the plate effect (median R² from about 0.11 to 0.001).

## Which proteins are associated with GDM?

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/25_omics_proteomics.rs:association}}
```

```text
1392 proteins tested; 6 significant at FDR 5%, 4 after Bonferroni; inflation λ = 0.98
  PROT0466   OR per SD 0.53 (0.41–0.68)  q = 9.55e-4  planted
  PROT0439   OR per SD 1.73 (1.35–2.23)  q = 9.53e-3  planted
  PROT1360   OR per SD 1.75 (1.35–2.26)  q = 9.53e-3  planted
  PROT0735   OR per SD 1.79 (1.36–2.35)  q = 1.13e-2  planted
  PROT0517   OR per SD 1.62 (1.26–2.06)  q = 3.48e-2  planted
  PROT0837   OR per SD 0.63 (0.49–0.80)  q = 4.08e-2  planted
  6 of the 8 planted proteins found
```

Each protein is tested in its own logistic regression of GDM on the standardised protein, age,
BMI, parity and plate. P-values are adjusted by Benjamini–Hochberg (the q column) and by
Bonferroni. The genomic inflation factor λ compares the median test statistic with its null
expectation; values near 1 mean the test statistics are not inflated by confounding. Six of
the eight planted proteins pass FDR 5%, with no false positives. The two missed (PROT0150 and
PROT1157) have planted effects as large as some that were found: with about 100 cases and
1,392 tests, the power to detect any single protein is well below 100%, so missing some true
signals is expected rather than a fault.

## Do proteins add to clinical risk factors?

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/25_omics_proteomics.rs:risk}}
```

```text
Risk scores: 591 participants, 102 with GDM, 5 outer × 5 inner folds
  clinical  AUROC 0.717 (0.658–0.775)  Brier 0.124  calibration slope 0.92
  proteins  AUROC 0.815 (0.774–0.855)  Brier 0.116  calibration slope 1.15
  combined  AUROC 0.814 (0.770–0.857)  Brier 0.113  calibration slope 0.92
  Combined − Clinical: ΔAUROC +0.097, DeLong 95% CI +0.060 to +0.134 (p = 2.8e-7), bootstrap +0.062 to +0.136
  Proteins − Clinical: ΔAUROC +0.098, DeLong 95% CI +0.037 to +0.159 (p = 1.6e-3), bootstrap +0.039 to +0.160
  Combined − Proteins: ΔAUROC -0.001, DeLong 95% CI -0.035 to +0.033 (p = 9.5e-1), bootstrap -0.035 to +0.031
  20 proteins kept by the combined model in at least 80% of folds, 8 of them planted
```

Three models are compared on the same folds: logistic regression on age, BMI and parity; an
elastic net on all proteins; and an elastic net on proteins with the clinical predictors
unpenalised. Each participant's prediction comes from models fitted without them (5 outer
folds); the penalty λ and mixing α were tuned by 5-fold cross-validation inside each training
part only. AUROC confidence intervals use DeLong's method, and the difference between two
models is tested by the paired DeLong test and a 2,000-resample participant bootstrap.

Here the proteins add about 0.10 to the AUROC of the clinical model, with both intervals well
clear of zero. All eight planted proteins are kept in at least 80% of outer folds, alongside
twelve noise proteins: selection frequencies are more trustworthy than a single fit, but they
are not a list of causal proteins.

## A null check for leakage

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/25_omics_proteomics.rs:null}}
```

```text
Null data: 0 proteins significant at FDR 5%, λ = 0.82; combined − clinical ΔAUROC -0.006, bootstrap -0.015 to +0.003
```

On data where no protein carries signal, nothing is significant and the protein models add
nothing to the clinical one. Selecting proteins on all participants before cross-validation, or
normalising with statistics from the test fold, would show up here as a spurious gain.

## Provenance

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/25_omics_proteomics.rs:glassbox}}
```

```text
GlassBox steps:
  ingest                   Import CSV dataset
  ingest                   Import CSV dataset
  omics_import             Import an Olink long export
  omics_link               Link omics samples to clinical data
  omics_qc                 Sample and protein quality control
  omics_normalise          Normalise protein values
  omics_association        Protein-by-protein association testing
  omics_risk               Protein risk scores by nested cross-validation
report 0e6703ea1767  results b9b0015f8228
```

`report_id` hashes the input files, the specification and the engine version; `results_sha256`
hashes the results without timings. CI checks that a recorded run gives the same results hash
natively and in WebAssembly, so the browser and the command line produce the same numbers.

## The same analysis elsewhere

* **CLI:** `rustclinica sample omics > olink.csv`, `rustclinica sample omics-clinical >
  clinical.csv`, `rustclinica omics-spec > spec.json`, then `rustclinica omics olink.csv
  clinical.csv spec.json` (or `omics-qc`, `omics-assoc`, `omics-risk`, `omics-report`).
* **REST:** `POST /api/v1/omics` with `{"omics_csv", "clinical_csv", "spec"}`, and
  `/api/v1/omics/report` for Markdown.
* **Web:** the **Proteomics & Omics** workspace runs a smaller synthetic study in the browser
  and shows the PCA, volcano plot, model comparison and trace.
* **Workflow Studio:** the **Proteomics biomarker discovery** preset chains the five omics nodes.

## Limitations

The cohort is synthetic, its signal is simple (independent proteins with linear log-odds
effects) and real studies have correlated proteins, batch structure, pre-analytical variation
and missingness that depends on abundance. Associations are not causal, and a risk score
developed here would need external validation in an independent cohort before any use.
Mendelian randomisation, mediation, longitudinal proteomics, multi-omics integration, pathway
enrichment and native ADAT/ANML import are planned, not implemented (see
[ADR 0023](https://github.com/Joysilas389/RustClinica/blob/main/docs/adr/0023-omics-module.md)).
