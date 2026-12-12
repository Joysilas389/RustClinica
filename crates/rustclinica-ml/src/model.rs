//! Model abstraction and recorded training.

use crate::logistic::LogisticRegression;
use crate::tree::DecisionTree;
use rustclinica_core::Result;
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};

/// Anything that produces a probability of the positive class.
pub trait Classifier {
    fn predict_proba(&self, xi: &[f64]) -> f64;
    fn predict_proba_batch(&self, x: &[Vec<f64>]) -> Vec<f64> {
        x.iter().map(|r| self.predict_proba(r)).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModelConfig {
    LogisticRegression {
        l2: f64,
        max_iter: usize,
        tol: f64,
    },
    DecisionTree {
        max_depth: usize,
        min_samples_leaf: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TrainedModel {
    LogisticRegression(LogisticRegression),
    DecisionTree(DecisionTree),
}

impl Classifier for TrainedModel {
    fn predict_proba(&self, xi: &[f64]) -> f64 {
        match self {
            TrainedModel::LogisticRegression(m) => m.predict_proba(xi),
            TrainedModel::DecisionTree(m) => m.predict_proba(xi),
        }
    }
}

const LOGISTIC_SOURCE: &str = include_str!("logistic.rs");
const TREE_SOURCE: &str = include_str!("tree.rs");

/// Train a model on the training design matrix, with a GlassBox record.
pub fn train(
    x: &[Vec<f64>],
    y: &[f64],
    feature_names: &[String],
    cfg: &ModelConfig,
) -> Result<(TrainedModel, StepRecord)> {
    let base = StepBuilder::begin("train", "training", "Train model")
        .parameters(serde_json::to_value(cfg).unwrap_or_default())
        .input(x.len(), feature_names.len(), "Training design matrix");
    let (model, mut step) = match cfg {
        ModelConfig::LogisticRegression { l2, max_iter, tol } => {
            let step = base
                .purpose("Estimate a logistic model of outcome probability as a linear function of the features on the log-odds scale.")
                .method("Minimise the L2-penalised negative log-likelihood −Σ[y log p + (1−y) log(1−p)] + (λ/2)‖β‖² (intercept unpenalised) by Newton–Raphson / IRLS, solving each Newton system by Cholesky decomposition. Stops when the largest parameter update is below tol.")
                .implementation(Implementation::new("rustclinica_ml::logistic::fit_logistic", "crates/rustclinica-ml/src/logistic.rs", LOGISTIC_SOURCE))
                .limitation("Assumes a linear relationship between features and log-odds; no interactions unless engineered.")
                .limitation("Penalised coefficients are biased towards zero; they are not suitable for causal interpretation.");
            let m = LogisticRegression::fit(x, y, *l2, *max_iter, *tol)?;
            let mut step = step;
            if !m.converged {
                step.warn(format!(
                    "Newton–Raphson did not converge in {} iterations; results may be unreliable.",
                    m.iterations
                ));
            }
            step.artifacts(serde_json::json!({
                "intercept": m.intercept,
                "coefficients": feature_names.iter().zip(&m.coefficients).map(|(n, b)| serde_json::json!({"feature": n, "beta": b})).collect::<Vec<_>>(),
                "iterations": m.iterations,
                "converged": m.converged,
                "penalised_neg_log_likelihood": m.objective,
            }));
            (TrainedModel::LogisticRegression(m), step)
        }
        ModelConfig::DecisionTree {
            max_depth,
            min_samples_leaf,
        } => {
            let step = base
                .purpose("Learn a hierarchy of single-feature threshold rules that partition patients into groups with different outcome rates.")
                .method("CART: greedy recursive binary splitting maximising Gini impurity decrease, limited by max_depth and min_samples_leaf. Leaf probability is the Laplace-smoothed positive fraction.")
                .implementation(Implementation::new("rustclinica_ml::tree::build", "crates/rustclinica-ml/src/tree.rs", TREE_SOURCE))
                .limitation("Single trees have high variance: small data changes can produce very different trees.")
                .limitation("Probabilities are piecewise-constant and often poorly calibrated.");
            let m = DecisionTree::fit(x, y, *max_depth, *min_samples_leaf)?;
            let mut step = step;
            step.artifacts(serde_json::json!({ "tree": m.root, "impurity_importance": feature_names.iter().zip(m.impurity_importance()).map(|(n, v)| serde_json::json!({"feature": n, "importance": v})).collect::<Vec<_>>() }));
            (TrainedModel::DecisionTree(m), step)
        }
    };
    step.output(x.len(), feature_names.len(), "Fitted model parameters");
    Ok((model, step.finish()))
}
