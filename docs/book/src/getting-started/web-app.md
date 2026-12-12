# The web app

The web app at **[joysilas389.github.io/RustClinica](https://joysilas389.github.io/RustClinica/)**
runs the RustClinica engine compiled to WebAssembly. Data you load is processed inside your
browser and is never uploaded. Even so, do not load identifiable patient data into a public demo.

## A guided path

| Page | What you do there |
|---|---|
| **Data Studio** | Load the synthetic sample, or import a CSV or Parquet file (up to 50 MB). See column types, missingness, distributions and the dataset fingerprint. |
| **Data Quality** | Review plausibility violations, duplicates, missingness and outliers, each linked to source rows. |
| **Experiment Design** | Confirm the outcome and features. Choose cleaning rules, the split, preprocessing, the model, cross-validation and fairness subgroups. Export or import the plan as JSON. |
| **Model Evaluation** | Test AUROC with CI, ROC and calibration plots, the confusion matrix, all metrics with intervals and cross-validation folds. **Compare model families** trains all five on the same split. |
| **Explainability** | Permutation importance on held-out data, model parameters, and an explanation for every test patient. |
| **Subgroup Fairness** | Performance by subgroup with 95% intervals, gaps and flags. |
| **External Validation** | Test the current model, unchanged, on a new cohort (or the synthetic second hospital): development versus validation metrics, calibration, case-mix shift and a suggested recalibration that is never applied. |
| **GlassBox** | Every step's method, parameters, input and output, value changes, exclusions, warnings, limitations and the Rust source that ran. |
| **Experiments** | History of runs in this browser. Full records are kept on this device (IndexedDB) and the latest reopens after a reload; reopen any of them, re-run to verify the results hash, or import a record from the CLI or API (integrity-checked). Records from your own data are kept only if you switch that on. |

The web app and the Rust API produce identical experiment records. A plan exported from Experiment
Design can be loaded in code with `Study::with_config`, and a record from code can be imported into
the Experiments page.
