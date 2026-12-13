# 14. Sample size and power

**Goal:** size a study before collecting any data, report the calculation in the protocol, and
see what a fixed budget of participants can detect.

**Program:** `crates/rustclinica/examples/14_power.rs`. Run it with
`cargo run -p rustclinica --example 14_power`.

A calculation needs no dataset. It takes a design, the effect worth detecting, the variability
or event rates, α and the target power, and solves for one of three things:

* **the sample size** for a target power (the default)
* **the power** with a given total sample size (`power_with(n)`)
* **the smallest detectable effect** with a given total and power (`effect_with(n)`)

| Design | Function | Method |
|---|---|---|
| Two independent means | `two_means(difference, sd)` | exact power, noncentral t |
| Paired means | `paired_means(difference, sd_difference)` | exact power, noncentral t |
| One mean | `one_mean(difference, sd)` | exact power, noncentral t |
| Two proportions | `two_proportions(p1, p2)` | pooled normal approximation (Fleiss, the chi-square test) or Cohen's h |
| One proportion | `one_proportion(p0, p1)` | score test |
| One-way ANOVA | `anova(&means, sd)` | exact power, noncentral F, Cohen's f |
| Correlation | `correlation(r)` | Fisher's z |
| Time to event | `survival(hr, p_event_1, p_event_2)` | Schoenfeld (or Freedman) events, turned into participants |
| ROC AUC | `auc(auc)` | Hanley–McNeil variance |
| Diagnostic precision | `diagnostic_precision(se, sp, prevalence, half_width)` | Buderer |

Sample sizes are solved on a continuous scale and then rounded up per group. The power is then
recomputed at the rounded sizes, and the total is inflated for dropout to give the number to
enrol. Every result carries a **methods sentence** you can paste into a protocol.

## A continuous primary outcome

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/14_power.rs:means}}
```

```text
Group 1    123
Group 2    123
power at these sizes 0.902; enrol 290
A sample size of 123 in group 1 and 123 in group 2 (246 in total) gives 90.2% power to detect a difference in means of -5 (SD 12, Cohen's d = -0.4167) with a two-sided two-sample t-test at α = 0.05. Allowing for 15% dropout, 290 participants will be enrolled.
```

The difference is the smallest one that matters clinically, not the one you hope to see. Take
the SD from a previous study and say where it came from.

## Proportions and unequal allocation

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/14_power.rs:proportions}}
```

`with_ratio` sets the size of group 2 per participant in group 1 (here 2:1). The pooled method
matches R's `power.prop.test`, and the arcsine method matches statsmodels and G*Power.

## Time to event

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/14_power.rs:survival}}
```

```text
survival: 1206 participants, 380 events
detectable hazard ratio with 500: 0.640
power for HR 0.75 with 500: 0.439
```

Power in a survival study comes from the number of **events**, not participants. The event
probabilities depend on accrual, follow-up and censoring, so set them from a realistic
follow-up model. The second and third calculations show the honest picture with a fixed budget.

## Diagnostic studies

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/14_power.rs:diagnostic}}
```

Buderer's method sizes the study so the confidence intervals of sensitivity and specificity
are no wider than ±`half_width`. Recruit consecutively, so the stated prevalence holds.

## A protocol plan

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/14_power.rs:plan}}
```

A plan runs several calculations with one GlassBox step each and a results hash, the same
natively and in the browser. On the command line, `rustclinica power-plan > plan.json` prints a
plan to edit, `rustclinica power plan.json` solves it as JSON, and `rustclinica power-report
plan.json` gives Markdown. Over REST, `POST /api/v1/power` takes `{"plan": …}`.

```json
{ "calculations": [
  { "design": "two_means", "difference": 5, "sd": 12, "power": 0.9, "dropout": 0.15 },
  { "design": "survival", "hazard_ratio": 0.75, "event_probability_1": 0.35,
    "event_probability_2": 0.28, "solve_for": "power", "n": 500 }
] }
```

## In the web app

**Sample Size & Power** in the sidebar recomputes as you type. It shows the group sizes, the
number to enrol, the achieved power and the methods sentence with a copy button. The table
exports to Word, HTML, LaTeX, CSV or Markdown, and the power curve exports as SVG, or as PNG at
300 or 600 dpi. *Add to protocol plan* collects scenarios into one report, which downloads as
Markdown or JSON with its GlassBox trace.

## How the numbers are checked

`reference/generate_power.py` computes the reference values. The t-test, Cohen's h and ANOVA
values come from statsmodels, and Freedman's survival sizes come from lifelines. Fleiss, the
score test, Fisher's z, Schoenfeld, Hanley–McNeil and Buderer are written out from their papers
and solved with SciPy. The tests also reproduce R's documented `power.t.test` and
`power.prop.test` examples.

**Limits:** the methods assume the stated design (independent observations, proportional hazards
for survival, balanced groups for ANOVA). Cluster-randomised, non-inferiority with a margin,
repeated-measures and multivariable-model sample sizes are not covered yet. Plan those with a
statistician, or with simulation.
