# 7. Bringing your own data

**Goal:** load your own dataset, check RustClinica's proposed plan, and adapt it to your study
protocol.

**Program:** `crates/rustclinica/examples/07_your_own_data.rs`.

## Data requirements

* One row per prediction moment (for example per admission), with a header row.
* A **binary outcome** column: any two values, such as `0/1` or `yes/no`. Rows with a missing outcome
  are excluded and the exclusions are recorded.
* Predictors may be numeric or categorical. Missing values may be empty cells or `NA`, `N/A`, `NaN`,
  `NULL`, `?` or `.` in CSV, or nulls in Parquet.
* CSV (UTF-8) or Apache Parquet: flat schema; uncompressed, Snappy, gzip, LZ4 or Brotli.

## Load and check the proposal

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/07_your_own_data.rs:path}}
```

```text
guessed outcome: outcome (event = 1)
identifiers:     ["patient_id"]
features:        ["age", "sex", "admission_type", "diabetes", "heart_rate", ...]
```

## Write your plan

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/07_your_own_data.rs:plan}}
```

* `drop_features`: remove predictors not available at prediction time.
* `test_fraction` and `seed`: the hold-out size and the randomisation.
* `threshold(0.2)`: for a 15%-prevalence outcome, a lower threshold raises sensitivity. In this
  run sensitivity is 0.566 and specificity 0.863. Choose the threshold from clinical consequences.

## Parquet

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/07_your_own_data.rs:parquet}}
```

## Keep the plan with your protocol

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/07_your_own_data.rs:config_json}}
```

The JSON plan can be loaded in the web app (Experiment Design → Import config), by the CLI
(`rustclinica run data.csv plan.json`), or in code with `Study::with_config`.
