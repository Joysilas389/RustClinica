//! CART decision tree classifier.

use rustclinica_core::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "node", rename_all = "snake_case")]
pub enum Node {
    Leaf {
        probability: f64,
        samples: usize,
    },
    Split {
        feature: usize,
        threshold: f64,
        left: Box<Node>,
        right: Box<Node>,
        samples: usize,
        impurity_decrease: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionTree {
    pub root: Node,
    pub max_depth: usize,
    pub min_samples_leaf: usize,
    pub n_features: usize,
}

fn gini(pos: f64, n: f64) -> f64 {
    if n == 0.0 {
        return 0.0;
    }
    let p = pos / n;
    2.0 * p * (1.0 - p)
}

impl DecisionTree {
    pub fn fit(
        x: &[Vec<f64>],
        y: &[f64],
        max_depth: usize,
        min_samples_leaf: usize,
    ) -> Result<Self> {
        if x.is_empty() || x.len() != y.len() {
            return Err(Error::InsufficientData(
                "decision tree needs matching non-empty X and y".into(),
            ));
        }
        let idx: Vec<usize> = (0..x.len()).collect();
        let n_features = x[0].len();
        let root = build(x, y, &idx, 0, max_depth, min_samples_leaf.max(1));
        Ok(Self {
            root,
            max_depth,
            min_samples_leaf,
            n_features,
        })
    }

    pub fn predict_proba(&self, xi: &[f64]) -> f64 {
        let mut node = &self.root;
        loop {
            match node {
                Node::Leaf { probability, .. } => return *probability,
                Node::Split {
                    feature,
                    threshold,
                    left,
                    right,
                    ..
                } => {
                    node = if xi[*feature] <= *threshold {
                        left
                    } else {
                        right
                    };
                }
            }
        }
    }

    /// Total weighted Gini decrease per feature, normalised to sum to 1 (training-data, "MDI" importance).
    pub fn impurity_importance(&self) -> Vec<f64> {
        let mut imp = vec![0.0; self.n_features];
        fn walk(n: &Node, imp: &mut [f64]) {
            if let Node::Split {
                feature,
                left,
                right,
                impurity_decrease,
                ..
            } = n
            {
                imp[*feature] += impurity_decrease;
                walk(left, imp);
                walk(right, imp);
            }
        }
        walk(&self.root, &mut imp);
        let s: f64 = imp.iter().sum();
        if s > 0.0 {
            imp.iter_mut().for_each(|v| *v /= s);
        }
        imp
    }
}

// @glassbox:begin build
/// Recursively grow the tree. At each node choose the (feature, threshold) that
/// maximises n·G(parent) − n_L·G(left) − n_R·G(right), with Gini G = 2p(1 − p),
/// thresholds at midpoints between consecutive distinct sorted values. Leaves
/// predict the Laplace-smoothed positive fraction (k + 1)/(n + 2).
#[allow(clippy::needless_range_loop)]
fn build(
    x: &[Vec<f64>],
    y: &[f64],
    idx: &[usize],
    depth: usize,
    max_depth: usize,
    min_leaf: usize,
) -> Node {
    let n = idx.len() as f64;
    let pos: f64 = idx.iter().map(|&i| y[i]).sum();
    let leaf = Node::Leaf {
        probability: (pos + 1.0) / (n + 2.0),
        samples: idx.len(),
    };
    if depth >= max_depth || idx.len() < 2 * min_leaf || pos == 0.0 || pos == n {
        return leaf;
    }
    let parent = n * gini(pos, n);
    let mut best: Option<(f64, usize, f64)> = None;
    for f in 0..x[0].len() {
        let mut order = idx.to_vec();
        order.sort_by(|&a, &b| x[a][f].total_cmp(&x[b][f]).then(a.cmp(&b)));
        let mut left_pos = 0.0;
        for k in 0..order.len() - 1 {
            left_pos += y[order[k]];
            let nl = (k + 1) as f64;
            let (a, b) = (x[order[k]][f], x[order[k + 1]][f]);
            if a == b || k + 1 < min_leaf || order.len() - (k + 1) < min_leaf {
                continue;
            }
            let gain = parent - nl * gini(left_pos, nl) - (n - nl) * gini(pos - left_pos, n - nl);
            if best.map_or(true, |(g, ..)| gain > g + 1e-12) {
                best = Some((gain, f, 0.5 * (a + b)));
            }
        }
    }
    match best {
        Some((gain, feature, threshold)) if gain > 1e-12 => {
            let (l, r): (Vec<usize>, Vec<usize>) =
                idx.iter().partition(|&&i| x[i][feature] <= threshold);
            Node::Split {
                feature,
                threshold,
                left: Box::new(build(x, y, &l, depth + 1, max_depth, min_leaf)),
                right: Box::new(build(x, y, &r, depth + 1, max_depth, min_leaf)),
                samples: idx.len(),
                impurity_decrease: gain,
            }
        }
        _ => leaf,
    }
}
// @glassbox:end build

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_threshold() {
        let x: Vec<Vec<f64>> = (0..100)
            .map(|i| vec![i as f64, (i * 7 % 13) as f64])
            .collect();
        let y: Vec<f64> = (0..100).map(|i| if i >= 60 { 1.0 } else { 0.0 }).collect();
        let t = DecisionTree::fit(&x, &y, 3, 1).unwrap();
        match &t.root {
            Node::Split {
                feature, threshold, ..
            } => {
                assert_eq!(*feature, 0);
                assert_eq!(*threshold, 59.5);
            }
            _ => panic!("expected split"),
        }
        assert!(t.predict_proba(&[80.0, 0.0]) > 0.9);
        assert!(t.predict_proba(&[10.0, 0.0]) < 0.1);
        assert!((t.impurity_importance()[0] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn respects_depth_limit() {
        let x: Vec<Vec<f64>> = (0..64).map(|i| vec![i as f64]).collect();
        let y: Vec<f64> = (0..64).map(|i| (i % 2) as f64).collect();
        let t = DecisionTree::fit(&x, &y, 2, 1).unwrap();
        fn depth(n: &Node) -> usize {
            match n {
                Node::Leaf { .. } => 0,
                Node::Split { left, right, .. } => 1 + depth(left).max(depth(right)),
            }
        }
        assert!(depth(&t.root) <= 2);
    }
}
