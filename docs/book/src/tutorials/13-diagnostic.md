# 13. Diagnostic accuracy and agreement

**Goal:** report how well a test finds a condition, compare markers with ROC curves, and measure
agreement between raters and between measurement methods, the way STARD and GRRAS ask.

**Program:** `crates/rustclinica/examples/13_diagnostic.rs`. Run it with
`cargo run -p rustclinica --example 13_diagnostic`.

The example uses a synthetic diagnostic study (`rustclinica::diagnostic_sample_dataset()`, or
`rustclinica sample diagnostic`). It has 400 simulated emergency patients, and its columns are:

* `sepsis`: the adjudicated reference standard
* `rapid_test`: a point-of-care rapid test
* `crp`, `procalcitonin`, `lactate_lab`: markers
* `lactate_lab`, `lactate_poc`: laboratory and point-of-care lactate, for method comparison
* `triage_a`, `triage_b`: two clinicians' 1–5 acuity ratings
* `resp_rate_1` to `resp_rate_3`: three nurses' respiratory-rate counts

No row is a real person.

| Analysis | Plan type | Reports |
|---|---|---|
| Diagnostic accuracy | `diagnostic` | the 2×2 table; sensitivity, specificity, predictive values, accuracy and prevalence with Clopper–Pearson intervals; likelihood ratios and the diagnostic odds ratio with log-method intervals; Youden's J; predictive values at a stated prevalence |
| ROC | `roc` | empirical ROC curves; AUC with DeLong standard error and interval; the Youden threshold; DeLong's test between markers measured on the same patients |
| Cohen's kappa | `kappa` | unweighted, linear or quadratic weighted κ with the Fleiss–Cohen–Everitt interval; observed and chance agreement; the agreement table |
| Bland–Altman | `bland_altman` | bias and 95% limits of agreement with exact-t intervals; proportional bias; Shapiro–Wilk of the differences; the Bland–Altman plot |
| Intraclass correlation | `icc` | the six Shrout–Fleiss forms (ICC1, ICC2, ICC3 and their k-rater means) with F-tests and intervals |

The numbers are checked against statsmodels (kappa), pingouin (ICC) and SciPy (exact intervals,
quantiles, Shapiro–Wilk). DeLong's method is checked against a direct implementation of its
definition.

## Accuracy of a test

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/13_diagnostic.rs:accuracy}}
```

```text
Sensitivity                  0.808 (95% CI 0.726 to 0.874)
Specificity                  0.843 (95% CI 0.795 to 0.883)
Positive predictive value    0.688 (95% CI 0.605 to 0.763)
Negative predictive value    0.911 (95% CI 0.870 to 0.943)
…
Positive likelihood ratio    5.144 (95% CI 3.869 to 6.840)
Negative likelihood ratio    0.227 (95% CI 0.157 to 0.330)
Diagnostic odds ratio        22.621 (95% CI 12.960 to 39.481)
Youden's J                   0.651
Positive predictive value at prevalence 0.1 0.364
Negative predictive value at prevalence 0.1 0.975
```

The index test can be binary, or numeric with a pre-specified `threshold` (positive at or above it,
or at or below with `direction: lower`). A numeric test without a threshold is refused: choosing
the threshold from the same data overstates accuracy. Use a ROC analysis to study thresholds.

Predictive values depend on prevalence. The study's own prevalence (30% here) rarely matches the
clinical setting, so give `prevalence` to see the values there: at 10%, a positive rapid test means
sepsis only 36% of the time. When a cell of the table is zero, 0.5 is added to every cell for the
likelihood ratios and the diagnostic odds ratio, and the report says so.

## ROC curves and comparing markers

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/13_diagnostic.rs:roc}}
```

```text
crp            AUC 0.807 (95% CI 0.758 to 0.856); Youden threshold 42.3 (68% / 80%)
procalcitonin  AUC 0.914 (95% CI 0.885 to 0.944); Youden threshold 0.66 (90% / 77%)
lactate_lab    AUC 0.947 (95% CI 0.927 to 0.967); Youden threshold 2 (86% / 88%)
crp vs procalcitonin: ΔAUC -0.108, Holm-adjusted p < 0.001
crp vs lactate_lab: ΔAUC -0.140, Holm-adjusted p < 0.001
procalcitonin vs lactate_lab: ΔAUC -0.032, Holm-adjusted p = 0.072
```

All markers use the same patients: those with the reference standard and every marker. That makes
the AUCs paired, so DeLong's test accounts for their correlation. These comparisons join the plan's
multiple-comparison adjustment. Set `directions` to `lower` for a marker where low values point to
disease, such as oxygen saturation. The Youden threshold is data-driven and optimistic, so validate
it in new patients before using it.

## Agreement between raters and methods

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/13_diagnostic.rs:agreement}}
```

```text
Quadratically weighted kappa: 0.802 (95% CI 0.768 to 0.836)
Bias 0.168 mmol/L; limits of agreement -0.321 to 0.658; proportional bias p < 0.001
ICC2 = 0.907 (95% CI 0.838 to 0.941): Single rater, two-way random, absolute agreement
```

* **Kappa:** use weights only for ordered categories. Quadratic weights give a value close to the
  ICC. The category order defaults to the sorted values; set `levels` to override it.
* **Bland–Altman:** the limits of agreement are bias ± 1.96 SD, with Bland and Altman's (1999)
  intervals. Here the point-of-care device reads higher as lactate rises (proportional bias), so the
  report warns that fixed limits do not hold across the range. Set `relative: true` for differences
  as a percentage of the mean. Whether the limits are acceptable is a clinical judgement, made
  before looking at the data.
* **ICC:** choose the form before analysis.
  * ICC2 (two-way random, absolute agreement) when the raters stand for a wider group and their
    levels matter.
  * ICC3 (two-way mixed, consistency) when only the ranking matters.
  * The `k` forms when the mean of all raters will be used.

## Tables for the manuscript

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/13_diagnostic.rs:export}}
```

Each analysis renders as Markdown, Word-ready HTML, LaTeX or CSV, with a footnote naming the
methods. The functions are `render_diagnostic`, `render_roc`, `render_kappa`,
`render_bland_altman` and `render_icc`.

## In the web app

In **Statistical Studio**, add a **Diagnostic accuracy (2×2)**, **ROC curves and AUC**, **Agreement
of two raters**, **Agreement of two methods** or **Reliability across raters** analysis. Use the
link there to load the synthetic diagnostic study.

Each result shows:

* **Diagnostic accuracy:** the 2×2 table and every measure with its interval.
* **ROC:** the curves with each Youden point marked, the AUC table and the DeLong comparisons.
* **Kappa:** the shaded agreement table.
* **Bland–Altman:** the plot with bias and limits of agreement, and their confidence bands.
* **ICC:** the six coefficients, with a forest plot of their intervals.

Every figure exports as SVG or as PNG at 300 or 600 dpi.

## Plan JSON

```json
{ "type": "diagnostic", "test": "lactate_lab", "reference": "sepsis", "threshold": 2.0, "prevalence": 0.1 }
```

```json
{ "type": "roc", "reference": "sepsis", "markers": ["crp", "spo2"], "directions": ["higher", "lower"] }
```

```json
{ "type": "kappa", "a": "triage_a", "b": "triage_b", "weights": "quadratic" }
```

```json
{ "type": "bland_altman", "a": "lactate_poc", "b": "lactate_lab", "relative": false }
```

```json
{ "type": "icc", "raters": ["resp_rate_1", "resp_rate_2", "resp_rate_3"] }
```
