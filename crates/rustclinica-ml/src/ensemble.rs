//! Tree ensembles: random forest and gradient boosting.
//!
//! Both are built on one regression-tree grower. For a node holding rows S
//! with targets tᵢ and weights wᵢ, a split into L and R is scored as
//!
//! ```text
//! gain = (Σ_L t)² / (Σ_L w + λ) + (Σ_R t)² / (Σ_R w + λ) − (Σ_S t)² / (Σ_S w + λ)
//! ```
//!
//! * Random forest: t = y, w = 1, λ = 0. This is variance reduction, which for a
//!   0/1 outcome chooses the same splits as Gini impurity.
//! * Gradient boosting: t = y − p (the negative gradient of log-loss), w = p(1 − p)
//!   (its second derivative), λ = 1. This is the second-order (Newton) gain.
//!
//! Every node also stores its value, so a prediction can be decomposed exactly
//! along its decision path (see [`PathContribution`]).

use crate::logistic::sigmoid;
use crate::metrics::auroc;
use rustclinica_core::rng::Rng;
use rustclinica_core::{math, Error, Result};
use serde::{Deserialize, Serialize};

/// A split: rows with `x[feature] <= threshold` go to `left`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Split {
    pub feature: usize,
    pub threshold: f64,
    pub left: usize,
    pub right: usize,
    pub gain: f64,
}

/// One node of a flat tree. `value` is the node's prediction (a probability
/// for random-forest trees, a log-odds increment for boosting trees).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlatNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<Split>,
    pub value: f64,
    pub samples: usize,
}

/// A tree stored as a node array; node 0 is the root.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlatTree {
    pub nodes: Vec<FlatNode>,
}

impl FlatTree {
    pub fn predict(&self, xi: &[f64]) -> f64 {
        let mut i = 0;
        while let Some(s) = &self.nodes[i].split {
            i = if xi[s.feature] <= s.threshold {
                s.left
            } else {
                s.right
            };
        }
        self.nodes[i].value
    }

    /// Add each split's change in node value to its feature (Saabas path
    /// attribution); returns the root value. root + Σ contributions = predict(xi).
    pub fn attribute(&self, xi: &[f64], contributions: &mut [f64]) -> f64 {
        let mut i = 0;
        while let Some(s) = &self.nodes[i].split {
            let next = if xi[s.feature] <= s.threshold {
                s.left
            } else {
                s.right
            };
            contributions[s.feature] += self.nodes[next].value - self.nodes[i].value;
            i = next;
        }
        self.nodes[0].value
    }

    fn add_gains(&self, imp: &mut [f64]) {
        for n in &self.nodes {
            if let Some(s) = &n.split {
                imp[s.feature] += s.gain;
            }
        }
    }
}

/// How leaf (and node) values are computed from the rows they hold.
#[derive(Clone, Copy)]
enum LeafRule {
    /// (Σy + 1) / (n + 2): Laplace-smoothed positive fraction.
    Smoothed,
    /// Σ(y − p) / (Σ p(1 − p) + λ): one Newton step on log-loss.
    Newton { lambda: f64 },
}

struct Grower<'a> {
    x: &'a [Vec<f64>],
    t: &'a [f64],
    w: &'a [f64],
    lambda: f64,
    rule: LeafRule,
    max_depth: usize,
    min_leaf: usize,
    /// Features considered at each split (all when ≥ the feature count).
    mtry: usize,
    rng: &'a mut Rng,
    nodes: Vec<FlatNode>,
}

// @glassbox:begin grow
impl Grower<'_> {
    fn value(&self, idx: &[usize]) -> f64 {
        let st: f64 = idx.iter().map(|&i| self.t[i]).sum();
        match self.rule {
            LeafRule::Smoothed => (st + 1.0) / (idx.len() as f64 + 2.0),
            LeafRule::Newton { lambda } => {
                st / (idx.iter().map(|&i| self.w[i]).sum::<f64>() + lambda)
            }
        }
    }

    fn candidate_features(&mut self) -> Vec<usize> {
        let p = self.x[0].len();
        let mut f: Vec<usize> = (0..p).collect();
        if self.mtry < p {
            // Partial Fisher–Yates: the first mtry entries are a uniform sample.
            for i in 0..self.mtry {
                let j = i + self.rng.below(p - i);
                f.swap(i, j);
            }
            f.truncate(self.mtry);
            f.sort_unstable();
        }
        f
    }

    /// Grow the subtree for rows `idx` and return its node index.
    fn grow(&mut self, idx: &[usize], depth: usize) -> usize {
        let id = self.nodes.len();
        self.nodes.push(FlatNode {
            split: None,
            value: self.value(idx),
            samples: idx.len(),
        });
        if depth >= self.max_depth || idx.len() < 2 * self.min_leaf {
            return id;
        }
        let (st, sw) = idx
            .iter()
            .fold((0.0, 0.0), |(a, b), &i| (a + self.t[i], b + self.w[i]));
        let parent = st * st / (sw + self.lambda);
        let mut best: Option<(f64, usize, f64)> = None;
        for f in self.candidate_features() {
            let mut order = idx.to_vec();
            order.sort_by(|&a, &b| self.x[a][f].total_cmp(&self.x[b][f]).then(a.cmp(&b)));
            let (mut lt, mut lw) = (0.0, 0.0);
            for k in 0..order.len() - 1 {
                lt += self.t[order[k]];
                lw += self.w[order[k]];
                let (a, b) = (self.x[order[k]][f], self.x[order[k + 1]][f]);
                let nl = k + 1;
                if a == b || nl < self.min_leaf || order.len() - nl < self.min_leaf {
                    continue;
                }
                let (rt, rw) = (st - lt, sw - lw);
                let gain = lt * lt / (lw + self.lambda) + rt * rt / (rw + self.lambda) - parent;
                if best.is_none_or_lower(gain) {
                    best = Some((gain, f, 0.5 * (a + b)));
                }
            }
        }
        if let Some((gain, feature, threshold)) = best.filter(|b| b.0 > 1e-12) {
            let (l, r): (Vec<usize>, Vec<usize>) =
                idx.iter().partition(|&&i| self.x[i][feature] <= threshold);
            let left = self.grow(&l, depth + 1);
            let right = self.grow(&r, depth + 1);
            self.nodes[id].split = Some(Split {
                feature,
                threshold,
                left,
                right,
                gain,
            });
        }
        id
    }
}
// @glassbox:end grow

trait BestExt {
    fn is_none_or_lower(&self, gain: f64) -> bool;
}
impl BestExt for Option<(f64, usize, f64)> {
    fn is_none_or_lower(&self, gain: f64) -> bool {
        match self {
            None => true,
            Some((g, ..)) => gain > g + 1e-12,
        }
    }
}

fn check(x: &[Vec<f64>], y: &[f64], what: &str) -> Result<()> {
    if x.is_empty() || x.len() != y.len() || x[0].is_empty() {
        return Err(Error::InsufficientData(format!(
            "{what} needs matching non-empty X and y"
        )));
    }
    Ok(())
}

fn normalised(mut v: Vec<f64>) -> Vec<f64> {
    let s: f64 = v.iter().sum();
    if s > 0.0 {
        v.iter_mut().for_each(|x| *x /= s);
    }
    v
}

/// Bagged decision trees with per-split feature subsampling (Breiman 2001).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RandomForest {
    pub trees: Vec<FlatTree>,
    pub max_features: usize,
    pub n_features: usize,
    /// AUROC of out-of-bag predictions (each training row scored only by trees
    /// that did not see it): an honest internal estimate.
    pub oob_auroc: Option<f64>,
    /// Training rows that were out of bag for at least one tree.
    pub oob_rows: usize,
}

impl RandomForest {
    // @glassbox:begin fit_forest
    pub fn fit_forest(
        x: &[Vec<f64>],
        y: &[f64],
        n_trees: usize,
        max_depth: usize,
        min_samples_leaf: usize,
        max_features: Option<usize>,
        seed: u64,
    ) -> Result<Self> {
        check(x, y, "random forest")?;
        if n_trees == 0 {
            return Err(Error::Config("n_trees must be at least 1".into()));
        }
        let (n, p) = (x.len(), x[0].len());
        let mtry = max_features
            .unwrap_or_else(|| (p as f64).sqrt().round() as usize)
            .clamp(1, p);
        let ones = vec![1.0; n];
        let mut rng = Rng::new(seed);
        let mut trees = Vec::with_capacity(n_trees);
        let (mut oob_sum, mut oob_cnt) = (vec![0.0; n], vec![0usize; n]);
        for _ in 0..n_trees {
            // Bootstrap: n draws with replacement.
            let mut in_bag = vec![false; n];
            let idx: Vec<usize> = (0..n)
                .map(|_| {
                    let i = rng.below(n);
                    in_bag[i] = true;
                    i
                })
                .collect();
            let mut g = Grower {
                x,
                t: y,
                w: &ones,
                lambda: 0.0,
                rule: LeafRule::Smoothed,
                max_depth,
                min_leaf: min_samples_leaf.max(1),
                mtry,
                rng: &mut rng,
                nodes: Vec::new(),
            };
            g.grow(&idx, 0);
            let tree = FlatTree { nodes: g.nodes };
            for i in (0..n).filter(|&i| !in_bag[i]) {
                oob_sum[i] += tree.predict(&x[i]);
                oob_cnt[i] += 1;
            }
            trees.push(tree);
        }
        let oob: Vec<usize> = (0..n).filter(|&i| oob_cnt[i] > 0).collect();
        let op: Vec<f64> = oob
            .iter()
            .map(|&i| oob_sum[i] / oob_cnt[i] as f64)
            .collect();
        let oy: Vec<f64> = oob.iter().map(|&i| y[i]).collect();
        Ok(Self {
            trees,
            max_features: mtry,
            n_features: p,
            oob_auroc: auroc(&op, &oy).map(|a| a.0),
            oob_rows: oob.len(),
        })
    }
    // @glassbox:end fit_forest

    pub fn predict_proba(&self, xi: &[f64]) -> f64 {
        self.trees.iter().map(|t| t.predict(xi)).sum::<f64>() / self.trees.len() as f64
    }

    /// Mean decrease in impurity per feature over all trees, normalised to sum to 1.
    pub fn impurity_importance(&self) -> Vec<f64> {
        let mut imp = vec![0.0; self.n_features];
        self.trees.iter().for_each(|t| t.add_gains(&mut imp));
        normalised(imp)
    }

    /// Exact decomposition on the probability scale, averaged over trees.
    pub fn attribute(&self, xi: &[f64]) -> PathContribution {
        let k = self.trees.len() as f64;
        let mut c = vec![0.0; self.n_features];
        let base = self
            .trees
            .iter()
            .map(|t| t.attribute(xi, &mut c))
            .sum::<f64>()
            / k;
        c.iter_mut().for_each(|v| *v /= k);
        PathContribution {
            baseline: base,
            contributions: c,
            prediction: self.predict_proba(xi),
        }
    }
}

/// Gradient-boosted trees for log-loss with Newton leaf values (Friedman 2001;
/// second-order gain as in Chen & Guestrin 2016).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientBoosting {
    /// Initial log-odds: logit of the training prevalence.
    pub init: f64,
    pub learning_rate: f64,
    pub trees: Vec<FlatTree>,
    pub n_features: usize,
    /// Mean training log-loss after each boosting round.
    pub training_log_loss: Vec<f64>,
}

fn log_loss(f: &[f64], y: &[f64]) -> f64 {
    f.iter()
        .zip(y)
        .map(|(fi, yi)| {
            let p = sigmoid(*fi).clamp(1e-15, 1.0 - 1e-15);
            -(yi * math::ln(p) + (1.0 - yi) * math::ln(1.0 - p))
        })
        .sum::<f64>()
        / y.len() as f64
}

impl GradientBoosting {
    // @glassbox:begin fit_boosting
    #[allow(clippy::too_many_arguments)]
    pub fn fit_boosting(
        x: &[Vec<f64>],
        y: &[f64],
        n_estimators: usize,
        learning_rate: f64,
        max_depth: usize,
        min_samples_leaf: usize,
        subsample: f64,
        seed: u64,
    ) -> Result<Self> {
        check(x, y, "gradient boosting")?;
        if n_estimators == 0 || !(learning_rate > 0.0 && learning_rate <= 1.0) {
            return Err(Error::Config(
                "gradient boosting needs n_estimators ≥ 1 and 0 < learning_rate ≤ 1".into(),
            ));
        }
        if !(subsample > 0.0 && subsample <= 1.0) {
            return Err(Error::Config("subsample must be in (0, 1]".into()));
        }
        let (n, p) = (x.len(), x[0].len());
        let prev = (y.iter().sum::<f64>() / n as f64).clamp(1e-6, 1.0 - 1e-6);
        let init = math::ln(prev / (1.0 - prev));
        let mut f = vec![init; n];
        let mut rng = Rng::new(seed);
        let k = ((subsample * n as f64).round() as usize).clamp(1, n);
        let mut trees = Vec::with_capacity(n_estimators);
        let mut training_log_loss = Vec::with_capacity(n_estimators);
        for _ in 0..n_estimators {
            let prob: Vec<f64> = f.iter().map(|&v| sigmoid(v)).collect();
            let grad: Vec<f64> = y.iter().zip(&prob).map(|(yi, pi)| yi - pi).collect();
            let hess: Vec<f64> = prob.iter().map(|pi| (pi * (1.0 - pi)).max(1e-12)).collect();
            let mut rows: Vec<usize> = (0..n).collect();
            if k < n {
                rng.shuffle(&mut rows);
                rows.truncate(k);
                rows.sort_unstable();
            }
            let mut g = Grower {
                x,
                t: &grad,
                w: &hess,
                lambda: 1.0,
                rule: LeafRule::Newton { lambda: 1.0 },
                max_depth,
                min_leaf: min_samples_leaf.max(1),
                mtry: p,
                rng: &mut rng,
                nodes: Vec::new(),
            };
            g.grow(&rows, 0);
            let tree = FlatTree { nodes: g.nodes };
            for (fi, xi) in f.iter_mut().zip(x) {
                *fi += learning_rate * tree.predict(xi);
            }
            training_log_loss.push(log_loss(&f, y));
            trees.push(tree);
        }
        Ok(Self {
            init,
            learning_rate,
            trees,
            n_features: p,
            training_log_loss,
        })
    }
    // @glassbox:end fit_boosting

    pub fn log_odds(&self, xi: &[f64]) -> f64 {
        self.init + self.learning_rate * self.trees.iter().map(|t| t.predict(xi)).sum::<f64>()
    }

    pub fn predict_proba(&self, xi: &[f64]) -> f64 {
        sigmoid(self.log_odds(xi))
    }

    /// Total split gain per feature over all trees, normalised to sum to 1.
    pub fn gain_importance(&self) -> Vec<f64> {
        let mut imp = vec![0.0; self.n_features];
        self.trees.iter().for_each(|t| t.add_gains(&mut imp));
        normalised(imp)
    }

    /// Exact decomposition on the log-odds scale.
    pub fn attribute(&self, xi: &[f64]) -> PathContribution {
        let mut c = vec![0.0; self.n_features];
        let roots: f64 = self.trees.iter().map(|t| t.attribute(xi, &mut c)).sum();
        c.iter_mut().for_each(|v| *v *= self.learning_rate);
        PathContribution {
            baseline: self.init + self.learning_rate * roots,
            contributions: c,
            prediction: self.log_odds(xi),
        }
    }
}

/// prediction = baseline + Σ contributions, exactly (up to rounding).
pub struct PathContribution {
    pub baseline: f64,
    pub contributions: Vec<f64>,
    pub prediction: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// y depends on x0 (threshold) and an interaction of x1 and x2; x3 is noise.
    fn data(n: usize, seed: u64) -> (Vec<Vec<f64>>, Vec<f64>) {
        let mut r = Rng::new(seed);
        let x: Vec<Vec<f64>> = (0..n)
            .map(|_| (0..4).map(|_| r.next_f64()).collect())
            .collect();
        let y = x
            .iter()
            .map(|v| {
                let signal =
                    (v[0] > 0.6) as u8 as f64 + ((v[1] > 0.5) == (v[2] > 0.5)) as u8 as f64;
                (r.next_f64() < 0.1 + 0.4 * signal) as u8 as f64
            })
            .collect();
        (x, y)
    }

    fn test_auc(pred: impl Fn(&[f64]) -> f64) -> f64 {
        let (x, y) = data(600, 99);
        let p: Vec<f64> = x.iter().map(|v| pred(v)).collect();
        auroc(&p, &y).unwrap().0
    }

    #[test]
    fn forest_learns_and_is_deterministic() {
        let (x, y) = data(800, 1);
        let f = RandomForest::fit_forest(&x, &y, 60, 6, 5, None, 7).unwrap();
        assert_eq!(f.max_features, 2);
        assert!(test_auc(|v| f.predict_proba(v)) > 0.72);
        assert!(f.oob_auroc.unwrap() > 0.65 && f.oob_rows > 700);
        let again = RandomForest::fit_forest(&x, &y, 60, 6, 5, None, 7).unwrap();
        assert_eq!(f, again);
        let imp = f.impurity_importance();
        assert!(
            imp[3] < imp[0],
            "noise feature should rank below x0: {imp:?}"
        );
    }

    #[test]
    fn boosting_learns_and_loss_decreases() {
        let (x, y) = data(800, 2);
        let g = GradientBoosting::fit_boosting(&x, &y, 80, 0.1, 3, 10, 0.8, 11).unwrap();
        assert!(test_auc(|v| g.predict_proba(v)) > 0.72);
        let l = &g.training_log_loss;
        assert!(l.last().unwrap() < &l[0]);
        assert_eq!(
            g,
            GradientBoosting::fit_boosting(&x, &y, 80, 0.1, 3, 10, 0.8, 11).unwrap()
        );
    }

    #[test]
    fn path_attributions_sum_to_prediction() {
        let (x, y) = data(300, 3);
        let f = RandomForest::fit_forest(&x, &y, 10, 4, 5, None, 1).unwrap();
        let g = GradientBoosting::fit_boosting(&x, &y, 10, 0.3, 3, 5, 1.0, 1).unwrap();
        for xi in x.iter().take(20) {
            for a in [f.attribute(xi), g.attribute(xi)] {
                let s = a.baseline + a.contributions.iter().sum::<f64>();
                assert!((s - a.prediction).abs() < 1e-9, "{s} vs {}", a.prediction);
            }
        }
    }

    #[test]
    fn invalid_settings_are_rejected() {
        let (x, y) = data(50, 4);
        assert!(RandomForest::fit_forest(&x, &y, 0, 3, 1, None, 1).is_err());
        assert!(GradientBoosting::fit_boosting(&x, &y, 10, 0.0, 3, 1, 1.0, 1).is_err());
        assert!(GradientBoosting::fit_boosting(&x, &y, 10, 0.1, 3, 1, 1.5, 1).is_err());
    }
}
