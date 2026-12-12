//! # rustclinica-ml
//!
//! * [`logistic`]: L2-penalised logistic regression fitted by Newton–Raphson (IRLS).
//! * [`tree`]: CART decision tree classifier (Gini impurity).
//! * [`model`]: the shared [`Classifier`] trait, model configuration and the
//!   GlassBox-recorded training entry point [`model::train`].
//! * [`metrics`]: discrimination, classification and calibration metrics with
//!   uncertainty, and [`metrics::evaluate`].

pub mod elastic_net;
pub mod ensemble;
pub mod logistic;
pub mod metrics;
pub mod model;
pub mod tree;

pub use metrics::{evaluate, Evaluation};
pub use model::{train, Classifier, ModelConfig, TrainedModel};
