# 4. Subgroup fairness

**Goal:** check that the model works comparably for different groups of patients, and know how to
read the result.

**Program:** `crates/rustclinica/examples/04_fairness.rs`.

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/04_fairness.rs:subgroups}}
```

Categorical columns form one group per level. Numeric columns need band edges, so
`[40.0, 65.0, 80.0]` gives `<40`, `40 to <65`, `65 to <80` and `≥80`. Missing values form their
own group. Subgroup columns do not need to be predictors: you can screen by ethnicity without using
it in the model.

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/04_fairness.rs:report}}
```

```text
By sex:
  F          n=136  AUROC 0.817  sensitivity 0.105
  M          n=163  AUROC 0.779  sensitivity 0.280
By age:
  <40        n=75   AUROC 0.722  sensitivity 0.167
  40 to <65  n=102  AUROC 0.695  sensitivity 0.000
  65 to <80  n=70   AUROC 0.785  sensitivity 0.300
  ≥80        n=52   AUROC 0.765  sensitivity 0.182
Review sex: sensitivity differs by 0.175 (F vs M), intervals overlap: Some(true)
Review age: sensitivity differs by 0.300 (40 to <65 vs 65 to <80), intervals overlap: Some(true)
```

## How the screen works

* Each group is evaluated with the same metrics as the whole test set: AUROC, sensitivity,
  specificity, PPV, calibration-in-the-large and Brier.
* Only groups with at least 30 patients, and at least 5 with and 5 without the outcome, are
  compared. A proportion counts only when its denominator is at least 5.
* The **gap** is the highest minus the lowest value across comparable groups. Gaps above 0.10 are
  flagged, with a note on whether the two groups' 95% intervals overlap.
* The **equalized-odds difference** is the larger of the sensitivity gap and the false-positive-rate gap.

## Reading it

Both flags here note overlapping intervals: with 7 to 25 events per group, these gaps are compatible
with chance. That is not proof of fairness. It means this test set is too small to tell. Before
deployment you would examine subgroup performance in a larger validation cohort, consider case mix
(the 40 to <65 group has only 7 events), and look at calibration by group.

A flag is a prompt to investigate, not a verdict.
