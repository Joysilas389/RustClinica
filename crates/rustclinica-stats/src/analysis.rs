//! Analysis plans: named analyses run on dataset columns, each with a GlassBox step.
//!
//! An [`AnalysisPlan`] is a serialisable list of [`AnalysisSpec`]s plus an
//! optional multiple-comparison adjustment applied across every p-value the
//! plan produces (Table 1 p-values excluded: they are descriptive). The same
//! plan runs identically from Rust, the CLI, the REST API and the browser.

use crate::diagnostic::{
    bland_altman, cohen_kappa, diagnostic_accuracy, icc, roc, BlandAltmanResult, BlandAltmanSpec,
    DiagnosticResult, DiagnosticSpec, IccResult, IccSpec, KappaResult, KappaSpec, RocResult,
    RocSpec,
};
use crate::regression::{regression, Family, RegressionResult, RegressionSpec};
use crate::signal::Hrv;
use crate::signal_analysis::{
    autocorrelation_signal, change_points, ecg_analysis, filter_signal, hrv_analysis,
    spectrogram_signal, spectrum, AutocorrelationResult, AutocorrelationSpec, ChangePointResult,
    ChangePointSpec, EcgResult, EcgSpec, FilterResult, FilterSpec, HrvSpec, SpectrogramResult,
    SpectrogramSpec, SpectrumResult, SpectrumSpec,
};
use crate::survival::{cox, kaplan_meier, CoxResult, CoxSpec, SurvivalResult, SurvivalSpec};
use crate::table_one::{labels, ordered_levels, table_one, TableOne, TableOneSpec};
use crate::tests::{self as t, adjust_p, Adjustment, Estimate, TestResult};
use rustclinica_core::{Column, Dataset};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const TESTS_FILE: &str = "crates/rustclinica-stats/src/tests.rs";
const TABLE_FILE: &str = "crates/rustclinica-stats/src/table_one.rs";
const SURVIVAL_FILE: &str = "crates/rustclinica-stats/src/survival.rs";
const DIAGNOSTIC_FILE: &str = "crates/rustclinica-stats/src/diagnostic.rs";

/// How to compare a numeric variable between groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupMethod {
    /// Welch's t-test / Welch's ANOVA when every group looks normal enough,
    /// otherwise Mann–Whitney / Kruskal–Wallis. The rule and its result are recorded.
    #[default]
    Auto,
    WelchT,
    StudentT,
    MannWhitney,
    Anova,
    WelchAnova,
    KruskalWallis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairedMethod {
    #[default]
    PairedT,
    Wilcoxon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssociationMethod {
    /// Chi-square, or Fisher's exact test for a 2×2 table with an expected count below 5.
    #[default]
    Auto,
    ChiSquare,
    Fisher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrelationMethod {
    #[default]
    Pearson,
    Spearman,
    Kendall,
}

/// One analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AnalysisSpec {
    /// Baseline characteristics table.
    TableOne(TableOneSpec),
    /// A numeric variable compared across the groups of another column.
    CompareGroups {
        variable: String,
        group: String,
        #[serde(default)]
        method: GroupMethod,
    },
    /// Two numeric columns measured on the same patients (first − second).
    Paired {
        first: String,
        second: String,
        #[serde(default)]
        method: PairedMethod,
    },
    /// A numeric variable against a reference value.
    OneSample {
        variable: String,
        mu: f64,
        #[serde(default)]
        method: PairedMethod,
    },
    /// Two categorical columns: contingency table, test and (2×2) effect measures.
    Association {
        row: String,
        column: String,
        #[serde(default)]
        method: AssociationMethod,
    },
    /// Two binary columns measured on the same patients.
    Mcnemar { first: String, second: String },
    /// Pairwise correlations between numeric columns.
    Correlation {
        variables: Vec<String>,
        #[serde(default)]
        method: CorrelationMethod,
    },
    /// Shapiro–Wilk for each variable (overall, or within each group).
    Normality {
        variables: Vec<String>,
        #[serde(default)]
        group: Option<String>,
    },
    /// Equality of variances across groups (Brown–Forsythe).
    EqualVariances { variable: String, group: String },
    /// Proportion of one level of a column against p0 (exact binomial).
    Proportion {
        variable: String,
        level: String,
        p0: f64,
    },
    /// Distribution of a categorical column against expected proportions.
    GoodnessOfFit {
        variable: String,
        proportions: BTreeMap<String, f64>,
    },
    /// Linear, logistic or Poisson regression.
    Regression(RegressionSpec),
    /// Kaplan–Meier curves, with a log-rank test when grouped.
    KaplanMeier(SurvivalSpec),
    /// Cox proportional-hazards regression.
    Cox(CoxSpec),
    /// Accuracy of an index test against a reference standard (2×2 table).
    Diagnostic(DiagnosticSpec),
    /// ROC curves and AUCs of numeric markers, with DeLong comparisons.
    Roc(RocSpec),
    /// Cohen's kappa between two raters.
    Kappa(KappaSpec),
    /// Bland–Altman agreement between two measurement methods.
    BlandAltman(BlandAltmanSpec),
    /// Intraclass correlation coefficients across raters.
    Icc(IccSpec),
    /// A Butterworth filter applied to a signal column.
    Filter(FilterSpec),
    /// Power spectral density of a signal column (Welch or periodogram), with band powers.
    Spectrum(SpectrumSpec),
    /// Time–frequency map of a signal column.
    Spectrogram(SpectrogramSpec),
    /// R peaks, heart rate variability and heart-rate changes from an ECG column.
    Ecg(EcgSpec),
    /// Heart rate variability from a column of RR intervals (ms).
    Hrv(HrvSpec),
    /// Autocorrelation with the Ljung–Box test.
    Autocorrelation(AutocorrelationSpec),
    /// Change points in the mean (or mean and variance) by PELT.
    ChangePoints(ChangePointSpec),
}

impl From<DiagnosticSpec> for AnalysisSpec {
    fn from(s: DiagnosticSpec) -> Self {
        AnalysisSpec::Diagnostic(s)
    }
}

impl From<RocSpec> for AnalysisSpec {
    fn from(s: RocSpec) -> Self {
        AnalysisSpec::Roc(s)
    }
}

impl From<KappaSpec> for AnalysisSpec {
    fn from(s: KappaSpec) -> Self {
        AnalysisSpec::Kappa(s)
    }
}

impl From<BlandAltmanSpec> for AnalysisSpec {
    fn from(s: BlandAltmanSpec) -> Self {
        AnalysisSpec::BlandAltman(s)
    }
}

impl From<FilterSpec> for AnalysisSpec {
    fn from(s: FilterSpec) -> Self {
        AnalysisSpec::Filter(s)
    }
}

impl From<SpectrumSpec> for AnalysisSpec {
    fn from(s: SpectrumSpec) -> Self {
        AnalysisSpec::Spectrum(s)
    }
}

impl From<ChangePointSpec> for AnalysisSpec {
    fn from(s: ChangePointSpec) -> Self {
        AnalysisSpec::ChangePoints(s)
    }
}

impl From<IccSpec> for AnalysisSpec {
    fn from(s: IccSpec) -> Self {
        AnalysisSpec::Icc(s)
    }
}

impl From<SurvivalSpec> for AnalysisSpec {
    fn from(s: SurvivalSpec) -> Self {
        AnalysisSpec::KaplanMeier(s)
    }
}

impl From<CoxSpec> for AnalysisSpec {
    fn from(s: CoxSpec) -> Self {
        AnalysisSpec::Cox(s)
    }
}

impl From<RegressionSpec> for AnalysisSpec {
    fn from(r: RegressionSpec) -> Self {
        AnalysisSpec::Regression(r)
    }
}

impl From<TableOneSpec> for AnalysisSpec {
    fn from(t: TableOneSpec) -> Self {
        AnalysisSpec::TableOne(t)
    }
}

/// A list of analyses with an optional adjustment for multiple comparisons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalysisPlan {
    pub analyses: Vec<AnalysisSpec>,
    #[serde(default = "no_adjustment")]
    pub adjustment: Adjustment,
}

fn no_adjustment() -> Adjustment {
    Adjustment::None
}

/// Descriptive statistics for one group of a comparison.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupStats {
    pub label: String,
    pub n: usize,
    pub mean: Option<f64>,
    pub sd: Option<f64>,
    pub median: Option<f64>,
    pub q1: Option<f64>,
    pub q3: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// A contingency table with row and column labels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contingency {
    pub row_variable: String,
    pub column_variable: String,
    pub row_levels: Vec<String>,
    pub column_levels: Vec<String>,
    pub counts: Vec<Vec<usize>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorrelationCell {
    pub a: String,
    pub b: String,
    pub result: TestResult,
}

/// The result of one analysis.
// Results are built once per analysis and serialised; boxing Table 1 would only complicate the API.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnalysisOutput {
    TableOne(TableOne),
    Test {
        test: TestResult,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        groups: Vec<GroupStats>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        table: Option<Contingency>,
        /// Extra effect measures (risk difference, risk ratio, odds ratio for 2×2 tables).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        measures: Vec<Estimate>,
        /// Alternative tests and checks shown for context (not adjusted).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        checks: Vec<TestResult>,
    },
    Correlation {
        method: CorrelationMethod,
        variables: Vec<String>,
        pairs: Vec<CorrelationCell>,
    },
    Tests {
        tests: Vec<(String, TestResult)>,
    },
    Regression(RegressionResult),
    Survival(SurvivalResult),
    Cox(CoxResult),
    Diagnostic(DiagnosticResult),
    Roc(RocResult),
    Kappa(KappaResult),
    BlandAltman(BlandAltmanResult),
    Icc(IccResult),
    Filter(FilterResult),
    Spectrum(SpectrumResult),
    Spectrogram(SpectrogramResult),
    Ecg(EcgResult),
    Hrv(Hrv),
    Autocorrelation(AutocorrelationResult),
    ChangePoints(ChangePointResult),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalysisResult {
    pub title: String,
    pub spec: AnalysisSpec,
    pub output: AnalysisOutput,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

type Res<T> = std::result::Result<T, String>;

fn numeric(d: &Dataset, name: &str) -> Res<Vec<Option<f64>>> {
    match d.column(name).map_err(|e| e.to_string())? {
        Column::Numeric(v) => Ok(v.clone()),
        Column::Categorical(_) => Err(format!(
            "'{name}' is categorical; this analysis needs a numeric column"
        )),
    }
}

fn group_labels(d: &Dataset, name: &str) -> Res<(Vec<Option<usize>>, Vec<String>)> {
    let lab = labels(d.column(name).map_err(|e| e.to_string())?);
    let levels = ordered_levels(&lab);
    let idx = lab
        .iter()
        .map(|l| l.as_ref().and_then(|l| levels.iter().position(|v| v == l)))
        .collect();
    Ok((idx, levels))
}

fn stats_of(label: &str, x: &[f64]) -> GroupStats {
    let mut s = x.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let q = |p| rustclinica_data::stats::quantile_sorted(&s, p);
    GroupStats {
        label: label.into(),
        n: x.len(),
        mean: rustclinica_data::stats::mean(x),
        sd: rustclinica_data::stats::sd(x),
        median: q(0.5),
        q1: q(0.25),
        q3: q(0.75),
        min: s.first().copied(),
        max: s.last().copied(),
    }
}

fn imp(f: &str) -> Implementation {
    Implementation::new(
        &format!("rustclinica_stats::tests::{f}"),
        TESTS_FILE,
        t::SOURCE,
    )
}

/// Whether a group looks normal enough for a mean-based test, and why.
fn normal_enough(x: &[f64]) -> (bool, String) {
    if x.len() < 3 {
        return (false, format!("n = {} is too small to assess", x.len()));
    }
    let n = x.len() as f64;
    let m = x.iter().sum::<f64>() / n;
    let m2 = x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / n;
    let m3 = x.iter().map(|v| (v - m).powi(3)).sum::<f64>() / n;
    let skew = if m2 > 0.0 { m3 / m2.powf(1.5) } else { 0.0 };
    if x.len() >= 30 {
        (
            skew.abs() <= 1.0,
            format!("n = {} (≥ 30), skewness {skew:.2}", x.len()),
        )
    } else {
        match t::shapiro_wilk(x) {
            Ok(sw) => (
                sw.p_value >= 0.05,
                format!("n = {}, Shapiro–Wilk p = {:.3}", x.len(), sw.p_value),
            ),
            Err(e) => (false, e.0),
        }
    }
}

// @glassbox:begin compare_groups
fn compare_groups(
    d: &Dataset,
    variable: &str,
    group: &str,
    method: GroupMethod,
    step: &mut StepBuilder,
) -> Res<AnalysisOutput> {
    let x = numeric(d, variable)?;
    let (g, levels) = group_labels(d, group)?;
    if levels.len() < 2 {
        return Err(format!("'{group}' has fewer than 2 groups"));
    }
    let per: Vec<Vec<f64>> = (0..levels.len())
        .map(|k| {
            x.iter()
                .zip(&g)
                .filter(|(_, gg)| **gg == Some(k))
                .filter_map(|(v, _)| *v)
                .collect()
        })
        .collect();
    let k = levels.len();
    let mut checks = Vec::new();
    let method = if method == GroupMethod::Auto {
        let verdicts: Vec<(bool, String)> = per.iter().map(|p| normal_enough(p)).collect();
        let ok = verdicts.iter().all(|v| v.0);
        let why = levels
            .iter()
            .zip(&verdicts)
            .map(|(l, v)| format!("{l}: {}", v.1))
            .collect::<Vec<_>>()
            .join("; ");
        step.warn(format!(
            "Automatic choice: {} ({why}). Choosing a test after looking at the data is common practice but not pre-specified; state the rule in your methods.",
            if ok { "mean-based test" } else { "rank-based test" }
        ));
        match (ok, k) {
            (true, 2) => GroupMethod::WelchT,
            (true, _) => GroupMethod::WelchAnova,
            (false, 2) => GroupMethod::MannWhitney,
            (false, _) => GroupMethod::KruskalWallis,
        }
    } else {
        method
    };
    let two = || {
        if k != 2 {
            Err(format!(
                "this test compares exactly 2 groups; '{group}' has {k}"
            ))
        } else {
            Ok(())
        }
    };
    let (test, f) = match method {
        GroupMethod::WelchT => {
            two()?;
            (t::two_sample_t(&per[0], &per[1], false), "two_sample_t")
        }
        GroupMethod::StudentT => {
            two()?;
            (t::two_sample_t(&per[0], &per[1], true), "two_sample_t")
        }
        GroupMethod::MannWhitney => {
            two()?;
            (t::mann_whitney(&per[0], &per[1]), "mann_whitney")
        }
        GroupMethod::Anova => (t::one_way_anova(&per), "anova"),
        GroupMethod::WelchAnova => (t::welch_anova(&per), "anova"),
        GroupMethod::KruskalWallis => (t::kruskal_wallis(&per), "kruskal_wallis"),
        GroupMethod::Auto => unreachable!("resolved above"),
    };
    step.add_implementation(imp(f));
    let test = test.map_err(|e| e.0)?;
    if let Ok(l) = t::levene(&per) {
        checks.push(l);
    }
    Ok(AnalysisOutput::Test {
        test,
        groups: levels
            .iter()
            .zip(&per)
            .map(|(l, p)| stats_of(l, p))
            .collect(),
        table: None,
        measures: vec![],
        checks,
    })
}
// @glassbox:end compare_groups

fn complete_pairs(a: &[Option<f64>], b: &[Option<f64>]) -> (Vec<f64>, Vec<f64>, usize) {
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut dropped = 0;
    for (p, q) in a.iter().zip(b) {
        match (p, q) {
            (Some(p), Some(q)) => {
                x.push(*p);
                y.push(*q);
            }
            _ => dropped += 1,
        }
    }
    (x, y, dropped)
}

fn contingency(d: &Dataset, row: &str, column: &str) -> Res<(Contingency, usize)> {
    let (r, rl) = group_labels(d, row)?;
    let (c, cl) = group_labels(d, column)?;
    if rl.len() < 2 || cl.len() < 2 {
        return Err("each variable needs at least 2 values".into());
    }
    if rl.len() > 50 || cl.len() > 50 {
        return Err("a variable has more than 50 values; is it categorical?".into());
    }
    let mut counts = vec![vec![0usize; cl.len()]; rl.len()];
    let mut dropped = 0;
    for (a, b) in r.iter().zip(&c) {
        match (a, b) {
            (Some(a), Some(b)) => counts[*a][*b] += 1,
            _ => dropped += 1,
        }
    }
    Ok((
        Contingency {
            row_variable: row.into(),
            column_variable: column.into(),
            row_levels: rl,
            column_levels: cl,
            counts,
        },
        dropped,
    ))
}

/// Record a diagnostic-module function in the step's GlassBox implementation.
fn diag_step<T>(step: &mut StepBuilder, function: &str, r: Res<T>) -> Res<T> {
    step.add_implementation(Implementation::new(
        &format!("rustclinica_stats::diagnostic::{function}"),
        DIAGNOSTIC_FILE,
        crate::diagnostic::SOURCE,
    ));
    r
}

/// Record the signal functions that ran (plan layer and DSP layer) and pass the result on;
/// the result's notes become step warnings.
fn sig_step<T: HasNotes>(
    step: &mut StepBuilder,
    plan_fns: &[&str],
    dsp_fns: &[&str],
    r: Res<T>,
) -> Res<T> {
    for f in plan_fns {
        step.add_implementation(Implementation::new(
            &format!("rustclinica_stats::signal_analysis::{f}"),
            "crates/rustclinica-stats/src/signal_analysis.rs",
            crate::signal_analysis::SOURCE,
        ));
    }
    for f in dsp_fns {
        step.add_implementation(Implementation::new(
            &format!("rustclinica_stats::signal::{f}"),
            "crates/rustclinica-stats/src/signal.rs",
            crate::signal::SOURCE,
        ));
    }
    let r = r?;
    for n in r.notes() {
        step.warn(n.clone());
    }
    Ok(r)
}

trait HasNotes {
    fn notes(&self) -> &[String];
}
macro_rules! has_notes {
    ($($t:ty),*) => {$(impl HasNotes for $t { fn notes(&self) -> &[String] { &self.notes } })*};
}
has_notes!(
    FilterResult,
    SpectrumResult,
    SpectrogramResult,
    EcgResult,
    Hrv,
    AutocorrelationResult,
    ChangePointResult
);

fn run_one(d: &Dataset, spec: &AnalysisSpec, step: &mut StepBuilder) -> Res<AnalysisOutput> {
    match spec {
        AnalysisSpec::Regression(s) => {
            step.add_implementation(Implementation::new(
                "rustclinica_stats::regression::regression",
                "crates/rustclinica-stats/src/regression.rs",
                crate::regression::SOURCE,
            ));
            let r = regression(d, s)?;
            for n in &r.notes {
                step.warn(n.clone());
            }
            Ok(AnalysisOutput::Regression(r))
        }
        AnalysisSpec::KaplanMeier(s) => {
            step.add_implementation(Implementation::new(
                "rustclinica_stats::survival::kaplan_meier",
                SURVIVAL_FILE,
                crate::survival::SOURCE,
            ));
            let r = kaplan_meier(d, s)?;
            for n in &r.notes {
                step.warn(n.clone());
            }
            Ok(AnalysisOutput::Survival(r))
        }
        AnalysisSpec::Cox(s) => {
            step.add_implementation(Implementation::new(
                "rustclinica_stats::survival::cox",
                SURVIVAL_FILE,
                crate::survival::SOURCE,
            ));
            let r = cox(d, s)?;
            for n in &r.notes {
                step.warn(n.clone());
            }
            Ok(AnalysisOutput::Cox(r))
        }
        AnalysisSpec::Diagnostic(s) => {
            let r = diag_step(step, "diagnostic_accuracy", diagnostic_accuracy(d, s))?;
            for n in &r.notes {
                step.warn(n.clone());
            }
            Ok(AnalysisOutput::Diagnostic(r))
        }
        AnalysisSpec::Roc(s) => {
            let r = diag_step(step, "roc", roc(d, s))?;
            for n in &r.notes {
                step.warn(n.clone());
            }
            Ok(AnalysisOutput::Roc(r))
        }
        AnalysisSpec::Kappa(s) => {
            let r = diag_step(step, "cohen_kappa", cohen_kappa(d, s))?;
            Ok(AnalysisOutput::Kappa(r))
        }
        AnalysisSpec::BlandAltman(s) => {
            let r = diag_step(step, "bland_altman", bland_altman(d, s))?;
            for n in &r.notes {
                step.warn(n.clone());
            }
            Ok(AnalysisOutput::BlandAltman(r))
        }
        AnalysisSpec::Icc(s) => {
            let r = diag_step(step, "icc", icc(d, s))?;
            Ok(AnalysisOutput::Icc(r))
        }
        AnalysisSpec::Filter(s) => {
            let r = sig_step(
                step,
                &["filter_signal"],
                &["butterworth", "filtfilt"],
                filter_signal(d, s),
            )?;
            Ok(AnalysisOutput::Filter(r))
        }
        AnalysisSpec::Spectrum(s) => {
            let r = sig_step(step, &["spectrum"], &[], spectrum(d, s))?;
            Ok(AnalysisOutput::Spectrum(r))
        }
        AnalysisSpec::Spectrogram(s) => {
            let r = sig_step(step, &["spectrogram_signal"], &[], spectrogram_signal(d, s))?;
            Ok(AnalysisOutput::Spectrogram(r))
        }
        AnalysisSpec::Ecg(s) => {
            let r = sig_step(
                step,
                &["ecg_analysis"],
                &["r_peaks", "hrv", "pelt"],
                ecg_analysis(d, s),
            )?;
            Ok(AnalysisOutput::Ecg(r))
        }
        AnalysisSpec::Hrv(s) => {
            let r = sig_step(step, &[], &["hrv"], hrv_analysis(d, s))?;
            Ok(AnalysisOutput::Hrv(r))
        }
        AnalysisSpec::Autocorrelation(s) => {
            let r = sig_step(
                step,
                &[],
                &["autocorrelation"],
                autocorrelation_signal(d, s),
            )?;
            Ok(AnalysisOutput::Autocorrelation(r))
        }
        AnalysisSpec::ChangePoints(s) => {
            let r = sig_step(step, &["change_points"], &["pelt"], change_points(d, s))?;
            Ok(AnalysisOutput::ChangePoints(r))
        }
        AnalysisSpec::TableOne(s) => {
            step.add_implementation(Implementation::new(
                "rustclinica_stats::table_one::table_one",
                TABLE_FILE,
                crate::table_one::SOURCE,
            ));
            table_one(d, s).map(AnalysisOutput::TableOne)
        }
        AnalysisSpec::CompareGroups {
            variable,
            group,
            method,
        } => compare_groups(d, variable, group, *method, step),
        AnalysisSpec::Paired {
            first,
            second,
            method,
        } => {
            let (x, y, dropped) = complete_pairs(&numeric(d, first)?, &numeric(d, second)?);
            if dropped > 0 {
                step.warn(format!(
                    "{dropped} pair(s) with a missing value were dropped."
                ));
            }
            let (test, f) = match method {
                PairedMethod::PairedT => (t::paired_t(&x, &y), "one_sample_t"),
                PairedMethod::Wilcoxon => (
                    t::wilcoxon_signed_rank(&x, Some(&y), 0.0),
                    "wilcoxon_signed_rank",
                ),
            };
            step.add_implementation(imp(f));
            let diff: Vec<f64> = x.iter().zip(&y).map(|(a, b)| a - b).collect();
            Ok(AnalysisOutput::Test {
                test: test.map_err(|e| e.0)?,
                groups: vec![
                    stats_of(first, &x),
                    stats_of(second, &y),
                    stats_of(&format!("{first} − {second}"), &diff),
                ],
                table: None,
                measures: vec![],
                checks: t::shapiro_wilk(&diff).into_iter().collect(),
            })
        }
        AnalysisSpec::OneSample {
            variable,
            mu,
            method,
        } => {
            let x: Vec<f64> = numeric(d, variable)?.into_iter().flatten().collect();
            let (test, f) = match method {
                PairedMethod::PairedT => (t::one_sample_t(&x, *mu), "one_sample_t"),
                PairedMethod::Wilcoxon => (
                    t::wilcoxon_signed_rank(&x, None, *mu),
                    "wilcoxon_signed_rank",
                ),
            };
            step.add_implementation(imp(f));
            Ok(AnalysisOutput::Test {
                test: test.map_err(|e| e.0)?,
                groups: vec![stats_of(variable, &x)],
                table: None,
                measures: vec![],
                checks: vec![],
            })
        }
        AnalysisSpec::Association {
            row,
            column,
            method,
        } => {
            let (tab, dropped) = contingency(d, row, column)?;
            if dropped > 0 {
                step.warn(format!(
                    "{dropped} row(s) with a missing value were left out of the table."
                ));
            }
            let f: Vec<Vec<f64>> = tab
                .counts
                .iter()
                .map(|r| r.iter().map(|&c| c as f64).collect())
                .collect();
            let is22 = tab.row_levels.len() == 2 && tab.column_levels.len() == 2;
            let chi = t::chi_square_independence(&f, true);
            let small = chi
                .as_ref()
                .map(|c| c.notes.iter().any(|n| n.contains("below 5")))
                .unwrap_or(false);
            let use_fisher = match method {
                AssociationMethod::Fisher => {
                    if !is22 {
                        return Err("Fisher's exact test is available for 2×2 tables".into());
                    }
                    true
                }
                AssociationMethod::ChiSquare => false,
                AssociationMethod::Auto => is22 && small,
            };
            let c = &tab.counts;
            let test = if use_fisher {
                step.add_implementation(imp("fisher_exact"));
                t::fisher_exact(
                    c[0][0] as u64,
                    c[0][1] as u64,
                    c[1][0] as u64,
                    c[1][1] as u64,
                )
            } else {
                step.add_implementation(imp("chi_square"));
                chi
            }
            .map_err(|e| e.0)?;
            let measures = if is22 {
                // Rows are the exposure (first level = reference), columns the outcome (second level = event).
                let (a, b) = (c[1][1] as f64, c[1][0] as f64);
                let (cc, dd) = (c[0][1] as f64, c[0][0] as f64);
                step.warn(format!(
                    "Effect measures compare {row} = {} with {row} = {} (reference), for {column} = {}.",
                    tab.row_levels[1], tab.row_levels[0], tab.column_levels[1]
                ));
                t::two_by_two_measures(a, b, cc, dd)
            } else {
                vec![]
            };
            Ok(AnalysisOutput::Test {
                test,
                groups: vec![],
                table: Some(tab),
                measures,
                checks: vec![],
            })
        }
        AnalysisSpec::Mcnemar { first, second } => {
            let (tab, dropped) = contingency(d, first, second)?;
            if tab.row_levels.len() != 2 || tab.column_levels != tab.row_levels {
                return Err(
                    "McNemar's test needs two binary columns with the same two values".into(),
                );
            }
            if dropped > 0 {
                step.warn(format!(
                    "{dropped} pair(s) with a missing value were dropped."
                ));
            }
            step.add_implementation(imp("mcnemar"));
            let test =
                t::mcnemar(tab.counts[1][0] as u64, tab.counts[0][1] as u64).map_err(|e| e.0)?;
            Ok(AnalysisOutput::Test {
                test,
                groups: vec![],
                table: Some(tab),
                measures: vec![],
                checks: vec![],
            })
        }
        AnalysisSpec::Correlation { variables, method } => {
            if variables.len() < 2 {
                return Err("give at least 2 variables".into());
            }
            step.add_implementation(imp("correlation"));
            let cols: Vec<Vec<Option<f64>>> = variables
                .iter()
                .map(|v| numeric(d, v))
                .collect::<Res<_>>()?;
            let mut pairs = Vec::new();
            for i in 0..variables.len() {
                for j in i + 1..variables.len() {
                    let (x, y, _) = complete_pairs(&cols[i], &cols[j]);
                    let r = match method {
                        CorrelationMethod::Pearson => t::pearson(&x, &y),
                        CorrelationMethod::Spearman => t::spearman(&x, &y),
                        CorrelationMethod::Kendall => t::kendall(&x, &y),
                    };
                    match r {
                        Ok(result) => pairs.push(CorrelationCell {
                            a: variables[i].clone(),
                            b: variables[j].clone(),
                            result,
                        }),
                        Err(e) => {
                            step.warn(format!("{} × {}: {}", variables[i], variables[j], e.0))
                        }
                    }
                }
            }
            Ok(AnalysisOutput::Correlation {
                method: *method,
                variables: variables.clone(),
                pairs,
            })
        }
        AnalysisSpec::Normality { variables, group } => {
            step.add_implementation(imp("shapiro_wilk"));
            let mut tests = Vec::new();
            let groups = match group {
                Some(g) => Some(group_labels(d, g)?),
                None => None,
            };
            for v in variables {
                let x = numeric(d, v)?;
                match &groups {
                    None => {
                        let vals: Vec<f64> = x.iter().flatten().copied().collect();
                        match t::shapiro_wilk(&vals) {
                            Ok(r) => tests.push((v.clone(), r)),
                            Err(e) => step.warn(format!("{v}: {}", e.0)),
                        }
                    }
                    Some((g, levels)) => {
                        for (k, l) in levels.iter().enumerate() {
                            let vals: Vec<f64> = x
                                .iter()
                                .zip(g)
                                .filter(|(_, gg)| **gg == Some(k))
                                .filter_map(|(v, _)| *v)
                                .collect();
                            match t::shapiro_wilk(&vals) {
                                Ok(r) => tests.push((format!("{v} ({l})"), r)),
                                Err(e) => step.warn(format!("{v} ({l}): {}", e.0)),
                            }
                        }
                    }
                }
            }
            Ok(AnalysisOutput::Tests { tests })
        }
        AnalysisSpec::EqualVariances { variable, group } => {
            let x = numeric(d, variable)?;
            let (g, levels) = group_labels(d, group)?;
            let per: Vec<Vec<f64>> = (0..levels.len())
                .map(|k| {
                    x.iter()
                        .zip(&g)
                        .filter(|(_, gg)| **gg == Some(k))
                        .filter_map(|(v, _)| *v)
                        .collect()
                })
                .collect();
            step.add_implementation(imp("anova"));
            Ok(AnalysisOutput::Test {
                test: t::levene(&per).map_err(|e| e.0)?,
                groups: levels
                    .iter()
                    .zip(&per)
                    .map(|(l, p)| stats_of(l, p))
                    .collect(),
                table: None,
                measures: vec![],
                checks: vec![],
            })
        }
        AnalysisSpec::Proportion {
            variable,
            level,
            p0,
        } => {
            let lab = labels(d.column(variable).map_err(|e| e.to_string())?);
            let n = lab.iter().flatten().count() as u64;
            let k = lab.iter().flatten().filter(|l| *l == level).count() as u64;
            step.add_implementation(imp("binomial"));
            let mut test = t::binomial_test(k, n, *p0).map_err(|e| e.0)?;
            let (lo, hi) = t::wilson(k as f64, n as f64);
            test.notes
                .push(format!("Wilson 95% interval: {lo:.4} to {hi:.4}."));
            Ok(AnalysisOutput::Test {
                test,
                groups: vec![],
                table: None,
                measures: vec![],
                checks: vec![],
            })
        }
        AnalysisSpec::GoodnessOfFit {
            variable,
            proportions,
        } => {
            let lab = labels(d.column(variable).map_err(|e| e.to_string())?);
            let levels: Vec<&String> = proportions.keys().collect();
            let present: Vec<String> = ordered_levels(&lab);
            if let Some(extra) = present.iter().find(|l| !proportions.contains_key(*l)) {
                return Err(format!(
                    "'{variable}' has the value '{extra}', which has no expected proportion"
                ));
            }
            let obs: Vec<f64> = levels
                .iter()
                .map(|l| lab.iter().flatten().filter(|v| v == l).count() as f64)
                .collect();
            let props: Vec<f64> = proportions.values().copied().collect();
            step.add_implementation(imp("chi_square"));
            Ok(AnalysisOutput::Test {
                test: t::chi_square_gof(&obs, &props).map_err(|e| e.0)?,
                groups: vec![],
                table: None,
                measures: vec![],
                checks: vec![],
            })
        }
    }
}

/// A short title for an analysis.
pub fn title(spec: &AnalysisSpec) -> String {
    match spec {
        AnalysisSpec::TableOne(s) => match &s.group {
            Some(g) => format!("Table 1 by {g}"),
            None => "Table 1".into(),
        },
        AnalysisSpec::CompareGroups {
            variable, group, ..
        } => format!("{variable} by {group}"),
        AnalysisSpec::Paired { first, second, .. } => format!("{first} vs {second} (paired)"),
        AnalysisSpec::OneSample { variable, mu, .. } => format!("{variable} vs {mu}"),
        AnalysisSpec::Association { row, column, .. } => format!("{row} × {column}"),
        AnalysisSpec::Mcnemar { first, second } => format!("{first} vs {second} (paired binary)"),
        AnalysisSpec::Correlation { variables, method } => {
            format!("{method:?} correlation of {}", variables.join(", "))
        }
        AnalysisSpec::Normality { variables, .. } => {
            format!("Normality of {}", variables.join(", "))
        }
        AnalysisSpec::EqualVariances { variable, group } => {
            format!("Variance of {variable} by {group}")
        }
        AnalysisSpec::Proportion {
            variable,
            level,
            p0,
        } => format!("P({variable} = {level}) vs {p0}"),
        AnalysisSpec::GoodnessOfFit { variable, .. } => format!("Distribution of {variable}"),
        AnalysisSpec::Regression(r) => format!(
            "{} regression of {} on {}",
            match r.family {
                Family::Linear => "Linear",
                Family::Logistic => "Logistic",
                Family::Poisson => "Poisson",
            },
            r.outcome,
            r.predictors.join(", ")
        ),
        AnalysisSpec::KaplanMeier(s) => match &s.group {
            Some(g) => format!("Survival ({}) by {g}", s.time),
            None => format!("Survival ({})", s.time),
        },
        AnalysisSpec::Cox(s) => format!(
            "Cox regression of time to {} on {}",
            s.event,
            s.predictors.join(", ")
        ),
        AnalysisSpec::Diagnostic(s) => format!("Accuracy of {} against {}", s.test, s.reference),
        AnalysisSpec::Roc(s) => format!("ROC of {} for {}", s.markers.join(", "), s.reference),
        AnalysisSpec::Kappa(s) => format!("Agreement of {} and {} (kappa)", s.a, s.b),
        AnalysisSpec::BlandAltman(s) => format!("Agreement of {} and {} (Bland–Altman)", s.a, s.b),
        AnalysisSpec::Icc(s) => format!("Reliability across {} (ICC)", s.raters.join(", ")),
        AnalysisSpec::Filter(s) => format!("Filter {} ({:?})", s.signal, s.kind)
            .replace("(Lowpass)", "(low-pass)")
            .replace("(Highpass)", "(high-pass)")
            .replace("(Bandpass)", "(band-pass)")
            .replace("(Bandstop)", "(band-stop)"),
        AnalysisSpec::Spectrum(s) => format!("Power spectrum of {}", s.signal),
        AnalysisSpec::Spectrogram(s) => format!("Spectrogram of {}", s.signal),
        AnalysisSpec::Ecg(s) => format!("R peaks and heart rate variability from {}", s.signal),
        AnalysisSpec::Hrv(s) => format!("Heart rate variability from {}", s.rr),
        AnalysisSpec::Autocorrelation(s) => format!("Autocorrelation of {}", s.signal),
        AnalysisSpec::ChangePoints(s) => format!("Change points in {}", s.signal),
    }
}

/// Every adjustable p-value in the results (Table 1 excluded), as mutable references.
fn adjustable(results: &mut [AnalysisResult]) -> Vec<&mut TestResult> {
    let mut out = Vec::new();
    for r in results.iter_mut() {
        match &mut r.output {
            AnalysisOutput::Test { test, .. } => out.push(test),
            AnalysisOutput::Correlation { pairs, .. } => {
                out.extend(pairs.iter_mut().map(|p| &mut p.result))
            }
            AnalysisOutput::Tests { tests } => out.extend(tests.iter_mut().map(|(_, t)| t)),
            AnalysisOutput::Survival(s) => out.extend(s.test.as_mut()),
            AnalysisOutput::Roc(r) => out.extend(r.comparisons.iter_mut().map(|c| &mut c.test)),
            // Ljung–Box is a check of an assumption, like Shapiro–Wilk; signal results are
            // descriptions.
            AnalysisOutput::Filter(_)
            | AnalysisOutput::Spectrum(_)
            | AnalysisOutput::Spectrogram(_)
            | AnalysisOutput::Ecg(_)
            | AnalysisOutput::Hrv(_)
            | AnalysisOutput::Autocorrelation(_)
            | AnalysisOutput::ChangePoints(_) => {}
            // Regression coefficients are estimates within one model and are not adjusted.
            // Accuracy and agreement are estimates with intervals, not hypothesis tests.
            AnalysisOutput::TableOne(_)
            | AnalysisOutput::Regression(_)
            | AnalysisOutput::Cox(_)
            | AnalysisOutput::Diagnostic(_)
            | AnalysisOutput::Kappa(_)
            | AnalysisOutput::BlandAltman(_)
            | AnalysisOutput::Icc(_) => {}
        }
    }
    out
}

/// Run a plan on a dataset. Each analysis that fails is reported as a warning
/// in its own GlassBox step; the others still run.
pub fn run_plan(d: &Dataset, plan: &AnalysisPlan) -> (Vec<AnalysisResult>, Vec<StepRecord>) {
    let mut results = Vec::new();
    let mut steps = Vec::new();
    for (i, spec) in plan.analyses.iter().enumerate() {
        let title = title(spec);
        let mut step = StepBuilder::begin(&format!("analysis_{}", i + 1), "statistics", &title)
            .purpose("Answer a pre-specified statistical question about the cohort.")
            .method("See the test named in the result; assumptions and corrections are listed in its notes.")
            .parameters(serde_json::to_value(spec).unwrap_or_default())
            .input(d.n_rows(), d.n_cols(), "Analysis dataset (after cleaning, if configured)");
        match run_one(d, spec, &mut step) {
            Ok(output) => {
                step.output(
                    d.n_rows(),
                    d.n_cols(),
                    "Statistical result (no data changed)",
                );
                let s = step.finish();
                results.push(AnalysisResult {
                    title,
                    spec: spec.clone(),
                    output,
                    warnings: s.warnings.clone(),
                });
                steps.push(s);
            }
            Err(e) => {
                step.warn(format!("Not computed: {e}"));
                step.output(0, 0, "No result");
                steps.push(step.finish());
            }
        }
    }
    if plan.adjustment != Adjustment::None {
        let mut tests = adjustable(&mut results);
        let p: Vec<f64> = tests.iter().map(|t| t.p_value).collect();
        let adj = adjust_p(&p, plan.adjustment);
        for (t, a) in tests.iter_mut().zip(adj) {
            t.p_adjusted = Some(a);
        }
        let mut step = StepBuilder::begin(
            "adjust",
            "statistics",
            "Adjust p-values for multiple comparisons",
        )
        .purpose("Control the chance of false-positive findings across all tests in this plan.")
        .method(&format!(
            "{} adjustment over {} p-values (Table 1 p-values excluded, as they are descriptive).",
            plan.adjustment.label(),
            p.len()
        ))
        .implementation(imp("adjust"))
        .parameters(serde_json::json!({ "method": plan.adjustment, "tests": p.len() }))
        .input(p.len(), 1, "Unadjusted p-values");
        step.output(
            p.len(),
            1,
            "Adjusted p-values (stored next to each unadjusted p-value)",
        );
        steps.push(step.finish());
    }
    (results, steps)
}

/// A p-value for a results paragraph: three decimals, or scientific notation below 0.001.
pub fn format_p_exact(p: f64) -> String {
    if p == 0.0 {
        "< 1e-300".into()
    } else if p < 0.001 {
        format!("{p:.1e}")
    } else {
        format!("{p:.3}")
    }
}

fn num(v: f64) -> String {
    if v == 0.0 || (v.abs() >= 0.01 && v.abs() < 1e5) {
        let s = format!("{v:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        format!("{v:.3e}")
    }
}

fn opt(v: Option<f64>) -> String {
    v.map(num).unwrap_or_else(|| "—".into())
}

fn estimate_md(e: &Estimate) -> String {
    match e.ci {
        Some((lo, hi)) => format!(
            "{} {} (95% CI {} to {})",
            e.name,
            num(e.value),
            num(lo),
            num(hi)
        ),
        None => format!("{} {}", e.name, num(e.value)),
    }
}

/// One test as a Markdown bullet list.
pub fn test_markdown(t: &TestResult) -> String {
    let mut stat = format!("{} = {}", t.statistic_name, num(t.statistic));
    if let Some(df) = t.df {
        stat.push_str(&format!(", df = {}", num(df)));
        if let Some(df2) = t.df2 {
            stat.push_str(&format!(", {}", num(df2)));
        }
    }
    let mut out = format!(
        "- **{}**: {stat}; p = {}",
        t.test,
        format_p_exact(t.p_value)
    );
    if let Some(a) = t.p_adjusted {
        out.push_str(&format!(" (adjusted p = {})", format_p_exact(a)));
    }
    out.push('\n');
    if let Some(e) = &t.estimate {
        out.push_str(&format!("- Estimate: {}\n", estimate_md(e)));
    }
    if let Some(e) = &t.effect_size {
        out.push_str(&format!("- Effect size: {}\n", estimate_md(e)));
    }
    let n: Vec<String> = t.n.iter().map(|v| v.to_string()).collect();
    out.push_str(&format!(
        "- n = {}; null hypothesis: {}\n",
        n.join(", "),
        t.null_hypothesis
    ));
    for note in &t.notes {
        out.push_str(&format!("- {note}\n"));
    }
    out
}

/// Every result of a plan as Markdown: Table 1 as a table, each test with its
/// statistic, p-value, estimate, effect size, group summaries and notes.
pub fn results_markdown(results: &[AnalysisResult]) -> String {
    let mut out = String::new();
    for r in results {
        out.push_str(&format!("## {}\n\n", r.title));
        match &r.output {
            AnalysisOutput::Regression(m) => out.push_str(&crate::regression::to_markdown(m)),
            AnalysisOutput::Survival(m) => out.push_str(&crate::survival::km_markdown(m)),
            AnalysisOutput::Cox(m) => out.push_str(&crate::survival::cox_markdown(m)),
            AnalysisOutput::Diagnostic(m) => {
                out.push_str(&crate::diagnostic::diagnostic_markdown(m))
            }
            AnalysisOutput::Roc(m) => out.push_str(&crate::diagnostic::roc_markdown(m)),
            AnalysisOutput::Kappa(m) => out.push_str(&crate::diagnostic::kappa_markdown(m)),
            AnalysisOutput::BlandAltman(m) => {
                out.push_str(&crate::diagnostic::bland_altman_markdown(m))
            }
            AnalysisOutput::Icc(m) => out.push_str(&crate::diagnostic::icc_markdown(m)),
            AnalysisOutput::Filter(m) => out.push_str(&crate::signal_analysis::filter_markdown(m)),
            AnalysisOutput::Spectrum(m) => {
                out.push_str(&crate::signal_analysis::spectrum_markdown(m))
            }
            AnalysisOutput::Spectrogram(m) => out.push_str(&format!(
                "Spectrogram of `{}`: {} segments of {} samples, {} frequency rows.\n",
                m.signal,
                m.times.len(),
                m.segment,
                m.frequencies.len()
            )),
            AnalysisOutput::Ecg(m) => out.push_str(&crate::signal_analysis::ecg_markdown(m)),
            AnalysisOutput::Hrv(m) => out.push_str(&crate::signal_analysis::hrv_markdown(m)),
            AnalysisOutput::Autocorrelation(m) => {
                out.push_str(&crate::signal_analysis::autocorrelation_markdown(m))
            }
            AnalysisOutput::ChangePoints(m) => {
                out.push_str(&crate::signal_analysis::change_points_markdown(m))
            }
            AnalysisOutput::TableOne(t) => out.push_str(&crate::table_one::to_markdown(t)),
            AnalysisOutput::Test {
                test,
                groups,
                table,
                measures,
                checks,
            } => {
                out.push_str(&test_markdown(test));
                for m in measures {
                    out.push_str(&format!("- {}\n", estimate_md(m)));
                }
                if !groups.is_empty() {
                    out.push_str("\n| Group | n | Mean (SD) | Median [IQR] | Range |\n|---|---|---|---|---|\n");
                    for g in groups {
                        out.push_str(&format!(
                            "| {} | {} | {} ({}) | {} [{}, {}] | {} to {} |\n",
                            g.label,
                            g.n,
                            opt(g.mean),
                            opt(g.sd),
                            opt(g.median),
                            opt(g.q1),
                            opt(g.q3),
                            opt(g.min),
                            opt(g.max)
                        ));
                    }
                }
                if let Some(c) = table {
                    out.push_str(&format!(
                        "\n| {} \\ {} | {} | Total |\n|{}|\n",
                        c.row_variable,
                        c.column_variable,
                        c.column_levels.join(" | "),
                        vec!["---"; c.column_levels.len() + 2].join("|")
                    ));
                    for (lvl, row) in c.row_levels.iter().zip(&c.counts) {
                        let cells: Vec<String> = row.iter().map(|v| v.to_string()).collect();
                        out.push_str(&format!(
                            "| {lvl} | {} | {} |\n",
                            cells.join(" | "),
                            row.iter().sum::<usize>()
                        ));
                    }
                }
                if !checks.is_empty() {
                    out.push_str("\nAssumption checks and alternatives (not adjusted):\n\n");
                    for c in checks {
                        out.push_str(&format!(
                            "- {}: {} = {}, p = {}\n",
                            c.test,
                            c.statistic_name,
                            num(c.statistic),
                            format_p_exact(c.p_value)
                        ));
                    }
                }
            }
            AnalysisOutput::Correlation { pairs, .. } => {
                out.push_str("| Variable A | Variable B | Coefficient (95% CI) | p | Adjusted p | n |\n|---|---|---|---|---|---|\n");
                for c in pairs {
                    let t = &c.result;
                    out.push_str(&format!(
                        "| {} | {} | {} | {} | {} | {} |\n",
                        c.a,
                        c.b,
                        t.estimate.as_ref().map(estimate_md).unwrap_or_default(),
                        format_p_exact(t.p_value),
                        t.p_adjusted.map(format_p_exact).unwrap_or_default(),
                        t.n.first().copied().unwrap_or(0)
                    ));
                }
            }
            AnalysisOutput::Tests { tests } => {
                for (name, t) in tests {
                    out.push_str(&format!("### {name}\n\n{}\n", test_markdown(t)));
                }
            }
        }
        if !r.warnings.is_empty() {
            out.push('\n');
            for w in &r.warnings {
                out.push_str(&format!("> {w}\n>\n"));
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Dataset {
        let n = 60;
        let grp: Vec<Option<String>> = (0..n)
            .map(|i| Some(["a", "b", "c"][i % 3].to_string()))
            .collect();
        let x: Vec<Option<f64>> = (0..n)
            .map(|i| Some((i % 3) as f64 * 2.0 + (i as f64 * 0.37).sin()))
            .collect();
        let y: Vec<Option<f64>> = (0..n)
            .map(|i| Some((i as f64 * 0.37).sin() * 3.0 + i as f64 * 0.05))
            .collect();
        let bin1: Vec<Option<String>> = (0..n)
            .map(|i| Some(if i % 4 == 0 { "yes" } else { "no" }.into()))
            .collect();
        let bin2: Vec<Option<String>> = (0..n)
            .map(|i| Some(if i % 5 == 0 { "yes" } else { "no" }.into()))
            .collect();
        Dataset::new(
            vec![
                "grp".into(),
                "x".into(),
                "y".into(),
                "b1".into(),
                "b2".into(),
            ],
            vec![
                Column::Categorical(grp),
                Column::Numeric(x),
                Column::Numeric(y),
                Column::Categorical(bin1),
                Column::Categorical(bin2),
            ],
            (0..n).collect(),
        )
        .unwrap()
    }

    #[test]
    fn plan_runs_every_analysis_and_adjusts() {
        let plan: AnalysisPlan = serde_json::from_value(serde_json::json!({
            "adjustment": "holm",
            "analyses": [
                { "type": "table_one", "group": "grp" },
                { "type": "compare_groups", "variable": "x", "group": "grp" },
                { "type": "paired", "first": "x", "second": "y", "method": "wilcoxon" },
                { "type": "one_sample", "variable": "x", "mu": 2.0 },
                { "type": "association", "row": "b1", "column": "b2" },
                { "type": "mcnemar", "first": "b1", "second": "b2" },
                { "type": "correlation", "variables": ["x", "y"], "method": "spearman" },
                { "type": "normality", "variables": ["x"], "group": "grp" },
                { "type": "equal_variances", "variable": "x", "group": "grp" },
                { "type": "proportion", "variable": "b1", "level": "yes", "p0": 0.3 },
                { "type": "goodness_of_fit", "variable": "grp", "proportions": {"a": 0.3, "b": 0.3, "c": 0.4} },
                { "type": "compare_groups", "variable": "b1", "group": "grp" }
            ]
        }))
        .unwrap();
        let (res, steps) = run_plan(&data(), &plan);
        assert_eq!(
            res.len(),
            11,
            "the categorical compare_groups fails cleanly"
        );
        assert_eq!(steps.len(), 13, "12 analyses plus the adjustment step");
        assert!(steps[11].warnings[0].contains("categorical"));
        assert!(steps.iter().take(11).all(|s| !s.implementation.is_empty()));
        for s in &steps {
            for i in &s.implementation {
                assert!(!i.source.starts_with("// source markers"), "{}", i.function);
            }
        }
        // Every non-Table-1 test has an adjusted p ≥ its raw p.
        let mut res = res;
        for t in adjustable(&mut res) {
            assert!(t.p_adjusted.unwrap() >= t.p_value);
        }
        match &res[4].output {
            AnalysisOutput::Test {
                measures, table, ..
            } => {
                assert_eq!(measures.len(), 3);
                assert_eq!(table.as_ref().unwrap().counts.len(), 2);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn signal_outputs_round_trip_through_json() {
        let e = crate::signal::synthetic_ecg(250.0, 70.0, (66.0, 80.0), 0.25, 7);
        let n = e.ecg.len();
        let mut rr: Vec<Option<f64>> = e.rr_ms.iter().map(|&v| Some(v)).collect();
        rr.resize(n, None);
        let d = Dataset::new(
            vec!["ecg".into(), "resp".into(), "rr".into()],
            vec![
                Column::Numeric(e.ecg.iter().map(|&v| Some(v)).collect()),
                Column::Numeric(e.respiration.iter().map(|&v| Some(v)).collect()),
                Column::Numeric(rr),
            ],
            (0..n).collect(),
        )
        .unwrap();
        let plan: AnalysisPlan = serde_json::from_value(serde_json::json!({
            "adjustment": "holm",
            "analyses": [
                { "type": "filter", "signal": "ecg", "fs": 250.0, "kind": "bandstop", "low": 48.0, "high": 52.0 },
                { "type": "spectrum", "signal": "resp", "fs": 250.0, "segment_seconds": 20.0 },
                { "type": "spectrogram", "signal": "ecg", "fs": 250.0, "max_frequency": 40.0 },
                { "type": "ecg", "signal": "ecg", "fs": 250.0 },
                { "type": "hrv", "rr": "rr" },
                { "type": "autocorrelation", "signal": "rr", "max_lag": 20 },
                { "type": "change_points", "signal": "rr" }
            ]
        }))
        .unwrap();
        let (res, _) = run_plan(&d, &plan);
        assert_eq!(res.len(), 7);
        for r in &res {
            let v = serde_json::to_value(r).unwrap();
            let back: AnalysisResult = serde_json::from_value(v.clone())
                .unwrap_or_else(|err| panic!("{}: {err}", r.title));
            assert_eq!(serde_json::to_value(&back).unwrap(), v, "{}", r.title);
        }
        let v = serde_json::to_value(&res[0]).unwrap();
        assert_eq!(v["output"]["kind"], "filter");
        assert_eq!(v["output"]["filter_kind"], "bandstop");
    }
}
