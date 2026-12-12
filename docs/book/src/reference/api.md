# Rust API reference

The complete, generated API documentation (rustdoc) for every crate is published alongside this
book:

**[Open the Rust API reference](../../api/rustclinica/index.html)**

Most users only need the `rustclinica` crate. Its `prelude` brings in everything the tutorials use:

```rust,ignore
use rustclinica::prelude::*;
// Study, Model, Experiment, Comparison, Validation, Subgroup, Store, ImplausibleAction, Severity
```

| Item | What it does |
|---|---|
| `Study` | Loads data (`from_csv`, `from_parquet`, `from_path`), holds the plan, runs experiments. |
| `Model` | Constructors for each supported model family with literature-based defaults. |
| `Experiment` | One run: metrics with intervals, explanations, fairness, GlassBox steps, hashes. |
| `Comparison` | Several experiments on the same split: `best()` and a printable `table()`. |
| `Validation` | `experiment.validate(&cohort)`: external validation of the unchanged model on new patients. |
| `Subgroup` | `Subgroup::category(col)` and `Subgroup::bands(col, cuts)` for the fairness screen. |
| `Store` | The on-disk experiment store, shared with the CLI and REST server. |
| `sample_dataset()` | The synthetic sample cohort as CSV text. |
| `external_sample_dataset()` | A second synthetic hospital, for practising external validation. |

Lower-level crates are re-exported under `rustclinica::core`, `data`, `quality`, `features`, `ml`,
`explainability`, `bias`, `glassbox`, `engine` and `store`, for when you need a single step on its
own:

| Crate | Responsibility |
|---|---|
| `rustclinica-core` | Typed dataset, columns, values, deterministic PRNG and maths |
| `rustclinica-data` | CSV and Parquet input, profiling, statistics |
| `rustclinica-quality` | Plausibility rules, quality assessment, cleaning |
| `rustclinica-features` | Leakage-safe preprocessing fitted on training data only |
| `rustclinica-ml` | Model families, splits, metrics with confidence intervals, calibration |
| `rustclinica-explainability` | Permutation importance and local explanations |
| `rustclinica-bias` | Subgroup performance and the fairness screen |
| `rustclinica-glassbox` | Execution records with embedded source |
| `rustclinica-engine` | The end-to-end pipeline, configuration and reproduction |
| `rustclinica-store` | Integrity-checked experiment store |

Build the reference locally with:

```sh
cargo doc --no-deps -p rustclinica --open
```
