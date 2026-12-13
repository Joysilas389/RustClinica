# Statistical Studio

The Statistical Studio answers pre-specified statistical questions about a cohort: baseline
characteristics, group comparisons, associations, correlations, normality, variances,
proportions, regression models, survival analysis, diagnostic accuracy and agreement, and
statistical signal processing, with adjustment for multiple comparisons. It runs the same way from Rust
(`Study::statistics`), the command line (`rustclinica stats`), the REST API
(`POST /api/v1/statistics`) and the web app. All of them run the code in `crates/rustclinica-stats`.

It was delivered in six parts, all available: 1 (descriptives and tests), 2 (regression), 3
(survival analysis), 4 (diagnostic accuracy and agreement), 5 (sample size and power) and 6
(statistical signal processing).

## The plan

A plan is JSON. `rustclinica stats-plan data.csv` prints a starting point:

```json
{
  "cleaning": {
    "drop_duplicates": true,
    "id_columns": ["patient_id"],
    "plausibility_rules": [ { "column": "age", "min": 0.0, "max": 120.0, "unit": "years", "rationale": "Human lifespan bound" } ],
    "implausible_action": "set_missing"
  },
  "analyses": [
    { "type": "table_one", "group": "outcome", "variables": [], "exclude": ["patient_id"],
      "nonnormal": [], "normal": [], "tests": true, "smd": true }
  ],
  "adjustment": "none"
}
```

`cleaning` is optional. When it is present, the same cleaning step as an experiment runs first,
and it is recorded in GlassBox. `adjustment` is one of `none`, `bonferroni`, `holm`, `hochberg`,
`benjamini_hochberg` or `benjamini_yekutieli`. It covers every p-value in the plan except Table 1's.

## Analysis types

| `type` | Fields | Tests | Estimates and effect sizes |
|---|---|---|---|
| `table_one` | `group`, `variables`, `exclude`, `nonnormal`, `normal`, `tests`, `smd` | Welch t / Welch ANOVA, Mann–Whitney / Kruskal–Wallis, chi-square (Yates for 2×2), Fisher (sparse 2×2), Monte Carlo chi-square (sparse r×c, 2,000 seeded shuffles) | mean (SD), median [IQR], n (%), SMD (pooled; Yang–Dalton for categories) |
| `compare_groups` | `variable`, `group`, `method`: `auto`, `welch_t`, `student_t`, `mann_whitney`, `anova`, `welch_anova`, `kruskal_wallis` | as named; exact Mann–Whitney when n < 50 per group with no ties | difference in means (95% CI), Hedges' g (95% CI), rank-biserial correlation, eta², epsilon²; Levene's test shown for context |
| `paired` | `first`, `second`, `method`: `paired_t`, `wilcoxon` | paired t-test; Wilcoxon signed-rank (exact when n < 50, no ties or zeros) | mean difference (95% CI), Cohen's d_z, matched-pairs rank-biserial; Shapiro–Wilk of the differences |
| `one_sample` | `variable`, `mu`, `method`: `paired_t` (t-test) or `wilcoxon` | one-sample t-test; Wilcoxon signed-rank | mean (95% CI), Cohen's d |
| `association` | `row`, `column`, `method`: `auto`, `chi_square`, `fisher` | chi-square (Yates for 2×2), Fisher exact; `auto` uses Fisher for a 2×2 table with an expected count below 5 | Cramér's V; for 2×2: risk difference, risk ratio, odds ratio (95% CI) |
| `mcnemar` | `first`, `second` (binary, same two values) | McNemar (exact binomial when there are fewer than 25 discordant pairs) | discordant counts |
| `correlation` | `variables` (two or more), `method`: `pearson`, `spearman`, `kendall` | t test of r or ρ; Kendall tau-b, asymptotic | coefficient; Fisher-z 95% CI for Pearson |
| `normality` | `variables`, optional `group` | Shapiro–Wilk (Royston 1995, 3 ≤ n ≤ 5,000) | W |
| `equal_variances` | `variable`, `group` | Levene (Brown–Forsythe, median-centred) | |
| `proportion` | `variable`, `level`, `p0` | exact binomial | proportion with Clopper–Pearson and Wilson 95% intervals |
| `goodness_of_fit` | `variable`, `proportions` (level → expected share) | chi-square goodness of fit | |
| `regression` | `family` (`linear`, `logistic`, `poisson`), `outcome`, `predictors`, `positive_level?`, `exposure?`, `categorical?`, `reference?` | t (linear) or Wald z per coefficient; partial F or likelihood-ratio test per predictor; overall F or LR test | coefficients (95% CI); odds or rate ratios; R², pseudo-R², c-statistic, Brier; Breusch–Pagan, Shapiro–Wilk of residuals, Hosmer–Lemeshow, Pearson dispersion; VIF; Cook's distance |
| `kaplan_meier` | `time`, `event`, `event_level?`, `group?`, `weight` (`log_rank`, `wilcoxon`, `tarone_ware`), `times?` | k-group log-rank, Gehan–Breslow or Tarone–Ware | survival with log(−log) Greenwood 95% intervals; median survival (95% CI); survival at chosen times; number at risk; observed and expected events |
| `diagnostic` | `test`, `reference`, `test_positive?` (categorical test), `threshold?` and `direction` (`higher` or `lower`, numeric test), `reference_positive?`, `prevalence?` | | 2×2 table; sensitivity, specificity, PPV, NPV, accuracy and prevalence (Clopper–Pearson 95% CI); LR+ and LR− (log-method CI); diagnostic odds ratio; Youden's J; PPV and NPV at a stated prevalence |
| `roc` | `reference`, `reference_positive?`, `markers` (one or more), `directions?` | DeLong test of each pair of AUCs | ROC curve per marker; AUC (DeLong 95% CI); Youden-optimal threshold with its sensitivity and specificity |
| `kappa` | `a`, `b`, `weights` (`none`, `linear`, `quadratic`), `levels?` (order for weighting) | z test of κ = 0 (null standard error) | Cohen's kappa or weighted kappa (95% CI, Fleiss–Cohen–Everitt variance); observed and chance agreement; agreement table |
| `bland_altman` | `a`, `b`, `relative` (differences as % of the mean) | proportional bias (slope of difference on mean); Shapiro–Wilk of the differences | bias and 95% limits of agreement, each with its 95% CI |
| `icc` | `raters` (two or more columns, one row per subject) | F test per form | ICC(1), ICC(2), ICC(3) and their k-rater averages (McGraw–Wong), with 95% CIs |
| `cox` | `time`, `event`, `event_level?`, `predictors`, `categorical?`, `reference?` | Wald z per coefficient; likelihood-ratio test per predictor; model likelihood-ratio, Wald and score tests; Grambsch–Therneau per predictor | hazard ratios (95% CI) with Efron ties; Harrell's C; AIC; scaled Schoenfeld residuals |
| `filter` | `signal`, `fs`, `kind` (`lowpass`, `highpass`, `bandpass`, `bandstop`), `low?`, `high?`, `order` (4), `zero_phase` (true) | | Butterworth second-order sections; magnitude response; the first 10 s before and after; RMS before and after |
| `spectrum` | `signal`, `fs`, `method` (`welch`, `periodogram`), `segment_seconds` (4), `overlap` (0.5), `detrend` (`constant`, `linear`, `none`), `bands` (name, low, high) | | one-sided PSD; dominant frequency; total power; absolute and relative power per band |
| `spectrogram` | `signal`, `fs`, `segment_seconds` (2), `overlap` (0.5), `max_frequency?` | | short-time power in dB (at most 240 times × 160 frequencies) |
| `ecg` | `signal`, `fs`, `rate_changes` (true) | | R peaks; HRV as for `hrv`; segments of constant heart rate (PELT on the tachogram) |
| `hrv` | `rr` (a column of RR intervals in ms) | | mean NN, SDNN, RMSSD, SDSD, NN50, pNN50, heart rate; with ≥ 60 s: VLF, LF and HF power, LF/HF, normalised units, LF and HF peaks; tachogram |
| `autocorrelation` | `signal`, `max_lag` (40), `fs?` | Ljung–Box over lags 1 … `max_lag` | autocorrelation with Bartlett's 95% bands |
| `change_points` | `signal`, `fs?`, `cost` (`mean`, `mean_variance`), `penalty?` (BIC-type), `min_size` (5) | | change points (PELT); mean and SD per segment |

An analysis that cannot run, such as McNemar's test on columns with different values, does not
stop the plan. It is reported as "Not computed" with the reason in its GlassBox step, in the
Markdown report and in the web app.

### Automatic test choice

With `method: "auto"`, `compare_groups` uses a mean-based test when every group has at least 30
values and |skewness| ≤ 1, or passes Shapiro–Wilk at α = 0.05. Otherwise it uses a rank-based test.
The step records the choice and the evidence. Choosing a test after looking at the data is common,
but it is not pre-specification: say so in your methods, or name the test.

## Regression models

Regression results (`kind: "regression"`) hold `coefficients` (estimate, standard error,
statistic, p-value, CI and, for logistic and Poisson models, `ratio` with its CI), `term_tests`,
`fit`, `diagnostics`, `vif`, `influence` (the largest Cook's distances with their source rows),
`calibration` (logistic: the ten Hosmer–Lemeshow groups), and points for the residual and Q–Q plots.
Regression p-values are estimates within one model and are not part of the plan's multiple-comparison
adjustment. See [tutorial 11](../tutorials/11-regression.md).

## Survival analysis

Kaplan–Meier results (`kind: "survival"`) hold one curve per group, each with its `steps` (time,
number at risk, events, censored, survival and the 95% interval), `median` and `median_ci`,
`at_times` and `observed_expected`, plus the group `test`. The log-rank test is part of the
plan's multiple-comparison adjustment.

Cox results (`kind: "cox"`) hold `coefficients` (coefficient, standard error, z, p, hazard ratio
and its CI), `term_tests`, the model `tests` (likelihood ratio, Wald, score), `concordance`,
`aic`, `ph_tests` and `schoenfeld` (event time and scaled residuals, at most 1,000 events). Cox
p-values are not adjusted, like regression's. The engine suggests a Kaplan–Meier curve when a
dataset has a column named like a follow-up time next to a binary outcome. See
[tutorial 12](../tutorials/12-survival.md).

## Diagnostic accuracy and agreement

Accuracy results (`kind: "diagnostic"`) hold the 2×2 counts, `measures` in a fixed order and, when a
prevalence is given, `at_prevalence` (PPV and NPV recomputed with Bayes' theorem). A numeric test
needs a threshold; without one the analysis is "Not computed". ROC results (`kind: "roc"`) hold one
entry per marker with its curve `points` (false-positive rate, true-positive rate, threshold), AUC,
standard error, CI and Youden point, plus `comparisons` of each pair of markers. ROC uses rows complete
on every marker, so the curves and the comparisons describe the same patients. DeLong comparisons
are part of the plan's multiple-comparison adjustment; the accuracy measures, kappa, Bland–Altman
and ICC are estimates and are not adjusted.

Kappa results (`kind: "kappa"`) hold the agreement `table`, `observed` and `expected` agreement,
`kappa` with its CI, and the test. Bland–Altman results (`kind: "bland_altman"`) hold `bias`,
`lower` and `upper` (each an estimate with a CI), `proportional_bias`, `normality` and the plot
`points`. ICC results (`kind: "icc"`) hold one row per form with its value, CI, F, degrees of
freedom and p-value. See [tutorial 13](../tutorials/13-diagnostic.md).

## Statistical signal processing

Signal analyses take one evenly sampled numeric column. Interior gaps of up to 5% of the samples
are filled by linear interpolation and missing values at the ends are trimmed, with a note.
Filter results (`kind: "filter"`) carry the filter type as `filter_kind`, its `cutoffs`,
`sections`, `response`, a `preview` and the RMS before and after. Spectrum results hold the
`psd` (at most 8,193 frequencies; above that each run of bins is represented by its largest, so
peaks survive), `peak_hz`, `total_power`, `resolution_hz` and `bands`. ECG results hold the R-peak
sample indices, the `hrv` result, a 10-second `preview` with its peaks and the `rate_segments`.
Autocorrelation results hold `acf`, `band` and `ljung_box`; change-point results hold the
`change_points`, `segments` and a `preview`. Ljung–Box checks an assumption, like Shapiro–Wilk,
and the other signal results are descriptions, so none of them is part of the plan's adjustment.

The engine suggests a signal plan for a recording: when a time-named column is evenly spaced over
at least 500 rows, the sampling rate comes from it, an ECG-named column gets the ECG analysis and
every other signal a spectrum. See [tutorial 15](../tutorials/15-signal.md).

## Sample size and power

Sample size calculations need no data, so they have their own plan (`{"calculations": [...]}`),
command (`rustclinica power`), endpoint (`POST /api/v1/power`) and web workspace (**Sample Size &
Power**). Each calculation solves for the sample size, the power or the smallest detectable
effect, for two or one means, two or one proportions, one-way ANOVA, a correlation, time to
event, an AUC, or the precision of sensitivity and specificity. Results give the group sizes,
the number to enrol after dropout, the power at the rounded sizes, a power curve and a methods
sentence. See [tutorial 14](../tutorials/14-power.md).

## Results

Every test result has the same fields:

```json
{
  "test": "Welch two-sample t-test",
  "statistic_name": "t", "statistic": -8.2976, "df": 188.64, "df2": null,
  "p_value": 1.99e-14, "p_adjusted": 1.79e-13,
  "null_hypothesis": "the two population means are equal",
  "estimate": { "name": "difference in means", "value": -0.4727, "ci": [-0.5851, -0.3603] },
  "effect_size": { "name": "Hedges' g", "value": -0.8184, "ci": [-0.9962, -0.6405] },
  "n": [844, 149],
  "notes": ["Does not assume equal variances. Assumes approximately normal data or large groups."]
}
```

The report (`StatisticsReport`) adds `report_id` (a hash of the dataset, plan and engine version),
`dataset_sha256`, `rows_analysed`, the dataset profile, a GlassBox `trace` with one step per
analysis, and `results_sha256`. Two runs of the same plan on the same data give the same results
hash, natively and in the browser.

## Exports

| What | Formats | Where |
|---|---|---|
| Table 1, regression coefficients, Kaplan–Meier summary, Cox hazard ratios, diagnostic accuracy, ROC, kappa, Bland–Altman, ICC | Markdown, HTML (Word-ready), LaTeX (booktabs), CSV | `table_one::render`, `Statistics::table_one_as`, `rustclinica table1 --format`, web *Copy for Word* and download buttons |
| Sample size calculations | Markdown, HTML (Word-ready), LaTeX (booktabs), CSV | `power::render_power`, `rustclinica power-report`, web *Copy for Word* and download buttons |
| Filter, spectrum (band powers), ECG and HRV, autocorrelation, change points | Markdown, HTML (Word-ready), LaTeX (booktabs), CSV | `signal_analysis::render_*`, `rustclinica stats-report`, web *Copy for Word* and download buttons |
| Full PSD; spectrogram power matrix | CSV | web download buttons |
| Report | Markdown with provenance; JSON | `statistics_markdown`, `Statistics::markdown`, `rustclinica stats-report`, web downloads |
| Figures | SVG (vector, styles inlined, no interactive overlays); PNG at 300 or 600 dpi with the resolution in the file | web app, at 89, 140 or 183 mm wide |

The figures are a covariate-balance (SMD) plot for Table 1, a five-number summary per group for
comparisons, 100% stacked bars for contingency tables, a diverging heatmap for correlation
matrices, forest plots of ratios, residual, Q–Q and calibration plots for regression, Kaplan–Meier
curves with 95% bands, censoring ticks and the number at risk, scaled Schoenfeld residual plots, ROC
curves with Youden points, Bland–Altman plots with the limits of agreement and their intervals,
a forest plot of ICCs, power curves against sample size, and for signals: the ECG with its R
peaks, the signal before and after filtering, the filter's magnitude response, the PSD on a
logarithmic scale with shaded bands, the spectrogram, the heart rate tachogram with segment means,
the HRV spectrum, the autocorrelation function with its band, and change points with segment
means. Their colours come from a palette checked for colour-vision deficiency, with a neutral
midpoint for correlations.

## How the numbers are checked

`crates/rustclinica-stats/reference/generate_tests.py` computes reference values with SciPy and
statsmodels. It is a development tool and is never run by RustClinica. The output is committed as
`src/reference_values.rs`, and the unit tests compare against it:

* **Distributions:** normal, t, chi-square, F, incomplete beta and gamma, and quantiles.
* **Tests:**
  * t-tests (one-sample, paired, Welch, Student)
  * Mann–Whitney (exact and asymptotic, with ties) and Wilcoxon signed-rank (exact and approximate)
  * one-way and Welch ANOVA, Kruskal–Wallis, Levene
  * chi-square (with and without Yates, r×c), Fisher's exact test, binomial with Clopper–Pearson, McNemar, goodness of fit
  * Pearson, Spearman and Kendall correlation
  * Shapiro–Wilk, from n = 3 up to n = 1,000. Very small p-values (around 10⁻³²) are matched to 0.1% relative error.
* **Adjustments:** Holm, Hochberg, Benjamini–Hochberg and Benjamini–Yekutieli.
* **Regression** (`reference/generate_regression.py`, statsmodels):
  * linear: coefficients, standard errors, p-values, CIs, R², adjusted R², F, log-likelihood, AIC and BIC; type II F per term; Breusch–Pagan; VIF; Cook's distance and leverage
  * logistic: coefficients, standard errors, p-values, deviance, null deviance, AIC, BIC and pseudo-R²; c-statistic; Brier score; Hosmer–Lemeshow; likelihood-ratio test per term
  * Poisson with an exposure offset: coefficients, standard errors, log-likelihood, deviance, Pearson χ², AIC; likelihood-ratio test per term
* **Survival** (`reference/generate_survival.py`, lifelines and statsmodels):
  * Kaplan–Meier survival and 95% intervals at every time, numbers at risk, median and its interval, overall and within a group, on tied times
  * multivariate log-rank, Gehan–Breslow and Tarone–Ware tests (three groups, and two groups with a group's rows missing)
  * Cox with Efron ties, on untied and on tied times: coefficients, standard errors, p-values, partial log-likelihood and its null value, likelihood-ratio, Wald and score tests, likelihood-ratio test of a categorical term, concordance and AIC
  * the Grambsch–Therneau test with the rank time transform
* **Diagnostic accuracy and agreement** (`reference/generate_diagnostic.py`, SciPy, statsmodels and pingouin):
  * sensitivity, specificity, predictive values, likelihood ratios and the diagnostic odds ratio, with Clopper–Pearson intervals from SciPy
  * ROC AUC and DeLong standard errors and pairwise tests, computed from the definition (placement values)
  * Cohen's kappa, linear and quadratic weighted kappa, their standard errors and z tests, from statsmodels
  * Bland–Altman bias, limits of agreement and their intervals, absolute and relative
  * ICC(1), ICC(2), ICC(3) and their k-rater forms from pingouin, with F tests; the CIs match to 0.005 because pingouin rounds them
  * the F quantile, from SciPy
* **Sample size and power** (`reference/generate_power.py`, statsmodels, lifelines and SciPy):
  * noncentral t and F distributions, against SciPy
  * two-sample, one-sample and paired t-test power and sample sizes, one- and two-sided, with unequal allocation; Cohen's h for two proportions; ANOVA with Cohen's f, from statsmodels
  * Freedman's survival sample sizes and power, from lifelines
  * Fleiss's pooled two-proportion method, the one-proportion score test, Fisher's z, Schoenfeld's events formula, the Hanley–McNeil AUC variance and Buderer's precision formula, written out from the papers and solved with SciPy
  * R's documented `power.t.test` and `power.prop.test` examples
* **Signal processing** (`reference/generate_signal.py`, `scipy.signal`, statsmodels and ruptures):
  * the FFT (power-of-two and other lengths), constant and linear detrending
  * Butterworth low-pass, high-pass, band-pass and band-stop design as second-order sections, `sosfilt`, `sosfiltfilt` and the frequency response
  * Welch (even and odd segment lengths), the periodogram and the spectrogram
  * the autocorrelation function and the Ljung–Box test, from statsmodels
  * PELT change points with three penalties and with the mean-and-variance cost, from ruptures
  * time- and frequency-domain HRV on an RR series with artefacts, from NumPy and `scipy.signal.welch`
  * R-peak detection on the synthetic ECG, whose true beat times are known, upright and inverted

To regenerate after changing a method:
`python3 crates/rustclinica-stats/reference/generate_tests.py > crates/rustclinica-stats/src/reference_values.rs`.

## Limits

* Statistical significance is not clinical importance. Report estimates and intervals, not just
  p-values.
* Kendall's tau uses the asymptotic p-value. Shapiro–Wilk accepts at most 5,000 values.
* Kaplan–Meier draws at most 12 curves. Cox concordance is computed up to 10,000 rows. Survival
  analyses assume right-censoring only, without delayed entry, competing risks or time-varying
  covariates.
* ROC curves are empirical (no smoothing or binormal fit), and the Youden point is chosen on the
  same data, so it is optimistic. ICC needs complete rows across all raters; rows with a missing
  rating are excluded and counted. Kappa treats the values as categories; for continuous
  measurements use Bland–Altman or ICC.
* Signal analyses assume even sampling. Change points run on at most 20,000 samples: segment a
  derived series (heart rate, a trend) rather than a raw waveform. HRV frequency measures need at
  least 60 s of beats (5 minutes is the short-term standard). Automatic R-peak detection must be
  reviewed before it is reported, especially with arrhythmia, pacing or a noisy lead.
* Sample size methods cover independent observations only: cluster-randomised, repeated-measures,
  non-inferiority margins and multivariable models are not yet included.
* Table 1 handles at most 12 groups. Categorical variables with more than 50 levels are left out,
  with a note.
* The Studio uses only synthetic or properly authorised data. See
  [Security and data governance](governance.md).
