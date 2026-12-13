//! Sample size and power planning: the engine entry point.
//!
//! A power plan needs no data. Each calculation runs through `rustclinica_stats::power`
//! and leaves a GlassBox step. The report has a deterministic id (plan and engine version)
//! and a results hash, like a statistics report.

use rustclinica_core::hash::sha256_hex;
use rustclinica_core::ENGINE_VERSION;
use rustclinica_glassbox::Trace;
use rustclinica_stats::power::{power_markdown, run_power_plan};
pub use rustclinica_stats::power::{
    PowerAnalysis, PowerDesign, PowerPlan, PowerResult, PowerSpec, ProportionMethod, Sided,
    SolveFor, SurvivalMethod,
};
use serde::{Deserialize, Serialize};

/// Version of the power report format.
pub const POWER_SCHEMA_VERSION: u32 = 1;

/// The complete, reproducible result of a power plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerReport {
    pub schema_version: u32,
    pub engine_version: String,
    pub report_id: String,
    pub plan: PowerPlan,
    pub results: Vec<PowerAnalysis>,
    pub trace: Trace,
    pub results_sha256: String,
}

/// Run a power plan.
pub fn plan_power(plan: &PowerPlan) -> PowerReport {
    let (results, steps) = run_power_plan(plan);
    let mut trace = Trace::default();
    for s in steps {
        trace.push(s);
    }
    let plan_json = serde_json::to_string(plan).unwrap_or_default();
    let mut r = PowerReport {
        schema_version: POWER_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(format!("power\n{plan_json}\n{ENGINE_VERSION}").as_bytes()),
        plan: plan.clone(),
        results,
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = power_hash(&r);
    r
}

/// Results hash of a power report (timings excluded).
pub fn power_hash(r: &PowerReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// A starting plan: one calculation of each common kind, with typical assumptions to edit.
pub fn default_power_plan() -> PowerPlan {
    let with = |design, dropout| PowerSpec {
        dropout,
        ..PowerSpec::new(design)
    };
    PowerPlan {
        calculations: vec![
            with(
                PowerDesign::TwoMeans {
                    difference: 5.0,
                    sd: 12.0,
                    ratio: 1.0,
                },
                0.1,
            ),
            with(
                PowerDesign::TwoProportions {
                    p1: 0.3,
                    p2: 0.2,
                    ratio: 1.0,
                    method: ProportionMethod::Pooled,
                },
                0.1,
            ),
            with(
                PowerDesign::Survival {
                    hazard_ratio: 0.75,
                    event_probability_1: 0.35,
                    event_probability_2: 0.28,
                    ratio: 1.0,
                    method: SurvivalMethod::Schoenfeld,
                },
                0.05,
            ),
            PowerSpec {
                solve_for: SolveFor::SampleSize,
                ..PowerSpec::new(PowerDesign::DiagnosticPrecision {
                    sensitivity: 0.9,
                    specificity: 0.85,
                    prevalence: 0.2,
                    half_width: 0.05,
                })
            },
        ],
    }
}

/// The whole report as Markdown: provenance header, then every calculation.
pub fn power_report_markdown(r: &PowerReport) -> String {
    let mut out = format!(
        "# Sample size and power\n\n- Report: `{}`\n- Results SHA-256: `{}`\n- Engine: RustClinica {}\n\n",
        r.report_id, r.results_sha256, r.engine_version
    );
    for (i, a) in r.results.iter().enumerate() {
        out.push_str(&format!(
            "## {}. {}\n\n{}\n",
            i + 1,
            a.title,
            power_markdown(&a.result)
        ));
        for n in &a.result.notes {
            out.push_str(&format!("- {n}\n"));
        }
        out.push('\n');
    }
    for s in &r.trace.steps {
        for w in &s.warnings {
            if w.starts_with("Not computed") {
                out.push_str(&format!("**{}** {w}\n\n", s.title));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_plan_runs_deterministically() {
        let a = plan_power(&default_power_plan());
        let b = plan_power(&default_power_plan());
        assert_eq!(a.results.len(), 4);
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.results_sha256, power_hash(&a));
        let md = power_report_markdown(&a);
        assert!(md.contains("Two independent means") && md.contains(&a.report_id));
        assert!(a.trace.steps[0].implementation[0]
            .source
            .contains("pub fn solve("));
    }
}
