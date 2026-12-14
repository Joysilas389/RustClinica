//! # rustclinica-imaging
//!
//! Clinical imaging quality control and IBSI-inspired radiomics feature extraction
//! (ADR 0020) in pure, deterministic Rust (`wasm32-unknown-unknown` compatible).
//!
//! Each analysis produces:
//! 1. **Image quality control (`imaging_qc`)**: signal-to-noise ratio (SNR in dB),
//!    contrast-to-noise ratio (CNR), dynamic range, low/high intensity clipping
//!    fractions, Laplacian sharpness variance, and structured QC flags.
//! 2. **Radiomics extraction (`imaging_radiomics`)**: IBSI-inspired first-order
//!    intensity statistics, intensity histogram, and symmetric 4-orientation
//!    (0°, 45°, 90°, 135°) grey-level co-occurrence matrix (GLCM) texture features
//!    computed inside the optional ROI box (or full image).
//! 3. **Cohort summary (`imaging_cohort_summary`)**: pass/warn/fail counts and a
//!    tabular `radiomics_csv` ready to load directly into `rustclinica` / Data Studio
//!    for downstream clinical prediction modelling.

pub mod sample;

use rustclinica_core::math::{ln, log10};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_stats::table_one::{render_grid, TableFormat};
use serde::{Deserialize, Serialize};

/// Source of this module, embedded for GlassBox provenance inspection.
pub const SOURCE: &str = include_str!("lib.rs");

const FILE: &str = "crates/rustclinica-imaging/src/lib.rs";

fn default_hist_bins() -> usize {
    16
}

fn default_glcm_levels() -> usize {
    16
}

fn default_min_snr() -> f64 {
    8.0
}

fn default_max_clip() -> f64 {
    0.15
}

fn default_min_sharpness() -> f64 {
    0.0005
}

/// Axis-aligned rectangular region of interest (ROI) in pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoiBox {
    /// Left column index (0-based, inclusive).
    pub x: usize,
    /// Top row index (0-based, inclusive).
    pub y: usize,
    /// Width of the ROI in pixels (must be >= 1).
    pub width: usize,
    /// Height of the ROI in pixels (must be >= 1).
    pub height: usize,
}

/// A 2D single-channel clinical image represented as a row-major intensity grid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClinicalImage {
    /// Unique image identifier within the cohort.
    pub id: String,
    /// Imaging modality code (e.g. `"CR"`, `"CT"`, `"MR"`, `"US"`).
    pub modality: String,
    /// Optional phenotype, diagnosis, or quality label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Image width in pixels.
    pub width: usize,
    /// Image height in pixels.
    pub height: usize,
    /// Physical pixel spacing `(row_mm, col_mm)` in millimetres.
    pub pixel_spacing_mm: (f64, f64),
    /// Row-major pixel intensities of length `width * height` (finite values).
    pub pixels: Vec<f64>,
    /// Optional rectangular ROI box for radiomics and foreground QC calculations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roi: Option<RoiBox>,
}

/// Configuration for clinical image quality control and radiomics extraction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImagingSpec {
    /// Number of equal-width bins for first-order intensity histogram and entropy (default `16`).
    #[serde(default = "default_hist_bins")]
    pub histogram_bins: usize,
    /// Number of discrete grey levels for GLCM texture quantization (default `16`).
    #[serde(default = "default_glcm_levels")]
    pub glcm_levels: usize,
    /// Minimum acceptable signal-to-noise ratio in decibels (default `8.0`).
    #[serde(default = "default_min_snr")]
    pub min_snr_db: f64,
    /// Maximum acceptable fraction of pixels clipped at either low or high intensity bound (default `0.15`).
    #[serde(default = "default_max_clip")]
    pub max_clip_fraction: f64,
    /// Minimum acceptable Laplacian variance sharpness (default `0.0005`).
    #[serde(default = "default_min_sharpness")]
    pub min_sharpness: f64,
}

impl Default for ImagingSpec {
    fn default() -> Self {
        Self {
            histogram_bins: default_hist_bins(),
            glcm_levels: default_glcm_levels(),
            min_snr_db: default_min_snr(),
            max_clip_fraction: default_max_clip(),
            min_sharpness: default_min_sharpness(),
        }
    }
}

/// Overall quality-control disposition of a single clinical image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QcStatus {
    /// All quality thresholds satisfied.
    Pass,
    /// One non-severe quality flag triggered; review recommended.
    Warn,
    /// Multiple quality flags or severe degradation detected.
    Fail,
}

impl QcStatus {
    /// Lowercase status label used in tables and CSV output.
    pub fn label(&self) -> &'static str {
        match self {
            QcStatus::Pass => "pass",
            QcStatus::Warn => "warn",
            QcStatus::Fail => "fail",
        }
    }
}

/// Image quality-control metrics and flags for one image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageQc {
    /// Estimated signal-to-noise ratio in decibels (`20 * log10(signal_mean / noise_sd)`).
    pub snr_db: f64,
    /// Contrast-to-noise ratio (`|mean_fg - mean_bg| / noise_sd`).
    pub cnr: f64,
    /// Full-image intensity dynamic range (`max - min`).
    pub dynamic_range: f64,
    /// Fraction of pixels clipped at the low bound (`<= 1e-6` for `[0, 1]` images).
    pub clipped_low_fraction: f64,
    /// Fraction of pixels clipped at the high bound (`>= 1 - 1e-6` for `[0, 1]` images).
    pub clipped_high_fraction: f64,
    /// Variance of the discrete 4-neighbor Laplacian over interior pixels.
    pub sharpness: f64,
    /// Quality-control status (`pass`, `warn`, or `fail`).
    pub status: QcStatus,
    /// Human-readable list of triggered quality-control flags.
    pub flags: Vec<String>,
}

/// One bin of a first-order intensity histogram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistogramBin {
    /// Inclusive lower intensity edge of the bin.
    pub low: f64,
    /// Upper intensity edge of the bin.
    pub high: f64,
    /// Number of pixels falling in this bin.
    pub count: usize,
    /// Proportion of ROI pixels falling in this bin (`count / n_pixels`).
    pub proportion: f64,
}

/// IBSI-inspired first-order intensity statistics computed over the ROI (or full image).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FirstOrderFeatures {
    /// Number of pixels analyzed.
    pub n_pixels: usize,
    /// Arithmetic mean intensity.
    pub mean: f64,
    /// Population standard deviation (`sqrt(sum((x - mean)^2) / n)`).
    pub sd: f64,
    /// Minimum intensity.
    pub min: f64,
    /// Maximum intensity.
    pub max: f64,
    /// 50th percentile (median) intensity.
    pub median: f64,
    /// Interquartile range (`p75 - p25`).
    pub iqr: f64,
    /// 10th percentile intensity.
    pub p10: f64,
    /// 90th percentile intensity.
    pub p90: f64,
    /// Sample third standardized central moment (skewness; `0.0` if `sd == 0`).
    pub skewness: f64,
    /// Excess kurtosis (`m4 / m2^2 - 3.0`; `0.0` if `sd == 0`).
    pub kurtosis: f64,
    /// IBSI first-order energy (`sum(x^2)`).
    pub energy: f64,
    /// Shannon entropy in bits (`-sum(p * log2(p))`) over the intensity histogram.
    pub entropy: f64,
    /// Equal-width intensity histogram bins.
    pub histogram: Vec<HistogramBin>,
}

/// Symmetric 4-orientation (0°, 45°, 90°, 135°) GLCM texture features.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlcmFeatures {
    /// Number of quantized grey levels used to construct the GLCM.
    pub levels: usize,
    /// Haralick contrast: `sum_{i,j} (i - j)^2 * P(i, j)`.
    pub contrast: f64,
    /// Dissimilarity: `sum_{i,j} |i - j| * P(i, j)`.
    pub dissimilarity: f64,
    /// Inverse difference moment (homogeneity): `sum_{i,j} P(i, j) / (1 + (i - j)^2)`.
    pub homogeneity: f64,
    /// Angular second moment (ASM): `sum_{i,j} P(i, j)^2`.
    pub asm: f64,
    /// GLCM energy: `sqrt(asm)`.
    pub energy: f64,
    /// Haralick linear correlation of grey-level pairs (`1.0` when variance is zero).
    pub correlation: f64,
}

/// Complete QC and radiomics analysis for a single image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageAnalysis {
    /// Image identifier.
    pub id: String,
    /// Imaging modality code.
    pub modality: String,
    /// Optional phenotype or ground-truth label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Image width in pixels.
    pub width: usize,
    /// Image height in pixels.
    pub height: usize,
    /// Physical pixel spacing `(row_mm, col_mm)` in millimetres.
    pub pixel_spacing_mm: (f64, f64),
    /// Optional ROI box analyzed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roi: Option<RoiBox>,
    /// Quality-control summary and flags.
    pub qc: ImageQc,
    /// First-order intensity radiomics features.
    pub first_order: FirstOrderFeatures,
    /// Direction-averaged 4-orientation GLCM texture features.
    pub glcm: GlcmFeatures,
}

/// Cohort-level clinical imaging QC and radiomics result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImagingResult {
    /// Total number of images analyzed.
    pub n_images: usize,
    /// Number of images with `QcStatus::Pass`.
    pub n_pass: usize,
    /// Number of images with `QcStatus::Warn`.
    pub n_warn: usize,
    /// Number of images with `QcStatus::Fail`.
    pub n_fail: usize,
    /// Fraction of images passing QC (`n_pass / n_images`).
    pub pass_rate: f64,
    /// Per-image QC and radiomics results in input order.
    pub images: Vec<ImageAnalysis>,
    /// Tabular CSV of per-image QC and radiomics features ready for Data Studio / ML.
    pub radiomics_csv: String,
    /// Cohort-level warnings (e.g. failed or flagged QC images).
    pub warnings: Vec<String>,
}

fn validate_inputs(images: &[ClinicalImage], spec: &ImagingSpec) -> Result<(), String> {
    if images.is_empty() {
        return Err("image cohort is empty".into());
    }
    if spec.histogram_bins < 2 {
        return Err("histogram_bins must be at least 2".into());
    }
    if spec.glcm_levels < 2 {
        return Err("glcm_levels must be at least 2".into());
    }
    if !spec.min_snr_db.is_finite()
        || !spec.max_clip_fraction.is_finite()
        || !spec.min_sharpness.is_finite()
    {
        return Err("imaging QC thresholds must be finite".into());
    }
    for (idx, img) in images.iter().enumerate() {
        if img.width == 0 || img.height == 0 {
            return Err(format!(
                "image {} ('{}') has zero width or height ({}x{})",
                idx + 1,
                img.id,
                img.width,
                img.height
            ));
        }
        let expected = img
            .width
            .checked_mul(img.height)
            .ok_or_else(|| format!("image '{}' dimensions overflow usize", img.id))?;
        if img.pixels.len() != expected {
            return Err(format!(
                "image '{}' has {} pixels, expected {} ({}x{})",
                img.id,
                img.pixels.len(),
                expected,
                img.width,
                img.height
            ));
        }
        if !img.pixels.iter().all(|v| v.is_finite()) {
            return Err(format!(
                "image '{}' contains non-finite pixel values",
                img.id
            ));
        }
        let (sy, sx) = img.pixel_spacing_mm;
        if !sy.is_finite() || !sx.is_finite() || sy <= 0.0 || sx <= 0.0 {
            return Err(format!(
                "image '{}' pixel_spacing_mm must be finite and positive",
                img.id
            ));
        }
        if let Some(roi) = img.roi {
            if roi.width == 0 || roi.height == 0 {
                return Err(format!("image '{}' ROI has zero width or height", img.id));
            }
            if roi.x.saturating_add(roi.width) > img.width
                || roi.y.saturating_add(roi.height) > img.height
            {
                return Err(format!(
                    "image '{}' ROI ({},{} {}x{}) exceeds image bounds ({}x{})",
                    img.id, roi.x, roi.y, roi.width, roi.height, img.width, img.height
                ));
            }
        }
    }
    Ok(())
}

fn quantile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let pos = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - lo as f64;
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

fn extract_roi_grid(img: &ClinicalImage) -> (usize, usize, Vec<f64>) {
    match img.roi {
        Some(roi) => {
            let mut sub = Vec::with_capacity(roi.width * roi.height);
            for y in roi.y..(roi.y + roi.height) {
                let row_start = y * img.width + roi.x;
                sub.extend_from_slice(&img.pixels[row_start..(row_start + roi.width)]);
            }
            (roi.width, roi.height, sub)
        }
        None => (img.width, img.height, img.pixels.clone()),
    }
}

fn compute_single_qc(img: &ClinicalImage, spec: &ImagingSpec) -> ImageQc {
    let n = img.pixels.len() as f64;
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for &p in &img.pixels {
        if p < min_v {
            min_v = p;
        }
        if p > max_v {
            max_v = p;
        }
    }
    let dynamic_range = (max_v - min_v).max(0.0);

    // Clipping fractions: for normalized [0, 1] images use exact 0/1 bounds;
    // for arbitrary intensity scales, check saturation against [min, max] only if dynamic_range > 0.
    let (low_bound, high_bound) = if min_v >= -1e-6 && max_v <= 1.0 + 1e-6 {
        (1e-6, 1.0 - 1e-6)
    } else {
        (min_v + 1e-9, max_v - 1e-9)
    };
    let (clipped_low_fraction, clipped_high_fraction) = if min_v >= -1e-6 && max_v <= 1.0 + 1e-6 {
        let low_c = img.pixels.iter().filter(|&&p| p <= low_bound).count();
        let high_c = img.pixels.iter().filter(|&&p| p >= high_bound).count();
        (low_c as f64 / n, high_c as f64 / n)
    } else if dynamic_range > 1e-12 {
        let low_c = img.pixels.iter().filter(|&&p| p <= low_bound).count();
        let high_c = img.pixels.iter().filter(|&&p| p >= high_bound).count();
        (low_c as f64 / n, high_c as f64 / n)
    } else {
        (0.0, 0.0)
    };

    // High-frequency noise SD via Immerkaer (1996) 3x3 Laplacian mask and
    // discrete 4-neighbor Laplacian variance for sharpness.
    let mut immerkaer_abs_sum = 0.0;
    let mut lap_vals = Vec::new();
    if img.width >= 3 && img.height >= 3 {
        let w = img.width;
        lap_vals.reserve((img.width - 2) * (img.height - 2));
        for y in 1..(img.height - 1) {
            for x in 1..(img.width - 1) {
                let c = img.pixels[y * w + x];
                let up = img.pixels[(y - 1) * w + x];
                let dn = img.pixels[(y + 1) * w + x];
                let lt = img.pixels[y * w + (x - 1)];
                let rt = img.pixels[y * w + (x + 1)];
                let ul = img.pixels[(y - 1) * w + (x - 1)];
                let ur = img.pixels[(y - 1) * w + (x + 1)];
                let dl = img.pixels[(y + 1) * w + (x - 1)];
                let dr = img.pixels[(y + 1) * w + (x + 1)];

                let lap4 = up + dn + lt + rt - 4.0 * c;
                lap_vals.push(lap4);

                let imm = ul - 2.0 * up + ur - 2.0 * lt + 4.0 * c - 2.0 * rt + dl - 2.0 * dn + dr;
                immerkaer_abs_sum += imm.abs();
            }
        }
    }

    let (noise_sd, sharpness) = if !lap_vals.is_empty() {
        let m_n = lap_vals.len() as f64;
        let lap_mean = lap_vals.iter().sum::<f64>() / m_n;
        let lap_var = lap_vals
            .iter()
            .map(|&v| (v - lap_mean).powi(2))
            .sum::<f64>()
            / m_n;
        // Immerkaer constant: sqrt(pi / 2) / 6
        let sigma = (std::f64::consts::FRAC_PI_2.sqrt() / 6.0) * (immerkaer_abs_sum / m_n);
        (sigma, lap_var)
    } else {
        (0.0, 0.0)
    };

    // Foreground vs background means for SNR and CNR.
    let (fg_mean, bg_mean) = if let Some(roi) = img.roi {
        let mut fg_sum = 0.0;
        let mut fg_n = 0usize;
        let mut bg_sum = 0.0;
        let mut bg_n = 0usize;
        for y in 0..img.height {
            for x in 0..img.width {
                let p = img.pixels[y * img.width + x];
                let in_roi =
                    x >= roi.x && x < roi.x + roi.width && y >= roi.y && y < roi.y + roi.height;
                if in_roi {
                    fg_sum += p;
                    fg_n += 1;
                } else {
                    bg_sum += p;
                    bg_n += 1;
                }
            }
        }
        let fg = fg_sum / fg_n.max(1) as f64;
        let bg = if bg_n > 0 { bg_sum / bg_n as f64 } else { fg };
        (fg, bg)
    } else {
        let mut sorted = img.pixels.clone();
        sorted.sort_by(f64::total_cmp);
        let med = quantile_sorted(&sorted, 0.5);
        let (mut fg_sum, mut fg_n, mut bg_sum, mut bg_n) = (0.0, 0usize, 0.0, 0usize);
        for &p in &img.pixels {
            if p >= med {
                fg_sum += p;
                fg_n += 1;
            } else {
                bg_sum += p;
                bg_n += 1;
            }
        }
        let fg = fg_sum / fg_n.max(1) as f64;
        let bg = if bg_n > 0 { bg_sum / bg_n as f64 } else { fg };
        (fg, bg)
    };

    let signal_level = fg_mean.abs().max(bg_mean.abs());
    let snr_db = if noise_sd > 1e-12 && signal_level > 1e-12 {
        (20.0 * log10(signal_level / noise_sd)).clamp(-60.0, 60.0)
    } else if signal_level > 1e-12 {
        60.0
    } else {
        0.0
    };

    let cnr = if noise_sd > 1e-12 {
        ((fg_mean - bg_mean).abs() / noise_sd).min(1000.0)
    } else {
        0.0
    };

    let mut flags = Vec::new();
    if dynamic_range <= 1e-12 {
        flags.push("flat_image: zero dynamic range".to_string());
    }
    if snr_db < spec.min_snr_db {
        flags.push(format!(
            "low_snr: {:.2} dB < {:.2} dB",
            snr_db, spec.min_snr_db
        ));
    }
    if clipped_low_fraction > spec.max_clip_fraction {
        flags.push(format!(
            "clipped_low: {:.1}% > {:.1}%",
            clipped_low_fraction * 100.0,
            spec.max_clip_fraction * 100.0
        ));
    }
    if clipped_high_fraction > spec.max_clip_fraction {
        flags.push(format!(
            "clipped_high: {:.1}% > {:.1}%",
            clipped_high_fraction * 100.0,
            spec.max_clip_fraction * 100.0
        ));
    }
    if sharpness < spec.min_sharpness {
        flags.push(format!(
            "low_sharpness: {:.6} < {:.6}",
            sharpness, spec.min_sharpness
        ));
    }

    let severe = dynamic_range <= 1e-12
        || snr_db < spec.min_snr_db * 0.5
        || (clipped_low_fraction + clipped_high_fraction) > spec.max_clip_fraction * 2.0;

    let status = if flags.is_empty() {
        QcStatus::Pass
    } else if flags.len() >= 2 || severe {
        QcStatus::Fail
    } else {
        QcStatus::Warn
    };

    ImageQc {
        snr_db,
        cnr,
        dynamic_range,
        clipped_low_fraction,
        clipped_high_fraction,
        sharpness,
        status,
        flags,
    }
}

fn compute_first_order(vals: &[f64], bins: usize) -> FirstOrderFeatures {
    let n = vals.len();
    let nf = n as f64;
    let mean = vals.iter().sum::<f64>() / nf;
    let mut m2 = 0.0;
    let mut m3 = 0.0;
    let mut m4 = 0.0;
    let mut energy = 0.0;
    for &x in vals {
        let d = x - mean;
        let d2 = d * d;
        m2 += d2;
        m3 += d2 * d;
        m4 += d2 * d2;
        energy += x * x;
    }
    let var = m2 / nf;
    let sd = var.sqrt();
    let skewness = if sd > 1e-12 {
        (m3 / nf) / (sd * sd * sd)
    } else {
        0.0
    };
    let kurtosis = if sd > 1e-12 {
        (m4 / nf) / (var * var) - 3.0
    } else {
        0.0
    };

    let mut sorted = vals.to_vec();
    sorted.sort_by(f64::total_cmp);
    let min = sorted[0];
    let max = sorted[n - 1];
    let p10 = quantile_sorted(&sorted, 0.10);
    let q1 = quantile_sorted(&sorted, 0.25);
    let median = quantile_sorted(&sorted, 0.50);
    let q3 = quantile_sorted(&sorted, 0.75);
    let p90 = quantile_sorted(&sorted, 0.90);
    let iqr = q3 - q1;

    let mut counts = vec![0usize; bins];
    let range = max - min;
    if range <= 1e-12 {
        counts[0] = n;
    } else {
        let bin_w = range / bins as f64;
        for &x in vals {
            let idx = (((x - min) / bin_w).floor() as usize).min(bins - 1);
            counts[idx] += 1;
        }
    }

    let mut entropy = 0.0;
    let mut histogram = Vec::with_capacity(bins);
    for (b, &count) in counts.iter().enumerate() {
        let low = if range <= 1e-12 {
            min
        } else {
            min + (b as f64) * (range / bins as f64)
        };
        let high = if range <= 1e-12 || b + 1 == bins {
            max
        } else {
            min + ((b + 1) as f64) * (range / bins as f64)
        };
        let proportion = count as f64 / nf;
        if proportion > 0.0 {
            entropy -= proportion * (ln(proportion) / std::f64::consts::LN_2);
        }
        histogram.push(HistogramBin {
            low,
            high,
            count,
            proportion,
        });
    }

    FirstOrderFeatures {
        n_pixels: n,
        mean,
        sd,
        min,
        max,
        median,
        iqr,
        p10,
        p90,
        skewness,
        kurtosis,
        energy,
        entropy,
        histogram,
    }
}

fn glcm_for_offset(
    quantized: &[usize],
    width: usize,
    height: usize,
    levels: usize,
    dx: isize,
    dy: isize,
) -> Option<(f64, f64, f64, f64, f64, f64)> {
    let mut mat = vec![0.0_f64; levels * levels];
    let mut total = 0.0_f64;

    for y in 0..height {
        let ny = y as isize + dy;
        if ny < 0 || ny >= height as isize {
            continue;
        }
        for x in 0..width {
            let nx = x as isize + dx;
            if nx < 0 || nx >= width as isize {
                continue;
            }
            let a = quantized[y * width + x];
            let b = quantized[(ny as usize) * width + (nx as usize)];
            // Symmetrize: record both (a, b) and (b, a).
            mat[a * levels + b] += 1.0;
            mat[b * levels + a] += 1.0;
            total += 2.0;
        }
    }

    if total <= 0.0 {
        return None;
    }

    for v in &mut mat {
        *v /= total;
    }

    let mut contrast = 0.0;
    let mut dissimilarity = 0.0;
    let mut homogeneity = 0.0;
    let mut asm = 0.0;
    let mut marginal = vec![0.0_f64; levels];

    for i in 0..levels {
        for j in 0..levels {
            let p = mat[i * levels + j];
            if p == 0.0 {
                continue;
            }
            let diff = (i as f64 - j as f64).abs();
            contrast += diff * diff * p;
            dissimilarity += diff * p;
            homogeneity += p / (1.0 + diff * diff);
            asm += p * p;
            marginal[i] += p;
        }
    }
    let energy = asm.sqrt();

    let mu: f64 = marginal
        .iter()
        .enumerate()
        .map(|(i, &p)| i as f64 * p)
        .sum();
    let var: f64 = marginal
        .iter()
        .enumerate()
        .map(|(i, &p)| (i as f64 - mu).powi(2) * p)
        .sum();

    let correlation = if var > 1e-12 {
        let mut corr = 0.0;
        for i in 0..levels {
            for j in 0..levels {
                let p = mat[i * levels + j];
                if p != 0.0 {
                    corr += ((i as f64 - mu) * (j as f64 - mu) / var) * p;
                }
            }
        }
        corr.clamp(-1.0, 1.0)
    } else {
        1.0
    };

    Some((
        contrast,
        dissimilarity,
        homogeneity,
        asm,
        energy,
        correlation,
    ))
}

fn compute_glcm(vals: &[f64], width: usize, height: usize, levels: usize) -> GlcmFeatures {
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for &x in vals {
        if x < min_v {
            min_v = x;
        }
        if x > max_v {
            max_v = x;
        }
    }
    let range = max_v - min_v;
    let quantized: Vec<usize> = if range <= 1e-12 {
        vec![0usize; vals.len()]
    } else {
        let scale = (levels - 1) as f64 / range;
        vals.iter()
            .map(|&x| (((x - min_v) * scale).round() as usize).min(levels - 1))
            .collect()
    };

    // 4 orientations: 0°, 45°, 90°, 135°.
    let offsets: [(isize, isize); 4] = [(1, 0), (1, -1), (0, 1), (1, 1)];
    let mut acc = [0.0_f64; 6];
    let mut count = 0usize;

    for (dx, dy) in offsets {
        if let Some((c, d, h, a, e, r)) = glcm_for_offset(&quantized, width, height, levels, dx, dy)
        {
            acc[0] += c;
            acc[1] += d;
            acc[2] += h;
            acc[3] += a;
            acc[4] += e;
            acc[5] += r;
            count += 1;
        }
    }

    if count == 0 {
        return GlcmFeatures {
            levels,
            contrast: 0.0,
            dissimilarity: 0.0,
            homogeneity: 1.0,
            asm: 1.0,
            energy: 1.0,
            correlation: 1.0,
        };
    }

    let k = count as f64;
    GlcmFeatures {
        levels,
        contrast: acc[0] / k,
        dissimilarity: acc[1] / k,
        homogeneity: acc[2] / k,
        asm: acc[3] / k,
        energy: acc[4] / k,
        correlation: acc[5] / k,
    }
}

// @glassbox:begin compute_cohort_qc
/// Evaluate image quality-control metrics (SNR, CNR, clipping, Laplacian sharpness)
/// across every image in the cohort.
fn compute_cohort_qc(images: &[ClinicalImage], spec: &ImagingSpec) -> (Vec<ImageQc>, StepRecord) {
    let mut step = StepBuilder::begin(
        "imaging_qc",
        "imaging",
        "Clinical image quality control",
    )
    .purpose("Screen every clinical image for acquisition noise, dynamic-range clipping, and blur before radiomics extraction.")
    .method("Estimates high-frequency noise SD via Immerkaer's 3x3 Laplacian operator, computes SNR (dB) and ROI-vs-background CNR, checks low/high intensity clipping fractions, and measures 4-neighbor Laplacian variance sharpness.")
    .implementation(Implementation::new(
        "rustclinica_imaging::compute_cohort_qc",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "min_snr_db": spec.min_snr_db,
        "max_clip_fraction": spec.max_clip_fraction,
        "min_sharpness": spec.min_sharpness,
    }))
    .input(images.len(), 1, "clinical images")
    .limitation("QC metrics operate on 2D intensity grids and do not inspect DICOM transfer syntax, orientation tags, or calibration curves.");

    let qcs: Vec<ImageQc> = images
        .iter()
        .map(|img| compute_single_qc(img, spec))
        .collect();

    let n_pass = qcs.iter().filter(|q| q.status == QcStatus::Pass).count();
    let n_warn = qcs.iter().filter(|q| q.status == QcStatus::Warn).count();
    let n_fail = qcs.iter().filter(|q| q.status == QcStatus::Fail).count();
    if n_fail > 0 {
        step.warn(format!(
            "{n_fail} of {} image(s) failed quality control; review flagged acquisitions before modelling",
            images.len()
        ));
    }
    if n_warn > 0 {
        step.warn(format!(
            "{n_warn} of {} image(s) triggered a QC warning",
            images.len()
        ));
    }
    step.artifacts(serde_json::json!({
        "n_images": images.len(),
        "n_pass": n_pass,
        "n_warn": n_warn,
        "n_fail": n_fail,
    }));
    step.output(images.len(), 8, "per-image QC summaries");
    (qcs, step.finish())
}
// @glassbox:end compute_cohort_qc

// @glassbox:begin extract_cohort_radiomics
/// Extract IBSI-inspired first-order intensity features and symmetric 4-orientation
/// GLCM texture features inside each image's ROI (or full image when no ROI is set).
fn extract_cohort_radiomics(
    images: &[ClinicalImage],
    spec: &ImagingSpec,
) -> (Vec<(FirstOrderFeatures, GlcmFeatures)>, StepRecord) {
    let mut step = StepBuilder::begin(
        "imaging_radiomics",
        "imaging",
        "Radiomics first-order and GLCM texture extraction",
    )
    .purpose("Quantify intensity distribution and spatial grey-level texture inside each image's anatomical ROI.")
    .method("Computes IBSI-inspired first-order statistics, equal-width histogram, Shannon entropy (bits), and symmetric 4-orientation (0°, 45°, 90°, 135°) GLCM contrast, dissimilarity, homogeneity, ASM, energy, and correlation.")
    .implementation(Implementation::new(
        "rustclinica_imaging::extract_cohort_radiomics",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "histogram_bins": spec.histogram_bins,
        "glcm_levels": spec.glcm_levels,
        "glcm_orientations_deg": [0, 45, 90, 135],
    }))
    .input(images.len(), 1, "clinical images")
    .limitation("Features are 2D single-slice descriptors without spatial resampling or multi-scale wavelet filtering.");

    let extracted: Vec<(FirstOrderFeatures, GlcmFeatures)> = images
        .iter()
        .map(|img| {
            let (rw, rh, vals) = extract_roi_grid(img);
            let fo = compute_first_order(&vals, spec.histogram_bins);
            let glcm = compute_glcm(&vals, rw, rh, spec.glcm_levels);
            (fo, glcm)
        })
        .collect();

    let n_with_roi = images.iter().filter(|i| i.roi.is_some()).count();
    step.artifacts(serde_json::json!({
        "n_images": images.len(),
        "n_with_roi": n_with_roi,
        "histogram_bins": spec.histogram_bins,
        "glcm_levels": spec.glcm_levels,
    }));
    step.output(images.len(), 19, "per-image first-order and GLCM radiomics");
    (extracted, step.finish())
}
// @glassbox:end extract_cohort_radiomics

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

// @glassbox:begin summarize_imaging_cohort
/// Aggregate cohort QC pass/warn/fail counts and assemble the tabular `radiomics_csv`.
fn summarize_imaging_cohort(
    images: &[ClinicalImage],
    qcs: Vec<ImageQc>,
    radiomics: Vec<(FirstOrderFeatures, GlcmFeatures)>,
) -> (ImagingResult, StepRecord) {
    let mut step = StepBuilder::begin(
        "imaging_cohort_summary",
        "imaging",
        "Cohort imaging summary and radiomics CSV export",
    )
    .purpose("Aggregate cohort QC pass rates and materialize a tabular radiomics dataset ready for statistical analysis or ML modelling.")
    .method("Counts pass/warn/fail dispositions across all images and serializes per-image QC, first-order, and GLCM features to RFC-4180 CSV.")
    .implementation(Implementation::new(
        "rustclinica_imaging::summarize_imaging_cohort",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({ "n_images": images.len() }))
    .input(images.len(), 21, "per-image QC and radiomics records");

    let mut analyses = Vec::with_capacity(images.len());
    let mut n_pass = 0usize;
    let mut n_warn = 0usize;
    let mut n_fail = 0usize;

    let mut csv = String::from(
        "image_id,modality,label,qc_status,snr_db,cnr,sharpness,mean,sd,median,iqr,skewness,kurtosis,energy,entropy,glcm_contrast,glcm_dissimilarity,glcm_homogeneity,glcm_asm,glcm_energy,glcm_correlation\n",
    );

    for ((img, qc), (fo, glcm)) in images.iter().zip(qcs).zip(radiomics) {
        match qc.status {
            QcStatus::Pass => n_pass += 1,
            QcStatus::Warn => n_warn += 1,
            QcStatus::Fail => n_fail += 1,
        }
        let label_str = img.label.as_deref().unwrap_or("");
        csv.push_str(&format!(
            "{},{},{},{},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6}\n",
            csv_escape(&img.id),
            csv_escape(&img.modality),
            csv_escape(label_str),
            qc.status.label(),
            qc.snr_db,
            qc.cnr,
            qc.sharpness,
            fo.mean,
            fo.sd,
            fo.median,
            fo.iqr,
            fo.skewness,
            fo.kurtosis,
            fo.energy,
            fo.entropy,
            glcm.contrast,
            glcm.dissimilarity,
            glcm.homogeneity,
            glcm.asm,
            glcm.energy,
            glcm.correlation,
        ));
        analyses.push(ImageAnalysis {
            id: img.id.clone(),
            modality: img.modality.clone(),
            label: img.label.clone(),
            width: img.width,
            height: img.height,
            pixel_spacing_mm: img.pixel_spacing_mm,
            roi: img.roi,
            qc,
            first_order: fo,
            glcm,
        });
    }

    let n_images = analyses.len();
    let pass_rate = if n_images > 0 {
        n_pass as f64 / n_images as f64
    } else {
        0.0
    };

    let mut warnings = Vec::new();
    if n_fail > 0 {
        warnings.push(format!(
            "{n_fail} of {n_images} images failed QC (pass rate {:.1}%)",
            pass_rate * 100.0
        ));
    }
    if n_warn > 0 {
        warnings.push(format!("{n_warn} of {n_images} images had QC warnings"));
    }
    for w in &warnings {
        step.warn(w.clone());
    }

    step.artifacts(serde_json::json!({
        "n_images": n_images,
        "n_pass": n_pass,
        "n_warn": n_warn,
        "n_fail": n_fail,
        "pass_rate": pass_rate,
        "csv_columns": 21,
    }));
    step.output(n_images, 21, "radiomics feature table (CSV)");

    let result = ImagingResult {
        n_images,
        n_pass,
        n_warn,
        n_fail,
        pass_rate,
        images: analyses,
        radiomics_csv: csv,
        warnings,
    };
    (result, step.finish())
}
// @glassbox:end summarize_imaging_cohort

/// Run quality control, IBSI-inspired radiomics extraction, and cohort summarization
/// on a slice of [`ClinicalImage`]s with GlassBox provenance steps.
pub fn analyze_images(
    images: &[ClinicalImage],
    spec: &ImagingSpec,
) -> Result<(ImagingResult, Vec<StepRecord>), String> {
    validate_inputs(images, spec)?;
    let (qcs, step_qc) = compute_cohort_qc(images, spec);
    let (radiomics, step_rad) = extract_cohort_radiomics(images, spec);
    let (result, step_sum) = summarize_imaging_cohort(images, qcs, radiomics);
    Ok((result, vec![step_qc, step_rad, step_sum]))
}

/// Render the per-image quality-control table in a publication [`TableFormat`].
pub fn render_qc(r: &ImagingResult, format: TableFormat) -> String {
    let head: Vec<String> = vec![
        "Image ID",
        "Modality",
        "Label",
        "Status",
        "SNR (dB)",
        "CNR",
        "Range",
        "Clip Low %",
        "Clip High %",
        "Sharpness",
        "Flags",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let rows: Vec<(bool, Vec<String>)> = r
        .images
        .iter()
        .map(|img| {
            let flags = if img.qc.flags.is_empty() {
                "—".to_string()
            } else {
                img.qc.flags.join("; ")
            };
            (
                false,
                vec![
                    img.id.clone(),
                    img.modality.clone(),
                    img.label.clone().unwrap_or_else(|| "—".to_string()),
                    img.qc.status.label().to_string(),
                    format!("{:.2}", img.qc.snr_db),
                    format!("{:.2}", img.qc.cnr),
                    format!("{:.3}", img.qc.dynamic_range),
                    format!("{:.1}", img.qc.clipped_low_fraction * 100.0),
                    format!("{:.1}", img.qc.clipped_high_fraction * 100.0),
                    format!("{:.5}", img.qc.sharpness),
                    flags,
                ],
            )
        })
        .collect();

    let notes = vec![format!(
        "Cohort: {} images — {} pass ({:.1}%), {} warn, {} fail.",
        r.n_images,
        r.n_pass,
        r.pass_rate * 100.0,
        r.n_warn,
        r.n_fail
    )];
    render_grid(
        &head,
        &rows,
        &notes,
        "Clinical imaging quality control",
        format,
    )
}

/// Render the per-image radiomics feature table in a publication [`TableFormat`].
pub fn render_features(r: &ImagingResult, format: TableFormat) -> String {
    let head: Vec<String> = vec![
        "Image ID",
        "Label",
        "QC",
        "Mean",
        "SD",
        "Median",
        "IQR",
        "Entropy (bits)",
        "GLCM Contrast",
        "GLCM Homog.",
        "GLCM Energy",
        "GLCM Corr.",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let rows: Vec<(bool, Vec<String>)> = r
        .images
        .iter()
        .map(|img| {
            (
                false,
                vec![
                    img.id.clone(),
                    img.label.clone().unwrap_or_else(|| "—".to_string()),
                    img.qc.status.label().to_string(),
                    format!("{:.3}", img.first_order.mean),
                    format!("{:.3}", img.first_order.sd),
                    format!("{:.3}", img.first_order.median),
                    format!("{:.3}", img.first_order.iqr),
                    format!("{:.3}", img.first_order.entropy),
                    format!("{:.3}", img.glcm.contrast),
                    format!("{:.3}", img.glcm.homogeneity),
                    format!("{:.3}", img.glcm.energy),
                    format!("{:.3}", img.glcm.correlation),
                ],
            )
        })
        .collect();

    let notes = vec![
        "First-order statistics and symmetric 4-orientation (0°, 45°, 90°, 135°) GLCM features extracted inside ROI (or full image).".to_string(),
    ];
    render_grid(
        &head,
        &rows,
        &notes,
        "Clinical imaging radiomics features",
        format,
    )
}

/// Render a Markdown summary of an [`ImagingResult`].
pub fn imaging_markdown(r: &ImagingResult) -> String {
    let mut out = format!(
        "## Cohort summary\n\n\
         - Images analyzed: {}\n\
         - QC pass: {} ({:.1}%)\n\
         - QC warn: {}\n\
         - QC fail: {}\n\n",
        r.n_images,
        r.n_pass,
        r.pass_rate * 100.0,
        r.n_warn,
        r.n_fail
    );
    if !r.warnings.is_empty() {
        out.push_str("### Warnings\n\n");
        for w in &r.warnings {
            out.push_str(&format!("- {w}\n"));
        }
        out.push('\n');
    }
    out.push_str("## Quality control\n\n");
    out.push_str(&render_qc(r, TableFormat::Markdown));
    out.push_str("\n\n## Radiomics features\n\n");
    out.push_str(&render_features(r, TableFormat::Markdown));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::imaging_sample_cohort;

    #[test]
    fn uniform_image_analytical_features() {
        let img = ClinicalImage {
            id: "UNI01".into(),
            modality: "CR".into(),
            label: Some("uniform".into()),
            width: 8,
            height: 8,
            pixel_spacing_mm: (1.0, 1.0),
            pixels: vec![0.5; 64],
            roi: None,
        };
        let spec = ImagingSpec::default();
        let (res, steps) = analyze_images(&[img], &spec).unwrap();
        assert_eq!(steps.len(), 3);
        let a = &res.images[0];
        assert!((a.first_order.mean - 0.5).abs() < 1e-12);
        assert!(a.first_order.sd.abs() < 1e-12);
        assert!(a.first_order.entropy.abs() < 1e-12);
        assert!(a.glcm.contrast.abs() < 1e-12);
        assert!(a.glcm.dissimilarity.abs() < 1e-12);
        assert!((a.glcm.homogeneity - 1.0).abs() < 1e-12);
        assert!((a.glcm.asm - 1.0).abs() < 1e-12);
        assert!((a.glcm.energy - 1.0).abs() < 1e-12);
        assert!((a.glcm.correlation - 1.0).abs() < 1e-12);
        assert_eq!(a.qc.status, QcStatus::Fail);
    }

    #[test]
    fn checkerboard_analytical_verification() {
        // 4x4 binary checkerboard: 8 zeros, 8 ones.
        let mut pixels = Vec::with_capacity(16);
        for y in 0..4 {
            for x in 0..4 {
                pixels.push(if (x + y) % 2 == 0 { 0.0 } else { 1.0 });
            }
        }
        let img = ClinicalImage {
            id: "CHK01".into(),
            modality: "CR".into(),
            label: Some("checkerboard".into()),
            width: 4,
            height: 4,
            pixel_spacing_mm: (1.0, 1.0),
            pixels,
            roi: None,
        };
        let spec = ImagingSpec {
            histogram_bins: 2,
            glcm_levels: 2,
            ..ImagingSpec::default()
        };
        let (res, _) = analyze_images(&[img], &spec).unwrap();
        let a = &res.images[0];

        // Exact first-order properties: mean = 0.5, variance = 0.25 (sd = 0.5), entropy = 1.0 bit.
        assert!((a.first_order.mean - 0.5).abs() < 1e-12);
        assert!((a.first_order.sd * a.first_order.sd - 0.25).abs() < 1e-12);
        assert!((a.first_order.entropy - 1.0).abs() < 1e-12);

        // Verify per-orientation GLCM directly:
        // 0° and 90°: every neighbor pair is (0,1)/(1,0) -> contrast = 1.0, homogeneity = 0.5.
        // 45° and 135°: every neighbor pair is (0,0)/(1,1) -> contrast = 0.0, homogeneity = 1.0.
        let quantized: Vec<usize> = (0..16).map(|i| ((i / 4) + (i % 4)) % 2).collect();
        let g0 = glcm_for_offset(&quantized, 4, 4, 2, 1, 0).unwrap();
        let g90 = glcm_for_offset(&quantized, 4, 4, 2, 0, 1).unwrap();
        let g45 = glcm_for_offset(&quantized, 4, 4, 2, 1, -1).unwrap();
        let g135 = glcm_for_offset(&quantized, 4, 4, 2, 1, 1).unwrap();
        assert!((g0.0 - 1.0).abs() < 1e-12 && (g0.2 - 0.5).abs() < 1e-12);
        assert!((g90.0 - 1.0).abs() < 1e-12 && (g90.2 - 0.5).abs() < 1e-12);
        assert!(g45.0.abs() < 1e-12 && (g45.2 - 1.0).abs() < 1e-12);
        assert!(g135.0.abs() < 1e-12 && (g135.2 - 1.0).abs() < 1e-12);

        // Direction-averaged GLCM across all 4 orientations:
        // contrast = (1 + 1 + 0 + 0) / 4 = 0.5, homogeneity = (0.5 + 0.5 + 1 + 1) / 4 = 0.75.
        assert!((a.glcm.contrast - 0.5).abs() < 1e-12);
        assert!((a.glcm.dissimilarity - 0.5).abs() < 1e-12);
        assert!((a.glcm.homogeneity - 0.75).abs() < 1e-12);
    }

    #[test]
    fn qc_flags_noisy_and_clipped_phantoms() {
        let cohort = imaging_sample_cohort(16, 42);
        let (res, _) = analyze_images(&cohort, &ImagingSpec::default()).unwrap();
        for img in &res.images {
            match img.label.as_deref() {
                Some("low_quality_noisy") => {
                    assert_ne!(
                        img.qc.status,
                        QcStatus::Pass,
                        "noisy phantom {} should be flagged by QC (snr={:.2}, clip_low={:.2}, clip_high={:.2})",
                        img.id,
                        img.qc.snr_db,
                        img.qc.clipped_low_fraction,
                        img.qc.clipped_high_fraction
                    );
                    assert!(!img.qc.flags.is_empty());
                }
                Some("normal") | Some("focal_opacity") | Some("cardiomegaly") => {
                    assert_eq!(
                        img.qc.status,
                        QcStatus::Pass,
                        "clean phantom {} ({:?}) should pass QC: flags={:?}, snr={:.2}, sharp={:.6}",
                        img.id,
                        img.label,
                        img.qc.flags,
                        img.qc.snr_db,
                        img.qc.sharpness
                    );
                }
                _ => {}
            }
        }
    }

    #[test]
    fn cohort_radiomics_csv_is_parseable_by_rustclinica_data() {
        let cohort = imaging_sample_cohort(16, 42);
        let (res, steps) = analyze_images(&cohort, &ImagingSpec::default()).unwrap();
        assert_eq!(res.n_images, 16);
        assert_eq!(res.n_pass, 12);
        assert_eq!(res.n_fail + res.n_warn, 4);

        let (ds, _) = rustclinica_data::read_csv(&res.radiomics_csv, &Default::default()).unwrap();
        assert_eq!(ds.n_rows(), 16);
        assert_eq!(ds.n_cols(), 21);
        assert!(ds.column("glcm_contrast").is_ok());
        assert!(ds.column("entropy").is_ok());
        assert!(ds.column("qc_status").is_ok());

        // Verify GlassBox source markers on all 3 steps.
        assert_eq!(steps.len(), 3);
        let ids: Vec<&str> = steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["imaging_qc", "imaging_radiomics", "imaging_cohort_summary"]
        );
        for st in &steps {
            assert_eq!(st.stage, "imaging");
            assert!(!st.implementation.is_empty());
            for imp in &st.implementation {
                assert!(
                    !imp.source.contains("not found"),
                    "GlassBox source markers missing for {}: {}",
                    imp.function,
                    imp.source
                );
            }
        }
    }
}
