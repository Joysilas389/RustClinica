//! Model choices with literature-based defaults.

use rustclinica_ml::ModelConfig;

/// Constructors for the supported model families. Each returns a
/// [`ModelConfig`] you can adjust before passing it to [`crate::Study::run`].
///
/// The families are those most used and recommended for clinical prediction
/// models: penalised logistic regression (the reference approach in TRIPOD+AI),
/// decision trees, random forests and gradient boosting.
pub struct Model;

impl Model {
    /// Ridge (L2-penalised) logistic regression, λ = 1, fitted by Newton–Raphson.
    pub fn logistic() -> ModelConfig {
        ModelConfig::LogisticRegression {
            l2: 1.0,
            max_iter: 100,
            tol: 1e-8,
        }
    }

    /// LASSO logistic regression (L1 penalty λ), which selects variables.
    pub fn lasso(lambda: f64) -> ModelConfig {
        Self::elastic_net(lambda, 1.0)
    }

    /// Elastic-net logistic regression: α = 1 is the LASSO, α = 0 is ridge.
    pub fn elastic_net(lambda: f64, alpha: f64) -> ModelConfig {
        ModelConfig::ElasticNetLogistic {
            lambda,
            alpha,
            max_iter: 100,
            tol: 1e-7,
        }
    }

    /// A CART decision tree (depth 4, at least 20 patients per leaf).
    pub fn decision_tree() -> ModelConfig {
        ModelConfig::DecisionTree {
            max_depth: 4,
            min_samples_leaf: 20,
        }
    }

    /// A random forest of 100 trees (depth 6, at least 5 patients per leaf).
    pub fn random_forest() -> ModelConfig {
        ModelConfig::RandomForest {
            n_trees: 100,
            max_depth: 6,
            min_samples_leaf: 5,
            max_features: None,
            seed: 20_260_101,
        }
    }

    /// Gradient-boosted trees: 100 rounds, learning rate 0.05, depth 2.
    pub fn gradient_boosting() -> ModelConfig {
        ModelConfig::GradientBoosting {
            n_estimators: 100,
            learning_rate: 0.05,
            max_depth: 2,
            min_samples_leaf: 20,
            subsample: 0.8,
            seed: 20_260_101,
        }
    }

    /// Tabular clinical MLP (`[32, 16]`, ReLU, AdamW with weight decay `1e-3`,
    /// dropout `0.1`, early stopping with patience 15).
    pub fn neural_net() -> ModelConfig {
        ModelConfig::NeuralNet {
            hidden_layers: vec![32, 16],
            activation: rustclinica_ml::Activation::Relu,
            learning_rate: 0.01,
            weight_decay: 1e-3,
            dropout: 0.1,
            epochs: 120,
            batch_size: 32,
            patience: 15,
            seed: 42,
        }
    }

    /// One of each family with default settings, for [`crate::Study::compare`].
    pub fn all() -> Vec<ModelConfig> {
        vec![
            Self::logistic(),
            Self::lasso(5.0),
            Self::decision_tree(),
            Self::random_forest(),
            Self::gradient_boosting(),
            Self::neural_net(),
        ]
    }

    /// Candidate penalties for [`crate::Study::tune_penalty`]: eleven values from
    /// 0.01 to 100, evenly spaced on the log scale.
    pub fn penalty_grid() -> Vec<f64> {
        rustclinica_engine::TuningConfig::default_grid().penalties
    }

    /// A short human-readable name for a model configuration.
    pub fn name(cfg: &ModelConfig) -> &'static str {
        match cfg {
            ModelConfig::LogisticRegression { .. } => "Logistic (ridge)",
            ModelConfig::ElasticNetLogistic { alpha, .. } if *alpha >= 1.0 => "LASSO",
            ModelConfig::ElasticNetLogistic { .. } => "Elastic net",
            ModelConfig::DecisionTree { .. } => "Decision tree",
            ModelConfig::RandomForest { .. } => "Random forest",
            ModelConfig::GradientBoosting { .. } => "Gradient boosting",
            ModelConfig::NeuralNet { .. } => "Neural network (MLP)",
        }
    }
}
