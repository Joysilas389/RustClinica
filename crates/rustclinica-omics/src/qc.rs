//! Quality control of an omics matrix: which samples and proteins to keep, and why.
//!
//! QC runs in three passes, each on what the previous one kept:
//!
//! 1. **Samples by flags:** missing share, below-LOD share and platform QC warnings.
//! 2. **Proteins:** missing share, below-LOD share and near-zero variance.
//! 3. **Samples by distribution:** principal-component outliers (more than `pca_sd` SDs from the
//!    mean on PC1 or PC2, as in OlinkAnalyze) and median/IQR outliers (a sample's median or IQR
//!    over proteins more than `median_iqr_sd` SDs from the mean of all samples, per panel).
//!
//! Every exclusion is recorded with its reasons, and [`QcResult::apply`] keeps the rest. QC uses
//! no outcome information, so running it before splitting does not leak the outcome; it does use
//! all samples, which is the convention for assay QC and is stated in the GlassBox step.

use crate::data::{OmicsDataset, Res, Scale};
use crate::linalg::{quantile_sorted, top_eigen};
use rustclinica_core::math::ln;
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("qc.rs");
const FILE: &str = "crates/rustclinica-omics/src/qc.rs";

/// QC thresholds. Defaults follow common Olink practice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QcSpec {
    /// Exclude a sample with more than this share of values missing.
    pub sample_max_missing: f64,
    /// Exclude a sample with more than this share of observed values below LOD.
    pub sample_max_below_lod: f64,
    /// Exclude samples the platform flagged (Olink `QC_Warning`).
    pub exclude_qc_warning: bool,
    /// Exclude a protein with more than this share of values missing.
    pub protein_max_missing: f64,
    /// Exclude a protein with more than this share of observed values below LOD.
    pub protein_max_below_lod: f64,
    /// Near-zero variance: SD below this (on the log2 scale)…
    pub protein_min_sd: f64,
    /// …or the most common value makes up more than this share of observed values.
    pub protein_max_mode_share: f64,
    /// PCA outlier threshold in SDs on PC1 or PC2; `None` turns the check off.
    pub pca_sd: Option<f64>,
    /// Median/IQR outlier threshold in SDs; `None` turns the check off.
    pub median_iqr_sd: Option<f64>,
}

impl Default for QcSpec {
    fn default() -> Self {
        QcSpec {
            sample_max_missing: 0.2,
            sample_max_below_lod: 0.5,
            exclude_qc_warning: true,
            protein_max_missing: 0.2,
            protein_max_below_lod: 0.5,
            protein_min_sd: 1e-6,
            protein_max_mode_share: 0.95,
            pca_sd: Some(4.0),
            median_iqr_sd: Some(3.0),
        }
    }
}

/// QC of one sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleQc {
    pub sample_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<String>,
    pub missing_share: f64,
    pub below_lod_share: f64,
    pub qc_warning: bool,
    /// PC1 and PC2 scores (null when the sample did not reach the PCA pass).
    pub pc1: Option<f64>,
    pub pc2: Option<f64>,
    /// Median and IQR over kept proteins, by panel (`""` when there are no panels).
    pub panels: Vec<PanelStats>,
    pub reasons: Vec<String>,
    pub excluded: bool,
}

/// One sample's distribution within a panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelStats {
    pub panel: String,
    pub median: f64,
    pub iqr: f64,
    pub outlier: bool,
}

/// QC of one protein.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProteinQc {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    pub missing_share: f64,
    pub below_lod_share: f64,
    /// SD over the samples that passed the first pass (log2 scale).
    pub sd: f64,
    pub reasons: Vec<String>,
    pub excluded: bool,
}

/// The principal-component summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcaSummary {
    /// Samples and proteins that entered the PCA.
    pub n_samples: usize,
    pub n_proteins: usize,
    /// Standard deviations of PC1 and PC2 (as R `prcomp(...)$sdev`).
    pub sdev: Vec<f64>,
    /// Share of total variance explained by PC1 and PC2.
    pub variance_explained: Vec<f64>,
    pub converged: bool,
}

/// The result of [`run_qc`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QcResult {
    pub spec: QcSpec,
    pub samples: Vec<SampleQc>,
    pub proteins: Vec<ProteinQc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pca: Option<PcaSummary>,
    /// Indices into the input of the samples and proteins kept.
    pub kept_samples: Vec<usize>,
    pub kept_proteins: Vec<usize>,
    /// Exclusions by reason.
    pub summary: BTreeMap<String, usize>,
}

impl QcResult {
    /// The dataset restricted to kept samples and proteins.
    pub fn apply(&self, d: &OmicsDataset) -> OmicsDataset {
        d.subset(&self.kept_samples, &self.kept_proteins)
    }
}

fn mean_sd(x: &[f64]) -> (f64, f64) {
    let n = x.len() as f64;
    if x.is_empty() {
        return (f64::NAN, f64::NAN);
    }
    let m = x.iter().sum::<f64>() / n;
    if x.len() < 2 {
        return (m, 0.0);
    }
    let v = x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (n - 1.0);
    (m, v.sqrt())
}

/// Values on the log2 scale (raw values are transformed for QC only).
fn log2_value(d: &OmicsDataset, i: usize, j: usize) -> Option<f64> {
    let v = d.get(i, j)?;
    Some(match d.scale {
        Scale::Log2 => v,
        Scale::Raw => ln(v) / std::f64::consts::LN_2,
    })
}

/// Scores of the first two principal components of the samples × proteins matrix, after mean
/// imputation of missing values and scaling each protein to unit variance (as R
/// `prcomp(x, center = TRUE, scale. = TRUE)` on the mean-imputed matrix).
// @glassbox:begin pca_scores
pub fn pca_scores(
    d: &OmicsDataset,
    samples: &[usize],
    proteins: &[usize],
) -> Option<(Vec<[f64; 2]>, PcaSummary)> {
    let (n, p) = (samples.len(), proteins.len());
    if n < 3 || p < 2 {
        return None;
    }
    // Standardised, mean-imputed matrix, column by column.
    let mut z = vec![0.0; n * p];
    let mut used = 0;
    for &j in proteins {
        let col: Vec<Option<f64>> = samples.iter().map(|&i| log2_value(d, i, j)).collect();
        let obs: Vec<f64> = col.iter().flatten().copied().collect();
        if obs.is_empty() {
            continue;
        }
        let m = obs.iter().sum::<f64>() / obs.len() as f64;
        // SD of the imputed column (the imputed values sit at the mean).
        let ss: f64 = obs.iter().map(|v| (v - m).powi(2)).sum();
        let sd = (ss / (n - 1) as f64).sqrt();
        if sd <= 0.0 || !sd.is_finite() {
            continue;
        }
        for (r, v) in col.iter().enumerate() {
            z[r * p + used] = v.map_or(0.0, |v| (v - m) / sd);
        }
        used += 1;
    }
    if used < 2 {
        return None;
    }
    // Gram matrix G = Z Zᵀ (samples × samples).
    let mut g = vec![0.0; n * n];
    for a in 0..n {
        let ra = &z[a * p..a * p + used];
        for b in a..n {
            let rb = &z[b * p..b * p + used];
            let s: f64 = ra.iter().zip(rb).map(|(x, y)| x * y).sum();
            g[a * n + b] = s;
            g[b * n + a] = s;
        }
    }
    let total: f64 = (0..n).map(|i| g[i * n + i]).sum();
    let eig = top_eigen(&g, n, 2);
    let k = eig.values.len().min(2);
    let mut scores = vec![[0.0; 2]; n];
    for c in 0..k {
        let s = eig.values[c].max(0.0).sqrt();
        for (r, sc) in scores.iter_mut().enumerate() {
            sc[c] = eig.vectors[c][r] * s;
        }
    }
    let summary = PcaSummary {
        n_samples: n,
        n_proteins: used,
        sdev: eig.values[..k]
            .iter()
            .map(|l| (l.max(0.0) / (n - 1) as f64).sqrt())
            .collect(),
        variance_explained: eig.values[..k]
            .iter()
            .map(|l| if total > 0.0 { l / total } else { 0.0 })
            .collect(),
        converged: eig.converged,
    };
    Some((scores, summary))
}
// @glassbox:end pca_scores

// @glassbox:begin run_qc
/// Run sample and protein QC. Returns what to keep, every exclusion with its reasons, PCA
/// scores and per-panel medians and IQRs for plots, and a GlassBox step.
pub fn run_qc(d: &OmicsDataset, spec: &QcSpec) -> Res<(QcResult, StepRecord)> {
    d.validate()?;
    let mut step = StepBuilder::begin("omics_qc", "omics", "Sample and protein quality control")
        .purpose("Find samples and proteins whose measurements are unreliable before any analysis, and record why each was excluded.")
        .method("Pass 1 excludes samples by missing share, below-LOD share and platform QC warnings. Pass 2 excludes proteins, over the samples kept, by missing share, below-LOD share and near-zero variance. Pass 3 excludes samples more than pca_sd SDs from the mean on PC1 or PC2 (PCA of the mean-imputed, scaled matrix) or whose per-panel median or IQR is more than median_iqr_sd SDs from the mean over samples.")
        .implementation(Implementation::new("rustclinica_omics::qc::run_qc", FILE, SOURCE))
        .implementation(Implementation::new("rustclinica_omics::qc::pca_scores", FILE, SOURCE))
        .implementation(Implementation::new("rustclinica_omics::linalg::top_eigen", "crates/rustclinica-omics/src/linalg.rs", crate::linalg::SOURCE))
        .parameters(serde_json::to_value(spec).unwrap_or_default())
        .input(d.n_samples(), d.n_features(), "samples × proteins")
        .limitation("QC uses all samples (no outcome information), the usual convention for assay QC. Distribution-based outliers depend on the other samples in the batch; review excluded samples rather than treating the thresholds as absolute.")
        .limitation("Raw-scale values are log2-transformed for QC only; the data are not changed.");
    let (n, p) = (d.n_samples(), d.n_features());
    let mut samples: Vec<SampleQc> = d
        .samples
        .iter()
        .map(|s| SampleQc {
            sample_id: s.sample_id.clone(),
            plate: s.plate.clone(),
            missing_share: 0.0,
            below_lod_share: 0.0,
            qc_warning: false,
            pc1: None,
            pc2: None,
            panels: vec![],
            reasons: vec![],
            excluded: false,
        })
        .collect();

    // Pass 1: samples by flags.
    for (i, s) in samples.iter_mut().enumerate() {
        let row = i * p..(i + 1) * p;
        let missing = d.values[row.clone()].iter().filter(|v| v.is_none()).count();
        let observed = p - missing;
        let below = (0..p)
            .filter(|&j| d.values[i * p + j].is_some() && d.below_lod[i * p + j])
            .count();
        s.missing_share = missing as f64 / p.max(1) as f64;
        s.below_lod_share = if observed > 0 {
            below as f64 / observed as f64
        } else {
            0.0
        };
        s.qc_warning = d.qc_warning[row].iter().any(|w| *w);
        if s.missing_share > spec.sample_max_missing {
            s.reasons.push(format!(
                "{:.1}% of values missing (limit {:.1}%)",
                100.0 * s.missing_share,
                100.0 * spec.sample_max_missing
            ));
        }
        if s.below_lod_share > spec.sample_max_below_lod {
            s.reasons.push(format!(
                "{:.1}% of values below LOD (limit {:.1}%)",
                100.0 * s.below_lod_share,
                100.0 * spec.sample_max_below_lod
            ));
        }
        if spec.exclude_qc_warning && s.qc_warning {
            s.reasons.push("platform QC warning".into());
        }
        s.excluded = !s.reasons.is_empty();
    }
    let pass1: Vec<usize> = (0..n).filter(|&i| !samples[i].excluded).collect();

    // Pass 2: proteins over the samples kept.
    let mut proteins = Vec::with_capacity(p);
    for (j, f) in d.features.iter().enumerate() {
        let vals: Vec<f64> = pass1.iter().filter_map(|&i| log2_value(d, i, j)).collect();
        let missing = pass1.len() - vals.len();
        let below = pass1
            .iter()
            .filter(|&&i| d.values[i * p + j].is_some() && d.below_lod[i * p + j])
            .count();
        let missing_share = missing as f64 / pass1.len().max(1) as f64;
        let below_lod_share = if vals.is_empty() {
            0.0
        } else {
            below as f64 / vals.len() as f64
        };
        let (_, sd) = mean_sd(&vals);
        let mut reasons = vec![];
        if missing_share > spec.protein_max_missing {
            reasons.push(format!(
                "{:.1}% of values missing (limit {:.1}%)",
                100.0 * missing_share,
                100.0 * spec.protein_max_missing
            ));
        }
        if below_lod_share > spec.protein_max_below_lod {
            reasons.push(format!(
                "{:.1}% of values below LOD (limit {:.1}%)",
                100.0 * below_lod_share,
                100.0 * spec.protein_max_below_lod
            ));
        }
        let mut sorted = vals.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mut mode_run = 0usize;
        let mut run = 0usize;
        for k in 0..sorted.len() {
            run = if k > 0 && sorted[k] == sorted[k - 1] {
                run + 1
            } else {
                1
            };
            mode_run = mode_run.max(run);
        }
        let mode_share = if sorted.is_empty() {
            1.0
        } else {
            mode_run as f64 / sorted.len() as f64
        };
        if vals.len() < 2
            || sd.is_nan()
            || sd < spec.protein_min_sd
            || mode_share > spec.protein_max_mode_share
        {
            reasons.push(format!(
                "near-zero variance (SD {:.2e}, most common value {:.0}% of values)",
                if sd.is_finite() { sd } else { 0.0 },
                100.0 * mode_share
            ));
        }
        proteins.push(ProteinQc {
            id: f.id.clone(),
            panel: f.panel.clone(),
            missing_share,
            below_lod_share,
            sd: if sd.is_finite() { sd } else { 0.0 },
            excluded: !reasons.is_empty(),
            reasons,
        });
    }
    let kept_proteins: Vec<usize> = (0..p).filter(|&j| !proteins[j].excluded).collect();

    // Pass 3: distribution outliers among pass-1 samples, over kept proteins.
    let mut pca = None;
    if let Some((scores, summary)) = pca_scores(d, &pass1, &kept_proteins) {
        for (r, &i) in pass1.iter().enumerate() {
            samples[i].pc1 = Some(scores[r][0]);
            samples[i].pc2 = Some(scores[r][1]);
        }
        if !summary.converged {
            step.warn("the principal-component iteration did not fully converge; PCA outlier flags may be imprecise");
        }
        if let Some(k) = spec.pca_sd {
            for c in 0..summary.sdev.len() {
                let col: Vec<f64> = scores.iter().map(|s| s[c]).collect();
                let (m, sd) = mean_sd(&col);
                if sd <= 0.0 {
                    continue;
                }
                for (r, &i) in pass1.iter().enumerate() {
                    let dev = (col[r] - m) / sd;
                    if dev.abs() > k {
                        samples[i].reasons.push(format!(
                            "PCA outlier: PC{} {:+.1} SD from the mean (limit {k})",
                            c + 1,
                            dev
                        ));
                    }
                }
            }
        }
        pca = Some(summary);
    } else {
        step.warn("too few samples or proteins for PCA (needs 3 and 2); PCA outlier check skipped");
    }
    // Median and IQR by panel.
    let mut panels: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &j in &kept_proteins {
        panels
            .entry(d.features[j].panel.clone().unwrap_or_default())
            .or_default()
            .push(j);
    }
    for (panel, cols) in &panels {
        let mut stats = Vec::with_capacity(pass1.len());
        for &i in &pass1 {
            let mut v: Vec<f64> = cols.iter().filter_map(|&j| log2_value(d, i, j)).collect();
            v.sort_by(|a, b| a.total_cmp(b));
            stats.push((
                quantile_sorted(&v, 0.5),
                quantile_sorted(&v, 0.75) - quantile_sorted(&v, 0.25),
            ));
        }
        let meds: Vec<f64> = stats
            .iter()
            .map(|s| s.0)
            .filter(|v| v.is_finite())
            .collect();
        let iqrs: Vec<f64> = stats
            .iter()
            .map(|s| s.1)
            .filter(|v| v.is_finite())
            .collect();
        let (mm, ms) = mean_sd(&meds);
        let (im, is) = mean_sd(&iqrs);
        for (r, &i) in pass1.iter().enumerate() {
            let (med, iqr) = stats[r];
            let mut outlier = false;
            if let Some(k) = spec.median_iqr_sd {
                let label = if panel.is_empty() {
                    String::new()
                } else {
                    format!(" in {panel}")
                };
                if ms > 0.0 && ((med - mm) / ms).abs() > k {
                    outlier = true;
                    samples[i].reasons.push(format!(
                        "median outlier{label}: {:+.1} SD from the mean (limit {k})",
                        (med - mm) / ms
                    ));
                }
                if is > 0.0 && ((iqr - im) / is).abs() > k {
                    outlier = true;
                    samples[i].reasons.push(format!(
                        "IQR outlier{label}: {:+.1} SD from the mean (limit {k})",
                        (iqr - im) / is
                    ));
                }
            }
            samples[i].panels.push(PanelStats {
                panel: panel.clone(),
                median: med,
                iqr,
                outlier,
            });
        }
    }
    for s in &mut samples {
        s.excluded = !s.reasons.is_empty();
    }
    let kept_samples: Vec<usize> = (0..n).filter(|&i| !samples[i].excluded).collect();

    // Record.
    let mut summary: BTreeMap<String, usize> = BTreeMap::new();
    let kind = |r: &str| -> String {
        let r = r.split(':').next().unwrap_or(r);
        if r.contains("missing") {
            "missing".into()
        } else if r.contains("below LOD") {
            "below_lod".into()
        } else if r.contains("QC warning") {
            "qc_warning".into()
        } else if r.starts_with("PCA") {
            "pca_outlier".into()
        } else if r.starts_with("median") || r.starts_with("IQR") {
            "median_iqr_outlier".into()
        } else {
            "near_zero_variance".into()
        }
    };
    for (i, s) in samples.iter().enumerate().filter(|(_, s)| s.excluded) {
        step.exclude(
            i + 1,
            format!("sample {}: {}", s.sample_id, s.reasons.join("; ")),
        );
        let mut kinds: Vec<String> = s.reasons.iter().map(|r| kind(r)).collect();
        kinds.dedup();
        for k in kinds {
            *summary.entry(format!("samples_{k}")).or_default() += 1;
        }
    }
    for pr in proteins.iter().filter(|p| p.excluded) {
        let mut kinds: Vec<String> = pr.reasons.iter().map(|r| kind(r)).collect();
        kinds.dedup();
        for k in kinds {
            *summary.entry(format!("proteins_{k}")).or_default() += 1;
        }
    }
    let excluded_proteins: Vec<serde_json::Value> = proteins
        .iter()
        .filter(|p| p.excluded)
        .map(|p| serde_json::json!({"id": p.id, "reasons": p.reasons}))
        .collect();
    if kept_samples.len() < n / 2 {
        step.warn(format!(
            "QC excluded {} of {n} samples; check the thresholds and the export",
            n - kept_samples.len()
        ));
    }
    step.artifacts(serde_json::json!({
        "samples_in": n,
        "samples_kept": kept_samples.len(),
        "proteins_in": p,
        "proteins_kept": kept_proteins.len(),
        "exclusions_by_reason": summary,
        "excluded_proteins": excluded_proteins,
        "pca": pca,
    }));
    step.output(
        kept_samples.len(),
        kept_proteins.len(),
        "samples × proteins kept",
    );
    Ok((
        QcResult {
            spec: spec.clone(),
            samples,
            proteins,
            pca,
            kept_samples,
            kept_proteins,
            summary,
        },
        step.finish(),
    ))
}
// @glassbox:end run_qc

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{synthetic_cohort, SyntheticSpec};

    #[test]
    fn flags_the_planted_bad_samples_and_low_detection_proteins() {
        let c = synthetic_cohort(&SyntheticSpec {
            participants: 300,
            proteins: 200,
            ..Default::default()
        });
        let (qc, step) = run_qc(&c.omics, &QcSpec::default()).unwrap();
        for b in &c.truth.bad_samples {
            let s = qc
                .samples
                .iter()
                .find(|s| s.sample_id == b.sample_id)
                .unwrap();
            assert!(s.excluded, "{} ({}) kept: {:?}", b.sample_id, b.kind, s);
        }
        // Few false exclusions among good samples.
        let false_pos = qc
            .samples
            .iter()
            .filter(|s| s.excluded)
            .filter(|s| {
                !c.truth
                    .bad_samples
                    .iter()
                    .any(|b| b.sample_id == s.sample_id)
            })
            .count();
        assert!(false_pos <= 3, "{false_pos} good samples excluded");
        // High-LOD proteins with most values below LOD are excluded; ordinary ones are kept.
        let excluded: Vec<&str> = qc
            .proteins
            .iter()
            .filter(|p| p.excluded)
            .map(|p| p.id.as_str())
            .collect();
        assert!(excluded
            .iter()
            .all(|id| c.truth.low_detection.iter().any(|l| l == id)));
        assert!(!excluded.is_empty());
        assert_eq!(step.excluded_rows.len(), 300 - qc.kept_samples.len());
        let kept = qc.apply(&c.omics);
        assert_eq!(kept.n_samples(), qc.kept_samples.len());
        assert_eq!(kept.n_features(), qc.kept_proteins.len());
        assert!(qc.pca.as_ref().unwrap().converged);
    }

    #[test]
    fn zero_variance_and_missing_proteins_are_excluded() {
        let mut c = synthetic_cohort(&SyntheticSpec {
            participants: 50,
            proteins: 10,
            bad_per_kind: 0,
            ..Default::default()
        });
        let p = c.omics.n_features();
        for i in 0..c.omics.n_samples() {
            c.omics.values[i * p] = Some(5.0);
            c.omics.below_lod[i * p] = false;
            if i % 2 == 0 {
                c.omics.values[i * p + 1] = None;
            }
        }
        let (qc, _) = run_qc(&c.omics, &QcSpec::default()).unwrap();
        assert!(qc.proteins[0].reasons[0].contains("near-zero variance"));
        assert!(qc.proteins[1].reasons[0].contains("missing"));
        assert_eq!(qc.summary["proteins_near_zero_variance"], 1);
    }
}
