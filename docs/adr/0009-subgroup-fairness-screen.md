# ADR 0009: A subgroup fairness screen in the core pipeline

* Status: accepted (2026-12-12)

## Context
A model can perform well on average and still fail a group of patients. The master prompt plans Bias
Intelligence for Phase 4, but a basic subgroup check is cheap, uses the metrics Phase 1 already has,
and should be part of every evaluation rather than an add-on.

## Decision
Add `rustclinica-bias` and an optional `subgroups` list to `PipelineConfig`. After test evaluation,
the pipeline evaluates the test predictions within each group of each configured column (numeric
columns in explicit bands, missing values as their own group) using the same metric code as the whole
test set. Gaps are computed only between groups with at least 30 rows and at least 5 patients with and
5 without the outcome, and a proportion enters only when its denominator is at least 5. A gap above
0.10 is flagged with a note on whether the two groups' 95% intervals overlap. The Brier score is shown
but not compared, because it depends on prevalence. The result is stored in the record and a GlassBox
step, and shown on a Subgroup Fairness page.

`subgroups` is omitted from the serialised configuration when empty, so experiments configured before
this change keep their ids. Suggested defaults: sex/gender and ethnicity/race when they are
categorical, and age in bands <40, 40 to <65, 65 to <80, ≥80.

## Consequences
Every default run now includes a fairness screen, so the default results hash changed. The screen is
deliberately described as a prompt to investigate, not a verdict: small test groups give wide
intervals, and equal metrics do not establish fairness. Intersectional groups, threshold-specific
mitigation and the Fairness Intervention Laboratory remain Phase 4 work.
