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
//! * [`analysis`]: serialisable analysis plans run on dataset columns, one GlassBox step each.
//!
//! Every method is checked in the unit tests against reference values computed with SciPy and
//! statsmodels (`reference/generate_tests.py`, a development tool never run at runtime).
pub mod analysis;
pub mod dist;
pub mod regression;
pub mod table_one;
pub mod tests;
