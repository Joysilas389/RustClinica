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
}
