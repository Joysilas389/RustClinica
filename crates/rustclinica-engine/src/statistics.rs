//! The Statistical Studio's engine entry point: run an analysis plan on a dataset.
//!
//! The dataset is ingested and, if configured, cleaned with the same explicit
//! rules as an experiment (duplicates, plausibility). Every analysis then runs
//! through `rustclinica_stats` and leaves a GlassBox step. The report has a
//! deterministic id (dataset, configuration, engine version) and a results hash.

use crate::pipeline::DataSource;
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::ENGINE_VERSION;
use rustclinica_core::{Column, Dataset, Result};
use rustclinica_data::{profile_dataset, DatasetProfile};
use rustclinica_glassbox::Trace;
use rustclinica_quality::{clean, CleaningConfig, ImplausibleAction, PlausibilityRule};
use rustclinica_stats::analysis::{run_plan, AnalysisPlan, AnalysisResult, AnalysisSpec};
use rustclinica_stats::signal::Detrend;
use rustclinica_stats::signal_analysis::{EcgSpec, SpectrumMethod, SpectrumSpec};
use rustclinica_stats::survival::{LogRankWeight, SurvivalSpec};
use rustclinica_stats::table_one::TableOneSpec;
use rustclinica_stats::tests::Adjustment;
use serde::{Deserialize, Serialize};

pub const STATISTICS_SCHEMA_VERSION: u32 = 1;

/// Optional cleaning before analysis (the same rules as an experiment).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatisticsCleaning {
    #[serde(default)]
    pub drop_duplicates: bool,
    #[serde(default)]
    pub id_columns: Vec<String>,
    #[serde(default)]
    pub plausibility_rules: Vec<PlausibilityRule>,
    pub implausible_action: ImplausibleAction,
}

/// What to analyse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatisticsConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleaning: Option<StatisticsCleaning>,
    #[serde(flatten)]
    pub plan: AnalysisPlan,
}

/// The complete, reproducible result of an analysis plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatisticsReport {
    pub schema_version: u32,
    pub engine_version: String,
    pub report_id: String,
    pub dataset_sha256: String,
    pub config: StatisticsConfig,
    pub profile: DatasetProfile,
    /// Rows analysed (after cleaning).
    pub rows_analysed: usize,
    pub results: Vec<AnalysisResult>,
    pub trace: Trace,
    pub results_sha256: String,
}

/// A suggested starting plan: Table 1 by the likely outcome, identifiers left
/// out, with the experiment's default cleaning rules.
pub fn default_statistics_config(d: &Dataset) -> StatisticsConfig {
    if let Some(cfg) = signal_config(d) {
        return cfg;
    }
    let p = crate::default_config(d);
    StatisticsConfig {
        cleaning: Some(StatisticsCleaning {
            drop_duplicates: p.drop_duplicates,
            id_columns: p.id_columns.clone(),
            plausibility_rules: p.plausibility_rules.clone(),
            implausible_action: p.implausible_action,
        }),
        plan: AnalysisPlan {
            analyses: {
                let mut a = vec![AnalysisSpec::TableOne(TableOneSpec {
                    group: Some(p.target.clone()),
                    variables: vec![],
                    exclude: p.id_columns,
                    nonnormal: vec![],
                    normal: vec![],
                    tests: true,
                    smd: true,
                })];
                // A follow-up time next to a binary outcome suggests survival data.
                if let Some(time) = follow_up_column(d, &p.target) {
                    a.push(AnalysisSpec::KaplanMeier(SurvivalSpec {
                        time,
                        event: p.target.clone(),
                        event_level: None,
                        group: None,
                        weight: LogRankWeight::LogRank,
                        times: vec![],
                    }));
                }
                a
            },
            adjustment: Adjustment::None,
        },
    }
}

/// The sampling rate of a recording: a column named like time (`time`, `time_s`, `t`,
/// `seconds`) rising in equal steps over at least 500 rows.
pub fn sampling_rate(d: &Dataset) -> Option<(String, f64)> {
    if d.n_rows() < 500 {
        return None;
    }
    d.names().iter().find_map(|n| {
        let lower = n.to_lowercase();
        if !(lower == "t" || lower.starts_with("time") || lower == "seconds" || lower == "sec") {
            return None;
        }
        let Column::Numeric(v) = d.column(n).ok()? else {
            return None;
        };
        let t: Vec<f64> = v.iter().map(|x| x.unwrap_or(f64::NAN)).collect();
        let step = (t[t.len() - 1] - t[0]) / (t.len() - 1) as f64;
        if step.is_nan()
            || step <= 0.0
            || t.windows(2)
                .any(|w| ((w[1] - w[0]) - step).abs() > 0.01 * step + 1e-9)
        {
            return None;
        }
        Some((n.clone(), (1.0 / step * 1e6).round() / 1e6))
    })
}

/// For a recording (see [`sampling_rate`]): R peaks and HRV for an ECG-named column, and a
/// power spectrum of every other numeric signal. No cleaning and no Table 1.
fn signal_config(d: &Dataset) -> Option<StatisticsConfig> {
    let (time, fs) = sampling_rate(d)?;
    let mut analyses = Vec::new();
    for n in d.names() {
        if *n == time || !matches!(d.column(n), Ok(Column::Numeric(_))) {
            continue;
        }
        if n.to_lowercase().contains("ecg") {
            analyses.push(AnalysisSpec::Ecg(EcgSpec {
                signal: n.clone(),
                fs,
                rate_changes: true,
            }));
        } else {
            analyses.push(AnalysisSpec::Spectrum(SpectrumSpec {
                signal: n.clone(),
                fs,
                method: SpectrumMethod::Welch,
                segment_seconds: (d.n_rows() as f64 / fs / 4.0).clamp(1.0, 60.0),
                overlap: 0.5,
                detrend: Detrend::Constant,
                bands: vec![],
            }));
        }
    }
    Some(StatisticsConfig {
        cleaning: None,
        plan: AnalysisPlan {
            analyses,
            adjustment: Adjustment::None,
        },
    })
}

/// A numeric, non-negative column named like a follow-up time (time, days, follow-up,
/// duration, survival), when the target is binary.
fn follow_up_column(d: &Dataset, target: &str) -> Option<String> {
    let binary = match d.column(target).ok()? {
        Column::Numeric(v) => v.iter().flatten().all(|x| *x == 0.0 || *x == 1.0),
        Column::Categorical(v) => {
            let mut l: Vec<&String> = v.iter().flatten().collect();
            l.sort();
            l.dedup();
            l.len() == 2
        }
    };
    if !binary {
        return None;
    }
    d.names().iter().find_map(|n| {
        let lower = n.to_lowercase();
        let named = ["time", "days", "follow", "duration", "survival"]
            .iter()
            .any(|k| lower.contains(k));
        match d.column(n).ok()? {
            Column::Numeric(v) if named && n != target && v.iter().flatten().all(|x| *x >= 0.0) => {
                Some(n.clone())
            }
            _ => None,
        }
    })
}

/// Run a statistics configuration on a dataset from any supported source.
pub fn analyze_source(src: DataSource, cfg: &StatisticsConfig) -> Result<StatisticsReport> {
    let dataset_sha256 = sha256_hex(src.bytes());
    let mut trace = Trace::default();
    let (raw, s) = src.load()?;
    trace.push(s);
    let profile = profile_dataset(&raw);
    let data = match &cfg.cleaning {
        Some(c) => {
            let (d, s) = clean(
                &raw,
                &CleaningConfig {
                    drop_duplicates: c.drop_duplicates,
                    ignore_for_duplicates: c.id_columns.clone(),
                    plausibility_rules: c.plausibility_rules.clone(),
                    implausible_action: c.implausible_action,
                    require_present: vec![],
                },
            )?;
            trace.push(s);
            d
        }
        None => raw,
    };
    let (results, steps) = run_plan(&data, &cfg.plan);
    for s in steps {
        trace.push(s);
    }
    let config_json = serde_json::to_string(cfg).unwrap_or_default();
    let report_id =
        sha256_hex(format!("{dataset_sha256}\n{config_json}\n{ENGINE_VERSION}").as_bytes());
    let mut r = StatisticsReport {
        schema_version: STATISTICS_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id,
        dataset_sha256,
        config: cfg.clone(),
        profile,
        rows_analysed: data.n_rows(),
        results,
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = statistics_hash(&r);
    Ok(r)
}

/// Run a statistics configuration on CSV text.
pub fn analyze(csv: &str, cfg: &StatisticsConfig) -> Result<StatisticsReport> {
    analyze_source(DataSource::Csv(csv), cfg)
}

/// Results hash of a statistics report (timings excluded).
pub fn statistics_hash(r: &StatisticsReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// The whole report as Markdown: provenance header, then every result.
pub fn statistics_markdown(r: &StatisticsReport) -> String {
    let mut out = format!(
        "# Statistical report\n\n- Report: `{}`\n- Dataset SHA-256: `{}`\n- Results SHA-256: `{}`\n- Engine: RustClinica {}\n- Rows analysed: {}{}\n- Multiple comparisons: {} adjustment\n\n",
        r.report_id,
        r.dataset_sha256,
        r.results_sha256,
        r.engine_version,
        r.rows_analysed,
        if r.config.cleaning.is_some() { " (after cleaning)" } else { "" },
        r.config.plan.adjustment.label(),
    );
    out.push_str(&rustclinica_stats::analysis::results_markdown(&r.results));
    let skipped: Vec<String> = r
        .trace
        .steps
        .iter()
        .flat_map(|s| {
            s.warnings
                .iter()
                .filter(|w| w.starts_with("Not computed"))
                .map(move |w| format!("- {}: {w}", s.title))
        })
        .collect();
    if !skipped.is_empty() {
        out.push_str(&format!(
            "## Analyses not computed\n\n{}\n",
            skipped.join("\n")
        ));
    }
    out.push_str("\n_Synthetic or de-identified data only. Statistical results support, and do not replace, clinical and methodological judgement._\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use rustclinica_data::{read_csv, IngestOptions};
    use rustclinica_stats::analysis::AnalysisOutput;

    #[test]
    fn default_table_one_on_the_sample() {
        let csv = sample::generate();
        let (d, _) = read_csv(&csv, &IngestOptions::default()).unwrap();
        let cfg = default_statistics_config(&d);
        let a = analyze(&csv, &cfg).unwrap();
        let b = analyze(&csv, &cfg).unwrap();
        assert_eq!(a.results_sha256, b.results_sha256, "deterministic");
        assert_eq!(a.results_sha256, statistics_hash(&a));
        let AnalysisOutput::TableOne(t) = &a.results[0].output else {
            panic!("expected Table 1")
        };
        assert_eq!(t.groups.len(), 2);
        assert!(t.rows.iter().all(|r| r.variable != "patient_id"));
        let lactate = t.rows.iter().find(|r| r.variable == "lactate").unwrap();
        assert!(
            lactate.test.as_ref().unwrap().p_value < 0.001,
            "lactate drives the synthetic outcome"
        );
        // Cleaning ran and is in the trace.
        assert!(a.trace.steps.iter().any(|s| s.id == "clean"));
        // The plan JSON round-trips with the flattened layout.
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("\"analyses\""));
        let back: StatisticsConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cfg);
        // The Markdown report carries its provenance and Table 1.
        let md = statistics_markdown(&a);
        assert!(md.contains(&a.report_id) && md.contains(&a.results_sha256));
        assert!(md.contains("| Characteristic | Overall"));
        assert!(md.contains("Multiple comparisons: no adjustment"));
    }

    #[test]
    fn failed_analyses_are_listed_not_hidden() {
        use rustclinica_stats::analysis::AnalysisSpec;
        let csv = sample::generate();
        let (d, _) = read_csv(&csv, &IngestOptions::default()).unwrap();
        let mut cfg = default_statistics_config(&d);
        cfg.plan.analyses.push(AnalysisSpec::Mcnemar {
            first: "sex".into(),
            second: "no_such_column".into(),
        });
        let r = analyze(&csv, &cfg).unwrap();
        assert_eq!(r.results.len(), 1, "the failed analysis has no result");
        let md = statistics_markdown(&r);
        assert!(md.contains("## Analyses not computed"), "{md}");
    }

    #[test]
    fn recordings_get_a_signal_plan() {
        let csv = crate::sample::generate_signal();
        let (d, _) = DataSource::Csv(&csv).load().unwrap();
        assert_eq!(sampling_rate(&d), Some(("time_s".to_string(), 250.0)));
        let cfg = default_statistics_config(&d);
        assert!(cfg.cleaning.is_none());
        assert!(matches!(cfg.plan.analyses[0], AnalysisSpec::Ecg(_)));
        let r = analyze(&csv, &cfg).unwrap();
        assert_eq!(
            r.results.len(),
            2,
            "{:?}",
            r.trace
                .steps
                .iter()
                .map(|s| &s.warnings)
                .collect::<Vec<_>>()
        );
    }
}
