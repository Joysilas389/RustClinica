//! Model abstraction and recorded training.

use crate::elastic_net::ElasticNetLogistic;
use crate::ensemble::{GradientBoosting, RandomForest};
use crate::logistic::LogisticRegression;
use crate::neural_net::{fit_neural_net, Activation, NeuralNet};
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
    /// LASSO (alpha = 1), ridge (alpha = 0) or a mixture.
    ElasticNetLogistic {
        lambda: f64,
        alpha: f64,
        max_iter: usize,
        tol: f64,
    },
    RandomForest {
        n_trees: usize,
        max_depth: usize,
        min_samples_leaf: usize,
        /// Features tried at each split; default round(√p).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_features: Option<usize>,
        seed: u64,
    },
    GradientBoosting {
        n_estimators: usize,
        learning_rate: f64,
        max_depth: usize,
        min_samples_leaf: usize,
        /// Fraction of training rows sampled (without replacement) per round.
        subsample: f64,
        seed: u64,
    },
    /// Tabular multi-layer perceptron (MLP) trained with AdamW, inverted dropout
    /// and stratified 15% internal validation early stopping.
    NeuralNet {
        hidden_layers: Vec<usize>,
        activation: Activation,
        learning_rate: f64,
        weight_decay: f64,
        dropout: f64,
        epochs: usize,
        batch_size: usize,
        patience: usize,
        seed: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TrainedModel {
    LogisticRegression(LogisticRegression),
    DecisionTree(DecisionTree),
    ElasticNetLogistic(ElasticNetLogistic),
    RandomForest(RandomForest),
    GradientBoosting(GradientBoosting),
    NeuralNet(NeuralNet),
}

impl Classifier for TrainedModel {
    fn predict_proba(&self, xi: &[f64]) -> f64 {
        match self {
            TrainedModel::LogisticRegression(m) => m.predict_proba(xi),
            TrainedModel::DecisionTree(m) => m.predict_proba(xi),
            TrainedModel::ElasticNetLogistic(m) => m.predict_proba(xi),
            TrainedModel::RandomForest(m) => m.predict_proba(xi),
            TrainedModel::GradientBoosting(m) => m.predict_proba(xi),
            TrainedModel::NeuralNet(m) => m.predict_proba(xi),
        }
    }
}

const LOGISTIC_SOURCE: &str = include_str!("logistic.rs");
const TREE_SOURCE: &str = include_str!("tree.rs");
const ELASTIC_NET_SOURCE: &str = include_str!("elastic_net.rs");
const ENSEMBLE_SOURCE: &str = include_str!("ensemble.rs");
const NEURAL_NET_SOURCE: &str = include_str!("neural_net.rs");

fn importance_json(names: &[String], v: Vec<f64>) -> serde_json::Value {
    names
        .iter()
        .zip(v)
        .map(|(n, v)| serde_json::json!({"feature": n, "importance": v}))
        .collect()
}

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
        ModelConfig::ElasticNetLogistic {
            lambda,
            alpha,
            max_iter,
            tol,
        } => {
            let mut step = base
                .purpose("Estimate a logistic model with shrinkage: the L1 part sets weak predictors exactly to zero (variable selection), the L2 part stabilises correlated predictors.")
                .method("Minimise −Σ[y log p + (1−y) log(1−p)] + λ[α‖β‖₁ + (1−α)/2‖β‖²] (intercept unpenalised) by IRLS with cyclic coordinate descent and soft-thresholding (glmnet algorithm, Friedman, Hastie & Tibshirani 2010). α = 1 is the LASSO, α = 0 is ridge.")
                .implementation(Implementation::new("rustclinica_ml::elastic_net::ElasticNetLogistic::fit", "crates/rustclinica-ml/src/elastic_net.rs", ELASTIC_NET_SOURCE))
                .limitation("λ is fixed by the user here; choosing it by cross-validation is planned. Coefficients are shrunk and not suitable for causal interpretation.")
                .limitation("Variable selection by the LASSO is unstable when predictors are correlated; do not read a zero coefficient as 'no association'.");
            let m = ElasticNetLogistic::fit(x, y, *lambda, *alpha, *max_iter, *tol)?;
            if !m.converged {
                step.warn(format!(
                    "Coordinate descent did not converge in {} iterations.",
                    m.iterations
                ));
            }
            step.artifacts(serde_json::json!({
                "intercept": m.intercept,
                "coefficients": feature_names.iter().zip(&m.coefficients).map(|(n, b)| serde_json::json!({"feature": n, "beta": b})).collect::<Vec<_>>(),
                "selected": m.selected,
                "iterations": m.iterations,
                "converged": m.converged,
                "penalised_neg_log_likelihood": m.objective,
            }));
            (TrainedModel::ElasticNetLogistic(m), step)
        }
        ModelConfig::RandomForest {
            n_trees,
            max_depth,
            min_samples_leaf,
            max_features,
            seed,
        } => {
            let mut step = base
                .purpose("Average many decorrelated decision trees to capture non-linear effects and interactions with lower variance than a single tree.")
                .method("Random forest (Breiman 2001): each tree is grown on a bootstrap sample of the training rows, considering a random subset of features at every split (default round(√p)); splits maximise variance reduction of the 0/1 outcome (equivalent to Gini). Leaves predict the Laplace-smoothed positive fraction; the forest averages tree probabilities. Out-of-bag AUROC scores each row only with trees that did not see it.")
                .implementation(Implementation::new("rustclinica_ml::ensemble::RandomForest::fit_forest", "crates/rustclinica-ml/src/ensemble.rs", ENSEMBLE_SOURCE))
                .implementation(Implementation::new("rustclinica_ml::ensemble::Grower::grow", "crates/rustclinica-ml/src/ensemble.rs", ENSEMBLE_SOURCE))
                .limitation("Averaged probabilities are often too moderate (pulled towards the prevalence); check the calibration plot.")
                .limitation("Impurity importance is biased towards continuous and high-cardinality features; prefer permutation importance on the test set.");
            let m = RandomForest::fit_forest(
                x,
                y,
                *n_trees,
                *max_depth,
                *min_samples_leaf,
                *max_features,
                *seed,
            )?;
            step.artifacts(serde_json::json!({
                "trees": m.trees.len(),
                "max_features": m.max_features,
                "oob_auroc": m.oob_auroc,
                "oob_rows": m.oob_rows,
                "impurity_importance": importance_json(feature_names, m.impurity_importance()),
            }));
            (TrainedModel::RandomForest(m), step)
        }
        ModelConfig::GradientBoosting {
            n_estimators,
            learning_rate,
            max_depth,
            min_samples_leaf,
            subsample,
            seed,
        } => {
            let mut step = base
                .purpose("Build an additive model of shallow trees, each correcting the errors of those before it, to capture non-linear effects and interactions.")
                .method("Gradient boosting for log-loss (Friedman 2001) with second-order (Newton) split gain and leaf values Σ(y − p)/(Σp(1 − p) + λ), λ = 1, as in XGBoost (Chen & Guestrin 2016). Starts from the logit of the training prevalence; each round fits a tree to the current gradients on a row subsample and adds it scaled by the learning rate.")
                .implementation(Implementation::new("rustclinica_ml::ensemble::GradientBoosting::fit_boosting", "crates/rustclinica-ml/src/ensemble.rs", ENSEMBLE_SOURCE))
                .implementation(Implementation::new("rustclinica_ml::ensemble::Grower::grow", "crates/rustclinica-ml/src/ensemble.rs", ENSEMBLE_SOURCE))
                .limitation("Many rounds or deep trees overfit; compare training and test performance and use cross-validation. Early stopping is not implemented yet.")
                .limitation("Gain importance describes the training fit, not causal relevance.");
            let m = GradientBoosting::fit_boosting(
                x,
                y,
                *n_estimators,
                *learning_rate,
                *max_depth,
                *min_samples_leaf,
                *subsample,
                *seed,
            )?;
            step.artifacts(serde_json::json!({
                "init_log_odds": m.init,
                "trees": m.trees.len(),
                "training_log_loss": m.training_log_loss,
                "gain_importance": importance_json(feature_names, m.gain_importance()),
            }));
            (TrainedModel::GradientBoosting(m), step)
        }
        ModelConfig::NeuralNet {
            hidden_layers,
            activation,
            learning_rate,
            weight_decay,
            dropout,
            epochs,
            batch_size,
            patience,
            seed,
        } => {
            let mut step = base
                .purpose("Learn non-linear feature representations and higher-order clinical interactions with a tabular multi-layer perceptron (MLP).")
                .method("Feed-forward neural network trained on binary cross-entropy loss with AdamW (β₁ = 0.9, β₂ = 0.999, ε = 1e-8, decoupled L2 weight decay), inverted dropout, He/Xavier weight initialisation, mini-batch shuffling and deterministic stratified 15% internal validation early stopping (when n ≥ 40, restoring best validation weights).")
                .implementation(Implementation::new("rustclinica_ml::neural_net::fit_neural_net", "crates/rustclinica-ml/src/neural_net.rs", NEURAL_NET_SOURCE))
                .limitation("Neural networks are sensitive to feature scaling, learning rate and regularisation; compare against penalised logistic regression and tree ensembles on the same test split.")
                .limitation("Small clinical cohorts can overfit even with dropout and early stopping; inspect both training and test calibration.");
            let m = fit_neural_net(
                x,
                y,
                feature_names,
                hidden_layers,
                *activation,
                *learning_rate,
                *weight_decay,
                *dropout,
                *epochs,
                *batch_size,
                *patience,
                *seed,
            )?;
            step.artifacts(serde_json::json!({
                "epochs_run": m.epochs_run,
                "best_epoch": m.best_epoch,
                "n_params": m.n_params,
                "train_loss": m.train_loss,
                "val_loss": m.val_loss,
            }));
            (TrainedModel::NeuralNet(m), step)
        }
    };
    step.output(x.len(), feature_names.len(), "Fitted model parameters");
    Ok((model, step.finish()))
}
