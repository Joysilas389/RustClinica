//! Local (single-prediction) explanations.

use rustclinica_ml::tree::Node;
use rustclinica_ml::{Classifier, TrainedModel};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LocalExplanation {
    /// log-odds = intercept + Σ contribution; contributions are βⱼ·xⱼ on the
    /// model's (preprocessed) feature scale.
    Additive {
        intercept: f64,
        contributions: Vec<(String, f64)>,
        log_odds: f64,
        probability: f64,
    },
    /// Exact decomposition of a tree-ensemble prediction along its decision
    /// paths (Saabas attribution): prediction = baseline + Σ contribution.
    /// `scale` is `probability` (random forest) or `log_odds` (boosting).
    PathAttribution {
        scale: String,
        baseline: f64,
        contributions: Vec<(String, f64)>,
        prediction: f64,
        probability: f64,
    },
    /// The sequence of rules the tree applied, ending at a leaf.
    Path {
        rules: Vec<String>,
        leaf_samples: usize,
        probability: f64,
    },
}

// @glassbox:begin explain_instance
/// Explain a single prediction for a preprocessed input row.
pub fn explain_instance(
    model: &TrainedModel,
    xi: &[f64],
    feature_names: &[String],
) -> LocalExplanation {
    match model {
        TrainedModel::LogisticRegression(m) => {
            let mut contributions: Vec<(String, f64)> = feature_names
                .iter()
                .zip(xi.iter().zip(&m.coefficients))
                .map(|(n, (x, b))| (n.clone(), x * b))
                .collect();
            contributions.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
            let log_odds = m.linear_predictor(xi);
            LocalExplanation::Additive {
                intercept: m.intercept,
                contributions,
                log_odds,
                probability: m.predict_proba(xi),
            }
        }
        TrainedModel::ElasticNetLogistic(m) => {
            let mut contributions: Vec<(String, f64)> = feature_names
                .iter()
                .zip(xi.iter().zip(&m.coefficients))
                .filter(|(_, (_, b))| **b != 0.0)
                .map(|(n, (x, b))| (n.clone(), x * b))
                .collect();
            contributions.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
            LocalExplanation::Additive {
                intercept: m.intercept,
                contributions,
                log_odds: m.linear_predictor(xi),
                probability: m.predict_proba(xi),
            }
        }
        TrainedModel::RandomForest(_) | TrainedModel::GradientBoosting(_) => {
            let (a, scale) = match model {
                TrainedModel::RandomForest(f) => (f.attribute(xi), "probability"),
                TrainedModel::GradientBoosting(g) => (g.attribute(xi), "log_odds"),
                _ => unreachable!(),
            };
            let mut contributions: Vec<(String, f64)> = feature_names
                .iter()
                .cloned()
                .zip(a.contributions)
                .filter(|(_, c)| *c != 0.0)
                .collect();
            contributions.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
            LocalExplanation::PathAttribution {
                scale: scale.to_string(),
                baseline: a.baseline,
                contributions,
                prediction: a.prediction,
                probability: model.predict_proba(xi),
            }
        }
        TrainedModel::DecisionTree(t) => {
            let mut rules = vec![];
            let mut node = &t.root;
            loop {
                match node {
                    Node::Leaf {
                        probability,
                        samples,
                    } => {
                        return LocalExplanation::Path {
                            rules,
                            leaf_samples: *samples,
                            probability: *probability,
                        }
                    }
                    Node::Split {
                        feature,
                        threshold,
                        left,
                        right,
                        ..
                    } => {
                        let go_left = xi[*feature] <= *threshold;
                        rules.push(format!(
                            "{} = {:.3} {} {:.3}",
                            feature_names[*feature],
                            xi[*feature],
                            if go_left { "≤" } else { ">" },
                            threshold
                        ));
                        node = if go_left { left } else { right };
                    }
                }
            }
        }
        TrainedModel::NeuralNet(nn) => {
            let (baseline, attrs, logit, probability) = nn.integrated_gradients(xi, 50);
            let mut contributions: Vec<(String, f64)> = feature_names
                .iter()
                .cloned()
                .zip(attrs)
                .filter(|(_, c)| *c != 0.0)
                .collect();
            contributions.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
            LocalExplanation::PathAttribution {
                scale: "log_odds (integrated gradients)".into(),
                baseline,
                contributions,
                prediction: logit,
                probability,
            }
        }
    }
}
// @glassbox:end explain_instance

/// Source of this module, for GlassBox records created by the engine.
pub const SOURCE: &str = include_str!("local.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_ml::logistic::LogisticRegression;

    #[test]
    fn additive_sums_to_log_odds() {
        let m = LogisticRegression {
            intercept: -1.0,
            coefficients: vec![0.5, -2.0],
            l2: 0.0,
            iterations: 1,
            converged: true,
            objective: 0.0,
        };
        let e = explain_instance(
            &TrainedModel::LogisticRegression(m),
            &[2.0, 0.25],
            &["a".into(), "b".into()],
        );
        match e {
            LocalExplanation::Additive {
                intercept,
                contributions,
                log_odds,
                ..
            } => {
                let s: f64 = intercept + contributions.iter().map(|c| c.1).sum::<f64>();
                assert!((s - log_odds).abs() < 1e-12);
                assert!((log_odds - (-0.5)).abs() < 1e-12);
            }
            _ => panic!(),
        }
    }
}
