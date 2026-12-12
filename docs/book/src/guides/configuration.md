# Configuration reference

An experiment is fully described by one `PipelineConfig`. The `Study` builder edits it for you in
Rust; the CLI, REST API and web app read and write the same structure as JSON. Because the
configuration is hashed into the experiment id, two runs with the same data and the same
configuration always produce the same id and the same results.

Get a proposal for your data, then edit it:

```sh
rustclinica config data.csv > plan.json
```

```rust,ignore
let study = Study::from_path("data.csv")?;
println!("{}", serde_json::to_string_pretty(study.config())?);
```

The proposal is only a starting point. You must confirm the outcome, its positive label and the
features: RustClinica guesses them from column names and never knows your study protocol.

## Fields

| Field | Type | Proposed value | `Study` method | Meaning |
|---|---|---|---|---|
| `target` | string | a column named outcome, target, death, mortality…, else the last binary column | `outcome(col, pos)` | The outcome column. |
| `positive_label` | string | `"1"`, or the rarer category | `outcome(col, pos)` | The value that counts as the event. |
| `features` | list | every other non-id column | `features`, `drop_features` | Candidate predictors. Must not include the target or id columns. |
| `id_columns` | list | names like `id`, `*_id`, `mrn` | `id_columns` | Never used as features; ignored when finding duplicates. |
| `plausibility_rules` | list | built-in rules for recognised vital signs and labs | `plausibility_rule(col, min, max, unit, rationale)` | Ranges outside which a value is treated as implausible. |
| `implausible_action` | `set_missing` \| `exclude_row` \| `keep` | `set_missing` | `on_implausible` | What happens to an implausible value. |
| `drop_duplicates` | bool | true | (JSON only) | Remove rows identical on all non-id columns. |
| `preprocess.imputation` | `median` \| `mean` | `median` | (JSON only) | Fill for missing numeric values, learnt on training rows only. |
| `preprocess.add_missing_indicators` | bool | true | (JSON only) | Add a 0/1 `<name>__missing` feature where training data had gaps. |
| `preprocess.scaling` | `standardize` \| `none` | `standardize` | (JSON only) | Centre and scale numeric features with training statistics. |
| `test_fraction` | number in (0, 1) | 0.25 | `test_fraction` | Share of patients held out, stratified by outcome. |
| `seed` | integer | 20260101 | `seed` | Seed for the split, folds and permutation importance. |
| `model` | object | ridge logistic | `run(Model::…)` | See [Choosing a model](choosing-a-model.md). |
| `threshold` | number in (0, 1) | 0.5 | `threshold` | Risk cut-off for sensitivity, specificity, PPV and NPV. AUROC, Brier and calibration do not depend on it. |
| `permutation_repeats` | integer | 10 | (JSON only) | Shuffles per feature for permutation importance. |
| `cv_folds` | integer | 5 | `cv_folds` | Stratified k-fold cross-validation on the training set; 0 or 1 turns it off. |
| `tuning` | object or absent | absent | `tune_penalty(candidates)` | `{"penalties": [...]}`: choose ridge `l2` or LASSO / elastic-net `lambda` by cross-validated log loss (needs `cv_folds` ≥ 2). |
| `subgroups` | list | sex/gender, ethnicity/race, and age in bands <40, 40–65, 65–80, ≥80 | `subgroups` | Columns for the [fairness screen](../tutorials/04-fairness.md). `cut_points` bands a numeric column. |

Fields without a builder method can still be changed in Rust by editing a copy of the
configuration:

```rust,ignore
let mut cfg = study.config().clone();
cfg.preprocess.add_missing_indicators = false;
let study = study.with_config(cfg);
```

## Example

The proposal for the synthetic sample dataset (`rustclinica config` on `rustclinica sample`),
shortened:

```json
{
  "target": "outcome",
  "positive_label": "1",
  "features": ["age", "sex", "admission_type", "diabetes", "heart_rate", "systolic_bp",
               "resp_rate", "temperature", "spo2", "wbc", "lactate", "creatinine"],
  "id_columns": ["patient_id"],
  "plausibility_rules": [
    { "column": "heart_rate", "min": 20.0, "max": 300.0, "unit": "beats/min",
      "rationale": "Outside this range is incompatible with sustained circulation or is a recording error" }
  ],
  "implausible_action": "set_missing",
  "drop_duplicates": true,
  "preprocess": { "imputation": "median", "add_missing_indicators": true, "scaling": "standardize" },
  "test_fraction": 0.25,
  "seed": 20260101,
  "model": { "type": "logistic_regression", "l2": 1.0, "max_iter": 100, "tol": 1e-8 },
  "threshold": 0.5,
  "permutation_repeats": 10,
  "cv_folds": 5,
  "subgroups": [ { "column": "age", "cut_points": [40.0, 65.0, 80.0] }, { "column": "sex" } ]
}
```

## Units matter

Built-in plausibility rules assume common units (for example creatinine in mg/dL, temperature in
°C). If your data use other units, replace the rule; a rule in the wrong unit would mark valid
values as implausible. Every rule carries a written rationale that is stored with the experiment.

## Compatibility

Records written by earlier versions still load: `cv_folds` defaults to 0 when absent, and
`subgroups`, `tuning` and random-forest `max_features` are left out of the JSON when empty, so experiments
that do not use them keep their original ids.
