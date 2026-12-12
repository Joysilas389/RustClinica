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
}
