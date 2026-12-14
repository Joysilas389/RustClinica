//! Deterministic synthetic clinical imaging phantoms (no real patients).
//!
//! Generates 2D chest-radiograph-like synthetic phantoms with anatomically
//! motivated structures (bilateral lung fields, central mediastinum/spine,
//! periodic rib modulation) and four phenotypes:
//!
//! - `normal`: clear lung fields with low acquisition noise.
//! - `focal_opacity`: localized parenchymal consolidation in the right lung.
//! - `cardiomegaly`: widened cardiac silhouette encroaching on the lower lung fields.
//! - `low_quality_noisy`: heavy acquisition noise and intensity clipping that trigger QC flags.

use crate::{ClinicalImage, RoiBox};
use rustclinica_core::math::{cos, exp};
use rustclinica_core::rng::Rng;

const PHANTOM_WIDTH: usize = 32;
const PHANTOM_HEIGHT: usize = 32;

const PHENOTYPES: [&str; 4] = [
    "normal",
    "focal_opacity",
    "cardiomegaly",
    "low_quality_noisy",
];

fn generate_phantom(index: usize, phenotype: &str, rng: &mut Rng) -> ClinicalImage {
    let w = PHANTOM_WIDTH;
    let h = PHANTOM_HEIGHT;
    let mut pixels = vec![0.0_f64; w * h];

    let is_cardiomegaly = phenotype == "cardiomegaly";
    let is_focal = phenotype == "focal_opacity";
    let is_noisy = phenotype == "low_quality_noisy";

    // Slight patient-to-patient anatomical variation.
    let mediastinum_half_w = if is_cardiomegaly {
        0.24 + 0.02 * rng.next_f64()
    } else {
        0.13 + 0.015 * rng.next_f64()
    };
    let heart_shift_x = if is_cardiomegaly { 0.08 } else { 0.04 };
    let heart_radius_x = if is_cardiomegaly {
        0.30 + 0.02 * rng.next_f64()
    } else {
        0.16 + 0.015 * rng.next_f64()
    };
    let heart_radius_y = if is_cardiomegaly { 0.24 } else { 0.16 };

    // Focal opacity center in right mid/lower lung (patient right = image left).
    let opacity_cx = -0.34 + 0.08 * (rng.next_f64() - 0.5);
    let opacity_cy = 0.12 + 0.12 * (rng.next_f64() - 0.5);
    let opacity_sigma = 0.14 + 0.03 * rng.next_f64();
    let opacity_amp = 0.38 + 0.06 * rng.next_f64();

    let noise_sd = if is_noisy { 0.32 } else { 0.014 };
    let exposure_bias = if is_noisy {
        if index % 2 == 0 {
            0.24
        } else {
            -0.24
        }
    } else {
        0.02 * (rng.next_f64() - 0.5)
    };

    for y in 0..h {
        let ny = (y as f64 / (h - 1) as f64) * 2.0 - 1.0; // [-1, 1], top to bottom
        for x in 0..w {
            let nx = (x as f64 / (w - 1) as f64) * 2.0 - 1.0; // [-1, 1], left to right

            // Outer soft-tissue / collimator background.
            let thorax_r2 = (nx / 0.86).powi(2) + (ny / 0.90).powi(2);
            let mut val = if thorax_r2 > 1.0 {
                0.78 - 0.08 * (thorax_r2 - 1.0).min(1.0)
            } else {
                0.24 // aerated lung parenchyma baseline
            };

            // Central spine / mediastinum column.
            let spine = exp(-((nx / mediastinum_half_w).powi(2)));
            val += 0.44 * spine;

            // Cardiac silhouette in lower central-left thorax.
            let hx = (nx - heart_shift_x) / heart_radius_x;
            let hy = (ny - 0.28) / heart_radius_y;
            let heart = exp(-(hx * hx + hy * hy) * 1.8);
            val += if is_cardiomegaly { 0.36 } else { 0.24 } * heart;

            // Diaphragm domes at the bottom.
            let diaphragm_y = 0.62 - 0.08 * cos(nx * std::f64::consts::PI * 1.4);
            if ny > diaphragm_y {
                let d = ((ny - diaphragm_y) / 0.18).min(1.0);
                val += 0.42 * d;
            }

            // Subtle periodic posterior rib modulation inside thorax.
            if thorax_r2 <= 1.0 {
                let ribs = 0.045 * (0.5 + 0.5 * cos(ny * std::f64::consts::PI * 6.0));
                val += ribs;
            }

            // Focal parenchymal opacity (consolidation) in right lung field.
            if is_focal {
                let dx = nx - opacity_cx;
                let dy = ny - opacity_cy;
                let patch = exp(-((dx * dx + dy * dy) / (2.0 * opacity_sigma * opacity_sigma)));
                val += opacity_amp * patch;
            }

            // Acquisition noise + exposure offset, clamped to [0, 1].
            val += exposure_bias + noise_sd * rng.normal();
            pixels[y * w + x] = val.clamp(0.0, 1.0);
        }
    }

    // Anatomical lung-field ROI box (excluding outer collimator borders).
    let roi = RoiBox {
        x: 4,
        y: 5,
        width: 24,
        height: 20,
    };

    ClinicalImage {
        id: format!("IMG{:03}", index + 1),
        modality: "CR".to_string(),
        label: Some(phenotype.to_string()),
        width: w,
        height: h,
        pixel_spacing_mm: (1.0, 1.0),
        pixels,
        roi: Some(roi),
    }
}

/// Generate a deterministic synthetic cohort of 32×32 chest-radiograph-like phantoms
/// across four phenotypes (`normal`, `focal_opacity`, `cardiomegaly`, `low_quality_noisy`).
pub fn imaging_sample_cohort(n_images: usize, seed: u64) -> Vec<ClinicalImage> {
    let mut rng = Rng::new(seed);
    (0..n_images)
        .map(|i| {
            let phenotype = PHENOTYPES[i % PHENOTYPES.len()];
            generate_phantom(i, phenotype, &mut rng)
        })
        .collect()
}

/// Serialize a synthetic imaging cohort (`n_images`, `seed`) as pretty-printed JSON.
pub fn imaging_sample_json(n_images: usize, seed: u64) -> String {
    serde_json::to_string_pretty(&imaging_sample_cohort(n_images, seed)).unwrap_or_default()
}
