//! # rustclinica-stats
//!
//! Statistical computing for clinical research, in pure Rust.
//!
//! * [`dist`]: normal, t, chi-square and F distributions and the special functions behind them.
//! * [`tests`]: hypothesis tests with estimates, effect sizes and intervals (t-tests,
//!   Mann–Whitney, Wilcoxon, ANOVA, Welch ANOVA, Kruskal–Wallis, Levene, chi-square, Fisher,
//!   binomial, McNemar, correlation, Shapiro–Wilk) and multiple-comparison adjustment.
//! * [`table_one`]: the baseline characteristics table with tests and standardised mean
//!   differences, rendered as Markdown, HTML, LaTeX or CSV.
//! * [`regression`]: linear, logistic and Poisson regression with diagnostics.
//! * [`mixed`]: linear mixed models for repeated measures (random intercepts and slopes, REML or
//!   ML) with variance components, intraclass correlation and per-group BLUPs.
//! * [`survival`]: Kaplan–Meier curves, weighted log-rank tests and Cox proportional hazards
//!   with the Grambsch–Therneau check.
//! * [`diagnostic`]: diagnostic accuracy at a threshold, ROC curves with DeLong intervals and
//!   comparisons, Cohen's and weighted kappa, Bland–Altman limits of agreement and intraclass
//!   correlation.
//! * [`power`]: sample size, power and detectable effect for means, proportions, ANOVA,
//!   correlation, survival, AUC and diagnostic precision.
//! * [`signal`]: FFT, Welch spectra, spectrograms, Butterworth filters (zero phase), autocorrelation,
//!   PELT change points, R-peak detection and heart rate variability.
//! * [`signal_analysis`]: those methods applied to dataset columns, with results and exports.
//! * [`analysis`]: serialisable analysis plans run on dataset columns, one GlassBox step each.
//!
//! Every method is checked in the unit tests against reference values computed with SciPy and
//! statsmodels, lifelines, pingouin, ruptures or R (`reference/generate_*.py`, a development tool never run at runtime).
pub mod analysis;
pub mod diagnostic;
pub mod dist;
pub mod mixed;
pub mod power;
pub mod regression;
pub mod signal;
pub mod signal_analysis;
pub mod survival;
pub mod table_one;
pub mod tests;
