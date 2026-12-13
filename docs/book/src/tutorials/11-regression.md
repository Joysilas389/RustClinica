# 11. Regression: odds ratios, rate ratios and diagnostics

**Goal:** estimate the adjusted association of several predictors with an outcome, report it the
way a paper does, and check that the model is adequate.

**Program:** `crates/rustclinica/examples/11_regression.rs`. Run it with
`cargo run -p rustclinica --example 11_regression`.

The Statistical Studio fits three kinds of model, with the same plan, report and GlassBox record
as every other analysis:

| Model | Outcome | Reports |
|---|---|---|
| Linear (`Family::Linear`) | continuous | coefficients with t-based CIs, partial F-tests, R², Breusch–Pagan, Shapiro–Wilk of residuals, Q–Q plot |
| Logistic (`Family::Logistic`) | binary | odds ratios, likelihood-ratio tests, c-statistic, Brier score, McFadden R², Hosmer–Lemeshow and a calibration plot |
| Poisson (`Family::Poisson`) | counts, optionally per person-time | rate ratios, likelihood-ratio tests, deviance, Pearson dispersion |

All three report variance inflation factors and Cook's distance. The numbers are checked against
statsmodels, including on a Poisson model with an exposure offset.

## A logistic model

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/11_regression.rs:logistic}}
```

```text
age                                        OR   1.01 (95% CI 1.00 to 1.02)  p = 0.2190
sex: M (vs F)                              OR   1.10 (95% CI 0.75 to 1.63)  p = 0.6170
lactate                                    OR   2.25 (95% CI 1.53 to 3.31)  p = 0.0000
creatinine                                 OR   5.97 (95% CI 2.52 to 14.11)  p = 0.0000
admission_type: emergency (vs elective)    OR   1.28 (95% CI 0.80 to 2.06)  p = 0.3007
admission_type: transfer (vs elective)     OR   0.98 (95% CI 0.52 to 1.86)  p = 0.9523
```

Each odds ratio is adjusted for the other predictors. Categorical predictors are dummy-coded
against a reference level, which is named in the row. The study's cleaning rules apply first. Rows
with a missing outcome or predictor are left out (complete-case analysis), and the report says how
many.

## Fit and tests of each predictor

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/11_regression.rs:fit}}
```

```text
n = 926, events = 141, c-statistic 0.769, McFadden R² 0.143, Hosmer–Lemeshow p = 0.055
age             LR χ² = 1.52 on 1 df, p = 0.2172
…
admission_type  LR χ² = 1.54 on 2 df, p = 0.4628
```

A predictor with several categories gets one test of all its categories together: a
likelihood-ratio test for logistic and Poisson models, and a partial F-test for linear models.
Prefer this to reading one dummy's p-value.

The model warns rather than failing silently in these cases:

* There are fewer than 10 events per predictor parameter.
* A coefficient looks separated (very large, with a huge standard error).
* The fit did not converge.
* A variance inflation factor is above 10.
* A Poisson model is overdispersed (dispersion above 1.5).

## Reference levels and categories

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/11_regression.rs:reference}}
```

`RegressionSpec` also has these fields:

* `categorical`: numeric codes to treat as categories, such as a 1–4 grade.
* `exposure`: Poisson only. A person-time column whose log is the offset, so the rate ratios are
  per unit of exposure.
* `positive_level`: logistic only. The outcome value counted as the event.

## Tables for the manuscript

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/11_regression.rs:export}}
```

The coefficient table renders as Markdown, Word-ready HTML, LaTeX or CSV. It shows ratios with
intervals, a heading row and a reference row for each categorical predictor, and a footnote with n,
events and the c-statistic or R².

## In the web app

In **Statistical Studio**, add a **Regression model**. Then choose:

* the model type
* the outcome and, for a logistic model, the event value
* the predictors
* any numeric predictors to treat as categories, and the reference levels

Each model shows:

* the coefficient table, with *Copy for Word*, HTML, LaTeX, CSV and Markdown
* a forest plot of the ratios on a log scale, or of the coefficients for a linear model
* the tests of each predictor
* residuals against fitted values, a normal Q–Q plot (linear models) and a calibration plot by
  risk decile (logistic models)
* diagnostics, including the most influential source rows

Every figure exports as SVG or as PNG at 300 or 600 dpi.

## Plan JSON

```json
{ "type": "regression", "family": "poisson", "outcome": "admissions",
  "predictors": ["age", "ward"], "exposure": "person_years",
  "reference": { "ward": "general" } }
```
