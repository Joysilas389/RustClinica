//! Side-by-side comparison of two experiment records.

use rustclinica_engine::ExperimentRecord;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One configuration setting that differs between two experiments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigDifference {
    /// JSON path, for example `model.l2` or `features`.
    pub path: String,
    pub a: Value,
    pub b: Value,
}

/// A test-set metric in both experiments. `difference` is `b - a`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricComparison {
    pub metric: String,
    pub a: Option<f64>,
    pub b: Option<f64>,
    pub difference: Option<f64>,
    /// Which direction is better: `higher`, `lower` or `closer_to_one`.
    pub better: String,
}

/// What changed between two experiments and how their test results compare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentComparison {
    pub a: String,
    pub b: String,
    pub same_dataset: bool,
    pub same_engine_version: bool,
    pub config_differences: Vec<ConfigDifference>,
    pub test_metrics: Vec<MetricComparison>,
    /// Plain-language cautions about reading the comparison.
    pub notes: Vec<String>,
}

fn diff(path: &str, a: &Value, b: &Value, out: &mut Vec<ConfigDifference>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                diff(
                    &p,
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    out,
                );
            }
        }
        _ if a != b => out.push(ConfigDifference {
            path: path.to_string(),
            a: a.clone(),
            b: b.clone(),
        }),
        _ => {}
    }
}

fn metric(name: &str, a: Option<f64>, b: Option<f64>, better: &str) -> MetricComparison {
    MetricComparison {
        metric: name.to_string(),
        a,
        b,
        difference: a.zip(b).map(|(a, b)| b - a),
        better: better.to_string(),
    }
}

/// Compare two experiments: configuration differences and test-set metrics.
pub fn compare(a: &ExperimentRecord, b: &ExperimentRecord) -> ExperimentComparison {
    let mut config_differences = Vec::new();
    diff(
        "",
        &serde_json::to_value(&a.config).unwrap_or(Value::Null),
        &serde_json::to_value(&b.config).unwrap_or(Value::Null),
        &mut config_differences,
    );
    let (ta, tb) = (&a.test_evaluation, &b.test_evaluation);
    let cv = |r: &ExperimentRecord| r.cross_validation.as_ref().and_then(|c| c.mean_auroc);
    let test_metrics = vec![
        metric("auroc", ta.auroc, tb.auroc, "higher"),
        metric("cv_mean_auroc", cv(a), cv(b), "higher"),
        metric("brier", Some(ta.brier), Some(tb.brier), "lower"),
        metric(
            "sensitivity",
            ta.sensitivity.value,
            tb.sensitivity.value,
            "higher",
        ),
        metric(
            "specificity",
            ta.specificity.value,
            tb.specificity.value,
            "higher",
        ),
        metric(
            "balanced_accuracy",
            ta.balanced_accuracy,
            tb.balanced_accuracy,
            "higher",
        ),
        metric(
            "calibration_slope",
            ta.calibration_slope,
            tb.calibration_slope,
            "closer_to_one",
        ),
    ];
    let same_dataset = a.dataset_sha256 == b.dataset_sha256;
    let same_engine_version = a.engine_version == b.engine_version;
    let same_split = config_differences
        .iter()
        .all(|d| !(d.path == "seed" || d.path.starts_with("test_fraction")));
    let mut notes = Vec::new();
    if !same_dataset {
        notes.push(
            "The experiments used different datasets, so metric differences mix data and method."
                .to_string(),
        );
    } else if !same_split {
        notes.push(
            "The seed or test fraction differs, so the test sets are different patients."
                .to_string(),
        );
    }
    if !same_engine_version {
        notes.push("The experiments ran on different engine versions.".to_string());
    }
    notes.push(
        "Differences are point estimates on one test set; compare the confidence intervals in each \
         record before concluding one is better."
            .to_string(),
    );
    ExperimentComparison {
        a: a.experiment_id.clone(),
        b: b.experiment_id.clone(),
        same_dataset,
        same_engine_version,
        config_differences,
        test_metrics,
        notes,
    }
}
