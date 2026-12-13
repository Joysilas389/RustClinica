//! The Statistical Studio from Rust: Table 1 and hypothesis tests on a study's data.

use crate::study::Study;
use rustclinica_core::Result;
use rustclinica_engine::statistics::{StatisticsCleaning, StatisticsConfig, StatisticsReport};
use rustclinica_stats::analysis::{
    AnalysisOutput, AnalysisPlan, AnalysisResult, AnalysisSpec, AssociationMethod,
    CorrelationMethod, GroupMethod, PairedMethod,
};
use rustclinica_stats::diagnostic::{
    BlandAltmanResult, BlandAltmanSpec, DiagnosticResult, DiagnosticSpec, Direction, IccResult,
    IccSpec, KappaResult, KappaSpec, KappaWeights, RocResult, RocSpec,
};
use rustclinica_stats::regression::{Family, RegressionResult, RegressionSpec};
use rustclinica_stats::signal::{ChangeCost, Detrend, FilterKind, Hrv};
use rustclinica_stats::signal_analysis::{
    AutocorrelationResult, AutocorrelationSpec, ChangePointResult, ChangePointSpec, EcgResult,
    EcgSpec, FilterResult, FilterSpec, HrvSpec, SpectrogramResult, SpectrogramSpec, SpectrumMethod,
    SpectrumResult, SpectrumSpec,
};
use rustclinica_stats::survival::{
    CoxResult, CoxSpec, LogRankWeight, SurvivalResult, SurvivalSpec,
};
use rustclinica_stats::table_one::{
    format_p, render, to_markdown, TableFormat, TableOne, TableOneSpec,
};
use rustclinica_stats::tests::{Adjustment, TestResult};
use std::fmt::Write;

/// Constructors for the analyses a plan can contain.
pub struct Analysis;

impl Analysis {
    /// Table 1 by `group` (all columns except the group and identifiers).
    pub fn table_one(group: &str) -> AnalysisSpec {
        AnalysisSpec::TableOne(TableOneSpec {
            group: Some(group.into()),
            variables: vec![],
            exclude: vec![],
            nonnormal: vec![],
            normal: vec![],
            tests: true,
            smd: true,
        })
    }

    /// A numeric variable across the groups of `group`, choosing the test automatically
    /// (Welch's t / Welch's ANOVA, or Mann–Whitney / Kruskal–Wallis) by a recorded rule.
    pub fn compare(variable: &str, group: &str) -> AnalysisSpec {
        Self::compare_with(variable, group, GroupMethod::Auto)
    }

    /// A numeric variable across groups with a named test.
    pub fn compare_with(variable: &str, group: &str, method: GroupMethod) -> AnalysisSpec {
        AnalysisSpec::CompareGroups {
            variable: variable.into(),
            group: group.into(),
            method,
        }
    }

    /// Two measurements on the same patients (paired t-test or Wilcoxon signed-rank).
    pub fn paired(first: &str, second: &str, method: PairedMethod) -> AnalysisSpec {
        AnalysisSpec::Paired {
            first: first.into(),
            second: second.into(),
            method,
        }
    }

    /// A numeric variable against a reference value.
    pub fn one_sample(variable: &str, mu: f64, method: PairedMethod) -> AnalysisSpec {
        AnalysisSpec::OneSample {
            variable: variable.into(),
            mu,
            method,
        }
    }

    /// Two categorical variables: chi-square, or Fisher's exact test for sparse 2×2 tables,
    /// with risk difference, risk ratio and odds ratio for 2×2 tables.
    pub fn association(row: &str, column: &str) -> AnalysisSpec {
        AnalysisSpec::Association {
            row: row.into(),
            column: column.into(),
            method: AssociationMethod::Auto,
        }
    }

    /// Two binary variables on the same patients (McNemar's test).
    pub fn mcnemar(first: &str, second: &str) -> AnalysisSpec {
        AnalysisSpec::Mcnemar {
            first: first.into(),
            second: second.into(),
        }
    }

    /// Pairwise correlations.
    pub fn correlation<I, S>(variables: I, method: CorrelationMethod) -> AnalysisSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        AnalysisSpec::Correlation {
            variables: variables.into_iter().map(Into::into).collect(),
            method,
        }
    }

    /// Shapiro–Wilk normality tests.
    pub fn normality<I, S>(variables: I) -> AnalysisSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        AnalysisSpec::Normality {
            variables: variables.into_iter().map(Into::into).collect(),
            group: None,
        }
    }

    /// Brown–Forsythe test of equal variances across groups.
    pub fn equal_variances(variable: &str, group: &str) -> AnalysisSpec {
        AnalysisSpec::EqualVariances {
            variable: variable.into(),
            group: group.into(),
        }
    }

    /// Exact binomial test of the proportion with `variable = level` against `p0`.
    pub fn proportion(variable: &str, level: &str, p0: f64) -> AnalysisSpec {
        AnalysisSpec::Proportion {
            variable: variable.into(),
            level: level.into(),
            p0,
        }
    }

    /// A regression of `outcome` on `predictors` (categorical predictors are
    /// dummy-coded against their first level). Customise the returned
    /// [`RegressionSpec`] for a reference level, an exposure or forced categories.
    pub fn regression<I, S>(family: Family, outcome: &str, predictors: I) -> RegressionSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        RegressionSpec {
            outcome: outcome.into(),
            predictors: predictors.into_iter().map(Into::into).collect(),
            family,
            positive_level: None,
            exposure: None,
            categorical: vec![],
            reference: Default::default(),
        }
    }

    /// Linear regression (ordinary least squares).
    pub fn linear<I, S>(outcome: &str, predictors: I) -> AnalysisSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        AnalysisSpec::Regression(Self::regression(Family::Linear, outcome, predictors))
    }

    /// Logistic regression for a binary outcome; `event` is the outcome value counted as the event.
    pub fn logistic<I, S>(outcome: &str, event: &str, predictors: I) -> AnalysisSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut r = Self::regression(Family::Logistic, outcome, predictors);
        r.positive_level = Some(event.into());
        AnalysisSpec::Regression(r)
    }

    /// Poisson regression for a count, with an optional exposure column (person-time).
    pub fn poisson<I, S>(outcome: &str, predictors: I, exposure: Option<&str>) -> AnalysisSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut r = Self::regression(Family::Poisson, outcome, predictors);
        r.exposure = exposure.map(Into::into);
        AnalysisSpec::Regression(r)
    }

    /// Kaplan–Meier curves of `time` to `event` (the last event value counts
    /// as the event), by `group` with a log-rank test when given. Customise the
    /// returned [`SurvivalSpec`] for weighted tests or survival at fixed times.
    pub fn survival(time: &str, event: &str, group: Option<&str>) -> SurvivalSpec {
        SurvivalSpec {
            time: time.into(),
            event: event.into(),
            event_level: None,
            group: group.map(Into::into),
            weight: LogRankWeight::LogRank,
            times: vec![],
        }
    }

    /// Kaplan–Meier curves by `group` with a log-rank test.
    pub fn kaplan_meier(time: &str, event: &str, group: Option<&str>) -> AnalysisSpec {
        AnalysisSpec::KaplanMeier(Self::survival(time, event, group))
    }

    /// Accuracy of a binary index `test` against a binary `reference` standard (the last
    /// value of each counts as positive). Customise the returned [`DiagnosticSpec`] for a
    /// numeric test's threshold, other positive values or a target prevalence.
    pub fn diagnostic(test: &str, reference: &str) -> DiagnosticSpec {
        DiagnosticSpec {
            test: test.into(),
            reference: reference.into(),
            test_positive: None,
            threshold: None,
            direction: Direction::Higher,
            reference_positive: None,
            prevalence: None,
        }
    }

    /// Accuracy of a numeric test read as positive at or above `threshold`.
    pub fn accuracy_at(test: &str, threshold: f64, reference: &str) -> AnalysisSpec {
        let mut s = Self::diagnostic(test, reference);
        s.threshold = Some(threshold);
        AnalysisSpec::Diagnostic(s)
    }

    /// ROC curves and AUCs of numeric `markers` (higher values pointing to disease), with
    /// DeLong comparisons when there are several.
    pub fn roc<I, S>(reference: &str, markers: I) -> AnalysisSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        AnalysisSpec::Roc(RocSpec {
            reference: reference.into(),
            reference_positive: None,
            markers: markers.into_iter().map(Into::into).collect(),
            directions: vec![],
        })
    }

    /// Cohen's kappa between two raters: unweighted, or linear or quadratic for ordered scales.
    pub fn kappa(a: &str, b: &str, weights: KappaWeights) -> AnalysisSpec {
        AnalysisSpec::Kappa(KappaSpec {
            a: a.into(),
            b: b.into(),
            weights,
            levels: vec![],
        })
    }

    /// Bland–Altman agreement of method `a` with method `b` (differences a − b).
    pub fn bland_altman(a: &str, b: &str) -> AnalysisSpec {
        AnalysisSpec::BlandAltman(BlandAltmanSpec {
            a: a.into(),
            b: b.into(),
            relative: false,
        })
    }

    /// Intraclass correlation across rater columns (one row per subject).
    pub fn icc<I, S>(raters: I) -> AnalysisSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        AnalysisSpec::Icc(IccSpec {
            raters: raters.into_iter().map(Into::into).collect(),
        })
    }

    /// A Butterworth filter (order 4, zero phase) on a signal sampled at `fs` Hz. Low-pass
    /// uses `high`, high-pass uses `low`, band filters use both.
    pub fn filter(
        signal: &str,
        fs: f64,
        kind: FilterKind,
        low: Option<f64>,
        high: Option<f64>,
    ) -> FilterSpec {
        FilterSpec {
            signal: signal.into(),
            fs,
            kind,
            low,
            high,
            order: 4,
            zero_phase: true,
        }
    }

    /// Welch power spectral density (4-second Hann segments, 50% overlap); add bands to the
    /// returned spec.
    pub fn spectrum(signal: &str, fs: f64) -> SpectrumSpec {
        SpectrumSpec {
            signal: signal.into(),
            fs,
            method: SpectrumMethod::Welch,
            segment_seconds: 4.0,
            overlap: 0.5,
            detrend: Detrend::Constant,
            bands: Vec::new(),
        }
    }

    /// Spectrogram with 2-second segments and 50% overlap.
    pub fn spectrogram(signal: &str, fs: f64) -> AnalysisSpec {
        AnalysisSpec::Spectrogram(SpectrogramSpec {
            signal: signal.into(),
            fs,
            segment_seconds: 2.0,
            overlap: 0.5,
            max_frequency: None,
        })
    }

    /// R peaks, heart rate variability and heart-rate change points from an ECG column.
    pub fn ecg(signal: &str, fs: f64) -> AnalysisSpec {
        AnalysisSpec::Ecg(EcgSpec {
            signal: signal.into(),
            fs,
            rate_changes: true,
        })
    }

    /// Heart rate variability from a column of RR intervals in milliseconds.
    pub fn hrv(rr: &str) -> AnalysisSpec {
        AnalysisSpec::Hrv(HrvSpec { rr: rr.into() })
    }

    /// Autocorrelation up to `max_lag` with the Ljung–Box test.
    pub fn autocorrelation(signal: &str, max_lag: usize) -> AnalysisSpec {
        AnalysisSpec::Autocorrelation(AutocorrelationSpec {
            signal: signal.into(),
            max_lag,
            fs: None,
        })
    }

    /// Change points in the mean by PELT, with the default penalty; set `cost`, `penalty`,
    /// `min_size` or `fs` on the returned spec.
    pub fn change_points(signal: &str) -> ChangePointSpec {
        ChangePointSpec {
            signal: signal.into(),
            fs: None,
            cost: ChangeCost::Mean,
            penalty: None,
            min_size: 5,
        }
    }

    /// Cox proportional-hazards regression of `time` to `event` on `predictors`
    /// (Efron ties), with the proportional-hazards check.
    pub fn cox<I, S>(time: &str, event: &str, predictors: I) -> AnalysisSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        AnalysisSpec::Cox(CoxSpec {
            time: time.into(),
            event: event.into(),
            event_level: None,
            predictors: predictors.into_iter().map(Into::into).collect(),
            categorical: vec![],
            reference: Default::default(),
        })
    }
}

/// The result of a statistics plan, with its complete reproducible report.
#[derive(Debug, Clone)]
pub struct Statistics {
    report: StatisticsReport,
}

impl Statistics {
    pub(crate) fn new(report: StatisticsReport) -> Self {
        Self { report }
    }

    /// The complete report (results, GlassBox trace, hashes).
    pub fn report(&self) -> &StatisticsReport {
        &self.report
    }

    pub fn results(&self) -> &[AnalysisResult] {
        &self.report.results
    }

    /// The first Table 1 in the plan, if any.
    pub fn table_one(&self) -> Option<&TableOne> {
        self.report.results.iter().find_map(|r| match &r.output {
            AnalysisOutput::TableOne(t) => Some(t),
            _ => None,
        })
    }

    /// The first Table 1 as Markdown.
    pub fn table_one_markdown(&self) -> Option<String> {
        self.table_one().map(to_markdown)
    }

    /// The first Table 1 in a publication format: Markdown, Word-ready HTML,
    /// LaTeX (booktabs) or CSV.
    pub fn table_one_as(&self, format: TableFormat) -> Option<String> {
        self.table_one().map(|t| render(t, format))
    }

    /// The whole report as Markdown: provenance (report id, dataset and results
    /// hashes, engine version), then every result.
    pub fn markdown(&self) -> String {
        rustclinica_engine::statistics_markdown(&self.report)
    }

    /// Every fitted regression model in the plan, with its title.
    pub fn models(&self) -> Vec<(String, &RegressionResult)> {
        self.report
            .results
            .iter()
            .filter_map(|r| match &r.output {
                AnalysisOutput::Regression(m) => Some((r.title.clone(), m)),
                _ => None,
            })
            .collect()
    }

    /// Every Kaplan–Meier analysis in the plan, with its title.
    pub fn survival(&self) -> Vec<(String, &SurvivalResult)> {
        self.report
            .results
            .iter()
            .filter_map(|r| match &r.output {
                AnalysisOutput::Survival(m) => Some((r.title.clone(), m)),
                _ => None,
            })
            .collect()
    }

    /// Every Cox model in the plan, with its title.
    pub fn cox_models(&self) -> Vec<(String, &CoxResult)> {
        self.report
            .results
            .iter()
            .filter_map(|r| match &r.output {
                AnalysisOutput::Cox(m) => Some((r.title.clone(), m)),
                _ => None,
            })
            .collect()
    }

    /// Every diagnostic accuracy analysis in the plan, with its title.
    pub fn accuracy(&self) -> Vec<(String, &DiagnosticResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Diagnostic(m) => Some(m),
            _ => None,
        })
    }

    /// Every ROC analysis in the plan, with its title.
    pub fn rocs(&self) -> Vec<(String, &RocResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Roc(m) => Some(m),
            _ => None,
        })
    }

    /// Every kappa in the plan, with its title.
    pub fn kappas(&self) -> Vec<(String, &KappaResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Kappa(m) => Some(m),
            _ => None,
        })
    }

    /// Every Bland–Altman analysis in the plan, with its title.
    pub fn bland_altman(&self) -> Vec<(String, &BlandAltmanResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::BlandAltman(m) => Some(m),
            _ => None,
        })
    }

    /// Every ICC analysis in the plan, with its title.
    pub fn iccs(&self) -> Vec<(String, &IccResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Icc(m) => Some(m),
            _ => None,
        })
    }

    /// Every filter in the plan, with its title.
    pub fn filters(&self) -> Vec<(String, &FilterResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Filter(m) => Some(m),
            _ => None,
        })
    }

    /// Every power spectrum in the plan, with its title.
    pub fn spectra(&self) -> Vec<(String, &SpectrumResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Spectrum(m) => Some(m),
            _ => None,
        })
    }

    /// Every spectrogram in the plan, with its title.
    pub fn spectrograms(&self) -> Vec<(String, &SpectrogramResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Spectrogram(m) => Some(m),
            _ => None,
        })
    }

    /// Every ECG analysis in the plan, with its title.
    pub fn ecgs(&self) -> Vec<(String, &EcgResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Ecg(m) => Some(m),
            _ => None,
        })
    }

    /// Every heart rate variability result (from RR columns and from ECGs), with its title.
    pub fn hrvs(&self) -> Vec<(String, &Hrv)> {
        self.outputs(|o| match o {
            AnalysisOutput::Hrv(m) => Some(m),
            AnalysisOutput::Ecg(m) => Some(&m.hrv),
            _ => None,
        })
    }

    /// Every autocorrelation in the plan, with its title.
    pub fn autocorrelations(&self) -> Vec<(String, &AutocorrelationResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::Autocorrelation(m) => Some(m),
            _ => None,
        })
    }

    /// Every change-point analysis in the plan, with its title.
    pub fn change_points(&self) -> Vec<(String, &ChangePointResult)> {
        self.outputs(|o| match o {
            AnalysisOutput::ChangePoints(m) => Some(m),
            _ => None,
        })
    }

    fn outputs<'a, T>(
        &'a self,
        f: impl Fn(&'a AnalysisOutput) -> Option<&'a T>,
    ) -> Vec<(String, &'a T)> {
        self.report
            .results
            .iter()
            .filter_map(|r| f(&r.output).map(|m| (r.title.clone(), m)))
            .collect()
    }

    /// Every test in the plan with its title, including log-rank tests and DeLong comparisons
    /// (Table 1 tests, models and agreement statistics excluded).
    pub fn tests(&self) -> Vec<(String, &TestResult)> {
        let mut out = Vec::new();
        for r in &self.report.results {
            match &r.output {
                AnalysisOutput::Test { test, .. } => out.push((r.title.clone(), test)),
                AnalysisOutput::Correlation { pairs, .. } => {
                    for p in pairs {
                        out.push((format!("{} × {}", p.a, p.b), &p.result));
                    }
                }
                AnalysisOutput::Tests { tests } => {
                    for (n, t) in tests {
                        out.push((n.clone(), t));
                    }
                }
                AnalysisOutput::Survival(s) => {
                    if let Some(t) = &s.test {
                        out.push((r.title.clone(), t));
                    }
                }
                AnalysisOutput::Roc(m) => {
                    for c in &m.comparisons {
                        out.push((format!("AUC {} vs {}", c.a, c.b), &c.test));
                    }
                }
                AnalysisOutput::Autocorrelation(m) => out.push((r.title.clone(), &m.ljung_box)),
                AnalysisOutput::Filter(_)
                | AnalysisOutput::Spectrum(_)
                | AnalysisOutput::Spectrogram(_)
                | AnalysisOutput::Ecg(_)
                | AnalysisOutput::Hrv(_)
                | AnalysisOutput::ChangePoints(_) => {}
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

    /// One line per test: name, statistic, p-value (adjusted when requested), estimate.
    pub fn summary(&self) -> String {
        let mut s = String::new();
        for (title, t) in self.tests() {
            let _ = write!(
                s,
                "{title}: {} {} = {:.3}, {}",
                t.test,
                t.statistic_name,
                t.statistic,
                p_text("p", t.p_value)
            );
            if let Some(a) = t.p_adjusted {
                let _ = write!(s, " ({})", p_text("adjusted p", a));
            }
            if let Some(e) = &t.estimate {
                let _ = write!(s, "; {} {:.3}", e.name, e.value);
                if let Some((lo, hi)) = e.ci {
                    let _ = write!(s, " (95% CI {lo:.3} to {hi:.3})");
                }
            }
            s.push('\n');
        }
        s
    }

    /// Warnings from every step (automatic test choices, dropped rows, failures).
    pub fn warnings(&self) -> Vec<String> {
        self.report
            .trace
            .steps
            .iter()
            .flat_map(|s| s.warnings.iter().map(move |w| format!("{}: {w}", s.title)))
            .collect()
    }
}

/// A p-value as text for reports: `"p = 0.012"` or `"p < 0.001"`, with `name` as the label.
pub fn p_text(name: &str, p: f64) -> String {
    let f = format_p(p);
    match f.strip_prefix('<') {
        Some(v) => format!("{name} < {v}"),
        None => format!("{name} = {f}"),
    }
}

impl Study {
    fn statistics_cleaning(&self) -> StatisticsCleaning {
        let c = self.config();
        StatisticsCleaning {
            drop_duplicates: c.drop_duplicates,
            id_columns: c.id_columns.clone(),
            plausibility_rules: c.plausibility_rules.clone(),
            implausible_action: c.implausible_action,
        }
    }

    /// Table 1 by the study's outcome, describing its features, after the study's
    /// cleaning rules (duplicates, plausibility).
    pub fn table_one(&self) -> Result<Statistics> {
        let c = self.config();
        self.statistics(
            [AnalysisSpec::TableOne(TableOneSpec {
                group: Some(c.target.clone()),
                variables: c.features.clone(),
                exclude: c.id_columns.clone(),
                nonnormal: vec![],
                normal: vec![],
                tests: true,
                smd: true,
            })],
            Adjustment::None,
        )
    }

    /// Run analyses on the study's data after its cleaning rules, adjusting
    /// p-values across the plan with `adjustment`.
    pub fn statistics(
        &self,
        analyses: impl IntoIterator<Item = AnalysisSpec>,
        adjustment: Adjustment,
    ) -> Result<Statistics> {
        let cfg = StatisticsConfig {
            cleaning: Some(self.statistics_cleaning()),
            plan: AnalysisPlan {
                analyses: analyses.into_iter().collect(),
                adjustment,
            },
        };
        rustclinica_engine::analyze_source(self.source(), &cfg).map(Statistics::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_one_and_tests_from_a_study() {
        let study = Study::from_csv(&crate::sample_dataset())
            .unwrap()
            .outcome("outcome", "1")
            .unwrap()
            .id_columns(["patient_id"])
            .unwrap();
        let t1 = study.table_one().unwrap();
        let md = t1.table_one_markdown().unwrap();
        assert!(md.contains("lactate"));
        assert!(!md.contains("patient_id"));
        let s = study
            .statistics(
                [
                    Analysis::compare("lactate", "outcome"),
                    Analysis::association("diabetes", "outcome"),
                    Analysis::correlation(["age", "creatinine"], CorrelationMethod::Spearman),
                ],
                Adjustment::Holm,
            )
            .unwrap();
        assert_eq!(s.tests().len(), 3);
        assert!(s.summary().contains("adjusted"));
        assert!(s.warnings().iter().any(|w| w.contains("Automatic choice")));
    }
}
