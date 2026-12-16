# Omics methods explained

Plain-language notes on every method in `rustclinica-omics`: what it does, why it is there, what
it assumes, how it can mislead, and where to read more. Each section is added with the milestone
that ships the method; anything not described here is not implemented.

> RustClinica is research software, not a medical device. Protein associations and risk scores
> are research findings. Using real participant data needs the appropriate legal, ethical and
> institutional approval.

## 1. The data model

**What.** An `OmicsDataset` is a table with one row per sample and one column per feature (a
protein assay, an aptamer or another analyte). Every value is a 64-bit float or explicitly
missing. Two flags sit beside each value: *below LOD* (the value was under the assay's limit of
detection) and *QC warning* (the platform flagged the sample). Samples carry a participant ID, a
plate and a timepoint; features carry a UniProt accession, an assay name, a panel and the limit
of detection on each plate.

**Why.** Keeping missing and below-LOD values distinct matters: a missing value is unknown, while
a below-LOD value was measured but is unreliable. Later steps choose how to treat each, and the
choice is recorded. Separating sample from participant allows repeated samples per person
(trimesters) and keeps all of a person's samples in the same cross-validation fold.

**Assumptions.** Values are on the scale the platform reports. Olink NPX is already log2;
SomaScan RFU is raw and must be log2-transformed before analysis (the dataset records which).

**Pitfalls.** NPX is a relative unit: values are comparable across samples for one assay, not
across assays, and not across studies without bridging.

## 2. Importing data

**What.** Three importers:

* *Olink long export:* one row per sample and assay (`SampleID, OlinkID, UniProt, Assay, Panel,
  PlateID, QC_Warning, LOD, NPX`). A value is below LOD when NPX < LOD on that sample's plate. A
  `QC_Warning` other than `PASS` flags the sample's values. Control samples (IDs starting with
  `CONTROL`) are dropped and counted.
* *SomaScan tidy export:* one row per sample, one column per SeqId (`10000-28` or
  `seq.10000.28`), raw RFU. Columns that are not SeqIds are listed as ignored.
* *Generic wide matrix:* one row per sample, numeric feature columns chosen by name or
  automatically.

**Why strict.** The importers stop with an error, naming the row and column, on duplicate
sample–assay rows, a sample on two plates, non-numeric values, non-finite values and non-positive
raw values. Guessing would hide data problems that change results.

**Pitfalls.** Check that LODs are per plate in your export; a single LOD for all plates is
accepted (stored under an empty plate key) but is less accurate when plates differ.

## 3. Linking to the clinical table

**What.** `link_clinical` matches each omics sample to a clinical row by sample ID or participant
ID. Every unmatched ID on either side is listed in GlassBox. In strict mode an unmatched omics
sample is an error; otherwise it is dropped with a warning. Duplicate clinical IDs are always an
error.

**Pitfalls.** Mismatched IDs are among the most common causes of wrong results in omics studies
(leading zeros, different separators, swapped tubes). Read the unmatched lists; do not assume
that a smaller analysed sample is explained by missing clinical data.

## 4. The synthetic cohort

**What.** `synthetic_cohort` simulates an early-pregnancy cohort: 600 participants, 1,500
Olink-like proteins on 3 plates. Clinical factors are age, BMI, parity and gestational age at
sampling. GDM (about 12%) and 1-hour OGTT glucose depend on the clinical factors and on 12
planted proteins (log odds ratio 0.4 to 0.7 per SD, mixed signs; some also rise with BMI, so a
BMI-adjusted analysis should weaken them). The measurement adds a common plate offset and a
per-protein plate deviation, assay noise, 1% values missing at random, 10% of proteins with a
high LOD (40 to 70% of values below it) and six bad samples: two with QC warnings, two shifted by
+2 NPX on every protein and two with extra noise. `Truth` records the planted proteins, bad
samples, low-detection proteins and plate offsets. A null variant plants no protein signal.

**Why.** Tests and the tutorial can check that QC flags the bad samples, that association testing
recovers the planted proteins at the stated false discovery rate, that the null variant gives
uniform p-values, and that a protein score beats the clinical model only when signal exists.

**Pitfalls.** Synthetic effects are cleaner than biology: independent proteins, no
batch-by-outcome confounding, and one sample per participant. Good performance here shows the
code is correct, not that a real study will find anything.

## 5. Quality control

**What.** `run_qc` decides which samples and proteins are reliable enough to analyse, in three
passes, each on what the previous pass kept:

1. *Samples by flags.* A sample is excluded when more than 20% of its values are missing, more
   than 50% of its observed values are below LOD, or the platform flagged it (`QC_Warning`).
2. *Proteins.* Over the samples kept, a protein is excluded when more than 20% of its values are
   missing, more than 50% are below LOD, or its variance is near zero (SD below 1e-6, or one
   value making up more than 95% of observations).
3. *Samples by distribution.* Over the proteins kept:
   * *PCA outliers.* Missing values are replaced by the protein mean, each protein is scaled to
     unit variance, and the first two principal components are computed. A sample more than 4 SDs
     from the mean on PC1 or PC2 is excluded (the OlinkAnalyze convention).
   * *Median/IQR outliers.* For each panel, each sample's median and interquartile range over
     proteins are computed (R's default quantile, type 7). A sample whose median or IQR is more
     than 3 SDs from the mean over samples is excluded.

Every threshold is configurable (`QcSpec`), each check can be turned off, and every exclusion
is recorded with its reasons in the result and in GlassBox.

**Why.** Bad samples (haemolysed, mislabelled, degraded, failed on the plate) shift or spread
all of a sample's values at once, which shows as a PCA or median/IQR outlier. Proteins mostly
below LOD carry little information and add noise and multiple-testing burden.

**Assumptions.** Most samples are good, so the mean and SD over samples describe the typical
sample. QC does not look at the outcome, so it can run on the whole dataset before any split
without leaking the outcome.

**Pitfalls.**
* With many samples, a few good samples fall beyond 3 SDs by chance; with 600 samples and four
  panels expect a handful. Review exclusions instead of treating the thresholds as absolute.
* Plate effects show in PCA as clusters by plate. That is not a reason to exclude a plate; it is
  handled by normalisation and by adjusting for plate.
* Excluding proteins with many values below LOD removes proteins that may be biologically
  interesting precisely because they are rarely detected (for example, induced in disease).
  Consider a lower or higher threshold and say which you used.

**How it is computed.** The principal components come from the samples × samples cross-product
matrix by subspace iteration with Rayleigh–Ritz (Jacobi on the small projected matrix), from a
fixed start, so results are identical on every platform. Each component's sign is fixed so that
its largest entry is positive. Scores, SDs and variance explained agree with R `prcomp` on the
fixture to 1e-8 or better.

## 6. Normalisation

All normalisation is a *fitted transformer*: `fit_normaliser(data, training_rows, spec)` learns
its parameters from training samples only, and `NormaliseParams::apply` applies them, unchanged,
to training, test or external samples with the same proteins. Inside cross-validation this
happens in each training fold, so held-out samples never shape their own normalisation.
`normalise` fits on all samples and applies; use it only where there are no held-out samples
(description, association testing). The stages run in this order.

### 6.1 Log2

**What.** Raw intensities (SomaScan RFU) are log2-transformed, and so are their LODs. Olink NPX
is already log2 and is left alone.
**Why.** Protein abundances are right-skewed and act multiplicatively; on the log scale effects
are closer to additive and variances more equal.

### 6.2 Values below the limit of detection

**What.** Four options:
* *Keep* (default) the measured value. Olink recommends this for NPX: below-LOD values are
  noisier but still carry information, and replacing them distorts the distribution.
* *LOD:* replace with the LOD of the sample's plate.
* *LOD/√2:* replace with LOD/√2 on the linear scale, which is LOD − 0.5 on the log2 scale.
* *Exclude above a share:* drop proteins with more than the given share of training values
  below LOD.

**Pitfalls.** Substitution creates a spike of identical values and understates variance;
results for proteins with many substituted values should be read with caution. The below-LOD
flag is kept on each value whatever the choice.

### 6.3 Plate median centring

**What.** For each protein, the median on each plate of the training samples is subtracted and
the overall training median added back, so every plate has the same median. A plate absent from
training is centred on its own medians (with a warning) or refused (`unseen_plate: error`).
**Why.** Plates differ by a constant offset per protein (reagent lots, run conditions). Centring
removes that offset.
**Assumptions.** Each plate holds a similar mix of samples. If cases were run on one plate and
controls on another, centring removes part of the real difference. This is why the default is
*not* to centre and instead to include plate as a covariate in association models, which
estimates the plate offset alongside the outcome effect. Randomise samples to plates.
**Not included.** ComBat (empirical Bayes batch correction) is planned; it will ship only once
it matches `sva::ComBat`.

### 6.4 Imputation

**What.**
* *None* (default): missing values stay missing and analyses use complete cases per protein.
* *Half-minimum:* fill with half the protein's training minimum on the linear scale, which is
  the minimum − 1 on the log2 scale. A common choice when values are missing because they were
  too low to measure.
* *kNN:* fill with the mean of the k training samples nearest to the sample that measured the
  protein. Distance is nan-Euclidean: the Euclidean distance over proteins both samples
  measured, scaled up by (all proteins / shared proteins), as scikit-learn `KNNImputer`. A
  protein no donor measured gets the training mean.

**Pitfalls.** Imputed values are guesses; tests treat them as measured and so understate
uncertainty. Half-minimum assumes missing means low, which is wrong for values missing at random
(a failed well). kNN distances are on the original scale, so proteins with a large spread
dominate.

**Validation.** On the fixture, plate centring and half-minimum agree with R to 1e-12, plate R²
with R `lm` to 1e-10, and kNN imputation (fitted on 80 samples, applied to 120) with
scikit-learn `KNNImputer` to 1e-10.

### 6.5 Plate diagnostics

`plate_diagnostics` reports each plate's median and IQR over all values and, per protein, the
share of variance explained by plate (R² of a one-way model, as R `lm(protein ~ plate)`), with
the median R² and the number of proteins where plate explains more than 10%. Run it before and
after normalisation to see whether a plate effect exists and whether centring removed it.

## 7. Protein-by-protein association testing

**What.** `associate` fits one regression per protein on the rows with no missing values for
that model (complete cases):

* *Outcome on protein* (default): `outcome ~ protein + covariates + plate`. Logistic regression
  for a binary outcome (estimates are log odds ratios; odds ratios are reported too) or linear
  regression for a continuous one.
* *Protein on exposure* (reverse): `protein ~ exposure + covariates + plate`, linear. Use it to
  ask which proteins a clinical factor such as BMI moves.

With `standardise` on (default) the protein is scaled to mean 0, SD 1 over the rows used, so
estimates are *per SD of the protein* (outcome on protein) or *in protein SDs* (reverse), and
comparable across proteins. Plate enters as dummy variables (default on). Text covariates, and
numeric covariates listed in `categorical`, are dummy-coded against their first level.

For each protein: n (and events), estimate, standard error, 95% confidence interval (t for
linear, normal for logistic), two-sided p-value (t or Wald z), the Benjamini–Hochberg adjusted
p-value (q) and the Bonferroni adjusted p-value. A protein is called significant when q is below
the false discovery rate (default 5%). The result also carries volcano-plot data (estimate
against −log10 p), Manhattan-plot data (proteins by panel), the Bonferroni line, and the genomic
inflation factor λ (median Wald χ² / 0.455), which is near 1 when most proteins are null.

**Why.** Thousands of tests at p < 0.05 would give dozens of false positives by chance. The
Benjamini–Hochberg procedure keeps the expected share of false discoveries among the proteins
called significant at or below the chosen rate; Bonferroni is stricter (no false positive with
95% probability) and is shown for comparison.

**Assumptions.** Each model's usual assumptions (linearity on the log scale, independent
observations, for linear models roughly constant variance). BH assumes independence or positive
dependence between tests; correlated proteins are common, which usually makes BH conservative.

**Pitfalls.**
* *Association is not causation.* A protein can be a consequence of early disease, a marker of
  a confounder you did not adjust for (BMI is a strong one in pregnancy), or a plate artefact if
  cases and controls were not spread across plates.
* *Separation.* When a protein (nearly) perfectly predicts a binary outcome, logistic estimates
  run off to infinity. Proteins whose fitted probabilities come within 1e-8 of 0 or 1 carry a
  note and a GlassBox warning; their estimates and p-values are unreliable. Penalised
  (Firth) regression is planned.
* *Complete cases* differ by protein, so n varies; heavy missingness in one protein makes its
  sample different from the others'.
* *Small events per variable* (fewer than about 10 events per coefficient) gives unstable
  logistic estimates.

**Validation.** On the fixture (120 samples × 40 proteins), estimates, standard errors,
confidence intervals, p-values, BH q-values and Bonferroni p-values agree with R `glm` (logistic,
to 1e-5 relative) and `lm` (linear and reverse, to 1e-9 relative) with `p.adjust`. On synthetic
data, planted proteins are recovered at FDR 5% with at most two false discoveries, and on the
null variant p-values are uniform (Kolmogorov–Smirnov test) with λ near 1.

## References

* Olink. *Data normalization and standardization* (white paper), and the OlinkAnalyze R package
  documentation.
* OlinkAnalyze R package: `olink_qc_plot` (median/IQR outliers) and `olink_pca_plot`
  (outliers more than 4 SDs from the mean on PC1 or PC2).
* Benjamini Y, Hochberg Y. Controlling the false discovery rate: a practical and powerful
  approach to multiple testing. *J R Stat Soc B* 1995;57:289–300.
* Devlin B, Roeder K. Genomic control for association studies. *Biometrics* 1999;55:997–1004
  (inflation factor λ).
* Troyanskaya O, et al. Missing value estimation methods for DNA microarrays.
  *Bioinformatics* 2001;17:520–5 (kNN imputation).
* Johnson WE, Li C, Rabinovic A. Adjusting batch effects in microarray expression data using
  empirical Bayes methods. *Biostatistics* 2007;8:118–27 (ComBat; planned).
* Candia J, et al. Assessment of variability in the SOMAscan assay. *Sci Rep* 2017;7:14248.
