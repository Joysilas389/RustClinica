//! Penalised logistic regression.

use rustclinica_core::linalg::cholesky_solve;
use rustclinica_core::math;
use rustclinica_core::{Error, Result};
use serde::{Deserialize, Serialize};

/// Fitted logistic regression: P(y = 1 | x) = σ(β₀ + Σ βⱼ xⱼ).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogisticRegression {
    pub intercept: f64,
    pub coefficients: Vec<f64>,
    pub l2: f64,
    pub iterations: usize,
    pub converged: bool,
    /// Penalised negative log-likelihood at the solution.
    pub objective: f64,
}

pub fn sigmoid(z: f64) -> f64 {
    if z >= 0.0 {
        1.0 / (1.0 + math::exp(-z))
    } else {
        let e = math::exp(z);
        e / (1.0 + e)
    }
}

impl LogisticRegression {
    // @glassbox:begin fit_logistic
    /// Minimise  −Σ[yᵢ log pᵢ + (1 − yᵢ) log(1 − pᵢ)] + (λ/2)‖β‖²  (intercept unpenalised)
    /// by Newton–Raphson: θ ← θ + (XᵀWX + λI*)⁻¹ (Xᵀ(y − p) − λβ*), with W = diag(p(1 − p)).
    pub fn fit(x: &[Vec<f64>], y: &[f64], l2: f64, max_iter: usize, tol: f64) -> Result<Self> {
        let n = x.len();
        if n == 0 || n != y.len() {
            return Err(Error::InsufficientData(
                "logistic regression needs matching non-empty X and y".into(),
            ));
        }
        let p = x[0].len() + 1; // + intercept
        let mut theta = vec![0.0; p];
        let ybar = y.iter().sum::<f64>() / n as f64;
        theta[0] = math::ln(ybar / (1.0 - ybar)); // start at the marginal log-odds
        let (mut converged, mut iterations) = (false, 0);
        for it in 0..max_iter {
            iterations = it + 1;
            let mut grad = vec![0.0; p];
            let mut hess = vec![0.0; p * p];
            for (xi, &yi) in x.iter().zip(y) {
                let row: Vec<f64> = std::iter::once(1.0).chain(xi.iter().copied()).collect();
                let eta: f64 = row.iter().zip(&theta).map(|(a, b)| a * b).sum();
                let pi = sigmoid(eta);
                let w = (pi * (1.0 - pi)).max(1e-12);
                for j in 0..p {
                    grad[j] += row[j] * (yi - pi);
                    for k in 0..=j {
                        hess[j * p + k] += w * row[j] * row[k];
                    }
                }
            }
            for j in 0..p {
                for k in 0..j {
                    hess[k * p + j] = hess[j * p + k];
                }
            }
            for j in 1..p {
                grad[j] -= l2 * theta[j];
                hess[j * p + j] += l2;
            }
            let step = cholesky_solve(&hess, &grad, p)?;
            for j in 0..p {
                theta[j] += step[j];
            }
            if step.iter().map(|s| s.abs()).fold(0.0, f64::max) < tol {
                converged = true;
                break;
            }
        }
        let mut model = Self {
            intercept: theta[0],
            coefficients: theta[1..].to_vec(),
            l2,
            iterations,
            converged,
            objective: 0.0,
        };
        model.objective = model.penalised_nll(x, y);
        Ok(model)
    }
    // @glassbox:end fit_logistic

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

    pub fn penalised_nll(&self, x: &[Vec<f64>], y: &[f64]) -> f64 {
        let nll: f64 = x
            .iter()
            .zip(y)
            .map(|(xi, &yi)| {
                let p = self.predict_proba(xi).clamp(1e-15, 1.0 - 1e-15);
                -(yi * math::ln(p) + (1.0 - yi) * math::ln(1.0 - p))
            })
            .sum();
        nll + 0.5 * self.l2 * self.coefficients.iter().map(|b| b * b).sum::<f64>()
    }

    /// Gradient of the penalised log-likelihood (zero at the optimum). Used by tests.
    pub fn gradient(&self, x: &[Vec<f64>], y: &[f64]) -> Vec<f64> {
        let mut g = vec![0.0; self.coefficients.len() + 1];
        for (xi, &yi) in x.iter().zip(y) {
            let r = yi - self.predict_proba(xi);
            g[0] += r;
            for (j, v) in xi.iter().enumerate() {
                g[j + 1] += r * v;
            }
        }
        for j in 0..self.coefficients.len() {
            g[j + 1] -= self.l2 * self.coefficients[j];
        }
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_core::rng::Rng;

    fn simulate(n: usize, beta: &[f64], b0: f64, seed: u64) -> (Vec<Vec<f64>>, Vec<f64>) {
        let mut r = Rng::new(seed);
        let mut x = vec![];
        let mut y = vec![];
        for _ in 0..n {
            let xi: Vec<f64> = beta.iter().map(|_| r.normal()).collect();
            let p = sigmoid(b0 + xi.iter().zip(beta).map(|(a, b)| a * b).sum::<f64>());
            y.push(if r.next_f64() < p { 1.0 } else { 0.0 });
            x.push(xi);
        }
        (x, y)
    }

    #[test]
    fn first_order_conditions_hold() {
        let (x, y) = simulate(500, &[1.0, -0.5, 0.0], -0.3, 11);
        for l2 in [0.0, 1.0, 25.0] {
            let m = LogisticRegression::fit(&x, &y, l2, 50, 1e-10).unwrap();
            assert!(m.converged);
            for g in m.gradient(&x, &y) {
                assert!(g.abs() < 1e-6, "gradient {g} for l2 {l2}");
            }
        }
    }

    #[test]
    fn recovers_generating_coefficients() {
        let (x, y) = simulate(20_000, &[1.0, -0.5], -0.3, 3);
        let m = LogisticRegression::fit(&x, &y, 0.0, 50, 1e-10).unwrap();
        assert!((m.coefficients[0] - 1.0).abs() < 0.06, "{:?}", m);
        assert!((m.coefficients[1] + 0.5).abs() < 0.06, "{:?}", m);
        assert!((m.intercept + 0.3).abs() < 0.06, "{:?}", m);
    }

    #[test]
    fn penalty_shrinks() {
        let (x, y) = simulate(300, &[1.5], 0.0, 5);
        let a = LogisticRegression::fit(&x, &y, 0.0, 50, 1e-10).unwrap();
        let b = LogisticRegression::fit(&x, &y, 100.0, 50, 1e-10).unwrap();
        assert!(b.coefficients[0].abs() < a.coefficients[0].abs());
    }
}
