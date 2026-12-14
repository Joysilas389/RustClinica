//! Pipeline configuration: the complete, serialisable description of an experiment.

use rustclinica_bias::SubgroupSpec;
use rustclinica_core::{Column, ColumnKind, Dataset};
use rustclinica_features::{Imputation, PreprocessConfig, Scaling};
use rustclinica_ml::ModelConfig;
use rustclinica_quality::{default_rules_for, ImplausibleAction, PlausibilityRule};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PipelineConfig {
    pub target: String,
    pub positive_label: String,
    /// Input feature columns. Identifier and target columns must not be listed.
    pub features: Vec<String>,
    /// Record identifiers: never used as features, ignored for duplicate detection.
    pub id_columns: Vec<String>,
    pub plausibility_rules: Vec<PlausibilityRule>,
    pub implausible_action: ImplausibleAction,
    pub drop_duplicates: bool,
    pub preprocess: PreprocessConfig,
    pub test_fraction: f64,
    pub seed: u64,
    pub model: ModelConfig,
    pub threshold: f64,
    pub permutation_repeats: usize,
    /// Stratified k-fold cross-validation on the training partition (0 or 1 = off).
    /// Records written before this field existed load with cross-validation off.
    #[serde(default)]
    pub cv_folds: usize,
    /// Columns to check model performance by group on the test set (fairness
    /// screen). Omitted from the serialised config when empty, so experiments
    /// configured before this field existed keep their ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subgroups: Vec<SubgroupSpec>,
    /// Choose the penalty of a penalised logistic model by cross-validation on the
    /// training partition. Omitted when unset, so earlier experiments keep their ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning: Option<TuningConfig>,
    /// A column naming the patient (or other cluster) of each row. When set, the train/test
    /// split and cross-validation folds keep every row of a patient together, as a dataset
    /// with several rows per patient needs (a landmark dataset, say). Omitted when unset, so
    /// earlier experiments keep their ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_column: Option<String>,
}

/// Penalty selection by k-fold cross-validation (uses `cv_folds`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TuningConfig {
    /// Candidate values of the penalty: `l2` for ridge logistic regression,
    /// `lambda` for LASSO / elastic net. The model's own value is ignored.
    pub penalties: Vec<f64>,
}

impl TuningConfig {
    /// Eleven values from 0.01 to 100, evenly spaced on the log scale.
    pub fn default_grid() -> TuningConfig {
        TuningConfig {
            penalties: (0..=10)
                .map(|i| {
                    let v = rustclinica_core::math::powf(10.0, -2.0 + 0.4 * i as f64);
                    (v * 1e4).round() / 1e4
                })
                .collect(),
        }
    }
}

fn looks_like_id(name: &str) -> bool {
    let l = name.to_lowercase();
    l == "id" || l.ends_with("_id") || l.ends_with("id") && l.len() <= 4 || l == "mrn"
}

fn is_partition(name: &str) -> bool {
    ["split", "partition", "fold"].contains(&name.to_lowercase().as_str())
}

/// Propose a configuration for a dataset. The proposal is only a starting point:
/// the user must confirm the outcome and features.
pub fn default_config(d: &Dataset) -> PipelineConfig {
    let names = d.names();
    let binary = |c: &Column| {
        let mut vals: Vec<String> = (0..c.len())
            .filter(|&i| !c.is_missing(i))
            .map(|i| c.value(i).to_string())
            .collect();
        vals.sort();
        vals.dedup();
        vals.len() == 2
    };
    let preferred = [
        "outcome",
        "target",
        "label",
        "y",
        "deteriorated",
        "death",
        "mortality",
    ];
    let target = names
        .iter()
        .find(|n| {
            let l = n.to_lowercase();
            preferred.contains(&l.as_str()) || l.starts_with("event_within")
        })
        .or_else(|| {
            names
                .iter()
                .zip(d.columns())
                .rev()
                .find(|(n, c)| binary(c) && !is_partition(n) && !looks_like_id(n))
                .map(|(n, _)| n)
        })
        .cloned()
        .unwrap_or_else(|| names.last().cloned().unwrap_or_default());
    let positive_label = d
        .column(&target)
        .ok()
        .map(|c| match c.kind() {
            ColumnKind::Numeric => "1".to_string(),
            ColumnKind::Categorical => {
                let mut counts = std::collections::BTreeMap::<String, usize>::new();
                for i in 0..c.len() {
                    if !c.is_missing(i) {
                        *counts.entry(c.value(i).to_string()).or_default() += 1;
                    }
                }
                counts
                    .into_iter()
                    .min_by_key(|(_, k)| *k)
                    .map(|(v, _)| v)
                    .unwrap_or_default()
            }
        })
        .unwrap_or_else(|| "1".into());
    // Identifiers, and partition labels written by another tool (a landmark dataset's split).
    let id_columns: Vec<String> = names
        .iter()
        .filter(|n| {
            looks_like_id(n) || ["split", "partition", "fold"].contains(&n.to_lowercase().as_str())
        })
        .cloned()
        .collect();
    let features = names
        .iter()
        .filter(|n| **n != target && !id_columns.contains(n))
        .cloned()
        .collect();
    let subgroups = suggest_subgroups(d, &target);
    // An identifier that repeats means several rows per patient: split by it.
    let group_column = id_columns
        .iter()
        .filter(|n| looks_like_id(n))
        .find(|n| {
            d.column(n).is_ok_and(|c| {
                let mut seen = std::collections::HashSet::new();
                (0..c.len())
                    .filter(|&i| !c.is_missing(i))
                    .any(|i| !seen.insert(c.value(i).to_string()))
            })
        })
        .cloned();
    PipelineConfig {
        target,
        positive_label,
        features,
        id_columns,
        plausibility_rules: default_rules_for(d),
        implausible_action: ImplausibleAction::SetMissing,
        drop_duplicates: true,
        preprocess: PreprocessConfig {
            imputation: Imputation::Median,
            add_missing_indicators: true,
            scaling: Scaling::Standardize,
        },
        test_fraction: 0.25,
        seed: 20_260_101,
        model: ModelConfig::LogisticRegression {
            l2: 1.0,
            max_iter: 100,
            tol: 1e-8,
        },
        threshold: 0.5,
        permutation_repeats: 10,
        cv_folds: 5,
        subgroups,
        tuning: None,
        group_column,
    }
}

/// The group label of each row when the configuration names a group column. A row with no
/// label is its own group.
pub(crate) fn group_labels(
    d: &Dataset,
    cfg: &PipelineConfig,
) -> rustclinica_core::Result<Option<Vec<String>>> {
    let Some(g) = &cfg.group_column else {
        return Ok(None);
    };
    let c = d.column(g)?;
    Ok(Some(
        (0..c.len())
            .map(|i| {
                if c.is_missing(i) {
                    format!("\u{0}row {}", d.row_ids()[i])
                } else {
                    c.value(i).to_string()
                }
            })
            .collect(),
    ))
}

/// Suggest subgroup columns by name: sex/gender, ethnicity/race (categorical)
/// and age (numeric, in bands <40, 40 to <65, 65 to <80, ≥80).
fn suggest_subgroups(d: &Dataset, target: &str) -> Vec<SubgroupSpec> {
    let mut out = Vec::new();
    for (name, col) in d.names().iter().zip(d.columns()) {
        let l = name.to_lowercase();
        if name == target {
            continue;
        }
        let categorical = matches!(col.kind(), ColumnKind::Categorical);
        if categorical
            && ["sex", "gender", "ethnicity", "ethnic_group", "race"].contains(&l.as_str())
        {
            out.push(SubgroupSpec {
                column: name.clone(),
                cut_points: vec![],
            });
        } else if !categorical && (l == "age" || l == "age_years") {
            out.push(SubgroupSpec {
                column: name.clone(),
                cut_points: vec![40.0, 65.0, 80.0],
            });
        }
    }
    out
}
