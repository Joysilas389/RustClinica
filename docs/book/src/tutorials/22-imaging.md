# 22. Clinical imaging and radiomics

**Goal:** screen a cohort of 2D clinical images with automated quality control (SNR, CNR,
clipping, Laplacian sharpness), extract IBSI-inspired first-order and symmetric 4-orientation GLCM
radiomics features, bridge the extracted feature table directly into a tabular `Study` for
classification, and verify GlassBox provenance and bit-for-bit reproducibility.

**Program:** `crates/rustclinica/examples/22_imaging.rs`. Run it with
`cargo run --release -p rustclinica --example 22_imaging`.

This tutorial uses RustClinica's built-in deterministic synthetic imaging generator
(`rustclinica::imaging::sample::imaging_sample_json(40, 42)` — 40 simulated 32×32
chest-radiograph-like phantoms across four phenotypes). Every image is synthetic; no image is from
a real patient, and RustClinica is research software — not a medical device.

## Loading a clinical imaging cohort

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/22_imaging.rs:load_cohort}}
```

```text
Analyzed 40 images (32x32 CR phantoms): 30 pass (75.0%), 0 warn, 10 fail
```

`ImagingStudy::from_json_with(&cohort_json, &spec)` validates every `ClinicalImage` (dimensions,
finite pixel values, positive `pixel_spacing_mm`, and in-bounds `RoiBox`), runs automated quality
control, extracts first-order and GLCM radiomics features inside each image's anatomical ROI, and
summarizes the cohort.

The synthetic cohort cycles evenly across four chest-radiograph-like phenotypes:

* **`normal`:** clear bilateral lung fields, mediastinum/spine, cardiac silhouette, diaphragm
  domes, subtle posterior rib modulation, and low acquisition noise.
* **`focal_opacity`:** localized parenchymal consolidation in the right mid/lower lung field.
* **`cardiomegaly`:** widened cardiac silhouette encroaching on the lower lung fields.
* **`low_quality_noisy`:** heavy acquisition noise and exposure bias causing intensity clipping.

## Inspecting image quality control

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/22_imaging.rs:qc_summary}}
```

```text
First 4 images (one per phenotype):
  IMG001 [normal           ] qc=pass SNR=26.01 dB  CNR=10.45  sharp=0.09417  flags=[]
  IMG002 [focal_opacity    ] qc=pass SNR=25.96 dB  CNR= 9.52  sharp=0.09630  flags=[]
  IMG003 [cardiomegaly     ] qc=pass SNR=26.39 dB  CNR= 9.28  sharp=0.09152  flags=[]
  IMG004 [low_quality_noisy] qc=fail SNR= 7.21 dB  CNR= 1.36  sharp=1.14887  flags=["low_snr: 7.21 dB < 8.00 dB", "clipped_low: 24.1% > 15.0%"]
```

Each image is evaluated against `ImagingSpec` thresholds (defaults: `min_snr_db = 8.0`,
`max_clip_fraction = 0.15`, `min_sharpness = 0.0005`):

* **SNR (dB) and CNR:** high-frequency noise SD is estimated via Immerkaer's 3×3 Laplacian
  operator; foreground and background means are computed inside vs. outside the image's `RoiBox`
  (or split at the median intensity when no ROI is provided).
* **Clipping:** low- and high-bound intensity saturation fractions detect under- or over-exposed
  acquisitions.
* **Sharpness:** variance of the discrete 4-neighbor Laplacian over interior pixels flags blurred
  or flat images.
* **Disposition:** `pass` (no flags), `warn` (one non-severe flag), or `fail` (two or more flags,
  zero dynamic range, SNR below half the minimum threshold, or combined clipping exceeding twice the
  limit).

## Extracting first-order and GLCM radiomics features

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/22_imaging.rs:radiomics_features}}
```

```text
Radiomics feature snapshot (first 4 images):
  IMG001 [normal           ] mean=0.358 sd=0.164 entropy=2.688 bits  GLCM contrast=4.757 homog=0.642 energy=0.364
  IMG002 [focal_opacity    ] mean=0.393 sd=0.168 entropy=3.081 bits  GLCM contrast=5.034 homog=0.601 energy=0.296
  IMG003 [cardiomegaly     ] mean=0.426 sd=0.198 entropy=3.367 bits  GLCM contrast=3.783 homog=0.614 energy=0.260
  IMG004 [low_quality_noisy] mean=0.213 sd=0.258 entropy=2.943 bits  GLCM contrast=23.462 homog=0.347 energy=0.235
```

Inside each image's ROI (or full image when `roi` is omitted), `rustclinica-imaging` computes:

1. **First-order intensity statistics:** `mean`, `sd`, `min`, `max`, `median`, `iqr`, `p10`, `p90`,
   `skewness`, excess `kurtosis`, IBSI `energy`, equal-width intensity `histogram`
   (`histogram_bins`, default `16`), and Shannon `entropy` (bits).
2. **Symmetric 4-orientation GLCM texture:** intensities are quantized into `glcm_levels` discrete
   levels (default `16`), symmetrized co-occurrence matrices are computed along `0°`, `45°`, `90°`,
   and `135°`, and direction-averaged into `contrast`, `dissimilarity`, `homogeneity`, `asm`,
   `energy`, and `correlation`.

Notice how `focal_opacity` and `cardiomegaly` raise ROI mean intensity and Shannon entropy relative
to `normal`, while `low_quality_noisy` produces a sharp jump in `glcm_contrast` (`23.462`) and drop
in `glcm_homogeneity` (`0.347`). Use `imaging.qc_table(TableFormat::Latex | TableFormat::Html |
TableFormat::Csv)`, `imaging.features_table(...)`, or `imaging.markdown()` for publication-ready
tables.

## Bridging radiomics CSV into a tabular `Study`

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/22_imaging.rs:model_radiomics}}
```

```text
Radiomics QC classifier — test AUROC: 1.000, Brier: 0.0003
```

Every `ImagingResult` includes a 21-column RFC-4180 `radiomics_csv` (`image_id`, `modality`,
`label`, `qc_status`, `snr_db`, `cnr`, `sharpness`, first-order and GLCM features). Calling
`imaging.study()?` loads that table directly into RustClinica's standard tabular `Study`, where you
can run any model family (logistic regression, elastic net, tree ensembles, tabular MLP),
cross-validation, subgroup fairness screening, or Clinical AutoML (`study.automl()`).

## GlassBox provenance and reproducibility

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/22_imaging.rs:provenance}}
```

```text
GlassBox imaging steps: ["imaging_qc", "imaging_radiomics", "imaging_cohort_summary"]
report_id:      cf4d1a5d0f5e
results_sha256: 6b500ec30c5b
```

Every run records three `@glassbox` steps under stage `"imaging"` (`imaging_qc`,
`imaging_radiomics`, `imaging_cohort_summary`), each embedding its exact compiled Rust source from
`crates/rustclinica-imaging/src/lib.rs`, along with deterministic `report_id` and `results_sha256`
hashes that match bit-for-bit across native Rust, the CLI, the REST API, and WebAssembly.

## Command line

Three subcommands expose the same engine from the terminal:

```sh
# 1. Generate the bundled synthetic 24-image chest-radiograph phantom cohort (JSON)
rustclinica sample imaging > phantoms.json

# 2. Run clinical imaging QC and radiomics extraction (full JSON report + GlassBox trace)
rustclinica imaging phantoms.json > imaging_report.json

# 3. Render a Markdown report or a publication-ready radiomics table (markdown, html, latex, csv)
rustclinica imaging-report phantoms.json > imaging_report.md
rustclinica imaging-report phantoms.json --format latex > radiomics.tex
```

You can also pass an optional `spec.json` (`ImagingSpec`) after `phantoms.json` to customize
`histogram_bins`, `glcm_levels`, `min_snr_db`, `max_clip_fraction`, or `min_sharpness`. The REST
API exposes the same workflow at `POST /api/v1/imaging` (returning `ImagingReport` JSON) and
`POST /api/v1/imaging/report` (returning `text/markdown`).

## Web workspace

In the browser web app, the **Clinical Imaging** workspace runs the identical Rust engine via
WebAssembly (`imaging_sample_dataset`, `analyze_imaging`, `imaging_markdown`,
`imaging_table_export`) so loaded imaging JSON cohorts never leave your device:

* **Load or generate a cohort:** load the bundled 24-phantom synthetic cohort or upload a JSON
  array of `ClinicalImage` records, and configure QC thresholds (`min_snr_db`, `max_clip_fraction`,
  `min_sharpness`), histogram bins, and GLCM quantization levels.
* **Inspect images and QC:** browse each 2D image canvas with its ROI overlay, review per-image
  SNR, CNR, clipping, sharpness, and QC flags, and inspect the first-order intensity histogram and
  4-orientation GLCM texture metrics.
* **Bridge and export:** send the extracted `radiomics_csv` straight into Data Studio / Experiment
  Design / Clinical AutoML with one click, export QC or radiomics tables (Markdown, HTML, LaTeX,
  CSV) and the full Markdown report, and audit the `imaging_qc`, `imaging_radiomics`, and
  `imaging_cohort_summary` GlassBox steps.

## Limitations and disclaimer

The numbers above come from **synthetic 32×32 phantoms** generated for software verification and
teaching. They do not represent clinical imaging performance on real patients. Current extraction
operates on 2D single-channel intensity grids without DICOM transfer-syntax inspection, spatial
resampling, or 3D/wavelet filtering (see
[ADR 0020](https://github.com/Joysilas389/RustClinica/blob/main/docs/adr/0020-clinical-imaging.md)).
