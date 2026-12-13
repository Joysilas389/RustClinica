# 10. Describing a cohort and testing hypotheses

**Goal:** produce a publication-ready Table 1, test pre-specified hypotheses with the right test,
adjust for multiple comparisons, and export tables and figures for a manuscript.

**Program:** `crates/rustclinica/examples/10_statistics.rs`. Run it with
`cargo run -p rustclinica --example 10_statistics`.

The Statistical Studio runs on the same data, cleaning rules and GlassBox records as a prediction
experiment. Every number is computed in Rust (`rustclinica-stats`) and is checked in the test
suite against SciPy and statsmodels.

## Table 1

`Study::table_one` describes every feature by the study's outcome, after the study's cleaning
rules (duplicates dropped, implausible values set missing):

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/10_statistics.rs:table_one}}
```

| Characteristic | Overall (n = 1196) | outcome = 0 (n = 1020) | outcome = 1 (n = 176) | p | SMD | Missing |
|---|---|---|---|---|---|---|
| age, mean (SD) | 56.9 (19.6) | 55.6 (19.6) | 64.3 (18.1) | <0.001 | 0.464 | 2 |
| sex, n (%) |  |  |  | 0.219 | 0.107 |  |
| &nbsp;&nbsp;F | 605 (50.6%) | 524 (51.4%) | 81 (46.0%) |  |  |  |
| &nbsp;&nbsp;M | 591 (49.4%) | 496 (48.6%) | 95 (54.0%) |  |  |  |
| lactate, mean (SD) | 1.55 (0.60) | 1.48 (0.56) | 1.95 (0.65) | <0.001 | 0.775 | 203 |
| … | | | | | | |

How each row is built:

* **Numeric variables** are shown as mean (SD), or as median [IQR] when their skewness exceeds 1
  or you list them in `nonnormal`. Numeric columns with two distinct values are treated as
  categories.
* **p-values** come from Welch's t-test or Welch's ANOVA for mean (SD) rows, Mann–Whitney or
  Kruskal–Wallis for median [IQR] rows, and the chi-square test for categories. Fisher's exact
  test is used for sparse 2×2 tables, and a seeded Monte Carlo chi-square for sparse larger
  tables. They are descriptive: in a randomised trial, do not test baseline differences (CONSORT).
* **SMD** is the standardised mean difference: pooled-SD for numeric rows, and Yang and Dalton's
  multivariate version for categories. With more than two groups, the largest pairwise SMD is
  shown. An SMD of 0.1 or more is a common threshold for meaningful imbalance.
* **Missing** counts values that are missing in rows with a known group.

## Publication formats

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/10_statistics.rs:export}}
```

`TableFormat` is `Markdown`, `Html` (a self-contained table that pastes into Word and Google Docs
with its rules and indents), `Latex` (a booktabs `tabular`) or `Csv`. The command line does the
same with `rustclinica table1 data.csv outcome --format latex`.

## An analysis plan

A plan is a list of analyses plus one adjustment for multiple comparisons. The adjustment covers
every p-value the plan produces, except Table 1's, which are descriptive.

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/10_statistics.rs:plan}}
```

```text
lactate by outcome: Welch two-sample t-test t = -8.298, p < 0.001 (adjusted p < 0.001); difference in means -0.473 (95% CI -0.585 to -0.360)
age by admission_type: Kruskal–Wallis rank-sum test H = 0.604, p = 0.739 (adjusted p = 1.000)
diabetes × outcome: Pearson's chi-square test of independence χ² = 8.534, p = 0.003 (adjusted p = 0.010)
age × creatinine: Spearman rank correlation t = 24.964, p < 0.001 (adjusted p < 0.001); ρ 0.598
…
P(outcome = 1) vs 0.1: Exact binomial test successes = 176.000, p < 0.001 (adjusted p < 0.001); proportion 0.147 (95% CI 0.128 to 0.169)
```

Each result carries its test, statistic, degrees of freedom, p-value, adjusted p-value, an
estimate with a 95% interval, an effect size (Hedges' g, rank-biserial correlation, eta² or
epsilon², Cramér's V) and the test's assumptions in `notes`. For two-group comparisons the result
also lists Levene's test for equal variances. For 2×2 tables it gives the risk difference, risk
ratio and odds ratio with intervals.

## Automatic choices are disclosed

`Analysis::compare` uses `GroupMethod::Auto`. It picks a mean-based test when every group has at
least 30 values and |skewness| ≤ 1, or passes Shapiro–Wilk at 0.05. Otherwise it picks a rank-based
test. The choice and the reason go into the step's warnings, so they can be reported in your
methods:

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/10_statistics.rs:warnings}}
```

```text
note: lactate by outcome: Automatic choice: mean-based test (0: n = 844 (≥ 30), skewness 0.54; 1: n = 149 (≥ 30), skewness -0.10). …
```

To pre-specify a test instead, name it with `Analysis::compare_with(…, GroupMethod::MannWhitney)`.

## The report

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/10_statistics.rs:report}}
```

The Markdown report starts with its provenance: report id, dataset SHA-256, results SHA-256,
engine version, rows analysed and the adjustment used. It then gives every result, and lists any
analysis that could not be computed and why. `stats.report()` is the full JSON report, with a
GlassBox step per analysis that shows the Rust source that computed it.

## In the web app

**Statistical Studio** builds the same plan in the browser. It starts from Table 1 by the likely
outcome; you add, edit, reorder and remove analyses, choose the adjustment, and run. Results show
the tables and figures, with these exports:

* **Table 1:** *Copy for Word* (rich HTML on the clipboard), HTML, LaTeX, CSV and Markdown, all
  rendered in Rust.
* **Figures:** the covariate-balance plot, group distribution summaries, stacked proportions and
  correlation heatmaps. Each exports as a standalone SVG (vector, all styles inlined) or as a PNG at
  300 or 600 dpi. Choose a single-column (89 mm), 1.5-column (140 mm) or double-column (183 mm)
  width. The PNG records its resolution, so it is placed at its true size.
* **Report:** Markdown or the engine's JSON. **Plan:** JSON that runs unchanged with
  `rustclinica stats data.csv statistics_plan.json` or `POST /api/v1/statistics`.

## Command line

```sh
rustclinica stats-plan data.csv > plan.json      # the suggested plan, to edit
rustclinica stats data.csv plan.json > report.json
rustclinica stats-report data.csv plan.json > report.md
rustclinica table1 data.csv outcome --format html > table1.html
```

See the [Statistical Studio guide](../guides/statistics.md) for every analysis type and how it is
validated.
