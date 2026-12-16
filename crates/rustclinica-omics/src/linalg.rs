//! Small dense numerical helpers for omics: the leading eigenpairs of a symmetric matrix and
//! sample quantiles. Deterministic and dependency-free so results match on every platform.

use rustclinica_core::rng::Rng;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("linalg.rs");

// @glassbox:begin symmetric_jacobi
/// All eigenpairs of a small symmetric `m × m` matrix (row-major) by cyclic Jacobi rotations.
/// Returns eigenvalues in decreasing order and the matching eigenvectors as columns
/// (row-major `m × m`).
pub fn symmetric_jacobi(a: &[f64], m: usize) -> (Vec<f64>, Vec<f64>) {
    let mut a = a.to_vec();
    let mut v = vec![0.0; m * m];
    for i in 0..m {
        v[i * m + i] = 1.0;
    }
    for _sweep in 0..100 {
        let mut off = 0.0;
        for p in 0..m {
            for q in p + 1..m {
                off += a[p * m + q] * a[p * m + q];
            }
        }
        let scale: f64 = (0..m).map(|i| a[i * m + i].abs()).sum::<f64>().max(1e-300);
        if off.sqrt() <= 1e-15 * scale {
            break;
        }
        for p in 0..m {
            for q in p + 1..m {
                let apq = a[p * m + q];
                if apq.abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q * m + q] - a[p * m + p]) / (2.0 * apq);
                let sign = if theta < 0.0 { -1.0 } else { 1.0 };
                let t = sign / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..m {
                    let akp = a[k * m + p];
                    let akq = a[k * m + q];
                    a[k * m + p] = c * akp - s * akq;
                    a[k * m + q] = s * akp + c * akq;
                }
                for k in 0..m {
                    let apk = a[p * m + k];
                    let aqk = a[q * m + k];
                    a[p * m + k] = c * apk - s * aqk;
                    a[q * m + k] = s * apk + c * aqk;
                }
                for k in 0..m {
                    let vkp = v[k * m + p];
                    let vkq = v[k * m + q];
                    v[k * m + p] = c * vkp - s * vkq;
                    v[k * m + q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&x, &y| a[y * m + y].total_cmp(&a[x * m + x]).then(x.cmp(&y)));
    let vals = order.iter().map(|&i| a[i * m + i]).collect();
    let mut vecs = vec![0.0; m * m];
    for (c, &i) in order.iter().enumerate() {
        for k in 0..m {
            vecs[k * m + c] = v[k * m + i];
        }
    }
    (vals, vecs)
}
// @glassbox:end symmetric_jacobi

/// The leading eigenpairs of a symmetric matrix.
#[derive(Debug, Clone)]
pub struct Eigen {
    /// Eigenvalues, decreasing.
    pub values: Vec<f64>,
    /// Eigenvectors, one `Vec` of length n each, unit length, sign fixed so that the entry with
    /// the largest absolute value is positive.
    pub vectors: Vec<Vec<f64>>,
    pub iterations: usize,
    pub converged: bool,
}

// @glassbox:begin top_eigen
/// The `k` largest eigenpairs of a symmetric positive semi-definite `n × n` matrix `g`
/// (row-major), by subspace iteration with Rayleigh–Ritz (Jacobi on the small projected
/// matrix). A fixed seed makes the start, and so the result, deterministic.
pub fn top_eigen(g: &[f64], n: usize, k: usize) -> Eigen {
    let k = k.min(n);
    let m = (k + 4).min(n);
    let mut rng = Rng::new(0x0E1C_5EED);
    // Columns of an n × m block, stored column-major for cheap orthonormalisation.
    let mut v: Vec<Vec<f64>> = (0..m)
        .map(|_| (0..n).map(|_| rng.normal()).collect())
        .collect();
    let mut values = vec![0.0; k];
    let mut vectors = vec![vec![0.0; n]; k];
    let mut converged = false;
    let mut iterations = 0;
    let trace: f64 = (0..n).map(|i| g[i * n + i]).sum();
    for it in 1..=5000 {
        iterations = it;
        let q = orthonormalise(v);
        // W = G Q.
        let w: Vec<Vec<f64>> = q
            .iter()
            .map(|qc| {
                (0..n)
                    .map(|i| {
                        let row = &g[i * n..(i + 1) * n];
                        row.iter().zip(qc).map(|(a, b)| a * b).sum()
                    })
                    .collect()
            })
            .collect();
        // H = Qᵀ W (m × m, symmetric).
        let mut h = vec![0.0; m * m];
        for a in 0..m {
            for b in a..m {
                let s: f64 = q[a].iter().zip(&w[b]).map(|(x, y)| x * y).sum();
                h[a * m + b] = s;
                h[b * m + a] = s;
            }
        }
        let (lam, s) = symmetric_jacobi(&h, m);
        // Ritz vectors U = Q S and G U = W S.
        let combine = |basis: &[Vec<f64>], c: usize| -> Vec<f64> {
            let mut out = vec![0.0; n];
            for (a, col) in basis.iter().enumerate() {
                let coef = s[a * m + c];
                for i in 0..n {
                    out[i] += coef * col[i];
                }
            }
            out
        };
        let mut worst: f64 = 0.0;
        let mut next = Vec::with_capacity(m);
        for c in 0..m {
            let gu = combine(&w, c);
            if c < k {
                let u = combine(&q, c);
                let r: f64 = gu
                    .iter()
                    .zip(&u)
                    .map(|(a, b)| (a - lam[c] * b).powi(2))
                    .sum::<f64>()
                    .sqrt();
                worst = worst.max(r);
                values[c] = lam[c];
                vectors[c] = u;
            }
            next.push(gu);
        }
        v = next;
        if worst <= 1e-11 * trace.max(1e-300) {
            converged = true;
            break;
        }
    }
    for u in &mut vectors {
        let norm = u.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-300);
        let mut big = 0;
        for i in 0..n {
            if u[i].abs() > u[big].abs() {
                big = i;
            }
        }
        let sign = if u[big] < 0.0 { -1.0 } else { 1.0 };
        for x in u.iter_mut() {
            *x *= sign / norm;
        }
    }
    Eigen {
        values,
        vectors,
        iterations,
        converged,
    }
}
// @glassbox:end top_eigen

/// Modified Gram–Schmidt; a column that collapses is replaced by a unit basis vector.
fn orthonormalise(mut cols: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
    let n = cols.first().map_or(0, |c| c.len());
    for c in 0..cols.len() {
        for _pass in 0..2 {
            for b in 0..c {
                let d: f64 = cols[b].iter().zip(&cols[c]).map(|(x, y)| x * y).sum();
                let (head, tail) = cols.split_at_mut(c);
                for (t, h) in tail[0].iter_mut().zip(&head[b]) {
                    *t -= d * h;
                }
            }
        }
        let norm = cols[c].iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm > 1e-300 {
            for x in &mut cols[c] {
                *x /= norm;
            }
        } else {
            cols[c] = (0..n).map(|i| if i == c % n { 1.0 } else { 0.0 }).collect();
        }
    }
    cols
}

/// Sample quantile of sorted data, R's default (type 7, linear interpolation).
pub fn quantile_sorted(sorted: &[f64], p: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return f64::NAN;
    }
    let h = (n - 1) as f64 * p;
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(n - 1);
    sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jacobi_recovers_known_eigenvalues() {
        let a = [4.0, 1.0, 0.0, 1.0, 3.0, 1.0, 0.0, 1.0, 2.0];
        let (vals, vecs) = symmetric_jacobi(&a, 3);
        // Eigenvalues of this tridiagonal matrix: 3 + √3, 3, 3 − √3.
        let s3 = 3f64.sqrt();
        for (v, want) in vals.iter().zip([3.0 + s3, 3.0, 3.0 - s3]) {
            assert!((v - want).abs() < 1e-12, "{v} vs {want}");
        }
        // A v = λ v for the first pair.
        for i in 0..3 {
            let av: f64 = (0..3).map(|j| a[i * 3 + j] * vecs[j * 3]).sum();
            assert!((av - vals[0] * vecs[i * 3]).abs() < 1e-12);
        }
    }

    #[test]
    fn subspace_iteration_matches_jacobi() {
        let n = 30;
        let mut rng = Rng::new(3);
        let x: Vec<f64> = (0..n * 8).map(|_| rng.normal()).collect();
        let mut g = vec![0.0; n * n];
        for i in 0..n {
            for j in 0..n {
                g[i * n + j] = (0..8).map(|c| x[i * 8 + c] * x[j * 8 + c]).sum();
            }
        }
        let (full, _) = symmetric_jacobi(&g, n);
        let top = top_eigen(&g, n, 3);
        assert!(top.converged);
        for c in 0..3 {
            assert!((top.values[c] - full[c]).abs() < 1e-9 * full[0]);
        }
    }

    #[test]
    fn quantile_type_7() {
        let x = [1.0, 2.0, 3.0, 4.0, 10.0];
        assert_eq!(quantile_sorted(&x, 0.5), 3.0);
        assert_eq!(quantile_sorted(&x, 0.25), 2.0);
        assert_eq!(quantile_sorted(&x, 0.75), 4.0);
        assert!((quantile_sorted(&[1.0, 2.0, 3.0, 4.0], 0.25) - 1.75).abs() < 1e-15);
    }
}
