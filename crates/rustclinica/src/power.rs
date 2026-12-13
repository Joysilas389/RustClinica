//! Sample size and power, before any data exist.
//!
//! Start from a design, set the assumptions, then solve:
//!
//! ```
//! use rustclinica::power::{self, PowerSpecExt};
//!
//! # fn main() -> rustclinica::Result<()> {
//! // A 5 mmHg difference in blood pressure, SD 12, 90% power, 10% dropout.
//! let r = power::two_means(5.0, 12.0).with_power(0.9).with_dropout(0.1).solve()?;
//! assert_eq!(r.groups[0].n, 123);
//! println!("{}", r.statement);
//!
//! // Power with 150 patients, and the hazard ratio detectable with 80% power.
//! let p = power::survival(0.7, 0.4, 0.3).power_with(150).solve()?;
//! let hr = power::survival(0.7, 0.4, 0.3).effect_with(600).solve()?;
//! assert!(p.power < 0.5 && hr.effect[0].value < 0.7);
//! # Ok(())
//! # }
//! ```
//!
//! Every calculation defaults to α = 0.05 (two-sided), 80% power and no dropout. Run
//! several at once, with a GlassBox step and a results hash, through
//! [`plan`] or `rustclinica power plan.json`.

use rustclinica_core::{Error, Result};
pub use rustclinica_stats::power::{
    power_at, render_power, GroupSize, PowerDesign, PowerPlan, PowerResult, PowerSpec,
    ProportionMethod, Sided, SolveFor, SurvivalMethod,
};

/// Builder steps for a calculation.
pub trait PowerSpecExt: Sized {
    /// Significance level (default 0.05).
    fn with_alpha(self, alpha: f64) -> Self;
    /// Target power (default 0.8).
    fn with_power(self, power: f64) -> Self;
    /// Expected proportion lost to follow-up, to inflate enrolment.
    fn with_dropout(self, dropout: f64) -> Self;
    /// A one-sided test in the direction of the effect.
    fn one_sided(self) -> Self;
    /// Solve for the power with `n` participants in total.
    fn power_with(self, n: usize) -> Self;
    /// Solve for the smallest detectable effect with `n` participants in total.
    fn effect_with(self, n: usize) -> Self;
    /// Run the calculation.
    fn solve(&self) -> Result<PowerResult>;
}

impl PowerSpecExt for PowerSpec {
    fn with_alpha(mut self, alpha: f64) -> Self {
        self.alpha = alpha;
        self
    }
    fn with_power(mut self, power: f64) -> Self {
        self.power = power;
        self
    }
    fn with_dropout(mut self, dropout: f64) -> Self {
        self.dropout = dropout;
        self
    }
    fn one_sided(mut self) -> Self {
        self.sided = Sided::OneSided;
        self
    }
    fn power_with(mut self, n: usize) -> Self {
        self.solve_for = SolveFor::Power;
        self.n = Some(n);
        self
    }
    fn effect_with(mut self, n: usize) -> Self {
        self.solve_for = SolveFor::Effect;
        self.n = Some(n);
        self
    }
    fn solve(&self) -> Result<PowerResult> {
        rustclinica_stats::power::solve(self).map_err(Error::Config)
    }
}

/// Two independent means (equal groups; set the ratio with [`with_ratio`]).
pub fn two_means(difference: f64, sd: f64) -> PowerSpec {
    PowerSpec::new(PowerDesign::TwoMeans {
        difference,
        sd,
        ratio: 1.0,
    })
}

/// Paired means: the mean of the differences and their SD.
pub fn paired_means(difference: f64, sd_difference: f64) -> PowerSpec {
    PowerSpec::new(PowerDesign::PairedMeans {
        difference,
        sd_difference,
    })
}

/// One mean against a reference value.
pub fn one_mean(difference: f64, sd: f64) -> PowerSpec {
    PowerSpec::new(PowerDesign::OneMean { difference, sd })
}

/// Two independent proportions (pooled normal approximation).
pub fn two_proportions(p1: f64, p2: f64) -> PowerSpec {
    PowerSpec::new(PowerDesign::TwoProportions {
        p1,
        p2,
        ratio: 1.0,
        method: ProportionMethod::Pooled,
    })
}

/// One proportion against a reference value `p0`.
pub fn one_proportion(p0: f64, p1: f64) -> PowerSpec {
    PowerSpec::new(PowerDesign::OneProportion { p0, p1 })
}

/// One-way ANOVA with the expected group means and common SD.
pub fn anova(means: &[f64], sd: f64) -> PowerSpec {
    PowerSpec::new(PowerDesign::Anova {
        means: means.to_vec(),
        sd,
    })
}

/// A correlation against zero.
pub fn correlation(r: f64) -> PowerSpec {
    PowerSpec::new(PowerDesign::Correlation { r, r0: 0.0 })
}

/// Time to event (Schoenfeld): the hazard ratio of group 2 against group 1 and each group's
/// probability of the event during the study.
pub fn survival(
    hazard_ratio: f64,
    event_probability_1: f64,
    event_probability_2: f64,
) -> PowerSpec {
    PowerSpec::new(PowerDesign::Survival {
        hazard_ratio,
        event_probability_1,
        event_probability_2,
        ratio: 1.0,
        method: SurvivalMethod::Schoenfeld,
    })
}

/// An AUC against 0.5, one participant without the condition per participant with it.
pub fn auc(auc: f64) -> PowerSpec {
    PowerSpec::new(PowerDesign::Auc {
        auc,
        auc0: 0.5,
        ratio: 1.0,
    })
}

/// Participants needed to estimate sensitivity and specificity to ± `half_width`.
pub fn diagnostic_precision(
    sensitivity: f64,
    specificity: f64,
    prevalence: f64,
    half_width: f64,
) -> PowerSpec {
    PowerSpec::new(PowerDesign::DiagnosticPrecision {
        sensitivity,
        specificity,
        prevalence,
        half_width,
    })
}

/// Set the allocation ratio (group 2 per group 1, or participants without the condition per
/// participant with it) where the design has one.
pub fn with_ratio(mut spec: PowerSpec, ratio: f64) -> PowerSpec {
    match &mut spec.design {
        PowerDesign::TwoMeans { ratio: r, .. }
        | PowerDesign::TwoProportions { ratio: r, .. }
        | PowerDesign::Survival { ratio: r, .. }
        | PowerDesign::Auc { ratio: r, .. } => *r = ratio,
        _ => {}
    }
    spec
}

/// Run several calculations, with GlassBox steps and a results hash.
pub fn plan(calculations: Vec<PowerSpec>) -> rustclinica_engine::PowerReport {
    rustclinica_engine::plan_power(&PowerPlan { calculations })
}
