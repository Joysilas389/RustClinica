//! Sample size and power.
//!
//! Each calculation solves for one of three quantities, given the other two: the sample
//! size for a target power, the power at a given sample size, or the smallest effect
//! detectable with a given sample size and power.
//!
//! * **Means:** two independent groups (any allocation ratio), paired, and one sample, with
//!   exact power from the noncentral t distribution.
//! * **Proportions:** two independent groups (pooled normal approximation, Fleiss, or
//!   Cohen's arcsine h) and one proportion against a reference value (score test).
//! * **One-way ANOVA** across k balanced groups, exact power from the noncentral F
//!   distribution with Cohen's f.
//! * **Correlation** against a null value, by Fisher's z.
//! * **Survival:** the number of events for a log-rank test or Cox model at a hazard ratio
//!   (Schoenfeld or Freedman), turned into participants through the event probabilities.
//! * **ROC AUC** against a null AUC, with the Hanley–McNeil variance.
//! * **Diagnostic precision:** participants needed to estimate sensitivity and specificity
//!   to a stated confidence-interval half-width (Buderer).
//!
//! Sample sizes are solved on a continuous scale, then rounded up per group; the power is
//! then recomputed at the rounded sizes, and the total is inflated for expected dropout.

use crate::dist::{f_quantile, ncf_sf, nct_cdf, normal_cdf, normal_quantile, t_quantile};
use crate::regression::fmt_num;
use crate::table_one::{render_grid, TableFormat};
use crate::tests::Estimate;
use rustclinica_core::math::{asin, atanh, ln};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};

type Res<T> = std::result::Result<T, String>;

/// One- or two-sided test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sided {
    #[default]
    TwoSided,
    /// One-sided, in the direction of the stated effect.
    OneSided,
}

/// What to solve for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SolveFor {
    #[default]
    SampleSize,
    Power,
    /// The smallest detectable effect, moving the design's main effect away from the null.
    Effect,
}

/// Test behind a comparison of two proportions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProportionMethod {
    /// Normal approximation with the pooled variance under the null (Fleiss), no
    /// continuity correction: the chi-square test.
    #[default]
    Pooled,
    /// Cohen's h, the arcsine-transformed difference.
    Arcsine,
}

/// Events formula for survival.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurvivalMethod {
    /// Schoenfeld (1983), on the log hazard ratio.
    #[default]
    Schoenfeld,
    /// Freedman (1982), as in lifelines.
    Freedman,
}

fn one() -> f64 {
    1.0
}
fn half() -> f64 {
    0.5
}
fn alpha_default() -> f64 {
    0.05
}
fn power_default() -> f64 {
    0.8
}

/// The study design and the effect to detect. Group 2 is `ratio` times the size of group 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "design", rename_all = "snake_case")]
pub enum PowerDesign {
    /// Two independent means, t-test.
    TwoMeans {
        difference: f64,
        sd: f64,
        #[serde(default = "one")]
        ratio: f64,
    },
    /// Paired means, paired t-test on the differences.
    PairedMeans { difference: f64, sd_difference: f64 },
    /// One mean against a reference value, one-sample t-test.
    OneMean { difference: f64, sd: f64 },
    /// Two independent proportions; `p1` is group 1 (control), `p2` group 2.
    TwoProportions {
        p1: f64,
        p2: f64,
        #[serde(default = "one")]
        ratio: f64,
        #[serde(default)]
        method: ProportionMethod,
    },
    /// One proportion against a reference value `p0`.
    OneProportion { p0: f64, p1: f64 },
    /// One-way ANOVA: the expected group means and the common within-group SD.
    Anova { means: Vec<f64>, sd: f64 },
    /// A correlation coefficient against `r0` (default 0).
    Correlation {
        r: f64,
        #[serde(default)]
        r0: f64,
    },
    /// Log-rank test or Cox model. `hazard_ratio` is group 2 against group 1; the event
    /// probabilities are the shares of each group expected to have the event during the study.
    Survival {
        hazard_ratio: f64,
        event_probability_1: f64,
        event_probability_2: f64,
        #[serde(default = "one")]
        ratio: f64,
        #[serde(default)]
        method: SurvivalMethod,
    },
    /// An AUC against `auc0` (default 0.5). Group 1 has the condition; `ratio` is the
    /// number without the condition per participant with it.
    Auc {
        auc: f64,
        #[serde(default = "half")]
        auc0: f64,
        #[serde(default = "one")]
        ratio: f64,
    },
    /// Precision of sensitivity and specificity: the confidence interval (level 1 − α)
    /// half-width `half_width` at the expected values and prevalence.
    DiagnosticPrecision {
        sensitivity: f64,
        specificity: f64,
        prevalence: f64,
        half_width: f64,
    },
}

/// One sample size or power calculation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerSpec {
    #[serde(flatten)]
    pub design: PowerDesign,
    #[serde(default)]
    pub solve_for: SolveFor,
    #[serde(default = "alpha_default")]
    pub alpha: f64,
    #[serde(default)]
    pub sided: Sided,
    /// Target power, when solving for the sample size or the effect.
    #[serde(default = "power_default")]
    pub power: f64,
    /// Total analysable participants, when solving for power or the effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<usize>,
    /// Expected proportion lost to follow-up, used to inflate the enrolment target.
    #[serde(default)]
    pub dropout: f64,
}

impl PowerSpec {
    /// A sample-size calculation at α = 0.05 (two-sided), 80% power, no dropout.
    pub fn new(design: PowerDesign) -> Self {
        PowerSpec {
            design,
            solve_for: SolveFor::SampleSize,
            alpha: 0.05,
            sided: Sided::TwoSided,
            power: 0.8,
            n: None,
            dropout: 0.0,
        }
    }
}

/// A group and its size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupSize {
    pub name: String,
    pub n: usize,
}

/// The answer to a [`PowerSpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerResult {
    pub design: String,
    pub test: String,
    pub solve_for: SolveFor,
    pub alpha: f64,
    pub sided: Sided,
    /// The target power (solving for size or effect) or the computed power.
    pub power: f64,
    /// Power at the rounded group sizes, when power applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub achieved_power: Option<f64>,
    /// The sample size on a continuous scale, before rounding (total).
    pub n_exact: f64,
    pub groups: Vec<GroupSize>,
    pub n_total: usize,
    pub dropout: f64,
    /// Participants to enrol, allowing for dropout.
    pub n_enrol: usize,
    /// Survival: expected events at the rounded sizes (the quantity that drives power).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<f64>,
    /// The effect, as given or solved, and its standardised form.
    pub effect: Vec<Estimate>,
    /// Power against total sample size, at this effect (empty for precision designs).
    pub curve: Vec<(f64, f64)>,
    /// A sentence for the methods section of a protocol or paper.
    pub statement: String,
    pub notes: Vec<String>,
}

fn est(name: &str, value: f64) -> Estimate {
    Estimate {
        name: name.into(),
        value,
        ci: None,
    }
}

fn short(v: f64) -> String {
    if !v.is_finite() {
        return fmt_num(v);
    }
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" {
        "0".into()
    } else {
        t.into()
    }
}

fn pct(v: f64) -> String {
    let t = format!("{:.1}", 100.0 * v);
    t.trim_end_matches(".0").to_string() + "%"
}

fn prob(name: &str, p: f64) -> Res<()> {
    if p > 0.0 && p < 1.0 {
        Ok(())
    } else {
        Err(format!("{name} must be between 0 and 1"))
    }
}

fn positive(name: &str, v: f64) -> Res<()> {
    if v > 0.0 && v.is_finite() {
        Ok(())
    } else {
        Err(format!("{name} must be positive"))
    }
}

impl PowerDesign {
    fn validate(&self) -> Res<()> {
        match self {
            PowerDesign::TwoMeans { sd, ratio, .. } => {
                positive("the standard deviation", *sd)?;
                positive("the allocation ratio", *ratio)
            }
            PowerDesign::PairedMeans { sd_difference, .. } => {
                positive("the SD of the differences", *sd_difference)
            }
            PowerDesign::OneMean { sd, .. } => positive("the standard deviation", *sd),
            PowerDesign::TwoProportions { p1, p2, ratio, .. } => {
                prob("p1", *p1)?;
                prob("p2", *p2)?;
                positive("the allocation ratio", *ratio)
            }
            PowerDesign::OneProportion { p0, p1 } => {
                prob("p0", *p0)?;
                prob("p1", *p1)
            }
            PowerDesign::Anova { means, sd } => {
                if means.len() < 2 {
                    return Err("ANOVA needs at least two group means".into());
                }
                if means.iter().any(|m| !m.is_finite()) {
                    return Err("the group means must be numbers".into());
                }
                positive("the standard deviation", *sd)
            }
            PowerDesign::Correlation { r, r0 } => {
                if r.abs() >= 1.0 || r0.abs() >= 1.0 {
                    return Err("correlations must be between −1 and 1".into());
                }
                Ok(())
            }
            PowerDesign::Survival {
                hazard_ratio,
                event_probability_1,
                event_probability_2,
                ratio,
                ..
            } => {
                positive("the hazard ratio", *hazard_ratio)?;
                prob("the event probability in group 1", *event_probability_1)?;
                prob("the event probability in group 2", *event_probability_2)?;
                positive("the allocation ratio", *ratio)
            }
            PowerDesign::Auc { auc, auc0, ratio } => {
                prob("the AUC", *auc)?;
                prob("the null AUC", *auc0)?;
                positive(
                    "the ratio of participants without to with the condition",
                    *ratio,
                )
            }
            PowerDesign::DiagnosticPrecision {
                sensitivity,
                specificity,
                prevalence,
                half_width,
            } => {
                prob("the sensitivity", *sensitivity)?;
                prob("the specificity", *specificity)?;
                prob("the prevalence", *prevalence)?;
                if !(*half_width > 0.0 && *half_width < 0.5) {
                    return Err("the half-width must be between 0 and 0.5".into());
                }
                Ok(())
            }
        }
    }

    /// Group names and each group's size relative to group 1.
    fn shape(&self) -> Vec<(String, f64)> {
        match self {
            PowerDesign::TwoMeans { ratio, .. } | PowerDesign::TwoProportions { ratio, .. } => {
                vec![("Group 1".into(), 1.0), ("Group 2".into(), *ratio)]
            }
            PowerDesign::Survival { ratio, .. } => vec![
                ("Group 1 (reference)".into(), 1.0),
                ("Group 2".into(), *ratio),
            ],
            PowerDesign::Auc { ratio, .. } => vec![
                ("With the condition".into(), 1.0),
                ("Without the condition".into(), *ratio),
            ],
            PowerDesign::PairedMeans { .. } => vec![("Pairs".into(), 1.0)],
            PowerDesign::OneMean { .. }
            | PowerDesign::OneProportion { .. }
            | PowerDesign::Correlation { .. } => vec![("Participants".into(), 1.0)],
            PowerDesign::Anova { means, .. } => (1..=means.len())
                .map(|i| (format!("Group {i}"), 1.0))
                .collect(),
            PowerDesign::DiagnosticPrecision { .. } => vec![("Participants".into(), 1.0)],
        }
    }

    /// The smallest group-1 size the test is defined for.
    fn min_n1(&self) -> f64 {
        let rel: f64 = self.shape().iter().map(|g| g.1).sum();
        match self {
            // At least one residual degree of freedom.
            PowerDesign::TwoMeans { .. } => 3.0 / rel,
            PowerDesign::PairedMeans { .. } | PowerDesign::OneMean { .. } => 2.0,
            PowerDesign::Anova { means, .. } => 1.0 + 1.0 / means.len() as f64,
            PowerDesign::Correlation { .. } => 4.0,
            _ => 1e-3,
        }
    }

    fn name(&self) -> String {
        match self {
            PowerDesign::TwoMeans { .. } => "Two independent means".into(),
            PowerDesign::PairedMeans { .. } => "Paired means".into(),
            PowerDesign::OneMean { .. } => "One mean against a reference value".into(),
            PowerDesign::TwoProportions { .. } => "Two independent proportions".into(),
            PowerDesign::OneProportion { .. } => "One proportion against a reference value".into(),
            PowerDesign::Anova { means, .. } => format!("One-way ANOVA, {} groups", means.len()),
            PowerDesign::Correlation { .. } => "Correlation".into(),
            PowerDesign::Survival { .. } => "Time to event, two groups".into(),
            PowerDesign::Auc { .. } => "Area under the ROC curve".into(),
            PowerDesign::DiagnosticPrecision { .. } => {
                "Precision of sensitivity and specificity".into()
            }
        }
    }

    fn test(&self) -> String {
        match self {
            PowerDesign::TwoMeans { .. } => "Two-sample t-test (noncentral t)".into(),
            PowerDesign::PairedMeans { .. } => "Paired t-test (noncentral t)".into(),
            PowerDesign::OneMean { .. } => "One-sample t-test (noncentral t)".into(),
            PowerDesign::TwoProportions {
                method: ProportionMethod::Pooled,
                ..
            } => "Chi-square test, normal approximation with pooled variance (Fleiss)".into(),
            PowerDesign::TwoProportions {
                method: ProportionMethod::Arcsine,
                ..
            } => "Normal approximation on Cohen's h (arcsine)".into(),
            PowerDesign::OneProportion { .. } => "Score test of one proportion".into(),
            PowerDesign::Anova { .. } => "One-way ANOVA F-test (noncentral F)".into(),
            PowerDesign::Correlation { .. } => "Fisher's z test".into(),
            PowerDesign::Survival {
                method: SurvivalMethod::Schoenfeld,
                ..
            } => "Log-rank test or Cox model, Schoenfeld's formula".into(),
            PowerDesign::Survival {
                method: SurvivalMethod::Freedman,
                ..
            } => "Log-rank test, Freedman's formula".into(),
            PowerDesign::Auc { .. } => "z test of the AUC, Hanley–McNeil variance".into(),
            PowerDesign::DiagnosticPrecision { .. } => {
                "Normal-approximation confidence intervals (Buderer)".into()
            }
        }
    }

    fn effects(&self) -> Vec<Estimate> {
        match self {
            PowerDesign::TwoMeans { difference, sd, .. } => vec![
                est("Difference in means", *difference),
                est("Standard deviation", *sd),
                est("Cohen's d", difference / sd),
            ],
            PowerDesign::PairedMeans {
                difference,
                sd_difference,
            } => vec![
                est("Mean difference", *difference),
                est("SD of the differences", *sd_difference),
                est("Cohen's d_z", difference / sd_difference),
            ],
            PowerDesign::OneMean { difference, sd } => vec![
                est("Difference from the reference value", *difference),
                est("Standard deviation", *sd),
                est("Cohen's d", difference / sd),
            ],
            PowerDesign::TwoProportions { p1, p2, .. } => vec![
                est("Proportion in group 1", *p1),
                est("Proportion in group 2", *p2),
                est("Risk difference", p2 - p1),
                est("Risk ratio", p2 / p1),
                est("Odds ratio", (p2 / (1.0 - p2)) / (p1 / (1.0 - p1))),
                est("Cohen's h", cohen_h(*p1, *p2)),
            ],
            PowerDesign::OneProportion { p0, p1 } => vec![
                est("Reference proportion", *p0),
                est("Expected proportion", *p1),
                est("Cohen's h", cohen_h(*p0, *p1)),
            ],
            PowerDesign::Anova { means, sd } => vec![
                est("Standard deviation", *sd),
                est("Cohen's f", cohen_f(means, *sd)),
            ],
            PowerDesign::Correlation { r, r0 } => vec![
                est("Correlation", *r),
                est("Correlation under the null", *r0),
                est("Difference in Fisher's z", atanh(*r) - atanh(*r0)),
            ],
            PowerDesign::Survival {
                hazard_ratio,
                event_probability_1,
                event_probability_2,
                ratio,
                ..
            } => vec![
                est("Hazard ratio", *hazard_ratio),
                est("Event probability, group 1", *event_probability_1),
                est("Event probability, group 2", *event_probability_2),
                est(
                    "Overall event probability",
                    (event_probability_1 + ratio * event_probability_2) / (1.0 + ratio),
                ),
            ],
            PowerDesign::Auc { auc, auc0, .. } => {
                vec![est("AUC", *auc), est("AUC under the null", *auc0)]
            }
            PowerDesign::DiagnosticPrecision {
                sensitivity,
                specificity,
                prevalence,
                half_width,
            } => vec![
                est("Expected sensitivity", *sensitivity),
                est("Expected specificity", *specificity),
                est("Prevalence", *prevalence),
                est("Confidence-interval half-width", *half_width),
            ],
        }
    }

    /// The main effect (as a number), its null value, and a far bound in its direction.
    fn effect_axis(&self) -> (String, f64, f64, f64) {
        let dir = |v: f64, null: f64| if v < null { -1.0 } else { 1.0 };
        match self {
            PowerDesign::TwoMeans { difference, sd, .. } => (
                "Difference in means".into(),
                *difference,
                0.0,
                dir(*difference, 0.0) * 20.0 * sd,
            ),
            PowerDesign::PairedMeans {
                difference,
                sd_difference,
            } => (
                "Mean difference".into(),
                *difference,
                0.0,
                dir(*difference, 0.0) * 20.0 * sd_difference,
            ),
            PowerDesign::OneMean { difference, sd } => (
                "Difference from the reference value".into(),
                *difference,
                0.0,
                dir(*difference, 0.0) * 20.0 * sd,
            ),
            PowerDesign::TwoProportions { p1, p2, .. } => (
                "Proportion in group 2".into(),
                *p2,
                *p1,
                if dir(*p2, *p1) < 0.0 {
                    1e-6
                } else {
                    1.0 - 1e-6
                },
            ),
            PowerDesign::OneProportion { p0, p1 } => (
                "Expected proportion".into(),
                *p1,
                *p0,
                if dir(*p1, *p0) < 0.0 {
                    1e-6
                } else {
                    1.0 - 1e-6
                },
            ),
            PowerDesign::Anova { means, sd } => {
                ("Cohen's f".into(), cohen_f(means, *sd), 0.0, 10.0)
            }
            PowerDesign::Correlation { r, r0 } => {
                ("Correlation".into(), *r, *r0, dir(*r, *r0) * 0.9999)
            }
            PowerDesign::Survival { hazard_ratio, .. } => (
                "Hazard ratio".into(),
                *hazard_ratio,
                1.0,
                if *hazard_ratio < 1.0 { 1e-3 } else { 1e3 },
            ),
            PowerDesign::Auc { auc, auc0, .. } => (
                "AUC".into(),
                *auc,
                *auc0,
                if dir(*auc, *auc0) < 0.0 {
                    1e-6
                } else {
                    1.0 - 1e-6
                },
            ),
            PowerDesign::DiagnosticPrecision { half_width, .. } => {
                ("Half-width".into(), *half_width, 0.5, 1e-6)
            }
        }
    }

    /// The same design with the main effect set to `x`.
    fn with_effect(&self, x: f64) -> PowerDesign {
        let mut d = self.clone();
        match &mut d {
            PowerDesign::TwoMeans { difference, .. }
            | PowerDesign::PairedMeans { difference, .. }
            | PowerDesign::OneMean { difference, .. } => *difference = x,
            PowerDesign::TwoProportions { p2, .. } => *p2 = x,
            PowerDesign::OneProportion { p1, .. } => *p1 = x,
            PowerDesign::Anova { means, sd } => {
                // Scale the spread of the means about their average so that f = x.
                let f = cohen_f(means, *sd);
                let m = means.iter().sum::<f64>() / means.len() as f64;
                if f > 0.0 {
                    for v in means.iter_mut() {
                        *v = m + (*v - m) * x / f;
                    }
                } else {
                    // Equal means: spread them evenly, keeping their average.
                    let k = means.len() as f64;
                    let raw: Vec<f64> = (0..means.len())
                        .map(|i| i as f64 - (k - 1.0) / 2.0)
                        .collect();
                    let fr = cohen_f(&raw, *sd);
                    for (v, r) in means.iter_mut().zip(raw) {
                        *v = m + r * x / fr;
                    }
                }
            }
            PowerDesign::Correlation { r, .. } => *r = x,
            PowerDesign::Survival { hazard_ratio, .. } => *hazard_ratio = x,
            PowerDesign::Auc { auc, .. } => *auc = x,
            PowerDesign::DiagnosticPrecision { half_width, .. } => *half_width = x,
        }
        d
    }
}

fn cohen_h(p1: f64, p2: f64) -> f64 {
    2.0 * asin(p2.sqrt()) - 2.0 * asin(p1.sqrt())
}

fn cohen_f(means: &[f64], sd: f64) -> f64 {
    let k = means.len() as f64;
    let m = means.iter().sum::<f64>() / k;
    (means.iter().map(|v| (v - m).powi(2)).sum::<f64>() / k).sqrt() / sd
}

/// Power of a z test whose statistic has mean `shift` (in standard-error units under the
/// alternative), with null and alternative standard errors `se0` and `se1`.
fn z_power(diff: f64, se0: f64, se1: f64, alpha: f64, sided: Sided) -> f64 {
    let diff = diff.abs();
    match sided {
        Sided::TwoSided => {
            let c = normal_quantile(1.0 - alpha / 2.0);
            normal_cdf((diff - c * se0) / se1) + normal_cdf((-diff - c * se0) / se1)
        }
        Sided::OneSided => {
            let c = normal_quantile(1.0 - alpha);
            normal_cdf((diff - c * se0) / se1)
        }
    }
}

/// Power of a t-test with noncentrality `nc` and `df` degrees of freedom.
fn t_power(nc: f64, df: f64, alpha: f64, sided: Sided) -> f64 {
    let nc = nc.abs();
    match sided {
        Sided::TwoSided => {
            let c = t_quantile(1.0 - alpha / 2.0, df);
            (1.0 - nct_cdf(c, df, nc)) + nct_cdf(-c, df, nc)
        }
        Sided::OneSided => {
            let c = t_quantile(1.0 - alpha, df);
            1.0 - nct_cdf(c, df, nc)
        }
    }
}

/// Hanley–McNeil variance of an AUC with `n1` participants with the condition and `n0`
/// without.
fn hanley_mcneil(a: f64, n1: f64, n0: f64) -> f64 {
    let q1 = a / (2.0 - a);
    let q2 = 2.0 * a * a / (1.0 + a);
    (a * (1.0 - a) + (n1 - 1.0) * (q1 - a * a) + (n0 - 1.0) * (q2 - a * a)) / (n1 * n0)
}

// @glassbox:begin power_at
/// Power of the design with the given group sizes (in the order of the design's groups).
pub fn power_at(design: &PowerDesign, sizes: &[f64], alpha: f64, sided: Sided) -> f64 {
    match design {
        PowerDesign::TwoMeans { difference, sd, .. } => {
            let (n1, n2) = (sizes[0], sizes[1]);
            let nc = difference / sd * (n1 * n2 / (n1 + n2)).sqrt();
            t_power(nc, n1 + n2 - 2.0, alpha, sided)
        }
        PowerDesign::PairedMeans {
            difference,
            sd_difference,
        } => {
            let n = sizes[0];
            t_power(difference / sd_difference * n.sqrt(), n - 1.0, alpha, sided)
        }
        PowerDesign::OneMean { difference, sd } => {
            let n = sizes[0];
            t_power(difference / sd * n.sqrt(), n - 1.0, alpha, sided)
        }
        PowerDesign::TwoProportions { p1, p2, method, .. } => {
            let (n1, n2) = (sizes[0], sizes[1]);
            match method {
                ProportionMethod::Arcsine => {
                    let z = cohen_h(*p1, *p2) * (n1 * n2 / (n1 + n2)).sqrt();
                    z_power(z, 1.0, 1.0, alpha, sided)
                }
                ProportionMethod::Pooled => {
                    let pbar = (n1 * p1 + n2 * p2) / (n1 + n2);
                    let se0 = (pbar * (1.0 - pbar) * (1.0 / n1 + 1.0 / n2)).sqrt();
                    let se1 = (p1 * (1.0 - p1) / n1 + p2 * (1.0 - p2) / n2).sqrt();
                    z_power(p2 - p1, se0, se1, alpha, sided)
                }
            }
        }
        PowerDesign::OneProportion { p0, p1 } => {
            let n = sizes[0];
            let se0 = (p0 * (1.0 - p0) / n).sqrt();
            let se1 = (p1 * (1.0 - p1) / n).sqrt();
            z_power(p1 - p0, se0, se1, alpha, sided)
        }
        PowerDesign::Anova { means, sd } => {
            let k = means.len() as f64;
            let n: f64 = sizes.iter().sum();
            let f = cohen_f(means, *sd);
            let crit = f_quantile(1.0 - alpha, k - 1.0, n - k);
            ncf_sf(crit, k - 1.0, n - k, f * f * n)
        }
        PowerDesign::Correlation { r, r0 } => {
            let z = (atanh(*r) - atanh(*r0)) * (sizes[0] - 3.0).sqrt();
            z_power(z, 1.0, 1.0, alpha, sided)
        }
        PowerDesign::Survival {
            hazard_ratio,
            event_probability_1,
            event_probability_2,
            method,
            ..
        } => {
            let (n1, n2) = (sizes[0], sizes[1]);
            let events = n1 * event_probability_1 + n2 * event_probability_2;
            let z = match method {
                SurvivalMethod::Schoenfeld => {
                    let pi = n1 / (n1 + n2);
                    ln(*hazard_ratio) * (events * pi * (1.0 - pi)).sqrt()
                }
                SurvivalMethod::Freedman => {
                    let k = n2 / n1;
                    (k * events).sqrt() * (hazard_ratio - 1.0) / (k * hazard_ratio + 1.0)
                }
            };
            z_power(z, 1.0, 1.0, alpha, sided)
        }
        PowerDesign::Auc { auc, auc0, .. } => {
            let (n1, n0) = (sizes[0], sizes[1]);
            let se0 = hanley_mcneil(*auc0, n1, n0).sqrt();
            let se1 = hanley_mcneil(*auc, n1, n0).sqrt();
            z_power(auc - auc0, se0, se1, alpha, sided)
        }
        PowerDesign::DiagnosticPrecision { .. } => f64::NAN,
    }
}
// @glassbox:end power_at

/// Participants needed for the precision design (Buderer 1996), and the two parts.
fn precision_n(design: &PowerDesign, alpha: f64) -> (f64, f64, f64) {
    if let PowerDesign::DiagnosticPrecision {
        sensitivity,
        specificity,
        prevalence,
        half_width,
    } = design
    {
        let z = normal_quantile(1.0 - alpha / 2.0);
        let w2 = half_width * half_width;
        let for_sens = z * z * sensitivity * (1.0 - sensitivity) / w2 / prevalence;
        let for_spec = z * z * specificity * (1.0 - specificity) / w2 / (1.0 - prevalence);
        (for_sens.max(for_spec), for_sens, for_spec)
    } else {
        (f64::NAN, f64::NAN, f64::NAN)
    }
}

fn sizes(design: &PowerDesign, n1: f64) -> Vec<f64> {
    design.shape().iter().map(|g| g.1 * n1).collect()
}

/// Group sizes that add up to a given total, as evenly as the design's ratio allows.
fn split_total(design: &PowerDesign, total: usize) -> Vec<f64> {
    let shape = design.shape();
    let rel: f64 = shape.iter().map(|g| g.1).sum();
    let mut out: Vec<f64> = shape
        .iter()
        .map(|g| (total as f64 * g.1 / rel).floor())
        .collect();
    // Hand out the remainder, largest shortfall first.
    let mut left = total as f64 - out.iter().sum::<f64>();
    let mut i = 0;
    while left > 0.5 {
        let k = i % out.len();
        out[k] += 1.0;
        left -= 1.0;
        i += 1;
    }
    out
}

// @glassbox:begin solve_power
/// Solve a sample size or power calculation.
pub fn solve(spec: &PowerSpec) -> Res<PowerResult> {
    spec.design.validate()?;
    if !(spec.alpha > 0.0 && spec.alpha < 0.5) {
        return Err("α must be between 0 and 0.5".into());
    }
    if !(0.0..1.0).contains(&spec.dropout) {
        return Err("the dropout proportion must be at least 0 and below 1".into());
    }
    let precision = matches!(spec.design, PowerDesign::DiagnosticPrecision { .. });
    if precision && spec.solve_for != SolveFor::SampleSize {
        return Err("a precision calculation solves for the sample size only".into());
    }
    if spec.solve_for != SolveFor::Power && !(spec.power > spec.alpha && spec.power < 1.0) {
        return Err("the target power must be above α and below 1".into());
    }
    let design_n = |spec: &PowerSpec| -> Res<usize> {
        spec.n
            .ok_or_else(|| "give the total sample size n".to_string())
    };
    let (alpha, sided) = (spec.alpha, spec.sided);
    let mut design = spec.design.clone();
    let mut notes = Vec::new();
    let shape = design.shape();
    let rel: f64 = shape.iter().map(|g| g.1).sum();

    let (power, n_exact, group_n): (f64, f64, Vec<f64>) = match spec.solve_for {
        SolveFor::SampleSize if precision => {
            let (n, for_sens, for_spec) = precision_n(&design, alpha);
            notes.push(format!(
                "{} participants are needed for the sensitivity interval and {} for the specificity interval; the larger is used.",
                for_sens.ceil(),
                for_spec.ceil()
            ));
            (f64::NAN, n, vec![n.ceil()])
        }
        SolveFor::SampleSize => {
            let (_, effect, null, _) = design.effect_axis();
            if effect == null {
                return Err(
                    "the effect equals its null value, so no sample size gives power".into(),
                );
            }
            let p = |n1: f64| power_at(&design, &sizes(&design, n1), alpha, sided);
            let lo = design.min_n1();
            let n1 = if p(lo) >= spec.power {
                notes.push(
                    "The smallest sample size the test allows already reaches the target power."
                        .into(),
                );
                lo
            } else {
                let mut hi = lo * 2.0;
                while p(hi) < spec.power {
                    hi *= 2.0;
                    if hi > 1e9 {
                        return Err(
                            "the target power is not reached below a billion participants".into(),
                        );
                    }
                }
                let mut lo = lo;
                for _ in 0..200 {
                    let mid = 0.5 * (lo + hi);
                    if p(mid) < spec.power {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                hi
            };
            // Round each group up; keep the smallest group at least the test's minimum.
            let g: Vec<f64> = shape
                .iter()
                .map(|s| (s.1 * n1 - 1e-9).ceil().max(2.0))
                .collect();
            (spec.power, n1 * rel, g)
        }
        SolveFor::Power => {
            let total = design_n(spec)?;
            let g = split_total(&design, total);
            if g.iter().any(|&v| v < 1.0) || (total as f64) < design.min_n1() * rel {
                return Err(format!("n = {total} is too small for this design"));
            }
            let p = power_at(&design, &g, alpha, sided);
            (p, total as f64, g)
        }
        SolveFor::Effect => {
            let total = design_n(spec)?;
            let g = split_total(&design, total);
            if g.iter().any(|&v| v < 1.0) || (total as f64) < design.min_n1() * rel {
                return Err(format!("n = {total} is too small for this design"));
            }
            let (name, _, null, bound) = design.effect_axis();
            let at = |t: f64| {
                let d = design.with_effect(null + t * (bound - null));
                power_at(&d, &g, alpha, sided)
            };
            if at(1.0) < spec.power {
                return Err(format!(
                    "no {} within the plausible range reaches the target power with n = {total}",
                    name.to_lowercase()
                ));
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..200 {
                let mid = 0.5 * (lo + hi);
                if at(mid) < spec.power {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            design = design.with_effect(null + hi * (bound - null));
            notes.push(format!(
                "The smallest detectable {} is {} (in the direction of the value given).",
                name.to_lowercase(),
                short(null + hi * (bound - null))
            ));
            (spec.power, total as f64, g)
        }
    };

    let groups: Vec<GroupSize> = shape
        .iter()
        .zip(&group_n)
        .map(|(s, &n)| GroupSize {
            name: s.0.clone(),
            n: n as usize,
        })
        .collect();
    let n_total: usize = groups.iter().map(|g| g.n).sum();
    let n_enrol = ((n_total as f64) / (1.0 - spec.dropout) - 1e-9).ceil() as usize;
    let achieved = if precision {
        None
    } else {
        Some(power_at(&design, &group_n, alpha, sided))
    };
    let events = match &design {
        PowerDesign::Survival {
            event_probability_1,
            event_probability_2,
            ..
        } => Some(group_n[0] * event_probability_1 + group_n[1] * event_probability_2),
        _ => None,
    };

    // Power against the total sample size, at this effect.
    let curve = if precision {
        Vec::new()
    } else {
        let centre = n_total.max(4) as f64;
        let lo = (design.min_n1() * rel).max(centre * 0.2);
        let hi = centre * 2.5;
        (0..=48)
            .map(|i| {
                let n = lo + (hi - lo) * i as f64 / 48.0;
                (n, power_at(&design, &sizes(&design, n / rel), alpha, sided))
            })
            .collect()
    };

    match &design {
        PowerDesign::TwoMeans { .. }
        | PowerDesign::PairedMeans { .. }
        | PowerDesign::OneMean { .. } => notes.push(
            "Exact power from the noncentral t distribution. Assumes approximately normal outcomes with the stated SD.".into(),
        ),
        PowerDesign::TwoProportions {
            method: ProportionMethod::Pooled,
            ..
        }
        | PowerDesign::OneProportion { .. } => notes.push(
            "Normal approximation without continuity correction. With expected counts below about 5, plan with an exact test.".into(),
        ),
        PowerDesign::TwoProportions { .. } => notes.push(
            "Normal approximation on the arcsine scale (Cohen's h), as statsmodels and G*Power.".into(),
        ),
        PowerDesign::Anova { .. } => notes.push(
            "Exact power from the noncentral F distribution, balanced groups and a common SD. The F-test is one-sided by nature; `sided` does not apply.".into(),
        ),
        PowerDesign::Correlation { .. } => notes.push(
            "Fisher's z approximation, which assumes bivariate normal data.".into(),
        ),
        PowerDesign::Survival { method, .. } => {
            notes.push(format!(
                "{} formula: power depends on the number of events. The event probabilities depend on accrual, follow-up and censoring; set them from a realistic follow-up model.",
                match method {
                    SurvivalMethod::Schoenfeld => "Schoenfeld's",
                    SurvivalMethod::Freedman => "Freedman's",
                }
            ));
            notes.push("Assumes proportional hazards.".into());
        }
        PowerDesign::Auc { .. } => notes.push(
            "The Hanley–McNeil variance assumes a binormal-like (exponential) model of the scores; Obuchowski's method can differ by a few participants.".into(),
        ),
        PowerDesign::DiagnosticPrecision { .. } => notes.push(
            "Buderer (1996): the interval half-width, at the stated prevalence, for whichever of sensitivity or specificity needs more participants. Recruit consecutively, so that the prevalence holds.".into(),
        ),
    }
    if sided == Sided::OneSided && !matches!(design, PowerDesign::Anova { .. }) {
        notes.push("One-sided: power is for an effect in the stated direction only.".into());
    }
    if spec.dropout > 0.0 {
        notes.push(format!(
            "Enrolment inflated for {} dropout: n / (1 − dropout).",
            pct(spec.dropout)
        ));
    }

    let mut r = PowerResult {
        design: design.name(),
        test: design.test(),
        solve_for: spec.solve_for,
        alpha,
        sided,
        power,
        achieved_power: achieved,
        n_exact,
        groups,
        n_total,
        dropout: spec.dropout,
        n_enrol,
        events,
        effect: design.effects(),
        curve,
        statement: String::new(),
        notes,
    };
    r.statement = statement(&r, &design);
    Ok(r)
}
// @glassbox:end solve_power

fn effect_phrase(design: &PowerDesign) -> String {
    match design {
        PowerDesign::TwoMeans { difference, sd, .. } => format!(
            "a difference in means of {} (SD {}, Cohen's d = {})",
            short(*difference),
            short(*sd),
            short(difference / sd)
        ),
        PowerDesign::PairedMeans {
            difference,
            sd_difference,
        } => format!(
            "a mean paired difference of {} (SD of the differences {}, d_z = {})",
            short(*difference),
            short(*sd_difference),
            short(difference / sd_difference)
        ),
        PowerDesign::OneMean { difference, sd } => format!(
            "a difference of {} from the reference value (SD {})",
            short(*difference),
            short(*sd)
        ),
        PowerDesign::TwoProportions { p1, p2, .. } => {
            format!("a change in proportion from {} to {}", pct(*p1), pct(*p2))
        }
        PowerDesign::OneProportion { p0, p1 } => {
            format!("a proportion of {} against {}", pct(*p1), pct(*p0))
        }
        PowerDesign::Anova { means, sd } => format!(
            "group means of {} (SD {}, Cohen's f = {})",
            means
                .iter()
                .map(|m| short(*m))
                .collect::<Vec<_>>()
                .join(", "),
            short(*sd),
            short(cohen_f(means, *sd))
        ),
        PowerDesign::Correlation { r, r0 } => {
            if *r0 == 0.0 {
                format!("a correlation of {}", short(*r))
            } else {
                format!("a correlation of {} against {}", short(*r), short(*r0))
            }
        }
        PowerDesign::Survival {
            hazard_ratio,
            event_probability_1,
            event_probability_2,
            ..
        } => format!(
            "a hazard ratio of {} (event probabilities {} and {})",
            short(*hazard_ratio),
            pct(*event_probability_1),
            pct(*event_probability_2)
        ),
        PowerDesign::Auc { auc, auc0, .. } => {
            format!("an AUC of {} against {}", short(*auc), short(*auc0))
        }
        PowerDesign::DiagnosticPrecision { .. } => String::new(),
    }
}

fn short_test(design: &PowerDesign) -> &'static str {
    match design {
        PowerDesign::TwoMeans { .. } => "two-sample t-test",
        PowerDesign::PairedMeans { .. } => "paired t-test",
        PowerDesign::OneMean { .. } => "one-sample t-test",
        PowerDesign::TwoProportions { .. } => "comparison of two proportions",
        PowerDesign::OneProportion { .. } => "test of one proportion",
        PowerDesign::Anova { .. } => "one-way ANOVA",
        PowerDesign::Correlation { .. } => "test of the correlation",
        PowerDesign::Survival {
            method: SurvivalMethod::Schoenfeld,
            ..
        } => "log-rank test (Schoenfeld)",
        PowerDesign::Survival { .. } => "log-rank test (Freedman)",
        PowerDesign::Auc { .. } => "test of the AUC (Hanley–McNeil)",
        PowerDesign::DiagnosticPrecision { .. } => "",
    }
}

fn statement(r: &PowerResult, design: &PowerDesign) -> String {
    let sided = match r.sided {
        Sided::TwoSided => "two-sided",
        Sided::OneSided => "one-sided",
    };
    let sizes = if r.groups.len() == 2 {
        format!(
            "{} in {} and {} in {} ({} in total)",
            r.groups[0].n,
            r.groups[0].name.to_lowercase(),
            r.groups[1].n,
            r.groups[1].name.to_lowercase(),
            r.n_total
        )
    } else if r.groups.len() > 2 {
        format!("{} per group ({} in total)", r.groups[0].n, r.n_total)
    } else {
        format!("{} {}", r.n_total, r.groups[0].name.to_lowercase())
    };
    let mut s = if let PowerDesign::DiagnosticPrecision {
        sensitivity,
        specificity,
        prevalence,
        half_width,
    } = design
    {
        format!(
            "With an expected sensitivity of {} and specificity of {} at a prevalence of {}, {} participants give {}% confidence intervals no wider than ±{} for both (Buderer).",
            pct(*sensitivity),
            pct(*specificity),
            pct(*prevalence),
            r.n_total,
            short(100.0 * (1.0 - r.alpha)),
            pct(*half_width)
        )
    } else {
        let power = r.achieved_power.unwrap_or(r.power);
        format!(
            "A sample size of {sizes} gives {} power to detect {} with a {} {} at α = {}.",
            pct(power),
            effect_phrase(design),
            sided,
            short_test(design),
            short(r.alpha)
        )
    };
    if let Some(e) = r.events {
        s.push_str(&format!(" About {} events are expected.", e.round()));
    }
    if r.dropout > 0.0 {
        s.push_str(&format!(
            " Allowing for {} dropout, {} participants will be enrolled.",
            pct(r.dropout),
            r.n_enrol
        ));
    }
    s
}

/// The result as Markdown.
pub fn power_markdown(r: &PowerResult) -> String {
    let mut out = format!("{}\n\n| Quantity | Value |\n|---|---|\n", r.statement);
    for (k, v) in rows(r) {
        out.push_str(&format!("| {k} | {v} |\n"));
    }
    out
}

fn rows(r: &PowerResult) -> Vec<(String, String)> {
    let mut v = vec![
        ("Design".to_string(), r.design.clone()),
        ("Test".into(), r.test.clone()),
        (
            "α".into(),
            format!(
                "{} ({})",
                short(r.alpha),
                match r.sided {
                    Sided::TwoSided => "two-sided",
                    Sided::OneSided => "one-sided",
                }
            ),
        ),
    ];
    for e in &r.effect {
        v.push((e.name.clone(), short(e.value)));
    }
    if let Some(p) = r.achieved_power {
        if r.solve_for == SolveFor::SampleSize {
            v.push(("Target power".into(), pct(r.power)));
            v.push(("Power at the rounded sizes".into(), format!("{:.4}", p)));
            v.push((
                "Sample size before rounding".into(),
                format!("{:.2}", r.n_exact),
            ));
        } else {
            v.push(("Power".into(), format!("{:.4}", p)));
        }
    }
    for g in &r.groups {
        v.push((g.name.clone(), g.n.to_string()));
    }
    v.push(("Total".into(), r.n_total.to_string()));
    if let Some(e) = r.events {
        v.push(("Expected events".into(), format!("{:.1}", e)));
    }
    if r.dropout > 0.0 {
        v.push((
            format!("To enrol ({} dropout)", pct(r.dropout)),
            r.n_enrol.to_string(),
        ));
    }
    v
}

/// The result as a publication table.
pub fn render_power(r: &PowerResult, format: TableFormat) -> String {
    let head = vec!["Quantity".to_string(), "Value".into()];
    let body: Vec<(bool, Vec<String>)> = rows(r)
        .into_iter()
        .map(|(k, v)| (false, vec![k, v]))
        .collect();
    let mut notes = vec![r.statement.clone()];
    notes.extend(r.notes.iter().cloned());
    render_grid(&head, &body, &notes, "Sample size and power", format)
}

/// A list of calculations, for example the scenarios of a protocol.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PowerPlan {
    pub calculations: Vec<PowerSpec>,
}

/// A calculation with its title and answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerAnalysis {
    pub title: String,
    pub spec: PowerSpec,
    pub result: PowerResult,
}

/// A short title for a calculation.
pub fn power_title(spec: &PowerSpec) -> String {
    let what = match spec.solve_for {
        SolveFor::SampleSize => "Sample size",
        SolveFor::Power => "Power",
        SolveFor::Effect => "Detectable effect",
    };
    format!("{what}: {}", spec.design.name().to_lowercase())
}

/// Run every calculation of a plan, one GlassBox step each. A calculation that cannot be
/// solved has no result; its step carries a warning starting "Not computed:".
pub fn run_power_plan(plan: &PowerPlan) -> (Vec<PowerAnalysis>, Vec<StepRecord>) {
    let mut out = Vec::new();
    let mut steps = Vec::new();
    for (i, spec) in plan.calculations.iter().enumerate() {
        let title = power_title(spec);
        let mut step = StepBuilder::begin(&format!("power_{}", i + 1), "power", &title)
            .purpose("Plan the sample size of a study before any data are collected.")
            .method(&format!("{}.", spec.design.test()))
            .implementation(Implementation::new(
                "rustclinica_stats::power::solve_power",
                "crates/rustclinica-stats/src/power.rs",
                SOURCE,
            ))
            .implementation(Implementation::new(
                "rustclinica_stats::power::power_at",
                "crates/rustclinica-stats/src/power.rs",
                SOURCE,
            ))
            .parameters(serde_json::to_value(spec).unwrap_or_default())
            .limitation("The answer is only as good as the assumed effect, variability and event rates; justify them from prior data or the minimal clinically important difference.")
            .input(0, 0, "No data: assumptions only");
        match solve(spec) {
            Ok(result) => {
                for n in &result.notes {
                    step = step.limitation(n);
                }
                step.output(result.groups.len(), 1, "Group sizes and power");
                steps.push(step.finish());
                out.push(PowerAnalysis {
                    title,
                    spec: spec.clone(),
                    result,
                });
            }
            Err(e) => {
                step.warn(format!("Not computed: {e}"));
                step.output(0, 0, "No result");
                steps.push(step.finish());
            }
        }
    }
    (out, steps)
}

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("power.rs");

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol * b.abs().max(1.0), "{a} vs {b}");
    }

    mod reference {
        include!("reference_power.rs");
    }
    use reference::*;

    fn sided(two: f64) -> Sided {
        if two == 1.0 {
            Sided::TwoSided
        } else {
            Sided::OneSided
        }
    }

    /// Continuous total size at the target power (what the libraries report, before rounding).
    fn n_exact(design: PowerDesign, alpha: f64, s: Sided, power: f64) -> f64 {
        solve(&PowerSpec {
            alpha,
            sided: s,
            power,
            ..PowerSpec::new(design)
        })
        .unwrap()
        .n_exact
    }

    #[test]
    fn means_match_statsmodels() {
        for c in TWO_MEANS.chunks(8) {
            let d = PowerDesign::TwoMeans {
                difference: c[0],
                sd: 1.0,
                ratio: c[1],
            };
            let s = sided(c[3]);
            close(power_at(&d, &[c[4], c[1] * c[4]], c[2], s), c[5], 1e-9);
            close(n_exact(d.clone(), c[2], s, 0.8) / (1.0 + c[1]), c[6], 1e-7);
            close(n_exact(d, c[2], s, 0.9) / (1.0 + c[1]), c[7], 1e-7);
        }
        for c in ONE_MEAN.chunks(6) {
            let d = PowerDesign::OneMean {
                difference: c[0],
                sd: 1.0,
            };
            let s = sided(c[2]);
            close(power_at(&d, &[c[3]], c[1], s), c[4], 1e-9);
            close(n_exact(d, c[1], s, 0.8), c[5], 1e-7);
            let d = PowerDesign::PairedMeans {
                difference: 2.0 * c[0],
                sd_difference: 2.0,
            };
            close(power_at(&d, &[c[3]], c[1], s), c[4], 1e-9);
        }
    }

    #[test]
    fn proportions_match_statsmodels_and_formulas() {
        for (table, method) in [
            (PROP_ARCSINE, ProportionMethod::Arcsine),
            (PROP_POOLED, ProportionMethod::Pooled),
        ] {
            for c in table.chunks(6) {
                let d = PowerDesign::TwoProportions {
                    p1: c[0],
                    p2: c[1],
                    ratio: c[2],
                    method,
                };
                close(
                    power_at(&d, &[c[3], c[2] * c[3]], 0.05, Sided::TwoSided),
                    c[4],
                    1e-10,
                );
                close(
                    n_exact(d, 0.05, Sided::TwoSided, 0.8) / (1.0 + c[2]),
                    c[5],
                    1e-7,
                );
            }
        }
        for c in ONE_PROP.chunks(5) {
            let d = PowerDesign::OneProportion { p0: c[0], p1: c[1] };
            close(power_at(&d, &[c[2]], 0.05, Sided::TwoSided), c[3], 1e-10);
            close(n_exact(d, 0.05, Sided::TwoSided, 0.9), c[4], 1e-7);
        }
    }

    #[test]
    fn anova_and_correlation_match() {
        for c in ANOVA.chunks(5) {
            let k = c[1] as usize;
            // Means with Cohen's f = c[0] and SD 1.
            let d = PowerDesign::Anova {
                means: vec![0.0; k],
                sd: 1.0,
            }
            .with_effect(c[0]);
            close(
                cohen_f(
                    match &d {
                        PowerDesign::Anova { means, .. } => means,
                        _ => unreachable!(),
                    },
                    1.0,
                ),
                c[0],
                1e-12,
            );
            close(
                power_at(&d, &vec![c[2] / k as f64; k], 0.05, Sided::TwoSided),
                c[3],
                1e-9,
            );
            close(n_exact(d, 0.05, Sided::TwoSided, 0.8), c[4], 1e-7);
        }
        for c in CORRELATION.chunks(5) {
            let d = PowerDesign::Correlation { r: c[0], r0: c[1] };
            close(power_at(&d, &[c[2]], 0.05, Sided::TwoSided), c[3], 1e-10);
            close(n_exact(d, 0.05, Sided::TwoSided, 0.8), c[4], 1e-7);
        }
    }

    #[test]
    fn survival_matches_lifelines_and_schoenfeld() {
        for c in SCHOENFELD.chunks(7) {
            let d = PowerDesign::Survival {
                hazard_ratio: c[0],
                event_probability_1: c[1],
                event_probability_2: c[2],
                ratio: c[3],
                method: SurvivalMethod::Schoenfeld,
            };
            close(
                power_at(&d, &[c[4], c[3] * c[4]], 0.05, Sided::TwoSided),
                c[5],
                1e-10,
            );
            close(
                n_exact(d, 0.05, Sided::TwoSided, 0.8) / (1.0 + c[3]),
                c[6],
                1e-7,
            );
        }
        // lifelines counts one rejection region at α/2: our one-sided test at α = 0.025.
        for c in FREEDMAN.chunks(8) {
            let d = PowerDesign::Survival {
                hazard_ratio: c[0],
                event_probability_1: c[1],
                event_probability_2: c[2],
                ratio: c[3],
                method: SurvivalMethod::Freedman,
            };
            close(
                power_at(&d, &[c[4], c[3] * c[4]], 0.025, Sided::OneSided),
                c[5],
                1e-10,
            );
            let r = solve(&PowerSpec {
                alpha: 0.025,
                sided: Sided::OneSided,
                ..PowerSpec::new(d)
            })
            .unwrap();
            assert_eq!(r.groups[0].n as f64, c[6]);
            assert_eq!(r.groups[1].n as f64, c[7]);
        }
    }

    #[test]
    fn auc_and_precision_match() {
        for c in AUC.chunks(6) {
            let d = PowerDesign::Auc {
                auc: c[0],
                auc0: c[1],
                ratio: c[2],
            };
            close(
                power_at(&d, &[c[3], c[2] * c[3]], 0.05, Sided::TwoSided),
                c[4],
                1e-10,
            );
            close(
                n_exact(d, 0.05, Sided::TwoSided, 0.8) / (1.0 + c[2]),
                c[5],
                1e-7,
            );
        }
        for c in BUDERER.chunks(5) {
            let d = PowerDesign::DiagnosticPrecision {
                sensitivity: c[0],
                specificity: c[1],
                prevalence: c[2],
                half_width: c[3],
            };
            let r = solve(&PowerSpec::new(d)).unwrap();
            close(r.n_exact, c[4], 1e-12);
            assert_eq!(r.n_total as f64, c[4].ceil());
            assert!(r.achieved_power.is_none() && r.curve.is_empty());
        }
    }

    #[test]
    fn errors_are_reported() {
        let d = PowerDesign::TwoMeans {
            difference: 0.0,
            sd: 1.0,
            ratio: 1.0,
        };
        assert!(solve(&PowerSpec::new(d)).is_err());
        let d = PowerDesign::TwoProportions {
            p1: 0.2,
            p2: 1.2,
            ratio: 1.0,
            method: ProportionMethod::Pooled,
        };
        assert!(solve(&PowerSpec::new(d)).unwrap_err().contains("p2"));
        let d = PowerDesign::Correlation { r: 0.3, r0: 0.0 };
        assert!(solve(&PowerSpec {
            solve_for: SolveFor::Power,
            ..PowerSpec::new(d.clone())
        })
        .unwrap_err()
        .contains("n"));
        assert!(solve(&PowerSpec {
            solve_for: SolveFor::Power,
            n: Some(3),
            ..PowerSpec::new(d)
        })
        .is_err());
        // Serialised form.
        let s: PowerSpec =
            serde_json::from_str(r#"{"design":"two_means","difference":5,"sd":10,"dropout":0.1}"#)
                .unwrap();
        let r = solve(&s).unwrap();
        assert_eq!(r.groups[0].n, 64);
        assert_eq!(r.n_enrol, 143);
        assert!(
            r.statement
                .starts_with("A sample size of 64 in group 1 and 64 in group 2 (128 in total)"),
            "{}",
            r.statement
        );
        assert!(render_power(&r, TableFormat::Latex).contains("toprule"));
    }

    #[test]
    fn published_examples() {
        // R stats::power.t.test(n = 20, delta = 1): power = 0.8689528.
        let p = power_at(
            &PowerDesign::TwoMeans {
                difference: 1.0,
                sd: 1.0,
                ratio: 1.0,
            },
            &[20.0, 20.0],
            0.05,
            Sided::TwoSided,
        );
        close(p, 0.8689528, 1e-6);
        // R stats::power.t.test(power = .90, delta = 1): n = 22.02110 per group.
        let r = solve(&PowerSpec {
            power: 0.9,
            ..PowerSpec::new(PowerDesign::TwoMeans {
                difference: 1.0,
                sd: 1.0,
                ratio: 1.0,
            })
        })
        .unwrap();
        close(r.n_exact / 2.0, 22.02110, 1e-5);
        assert_eq!(r.n_total, 46);
        // R stats::power.prop.test(p1 = .50, p2 = .75, power = .90): n = 76.7 per group
        // (76.70693 one-tailed; counting the far rejection region adds 1e-7 of power).
        let r = solve(&PowerSpec {
            power: 0.9,
            ..PowerSpec::new(PowerDesign::TwoProportions {
                p1: 0.5,
                p2: 0.75,
                ratio: 1.0,
                method: ProportionMethod::Pooled,
            })
        })
        .unwrap();
        close(r.n_exact / 2.0, 76.70693, 1e-6);
        assert_eq!(r.groups[0].n, 77);
    }

    #[test]
    fn solves_round_trip() {
        let d = PowerDesign::Survival {
            hazard_ratio: 0.7,
            event_probability_1: 0.4,
            event_probability_2: 0.3,
            ratio: 1.0,
            method: SurvivalMethod::Schoenfeld,
        };
        let a = solve(&PowerSpec {
            dropout: 0.1,
            ..PowerSpec::new(d.clone())
        })
        .unwrap();
        assert!(a.achieved_power.unwrap() >= 0.8);
        assert_eq!(a.n_enrol, ((a.n_total as f64) / 0.9).ceil() as usize);
        let b = solve(&PowerSpec {
            solve_for: SolveFor::Power,
            n: Some(a.n_total),
            ..PowerSpec::new(d.clone())
        })
        .unwrap();
        assert!(b.power >= 0.8 && b.power < 0.81, "{}", b.power);
        let c = solve(&PowerSpec {
            solve_for: SolveFor::Effect,
            n: Some(a.n_total),
            ..PowerSpec::new(d)
        })
        .unwrap();
        let hr = c.effect[0].value;
        assert!(hr > 0.7 && hr < 0.71, "{hr}");
        assert!(c.statement.contains("hazard ratio"));
    }
}
