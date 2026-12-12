//! # rustclinica-explainability
//!
//! * [`permutation`]: model-agnostic permutation importance on held-out data.
//! * [`local`]: per-prediction explanations: additive log-odds contributions
//!   for logistic regression and the decision path for trees.
//!
//! Explanations describe how a *model* uses its inputs. They are associations
//! learned from data, never evidence of causal effects.

pub mod local;
pub mod permutation;

pub use local::{explain_instance, LocalExplanation};
pub use permutation::{permutation_importance, FeatureImportance};
