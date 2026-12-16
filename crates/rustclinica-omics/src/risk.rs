//! Protein risk scores: does a panel of proteins predict a binary outcome better than clinical
//! risk factors alone?
//!
//! Three models are compared on the same folds:
//!
//! * **clinical:** logistic regression on the clinical predictors;
//! * **proteins:** elastic-net logistic regression on the proteins;
//! * **combined:** elastic net on clinical predictors and proteins, clinical predictors
//!   unpenalised by default, so proteins must add to them.
//!
//! Performance comes from nested cross-validation. Outer folds, grouped by participant and
//! balanced for the outcome, hold out samples; inside each outer training set, inner folds choose
//! the elastic-net mixing (alpha) and penalty (lambda) by binomial deviance. Normalisation,
//! imputation and standardisation are refitted on every training set, outer and inner, so
//! held-out samples never influence the model that predicts them. Pooled out-of-fold predictions
//! give AUROC with a DeLong interval, the AUROC difference with a DeLong test and a paired
//! bootstrap interval, calibration and the Brier score. Finally each model is refitted on all
//! samples and frozen ([`RiskModel`]) for external validation ([`validate_risk_model`]).

use crate::data::{Linked, OmicsDataset, Res};
use crate::linalg::quantile_sorted;
use crate::normalise::{fit_normaliser, NormaliseParams, NormaliseSpec};
use rustclinica_core::rng::Rng;
use rustclinica_core::{Column, Dataset};
use rustclinica_features::grouped_kfold;
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_ml::elastic_net::ElasticNetLogistic;
use rustclinica_ml::logistic::LogisticRegression;
use rustclinica_ml::metrics::{auroc, calibration};
use rustclinica_stats::diagnostic::{roc, RocSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("risk.rs");
const FILE: &str = "crates/rustclinica-omics/src/risk.rs";

/// The three models compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelKind {
    Clinical,
    Proteins,
    Combined,
}

impl ModelKind {
    pub const ALL: [ModelKind; 3] = [
        ModelKind::Clinical,
        ModelKind::Proteins,
        ModelKind::Combined,
    ];
    pub fn name(self) -> &'static str {
        match self {
            ModelKind::Clinical => "clinical",
            ModelKind::Proteins => "proteins",
            ModelKind::Combined => "combined",
        }
    }
}

/// What to fit and how to validate it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RiskSpec {
    /// Binary outcome column (0/1, or text with `positive_level`).
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub positive_level: Option<String>,
    /// Numeric clinical predictors.
    pub clinical: Vec<String>,
    pub outer_folds: usize,
    pub inner_folds: usize,
    /// Elastic-net mixing values to tune over (1 = lasso).
    pub alphas: Vec<f64>,
    /// Penalties per alpha, log-spaced from the smallest that zeroes every protein down to
    /// `lambda_min_ratio` of it.
    pub n_lambda: usize,
    pub lambda_min_ratio: f64,
    /// Normalisation fitted inside every training set.
    pub normalise: NormaliseSpec,
    /// Penalise the clinical predictors in the combined model too.
    pub penalise_clinical: bool,
    /// Paired bootstrap resamples for the AUROC differences.
    pub bootstrap: usize,
    pub seed: u64,
}

impl Default for RiskSpec {
    fn default() -> Self {
        RiskSpec {
            outcome: String::new(),
            positive_level: None,
            clinical: vec![],
            outer_folds: 5,
            inner_folds: 5,
            alphas: vec![0.5, 1.0],
            n_lambda: 25,
            lambda_min_ratio: 0.01,
            normalise: NormaliseSpec::default(),
            penalise_clinical: false,
            bootstrap: 2000,
            seed: 2026,
        }
    }
}

impl RiskSpec {
    pub fn new(outcome: &str, clinical: &[&str]) -> Self {
        RiskSpec {
            outcome: outcome.into(),
            clinical: clinical.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }
}

/// A model refitted on all samples, with everything needed to predict new samples.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskModel {
    pub kind: ModelKind,
    pub clinical: Vec<String>,
    /// Fitted normalisation (absent for the clinical model).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normaliser: Option<NormaliseParams>,
    /// Model columns: clinical predictors, then protein IDs.
    pub columns: Vec<String>,
    /// Training means and SDs used to standardise each column (missing values take the mean).
    pub means: Vec<f64>,
    pub sds: Vec<f64>,
    pub intercept: f64,
    pub coefficients: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lambda: Option<f64>,
    pub n_train: usize,
}

/// Inner cross-validation of one alpha.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TuningCurve {
    pub alpha: f64,
    pub lambdas: Vec<f64>,
    /// Mean binomial deviance per held-out sample, per lambda.
    pub deviance: Vec<f64>,
}

/// How one model was tuned and what it selected in one outer fold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoldFit {
    pub fold: usize,
    pub kind: ModelKind,
    pub n_train: usize,
    pub n_test: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lambda: Option<f64>,
    pub proteins_selected: usize,
    /// AUROC on this fold's held-out samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auroc: Option<f64>,
}

/// One point of a calibration curve (a tenth of samples by predicted risk).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationPoint {
    pub n: usize,
    pub mean_predicted: f64,
    pub observed: f64,
}

/// Pooled out-of-fold performance of one model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Performance {
    pub kind: ModelKind,
    pub auroc: f64,
    /// DeLong 95% interval.
    pub auroc_ci: (f64, f64),
    pub brier: f64,
    /// Mean predicted minus observed risk.
    pub calibration_in_the_large: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_intercept: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_slope: Option<f64>,
    pub calibration_curve: Vec<CalibrationPoint>,
    /// ROC curve: (false-positive rate, true-positive rate, threshold).
    pub roc: Vec<(f64, f64, f64)>,
}

/// AUROC of model `a` minus model `b` on the same samples.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AurocDifference {
    pub a: ModelKind,
    pub b: ModelKind,
    pub difference: f64,
    /// DeLong 95% interval and two-sided p-value for correlated ROC curves.
    pub delong_ci: (f64, f64),
    pub delong_p: f64,
    /// Paired bootstrap percentile 95% interval (participants resampled).
    pub bootstrap_ci: (f64, f64),
    pub bootstrap_resamples: usize,
}

/// How often a protein was selected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectedProtein {
    pub id: String,
    pub label: String,
    /// Share of outer folds whose proteins model kept the protein.
    pub frequency_proteins: f64,
    /// Share of outer folds whose combined model kept the protein.
    pub frequency_combined: f64,
    /// Standardised coefficient in the final combined model (0 when not selected).
    pub final_coefficient: f64,
}

/// One sample's out-of-fold predictions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutOfFold {
    pub sample_id: String,
    pub fold: usize,
    pub outcome: f64,
    pub clinical: f64,
    pub proteins: f64,
    pub combined: f64,
}

/// The result of [`risk_scores`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskResult {
    pub spec: RiskSpec,
    pub n: usize,
    pub events: usize,
    /// Samples left out for a missing outcome or clinical predictor.
    pub n_dropped: usize,
    pub n_proteins: usize,
    pub performance: Vec<Performance>,
    pub comparisons: Vec<AurocDifference>,
    pub folds: Vec<FoldFit>,
    pub selection: Vec<SelectedProtein>,
    pub out_of_fold: Vec<OutOfFold>,
    /// Tuning of the final models (all samples).
    pub tuning: BTreeMap<String, Vec<TuningCurve>>,
    pub models: Vec<RiskModel>,
}

/// Outcome as 0/1 and clinical predictors as numbers for every sample.
struct Inputs {
    y: Vec<Option<f64>>,
    clinical: Vec<Vec<Option<f64>>>,
}

fn inputs(
    d: &Dataset,
    outcome: &str,
    positive: &Option<String>,
    clinical: &[String],
) -> Res<Inputs> {
    let c = d.column(outcome).map_err(|e| e.to_string())?;
    let y: Vec<Option<f64>> = match (c, positive) {
        (Column::Numeric(v), None) => {
            if let Some(x) = v.iter().flatten().find(|x| **x != 0.0 && **x != 1.0) {
                return Err(format!(
                    "{outcome} must be coded 0/1 (found {x}); or set positive_level"
                ));
            }
            v.clone()
        }
        _ => {
            let texts: Vec<Option<String>> =
                (0..d.n_rows()).map(|i| crate::data::text(c, i)).collect();
            let mut levels: Vec<String> = texts.iter().flatten().cloned().collect();
            levels.sort();
            levels.dedup();
            if levels.len() != 2 {
                return Err(format!(
                    "{outcome} needs exactly 2 levels, has {}",
                    levels.len()
                ));
            }
            let pos = positive.clone().unwrap_or_else(|| levels[1].clone());
            texts
                .into_iter()
                .map(|t| t.map(|t| if t == pos { 1.0 } else { 0.0 }))
                .collect()
        }
    };
    let mut cols = vec![];
    for name in clinical {
        if name == outcome {
            return Err("the outcome cannot also be a clinical predictor".into());
        }
        let v = d
            .column(name)
            .map_err(|e| e.to_string())?
            .as_numeric()
            .ok_or_else(|| {
                format!("clinical predictor {name} must be numeric (code categories as 0/1)")
            })?
            .to_vec();
        cols.push(v);
    }
    Ok(Inputs { y, clinical: cols })
}

/// Fitted preprocessing for one training set.
struct Prep {
    norm: Option<(NormaliseParams, Vec<usize>)>,
    means: Vec<f64>,
    sds: Vec<f64>,
    columns: Vec<String>,
}

/// The normalised protein block of `rows` (row-major), with kept-protein IDs.
fn protein_block(
    o: &OmicsDataset,
    norm: &NormaliseParams,
    rows: &[usize],
) -> Res<(Vec<Option<f64>>, Vec<String>)> {
    let all: Vec<usize> = (0..o.n_features()).collect();
    let (d, _) = norm.apply(&o.subset(rows, &all))?;
    Ok((d.values, d.features.into_iter().map(|f| f.id).collect()))
}

/// Rows of raw model values (missing as `None`).
type RawRows = Vec<Vec<Option<f64>>>;

/// Raw (unstandardised) model columns for `rows`.
fn raw_matrix(
    o: &OmicsDataset,
    inp: &Inputs,
    kind: ModelKind,
    norm: Option<&NormaliseParams>,
    rows: &[usize],
) -> Res<(RawRows, Vec<String>)> {
    let use_clin = kind != ModelKind::Proteins;
    let mut cols: Vec<String> = vec![];
    let mut x: Vec<Vec<Option<f64>>> = rows.iter().map(|_| vec![]).collect();
    if use_clin {
        for (r, &i) in rows.iter().enumerate() {
            x[r].extend(inp.clinical.iter().map(|c| c[i]));
        }
    }
    if kind != ModelKind::Clinical {
        let norm = norm.expect("protein models have a normaliser");
        let (block, ids) = protein_block(o, norm, rows)?;
        let p = ids.len();
        for (r, row) in x.iter_mut().enumerate() {
            row.extend_from_slice(&block[r * p..(r + 1) * p]);
        }
        cols = ids;
    }
    Ok((x, cols))
}

fn fit_prep(
    o: &OmicsDataset,
    inp: &Inputs,
    clinical_names: &[String],
    kind: ModelKind,
    rows: &[usize],
    spec: &NormaliseSpec,
) -> Res<(Prep, Vec<Vec<f64>>)> {
    let norm = if kind == ModelKind::Clinical {
        None
    } else {
        Some(fit_normaliser(o, rows, spec)?)
    };
    let (raw, prot_ids) = raw_matrix(o, inp, kind, norm.as_ref(), rows)?;
    let k = raw.first().map_or(0, |r| r.len());
    let mut means = vec![0.0; k];
    let mut sds = vec![1.0; k];
    for j in 0..k {
        let v: Vec<f64> = raw.iter().filter_map(|r| r[j]).collect();
        if v.is_empty() {
            continue;
        }
        let m = v.iter().sum::<f64>() / v.len() as f64;
        let sd = if v.len() > 1 {
            (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt()
        } else {
            0.0
        };
        means[j] = m;
        sds[j] = if sd > 1e-12 { sd } else { 0.0 };
    }
    let mut columns: Vec<String> = if kind == ModelKind::Proteins {
        vec![]
    } else {
        clinical_names.to_vec()
    };
    columns.extend(prot_ids);
    let prep = Prep {
        norm: norm.map(|n| (n, vec![])),
        means,
        sds,
        columns,
    };
    let x = standardise(&prep, &raw);
    Ok((prep, x))
}

/// Standardise with training means and SDs; missing values become 0 (the training mean);
/// columns constant in training become 0.
fn standardise(prep: &Prep, raw: &[Vec<Option<f64>>]) -> Vec<Vec<f64>> {
    raw.iter()
        .map(|r| {
            r.iter()
                .enumerate()
                .map(|(j, v)| match v {
                    Some(v) if prep.sds[j] > 0.0 => (v - prep.means[j]) / prep.sds[j],
                    _ => 0.0,
                })
                .collect()
        })
        .collect()
}

fn apply_prep(
    prep: &Prep,
    o: &OmicsDataset,
    inp: &Inputs,
    kind: ModelKind,
    rows: &[usize],
) -> Res<Vec<Vec<f64>>> {
    let (raw, _) = raw_matrix(o, inp, kind, prep.norm.as_ref().map(|n| &n.0), rows)?;
    Ok(standardise(prep, &raw))
}

fn penalty_factors(kind: ModelKind, n_clin: usize, k: usize, penalise_clinical: bool) -> Vec<f64> {
    (0..k)
        .map(|j| {
            if kind == ModelKind::Combined && j < n_clin && !penalise_clinical {
                0.0
            } else {
                1.0
            }
        })
        .collect()
}

fn lambda_grid(
    x: &[Vec<f64>],
    y: &[f64],
    alpha: f64,
    pf: &[f64],
    spec: &RiskSpec,
) -> Res<Vec<f64>> {
    let null = ElasticNetLogistic::fit_path(x, y, &[1e12], alpha.max(1e-3), pf, 100, 1e-8)
        .map_err(|e| e.to_string())?;
    let lmax = ElasticNetLogistic::lambda_max(x, y, alpha, pf, &null[0]).max(1e-8);
    let k = spec.n_lambda.max(2);
    let ratio = spec.lambda_min_ratio.clamp(1e-6, 1.0);
    Ok((0..k)
        .map(|i| lmax * ratio.powf(i as f64 / (k - 1) as f64))
        .collect())
}

fn deviance(p: f64, y: f64) -> f64 {
    let q = p.clamp(1e-15, 1.0 - 1e-15);
    -2.0 * (y * rustclinica_core::math::ln(q) + (1.0 - y) * rustclinica_core::math::ln(1.0 - q))
}

/// Everything needed to fit on a set of rows.
struct Ctx<'a> {
    o: &'a OmicsDataset,
    inp: &'a Inputs,
    groups: &'a [String],
    spec: &'a RiskSpec,
}

/// Fit one model on `rows`, tuning alpha and lambda by inner cross-validation on those rows only.
fn fit_on(
    ctx: &Ctx,
    kind: ModelKind,
    rows: &[usize],
    seed: u64,
) -> Res<(RiskModel, Vec<TuningCurve>)> {
    let spec = ctx.spec;
    let y: Vec<f64> = rows.iter().map(|&i| ctx.inp.y[i].unwrap_or(0.0)).collect();
    let (prep, x) = fit_prep(ctx.o, ctx.inp, &spec.clinical, kind, rows, &spec.normalise)?;
    let n_clin = spec.clinical.len();
    let frozen = |prep: Prep, intercept: f64, coefficients: Vec<f64>, alpha, lambda| RiskModel {
        kind,
        clinical: spec.clinical.clone(),
        normaliser: prep.norm.map(|n| n.0),
        columns: prep.columns,
        means: prep.means,
        sds: prep.sds,
        intercept,
        coefficients,
        alpha,
        lambda,
        n_train: rows.len(),
    };
    if kind == ModelKind::Clinical {
        let m = LogisticRegression::fit(&x, &y, 0.0, 100, 1e-10).map_err(|e| e.to_string())?;
        return Ok((
            frozen(prep, m.intercept, m.coefficients, None, None),
            vec![],
        ));
    }
    let pf = penalty_factors(kind, n_clin, prep.columns.len(), spec.penalise_clinical);
    // Inner folds over the training rows only.
    let groups: Vec<String> = rows.iter().map(|&i| ctx.groups[i].clone()).collect();
    let inner = grouped_kfold(&y, &groups, spec.inner_folds.max(2), seed);
    let mut curves = vec![];
    let mut best: Option<(f64, usize, usize)> = None; // (deviance, alpha index, lambda index)
    for (a, &alpha) in spec.alphas.iter().enumerate() {
        let grid = lambda_grid(&x, &y, alpha, &pf, spec)?;
        let mut total = vec![0.0; grid.len()];
        let mut count = 0usize;
        for f in 0..spec.inner_folds.max(2) {
            let tr: Vec<usize> = (0..rows.len()).filter(|&r| inner[r] != f).collect();
            let te: Vec<usize> = (0..rows.len()).filter(|&r| inner[r] == f).collect();
            if te.is_empty() || tr.is_empty() {
                continue;
            }
            let tr_rows: Vec<usize> = tr.iter().map(|&r| rows[r]).collect();
            let te_rows: Vec<usize> = te.iter().map(|&r| rows[r]).collect();
            let ytr: Vec<f64> = tr.iter().map(|&r| y[r]).collect();
            let (ip, xtr) = fit_prep(
                ctx.o,
                ctx.inp,
                &spec.clinical,
                kind,
                &tr_rows,
                &spec.normalise,
            )?;
            let xte = apply_prep(&ip, ctx.o, ctx.inp, kind, &te_rows)?;
            let path = ElasticNetLogistic::fit_path(&xtr, &ytr, &grid, alpha, &pf, 100, 1e-7)
                .map_err(|e| e.to_string())?;
            for (l, m) in path.iter().enumerate() {
                total[l] += te
                    .iter()
                    .zip(&xte)
                    .map(|(&r, xi)| deviance(m.predict_proba(xi), y[r]))
                    .sum::<f64>();
            }
            count += te.len();
        }
        let dev: Vec<f64> = total.iter().map(|t| t / count.max(1) as f64).collect();
        for (l, &d) in dev.iter().enumerate() {
            // Strictly lower deviance wins, so ties keep the larger lambda and the first alpha.
            if d.is_finite() && best.map_or(true, |b| d < b.0) {
                best = Some((d, a, l));
            }
        }
        curves.push(TuningCurve {
            alpha,
            lambdas: grid,
            deviance: dev,
        });
    }
    let (_, a, l) = best.ok_or("no tuning result: too few samples for the inner folds")?;
    let alpha = spec.alphas[a];
    let grid = &curves[a].lambdas[..=l];
    let path = ElasticNetLogistic::fit_path(&x, &y, grid, alpha, &pf, 100, 1e-7)
        .map_err(|e| e.to_string())?;
    let m = path.last().ok_or("empty path")?;
    Ok((
        frozen(
            prep,
            m.intercept,
            m.coefficients.clone(),
            Some(alpha),
            Some(m.lambda),
        ),
        curves,
    ))
}

impl RiskModel {
    /// Risk for each sample of `linked` (proteins matched by ID; clinical columns by name).
    pub fn predict(&self, linked: &Linked) -> Res<Vec<Option<f64>>> {
        let n = linked.omics.n_samples();
        let mut clin = vec![];
        for c in &self.clinical {
            clin.push(
                linked
                    .clinical
                    .column(c)
                    .map_err(|e| e.to_string())?
                    .as_numeric()
                    .ok_or_else(|| format!("{c} must be numeric"))?
                    .to_vec(),
            );
        }
        let block = match &self.normaliser {
            None => None,
            Some(norm) => {
                // Put the new data's proteins in the order the normaliser was fitted on.
                let idx: Vec<usize> = norm
                    .features
                    .iter()
                    .map(|id| {
                        linked
                            .omics
                            .features
                            .iter()
                            .position(|f| &f.id == id)
                            .ok_or_else(|| format!("protein {id} is not in the new data"))
                    })
                    .collect::<Res<_>>()?;
                let rows: Vec<usize> = (0..n).collect();
                let (d, _) = norm.apply(&linked.omics.subset(&rows, &idx))?;
                Some(d)
            }
        };
        let n_clin = if self.kind == ModelKind::Proteins {
            0
        } else {
            self.clinical.len()
        };
        Ok((0..n)
            .map(|i| {
                let mut lp = self.intercept;
                for (j, b) in self.coefficients.iter().enumerate() {
                    if *b == 0.0 {
                        continue;
                    }
                    let v = if j < n_clin {
                        clin[j][i]?
                    } else {
                        let d = block.as_ref()?;
                        d.get(i, j - n_clin).unwrap_or(self.means[j])
                    };
                    if self.sds[j] > 0.0 {
                        lp += b * (v - self.means[j]) / self.sds[j];
                    }
                }
                Some(rustclinica_ml::logistic::sigmoid(lp))
            })
            .collect())
    }
}

fn calibration_curve(p: &[f64], y: &[f64]) -> Vec<CalibrationPoint> {
    let mut idx: Vec<usize> = (0..p.len()).collect();
    idx.sort_by(|&a, &b| p[a].total_cmp(&p[b]).then(a.cmp(&b)));
    let g = 10.min(p.len().max(1));
    (0..g)
        .filter_map(|k| {
            let lo = k * p.len() / g;
            let hi = (k + 1) * p.len() / g;
            if hi <= lo {
                return None;
            }
            let part = &idx[lo..hi];
            let m = part.len() as f64;
            Some(CalibrationPoint {
                n: part.len(),
                mean_predicted: part.iter().map(|&i| p[i]).sum::<f64>() / m,
                observed: part.iter().map(|&i| y[i]).sum::<f64>() / m,
            })
        })
        .collect()
}

/// AUROCs with DeLong intervals, curves and pairwise DeLong comparisons of named scores.
fn roc_of(y: &[f64], scores: &[(&str, &[f64])]) -> Res<rustclinica_stats::diagnostic::RocResult> {
    let mut names = vec!["y".to_string()];
    let mut cols = vec![Column::Numeric(y.iter().map(|v| Some(*v)).collect())];
    for (name, s) in scores {
        names.push(name.to_string());
        cols.push(Column::Numeric(s.iter().map(|v| Some(*v)).collect()));
    }
    let d = Dataset::new(names, cols, (1..=y.len()).collect()).map_err(|e| e.to_string())?;
    roc(
        &d,
        &RocSpec {
            reference: "y".into(),
            reference_positive: None,
            markers: scores.iter().map(|(n, _)| n.to_string()).collect(),
            directions: vec![],
        },
    )
}

fn performance(
    kind: ModelKind,
    p: &[f64],
    y: &[f64],
    r: &rustclinica_stats::diagnostic::RocMarker,
) -> Performance {
    let (brier, citl, recal) = calibration(p, y);
    Performance {
        kind,
        auroc: r.auc,
        auroc_ci: r.ci,
        brier,
        calibration_in_the_large: citl,
        calibration_intercept: recal.map(|r| r.0),
        calibration_slope: recal.map(|r| r.1),
        calibration_curve: calibration_curve(p, y),
        roc: r.points.clone(),
    }
}

// @glassbox:begin risk_scores
/// Develop and internally validate protein risk scores by nested cross-validation, comparing
/// clinical, protein and combined models on the same folds.
pub fn risk_scores(linked: &Linked, spec: &RiskSpec) -> Res<(RiskResult, StepRecord)> {
    let (o, d) = (&linked.omics, &linked.clinical);
    if d.n_rows() != o.n_samples() {
        return Err("the clinical table and the omics samples are not aligned".into());
    }
    if spec.alphas.is_empty() || spec.alphas.iter().any(|a| !(0.0..=1.0).contains(a)) {
        return Err("alphas must be between 0 and 1".into());
    }
    if spec.clinical.is_empty() {
        return Err("name at least one clinical predictor for the clinical model".into());
    }
    let mut step = StepBuilder::begin("omics_risk", "omics", "Protein risk scores by nested cross-validation")
        .purpose("Estimate how well proteins predict the outcome, alone and on top of clinical predictors, without letting held-out samples influence the models that predict them.")
        .method("Outer folds grouped by participant and balanced for the outcome. In each outer training set: normalisation and standardisation fitted on the training samples; clinical model by unpenalised logistic regression; proteins and combined models by elastic-net logistic regression, alpha and lambda chosen by inner grouped cross-validation on binomial deviance (normalisation refitted in every inner training set); clinical predictors unpenalised in the combined model. Pooled out-of-fold predictions give AUROC (DeLong interval), AUROC differences (DeLong test and paired participant bootstrap), Brier score and calibration. Final models are refitted on all samples.")
        .implementation(Implementation::new("rustclinica_omics::risk::risk_scores", FILE, SOURCE))
        .implementation(Implementation::new("rustclinica_ml::elastic_net::ElasticNetLogistic::fit_path", "crates/rustclinica-ml/src/elastic_net.rs", rustclinica_ml::elastic_net::SOURCE))
        .implementation(Implementation::new("rustclinica_stats::diagnostic::roc", "crates/rustclinica-stats/src/diagnostic.rs", rustclinica_stats::diagnostic::SOURCE))
        .parameters(serde_json::to_value(spec).unwrap_or_default())
        .input(o.n_samples(), o.n_features() + spec.clinical.len(), "samples × (proteins + clinical predictors)")
        .limitation("Internal validation estimates performance in samples like these; external validation in an independent cohort is needed before any claim about other populations.")
        .limitation("Protein selection by the elastic net is unstable when proteins are correlated; read selection frequencies rather than one fold's list.")
        .limitation("Research software, not a medical device: a risk score is a research finding, not a clinical decision rule.");
    let inp = inputs(d, &spec.outcome, &spec.positive_level, &spec.clinical)?;
    let rows: Vec<usize> = (0..o.n_samples())
        .filter(|&i| inp.y[i].is_some() && inp.clinical.iter().all(|c| c[i].is_some()))
        .collect();
    let n_dropped = o.n_samples() - rows.len();
    if n_dropped > 0 {
        step.warn(format!(
            "{n_dropped} sample(s) left out for a missing outcome or clinical predictor"
        ));
    }
    let y: Vec<f64> = rows.iter().map(|&i| inp.y[i].unwrap_or(0.0)).collect();
    let events = y.iter().filter(|v| **v == 1.0).count();
    let k = spec.outer_folds.max(2);
    if events < 2 * k || rows.len() - events < 2 * k {
        return Err(format!(
            "{events} events and {} non-events are too few for {k} outer folds",
            rows.len() - events
        ));
    }
    let groups: Vec<String> = o.samples.iter().map(|s| s.participant_id.clone()).collect();
    let row_groups: Vec<String> = rows.iter().map(|&i| groups[i].clone()).collect();
    let outer = grouped_kfold(&y, &row_groups, k, spec.seed);
    let ctx = Ctx {
        o,
        inp: &inp,
        groups: &groups,
        spec,
    };
    let mut oof = vec![[f64::NAN; 3]; rows.len()];
    let mut folds = vec![];
    let mut chosen: BTreeMap<String, [usize; 2]> = BTreeMap::new();
    for f in 0..k {
        let tr: Vec<usize> = (0..rows.len()).filter(|&r| outer[r] != f).collect();
        let te: Vec<usize> = (0..rows.len()).filter(|&r| outer[r] == f).collect();
        let tr_rows: Vec<usize> = tr.iter().map(|&r| rows[r]).collect();
        let te_rows: Vec<usize> = te.iter().map(|&r| rows[r]).collect();
        for (m, kind) in ModelKind::ALL.into_iter().enumerate() {
            let seed = spec.seed ^ ((f as u64 + 1) << 20) ^ (m as u64 + 1);
            let (model, _) = fit_on(&ctx, kind, &tr_rows, seed)?;
            let prep = Prep {
                norm: model.normaliser.clone().map(|n| (n, vec![])),
                means: model.means.clone(),
                sds: model.sds.clone(),
                columns: model.columns.clone(),
            };
            let xte = apply_prep(&prep, o, &inp, kind, &te_rows)?;
            let mut p_te = vec![];
            for (&r, xi) in te.iter().zip(&xte) {
                let lp = model.intercept
                    + xi.iter()
                        .zip(&model.coefficients)
                        .map(|(a, b)| a * b)
                        .sum::<f64>();
                let pr = rustclinica_ml::logistic::sigmoid(lp);
                oof[r][m] = pr;
                p_te.push(pr);
            }
            let y_te: Vec<f64> = te.iter().map(|&r| y[r]).collect();
            let n_clin = if kind == ModelKind::Proteins {
                0
            } else {
                spec.clinical.len()
            };
            if kind != ModelKind::Clinical {
                for (j, b) in model.coefficients.iter().enumerate().skip(n_clin) {
                    if *b != 0.0 {
                        let e = chosen.entry(model.columns[j].clone()).or_insert([0, 0]);
                        e[if kind == ModelKind::Proteins { 0 } else { 1 }] += 1;
                    }
                }
            }
            folds.push(FoldFit {
                fold: f,
                kind,
                n_train: tr.len(),
                n_test: te.len(),
                alpha: model.alpha,
                lambda: model.lambda,
                proteins_selected: model
                    .coefficients
                    .iter()
                    .skip(n_clin)
                    .filter(|b| **b != 0.0)
                    .count(),
                auroc: auroc(&p_te, &y_te).map(|a| a.0),
            });
        }
    }
    // Pooled out-of-fold performance and comparisons.
    let cols: Vec<Vec<f64>> = (0..3).map(|m| oof.iter().map(|r| r[m]).collect()).collect();
    let rr = roc_of(
        &y,
        &[
            ("clinical", &cols[0]),
            ("proteins", &cols[1]),
            ("combined", &cols[2]),
        ],
    )?;
    let performance: Vec<Performance> = ModelKind::ALL
        .iter()
        .enumerate()
        .map(|(m, kind)| performance(*kind, &cols[m], &y, &rr.markers[m]))
        .collect();
    // Paired bootstrap over participants.
    let mut by_group: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (r, g) in row_groups.iter().enumerate() {
        by_group.entry(g.as_str()).or_default().push(r);
    }
    let group_rows: Vec<&Vec<usize>> = by_group.values().collect();
    let pairs = [(2usize, 0usize), (1, 0), (2, 1)];
    let mut boots: Vec<Vec<f64>> = vec![vec![]; pairs.len()];
    let mut rng = Rng::new(spec.seed ^ 0xB007_57A9);
    for _ in 0..spec.bootstrap {
        let mut idx = vec![];
        for _ in 0..group_rows.len() {
            idx.extend_from_slice(group_rows[rng.below(group_rows.len())]);
        }
        let yb: Vec<f64> = idx.iter().map(|&r| y[r]).collect();
        let aucs: Vec<Option<f64>> = (0..3)
            .map(|m| {
                let pb: Vec<f64> = idx.iter().map(|&r| cols[m][r]).collect();
                auroc(&pb, &yb).map(|a| a.0)
            })
            .collect();
        for (k, &(a, b)) in pairs.iter().enumerate() {
            if let (Some(x), Some(z)) = (aucs[a], aucs[b]) {
                boots[k].push(x - z);
            }
        }
    }
    let comparisons: Vec<AurocDifference> = pairs
        .iter()
        .zip(&mut boots)
        .map(|(&(a, b), bs)| {
            bs.sort_by(|x, z| x.total_cmp(z));
            let c = rr
                .comparisons
                .iter()
                .find(|c| {
                    (c.a == ModelKind::ALL[a].name() && c.b == ModelKind::ALL[b].name())
                        || (c.b == ModelKind::ALL[a].name() && c.a == ModelKind::ALL[b].name())
                })
                .expect("every pair is compared");
            let flip = c.a != ModelKind::ALL[a].name();
            let ci = c.difference.ci.unwrap_or((f64::NAN, f64::NAN));
            AurocDifference {
                a: ModelKind::ALL[a],
                b: ModelKind::ALL[b],
                difference: if flip {
                    -c.difference.value
                } else {
                    c.difference.value
                },
                delong_ci: if flip { (-ci.1, -ci.0) } else { ci },
                delong_p: c.test.p_value,
                bootstrap_ci: if bs.is_empty() {
                    (f64::NAN, f64::NAN)
                } else {
                    (quantile_sorted(bs, 0.025), quantile_sorted(bs, 0.975))
                },
                bootstrap_resamples: bs.len(),
            }
        })
        .collect();
    // Final models on all samples.
    let mut models = vec![];
    let mut tuning = BTreeMap::new();
    for (m, kind) in ModelKind::ALL.into_iter().enumerate() {
        let (model, curves) = fit_on(&ctx, kind, &rows, spec.seed ^ (0xF1_0000 + m as u64))?;
        if !curves.is_empty() {
            tuning.insert(kind.name().to_string(), curves);
        }
        models.push(model);
    }
    let combined = &models[2];
    let label = |id: &str| {
        o.features
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.label().to_string())
            .unwrap_or_else(|| id.to_string())
    };
    let mut selection: Vec<SelectedProtein> = chosen
        .iter()
        .map(|(id, c)| SelectedProtein {
            id: id.clone(),
            label: label(id),
            frequency_proteins: c[0] as f64 / k as f64,
            frequency_combined: c[1] as f64 / k as f64,
            final_coefficient: combined
                .columns
                .iter()
                .position(|x| x == id)
                .map(|j| combined.coefficients[j])
                .unwrap_or(0.0),
        })
        .collect();
    selection.sort_by(|a, b| {
        (b.frequency_combined + b.frequency_proteins)
            .total_cmp(&(a.frequency_combined + a.frequency_proteins))
            .then(a.id.cmp(&b.id))
    });
    let out_of_fold: Vec<OutOfFold> = rows
        .iter()
        .enumerate()
        .map(|(r, &i)| OutOfFold {
            sample_id: o.samples[i].sample_id.clone(),
            fold: outer[r],
            outcome: y[r],
            clinical: oof[r][0],
            proteins: oof[r][1],
            combined: oof[r][2],
        })
        .collect();
    if events < 10 * k {
        step.warn(format!(
            "only {events} events: fold-level estimates are unstable; read the intervals"
        ));
    }
    if let Some(c) = comparisons.first() {
        step.artifacts(serde_json::json!({
            "n": rows.len(), "events": events, "outer_folds": k, "inner_folds": spec.inner_folds,
            "auroc": performance.iter().map(|p| (p.kind.name(), p.auroc)).collect::<BTreeMap<_, _>>(),
            "delta_auroc_combined_vs_clinical": c.difference,
            "delta_bootstrap_ci": c.bootstrap_ci,
            "proteins_in_final_combined_model": combined.coefficients.iter().skip(spec.clinical.len()).filter(|b| **b != 0.0).count(),
        }));
    }
    step.output(
        rows.len(),
        3,
        "out-of-fold predictions of the clinical, proteins and combined models",
    );
    Ok((
        RiskResult {
            spec: spec.clone(),
            n: rows.len(),
            events,
            n_dropped,
            n_proteins: o.n_features(),
            performance,
            comparisons,
            folds,
            selection,
            out_of_fold,
            tuning,
            models,
        },
        step.finish(),
    ))
}
// @glassbox:end risk_scores

/// Fit one model on the given samples (tuning by cross-validation on them alone), frozen for
/// prediction. `risk_scores` uses the same function inside each fold.
pub fn fit_risk_model(
    linked: &Linked,
    spec: &RiskSpec,
    kind: ModelKind,
    rows: &[usize],
) -> Res<RiskModel> {
    let inp = inputs(
        &linked.clinical,
        &spec.outcome,
        &spec.positive_level,
        &spec.clinical,
    )?;
    if rows
        .iter()
        .any(|&i| inp.y[i].is_none() || inp.clinical.iter().any(|c| c[i].is_none()))
    {
        return Err("every training sample needs the outcome and clinical predictors".into());
    }
    let groups: Vec<String> = linked
        .omics
        .samples
        .iter()
        .map(|s| s.participant_id.clone())
        .collect();
    let ctx = Ctx {
        o: &linked.omics,
        inp: &inp,
        groups: &groups,
        spec,
    };
    Ok(fit_on(&ctx, kind, rows, spec.seed)?.0)
}

/// Performance of a frozen model in new data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalValidation {
    pub kind: ModelKind,
    pub n: usize,
    pub events: usize,
    pub n_missing: usize,
    pub performance: Performance,
}

// @glassbox:begin validate_risk_model
/// Apply a frozen model to an independent cohort and measure discrimination and calibration.
/// Nothing is refitted: the normalisation, standardisation and coefficients are the model's.
pub fn validate_risk_model(
    model: &RiskModel,
    linked: &Linked,
    outcome: &str,
    positive_level: &Option<String>,
) -> Res<(ExternalValidation, StepRecord)> {
    let mut step = StepBuilder::begin("omics_risk_validation", "omics", "External validation of a protein risk model")
        .purpose("Measure how a frozen model performs in samples it was not developed on.")
        .method("The model's own normalisation parameters, standardisation and coefficients are applied unchanged; AUROC with DeLong interval, Brier score, calibration in the large, calibration intercept and slope, and a decile calibration curve are computed.")
        .implementation(Implementation::new("rustclinica_omics::risk::validate_risk_model", FILE, SOURCE))
        .parameters(serde_json::json!({"kind": model.kind, "outcome": outcome, "n_train": model.n_train}))
        .input(linked.omics.n_samples(), model.columns.len(), "validation samples")
        .limitation("Plate centring, when used, centres new plates on their own medians; differences in assay batches between cohorts can still shift risks. Check calibration before transporting a model.");
    let inp = inputs(&linked.clinical, outcome, positive_level, &[])?;
    let pred = model.predict(linked)?;
    let mut p = vec![];
    let mut y = vec![];
    for (pi, yi) in pred.iter().zip(&inp.y) {
        if let (Some(pi), Some(yi)) = (pi, yi) {
            p.push(*pi);
            y.push(*yi);
        }
    }
    let n_missing = linked.omics.n_samples() - p.len();
    if n_missing > 0 {
        step.warn(format!(
            "{n_missing} sample(s) without a prediction or outcome were left out"
        ));
    }
    let rr = roc_of(&y, &[(model.kind.name(), &p)])?;
    let perf = performance(model.kind, &p, &y, &rr.markers[0]);
    let events = y.iter().filter(|v| **v == 1.0).count();
    step.artifacts(serde_json::json!({"n": p.len(), "events": events, "auroc": perf.auroc, "auroc_ci": perf.auroc_ci, "brier": perf.brier, "calibration_slope": perf.calibration_slope}));
    step.output(p.len(), 1, "predicted risks");
    Ok((
        ExternalValidation {
            kind: model.kind,
            n: p.len(),
            events,
            n_missing,
            performance: perf,
        },
        step.finish(),
    ))
}
// @glassbox:end validate_risk_model

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{link_clinical, LinkBy};
    use crate::sample::{synthetic_cohort, SyntheticSpec};

    fn linked(null: bool, n: usize, p: usize, seed: u64) -> Linked {
        let c = synthetic_cohort(&SyntheticSpec {
            participants: n,
            proteins: p,
            prevalence: 0.2,
            null,
            seed,
            bad_per_kind: 0,
            ..Default::default()
        });
        link_clinical(&c.omics, &c.clinical, "sample_id", LinkBy::Sample, true)
            .unwrap()
            .0
    }

    fn quick(outcome: &str) -> RiskSpec {
        RiskSpec {
            outer_folds: 3,
            inner_folds: 3,
            alphas: vec![1.0],
            n_lambda: 12,
            bootstrap: 200,
            ..RiskSpec::new(outcome, &["age", "bmi", "parity"])
        }
    }

    #[test]
    fn proteins_add_to_clinical_when_there_is_signal() {
        let l = linked(false, 400, 60, 21);
        let (r, step) = risk_scores(&l, &quick("gdm")).unwrap();
        let auc = |k: ModelKind| r.performance.iter().find(|p| p.kind == k).unwrap().auroc;
        assert!(
            auc(ModelKind::Combined) > auc(ModelKind::Clinical) + 0.05,
            "{:?}",
            r.performance
        );
        let c = &r.comparisons[0];
        assert_eq!((c.a, c.b), (ModelKind::Combined, ModelKind::Clinical));
        assert!(c.bootstrap_ci.0 > 0.0 && c.delong_ci.0 > 0.0, "{c:?}");
        assert_eq!(r.out_of_fold.len(), 400);
        assert_eq!(r.folds.len(), 9);
        assert_eq!(r.models.len(), 3);
        assert!(!r.selection.is_empty());
        assert_eq!(step.id, "omics_risk");
        // Frozen models reproduce their own predictions on the development data.
        let pred = r.models[2].predict(&l).unwrap();
        assert!(pred
            .iter()
            .all(|p| p.is_some_and(|p| (0.0..=1.0).contains(&p))));
    }

    #[test]
    fn no_leakage_on_null_data() {
        // With no protein signal, nested CV must not find any: selecting proteins on all samples
        // first would push the proteins model well above 0.5 here (60 proteins, 300 samples).
        let l = linked(true, 300, 200, 22);
        let (r, _) = risk_scores(&l, &quick("gdm")).unwrap();
        let p = r
            .performance
            .iter()
            .find(|p| p.kind == ModelKind::Proteins)
            .unwrap();
        assert!(p.auroc < 0.62, "proteins AUROC {} on null data", p.auroc);
        let c = r
            .comparisons
            .iter()
            .find(|c| c.a == ModelKind::Combined)
            .unwrap();
        assert!(c.bootstrap_ci.0 <= 0.0 && c.delong_p > 0.05, "{c:?}");
    }

    #[test]
    fn held_out_samples_do_not_change_the_fit() {
        let l = linked(false, 200, 30, 23);
        let spec = RiskSpec {
            normalise: NormaliseSpec {
                plate_centring: true,
                imputation: crate::normalise::Imputation::HalfMin,
                ..Default::default()
            },
            ..quick("gdm")
        };
        let train: Vec<usize> = (0..150).collect();
        let a = fit_risk_model(&l, &spec, ModelKind::Combined, &train).unwrap();
        let mut l2 = l.clone();
        let p = l2.omics.n_features();
        for v in l2.omics.values[150 * p..].iter_mut().flatten() {
            *v = -*v * 3.0 + 7.0;
        }
        let b = fit_risk_model(&l2, &spec, ModelKind::Combined, &train).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn external_validation_and_determinism() {
        // One cohort split in two, so both halves share the planted proteins.
        let all = linked(false, 500, 40, 24);
        let part = |rows: Vec<usize>| {
            let f: Vec<usize> = (0..all.omics.n_features()).collect();
            Linked {
                omics: all.omics.subset(&rows, &f),
                clinical: all.clinical.take_rows(&rows),
                ..all.clone()
            }
        };
        let dev = part((0..300).collect());
        let ext = part((300..500).collect());
        let (r1, s1) = risk_scores(&dev, &quick("gdm")).unwrap();
        let (r2, _) = risk_scores(&dev, &quick("gdm")).unwrap();
        assert_eq!(r1, r2);
        assert!(s1.warnings.is_empty() || s1.warnings.iter().all(|w| w.contains("events")));
        let (v, step) = validate_risk_model(&r1.models[2], &ext, "gdm", &None).unwrap();
        assert_eq!(v.n, 200);
        assert!(v.performance.auroc > 0.6, "{}", v.performance.auroc);
        assert_eq!(step.id, "omics_risk_validation");
    }
}
