//! Linear mixed-effects models for repeated measures.
//!
//! `y = Xβ + Zb + ε`, with one vector of random effects `b_i ~ N(0, G)` per group (a random
//! intercept, optionally with a random slope on one numeric variable) and `ε ~ N(0, σ²I)`.
//! Estimation is by restricted (REML) or full maximum likelihood. The covariance of the random
//! effects is written `G = σ² ΛΛᵀ` with `Λ` lower triangular; `σ²` and `β` are profiled out and
//! the profiled likelihood is minimised over `Λ` with Nelder–Mead, as in lme4 (Bates et al. 2015).
//! Each evaluation works on per-group cross-products, so its cost does not grow with the
//! number of rows.
//!
//! Fixed-effect standard errors are the model-based `σ²(XᵀV⁻¹X)⁻¹` (lme4's `vcov`, SAS's
//! model-based errors); tests and intervals are Wald z, as in statsmodels. Estimates, the random
//! effects covariance, the residual variance and the log-likelihood are checked against
//! statsmodels `MixedLM`.

use crate::dist::{normal_cdf, normal_quantile};
use crate::regression::{build, Family, RegressionSpec};
use crate::table_one::{format_p, labels, render_grid, TableFormat};
use rustclinica_core::Dataset;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Res<T> = std::result::Result<T, String>;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("mixed.rs");

/// Estimation method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MixedMethod {
    /// Restricted maximum likelihood: unbiased variance components (the default).
    #[default]
    Reml,
    /// Full maximum likelihood: needed to compare models with different fixed effects.
    Ml,
}

/// What to fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixedSpec {
    /// Numeric outcome measured repeatedly.
    pub outcome: String,
    /// Fixed effects (numeric, or categorical and dummy-coded).
    pub fixed: Vec<String>,
    /// The grouping column (patient): one set of random effects per value.
    pub group: String,
    /// A numeric fixed effect that also gets a random slope per group (often time).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub random_slope: Option<String>,
    #[serde(default)]
    pub method: MixedMethod,
    /// Numeric fixed effects to treat as categories.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categorical: Vec<String>,
    /// Reference level per categorical fixed effect (default: the first level).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reference: BTreeMap<String, String>,
}

/// One fixed effect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixedEffect {
    pub name: String,
    /// The column it comes from (`(Intercept)` for the intercept).
    pub term: String,
    pub estimate: f64,
    pub se: f64,
    pub z: f64,
    pub p: f64,
    pub ci_low: f64,
    pub ci_high: f64,
}

/// A variance component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VarianceComponent {
    /// `Intercept`, the random-slope variable, or `Residual`.
    pub name: String,
    pub variance: f64,
    pub sd: f64,
}

/// One group's predicted random effects (BLUPs) with their conditional standard errors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupEffect {
    pub group: String,
    pub n: usize,
    pub intercept: f64,
    pub intercept_se: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_se: Option<f64>,
}

/// An observation of a plotted group with its fitted value (fixed plus random effects).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FittedRow {
    pub group: String,
    /// The plotted variable (the random slope, else the first numeric fixed effect).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    pub y: f64,
    pub fitted: f64,
    pub residual: f64,
}

/// A fitted linear mixed model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixedResult {
    pub spec: MixedSpec,
    pub n_obs: usize,
    pub n_groups: usize,
    /// Observations per group: smallest, mean and largest.
    pub group_size: (usize, f64, usize),
    pub excluded_rows: usize,
    pub fixed: Vec<FixedEffect>,
    /// Random intercept (and slope) and residual variances.
    pub variance_components: Vec<VarianceComponent>,
    /// Correlation of random intercepts and slopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub re_correlation: Option<f64>,
    /// Covariance matrix of the random effects, row-major q × q.
    pub re_covariance: Vec<f64>,
    pub residual_variance: f64,
    /// Intraclass correlation τ² / (τ² + σ²) (random-intercept models only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icc: Option<f64>,
    /// Log-likelihood (restricted for REML).
    pub loglik: f64,
    pub aic: f64,
    pub bic: f64,
    pub converged: bool,
    pub iterations: usize,
    pub groups: Vec<GroupEffect>,
    /// Observations of up to 12 groups spread across the data, for plotting.
    pub rows: Vec<FittedRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot_x: Option<String>,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------------------------------
// Small dense linear algebra (row-major)
// ---------------------------------------------------------------------------------------

fn chol(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                if s.is_nan() || s <= 0.0 {
                    return None;
                }
                l[i * n + i] = s.sqrt();
            } else {
                l[i * n + j] = s / l[j * n + j];
            }
        }
    }
    Some(l)
}

fn chol_solve(l: &[f64], b: &[f64], n: usize) -> Vec<f64> {
    let mut y = b.to_vec();
    for i in 0..n {
        for k in 0..i {
            y[i] -= l[i * n + k] * y[k];
        }
        y[i] /= l[i * n + i];
    }
    for i in (0..n).rev() {
        for k in i + 1..n {
            y[i] -= l[k * n + i] * y[k];
        }
        y[i] /= l[i * n + i];
    }
    y
}

fn chol_logdet(l: &[f64], n: usize) -> f64 {
    (0..n).map(|i| 2.0 * l[i * n + i].ln()).sum()
}

fn chol_inv(l: &[f64], n: usize) -> Vec<f64> {
    let mut inv = vec![0.0; n * n];
    for j in 0..n {
        let mut e = vec![0.0; n];
        e[j] = 1.0;
        let c = chol_solve(l, &e, n);
        for i in 0..n {
            inv[i * n + j] = c[i];
        }
    }
    inv
}

/// `a` (r × k) times `b` (k × c).
fn mul(a: &[f64], b: &[f64], r: usize, k: usize, c: usize) -> Vec<f64> {
    let mut out = vec![0.0; r * c];
    for i in 0..r {
        for t in 0..k {
            let v = a[i * k + t];
            if v != 0.0 {
                for j in 0..c {
                    out[i * c + j] += v * b[t * c + j];
                }
            }
        }
    }
    out
}

fn transpose(a: &[f64], r: usize, c: usize) -> Vec<f64> {
    let mut t = vec![0.0; r * c];
    for i in 0..r {
        for j in 0..c {
            t[j * r + i] = a[i * c + j];
        }
    }
    t
}

// ---------------------------------------------------------------------------------------
// Nelder–Mead
// ---------------------------------------------------------------------------------------

/// Minimise `f` from `x0` with the Nelder–Mead simplex (reflection 1, expansion 2,
/// contraction ½, shrink ½), restarting from the best point until a restart no longer improves
/// it. Returns the minimiser, its value, the evaluations used and whether it converged.
pub fn nelder_mead(
    f: &dyn Fn(&[f64]) -> f64,
    x0: &[f64],
    tol: f64,
    max_eval: usize,
) -> (Vec<f64>, f64, usize, bool) {
    let n = x0.len();
    let mut evals = 0usize;
    let eval = |x: &[f64], evals: &mut usize| {
        *evals += 1;
        let v = f(x);
        if v.is_nan() {
            f64::INFINITY
        } else {
            v
        }
    };
    let mut best = x0.to_vec();
    let mut fbest = eval(&best, &mut evals);
    let mut converged = false;
    for _restart in 0..8 {
        let mut simplex: Vec<Vec<f64>> = vec![best.clone()];
        for i in 0..n {
            let mut x = best.clone();
            x[i] += if x[i].abs() > 1e-8 {
                0.25 * x[i].abs().max(0.05)
            } else {
                0.1
            };
            simplex.push(x);
        }
        let mut fx: Vec<f64> = simplex.iter().map(|x| eval(x, &mut evals)).collect();
        let mut done = false;
        while evals < max_eval {
            let mut order: Vec<usize> = (0..=n).collect();
            order.sort_by(|&a, &b| fx[a].total_cmp(&fx[b]));
            simplex = order.iter().map(|&i| simplex[i].clone()).collect();
            fx = order.iter().map(|&i| fx[i]).collect();
            let spread = (fx[n] - fx[0]).abs();
            let size = simplex[1..]
                .iter()
                .flat_map(|x| x.iter().zip(&simplex[0]).map(|(a, b)| (a - b).abs()))
                .fold(0.0f64, f64::max);
            if spread <= tol * (1.0 + fx[0].abs()) && size <= 1e-8 {
                done = true;
                break;
            }
            let centroid: Vec<f64> = (0..n)
                .map(|j| simplex[..n].iter().map(|x| x[j]).sum::<f64>() / n as f64)
                .collect();
            let at = |t: f64| -> Vec<f64> {
                centroid
                    .iter()
                    .zip(&simplex[n])
                    .map(|(c, w)| c + t * (w - c))
                    .collect()
            };
            let xr = at(-1.0);
            let fr = eval(&xr, &mut evals);
            if fr < fx[0] {
                let xe = at(-2.0);
                let fe = eval(&xe, &mut evals);
                if fe < fr {
                    simplex[n] = xe;
                    fx[n] = fe;
                } else {
                    simplex[n] = xr;
                    fx[n] = fr;
                }
            } else if fr < fx[n - 1] {
                simplex[n] = xr;
                fx[n] = fr;
            } else {
                let (xc, fc) = if fr < fx[n] {
                    let x = at(-0.5);
                    let v = eval(&x, &mut evals);
                    (x, v)
                } else {
                    let x = at(0.5);
                    let v = eval(&x, &mut evals);
                    (x, v)
                };
                if fc < fx[n].min(fr) {
                    simplex[n] = xc;
                    fx[n] = fc;
                } else {
                    for i in 1..=n {
                        simplex[i] = simplex[0]
                            .iter()
                            .zip(&simplex[i])
                            .map(|(a, b)| a + 0.5 * (b - a))
                            .collect();
                        fx[i] = eval(&simplex[i], &mut evals);
                    }
                }
            }
        }
        let k = (0..=n)
            .min_by(|&a, &b| fx[a].total_cmp(&fx[b]))
            .unwrap_or(0);
        let improved = fbest - fx[k];
        if fx[k] <= fbest {
            best = simplex[k].clone();
            fbest = fx[k];
        }
        if !done {
            break;
        }
        if improved <= tol * (1.0 + fbest.abs()) {
            converged = true;
            break;
        }
    }
    (best, fbest, evals, converged)
}

// ---------------------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------------------

/// Per-group cross-products.
struct GroupStats {
    n: usize,
    xtx: Vec<f64>,
    xtz: Vec<f64>,
    ztz: Vec<f64>,
    xty: Vec<f64>,
    zty: Vec<f64>,
    yty: f64,
}

/// The design for a mixed model: row-major `x` (n × p) and `z` (n × q), `y`, and each row's
/// group index.
pub struct MixedDesign {
    pub x: Vec<f64>,
    pub p: usize,
    pub z: Vec<f64>,
    pub q: usize,
    pub y: Vec<f64>,
    pub group: Vec<usize>,
    pub n_groups: usize,
}

/// The estimates of a fitted design.
pub struct LmmFit {
    pub beta: Vec<f64>,
    /// Covariance of `beta`, row-major p × p.
    pub cov_beta: Vec<f64>,
    /// Random-effects covariance, row-major q × q.
    pub g: Vec<f64>,
    pub sigma2: f64,
    pub loglik: f64,
    pub converged: bool,
    pub iterations: usize,
    /// BLUPs per group (q values each) and their conditional covariances (q × q each).
    pub blup: Vec<Vec<f64>>,
    pub blup_cov: Vec<Vec<f64>>,
}

fn lambda(theta: &[f64], q: usize) -> Vec<f64> {
    if q == 1 {
        vec![theta[0]]
    } else {
        vec![theta[0], 0.0, theta[1], theta[2]]
    }
}

struct Profile {
    obj: f64,
    beta: Vec<f64>,
    a: Vec<f64>,
    sigma2: f64,
}

fn profile(
    theta: &[f64],
    st: &[GroupStats],
    p: usize,
    q: usize,
    n: usize,
    reml: bool,
) -> Option<Profile> {
    let l = lambda(theta, q);
    let lt = transpose(&l, q, q);
    let mut a = vec![0.0; p * p];
    let mut c = vec![0.0; p];
    let mut logdet_w = 0.0;
    let mut cache = Vec::with_capacity(st.len());
    for g in st {
        // M = I + Λᵀ ZᵀZ Λ
        let mut m = mul(&lt, &mul(&g.ztz, &l, q, q, q), q, q, q);
        for i in 0..q {
            m[i * q + i] += 1.0;
        }
        let lm = chol(&m, q)?;
        logdet_w += chol_logdet(&lm, q);
        let minv = chol_inv(&lm, q);
        let xzl = mul(&g.xtz, &l, p, q, q); // p × q
        let t = mul(&xzl, &minv, p, q, q); // p × q
        let xzlt = transpose(&xzl, p, q);
        let corr = mul(&t, &xzlt, p, q, p);
        for i in 0..p * p {
            a[i] += g.xtx[i] - corr[i];
        }
        let lzy = mul(&lt, &g.zty, q, q, 1);
        let cc = mul(&t, &lzy, p, q, 1);
        for i in 0..p {
            c[i] += g.xty[i] - cc[i];
        }
        cache.push(minv);
    }
    let la = chol(&a, p)?;
    let beta = chol_solve(&la, &c, p);
    let mut qf = 0.0;
    for (g, minv) in st.iter().zip(&cache) {
        let xb = mul(&g.xtx, &beta, p, p, 1);
        let rr = g.yty - 2.0 * dot(&beta, &g.xty) + dot(&beta, &xb);
        let ztx = transpose(&g.xtz, p, q);
        let zxb = mul(&ztx, &beta, q, p, 1);
        let zr: Vec<f64> = g.zty.iter().zip(&zxb).map(|(a, b)| a - b).collect();
        let u = mul(&lt, &zr, q, q, 1);
        let mu = mul(minv, &u, q, q, 1);
        qf += rr - dot(&u, &mu);
    }
    if qf.is_nan() || qf <= 0.0 {
        return None;
    }
    let (nf, pf) = (n as f64, p as f64);
    let two_pi = 2.0 * std::f64::consts::PI;
    let (obj, sigma2) = if reml {
        let s2 = qf / (nf - pf);
        (
            (nf - pf) * (two_pi * s2).ln() + logdet_w + chol_logdet(&la, p) + (nf - pf),
            s2,
        )
    } else {
        let s2 = qf / nf;
        (nf * (two_pi * s2).ln() + logdet_w + nf, s2)
    };
    Some(Profile {
        obj,
        beta,
        a,
        sigma2,
    })
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// @glassbox:begin fit_lmm
/// Fit a linear mixed model to a design by REML (`reml = true`) or ML.
pub fn fit_lmm(d: &MixedDesign, reml: bool) -> Res<LmmFit> {
    let (p, q) = (d.p, d.q);
    let n = d.y.len();
    if !(q == 1 || q == 2) {
        return Err("one or two random effects per group are supported".into());
    }
    if n <= p + 1 {
        return Err("too few observations for the fixed effects".into());
    }
    if d.n_groups < 3 {
        return Err("a mixed model needs at least three groups".into());
    }
    let mut st: Vec<GroupStats> = (0..d.n_groups)
        .map(|_| GroupStats {
            n: 0,
            xtx: vec![0.0; p * p],
            xtz: vec![0.0; p * q],
            ztz: vec![0.0; q * q],
            xty: vec![0.0; p],
            zty: vec![0.0; q],
            yty: 0.0,
        })
        .collect();
    for i in 0..n {
        let g = &mut st[d.group[i]];
        let x = &d.x[i * p..(i + 1) * p];
        let z = &d.z[i * q..(i + 1) * q];
        let y = d.y[i];
        g.n += 1;
        for a in 0..p {
            for b in 0..p {
                g.xtx[a * p + b] += x[a] * x[b];
            }
            for (b, zb) in z.iter().enumerate() {
                g.xtz[a * q + b] += x[a] * zb;
            }
            g.xty[a] += x[a] * y;
        }
        for a in 0..q {
            for b in 0..q {
                g.ztz[a * q + b] += z[a] * z[b];
            }
            g.zty[a] += z[a] * y;
        }
        g.yty += y * y;
    }
    let obj = |th: &[f64]| profile(th, &st, p, q, n, reml).map_or(f64::INFINITY, |r| r.obj);
    let starts: Vec<Vec<f64>> = if q == 1 {
        vec![vec![1.0], vec![0.1]]
    } else {
        vec![vec![1.0, 0.0, 0.5], vec![0.2, 0.0, 0.05]]
    };
    let mut best: Option<(Vec<f64>, f64, usize, bool)> = None;
    let mut iterations = 0;
    for s in &starts {
        let r = nelder_mead(&obj, s, 1e-12, 4000 * (q * (q + 1) / 2));
        iterations += r.2;
        if best.as_ref().is_none_or_compat(|b| r.1 < b.1) {
            best = Some(r);
        }
    }
    let (theta, _, _, converged) = best.ok_or("the optimiser did not start")?;
    let pr = profile(&theta, &st, p, q, n, reml).ok_or("the model could not be fitted")?;
    let la = chol(&pr.a, p).ok_or("the fixed effects are collinear")?;
    let ainv = chol_inv(&la, p);
    let cov_beta: Vec<f64> = ainv.iter().map(|v| v * pr.sigma2).collect();
    let l = lambda(&theta, q);
    let lt = transpose(&l, q, q);
    let llt = mul(&l, &lt, q, q, q);
    let g: Vec<f64> = llt.iter().map(|v| v * pr.sigma2).collect();
    let mut blup = Vec::with_capacity(st.len());
    let mut blup_cov = Vec::with_capacity(st.len());
    for gs in &st {
        let mut m = mul(&lt, &mul(&gs.ztz, &l, q, q, q), q, q, q);
        for i in 0..q {
            m[i * q + i] += 1.0;
        }
        let lm = chol(&m, q).ok_or("numerical failure in the random effects")?;
        let minv = chol_inv(&lm, q);
        let ztx = transpose(&gs.xtz, p, q);
        let zxb = mul(&ztx, &pr.beta, q, p, 1);
        let zr: Vec<f64> = gs.zty.iter().zip(&zxb).map(|(a, b)| a - b).collect();
        let u = mul(&lt, &zr, q, q, 1);
        let b = mul(&l, &mul(&minv, &u, q, q, 1), q, q, 1);
        let cv = mul(&l, &mul(&minv, &lt, q, q, q), q, q, q);
        blup.push(b);
        blup_cov.push(cv.iter().map(|v| v * pr.sigma2).collect());
    }
    Ok(LmmFit {
        beta: pr.beta,
        cov_beta,
        g,
        sigma2: pr.sigma2,
        loglik: -0.5 * pr.obj,
        converged,
        iterations,
        blup,
        blup_cov,
    })
}
// @glassbox:end fit_lmm

/// `Option::is_none_or` for the MSRV.
trait IsNoneOr<T> {
    fn is_none_or_compat(&self, f: impl FnOnce(&T) -> bool) -> bool;
}
impl<T> IsNoneOr<T> for Option<T> {
    fn is_none_or_compat(&self, f: impl FnOnce(&T) -> bool) -> bool {
        match self {
            None => true,
            Some(v) => f(v),
        }
    }
}

/// Fit a mixed model to dataset columns. Rows missing the outcome, a fixed effect or the
/// group are left out (complete cases).
pub fn mixed_model(d: &Dataset, spec: &MixedSpec) -> Res<MixedResult> {
    if spec.fixed.iter().any(|f| f == &spec.group) {
        return Err("the group column cannot also be a fixed effect".into());
    }
    let mut fixed = spec.fixed.clone();
    let mut notes = Vec::new();
    if let Some(s) = &spec.random_slope {
        if !fixed.contains(s) {
            fixed.push(s.clone());
            notes.push(format!(
                "'{s}' has a random slope, so it was added as a fixed effect too."
            ));
        }
        if spec.categorical.contains(s) {
            return Err(format!("the random slope '{s}' must be numeric"));
        }
    }
    let rs = RegressionSpec {
        outcome: spec.outcome.clone(),
        predictors: fixed.clone(),
        family: Family::Linear,
        positive_level: None,
        exposure: None,
        categorical: spec.categorical.clone(),
        reference: spec.reference.clone(),
    };
    // The group must be present too.
    let gcol = d.column(&spec.group).map_err(|e| e.to_string())?;
    let glab = labels(gcol);
    let present: Vec<Option<f64>> = glab.iter().map(|v| v.as_ref().map(|_| 1.0)).collect();
    let (design, _) = build(d, &rs, &[&present])?;
    let n = design.y.len();
    let p = design.p;
    // Group indices in order of first appearance.
    let mut names: Vec<String> = Vec::new();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    let mut group = Vec::with_capacity(n);
    for &i in &design.index {
        let key = glab[i].clone().unwrap_or_default();
        let k = *index.entry(key.clone()).or_insert_with(|| {
            names.push(key);
            names.len() - 1
        });
        group.push(k);
    }
    let slope_col = spec
        .random_slope
        .as_ref()
        .and_then(|s| design.names.iter().position(|n| n == s));
    if spec.random_slope.is_some() && slope_col.is_none() {
        return Err("the random slope must be a numeric column".into());
    }
    let q = 1 + usize::from(slope_col.is_some());
    let mut z = Vec::with_capacity(n * q);
    for i in 0..n {
        z.push(1.0);
        if let Some(c) = slope_col {
            z.push(design.x[i * p + c]);
        }
    }
    let md = MixedDesign {
        x: design.x.clone(),
        p,
        z,
        q,
        y: design.y.clone(),
        group: group.clone(),
        n_groups: names.len(),
    };
    let fit = fit_lmm(&md, spec.method == MixedMethod::Reml)?;
    let zc = normal_quantile(0.975);
    let fixed_effects: Vec<FixedEffect> = (0..p)
        .map(|j| {
            let est = fit.beta[j];
            let se = fit.cov_beta[j * p + j].max(0.0).sqrt();
            let zv = est / se;
            FixedEffect {
                name: design.names[j].clone(),
                term: design.terms[j].clone(),
                estimate: est,
                se,
                z: zv,
                p: 2.0 * (1.0 - normal_cdf(zv.abs())),
                ci_low: est - zc * se,
                ci_high: est + zc * se,
            }
        })
        .collect();
    let mut vc = vec![VarianceComponent {
        name: "Intercept".into(),
        variance: fit.g[0],
        sd: fit.g[0].max(0.0).sqrt(),
    }];
    let mut re_correlation = None;
    if q == 2 {
        let s = spec.random_slope.clone().unwrap_or_default();
        vc.push(VarianceComponent {
            name: s,
            variance: fit.g[3],
            sd: fit.g[3].max(0.0).sqrt(),
        });
        let den = (fit.g[0] * fit.g[3]).sqrt();
        re_correlation = (den > 0.0).then(|| fit.g[1] / den);
    }
    vc.push(VarianceComponent {
        name: "Residual".into(),
        variance: fit.sigma2,
        sd: fit.sigma2.sqrt(),
    });
    let icc = (q == 1).then(|| fit.g[0] / (fit.g[0] + fit.sigma2));
    let k = (p + q * (q + 1) / 2 + 1) as f64;
    let aic = -2.0 * fit.loglik + 2.0 * k;
    let bic = -2.0 * fit.loglik + k * (n as f64).ln();
    let mut sizes = vec![0usize; names.len()];
    for &g in &group {
        sizes[g] += 1;
    }
    let groups: Vec<GroupEffect> = names
        .iter()
        .enumerate()
        .map(|(i, name)| GroupEffect {
            group: name.clone(),
            n: sizes[i],
            intercept: fit.blup[i][0],
            intercept_se: fit.blup_cov[i][0].max(0.0).sqrt(),
            slope: (q == 2).then(|| fit.blup[i][1]),
            slope_se: (q == 2).then(|| fit.blup_cov[i][3].max(0.0).sqrt()),
        })
        .collect();
    // Rows of up to 12 groups spread across the data, for plots.
    let plot_col = slope_col.or_else(|| (1..p).find(|&j| design.levels[j].is_none()));
    let shown: Vec<usize> = if names.len() <= 12 {
        (0..names.len()).collect()
    } else {
        (0..12).map(|k| k * (names.len() - 1) / 11).collect()
    };
    let mut rows = Vec::new();
    for (i, &g) in group.iter().enumerate().take(n) {
        if !shown.contains(&g) {
            continue;
        }
        let x = &design.x[i * p..(i + 1) * p];
        let mut f = dot(x, &fit.beta) + fit.blup[g][0];
        if let Some(c) = slope_col {
            f += fit.blup[g][1] * x[c];
        }
        rows.push(FittedRow {
            group: names[g].clone(),
            x: plot_col.map(|c| x[c]),
            y: design.y[i],
            fitted: f,
            residual: design.y[i] - f,
        });
    }
    if design.n_excluded > 0 {
        notes.push(format!(
            "{} row(s) with a missing outcome, fixed effect or group were left out (complete cases).",
            design.n_excluded
        ));
    }
    if fit.g[0] < 1e-8 * fit.sigma2 {
        notes.push("The random-intercept variance was estimated at (or near) zero: the groups do not differ beyond what the fixed effects explain, and an ordinary regression gives the same fixed effects.".into());
    }
    if let Some(r) = re_correlation {
        if r.abs() > 0.99 {
            notes.push("The random intercept and slope are almost perfectly correlated: the random-effects structure is probably too rich for these data (a singular fit).".into());
        }
    }
    if !fit.converged {
        notes.push(
            "The optimiser stopped before meeting its convergence tolerance; check the estimates."
                .into(),
        );
    }
    if spec.method == MixedMethod::Reml {
        notes.push("REML log-likelihoods, AIC and BIC compare only models with the same fixed effects; refit with ML to compare fixed effects.".into());
    }
    if names.len() < 50 {
        notes.push(format!("Only {} groups: Wald z tests and intervals assume many groups and are too narrow with few (no Kenward–Roger or Satterthwaite correction).", names.len()));
    }
    Ok(MixedResult {
        spec: spec.clone(),
        n_obs: n,
        n_groups: names.len(),
        group_size: (
            sizes.iter().copied().min().unwrap_or(0),
            n as f64 / names.len() as f64,
            sizes.iter().copied().max().unwrap_or(0),
        ),
        excluded_rows: design.n_excluded,
        fixed: fixed_effects,
        variance_components: vc,
        re_correlation,
        re_covariance: fit.g,
        residual_variance: fit.sigma2,
        icc,
        loglik: fit.loglik,
        aic,
        bic,
        converged: fit.converged,
        iterations: fit.iterations,
        groups,
        rows,
        plot_x: plot_col.map(|c| design.names[c].clone()),
        notes,
    })
}

fn num(x: f64) -> String {
    let a = x.abs();
    if a != 0.0 && !(1e-3..1e5).contains(&a) {
        format!("{x:.3e}")
    } else {
        format!("{x:.3}")
    }
}

/// The model as a publication table: fixed effects, random effects and fit.
pub fn render_mixed(r: &MixedResult, format: TableFormat) -> String {
    let head: Vec<String> = ["", "Estimate (95% CI)", "SE", "z", "p"]
        .map(String::from)
        .to_vec();
    let mut rows: Vec<(bool, Vec<String>)> = Vec::new();
    let blank = |s: &str| {
        vec![
            s.to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ]
    };
    rows.push((false, blank("Fixed effects")));
    for f in &r.fixed {
        rows.push((
            true,
            vec![
                f.name.clone(),
                format!(
                    "{} ({} to {})",
                    num(f.estimate),
                    num(f.ci_low),
                    num(f.ci_high)
                ),
                num(f.se),
                format!("{:.2}", f.z),
                format_p(f.p),
            ],
        ));
    }
    rows.push((false, blank(&format!("Random effects ({})", r.spec.group))));
    for v in &r.variance_components {
        let label = if v.name == "Residual" {
            "Residual SD".to_string()
        } else {
            format!("SD of {}", v.name)
        };
        rows.push((
            true,
            vec![
                label,
                num(v.sd),
                String::new(),
                String::new(),
                String::new(),
            ],
        ));
    }
    if let Some(c) = r.re_correlation {
        rows.push((
            true,
            vec![
                "Correlation of intercept and slope".into(),
                format!("{c:.3}"),
                String::new(),
                String::new(),
                String::new(),
            ],
        ));
    }
    if let Some(i) = r.icc {
        rows.push((
            true,
            vec![
                "Intraclass correlation".into(),
                format!("{i:.3}"),
                String::new(),
                String::new(),
                String::new(),
            ],
        ));
    }
    rows.push((false, blank("Fit")));
    let m = match r.spec.method {
        MixedMethod::Reml => "REML",
        MixedMethod::Ml => "ML",
    };
    for (k, v) in [
        ("Observations".to_string(), r.n_obs.to_string()),
        (format!("Groups ({})", r.spec.group), r.n_groups.to_string()),
        (
            "Observations per group".to_string(),
            format!(
                "{} to {} (mean {:.1})",
                r.group_size.0, r.group_size.2, r.group_size.1
            ),
        ),
        (format!("Log-likelihood ({m})"), format!("{:.2}", r.loglik)),
        ("AIC".to_string(), format!("{:.1}", r.aic)),
        ("BIC".to_string(), format!("{:.1}", r.bic)),
    ] {
        rows.push((
            true,
            vec![k, v, String::new(), String::new(), String::new()],
        ));
    }
    let random = match &r.spec.random_slope {
        Some(s) => format!("random intercept and slope on {s} per {}", r.spec.group),
        None => format!("random intercept per {}", r.spec.group),
    };
    render_grid(
        &head,
        &rows,
        &[format!(
            "Linear mixed model of {} ({m}), {random}. Wald z tests and 95% intervals.",
            r.spec.outcome
        )],
        &format!("Mixed-effects model of {}", r.spec.outcome),
        format,
    )
}

/// The model as Markdown, with its notes.
pub fn mixed_markdown(r: &MixedResult) -> String {
    let mut out = format!("## Mixed-effects model of {}\n\n", r.spec.outcome);
    for n in &r.notes {
        out.push_str(&format!("> {n}\n\n"));
    }
    out.push_str(&render_mixed(r, TableFormat::Markdown));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_core::Column;

    mod reference {
        include!("reference_mixed.rs");
    }
    use reference::*;

    fn data() -> Dataset {
        let n = DATA_G.len();
        Dataset::new(
            vec!["g".into(), "t".into(), "trt".into(), "y".into()],
            vec![
                Column::Categorical(DATA_G.iter().map(|g| Some(format!("p{g}"))).collect()),
                Column::Numeric(DATA_T.iter().map(|v| Some(*v)).collect()),
                Column::Numeric(DATA_TRT.iter().map(|v| Some(*v)).collect()),
                Column::Numeric(DATA_Y.iter().map(|v| Some(*v)).collect()),
            ],
            (0..n).collect(),
        )
        .unwrap()
    }

    fn close(a: f64, b: f64, tol: f64, what: &str) {
        assert!(
            (a - b).abs() <= tol * b.abs().max(1.0),
            "{what}: {a} vs {b}"
        );
    }

    fn check(slope: bool, method: MixedMethod, r: &[f64]) {
        // r: fe(3), gls se(3), cov_re (q*q), scale, llf
        let spec = MixedSpec {
            outcome: "y".into(),
            fixed: vec!["t".into(), "trt".into()],
            group: "g".into(),
            random_slope: slope.then(|| "t".into()),
            method,
            categorical: vec![],
            reference: BTreeMap::new(),
        };
        let m = mixed_model(&data(), &spec).unwrap();
        let what = format!("{method:?} slope={slope}");
        for j in 0..3 {
            close(m.fixed[j].estimate, r[j], 1e-5, &format!("{what} beta{j}"));
            close(m.fixed[j].se, r[3 + j], 1e-4, &format!("{what} se{j}"));
        }
        let q = if slope { 2 } else { 1 };
        for k in 0..q * q {
            close(m.re_covariance[k], r[6 + k], 2e-4, &format!("{what} G{k}"));
        }
        close(
            m.residual_variance,
            r[6 + q * q],
            1e-4,
            &format!("{what} scale"),
        );
        close(m.loglik, r[7 + q * q], 1e-8, &format!("{what} loglik"));
        assert!(m.converged, "{what}");
        assert_eq!(m.n_groups, 30);
    }

    #[test]
    fn matches_statsmodels_mixedlm() {
        check(false, MixedMethod::Reml, &REML_INTERCEPT);
        check(true, MixedMethod::Reml, &REML_SLOPE);
        check(false, MixedMethod::Ml, &ML_INTERCEPT);
        check(true, MixedMethod::Ml, &ML_SLOPE);
    }

    #[test]
    fn icc_blups_and_table() {
        let spec = MixedSpec {
            outcome: "y".into(),
            fixed: vec!["trt".into()],
            group: "g".into(),
            random_slope: Some("t".into()),
            method: MixedMethod::Reml,
            categorical: vec!["trt".into()],
            reference: BTreeMap::new(),
        };
        let m = mixed_model(&data(), &spec).unwrap();
        // The slope variable was added as a fixed effect; trt was dummy-coded.
        assert_eq!(m.fixed.len(), 3);
        assert!(m.fixed[1].name.starts_with("trt: 1"));
        assert_eq!(m.groups.len(), 30);
        assert!(m
            .groups
            .iter()
            .all(|g| g.slope.is_some() && g.intercept_se > 0.0));
        // BLUPs average about zero.
        let mean: f64 = m.groups.iter().map(|g| g.intercept).sum::<f64>() / 30.0;
        assert!(mean.abs() < 0.2, "{mean}");
        assert_eq!(m.plot_x.as_deref(), Some("t"));
        assert!(!m.rows.is_empty());
        let md = mixed_markdown(&m);
        assert!(md.contains("| Fixed effects |"), "{md}");
        let ri = mixed_model(
            &data(),
            &MixedSpec {
                random_slope: None,
                ..spec
            },
        )
        .unwrap();
        let icc = ri.icc.unwrap();
        let g = ri.re_covariance[0];
        assert!((icc - g / (g + ri.residual_variance)).abs() < 1e-12);
    }

    #[test]
    fn nelder_mead_finds_the_rosenbrock_minimum() {
        let f = |x: &[f64]| (1.0 - x[0]).powi(2) + 100.0 * (x[1] - x[0] * x[0]).powi(2);
        let (x, fx, _, ok) = nelder_mead(&f, &[-1.2, 1.0], 1e-14, 20000);
        assert!(ok && fx < 1e-10, "{x:?} {fx}");
        assert!((x[0] - 1.0).abs() < 1e-4 && (x[1] - 1.0).abs() < 1e-4);
    }
}
