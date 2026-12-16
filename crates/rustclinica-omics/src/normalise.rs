//! Normalisation as fitted transformers: log2, values below the limit of detection, plate
//! median centring and imputation.
//!
//! Everything that learns from data is fitted on training samples only
//! ([`fit_normaliser`] takes the rows to learn from) and then applied, unchanged, to any data
//! with the same proteins ([`NormaliseParams::apply`]). Inside cross-validation the fit happens
//! in each training fold, so the held-out samples never influence their own normalisation.
//!
//! Stages, in order: log2 (raw-scale data only) → below-LOD handling → plate median centring →
//! imputation. Batch correction by ComBat is not included: the default is to keep plate as a
//! covariate in association models; ComBat is planned once validated against `sva::ComBat`.

use crate::data::{OmicsDataset, Res, Scale};
use crate::linalg::quantile_sorted;
use rustclinica_core::math::ln;
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("normalise.rs");
const FILE: &str = "crates/rustclinica-omics/src/normalise.rs";

/// What to do with values below the limit of detection.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "method")]
pub enum LodHandling {
    /// Keep the measured value (Olink's recommendation for NPX).
    Keep,
    /// Replace it with the LOD.
    Lod,
    /// Replace it with LOD/√2 on the linear scale, which is LOD − 0.5 on the log2 scale.
    LodOverSqrt2,
    /// Exclude proteins with more than `max_share` of training values below LOD; keep the rest.
    ExcludeAbove { max_share: f64 },
}

/// How to fill missing values.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "method")]
pub enum Imputation {
    /// Leave missing values missing (analyses then use complete cases).
    None,
    /// Half the protein's training minimum on the linear scale (minimum − 1 on the log2 scale).
    HalfMin,
    /// Mean of the `k` nearest training samples that measured the protein, by nan-Euclidean
    /// distance over proteins both samples measured (as scikit-learn `KNNImputer`).
    Knn { k: usize },
}

/// A plate in new data that the training data did not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnseenPlate {
    /// Centre the plate on its own medians (uses no outcome; a warning is recorded).
    CentreOnItself,
    /// Stop with an error.
    Error,
}

/// The normalisation to fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NormaliseSpec {
    /// Subtract each protein's plate median and add back its overall median.
    pub plate_centring: bool,
    pub lod: LodHandling,
    pub imputation: Imputation,
    pub unseen_plate: UnseenPlate,
}

impl Default for NormaliseSpec {
    /// No plate centring (plate is a covariate instead), keep below-LOD values, no imputation.
    fn default() -> Self {
        NormaliseSpec {
            plate_centring: false,
            lod: LodHandling::Keep,
            imputation: Imputation::None,
            unseen_plate: UnseenPlate::CentreOnItself,
        }
    }
}

/// A fitted normalisation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormaliseParams {
    pub spec: NormaliseSpec,
    /// Protein IDs the parameters were fitted on, in order.
    pub features: Vec<String>,
    /// The input was raw and is log2-transformed first.
    pub log2: bool,
    /// Proteins removed by `ExcludeAbove`.
    pub excluded: Vec<String>,
    /// Per kept protein: median by plate and overall median of the training samples.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plate_medians: Vec<BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overall_medians: Vec<f64>,
    /// Per kept protein: the half-minimum fill value (log2 scale).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub half_min: Vec<f64>,
    /// Training matrix (kept proteins, after centring) that kNN draws neighbours from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knn_reference: Option<KnnReference>,
    pub n_train: usize,
}

/// The donor samples for kNN imputation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnnReference {
    pub n: usize,
    pub p: usize,
    pub values: Vec<Option<f64>>,
}

const LN2: f64 = std::f64::consts::LN_2;

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    quantile_sorted(v, 0.5)
}

fn plate_of(d: &OmicsDataset, i: usize) -> String {
    d.samples[i].plate.clone().unwrap_or_default()
}

/// Stage 1: log2 of raw data (LODs too).
fn to_log2(d: &OmicsDataset) -> OmicsDataset {
    if d.scale == Scale::Log2 {
        return d.clone();
    }
    let mut o = d.clone();
    o.scale = Scale::Log2;
    for v in o.values.iter_mut().flatten() {
        *v = ln(*v) / LN2;
    }
    for f in &mut o.features {
        for l in f.lod_by_plate.values_mut() {
            *l = if *l > 0.0 {
                ln(*l) / LN2
            } else {
                f64::NEG_INFINITY
            };
        }
    }
    o
}

fn lod_for(d: &OmicsDataset, i: usize, j: usize) -> Option<f64> {
    let f = &d.features[j];
    f.lod_by_plate
        .get(&plate_of(d, i))
        .or_else(|| f.lod_by_plate.get(""))
        .copied()
}

/// Stage 2: replace below-LOD values (not fitted, except which proteins `ExcludeAbove` drops).
fn replace_lod(d: &mut OmicsDataset, how: LodHandling) -> usize {
    let shift = match how {
        LodHandling::Lod => 0.0,
        LodHandling::LodOverSqrt2 => -0.5,
        _ => return 0,
    };
    let p = d.n_features();
    let mut changed = 0;
    for i in 0..d.n_samples() {
        for j in 0..p {
            let idx = i * p + j;
            if d.values[idx].is_some() && d.below_lod[idx] {
                if let Some(l) = lod_for(d, i, j) {
                    d.values[idx] = Some(l + shift);
                    changed += 1;
                }
            }
        }
    }
    changed
}

/// Stage 3: plate centring with fitted medians.
fn centre(
    d: &mut OmicsDataset,
    plate_medians: &[BTreeMap<String, f64>],
    overall: &[f64],
    unseen: UnseenPlate,
    step: Option<&mut StepBuilder>,
) -> Res<()> {
    let (n, p) = (d.n_samples(), d.n_features());
    // Plates of this data that the fit did not see: centre on their own medians.
    let mut own: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut unseen_plates = vec![];
    for i in 0..n {
        let pl = plate_of(d, i);
        if p > 0 && !plate_medians[0].contains_key(&pl) && !own.contains_key(&pl) {
            if unseen == UnseenPlate::Error {
                return Err(format!(
                    "plate {pl:?} was not in the training data; set unseen_plate to centre_on_itself to centre it on its own medians"
                ));
            }
            let rows: Vec<usize> = (0..n).filter(|&r| plate_of(d, r) == pl).collect();
            let meds = (0..p)
                .map(|j| {
                    let mut v: Vec<f64> = rows.iter().filter_map(|&r| d.get(r, j)).collect();
                    if v.is_empty() {
                        overall[j]
                    } else {
                        median(&mut v)
                    }
                })
                .collect();
            own.insert(pl.clone(), meds);
            unseen_plates.push(pl);
        }
    }
    if let Some(step) = step {
        if !unseen_plates.is_empty() {
            step.warn(format!(
                "plate(s) {} were not in the training data and were centred on their own medians",
                unseen_plates.join(", ")
            ));
        }
    }
    for i in 0..n {
        let pl = plate_of(d, i);
        for j in 0..p {
            let m = plate_medians[j]
                .get(&pl)
                .copied()
                .unwrap_or_else(|| own[&pl][j]);
            if let Some(v) = d.values[i * p + j].as_mut() {
                *v += overall[j] - m;
            }
        }
    }
    for (j, f) in d.features.iter_mut().enumerate() {
        for (pl, l) in f.lod_by_plate.iter_mut() {
            let m = plate_medians[j]
                .get(pl)
                .copied()
                .or_else(|| own.get(pl).map(|v| v[j]));
            if let Some(m) = m {
                *l += overall[j] - m;
            }
        }
    }
    Ok(())
}

/// nan-Euclidean distance as scikit-learn: sqrt(p / present × Σ over co-present (x − y)²).
fn nan_euclidean(a: &[Option<f64>], b: &[Option<f64>]) -> Option<f64> {
    let mut ss = 0.0;
    let mut present = 0usize;
    for (x, y) in a.iter().zip(b) {
        if let (Some(x), Some(y)) = (x, y) {
            ss += (x - y) * (x - y);
            present += 1;
        }
    }
    (present > 0).then(|| (a.len() as f64 / present as f64 * ss).sqrt())
}

/// Stage 4: imputation with fitted values.
fn impute(d: &mut OmicsDataset, params: &NormaliseParams) -> usize {
    let (n, p) = (d.n_samples(), d.n_features());
    let mut filled = 0;
    match params.spec.imputation {
        Imputation::None => {}
        Imputation::HalfMin => {
            for i in 0..n {
                for j in 0..p {
                    if d.values[i * p + j].is_none() && params.half_min[j].is_finite() {
                        d.values[i * p + j] = Some(params.half_min[j]);
                        filled += 1;
                    }
                }
            }
        }
        Imputation::Knn { k } => {
            let r = params.knn_reference.as_ref().expect("fitted with kNN");
            let original = d.values.clone();
            // Column means of the reference, for proteins with no donor.
            let means: Vec<f64> = (0..p)
                .map(|j| {
                    let v: Vec<f64> = (0..r.n).filter_map(|t| r.values[t * p + j]).collect();
                    v.iter().sum::<f64>() / v.len().max(1) as f64
                })
                .collect();
            for i in 0..n {
                let row = &original[i * p..(i + 1) * p];
                if row.iter().all(|v| v.is_some()) {
                    continue;
                }
                let dist: Vec<Option<f64>> = (0..r.n)
                    .map(|t| nan_euclidean(row, &r.values[t * p..(t + 1) * p]))
                    .collect();
                for j in 0..p {
                    if row[j].is_some() {
                        continue;
                    }
                    let mut donors: Vec<(f64, usize)> = (0..r.n)
                        .filter(|&t| r.values[t * p + j].is_some())
                        .filter_map(|t| dist[t].map(|dd| (dd, t)))
                        .collect();
                    donors.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                    donors.truncate(k.max(1));
                    let v = if donors.is_empty() {
                        means[j]
                    } else {
                        donors
                            .iter()
                            .map(|&(_, t)| r.values[t * p + j].unwrap_or(0.0))
                            .sum::<f64>()
                            / donors.len() as f64
                    };
                    if v.is_finite() {
                        d.values[i * p + j] = Some(v);
                        filled += 1;
                    }
                }
            }
        }
    }
    filled
}

fn kept_indices(d: &OmicsDataset, excluded: &[String]) -> Vec<usize> {
    (0..d.n_features())
        .filter(|&j| !excluded.contains(&d.features[j].id))
        .collect()
}

// @glassbox:begin fit_normaliser
/// Fit the normalisation on the samples `rows` of `d` (training samples only).
pub fn fit_normaliser(
    d: &OmicsDataset,
    rows: &[usize],
    spec: &NormaliseSpec,
) -> Res<NormaliseParams> {
    d.validate()?;
    if rows.is_empty() {
        return Err("no training samples to fit the normalisation on".into());
    }
    let all: Vec<usize> = (0..d.n_features()).collect();
    let mut t = to_log2(&d.subset(rows, &all));
    let excluded: Vec<String> = match spec.lod {
        LodHandling::ExcludeAbove { max_share } => (0..t.n_features())
            .filter(|&j| {
                let obs: Vec<usize> = (0..t.n_samples())
                    .filter(|&i| t.get(i, j).is_some())
                    .collect();
                let below = obs
                    .iter()
                    .filter(|&&i| t.below_lod[i * t.n_features() + j])
                    .count();
                !obs.is_empty() && below as f64 / obs.len() as f64 > max_share
            })
            .map(|j| t.features[j].id.clone())
            .collect(),
        _ => vec![],
    };
    let keep = kept_indices(&t, &excluded);
    let samples: Vec<usize> = (0..t.n_samples()).collect();
    t = t.subset(&samples, &keep);
    replace_lod(&mut t, spec.lod);
    let p = t.n_features();
    let mut params = NormaliseParams {
        spec: spec.clone(),
        features: d.features.iter().map(|f| f.id.clone()).collect(),
        log2: d.scale == Scale::Raw,
        excluded,
        plate_medians: vec![],
        overall_medians: vec![],
        half_min: vec![],
        knn_reference: None,
        n_train: rows.len(),
    };
    if spec.plate_centring {
        for j in 0..p {
            let mut by: BTreeMap<String, Vec<f64>> = BTreeMap::new();
            let mut all = vec![];
            for i in 0..t.n_samples() {
                if let Some(v) = t.get(i, j) {
                    by.entry(plate_of(&t, i)).or_default().push(v);
                    all.push(v);
                }
            }
            let overall = if all.is_empty() {
                0.0
            } else {
                median(&mut all)
            };
            // Every training plate gets a median, even where this protein is all missing.
            let mut meds = BTreeMap::new();
            for i in 0..t.n_samples() {
                meds.entry(plate_of(&t, i)).or_insert(overall);
            }
            for (pl, mut v) in by {
                meds.insert(pl, median(&mut v));
            }
            params.plate_medians.push(meds);
            params.overall_medians.push(overall);
        }
        centre(
            &mut t,
            &params.plate_medians,
            &params.overall_medians,
            UnseenPlate::Error,
            None,
        )?;
    }
    match spec.imputation {
        Imputation::None => {}
        Imputation::HalfMin => {
            params.half_min = (0..p)
                .map(|j| {
                    (0..t.n_samples())
                        .filter_map(|i| t.get(i, j))
                        .fold(f64::INFINITY, f64::min)
                        - 1.0
                })
                .collect();
        }
        Imputation::Knn { k } => {
            if k == 0 {
                return Err("kNN imputation needs k of at least 1".into());
            }
            params.knn_reference = Some(KnnReference {
                n: t.n_samples(),
                p,
                values: t.values.clone(),
            });
        }
    }
    Ok(params)
}
// @glassbox:end fit_normaliser

impl NormaliseParams {
    // @glassbox:begin apply_normaliser
    /// Apply the fitted normalisation to `d` (training or new samples with the same proteins).
    pub fn apply(&self, d: &OmicsDataset) -> Res<(OmicsDataset, StepRecord)> {
        let mut step = StepBuilder::begin("omics_normalise", "omics", "Normalise protein values")
            .purpose("Put protein values on a comparable scale and handle values below LOD, plate effects and missing values, with parameters learnt from training samples only.")
            .method("In order: log2 of raw values; below-LOD values kept, set to LOD, or set to LOD − 0.5 (LOD/√2 on the linear scale), or proteins mostly below LOD excluded; each protein's training plate median subtracted and its training overall median added back; missing values left, filled with training minimum − 1 (half-minimum on the linear scale), or filled with the mean of the k nearest training samples (nan-Euclidean distance).")
            .implementation(Implementation::new("rustclinica_omics::normalise::fit_normaliser", FILE, SOURCE))
            .implementation(Implementation::new("rustclinica_omics::normalise::NormaliseParams::apply", FILE, SOURCE))
            .parameters(serde_json::to_value(&self.spec).unwrap_or_default())
            .input(d.n_samples(), d.n_features(), "samples × proteins")
            .limitation("Plate median centring assumes plates hold comparable samples; if cases and controls are unevenly spread across plates, centring removes part of the true difference. Keep plate as a covariate instead, or randomise plate assignment.")
            .limitation("Imputed values are estimates; tests on imputed data understate uncertainty.");
        let ids: Vec<&str> = d.features.iter().map(|f| f.id.as_str()).collect();
        if ids != self.features.iter().map(|s| s.as_str()).collect::<Vec<_>>() {
            return Err(
                "the data's proteins differ from those the normalisation was fitted on".into(),
            );
        }
        d.validate()?;
        let mut o = to_log2(d);
        let keep = kept_indices(&o, &self.excluded);
        let samples: Vec<usize> = (0..o.n_samples()).collect();
        o = o.subset(&samples, &keep);
        let replaced = replace_lod(&mut o, self.spec.lod);
        if self.spec.plate_centring {
            centre(
                &mut o,
                &self.plate_medians,
                &self.overall_medians,
                self.spec.unseen_plate,
                Some(&mut step),
            )?;
        }
        let imputed = impute(&mut o, self);
        let still_missing = o.values.iter().filter(|v| v.is_none()).count();
        let adjustments: BTreeMap<String, f64> = if self.spec.plate_centring {
            let plates: Vec<String> = self
                .plate_medians
                .first()
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            plates
                .into_iter()
                .map(|pl| {
                    let mut shift: Vec<f64> = self
                        .plate_medians
                        .iter()
                        .zip(&self.overall_medians)
                        .map(|(m, o)| o - m[&pl])
                        .collect();
                    (pl, median(&mut shift))
                })
                .collect()
        } else {
            BTreeMap::new()
        };
        step.artifacts(serde_json::json!({
            "log2_transformed": self.log2,
            "proteins_excluded_below_lod": self.excluded,
            "values_replaced_below_lod": replaced,
            "median_plate_adjustment": adjustments,
            "values_imputed": imputed,
            "values_still_missing": still_missing,
            "fitted_on_samples": self.n_train,
        }));
        if !self.excluded.is_empty() {
            step.warn(format!(
                "{} protein(s) excluded: more than the allowed share of training values below LOD",
                self.excluded.len()
            ));
        }
        step.output(
            o.n_samples(),
            o.n_features(),
            "normalised samples × proteins (log2)",
        );
        Ok((o, step.finish()))
    }
    // @glassbox:end apply_normaliser
}

/// Fit on every sample and apply: for descriptive analysis and association testing, where no
/// held-out samples exist. Prediction must fit inside each training fold instead.
pub fn normalise(
    d: &OmicsDataset,
    spec: &NormaliseSpec,
) -> Res<(OmicsDataset, NormaliseParams, StepRecord)> {
    let rows: Vec<usize> = (0..d.n_samples()).collect();
    let params = fit_normaliser(d, &rows, spec)?;
    let (o, step) = params.apply(d)?;
    Ok((o, params, step))
}

/// How much of the variation is plate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlateDiagnostics {
    pub plates: Vec<PlateSummary>,
    /// Per protein, the share of variance explained by plate (R² of a one-way model).
    pub r_squared: Vec<f64>,
    pub median_r_squared: f64,
    /// Proteins where plate explains more than 10% of the variance.
    pub proteins_over_10_percent: usize,
}

/// One plate's distribution of values (log2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlateSummary {
    pub plate: String,
    pub n_samples: usize,
    pub median: f64,
    pub iqr: f64,
}

// @glassbox:begin plate_diagnostics
/// Summarise plate effects: each plate's median and IQR over all values, and per protein the
/// R² of a one-way model of the protein on plate (complete cases).
pub fn plate_diagnostics(d: &OmicsDataset) -> PlateDiagnostics {
    let d = to_log2(d);
    let (n, p) = (d.n_samples(), d.n_features());
    let mut by: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        by.entry(plate_of(&d, i)).or_default().push(i);
    }
    let plates = by
        .iter()
        .map(|(pl, rows)| {
            let mut v: Vec<f64> = rows
                .iter()
                .flat_map(|&i| d.values[i * p..(i + 1) * p].iter().flatten().copied())
                .collect();
            v.sort_by(|a, b| a.total_cmp(b));
            PlateSummary {
                plate: pl.clone(),
                n_samples: rows.len(),
                median: quantile_sorted(&v, 0.5),
                iqr: quantile_sorted(&v, 0.75) - quantile_sorted(&v, 0.25),
            }
        })
        .collect();
    let r_squared: Vec<f64> = (0..p)
        .map(|j| {
            let mut total = (0.0, 0usize);
            let mut groups: Vec<(f64, usize)> = vec![];
            for rows in by.values() {
                let v: Vec<f64> = rows.iter().filter_map(|&i| d.get(i, j)).collect();
                total.0 += v.iter().sum::<f64>();
                total.1 += v.len();
                groups.push((v.iter().sum::<f64>(), v.len()));
            }
            if total.1 < 2 {
                return 0.0;
            }
            let mean = total.0 / total.1 as f64;
            let ss_tot: f64 = (0..n)
                .filter_map(|i| d.get(i, j))
                .map(|v| (v - mean).powi(2))
                .sum();
            let ss_between: f64 = groups
                .iter()
                .filter(|g| g.1 > 0)
                .map(|(s, c)| *c as f64 * (s / *c as f64 - mean).powi(2))
                .sum();
            if ss_tot > 0.0 {
                ss_between / ss_tot
            } else {
                0.0
            }
        })
        .collect();
    let mut sorted = r_squared.clone();
    PlateDiagnostics {
        plates,
        median_r_squared: if p > 0 { median(&mut sorted) } else { 0.0 },
        proteins_over_10_percent: r_squared.iter().filter(|r| **r > 0.1).count(),
        r_squared,
    }
}
// @glassbox:end plate_diagnostics

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{synthetic_cohort, SyntheticSpec};

    fn cohort() -> OmicsDataset {
        synthetic_cohort(&SyntheticSpec {
            participants: 150,
            proteins: 30,
            ..Default::default()
        })
        .omics
    }

    #[test]
    fn plate_centring_removes_the_plate_effect() {
        let d = cohort();
        let before = plate_diagnostics(&d);
        let (o, params, step) = normalise(
            &d,
            &NormaliseSpec {
                plate_centring: true,
                ..Default::default()
            },
        )
        .unwrap();
        let after = plate_diagnostics(&o);
        assert!(
            before.median_r_squared > 0.05,
            "{}",
            before.median_r_squared
        );
        assert!(after.median_r_squared < 0.02, "{}", after.median_r_squared);
        assert_eq!(params.plate_medians.len(), 30);
        assert_eq!(step.id, "omics_normalise");
        // Each protein's plate medians are equal after centring.
        for j in 0..o.n_features() {
            let mut meds = vec![];
            for pl in ["Plate1", "Plate2", "Plate3"] {
                let mut v: Vec<f64> = (0..o.n_samples())
                    .filter(|&i| o.samples[i].plate.as_deref() == Some(pl))
                    .filter_map(|i| o.get(i, j))
                    .collect();
                meds.push(median(&mut v));
            }
            assert!((meds[0] - meds[1]).abs() < 1e-9 && (meds[1] - meds[2]).abs() < 1e-9);
        }
    }

    #[test]
    fn fitted_on_training_rows_only() {
        let d = cohort();
        let train: Vec<usize> = (0..100).collect();
        let spec = NormaliseSpec {
            plate_centring: true,
            imputation: Imputation::HalfMin,
            ..Default::default()
        };
        let a = fit_normaliser(&d, &train, &spec).unwrap();
        // Changing held-out samples does not change the fit.
        let mut d2 = d.clone();
        for v in d2.values[100 * 30..].iter_mut().flatten() {
            *v += 5.0;
        }
        let b = fit_normaliser(&d2, &train, &spec).unwrap();
        assert_eq!(a, b);
        let (o, _) = a.apply(&d).unwrap();
        assert!(o.values.iter().all(|v| v.is_some()));
    }

    #[test]
    fn lod_options() {
        let d = cohort();
        let p = d.n_features();
        let (i, j) = (0..d.values.len())
            .find(|&k| d.below_lod[k] && d.values[k].is_some())
            .map(|k| (k / p, k % p))
            .unwrap();
        let lod = lod_for(&d, i, j).unwrap();
        let run = |lod: LodHandling| {
            normalise(
                &d,
                &NormaliseSpec {
                    lod,
                    ..Default::default()
                },
            )
            .unwrap()
        };
        assert_eq!(run(LodHandling::Keep).0.get(i, j), d.get(i, j));
        assert_eq!(run(LodHandling::Lod).0.get(i, j), Some(lod));
        assert_eq!(run(LodHandling::LodOverSqrt2).0.get(i, j), Some(lod - 0.5));
        let (o, params, _) = run(LodHandling::ExcludeAbove { max_share: 0.3 });
        assert!(!params.excluded.is_empty());
        assert_eq!(o.n_features(), p - params.excluded.len());
    }

    #[test]
    fn raw_scale_is_log2_transformed() {
        let mut d = cohort();
        d.scale = Scale::Raw;
        for v in d.values.iter_mut().flatten() {
            *v = 2f64.powf(*v);
        }
        let (o, params, _) = normalise(&d, &NormaliseSpec::default()).unwrap();
        assert!(params.log2);
        assert_eq!(o.scale, Scale::Log2);
        let orig = cohort();
        for (a, b) in o.values.iter().zip(&orig.values) {
            if let (Some(a), Some(b)) = (a, b) {
                assert!((a - b).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn unseen_plate_policy() {
        let d = cohort();
        let train: Vec<usize> = (0..d.n_samples())
            .filter(|&i| d.samples[i].plate.as_deref() != Some("Plate3"))
            .collect();
        let mut spec = NormaliseSpec {
            plate_centring: true,
            ..Default::default()
        };
        let params = fit_normaliser(&d, &train, &spec).unwrap();
        let (_, step) = params.apply(&d).unwrap();
        assert!(step.warnings.iter().any(|w| w.contains("Plate3")));
        spec.unseen_plate = UnseenPlate::Error;
        let params = fit_normaliser(&d, &train, &spec).unwrap();
        assert!(params.apply(&d).unwrap_err().contains("Plate3"));
    }
}
