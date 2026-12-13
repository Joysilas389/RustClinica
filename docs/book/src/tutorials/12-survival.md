# 12. Survival analysis: Kaplan–Meier, log-rank and Cox

**Goal:** describe time to an event in a cohort with censored follow-up, compare groups, and
estimate adjusted hazard ratios with a check of the proportional-hazards assumption.

**Program:** `crates/rustclinica/examples/12_survival.rs`. Run it with
`cargo run -p rustclinica --example 12_survival`.

The example uses a synthetic two-year follow-up cohort (`rustclinica::survival_sample_dataset()`,
or `rustclinica sample survival` on the command line). It has 600 simulated patients with
`time_days` (days to death or censoring) and `died` (1 = died, 0 = censored). The times come from a
Weibull proportional-hazards model with known effects, documented on `generate_survival`. No row is
a real person.

| Analysis | Plan type | Reports |
|---|---|---|
| Kaplan–Meier | `kaplan_meier` | survival with log(−log) Greenwood 95% intervals, median survival and its interval, survival at chosen times, number at risk; with a group, a log-rank, Gehan–Breslow (Wilcoxon) or Tarone–Ware test and observed and expected events |
| Cox proportional hazards | `cox` | hazard ratios (Efron's method for ties) with Wald intervals; likelihood-ratio test per predictor; likelihood-ratio, Wald and score tests of the model; Harrell's C; AIC; the Grambsch–Therneau test and scaled Schoenfeld residuals for each predictor |

The numbers are checked against lifelines and statsmodels, including tied event times.

## Kaplan–Meier curves and the log-rank test

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/12_survival.rs:km}}
```

```text
enhanced  n = 285, deaths = 112, 1-year survival 71.4% (65.7 to 76.4), median not reached
standard  n = 315, deaths = 182, 1-year survival 57.5% (51.7 to 62.8), median 519 days
Log-rank test: χ² = 20.92, p < 0.001
```

The event column must be binary. The event value defaults to `1` (or the last level), and you can
set it with `event_level`. Rows with a missing time, event or group are left out and counted.
Median survival is the first time the curve reaches 50%. When the curve, or one end of the
interval, never gets there, the report says "not reached" (NR).

Choose the test with `weight`:

* `log_rank` (the default) is most powerful when the hazards are proportional.
* `wilcoxon` (Gehan–Breslow) and `tarone_ware` give more weight to early differences.

When a plan has several p-values, the log-rank test is included in the multiple-comparison
adjustment.

## A Cox model

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/12_survival.rs:cox}}
```

```text
age                                        HR  1.03 (95% CI 1.02 to 1.04)  p < 0.001
lactate                                    HR  1.21 (95% CI 1.04 to 1.39)  p = 0.011
diabetes: yes (vs no)                      HR  1.53 (95% CI 1.17 to 1.99)  p = 0.002
admission_type: emergency (vs elective)    HR  1.93 (95% CI 1.45 to 2.57)  p < 0.001
follow_up: enhanced (vs standard)          HR  0.58 (95% CI 0.45 to 0.73)  p < 0.001
n = 571, deaths = 278, Harrell's C = 0.690
```

Categorical predictors are coded as in regression (tutorial 11): against the first level, or the
level you name in `reference`. Numeric codes can be forced to categories with `categorical`. The
model warns when there are fewer than 10 events per parameter, when a coefficient looks like
monotone likelihood (a category with no events), and when the fit does not converge.

## Checking proportional hazards

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/12_survival.rs:ph}}
```

```text
PH check age                                        χ² = 1.11, p = 0.292
PH check lactate                                    χ² = 0.00, p = 0.978
…
```

The Grambsch–Therneau test correlates each predictor's scaled Schoenfeld residuals with the rank of
event time. A small p-value means the hazard ratio may change over time. The report then warns and
suggests stratifying or adding a time interaction. The web app plots the residuals against time
with a running mean, so you can see how the effect changes.

## Tables for the manuscript

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/12_survival.rs:export}}
```

`survival::render_cox` gives the hazard-ratio table, with a heading and reference row for each
categorical predictor. `survival::render_km` gives the survival summary: n, events, median (95% CI)
and survival at the chosen times. Both render as Markdown, Word-ready HTML, LaTeX or CSV, with a
footnote naming the method and the test.

## In the web app

In **Statistical Studio**, add **Survival curves (Kaplan–Meier)** or a **Cox
proportional-hazards model**. If your data have no follow-up time, use the link there to load the
synthetic follow-up cohort. When a dataset has a column named like a follow-up time next to a
binary outcome, the suggested plan already includes a Kaplan–Meier curve.

Each Kaplan–Meier result shows:

* the curves, with 95% bands (switchable), censoring ticks and the number at risk under the axis
* a crosshair that reads off survival and the number at risk at any time
* the summary table, with *Copy for Word*, HTML, LaTeX, CSV and Markdown

Each Cox model shows:

* the hazard-ratio table and a forest plot on a log scale
* the tests of each predictor and of the model
* the proportional-hazards table, and the scaled Schoenfeld residual plot for the predictor you
  choose

Every figure exports as SVG or as PNG at 300 or 600 dpi.

## Plan JSON

```json
{ "type": "kaplan_meier", "time": "time_days", "event": "died", "group": "follow_up",
  "weight": "log_rank", "times": [365, 730] }
```

```json
{ "type": "cox", "time": "time_days", "event": "died",
  "predictors": ["age", "lactate", "follow_up"], "reference": { "follow_up": "standard" } }
```
