//! Regression models for clinical research: linear (ordinary least squares),
//! logistic (odds ratios) and Poisson (rate ratios, with an optional exposure).
//!
//! Every model reports coefficients with standard errors, test statistics,
//! p-values and 95% confidence intervals (exponentiated for logistic and
//! Poisson models), a test for each term (partial F for linear models,
//! likelihood ratio for the others), overall fit and diagnostics:
//!
//! * **Linear:** R², adjusted R², overall F, Breusch–Pagan (Koenker) for
//!   heteroscedasticity, Shapiro–Wilk of the residuals, variance inflation
//!   factors and Cook's distance.
//! * **Logistic:** likelihood-ratio test against the null model, McFadden's
//!   pseudo-R², the c-statistic, the Brier score, Hosmer–Lemeshow,
//!   events per parameter and a check for separation.
//! * **Poisson:** likelihood-ratio test, deviance and Pearson dispersion with
//!   an overdispersion check.
//!
//! Rows with a missing outcome or predictor are left out (complete-case
//! analysis) and counted. Categorical predictors are dummy-coded against a
//! reference level, which is the first level unless one is given.

use crate::dist::{chi2_sf, f_sf, normal_quantile, t_quantile, t_two_sided};
use crate::table_one::{labels, ordered_levels};
use crate::tests::{shapiro_wilk, Estimate, TestResult};
use rustclinica_core::math::{exp, ln};
use rustclinica_core::{Column, Dataset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The model family (outcome distribution and canonical link).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// Continuous outcome, identity link (ordinary least squares).
    #[default]
    Linear,
    /// Binary outcome, logit link: odds ratios.
    Logistic,
    /// Count outcome, log link: rate ratios.
    Poisson,
}

/// What to fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegressionSpec {
    pub outcome: String,
    pub predictors: Vec<String>,
    #[serde(default)]
    pub family: Family,
    /// Logistic: the outcome value counted as the event (default: the last level).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positive_level: Option<String>,
    /// Poisson: a column of person-time or other exposure; its log is the offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure: Option<String>,
    /// Numeric predictors to treat as categories (dummy-coded).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categorical: Vec<String>,
    /// Reference level per categorical predictor (default: the first level).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reference: BTreeMap<String, String>,
}

/// One model coefficient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Coefficient {
    /// Display name, e.g. `age` or `sex: M (vs F)`.
    pub name: String,
    /// The predictor (term) it belongs to; `(Intercept)` for the intercept.
    pub term: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    pub estimate: f64,
    pub std_error: f64,
    /// t (linear) or z (Wald, logistic and Poisson).
    pub statistic: f64,
    pub p_value: f64,
    pub ci: (f64, f64),
    /// exp(estimate) and its interval: odds ratio or rate ratio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio: Option<Estimate>,
}

/// A test of one predictor (all its dummy columns together).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TermTest {
    pub term: String,
    pub df: usize,
    /// `F` (partial F-test) or `LR χ²` (likelihood ratio).
    pub statistic_name: String,
    pub statistic: f64,
    pub p_value: f64,
}

/// Overall fit statistics. Fields that do not apply to a family are absent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelFit {
    pub log_likelihood: f64,
    pub aic: f64,
    pub bic: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r_squared: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adj_r_squared: Option<f64>,
    /// Residual standard error (linear).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sigma: Option<f64>,
    /// Overall test: F (linear) or likelihood ratio against the intercept-only model.
    pub overall: TermTest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deviance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub null_deviance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pseudo_r_squared: Option<f64>,
    /// Pearson χ² / residual df (Poisson; 1 when there is no overdispersion).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispersion: Option<f64>,
    /// Area under the ROC curve of the fitted probabilities (logistic).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c_statistic: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brier: Option<f64>,
    pub residual_df: usize,
    pub iterations: usize,
    pub converged: bool,
}

/// Observed and expected events in one risk group (Hosmer–Lemeshow table).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationGroup {
    pub n: usize,
    pub mean_predicted: f64,
    pub observed: f64,
    pub expected: f64,
}

/// Influence summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Influence {
    pub max_cooks_distance: f64,
    /// Rows with Cook's distance above 4 / n.
    pub n_influential: usize,
    /// Source row ids of the most influential rows (up to 10), largest first.
    pub top_rows: Vec<(usize, f64)>,
    pub max_leverage: f64,
}

/// A fitted regression model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegressionResult {
    pub family: Family,
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positive_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure: Option<String>,
    /// Rows used (complete cases) and rows left out for missing values.
    pub n: usize,
    pub n_excluded: usize,
    /// Events (logistic) or total count (Poisson).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<f64>,
    pub coefficients: Vec<Coefficient>,
    pub term_tests: Vec<TermTest>,
    pub fit: ModelFit,
    /// Assumption and fit tests (Breusch–Pagan, Shapiro–Wilk of residuals, Hosmer–Lemeshow, dispersion).
    pub diagnostics: Vec<TestResult>,
    /// Variance inflation factor per predictor column.
    pub vif: Vec<(String, f64)>,
    pub influence: Influence,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calibration: Vec<CalibrationGroup>,
    /// Fitted value and residual (raw for linear, Pearson otherwise), at most 1,500 rows.
    pub residuals: Vec<(f64, f64)>,
    /// Normal quantile and sorted standardised residual, at most 400 points (linear).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qq: Vec<(f64, f64)>,
    pub notes: Vec<String>,
}

type Res<T> = std::result::Result<T, String>;

// ---------------------------------------------------------------- linear algebra

/// Cholesky factor (lower, row-major) of a symmetric positive-definite matrix.
fn cholesky(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                if s <= 1e-12 * a[i * n + i].abs().max(1e-300) {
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

fn chol_inverse(l: &[f64], n: usize) -> Vec<f64> {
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

/// Weighted cross-products X'WX and X'Wz (row-major X with p columns).
fn cross(x: &[f64], p: usize, w: &[f64], z: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = w.len();
    let mut a = vec![0.0; p * p];
    let mut b = vec![0.0; p];
    for i in 0..n {
        let row = &x[i * p..(i + 1) * p];
        for j in 0..p {
            let wj = w[i] * row[j];
            b[j] += wj * z[i];
            for k in 0..=j {
                a[j * p + k] += wj * row[k];
            }
        }
    }
    for j in 0..p {
        for k in 0..j {
            a[k * p + j] = a[j * p + k];
        }
    }
    (a, b)
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// ---------------------------------------------------------------- design matrix

pub(crate) struct Design {
    /// Row-major n × p, first column the intercept.
    pub(crate) x: Vec<f64>,
    pub(crate) p: usize,
    pub(crate) names: Vec<String>,
    pub(crate) terms: Vec<String>,
    pub(crate) levels: Vec<Option<String>>,
    pub(crate) y: Vec<f64>,
    pub(crate) offset: Vec<f64>,
    /// Source row ids (1-based rows of the imported file).
    pub(crate) rows: Vec<usize>,
    /// Dataset row indices of the rows used.
    pub(crate) index: Vec<usize>,
    pub(crate) n_excluded: usize,
}

enum Pred {
    Numeric(Vec<Option<f64>>),
    Factor(Vec<Option<String>>, Vec<String>),
}

/// Build the design matrix. `require` lists extra columns that must be present for a row
/// to be used (for example a survival event indicator).
pub(crate) fn build(
    d: &Dataset,
    s: &RegressionSpec,
    require: &[&[Option<f64>]],
) -> Res<(Design, Option<String>)> {
    if s.predictors.is_empty() {
        return Err("a regression needs at least one predictor".into());
    }
    if s.predictors.iter().any(|p| p == &s.outcome) {
        return Err("the outcome cannot also be a predictor".into());
    }
    let col = |name: &str| d.column(name).map_err(|e| e.to_string());
    let oc = col(&s.outcome)?;
    // Outcome as numbers, with a missing marker.
    let mut positive = None;
    let y_raw: Vec<Option<f64>> = match s.family {
        Family::Logistic => {
            let lab = labels(oc);
            let lv = ordered_levels(&lab);
            if lv.len() != 2 {
                return Err(format!(
                    "logistic regression needs a binary outcome; '{}' has {} distinct values",
                    s.outcome,
                    lv.len()
                ));
            }
            let pos = s.positive_level.clone().unwrap_or_else(|| lv[1].clone());
            if !lv.contains(&pos) {
                return Err(format!("'{pos}' is not a value of '{}'", s.outcome));
            }
            positive = Some(pos.clone());
            lab.iter()
                .map(|v| v.as_ref().map(|v| if *v == pos { 1.0 } else { 0.0 }))
                .collect()
        }
        _ => match oc {
            Column::Numeric(v) => v.clone(),
            Column::Categorical(_) => {
                return Err(format!(
                    "'{}' is categorical; a {} model needs a numeric outcome",
                    s.outcome,
                    if s.family == Family::Linear {
                        "linear"
                    } else {
                        "Poisson"
                    }
                ))
            }
        },
    };
    if s.family == Family::Poisson && y_raw.iter().flatten().any(|v| *v < 0.0 || v.fract() != 0.0) {
        return Err(format!(
            "Poisson regression needs non-negative whole-number counts in '{}'",
            s.outcome
        ));
    }
    let exposure: Option<Vec<Option<f64>>> = match (&s.exposure, s.family) {
        (Some(e), Family::Poisson) => match col(e)? {
            Column::Numeric(v) => Some(v.clone()),
            _ => return Err(format!("exposure '{e}' must be numeric")),
        },
        (Some(_), _) => return Err("an exposure applies only to Poisson regression".into()),
        _ => None,
    };
    let mut preds = Vec::new();
    for p in &s.predictors {
        let c = col(p)?;
        let as_factor = matches!(c, Column::Categorical(_)) || s.categorical.contains(p);
        if as_factor {
            let lab = labels(c);
            let mut lv = ordered_levels(&lab);
            if lv.len() < 2 {
                return Err(format!("predictor '{p}' has fewer than two values"));
            }
            if lv.len() > 20 {
                return Err(format!(
                    "predictor '{p}' has {} categories; group them first (at most 20)",
                    lv.len()
                ));
            }
            if let Some(r) = s.reference.get(p) {
                let i = lv
                    .iter()
                    .position(|l| l == r)
                    .ok_or_else(|| format!("reference '{r}' is not a value of '{p}'"))?;
                let r = lv.remove(i);
                lv.insert(0, r);
            }
            preds.push(Pred::Factor(lab, lv));
        } else if let Column::Numeric(v) = c {
            preds.push(Pred::Numeric(v.clone()));
        }
    }
    let n_all = d.n_rows();
    let mut names = vec!["(Intercept)".to_string()];
    let mut terms = vec!["(Intercept)".to_string()];
    let mut levels = vec![None];
    for (name, pr) in s.predictors.iter().zip(&preds) {
        match pr {
            Pred::Numeric(_) => {
                names.push(name.clone());
                terms.push(name.clone());
                levels.push(None);
            }
            Pred::Factor(_, lv) => {
                for l in &lv[1..] {
                    names.push(format!("{name}: {l} (vs {})", lv[0]));
                    terms.push(name.clone());
                    levels.push(Some(l.clone()));
                }
            }
        }
    }
    let p = names.len();
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut offset = Vec::new();
    let mut rows = Vec::new();
    let mut index = Vec::new();
    'rows: for i in 0..n_all {
        let Some(yi) = y_raw[i] else { continue };
        if require.iter().any(|r| r[i].is_none()) {
            continue;
        }
        let off = match &exposure {
            Some(e) => match e[i] {
                Some(v) if v > 0.0 => ln(v),
                _ => continue,
            },
            None => 0.0,
        };
        let mut row = vec![1.0];
        for pr in &preds {
            match pr {
                Pred::Numeric(v) => match v[i] {
                    Some(v) => row.push(v),
                    None => continue 'rows,
                },
                Pred::Factor(lab, lv) => match &lab[i] {
                    Some(l) => {
                        for level in &lv[1..] {
                            row.push(if l == level { 1.0 } else { 0.0 });
                        }
                    }
                    None => continue 'rows,
                },
            }
        }
        x.extend(row);
        y.push(yi);
        offset.push(off);
        rows.push(d.row_ids()[i]);
        index.push(i);
    }
    let n = y.len();
    if n <= p {
        return Err(format!("{n} complete rows are too few for {p} parameters"));
    }
    Ok((
        Design {
            x,
            p,
            names,
            terms,
            levels,
            y,
            offset,
            rows,
            index,
            n_excluded: n_all - n,
        },
        positive,
    ))
}

/// Keep only the given columns of a design.
fn subset(x: &[f64], p: usize, keep: &[usize]) -> Vec<f64> {
    let n = x.len() / p;
    let mut out = Vec::with_capacity(n * keep.len());
    for i in 0..n {
        for &j in keep {
            out.push(x[i * p + j]);
        }
    }
    out
}

// ---------------------------------------------------------------- fitting

struct Fit {
    beta: Vec<f64>,
    /// Unscaled covariance: (X'WX)⁻¹.
    cov: Vec<f64>,
    mu: Vec<f64>,
    weights: Vec<f64>,
    loglik: f64,
    deviance: f64,
    iterations: usize,
    converged: bool,
}

fn ln_factorial(k: f64) -> f64 {
    crate::dist::ln_gamma(k + 1.0)
}

fn xlogy(x: f64, y: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x * ln(y)
    }
}

fn fit(x: &[f64], p: usize, y: &[f64], offset: &[f64], family: Family) -> Res<Fit> {
    let n = y.len();
    let singular = || {
        "the predictors are collinear (or a category has no rows): the model cannot be estimated"
            .to_string()
    };
    if family == Family::Linear {
        let w = vec![1.0; n];
        let (a, b) = cross(x, p, &w, y);
        let l = cholesky(&a, p).ok_or_else(singular)?;
        let beta = chol_solve(&l, &b, p);
        let mu: Vec<f64> = (0..n).map(|i| dot(&x[i * p..(i + 1) * p], &beta)).collect();
        let rss: f64 = y.iter().zip(&mu).map(|(a, b)| (a - b) * (a - b)).sum();
        let nf = n as f64;
        let loglik = -nf / 2.0 * (ln(2.0 * std::f64::consts::PI) + ln(rss / nf) + 1.0);
        return Ok(Fit {
            beta,
            cov: chol_inverse(&l, p),
            mu,
            weights: w,
            loglik,
            deviance: rss,
            iterations: 1,
            converged: true,
        });
    }
    let ybar = y.iter().sum::<f64>() / n as f64;
    // Starting values as in statsmodels' GLM: the average of y and its mean.
    let mut mu: Vec<f64> = y.iter().map(|&v| (v + ybar) / 2.0).collect();
    let mut eta: Vec<f64> = mu
        .iter()
        .zip(offset)
        .map(|(&m, &o)| match family {
            Family::Logistic => ln(m / (1.0 - m)),
            _ => ln(m) - o,
        })
        .collect();
    let mut beta = vec![0.0; p];
    let mut last_dev = f64::INFINITY;
    let mut converged = false;
    let mut iterations = 0;
    let mut l = vec![];
    let mut w = vec![0.0; n];
    for it in 1..=100 {
        iterations = it;
        let mut z = vec![0.0; n];
        for i in 0..n {
            let (wi, zi) = match family {
                Family::Logistic => {
                    let v = (mu[i] * (1.0 - mu[i])).max(1e-12);
                    (v, eta[i] + (y[i] - mu[i]) / v)
                }
                _ => {
                    let v = mu[i].max(1e-12);
                    (v, eta[i] + (y[i] - mu[i]) / v)
                }
            };
            w[i] = wi;
            z[i] = zi;
        }
        let (a, b) = cross(x, p, &w, &z);
        l = cholesky(&a, p).ok_or_else(singular)?;
        beta = chol_solve(&l, &b, p);
        for i in 0..n {
            eta[i] = dot(&x[i * p..(i + 1) * p], &beta);
            mu[i] = match family {
                Family::Logistic => {
                    let e = eta[i].clamp(-35.0, 35.0);
                    1.0 / (1.0 + exp(-e))
                }
                _ => exp((eta[i] + offset[i]).min(700.0)),
            };
        }
        let dev = deviance(y, &mu, family);
        if (dev - last_dev).abs() <= 1e-10 * (dev.abs() + 0.1) {
            converged = true;
            break;
        }
        last_dev = dev;
    }
    // Final weights at the solution, for the covariance.
    for i in 0..n {
        w[i] = match family {
            Family::Logistic => (mu[i] * (1.0 - mu[i])).max(1e-300),
            _ => mu[i].max(1e-300),
        };
    }
    let (a, _) = cross(x, p, &w, &vec![0.0; n]);
    if let Some(l2) = cholesky(&a, p) {
        l = l2;
    }
    let loglik = loglik(y, &mu, family);
    Ok(Fit {
        beta,
        cov: chol_inverse(&l, p),
        deviance: deviance(y, &mu, family),
        mu,
        weights: w,
        loglik,
        iterations,
        converged,
    })
}

/// A model fitted directly on a design matrix, without the diagnostics of [`regression`]: for
/// fitting the same model many times (for example once per protein).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatrixFit {
    pub beta: Vec<f64>,
    /// Standard errors: σ²(X'X)⁻¹ for linear, (X'WX)⁻¹ for logistic and Poisson.
    pub std_error: Vec<f64>,
    pub residual_df: usize,
    /// Residual standard error (linear).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sigma: Option<f64>,
    pub deviance: f64,
    pub converged: bool,
    pub iterations: usize,
    /// Logistic: some fitted probabilities are within 1e-8 of 0 or 1 (compare R's glm warning
    /// "fitted probabilities numerically 0 or 1 occurred"), a sign of complete or quasi-complete
    /// separation; estimates and standard errors are unreliable.
    pub separation: bool,
}

impl MatrixFit {
    /// Two-sided p-value of coefficient `k`: t on the residual df (linear) or Wald z.
    pub fn p_value(&self, k: usize, family: Family) -> f64 {
        let stat = self.beta[k] / self.std_error[k];
        match family {
            Family::Linear => crate::dist::t_two_sided(stat, self.residual_df as f64),
            _ => 2.0 * (1.0 - crate::dist::normal_cdf(stat.abs())),
        }
    }
    /// Two-sided `level` confidence interval of coefficient `k` (t or normal quantile).
    pub fn ci(&self, k: usize, family: Family, level: f64) -> (f64, f64) {
        let q = match family {
            Family::Linear => crate::dist::t_quantile(0.5 + level / 2.0, self.residual_df as f64),
            _ => crate::dist::normal_quantile(0.5 + level / 2.0),
        };
        (
            self.beta[k] - q * self.std_error[k],
            self.beta[k] + q * self.std_error[k],
        )
    }
}

/// Fit a linear, logistic or Poisson model (no offset) on a row-major `n × p` design matrix
/// that already holds an intercept column. Same algorithm as [`regression`] (least squares;
/// IRLS from statsmodels' starting values, converging on relative deviance change 1e-10).
pub fn fit_matrix(x: &[f64], p: usize, y: &[f64], family: Family) -> Res<MatrixFit> {
    let n = y.len();
    if x.len() != n * p {
        return Err(format!(
            "the design has {} values for {n} rows × {p} columns",
            x.len()
        ));
    }
    if n <= p {
        return Err(format!("{n} rows are too few for {p} coefficients"));
    }
    let f = fit(x, p, y, &vec![0.0; n], family)?;
    let residual_df = n - p;
    let (scale, sigma) = if family == Family::Linear {
        let s2 = f.deviance / residual_df as f64;
        (s2, Some(s2.sqrt()))
    } else {
        (1.0, None)
    };
    let std_error = (0..p)
        .map(|k| (scale * f.cov[k * p + k]).max(0.0).sqrt())
        .collect();
    // IRLS stops on the deviance, before fitted probabilities reach machine precision, so the
    // check uses 1e-8 rather than R's 10 × machine epsilon.
    let separation =
        family == Family::Logistic && f.mu.iter().any(|&m| !(1e-8..=1.0 - 1e-8).contains(&m));
    Ok(MatrixFit {
        beta: f.beta,
        std_error,
        residual_df,
        sigma,
        deviance: f.deviance,
        converged: f.converged,
        iterations: f.iterations,
        separation,
    })
}

fn loglik(y: &[f64], mu: &[f64], family: Family) -> f64 {
    y.iter()
        .zip(mu)
        .map(|(&y, &m)| match family {
            Family::Logistic => xlogy(y, m) + xlogy(1.0 - y, 1.0 - m),
            _ => xlogy(y, m) - m - ln_factorial(y),
        })
        .sum()
}

fn deviance(y: &[f64], mu: &[f64], family: Family) -> f64 {
    match family {
        Family::Logistic => -2.0 * loglik(y, mu, family),
        _ => {
            2.0 * y
                .iter()
                .zip(mu)
                .map(|(&y, &m)| (if y > 0.0 { y * ln(y / m) } else { 0.0 }) - (y - m))
                .sum::<f64>()
        }
    }
}

// ---------------------------------------------------------------- the analysis

/// Columns other than those of `term` (always keeps the intercept).
fn without_term(d: &Design, term: &str) -> Vec<usize> {
    (0..d.p).filter(|&j| d.terms[j] != term).collect()
}

fn rss_of(x: &[f64], p: usize, y: &[f64]) -> Res<f64> {
    let f = fit(x, p, y, &vec![0.0; y.len()], Family::Linear)?;
    Ok(f.deviance)
}

fn hosmer_lemeshow(y: &[f64], prob: &[f64], groups: usize) -> (TestResult, Vec<CalibrationGroup>) {
    let n = y.len();
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| prob[a].total_cmp(&prob[b]).then(a.cmp(&b)));
    let g = groups.min(n);
    // Split like numpy.array_split: the first n % g groups get one extra row.
    let base = n / g;
    let extra = n % g;
    let mut table = Vec::new();
    let mut start = 0;
    let mut hl = 0.0;
    for k in 0..g {
        let len = base + usize::from(k < extra);
        let part = &idx[start..start + len];
        start += len;
        let o: f64 = part.iter().map(|&i| y[i]).sum();
        let e: f64 = part.iter().map(|&i| prob[i]).sum();
        let m = len as f64;
        let denom = e * (1.0 - e / m);
        if denom > 0.0 {
            hl += (o - e) * (o - e) / denom;
        }
        table.push(CalibrationGroup {
            n: len,
            mean_predicted: e / m,
            observed: o,
            expected: e,
        });
    }
    let df = (g as f64 - 2.0).max(1.0);
    (
        TestResult {
            test: "Hosmer–Lemeshow goodness-of-fit test".into(),
            statistic_name: "χ²".into(),
            statistic: hl,
            df: Some(df),
            df2: None,
            p_value: chi2_sf(hl, df),
            null_hypothesis: "observed and predicted event counts agree across risk groups".into(),
            estimate: None,
            effect_size: None,
            n: vec![n],
            notes: vec![format!(
                "{g} groups of equal size by predicted risk. Sensitive to sample size and grouping; read with the calibration plot."
            )],
            p_adjusted: None,
        },
        table,
    )
}

fn c_statistic(y: &[f64], prob: &[f64]) -> Option<f64> {
    let (r, _) = crate::tests::ranks(prob);
    let n1 = y.iter().filter(|&&v| v == 1.0).count() as f64;
    let n0 = y.len() as f64 - n1;
    if n1 == 0.0 || n0 == 0.0 {
        return None;
    }
    let s: f64 = r
        .iter()
        .zip(y)
        .filter(|(_, &v)| v == 1.0)
        .map(|(r, _)| r)
        .sum();
    Some((s - n1 * (n1 + 1.0) / 2.0) / (n1 * n0))
}

fn every(n: usize, max: usize) -> impl Iterator<Item = usize> {
    let step = n.div_ceil(max).max(1);
    (0..n).step_by(step)
}

// @glassbox:begin regression
/// Fit a linear, logistic or Poisson regression with complete-case rows.
pub fn regression(d: &Dataset, spec: &RegressionSpec) -> Res<RegressionResult> {
    let (des, positive) = build(d, spec, &[])?;
    let (n, p) = (des.y.len(), des.p);
    let (nf, pf) = (n as f64, p as f64);
    let family = spec.family;
    let f = fit(&des.x, p, &des.y, &des.offset, family)?;
    let mut notes = Vec::new();
    if !f.converged {
        notes.push(format!(
            "The fit did not converge in {} iterations; estimates are unreliable.",
            f.iterations
        ));
    }
    let resid_df = n - p;
    // Scale: residual variance for linear models, 1 for logistic and Poisson.
    let scale = if family == Family::Linear {
        f.deviance / resid_df as f64
    } else {
        1.0
    };
    let crit = match family {
        Family::Linear => t_quantile(0.975, resid_df as f64),
        _ => normal_quantile(0.975),
    };
    let mut coefficients = Vec::with_capacity(p);
    for j in 0..p {
        let b = f.beta[j];
        let se = (f.cov[j * p + j] * scale).sqrt();
        let stat = b / se;
        let pv = match family {
            Family::Linear => t_two_sided(stat, resid_df as f64),
            _ => (2.0 * crate::dist::normal_cdf(-stat.abs())).min(1.0),
        };
        let ci = (b - crit * se, b + crit * se);
        let ratio = match family {
            Family::Linear => None,
            Family::Logistic | Family::Poisson if j > 0 => Some(Estimate {
                name: if family == Family::Logistic {
                    "odds ratio"
                } else {
                    "rate ratio"
                }
                .into(),
                value: exp(b),
                ci: Some((exp(ci.0), exp(ci.1))),
            }),
            _ => Some(Estimate {
                name: if family == Family::Logistic {
                    "baseline odds"
                } else {
                    "baseline rate"
                }
                .into(),
                value: exp(b),
                ci: Some((exp(ci.0), exp(ci.1))),
            }),
        };
        if family == Family::Logistic && j > 0 && b.abs() > 10.0 && se > 50.0 {
            notes.push(format!(
                "'{}' has a very large coefficient and standard error: likely (quasi-)separation. Consider fewer predictors or a penalised model.",
                des.names[j]
            ));
        }
        coefficients.push(Coefficient {
            name: des.names[j].clone(),
            term: des.terms[j].clone(),
            level: des.levels[j].clone(),
            estimate: b,
            std_error: se,
            statistic: stat,
            p_value: pv,
            ci,
            ratio,
        });
    }

    // Null (intercept-only) model.
    let null = fit(&vec![1.0; n], 1, &des.y, &des.offset, family)?;

    // One test per predictor.
    let mut term_tests = Vec::new();
    for term in &spec.predictors {
        let keep = without_term(&des, term);
        let df = p - keep.len();
        let xr = subset(&des.x, p, &keep);
        let t = match family {
            Family::Linear => {
                let rss_r = rss_of(&xr, keep.len(), &des.y)?;
                let fstat = ((rss_r - f.deviance) / df as f64) / scale;
                TermTest {
                    term: term.clone(),
                    df,
                    statistic_name: "F".into(),
                    statistic: fstat,
                    p_value: f_sf(fstat, df as f64, resid_df as f64),
                }
            }
            _ => {
                let r = fit(&xr, keep.len(), &des.y, &des.offset, family)?;
                let lr = (2.0 * (f.loglik - r.loglik)).max(0.0);
                TermTest {
                    term: term.clone(),
                    df,
                    statistic_name: "LR χ²".into(),
                    statistic: lr,
                    p_value: chi2_sf(lr, df as f64),
                }
            }
        };
        term_tests.push(t);
    }

    // Parameters counted as statsmodels does (the residual variance is not counted).
    let k = pf;
    let mut fitstats = ModelFit {
        log_likelihood: f.loglik,
        aic: -2.0 * f.loglik + 2.0 * k,
        bic: -2.0 * f.loglik + k * ln(nf),
        residual_df: resid_df,
        iterations: f.iterations,
        converged: f.converged,
        ..Default::default()
    };
    // Pearson residuals and leverage.
    let pearson: Vec<f64> = (0..n)
        .map(|i| match family {
            Family::Linear => des.y[i] - f.mu[i],
            Family::Logistic => (des.y[i] - f.mu[i]) / (f.mu[i] * (1.0 - f.mu[i])).sqrt(),
            Family::Poisson => (des.y[i] - f.mu[i]) / f.mu[i].sqrt(),
        })
        .collect();
    let lev: Vec<f64> = (0..n)
        .map(|i| {
            let row = &des.x[i * p..(i + 1) * p];
            let mut q = 0.0;
            for a in 0..p {
                for b in 0..p {
                    q += row[a] * f.cov[a * p + b] * row[b];
                }
            }
            q * f.weights[i]
        })
        .collect();
    let mut diagnostics = Vec::new();
    let mut calibration = Vec::new();
    match family {
        Family::Linear => {
            let ybar = des.y.iter().sum::<f64>() / nf;
            let tss: f64 = des.y.iter().map(|v| (v - ybar) * (v - ybar)).sum();
            let r2 = 1.0 - f.deviance / tss;
            let fstat = ((tss - f.deviance) / (pf - 1.0)) / scale;
            fitstats.r_squared = Some(r2);
            fitstats.adj_r_squared = Some(1.0 - (1.0 - r2) * (nf - 1.0) / resid_df as f64);
            fitstats.sigma = Some(scale.sqrt());
            fitstats.overall = TermTest {
                term: "model".into(),
                df: p - 1,
                statistic_name: "F".into(),
                statistic: fstat,
                p_value: f_sf(fstat, pf - 1.0, resid_df as f64),
            };
            // Breusch–Pagan (Koenker's studentised version): n·R² of e² on X.
            let e2: Vec<f64> = pearson.iter().map(|e| e * e).collect();
            let m = e2.iter().sum::<f64>() / nf;
            let tss2: f64 = e2.iter().map(|v| (v - m) * (v - m)).sum();
            let rss2 = rss_of(&des.x, p, &e2)?;
            let lm = nf * (1.0 - rss2 / tss2);
            diagnostics.push(TestResult {
                test: "Breusch–Pagan test (Koenker, studentised)".into(),
                statistic_name: "LM".into(),
                statistic: lm,
                df: Some(pf - 1.0),
                df2: None,
                p_value: chi2_sf(lm, pf - 1.0),
                null_hypothesis: "the residual variance is constant (homoscedasticity)".into(),
                estimate: None,
                effect_size: None,
                n: vec![n],
                notes: vec!["A small p-value suggests heteroscedasticity: standard errors may be too small or too large.".into()],
                p_adjusted: None,
            });
            if (3..=5000).contains(&n) {
                if let Ok(mut sw) = shapiro_wilk(&pearson) {
                    sw.test = "Shapiro–Wilk test of the residuals".into();
                    sw.null_hypothesis = "the residuals are normally distributed".into();
                    diagnostics.push(sw);
                }
            }
        }
        _ => {
            let lr = (2.0 * (f.loglik - null.loglik)).max(0.0);
            fitstats.overall = TermTest {
                term: "model".into(),
                df: p - 1,
                statistic_name: "LR χ²".into(),
                statistic: lr,
                p_value: chi2_sf(lr, pf - 1.0),
            };
            fitstats.deviance = Some(f.deviance);
            fitstats.null_deviance = Some(null.deviance);
            fitstats.pseudo_r_squared = Some(1.0 - f.loglik / null.loglik);
            let pearson_chi2: f64 = pearson.iter().map(|r| r * r).sum();
            if family == Family::Logistic {
                fitstats.c_statistic = c_statistic(&des.y, &f.mu);
                fitstats.brier = Some(
                    des.y
                        .iter()
                        .zip(&f.mu)
                        .map(|(y, m)| (y - m) * (y - m))
                        .sum::<f64>()
                        / nf,
                );
                let (hl, table) = hosmer_lemeshow(&des.y, &f.mu, 10);
                diagnostics.push(hl);
                calibration = table;
                let events = des.y.iter().sum::<f64>();
                let epp = events.min(nf - events) / (pf - 1.0);
                if epp < 10.0 {
                    notes.push(format!(
                        "{epp:.1} events per predictor parameter (fewer than 10): estimates may be biased and overfitted."
                    ));
                }
            } else {
                let disp = pearson_chi2 / resid_df as f64;
                fitstats.dispersion = Some(disp);
                diagnostics.push(TestResult {
                    test: "Pearson dispersion test".into(),
                    statistic_name: "χ²".into(),
                    statistic: pearson_chi2,
                    df: Some(resid_df as f64),
                    df2: None,
                    p_value: chi2_sf(pearson_chi2, resid_df as f64),
                    null_hypothesis: "the variance equals the mean (no overdispersion)".into(),
                    estimate: Some(Estimate {
                        name: "dispersion".into(),
                        value: disp,
                        ci: None,
                    }),
                    effect_size: None,
                    n: vec![n],
                    notes: vec![],
                    p_adjusted: None,
                });
                if disp > 1.5 {
                    notes.push(format!(
                        "Overdispersion: the variance is {disp:.2} times the mean, so standard errors are too small and p-values too low. Treat results with caution."
                    ));
                }
            }
        }
    }

    // Variance inflation factors: regress each column on the others.
    let mut vif = Vec::new();
    if p > 2 {
        for j in 1..p {
            let others: Vec<usize> = (0..p).filter(|&k| k != j).collect();
            let xj: Vec<f64> = (0..n).map(|i| des.x[i * p + j]).collect();
            let m = xj.iter().sum::<f64>() / nf;
            let tss: f64 = xj.iter().map(|v| (v - m) * (v - m)).sum();
            if let Ok(rss) = rss_of(&subset(&des.x, p, &others), others.len(), &xj) {
                let v = if rss > 0.0 { tss / rss } else { f64::INFINITY };
                if v > 10.0 {
                    notes.push(format!(
                        "'{}' has a variance inflation factor of {v:.1}: strong collinearity.",
                        des.names[j]
                    ));
                }
                vif.push((des.names[j].clone(), v));
            }
        }
    }

    // Cook's distance from Pearson residuals and leverage.
    let mut cooks: Vec<(usize, f64)> = (0..n)
        .map(|i| {
            let h = lev[i].min(1.0 - 1e-12);
            (
                des.rows[i],
                pearson[i] * pearson[i] * h / ((1.0 - h) * (1.0 - h) * pf * scale),
            )
        })
        .collect();
    let threshold = 4.0 / nf;
    let n_influential = cooks.iter().filter(|c| c.1 > threshold).count();
    cooks.sort_by(|a, b| b.1.total_cmp(&a.1));
    let influence = Influence {
        max_cooks_distance: cooks.first().map(|c| c.1).unwrap_or(0.0),
        n_influential,
        top_rows: cooks.iter().take(10).copied().collect(),
        max_leverage: lev.iter().cloned().fold(0.0, f64::max),
    };

    let residuals: Vec<(f64, f64)> = every(n, 1500).map(|i| (f.mu[i], pearson[i])).collect();
    let mut qq = Vec::new();
    if family == Family::Linear {
        let s = scale.sqrt();
        let mut z: Vec<f64> = (0..n)
            .map(|i| pearson[i] / (s * (1.0 - lev[i]).max(1e-12).sqrt()))
            .collect();
        z.sort_by(f64::total_cmp);
        qq = every(n, 400)
            .map(|i| {
                (
                    normal_quantile((i as f64 + 1.0 - 0.375) / (nf + 0.25)),
                    z[i],
                )
            })
            .collect();
    }
    let events = match family {
        Family::Linear => None,
        _ => Some(des.y.iter().sum()),
    };
    if des.n_excluded > 0 {
        notes.push(format!(
            "{} row(s) with a missing or invalid {} value were left out (complete-case analysis).",
            des.n_excluded,
            if spec.exposure.is_some() {
                "outcome, predictor or exposure"
            } else {
                "outcome or predictor"
            }
        ));
    }
    Ok(RegressionResult {
        family,
        outcome: spec.outcome.clone(),
        positive_level: positive,
        exposure: spec.exposure.clone(),
        n,
        n_excluded: des.n_excluded,
        events,
        coefficients,
        term_tests,
        fit: fitstats,
        diagnostics,
        vif,
        influence,
        calibration,
        residuals,
        qq,
        notes,
    })
}
// @glassbox:end regression

pub(crate) fn fmt_num(v: f64) -> String {
    if v == 0.0 || (v.abs() >= 0.001 && v.abs() < 1e5) {
        format!("{v:.3}")
    } else {
        format!("{v:.3e}")
    }
}

pub(crate) fn fmt_p(p: f64) -> String {
    if p < 0.001 {
        "<0.001".into()
    } else {
        format!("{p:.3}")
    }
}

/// A fitted model as Markdown: coefficient table, term tests, fit and diagnostics
/// (the model's `notes` are left to the caller, who reports them as warnings).
pub fn to_markdown(r: &RegressionResult) -> String {
    let ratio = match r.family {
        Family::Linear => None,
        Family::Logistic => Some("Odds ratio (95% CI)"),
        Family::Poisson => Some("Rate ratio (95% CI)"),
    };
    let stat = if r.family == Family::Linear { "t" } else { "z" };
    let mut out = format!(
        "n = {} ({} excluded for missing values){}\n\n",
        r.n,
        r.n_excluded,
        match (r.family, r.events) {
            (Family::Logistic, Some(e)) => format!(
                "; {e} events ({} = {})",
                r.outcome,
                r.positive_level.clone().unwrap_or_default()
            ),
            (Family::Poisson, Some(e)) => format!(
                "; total count {e}{}",
                r.exposure
                    .as_ref()
                    .map(|x| format!(", exposure {x}"))
                    .unwrap_or_default()
            ),
            _ => String::new(),
        }
    );
    out.push_str(&format!(
        "| Term | Estimate (95% CI) | SE | {stat} | p |{}\n|---|---|---|---|---|{}\n",
        ratio.map(|x| format!(" {x} |")).unwrap_or_default(),
        if ratio.is_some() { "---|" } else { "" }
    ));
    for c in &r.coefficients {
        out.push_str(&format!(
            "| {} | {} ({} to {}) | {} | {:.2} | {} |{}\n",
            c.name,
            fmt_num(c.estimate),
            fmt_num(c.ci.0),
            fmt_num(c.ci.1),
            fmt_num(c.std_error),
            c.statistic,
            fmt_p(c.p_value),
            match &c.ratio {
                Some(e) => {
                    let (lo, hi) = e.ci.unwrap_or((f64::NAN, f64::NAN));
                    format!(
                        " {} ({} to {}) |",
                        fmt_num(e.value),
                        fmt_num(lo),
                        fmt_num(hi)
                    )
                }
                None => String::new(),
            }
        ));
    }
    out.push_str("\nTests of each predictor:\n\n");
    for t in &r.term_tests {
        out.push_str(&format!(
            "- {}: {} = {:.3}, df = {}, p = {}\n",
            t.term,
            t.statistic_name,
            t.statistic,
            t.df,
            fmt_p(t.p_value)
        ));
    }
    let f = &r.fit;
    out.push_str(&format!(
        "\nModel: {} = {:.3}, df = {}, p = {}; log-likelihood {:.3}; AIC {:.2}; BIC {:.2}",
        f.overall.statistic_name,
        f.overall.statistic,
        f.overall.df,
        fmt_p(f.overall.p_value),
        f.log_likelihood,
        f.aic,
        f.bic
    ));
    if let (Some(r2), Some(a)) = (f.r_squared, f.adj_r_squared) {
        out.push_str(&format!("; R² {r2:.3}, adjusted R² {a:.3}"));
    }
    if let Some(v) = f.pseudo_r_squared {
        out.push_str(&format!("; McFadden pseudo-R² {v:.3}"));
    }
    if let Some(v) = f.c_statistic {
        out.push_str(&format!("; c-statistic {v:.3}"));
    }
    if let Some(v) = f.brier {
        out.push_str(&format!("; Brier score {v:.4}"));
    }
    if let Some(v) = f.dispersion {
        out.push_str(&format!("; dispersion {v:.2}"));
    }
    out.push_str("\n\nDiagnostics:\n\n");
    for d in &r.diagnostics {
        out.push_str(&format!(
            "- {}: {} = {:.3}, p = {}\n",
            d.test,
            d.statistic_name,
            d.statistic,
            fmt_p(d.p_value)
        ));
    }
    if !r.vif.is_empty() {
        let v: Vec<String> = r.vif.iter().map(|(n, v)| format!("{n} {v:.2}")).collect();
        out.push_str(&format!("- Variance inflation factors: {}\n", v.join("; ")));
    }
    out.push_str(&format!(
        "- Cook's distance: maximum {:.3} (source row {}); {} row(s) above 4/n\n",
        r.influence.max_cooks_distance,
        r.influence
            .top_rows
            .first()
            .map(|t| t.0.to_string())
            .unwrap_or_else(|| "—".into()),
        r.influence.n_influential
    ));
    out
}

/// The coefficient table in a publication format (Markdown, HTML, LaTeX or CSV).
pub fn render(r: &RegressionResult, format: crate::table_one::TableFormat) -> String {
    let ratio = match r.family {
        Family::Linear => None,
        Family::Logistic => Some("Odds ratio (95% CI)"),
        Family::Poisson => Some("Rate ratio (95% CI)"),
    };
    let mut head = vec!["Predictor".to_string()];
    match ratio {
        Some(x) => head.push(x.into()),
        None => head.push("Coefficient (95% CI)".into()),
    }
    head.push("p".into());
    let mut rows = Vec::new();
    let ci = |v: f64, lo: f64, hi: f64| {
        let d = if r.family == Family::Linear { 3 } else { 2 };
        format!("{v:.d$} ({lo:.d$} to {hi:.d$})")
    };
    let mut seen: Vec<&str> = Vec::new();
    for c in r.coefficients.iter().skip(1) {
        // A categorical predictor gets a heading row, its reference level and one row per level.
        if let Some(level) = &c.level {
            if !seen.contains(&c.term.as_str()) {
                seen.push(&c.term);
                rows.push((false, vec![c.term.clone(), String::new(), String::new()]));
                let reference = c
                    .name
                    .rsplit_once("(vs ")
                    .map(|(_, x)| x.trim_end_matches(')').to_string())
                    .unwrap_or_default();
                rows.push((true, vec![reference, "Reference".into(), String::new()]));
            }
            let est = match &c.ratio {
                Some(e) => {
                    let (lo, hi) = e.ci.unwrap_or((f64::NAN, f64::NAN));
                    ci(e.value, lo, hi)
                }
                None => ci(c.estimate, c.ci.0, c.ci.1),
            };
            rows.push((true, vec![level.clone(), est, fmt_p(c.p_value)]));
        } else {
            let est = match &c.ratio {
                Some(e) => {
                    let (lo, hi) = e.ci.unwrap_or((f64::NAN, f64::NAN));
                    ci(e.value, lo, hi)
                }
                None => ci(c.estimate, c.ci.0, c.ci.1),
            };
            rows.push((false, vec![c.name.clone(), est, fmt_p(c.p_value)]));
        }
    }
    let mut notes = vec![format!(
        "n = {}{}. {}",
        r.n,
        match (r.family, r.events) {
            (Family::Logistic, Some(e)) => format!(", {e} events"),
            _ => String::new(),
        },
        match r.family {
            Family::Linear => format!(
                "Linear regression; R² = {:.3}.",
                r.fit.r_squared.unwrap_or(f64::NAN)
            ),
            Family::Logistic => format!(
                "Logistic regression; c-statistic = {:.3}.",
                r.fit.c_statistic.unwrap_or(f64::NAN)
            ),
            Family::Poisson => "Poisson regression.".to_string(),
        }
    )];
    if r.family != Family::Linear {
        notes.push("95% Wald confidence intervals.".into());
    }
    let caption = format!(
        "{} regression of {}",
        match r.family {
            Family::Linear => "Linear",
            Family::Logistic => "Logistic",
            Family::Poisson => "Poisson",
        },
        r.outcome
    );
    crate::table_one::render_grid(&head, &rows, &notes, &caption, format)
}

impl Default for TermTest {
    fn default() -> Self {
        TermTest {
            term: String::new(),
            df: 0,
            statistic_name: String::new(),
            statistic: 0.0,
            p_value: 1.0,
        }
    }
}

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("regression.rs");

#[cfg(test)]
mod tests {
    use super::*;
    mod reference {
        include!("reference_regression.rs");
    }
    use reference::*;

    fn data() -> Dataset {
        let num = |v: &[f64]| Column::Numeric(v.iter().map(|&x| Some(x)).collect());
        let grp = Column::Categorical(
            DATA_GRP
                .iter()
                .map(|&g| Some(["a", "b", "c"][g as usize].to_string()))
                .collect(),
        );
        Dataset::new(
            ["age", "lac", "grp", "y", "yb", "yc", "expo"]
                .map(String::from)
                .to_vec(),
            vec![
                num(&DATA_AGE),
                num(&DATA_LAC),
                grp,
                num(&DATA_Y),
                num(&DATA_YB),
                num(&DATA_YC),
                num(&DATA_EXPO),
            ],
            (0..DATA_AGE.len()).collect(),
        )
        .unwrap()
    }

    fn spec(outcome: &str, family: Family) -> RegressionSpec {
        RegressionSpec {
            outcome: outcome.into(),
            predictors: vec!["age".into(), "lac".into(), "grp".into()],
            family,
            positive_level: None,
            exposure: None,
            categorical: vec![],
            reference: BTreeMap::new(),
        }
    }

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol * b.abs().max(1.0), "{a} vs {b}");
    }

    /// statsmodels orders coefficients Intercept, grp[b], grp[c], age, lac; ours are
    /// Intercept, age, lac, grp[b], grp[c].
    const ORDER: [usize; 5] = [0, 3, 4, 1, 2];

    #[test]
    fn linear_matches_statsmodels() {
        let r = regression(&data(), &spec("y", Family::Linear)).unwrap();
        for (k, c) in r.coefficients.iter().enumerate() {
            let j = ORDER[k];
            close(c.estimate, OLS_BETA[j], 1e-9);
            close(c.std_error, OLS_SE[j], 1e-9);
            close(c.p_value, OLS_P[j], 1e-7);
            close(c.ci.0, OLS_CI_LO[j], 1e-8);
        }
        assert_eq!(r.coefficients[3].name, "grp: b (vs a)");
        close(r.fit.r_squared.unwrap(), OLS_R2, 1e-10);
        close(r.fit.adj_r_squared.unwrap(), OLS_ADJ_R2, 1e-10);
        close(r.fit.overall.statistic, OLS_F, 1e-9);
        close(r.fit.overall.p_value, OLS_F_P, 1e-6);
        close(r.fit.log_likelihood, OLS_LLF, 1e-10);
        close(r.fit.aic, OLS_AIC, 1e-10);
        close(r.fit.bic, OLS_BIC, 1e-10);
        for (k, t) in r.term_tests.iter().enumerate() {
            close(t.statistic, OLS_TERM_F[k], 1e-8);
            close(t.p_value, OLS_TERM_P[k], 1e-6);
        }
        assert_eq!(r.term_tests[2].df, 2);
        close(r.diagnostics[0].statistic, OLS_BP_LM, 1e-8);
        close(r.diagnostics[0].p_value, OLS_BP_P, 1e-7);
        for (k, (_, v)) in r.vif.iter().enumerate() {
            close(*v, OLS_VIF[ORDER[k + 1] - 1], 1e-9);
        }
        close(r.influence.max_cooks_distance, OLS_MAX_COOKS, 1e-8);
        close(r.influence.max_leverage, OLS_MAX_LEVERAGE, 1e-9);
        assert_eq!(r.influence.n_influential as f64, OLS_N_INFLUENTIAL);
        assert_eq!(r.qq.len(), 80);
    }

    #[test]
    fn logistic_matches_statsmodels() {
        let r = regression(&data(), &spec("yb", Family::Logistic)).unwrap();
        assert!(r.fit.converged);
        assert_eq!(r.positive_level.as_deref(), Some("1"));
        for (k, c) in r.coefficients.iter().enumerate() {
            let j = ORDER[k];
            close(c.estimate, LOGIT_BETA[j], 1e-7);
            close(c.std_error, LOGIT_SE[j], 1e-6);
            close(c.p_value, LOGIT_P[j], 1e-5);
            close(c.ratio.as_ref().unwrap().value, LOGIT_BETA[j].exp(), 1e-7);
        }
        close(r.fit.log_likelihood, LOGIT_LLF, 1e-9);
        close(r.fit.deviance.unwrap(), LOGIT_DEV, 1e-9);
        close(r.fit.null_deviance.unwrap(), LOGIT_NULL_DEV, 1e-9);
        close(r.fit.aic, LOGIT_AIC, 1e-9);
        close(r.fit.bic, LOGIT_BIC, 1e-9);
        close(r.fit.pseudo_r_squared.unwrap(), LOGIT_PSEUDO_R2, 1e-9);
        close(
            r.fit.overall.statistic,
            2.0 * (LOGIT_LLF - LOGIT_LLNULL),
            1e-8,
        );
        close(r.fit.c_statistic.unwrap(), LOGIT_C, 1e-12);
        close(r.fit.brier.unwrap(), LOGIT_BRIER, 1e-9);
        close(r.diagnostics[0].statistic, LOGIT_HL, 1e-7);
        close(r.diagnostics[0].p_value, LOGIT_HL_P, 1e-6);
        close(r.term_tests[0].statistic, LOGIT_LR_AGE, 1e-7);
        close(r.term_tests[1].statistic, LOGIT_LR_LAC, 1e-7);
        close(r.term_tests[2].statistic, LOGIT_LR_GRP, 1e-7);
        assert_eq!(r.calibration.len(), 10);
    }

    #[test]
    fn poisson_with_exposure_matches_statsmodels() {
        let mut s = spec("yc", Family::Poisson);
        s.exposure = Some("expo".into());
        let r = regression(&data(), &s).unwrap();
        assert!(r.fit.converged);
        for (k, c) in r.coefficients.iter().enumerate() {
            let j = ORDER[k];
            close(c.estimate, POIS_BETA[j], 1e-7);
            close(c.std_error, POIS_SE[j], 1e-6);
        }
        close(r.fit.log_likelihood, POIS_LLF, 1e-9);
        close(r.fit.deviance.unwrap(), POIS_DEV, 1e-9);
        close(r.fit.null_deviance.unwrap(), POIS_NULL_DEV, 1e-9);
        close(r.diagnostics[0].statistic, POIS_PEARSON, 1e-8);
        close(r.fit.aic, POIS_AIC, 1e-9);
        close(
            r.fit.overall.statistic,
            2.0 * (POIS_LLF - POIS_LLNULL),
            1e-8,
        );
        close(r.term_tests[0].statistic, POIS_LR_AGE, 1e-7);
        close(r.term_tests[1].statistic, POIS_LR_LAC, 1e-7);
        close(r.term_tests[2].statistic, POIS_LR_GRP, 1e-7);
        assert_eq!(r.coefficients[1].ratio.as_ref().unwrap().name, "rate ratio");
    }

    #[test]
    fn reference_level_and_errors() {
        let mut s = spec("y", Family::Linear);
        s.reference.insert("grp".into(), "c".into());
        let r = regression(&data(), &s).unwrap();
        assert_eq!(r.coefficients[3].name, "grp: a (vs c)");
        let mut bad = spec("grp", Family::Linear);
        bad.predictors = vec!["age".into()];
        assert!(regression(&data(), &bad)
            .unwrap_err()
            .contains("numeric outcome"));
        let mut bad = spec("y", Family::Logistic);
        bad.predictors = vec!["age".into()];
        assert!(regression(&data(), &bad).unwrap_err().contains("binary"));
        let mut dup = spec("y", Family::Linear);
        dup.predictors = vec!["age".into(), "age".into()];
        assert!(regression(&data(), &dup).unwrap_err().contains("collinear"));
    }
}
