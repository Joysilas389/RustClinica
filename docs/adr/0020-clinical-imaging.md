# ADR 0020: Clinical Imaging Quality Control and Radiomics

* Status: accepted
* Date: 2026-12-14

## Context

Clinical imaging cohorts (radiographs, CT slices, MR slices, ultrasound frames) are widely used in
diagnostic and prognostic modelling, yet imaging pipelines frequently fail clinical research
reproducibility and governance standards for three reasons:

1. **Silent acquisition artefacts:** noisy, low-contrast, motion-blurred, or intensity-clipped
   acquisitions enter radiomics extraction and downstream classifiers unchecked, distorting feature
   distributions and inflating apparent model error.
2. **Opaque, non-portable feature extraction:** standard radiomics toolchains depend on heavy native
   C++/Python stacks (`SimpleITK`, `PyRadiomics`, `OpenCV`) that cannot run deterministically in
   WebAssembly inside a browser, making local-first clinical review and bit-for-bit cross-platform
   reproduction difficult.
3. **Disconnected tabular modelling:** extracted image descriptors are exported into ad-hoc
   spreadsheets separated from provenance, leakage-safe splitting, calibration evaluation, and
   subgroup fairness screening.

RustClinica already provides deterministic platform-independent `libm` math (`rustclinica-core`),
compile-time GlassBox source inspection (`rustclinica-glassbox`, ADR 0004), tabular datasets and
publication table rendering (`rustclinica-data`, `rustclinica-stats`), six deterministic clinical
model families (`rustclinica-ml`), and Clinical AutoML (`rustclinica-engine::automl`, ADR 0019).
Adding a dedicated pure-Rust `rustclinica-imaging` crate extends the same zero-Python,
WASM-compatible, GlassBox-auditable architecture to 2D clinical images.

## Decision

### 1. Dedicated pure-Rust crate (`rustclinica-imaging`)

* Create `crates/rustclinica-imaging` with zero external image-processing or C/C++ dependencies
  (depending only on `rustclinica-core`, `rustclinica-glassbox`, `rustclinica-stats`, `serde`, and
  `serde_json`), compiling cleanly to both native targets and `wasm32-unknown-unknown`.
* Represent each 2D single-channel image as a `ClinicalImage` (`id`, `modality`, optional `label`,
  `width`, `height`, `pixel_spacing_mm`, row-major finite `pixels`, and optional axis-aligned
  rectangular `roi: Option<RoiBox>`).
* Validate all inputs upfront (`validate_inputs`): non-empty cohort, `histogram_bins >= 2`,
  `glcm_levels >= 2`, finite QC thresholds, non-zero dimensions with exact `width * height` finite
  pixels, positive finite pixel spacing, and in-bounds non-empty ROI boxes.

### 2. Automated 2D clinical image quality control (`imaging_qc`)

For every image, `compute_single_qc` computes:

* **High-frequency noise SD ($\hat{\sigma}$):** Immerkaer's (1996) 3×3 fast noise-variance
  Laplacian operator over interior pixels, scaled by $\sqrt{\pi/2}/6$.
* **Signal-to-noise ratio (`snr_db`):** $20 \log_{10}(\max(|\mu_{\text{fg}}|, |\mu_{\text{bg}}|) / \hat{\sigma})$
  clamped to $[-60, 60]$ dB (or `60.0` dB for noiseless non-zero signal), where foreground and
  background regions are defined by `roi` when present (or split at the image median otherwise).
* **Contrast-to-noise ratio (`cnr`):** $|\mu_{\text{fg}} - \mu_{\text{bg}}| / \hat{\sigma}$
  (capped at `1000.0`).
* **Dynamic range and clipping:** `dynamic_range = max - min`, plus `clipped_low_fraction` and
  `clipped_high_fraction` (checked at `[0, 1]` bounds within `1e-6` for normalized images, or
  `[min, max]` saturation for arbitrary intensity scales).
* **Laplacian sharpness (`sharpness`):** variance of the discrete 4-neighbor Laplacian
  ($I_{\text{up}} + I_{\text{down}} + I_{\text{left}} + I_{\text{right}} - 4 I_c$) over interior
  pixels.
* **Structured QC disposition (`QcStatus`):** `Pass` when no threshold is violated; `Warn` for a
  single non-severe flag; `Fail` when 2 or more flags trigger or a severe condition occurs (zero
  dynamic range, `snr_db < 0.5 * min_snr_db`, or total clipping `> 2.0 * max_clip_fraction`).
  Default thresholds in `ImagingSpec`: `min_snr_db = 8.0`, `max_clip_fraction = 0.15`,
  `min_sharpness = 0.0005`.

### 3. IBSI-inspired first-order and 4-orientation GLCM radiomics (`imaging_radiomics`)

Computed over the ROI pixel grid (or full image when `roi` is `None`):

* **First-order intensity statistics (`FirstOrderFeatures`):** `n_pixels`, `mean`, population `sd`,
  `min`, `max`, `median`, `iqr` (`p75 - p25`), `p10`, `p90`, `skewness`, excess `kurtosis`, IBSI
  `energy` ($\sum x^2$), equal-width `histogram` (`histogram_bins`, default `16`), and Shannon
  `entropy` in bits ($-\sum p \log_2 p$).
* **Symmetric 4-orientation GLCM texture (`GlcmFeatures`):** uniform quantization onto
  `glcm_levels` discrete grey levels (default `16`), symmetrized co-occurrence matrices across the
  four standard 2D offsets `0° (1, 0)`, `45° (1, -1)`, `90° (0, 1)`, and `135° (1, 1)` (recording
  both `(a, b)` and `(b, a)`), direction-averaged to yield Haralick `contrast`, `dissimilarity`,
  `homogeneity` (inverse difference moment), `asm` (angular second moment), `energy`
  ($\sqrt{\text{ASM}}$), and linear `correlation`.
* Analytical unit tests verify exact closed-form feature values on uniform and binary checkerboard
  images across all four orientations.

### 4. Deterministic synthetic chest-radiograph phantoms (`rustclinica_imaging::sample`)

* Provide a deterministic synthetic cohort generator (`imaging_sample_cohort(n_images, seed)` and
  `imaging_sample_json`) using `rustclinica_core::rng::Rng` and `rustclinica_core::math::{cos, exp}`.
* Generates 32×32 chest-radiograph-like 2D phantoms with anatomically motivated structures
  (bilateral aerated lung fields, central mediastinum/spine, cardiac silhouette, diaphragm domes,
  periodic posterior ribs, and an anatomical lung-field `RoiBox`) across four balanced phenotypes:
  `normal`, `focal_opacity`, `cardiomegaly`, and `low_quality_noisy` (heavy acquisition noise and
  exposure clipping designed to trigger QC failure).
* Every phantom is 100% synthetic — no real patient images are bundled.

### 5. Tabular radiomics CSV bridge, GlassBox provenance, and cross-surface parity

* `summarize_imaging_cohort` aggregates cohort pass/warn/fail counts (`pass_rate`, `warnings`) and
  materializes a 21-column RFC-4180 `radiomics_csv` (`image_id`, `modality`, `label`, `qc_status`,
  `snr_db`, `cnr`, `sharpness`, first-order and GLCM features) that loads directly into
  `rustclinica_data::read_csv`, `Study`, classical ML, neural networks, and Clinical AutoML
  (`ImagingStudy::study()`).
* Execution emits three `@glassbox`-instrumented steps under stage `"imaging"`: `imaging_qc`,
  `imaging_radiomics`, and `imaging_cohort_summary`, each embedding its exact compiled Rust source
  from `crates/rustclinica-imaging/src/lib.rs`.
* `rustclinica_engine::imaging::ImagingReport` (`IMAGING_SCHEMA_VERSION = 1`) wraps `ImagingResult`
  with `input_sha256`, deterministic `report_id`, GlassBox `trace`, and `results_sha256` (timings
  excluded), matching bit-for-bit across native Rust (`ImagingStudy`), CLI (`sample imaging`,
  `imaging`, `imaging-report`), REST API (`POST /api/v1/imaging`, `/api/v1/imaging/report`), and
  WebAssembly (`imaging_sample_dataset`, `analyze_imaging`, `imaging_markdown`,
  `imaging_table_export`).

## Consequences

* Clinical imaging QC and radiomics extraction run identically in native Rust, CLI, REST API, and
  in-browser WebAssembly with zero Python or C++ dependencies, keeping sensitive images local when
  used in the browser.
* Every QC flag and radiomics feature is linked to its exact compiled Rust implementation in
  GlassBox and cryptographically hashed for level-5 reproducibility.
* The `radiomics_csv` bridge connects image feature extraction seamlessly to downstream `Study`
  modelling, calibration evaluation, subgroup fairness screening, and Clinical AutoML without manual
  file wrangling.
* Current scope is intentionally limited to 2D single-channel intensity grids (JSON arrays of
  `ClinicalImage`) without DICOM binary parsing, 3D volumetric resampling, or wavelet/LoG filter
  banks; these remain future extensions once 2D contracts are validated in practice.
