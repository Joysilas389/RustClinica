//! Elastic-net (LASSO / ridge mixture) penalised logistic regression.
//!
//! Penalised regression is the approach most often recommended for developing
//! clinical prediction models (shrinkage reduces overfitting; the L1 part also
//! selects variables). The objective uses the same scale as
//! [`crate::logistic::LogisticRegression`], so `alpha = 0` reproduces its ridge fit:
//!
//! ```text
//! −Σ[yᵢ log pᵢ + (1 − yᵢ) log(1 − pᵢ)] + λ·[α‖β‖₁ + (1 − α)/2·‖β‖²]   (intercept unpenalised)
//! ```

use crate::logistic::sigmoid;
use rustclinica_core::math;
use rustclinica_core::{Error, Result};
use serde::{Deserialize, Serialize};

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("elastic_net.rs");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElasticNetLogistic {
    pub intercept: f64,
    pub coefficients: Vec<f64>,
    pub lambda: f64,
    /// 1 = LASSO, 0 = ridge.
    pub alpha: f64,
    pub iterations: usize,
    pub converged: bool,
    pub objective: f64,
    /// Number of non-zero coefficients.
    pub selected: usize,
}

fn soft_threshold(z: f64, g: f64) -> f64 {
    if z > g {
        z - g
    } else if z < -g {
        z + g
    } else {
        0.0
    }
}

impl ElasticNetLogistic {
    // @glassbox:begin fit
    /// Proximal Newton / IRLS with cyclic coordinate descent (Friedman, Hastie &
    /// Tibshirani 2010, "glmnet"). Each outer iteration forms the quadratic
    /// approximation with weights wᵢ = pᵢ(1 − pᵢ) and working response
    /// zᵢ = ηᵢ + (yᵢ − pᵢ)/wᵢ, then solves the penalised weighted least-squares
    /// problem by coordinate descent: βⱼ ← S(Σ wᵢxᵢⱼrᵢ + βⱼΣ wᵢxᵢⱼ², λα) / (Σ wᵢxᵢⱼ² + λ(1 − α)),
    /// with S the soft-thresholding operator.
    pub fn fit(
        x: &[Vec<f64>],
        y: &[f64],
        lambda: f64,
        alpha: f64,
        max_iter: usize,
        tol: f64,
    ) -> Result<Self> {
        let n = x.len();
        if n == 0 || n != y.len() || x[0].is_empty() {
            return Err(Error::InsufficientData(
                "elastic-net logistic regression needs matching non-empty X and y".into(),
            ));
        }
        if !(0.0..=1.0).contains(&alpha) || lambda < 0.0 || !lambda.is_finite() {
            return Err(Error::Config(
                "elastic net needs lambda ≥ 0 and 0 ≤ alpha ≤ 1".into(),
            ));
        }
        let p = x[0].len();
        let ybar = (y.iter().sum::<f64>() / n as f64).clamp(1e-6, 1.0 - 1e-6);
        let mut b0 = math::ln(ybar / (1.0 - ybar));
        let mut beta = vec![0.0; p];
        let (l1, l2) = (lambda * alpha, lambda * (1.0 - alpha));
        let (mut converged, mut iterations) = (false, 0);
        for it in 0..max_iter {
            iterations = it + 1;
            let eta: Vec<f64> = x
                .iter()
                .map(|xi| b0 + xi.iter().zip(&beta).map(|(a, b)| a * b).sum::<f64>())
                .collect();
            let prob: Vec<f64> = eta.iter().map(|&e| sigmoid(e)).collect();
            let w: Vec<f64> = prob.iter().map(|q| (q * (1.0 - q)).max(1e-5)).collect();
            // Residual of the working response: r = z − η = (y − p)/w.
            let mut r: Vec<f64> = (0..n).map(|i| (y[i] - prob[i]) / w[i]).collect();
            let sw: f64 = w.iter().sum();
            let xw2: Vec<f64> = (0..p)
                .map(|j| (0..n).map(|i| w[i] * x[i][j] * x[i][j]).sum())
                .collect();
            let (old_b0, old_beta) = (b0, beta.clone());
            for _sweep in 0..200 {
                let mut max_change: f64 = 0.0;
                let d0 = (0..n).map(|i| w[i] * r[i]).sum::<f64>() / sw;
                b0 += d0;
                r.iter_mut().for_each(|ri| *ri -= d0);
                max_change = max_change.max(d0.abs());
                for j in 0..p {
                    if xw2[j] == 0.0 {
                        continue;
                    }
                    let g = (0..n).map(|i| w[i] * x[i][j] * r[i]).sum::<f64>() + beta[j] * xw2[j];
                    let new = soft_threshold(g, l1) / (xw2[j] + l2);
                    let d = new - beta[j];
                    if d != 0.0 {
                        for i in 0..n {
                            r[i] -= x[i][j] * d;
                        }
                        beta[j] = new;
                        max_change = max_change.max(d.abs());
                    }
                }
                if max_change < tol * 0.1 {
                    break;
                }
            }
            let step = beta
                .iter()
                .zip(&old_beta)
                .map(|(a, b)| (a - b).abs())
                .fold((b0 - old_b0).abs(), f64::max);
            if step < tol {
                converged = true;
                break;
            }
        }
        let nll: f64 = x
            .iter()
            .zip(y)
            .map(|(xi, yi)| {
                let q = sigmoid(b0 + xi.iter().zip(&beta).map(|(a, b)| a * b).sum::<f64>())
                    .clamp(1e-15, 1.0 - 1e-15);
                -(yi * math::ln(q) + (1.0 - yi) * math::ln(1.0 - q))
            })
            .sum();
        let pen = l1 * beta.iter().map(|b| b.abs()).sum::<f64>()
            + 0.5 * l2 * beta.iter().map(|b| b * b).sum::<f64>();
        Ok(Self {
            intercept: b0,
            selected: beta.iter().filter(|b| **b != 0.0).count(),
            coefficients: beta,
            lambda,
            alpha,
            iterations,
            converged,
            objective: nll + pen,
        })
    }
    // @glassbox:end fit

    // @glassbox:begin fit_path
    /// Fit a whole path of penalties, from the largest `lambda` to the smallest, each starting
    /// from the previous solution (warm start). Minimises the same objective as
    /// [`fit`](Self::fit) with a per-coefficient penalty factor:
    ///
    /// ```text
    /// −Σ log-likelihood + λ·Σⱼ fⱼ·[α|βⱼ| + (1 − α)/2·βⱼ²]
    /// ```
    ///
    /// A factor of 0 leaves a coefficient unpenalised (for example clinical predictors kept in
    /// every model). `lambdas` must be decreasing. As in glmnet (Friedman, Hastie & Tibshirani
    /// 2010; Tibshirani et al. 2012), each penalty is solved on a *strong set* of candidate
    /// coefficients (the sequential strong rule), with proximal-Newton (IRLS) steps and
    /// coordinate descent cycling over the active set; the Karush–Kuhn–Tucker conditions are then
    /// checked for every other coefficient and any violator is added and the fit repeated, so
    /// the screening never changes the solution. Convergence is declared when no coefficient
    /// update, weighted by Σ wᵢxᵢⱼ², exceeds `tol` × the null deviance (glmnet's `thresh`).
    /// Returns one model per `lambda`.
    pub fn fit_path(
        x: &[Vec<f64>],
        y: &[f64],
        lambdas: &[f64],
        alpha: f64,
        penalty_factor: &[f64],
        max_iter: usize,
        tol: f64,
    ) -> Result<Vec<Self>> {
        let n = x.len();
        if n == 0 || n != y.len() || x[0].is_empty() {
            return Err(Error::InsufficientData(
                "elastic-net logistic regression needs matching non-empty X and y".into(),
            ));
        }
        let p = x[0].len();
        if penalty_factor.len() != p || penalty_factor.iter().any(|f| *f < 0.0 || !f.is_finite()) {
            return Err(Error::Config(
                "one non-negative penalty factor is needed per predictor".into(),
            ));
        }
        if !(0.0..=1.0).contains(&alpha)
            || lambdas.iter().any(|l| *l < 0.0 || !l.is_finite())
            || lambdas.windows(2).any(|w| w[1] > w[0])
        {
            return Err(Error::Config(
                "the path needs 0 ≤ alpha ≤ 1 and finite, non-negative, decreasing lambdas".into(),
            ));
        }
        // Column-major copy for fast coordinate access.
        let mut xc = vec![0.0; n * p];
        for (i, row) in x.iter().enumerate() {
            for j in 0..p {
                xc[j * n + i] = row[j];
            }
        }
        let col = |j: usize| &xc[j * n..(j + 1) * n];
        let ybar = (y.iter().sum::<f64>() / n as f64).clamp(1e-6, 1.0 - 1e-6);
        let mut b0 = math::ln(ybar / (1.0 - ybar));
        let mut beta = vec![0.0; p];
        let mut eta = vec![b0; n];
        // Gradient of the log-likelihood, Σ xᵢⱼ(yᵢ − pᵢ), at the current solution, for all j.
        let gradient = |eta: &[f64]| -> Vec<f64> {
            let resid: Vec<f64> = eta.iter().zip(y).map(|(e, yi)| yi - sigmoid(*e)).collect();
            (0..p)
                .map(|j| col(j).iter().zip(&resid).map(|(a, r)| a * r).sum())
                .collect()
        };
        let mut grad: Vec<f64> = gradient(&eta);
        // Convergence threshold relative to the null deviance, as glmnet's `thresh`.
        let null_dev: f64 = -2.0
            * y.iter()
                .map(|yi| yi * math::ln(ybar) + (1.0 - yi) * math::ln(1.0 - ybar))
                .sum::<f64>();
        let thresh = tol * null_dev.max(1e-12);
        let mut prev_lambda = lambdas.first().copied().unwrap_or(0.0);
        let mut out = Vec::with_capacity(lambdas.len());
        for &lambda in lambdas {
            let l1: Vec<f64> = penalty_factor.iter().map(|f| lambda * alpha * f).collect();
            let l2: Vec<f64> = penalty_factor
                .iter()
                .map(|f| lambda * (1.0 - alpha) * f)
                .collect();
            // Sequential strong rule: keep j when |gⱼ| ≥ α·fⱼ·(2λ − λ_prev).
            let cut = alpha * (2.0 * lambda - prev_lambda);
            let mut strong: Vec<bool> = (0..p)
                .map(|j| {
                    penalty_factor[j] == 0.0
                        || beta[j] != 0.0
                        || grad[j].abs() >= cut * penalty_factor[j]
                })
                .collect();
            let (mut converged, mut iterations) = (false, 0);
            loop {
                let set: Vec<usize> = (0..p).filter(|&j| strong[j]).collect();
                for _it in 0..max_iter {
                    iterations += 1;
                    let prob: Vec<f64> = eta.iter().map(|&e| sigmoid(e)).collect();
                    let w: Vec<f64> = prob.iter().map(|q| (q * (1.0 - q)).max(1e-5)).collect();
                    let mut r: Vec<f64> = (0..n).map(|i| (y[i] - prob[i]) / w[i]).collect();
                    let sw: f64 = w.iter().sum();
                    let mut xw2 = vec![0.0; p];
                    for &j in &set {
                        xw2[j] = col(j).iter().zip(&w).map(|(a, b)| b * a * a).sum();
                    }
                    let (old_b0, old_beta) = (b0, beta.clone());
                    let update = |j: usize, beta: &mut [f64], r: &mut [f64]| -> f64 {
                        if xw2[j] == 0.0 {
                            return 0.0;
                        }
                        let xj = col(j);
                        let g = xj
                            .iter()
                            .zip(r.iter())
                            .zip(&w)
                            .map(|((a, b), c)| c * a * b)
                            .sum::<f64>()
                            + beta[j] * xw2[j];
                        let new = soft_threshold(g, l1[j]) / (xw2[j] + l2[j]);
                        let d = new - beta[j];
                        if d != 0.0 {
                            for (ri, a) in r.iter_mut().zip(xj) {
                                *ri -= a * d;
                            }
                            beta[j] = new;
                        }
                        xw2[j] * d * d
                    };
                    let intercept = |b0: &mut f64, r: &mut [f64]| -> f64 {
                        let d0 = (0..n).map(|i| w[i] * r[i]).sum::<f64>() / sw;
                        *b0 += d0;
                        r.iter_mut().for_each(|ri| *ri -= d0);
                        sw * d0 * d0
                    };
                    for _round in 0..100 {
                        // A sweep over the strong set finds the active set …
                        let mut change = intercept(&mut b0, &mut r);
                        for &j in &set {
                            change = change.max(update(j, &mut beta, &mut r));
                        }
                        if change < thresh {
                            break;
                        }
                        // … then sweeps over the active set alone until it settles.
                        let active: Vec<usize> =
                            set.iter().copied().filter(|&j| beta[j] != 0.0).collect();
                        for _sweep in 0..1000 {
                            let mut c = intercept(&mut b0, &mut r);
                            for &j in &active {
                                c = c.max(update(j, &mut beta, &mut r));
                            }
                            if c < thresh {
                                break;
                            }
                        }
                    }
                    eta.iter_mut().for_each(|e| *e = b0);
                    for (j, &b) in beta.iter().enumerate() {
                        if b != 0.0 {
                            for (e, a) in eta.iter_mut().zip(col(j)) {
                                *e += a * b;
                            }
                        }
                    }
                    let step = set
                        .iter()
                        .map(|&j| xw2[j] * (beta[j] - old_beta[j]).powi(2))
                        .fold(sw * (b0 - old_b0).powi(2), f64::max);
                    if step < thresh {
                        converged = true;
                        break;
                    }
                }
                // KKT check outside the strong set: a zero coefficient must satisfy
                // |gⱼ| ≤ λ·α·fⱼ.
                let mut violated = false;
                grad = gradient(&eta);
                for j in 0..p {
                    if !strong[j] && grad[j].abs() > l1[j] * (1.0 + 1e-9) + 1e-12 {
                        strong[j] = true;
                        violated = true;
                    }
                }
                if !violated {
                    break;
                }
                converged = false;
            }
            prev_lambda = lambda;
            let nll: f64 = eta
                .iter()
                .zip(y)
                .map(|(&e, yi)| {
                    let q = sigmoid(e).clamp(1e-15, 1.0 - 1e-15);
                    -(yi * math::ln(q) + (1.0 - yi) * math::ln(1.0 - q))
                })
                .sum();
            let pen: f64 = (0..p)
                .map(|j| l1[j] * beta[j].abs() + 0.5 * l2[j] * beta[j] * beta[j])
                .sum();
            out.push(Self {
                intercept: b0,
                selected: beta.iter().filter(|b| **b != 0.0).count(),
                coefficients: beta.clone(),
                lambda,
                alpha,
                iterations,
                converged,
                objective: nll + pen,
            });
        }
        Ok(out)
    }
    // @glassbox:end fit_path

    /// The smallest `lambda` at which every penalised coefficient is zero, given the model with
    /// only the intercept and unpenalised predictors (`null`, fitted at a very large lambda).
    /// Uses max(alpha, 0.001) so that a ridge path still has a finite start, as glmnet does.
    pub fn lambda_max(
        x: &[Vec<f64>],
        y: &[f64],
        alpha: f64,
        penalty_factor: &[f64],
        null: &Self,
    ) -> f64 {
        let a = alpha.max(1e-3);
        let resid: Vec<f64> = x
            .iter()
            .zip(y)
            .map(|(xi, yi)| yi - null.predict_proba(xi))
            .collect();
        (0..penalty_factor.len())
            .filter(|&j| penalty_factor[j] > 0.0)
            .map(|j| {
                x.iter()
                    .zip(&resid)
                    .map(|(xi, r)| xi[j] * r)
                    .sum::<f64>()
                    .abs()
                    / (a * penalty_factor[j])
            })
            .fold(0.0, f64::max)
    }

    pub fn linear_predictor(&self, xi: &[f64]) -> f64 {
        self.intercept
            + xi.iter()
                .zip(&self.coefficients)
                .map(|(a, b)| a * b)
                .sum::<f64>()
    }

    pub fn predict_proba(&self, xi: &[f64]) -> f64 {
        sigmoid(self.linear_predictor(xi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logistic::LogisticRegression;
    use rustclinica_core::rng::Rng;

    fn data() -> (Vec<Vec<f64>>, Vec<f64>) {
        let mut r = Rng::new(5);
        let x: Vec<Vec<f64>> = (0..500)
            .map(|_| (0..6).map(|_| r.normal()).collect())
            .collect();
        let y = x
            .iter()
            .map(|v| (r.next_f64() < sigmoid(-0.5 + 1.2 * v[0] - 0.8 * v[1])) as u8 as f64)
            .collect();
        (x, y)
    }

    #[test]
    fn alpha_zero_matches_newton_ridge() {
        let (x, y) = data();
        let en = ElasticNetLogistic::fit(&x, &y, 2.0, 0.0, 100, 1e-10).unwrap();
        let ridge = LogisticRegression::fit(&x, &y, 2.0, 100, 1e-10).unwrap();
        assert!(en.converged);
        assert!((en.intercept - ridge.intercept).abs() < 1e-6);
        for (a, b) in en.coefficients.iter().zip(&ridge.coefficients) {
            assert!((a - b).abs() < 1e-6, "{a} vs {b}");
        }
    }

    #[test]
    fn lasso_selects_the_true_predictors() {
        let (x, y) = data();
        let m = ElasticNetLogistic::fit(&x, &y, 25.0, 1.0, 100, 1e-8).unwrap();
        assert!(m.converged);
        assert!(m.coefficients[0] > 0.3 && m.coefficients[1] < -0.2);
        assert!(
            m.selected < 6,
            "some noise coefficients should be exactly zero: {:?}",
            m.coefficients
        );
        let big = ElasticNetLogistic::fit(&x, &y, 1e6, 1.0, 100, 1e-8).unwrap();
        assert_eq!(big.selected, 0);
    }

    #[test]
    fn rejects_bad_settings() {
        let (x, y) = data();
        assert!(ElasticNetLogistic::fit(&x, &y, 1.0, 1.5, 10, 1e-6).is_err());
        assert!(ElasticNetLogistic::fit(&x, &y, -1.0, 0.5, 10, 1e-6).is_err());
    }

    #[test]
    fn path_matches_single_fits_and_respects_penalty_factors() {
        let (x, y) = data();
        let lambdas = [40.0, 20.0, 10.0, 5.0];
        let ones = vec![1.0; 6];
        let path = ElasticNetLogistic::fit_path(&x, &y, &lambdas, 0.5, &ones, 200, 1e-14).unwrap();
        for (m, &l) in path.iter().zip(&lambdas) {
            let single = ElasticNetLogistic::fit(&x, &y, l, 0.5, 200, 1e-10).unwrap();
            assert!(m.converged);
            for (a, b) in m.coefficients.iter().zip(&single.coefficients) {
                assert!((a - b).abs() < 1e-6, "{a} vs {b}");
            }
            assert!((m.objective - single.objective).abs() < 1e-6);
        }
        // An unpenalised coefficient stays in at any lambda; lambda_max zeroes the rest.
        let mut pf = vec![1.0; 6];
        pf[3] = 0.0;
        let null = ElasticNetLogistic::fit_path(&x, &y, &[1e9], 1.0, &pf, 200, 1e-10).unwrap();
        assert!(null[0].coefficients[3] != 0.0);
        assert_eq!(null[0].selected, 1);
        let lmax = ElasticNetLogistic::lambda_max(&x, &y, 1.0, &pf, &null[0]);
        let at =
            ElasticNetLogistic::fit_path(&x, &y, &[lmax * 1.001, lmax * 0.9], 1.0, &pf, 200, 1e-10)
                .unwrap();
        assert_eq!(at[0].selected, 1);
        assert!(at[1].selected > 1);
    }
}
