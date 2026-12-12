# RustClinica

**RustClinica is a Rust-native framework for clinical prediction research.** It helps you build,
evaluate, explain and reproduce models that estimate a patient's risk of a clinical outcome, for
example in-hospital deterioration, readmission, mortality or a post-operative complication, from
tabular clinical data.

It is a **domain framework, not a general-purpose machine-learning library**. Every default and every
screen is shaped by what a clinical prediction study needs:

| Clinical research need | What RustClinica does |
|---|---|
| Messy routine data | Physiological plausibility rules for vital signs and labs, duplicate detection, explicit missing values. Every change is recorded against the original row. |
| No information leakage | The outcome and identifiers can never be predictors. Imputation, encoding and scaling are fitted on training patients only, including inside every cross-validation fold. |
| Honest performance | AUROC with a 95% confidence interval, Wilson intervals for sensitivity, specificity, PPV and NPV, the Brier score, calibration slope and intercept. |
| Accepted model families | Penalised logistic regression (ridge, LASSO, elastic net), decision trees, random forests and gradient boosting, all compared on the same split. |
| Equity | A subgroup fairness screen (for example by sex and age band) with gap flags and sample-size warnings. |
| Transparency | **GlassBox**: every step records its purpose, method, parameters, limitations, warnings and the exact Rust source code that ran. |
| Reproducibility | Experiment and results hashes. The same data and plan give identical results on any machine, natively or in the browser. |

## Ways to use it

* **In Rust code.** The [`rustclinica`](reference/api.md) crate gives you a `Study` builder: set the
  outcome, run models, compare them and read the results. Start with the [quick start](getting-started/quickstart.md).
* **In the browser.** The [web app](getting-started/web-app.md) runs the same Rust engine compiled to
  WebAssembly. Your data never leaves your device.
* **From the command line.** The [`rustclinica` CLI](getting-started/cli.md) runs and reproduces
  experiments on CSV or Parquet files.
* **As a service.** The [REST API](guides/rest-api.md) exposes the same engine with token
  authentication and an audit log.

All four call the same engine, so a study designed in the browser gives exactly the same results
from code, the CLI or the API.

## Status and responsible use

RustClinica is research software in early development (version 0.1). **It is not a medical device and
is not validated for clinical decision-making.** A model developed with RustClinica needs external
validation ([tutorial 8](tutorials/08-external-validation.md) shows how to run one), a clinical impact assessment and the approvals your institution requires before it can
influence patient care. Use clinical data only with appropriate legal, ethical and institutional
authorisation. The sample dataset used throughout this documentation is synthetic.
