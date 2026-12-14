//! Train/test splitting.

use rustclinica_core::rng::Rng;
use rustclinica_core::{Error, Result};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};

const SOURCE: &str = include_str!("split.rs");

/// Row positions of each partition (positions in the cleaned dataset, sorted).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Split {
    pub train: Vec<usize>,
    pub test: Vec<usize>,
}

/// Split rows into train/test, stratified by the binary outcome `y` so both
/// partitions keep the outcome prevalence. Deterministic for a given `seed`.
pub fn stratified_split(
    y: &[f64],
    row_ids: &[usize],
    test_fraction: f64,
    seed: u64,
) -> Result<(Split, StepRecord)> {
    if !(0.05..=0.5).contains(&test_fraction) {
        return Err(Error::Config(
            "test_fraction must be between 0.05 and 0.5".into(),
        ));
    }
    let step = StepBuilder::begin("split", "split", "Stratified train/test split")
        .purpose("Hold out a test partition before any statistic is fitted, so evaluation measures performance on data the preprocessing and model never saw.")
        .method("Within each outcome class, row positions are shuffled with a seeded xoshiro256** generator (Fisher–Yates) and the first round(n_class × test_fraction) go to the test partition.")
        .implementation(Implementation::new("rustclinica_features::split::stratify", "crates/rustclinica-features/src/split.rs", SOURCE))
        .parameters(serde_json::json!({ "test_fraction": test_fraction, "seed": seed, "stratified_by": "outcome" }))
        .input(y.len(), 0, "Cleaned dataset rows")
        .limitation("A single random split gives a noisy performance estimate on small datasets; cross-validation is planned.")
        .limitation("Rows are assumed independent. Repeated rows from one patient would leak across partitions; group-aware splitting is planned.");
    let mut step = step;
    let split = stratify(y, test_fraction, seed);
    let prev = |idx: &[usize]| idx.iter().map(|&i| y[i]).sum::<f64>() / idx.len().max(1) as f64;
    if split.test.iter().filter(|&&i| y[i] == 1.0).count() < 10 {
        step.warn("Fewer than 10 positive outcomes in the test partition: test metrics will be very imprecise.");
    }
    step.artifacts(serde_json::json!({
        "train_rows": split.train.len(),
        "test_rows": split.test.len(),
        "train_prevalence": prev(&split.train),
        "test_prevalence": prev(&split.test),
        "test_row_ids": split.test.iter().map(|&i| row_ids[i]).collect::<Vec<_>>(),
    }));
    step.output(
        y.len(),
        0,
        &format!(
            "{} train rows, {} test rows",
            split.train.len(),
            split.test.len()
        ),
    );
    Ok((split, step.finish()))
}

// @glassbox:begin stratify
fn stratify(y: &[f64], test_fraction: f64, seed: u64) -> Split {
    let mut rng = Rng::new(seed);
    let (mut train, mut test) = (vec![], vec![]);
    for class in [0.0, 1.0] {
        let mut idx: Vec<usize> = (0..y.len()).filter(|&i| y[i] == class).collect();
        rng.shuffle(&mut idx);
        let n_test = (idx.len() as f64 * test_fraction).round() as usize;
        test.extend_from_slice(&idx[..n_test]);
        train.extend_from_slice(&idx[n_test..]);
    }
    train.sort_unstable();
    test.sort_unstable();
    Split { train, test }
}
// @glassbox:end stratify

// @glassbox:begin stratified_kfold
/// Assign each position to one of `k` folds, stratified by the binary outcome:
/// within each class, positions are shuffled with a seeded generator and dealt
/// round-robin, so every fold keeps (almost exactly) the outcome prevalence.
pub fn stratified_kfold(y: &[f64], k: usize, seed: u64) -> Vec<usize> {
    let mut rng = Rng::new(seed);
    let mut fold = vec![0usize; y.len()];
    let mut next = 0usize;
    for class in [0.0, 1.0] {
        let mut idx: Vec<usize> = (0..y.len()).filter(|&i| y[i] == class).collect();
        rng.shuffle(&mut idx);
        for i in idx {
            fold[i] = next % k;
            next += 1;
        }
    }
    fold
}
// @glassbox:end stratified_kfold

/// Split rows into train/test so that every row of a group (a patient, say) falls in the same
/// partition, stratified by whether the group has any positive outcome. Use it when a patient
/// contributes several rows, as in a landmark dataset: a random row split would put the same
/// patient on both sides and overstate test performance. Deterministic for a given `seed`.
pub fn grouped_split(
    y: &[f64],
    groups: &[String],
    row_ids: &[usize],
    test_fraction: f64,
    seed: u64,
) -> Result<(Split, StepRecord)> {
    if !(0.05..=0.5).contains(&test_fraction) {
        return Err(Error::Config(
            "test_fraction must be between 0.05 and 0.5".into(),
        ));
    }
    if groups.len() != y.len() {
        return Err(Error::Config("one group label is needed per row".into()));
    }
    let mut step = StepBuilder::begin("split", "split", "Patient-grouped train/test split")
        .purpose("Hold out a test partition of whole patients before any statistic is fitted, so no patient contributes rows to both training and evaluation.")
        .method("Groups are classed by whether any of their rows has the positive outcome; within each class, groups are shuffled with a seeded xoshiro256** generator (Fisher–Yates) and the first round(n_groups × test_fraction) go, with all their rows, to the test partition.")
        .implementation(Implementation::new("rustclinica_features::split::group_stratify", "crates/rustclinica-features/src/split.rs", SOURCE))
        .parameters(serde_json::json!({ "test_fraction": test_fraction, "seed": seed, "stratified_by": "any positive outcome in the group", "grouped": true }))
        .input(y.len(), 0, "Cleaned dataset rows")
        .limitation("A single random split gives a noisy performance estimate on small datasets.")
        .limitation("The test fraction is of groups, not rows: groups with many rows can make the row shares differ from it.");
    let split = group_stratify(y, groups, test_fraction, seed);
    let prev = |idx: &[usize]| idx.iter().map(|&i| y[i]).sum::<f64>() / idx.len().max(1) as f64;
    let count_groups = |idx: &[usize]| {
        let mut g: Vec<&str> = idx.iter().map(|&i| groups[i].as_str()).collect();
        g.sort_unstable();
        g.dedup();
        g.len()
    };
    if split.test.iter().filter(|&&i| y[i] == 1.0).count() < 10 {
        step.warn("Fewer than 10 positive outcomes in the test partition: test metrics will be very imprecise.");
    }
    step.artifacts(serde_json::json!({
        "train_rows": split.train.len(),
        "test_rows": split.test.len(),
        "train_groups": count_groups(&split.train),
        "test_groups": count_groups(&split.test),
        "groups_in_both": 0,
        "train_prevalence": prev(&split.train),
        "test_prevalence": prev(&split.test),
        "test_row_ids": split.test.iter().map(|&i| row_ids[i]).collect::<Vec<_>>(),
    }));
    step.output(
        y.len(),
        0,
        &format!(
            "{} train rows ({} groups), {} test rows ({} groups)",
            split.train.len(),
            count_groups(&split.train),
            split.test.len(),
            count_groups(&split.test)
        ),
    );
    Ok((split, step.finish()))
}

/// Distinct groups in order of first appearance, and whether each has a positive row.
fn group_index(y: &[f64], groups: &[String]) -> (Vec<usize>, Vec<bool>) {
    let mut ids = std::collections::HashMap::new();
    let mut of = Vec::with_capacity(y.len());
    let mut positive: Vec<bool> = Vec::new();
    for (i, g) in groups.iter().enumerate() {
        let k = *ids.entry(g.as_str()).or_insert_with(|| {
            positive.push(false);
            positive.len() - 1
        });
        positive[k] |= y[i] == 1.0;
        of.push(k);
    }
    (of, positive)
}

// @glassbox:begin group_stratify
fn group_stratify(y: &[f64], groups: &[String], test_fraction: f64, seed: u64) -> Split {
    let (of, positive) = group_index(y, groups);
    let mut rng = Rng::new(seed);
    let mut in_test = vec![false; positive.len()];
    for class in [false, true] {
        let mut idx: Vec<usize> = (0..positive.len())
            .filter(|&g| positive[g] == class)
            .collect();
        rng.shuffle(&mut idx);
        let n_test = (idx.len() as f64 * test_fraction).round() as usize;
        for &g in &idx[..n_test] {
            in_test[g] = true;
        }
    }
    let (test, train): (Vec<usize>, Vec<usize>) = (0..y.len()).partition(|&i| in_test[of[i]]);
    Split { train, test }
}
// @glassbox:end group_stratify

// @glassbox:begin grouped_kfold
/// Assign each position to one of `k` folds with every row of a group in the same fold. Groups
/// are classed by whether any of their rows is positive, shuffled with a seeded generator
/// within class and dealt round-robin, so folds keep similar numbers of groups with events.
pub fn grouped_kfold(y: &[f64], groups: &[String], k: usize, seed: u64) -> Vec<usize> {
    let (of, positive) = group_index(y, groups);
    let mut rng = Rng::new(seed);
    let mut fold_of_group = vec![0usize; positive.len()];
    let mut next = 0usize;
    for class in [false, true] {
        let mut idx: Vec<usize> = (0..positive.len())
            .filter(|&g| positive[g] == class)
            .collect();
        rng.shuffle(&mut idx);
        for g in idx {
            fold_of_group[g] = next % k;
            next += 1;
        }
    }
    of.iter().map(|&g| fold_of_group[g]).collect()
}
// @glassbox:end grouped_kfold

/// Source of this module, for GlassBox records created elsewhere.
pub const SPLIT_SOURCE: &str = SOURCE;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stratified_and_disjoint() {
        let y: Vec<f64> = (0..100)
            .map(|i| if i % 4 == 0 { 1.0 } else { 0.0 })
            .collect();
        let ids: Vec<usize> = (1..=100).collect();
        let (s, _) = stratified_split(&y, &ids, 0.2, 7).unwrap();
        assert_eq!(s.test.len(), 20);
        assert_eq!(s.test.iter().filter(|&&i| y[i] == 1.0).count(), 5);
        assert!(s.train.iter().all(|i| !s.test.contains(i)));
        assert_eq!(s.train.len() + s.test.len(), 100);
    }

    #[test]
    fn kfold_is_balanced_and_stratified() {
        let y: Vec<f64> = (0..100)
            .map(|i| if i % 5 == 0 { 1.0 } else { 0.0 })
            .collect();
        let f = stratified_kfold(&y, 5, 3);
        for k in 0..5 {
            let members: Vec<usize> = (0..100).filter(|&i| f[i] == k).collect();
            assert_eq!(members.len(), 20);
            assert_eq!(members.iter().filter(|&&i| y[i] == 1.0).count(), 4);
        }
        assert_eq!(f, stratified_kfold(&y, 5, 3));
    }

    #[test]
    fn deterministic() {
        let y: Vec<f64> = (0..50).map(|i| (i % 2) as f64).collect();
        let ids: Vec<usize> = (1..=50).collect();
        assert_eq!(
            stratified_split(&y, &ids, 0.3, 1).unwrap().0,
            stratified_split(&y, &ids, 0.3, 1).unwrap().0
        );
        assert_ne!(
            stratified_split(&y, &ids, 0.3, 1).unwrap().0,
            stratified_split(&y, &ids, 0.3, 2).unwrap().0
        );
    }

    #[test]
    fn grouped_split_keeps_patients_whole() {
        // 40 patients with 3 rows each; every fourth patient has an event on its last row.
        let mut y = vec![];
        let mut g = vec![];
        for p in 0..40 {
            for r in 0..3 {
                y.push(if p % 4 == 0 && r == 2 { 1.0 } else { 0.0 });
                g.push(format!("P{p}"));
            }
        }
        let ids: Vec<usize> = (0..y.len()).collect();
        let (s, step) = grouped_split(&y, &g, &ids, 0.25, 5).unwrap();
        // round(30 × 0.25) = 8 groups without and round(10 × 0.25) = 3 with an event.
        assert_eq!(s.test.len(), 33);
        let test_groups: std::collections::BTreeSet<&String> =
            s.test.iter().map(|&i| &g[i]).collect();
        assert_eq!(test_groups.len(), 11);
        assert!(s.train.iter().all(|&i| !test_groups.contains(&g[i])));
        assert_eq!(s.test.iter().filter(|&&i| y[i] == 1.0).count(), 3);
        assert_eq!(step.artifacts["groups_in_both"], 0);
        assert_eq!(s, grouped_split(&y, &g, &ids, 0.25, 5).unwrap().0);
        let f = grouped_kfold(&y, &g, 5, 1);
        for p in 0..40 {
            assert!(f[p * 3] == f[p * 3 + 1] && f[p * 3] == f[p * 3 + 2]);
        }
        for k in 0..5 {
            assert_eq!(f.iter().filter(|&&x| x == k).count(), 24);
        }
    }
}
