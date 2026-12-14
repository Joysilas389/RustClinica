//! Early-warning scores over time: patient trajectories, escalations and an audit of how often
//! observations were taken, from a table of repeated observations.

use crate::ews::{news2, qsofa, Acvpu, News2, Qsofa, Risk, Spo2Scale, Vitals};
use crate::time::{parse_datetime_hours, TimeUnit};
use rustclinica_core::{Column, Dataset};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_stats::table_one::{render_grid, TableFormat};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Res<T> = std::result::Result<T, String>;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("trajectory.rs");
const EWS_SOURCE: &str = include_str!("ews.rs");

/// Which columns hold what. One row per set of observations; any vital-sign column may be
/// missing from the table, and any value may be blank.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EwsSpec {
    pub patient: String,
    pub time: String,
    /// Unit of a numeric time column (date-times need none).
    #[serde(default)]
    pub time_unit: TimeUnit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub respiratory_rate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spo2: Option<String>,
    /// Supplemental oxygen: yes/no, true/false, 1/0, air/oxygen, or a flow in L/min.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oxygen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub systolic_bp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulse: Option<String>,
    /// ACVPU letters or words, or a GCS total.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consciousness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<String>,
    /// A column with 1 or 2 giving the SpO2 scale of each row (scale 2 only where a clinician
    /// prescribed a target of 88–92%). Without it every row uses scale 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spo2_scale: Option<String>,
    /// Most hours between observations at an aggregate of 1–4 (the RCP says 4–6 hourly).
    #[serde(default = "six")]
    pub low_risk_interval_hours: f64,
    /// Window for the recent trend of each vital sign, hours.
    #[serde(default = "day")]
    pub trend_window_hours: f64,
}

fn six() -> f64 {
    6.0
}
fn day() -> f64 {
    24.0
}

impl EwsSpec {
    /// Guess the columns from their names. Returns `None` without a patient and a time column.
    pub fn detect(d: &Dataset) -> Option<EwsSpec> {
        let names: Vec<(String, String)> = d
            .names()
            .iter()
            .map(|n| (n.clone(), n.to_ascii_lowercase()))
            .collect();
        let find = |pred: &dyn Fn(&str) -> bool| -> Option<String> {
            names.iter().find(|(_, l)| pred(l)).map(|(n, _)| n.clone())
        };
        let has = |l: &str, keys: &[&str]| keys.iter().any(|k| l.contains(k));
        let patient = find(&|l| {
            has(
                l,
                &[
                    "patient",
                    "subject",
                    "mrn",
                    "encounter",
                    "admission",
                    "stay",
                ],
            ) || l == "id"
                || l.ends_with("_id")
        })?;
        let time = find(&|l| {
            l != patient.to_ascii_lowercase()
                && has(
                    l,
                    &[
                        "time", "date", "charted", "hour", "taken", "recorded", "minute",
                    ],
                )
        })?;
        let spo2 = find(&|l| {
            has(
                l,
                &["spo2", "sao2", "o2sat", "o2_sat", "sats", "saturation"],
            ) && !l.contains("scale")
        });
        let scale = find(&|l| l.contains("scale"));
        let oxygen = find(&|l| {
            !has(l, &["spo2", "sao2", "sat", "scale"])
                && has(l, &["oxygen", "o2", "fio2", "supplemental", "air"])
        });
        Some(EwsSpec {
            respiratory_rate: find(&|l| {
                has(l, &["resp", "rr", "breath"]) && !has(l, &["rri", "error"])
            }),
            spo2,
            oxygen,
            systolic_bp: find(&|l| has(l, &["systolic", "sbp", "sys_bp", "bp_sys"])),
            pulse: find(&|l| {
                has(l, &["pulse", "heart", "hr"]) && !has(l, &["hrv", "hour", "three", "chr"])
            }),
            consciousness: find(&|l| has(l, &["avpu", "acvpu", "conscious", "gcs", "mental"])),
            temperature: find(&|l| l.contains("temp")),
            spo2_scale: scale,
            patient,
            time,
            time_unit: TimeUnit::Hours,
            low_risk_interval_hours: six(),
            trend_window_hours: day(),
        })
    }

    fn vital_columns(&self) -> [(&'static str, &Option<String>); 8] {
        [
            ("respiratory rate", &self.respiratory_rate),
            ("SpO2", &self.spo2),
            ("air or oxygen", &self.oxygen),
            ("systolic BP", &self.systolic_bp),
            ("pulse", &self.pulse),
            ("consciousness", &self.consciousness),
            ("temperature", &self.temperature),
            ("SpO2 scale", &self.spo2_scale),
        ]
    }
}

/// One scored set of observations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredObservation {
    /// Source row id.
    pub row: usize,
    /// Hours since the patient's first observation.
    pub hours: f64,
    /// The time as recorded.
    pub time: String,
    pub vitals: Vitals,
    pub news2: News2,
    pub qsofa: Qsofa,
    /// Hours until the next observations were due (NEWS2 monitoring frequency); `None` when
    /// monitoring should be continuous or the band is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_within_hours: Option<f64>,
    /// Hours to the next observations (none after the last).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_after_hours: Option<f64>,
}

/// One vital sign over a patient's stay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VitalTrend {
    pub name: String,
    pub n: usize,
    pub first: f64,
    pub last: f64,
    pub min: f64,
    pub max: f64,
    /// Least-squares slope per hour over the whole stay (`None` with fewer than two times).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_per_hour: Option<f64>,
    /// Least-squares slope per hour over the last `trend_window_hours`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_slope_per_hour: Option<f64>,
}

/// One patient's early-warning trajectory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatientTrajectory {
    pub patient: String,
    pub observations: Vec<ScoredObservation>,
    /// Hours from the first to the last observation.
    pub duration_hours: f64,
    pub max_news2: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_risk: Option<Risk>,
    /// Hours to the first aggregate of 5 or more, or a red score.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_medium_hours: Option<f64>,
    /// Hours to the first aggregate of 7 or more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_high_hours: Option<f64>,
    /// Hours to the first positive qSOFA.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_qsofa_hours: Option<f64>,
    /// Observations followed by the next ones later than NEWS2 recommends.
    pub late: usize,
    /// Observations whose next ones were due (not the last, and the band known and not high).
    pub due: usize,
    pub trends: Vec<VitalTrend>,
}

/// Monitoring audit across the cohort.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitoringAudit {
    /// Observations whose next ones had a due time.
    pub due: usize,
    pub on_time: usize,
    pub late: usize,
    /// Median hours late, among late observations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_hours_late: Option<f64>,
    /// Observations at high risk, which call for continuous monitoring and are not audited.
    pub high_risk: usize,
    /// Observations whose band was unknown (missing values).
    pub unknown: usize,
}

/// Summary of the whole cohort.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CohortSummary {
    pub patients: usize,
    pub observations: usize,
    /// Observations with every NEWS2 parameter recorded.
    pub complete: usize,
    /// Number of observations at each aggregate NEWS2 (index 0–20).
    pub news2_counts: Vec<usize>,
    /// Patients by their highest band: low, low-medium, medium, high, unknown.
    pub max_risk_counts: Vec<(String, usize)>,
    pub patients_medium_or_above: usize,
    pub patients_high: usize,
    pub patients_qsofa_positive: usize,
    /// Median hours from the first observation to the first medium-or-above score, among
    /// patients who reached it after their first observation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_hours_to_medium: Option<f64>,
    pub audit: MonitoringAudit,
}

/// Result of an early-warning analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EwsResult {
    pub spec: EwsSpec,
    pub cohort: CohortSummary,
    pub patients: Vec<PatientTrajectory>,
    pub notes: Vec<String>,
}

pub(crate) fn text(c: &Column, i: usize) -> Option<String> {
    match c {
        Column::Numeric(v) => v[i].map(|x| {
            if x.fract() == 0.0 && x.abs() < 1e15 {
                format!("{}", x as i64)
            } else {
                format!("{x}")
            }
        }),
        Column::Categorical(v) => v[i].clone(),
    }
}

pub(crate) fn number(c: &Column, i: usize) -> Option<f64> {
    match c {
        Column::Numeric(v) => v[i],
        Column::Categorical(v) => v[i].as_deref().and_then(|s| s.trim().parse().ok()),
    }
}

fn oxygen(s: &str) -> Option<bool> {
    let t = s.trim().to_ascii_lowercase();
    match t.as_str() {
        "yes" | "y" | "true" | "t" | "o2" | "oxygen" | "on" => Some(true),
        "no" | "n" | "false" | "f" | "air" | "room air" | "ra" | "off" => Some(false),
        _ => t.parse::<f64>().ok().filter(|v| *v >= 0.0).map(|v| v > 0.0),
    }
}

/// Reads one vital sign from a set of observations.
type VitalGetter = fn(&Vitals) -> Option<f64>;

/// Least-squares slope of `y` on `t`.
pub(crate) fn slope(points: &[(f64, f64)]) -> Option<f64> {
    let n = points.len() as f64;
    if points.len() < 2 {
        return None;
    }
    let mt = points.iter().map(|p| p.0).sum::<f64>() / n;
    let my = points.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = points.iter().map(|p| (p.0 - mt).powi(2)).sum();
    if sxx <= 0.0 {
        return None;
    }
    Some(points.iter().map(|p| (p.0 - mt) * (p.1 - my)).sum::<f64>() / sxx)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

struct Raw {
    row: usize,
    patient: String,
    abs_hours: f64,
    time: String,
    vitals: Vitals,
    scale: Spo2Scale,
}

// @glassbox:begin extract_observations
/// Read the observation table: one entry per row with a patient and a time, values parsed and
/// implausible ones set missing.
fn extract_observations(d: &Dataset, spec: &EwsSpec, step: &mut StepBuilder) -> Res<Vec<Raw>> {
    let col = |name: &str| d.column(name).map_err(|e| e.to_string());
    let pc = col(&spec.patient)?;
    let tc = col(&spec.time)?;
    let opt = |c: &Option<String>| -> Res<Option<&Column>> { c.as_deref().map(col).transpose() };
    let (rr, sp, ox, sbp, hr, cons, temp, scale) = (
        opt(&spec.respiratory_rate)?,
        opt(&spec.spo2)?,
        opt(&spec.oxygen)?,
        opt(&spec.systolic_bp)?,
        opt(&spec.pulse)?,
        opt(&spec.consciousness)?,
        opt(&spec.temperature)?,
        opt(&spec.spo2_scale)?,
    );
    // Physiologically possible ranges; a value outside is a recording error, not a score.
    let plausible = |name: &str,
                     v: Option<f64>,
                     lo: f64,
                     hi: f64,
                     row: usize,
                     step: &mut StepBuilder| {
        match v {
            Some(x) if !(lo..=hi).contains(&x) => {
                step.exclude(row, format!("{name} {x} outside {lo}–{hi}: set missing"));
                None
            }
            v => v,
        }
    };
    let mut out = Vec::new();
    let mut unparsed_consciousness = 0;
    for i in 0..d.n_rows() {
        let row = d.row_ids()[i];
        let Some(patient) = text(pc, i) else {
            step.exclude(row, "no patient identifier");
            continue;
        };
        let time = text(tc, i);
        let abs_hours = match (tc, &time) {
            (_, None) => None,
            (Column::Numeric(v), _) => v[i].map(|x| spec.time_unit.hours(x)),
            (Column::Categorical(_), Some(s)) => parse_datetime_hours(s).or_else(|| {
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .map(|x| spec.time_unit.hours(x))
            }),
        };
        let Some(abs_hours) = abs_hours else {
            step.exclude(row, "no usable observation time");
            continue;
        };
        let c = cons.and_then(|c| text(c, i));
        let consciousness = c.as_deref().and_then(Acvpu::parse);
        if c.is_some() && consciousness.is_none() {
            unparsed_consciousness += 1;
        }
        let vitals = Vitals {
            respiratory_rate: plausible(
                "respiratory rate",
                rr.and_then(|c| number(c, i)),
                0.0,
                80.0,
                row,
                step,
            ),
            spo2: plausible(
                "SpO2",
                sp.and_then(|c| number(c, i)),
                40.0,
                100.0,
                row,
                step,
            ),
            on_oxygen: ox.and_then(|c| text(c, i)).as_deref().and_then(oxygen),
            systolic_bp: plausible(
                "systolic BP",
                sbp.and_then(|c| number(c, i)),
                30.0,
                300.0,
                row,
                step,
            ),
            pulse: plausible(
                "pulse",
                hr.and_then(|c| number(c, i)),
                15.0,
                300.0,
                row,
                step,
            ),
            consciousness,
            temperature: plausible(
                "temperature",
                temp.and_then(|c| number(c, i)),
                25.0,
                45.0,
                row,
                step,
            ),
        };
        let scale = if scale.and_then(|c| number(c, i)) == Some(2.0) {
            Spo2Scale::Scale2
        } else {
            Spo2Scale::Scale1
        };
        out.push(Raw {
            row,
            patient,
            abs_hours,
            time: time.unwrap_or_default(),
            vitals,
            scale,
        });
    }
    if unparsed_consciousness > 0 {
        step.warn(format!("{unparsed_consciousness} consciousness value(s) were not ACVPU or a GCS total and were treated as missing."));
    }
    Ok(out)
}
// @glassbox:end extract_observations

// @glassbox:begin trajectories
/// Score every observation, then follow each patient: escalations, trends of each vital sign
/// and whether the next observations came within the NEWS2 monitoring frequency.
fn trajectories(raw: Vec<Raw>, spec: &EwsSpec) -> Vec<PatientTrajectory> {
    let mut by_patient: BTreeMap<String, Vec<Raw>> = BTreeMap::new();
    for r in raw {
        by_patient.entry(r.patient.clone()).or_default().push(r);
    }
    let mut out = Vec::new();
    for (patient, mut rows) in by_patient {
        rows.sort_by(|a, b| a.abs_hours.total_cmp(&b.abs_hours).then(a.row.cmp(&b.row)));
        let t0 = rows[0].abs_hours;
        let mut obs: Vec<ScoredObservation> = rows
            .iter()
            .map(|r| {
                let n = news2(&r.vitals, r.scale);
                ScoredObservation {
                    row: r.row,
                    hours: r.abs_hours - t0,
                    time: r.time.clone(),
                    vitals: r.vitals,
                    due_within_hours: n.max_interval_hours(spec.low_risk_interval_hours),
                    news2: n,
                    qsofa: qsofa(&r.vitals),
                    next_after_hours: None,
                }
            })
            .collect();
        for k in 0..obs.len().saturating_sub(1) {
            obs[k].next_after_hours = Some(obs[k + 1].hours - obs[k].hours);
        }
        let due = obs
            .iter()
            .filter(|o| o.due_within_hours.is_some() && o.next_after_hours.is_some())
            .count();
        let late = obs
            .iter()
            .filter(|o| matches!((o.due_within_hours, o.next_after_hours), (Some(d), Some(n)) if n > d + 1e-9))
            .count();
        let first =
            |f: &dyn Fn(&ScoredObservation) -> bool| obs.iter().find(|o| f(o)).map(|o| o.hours);
        let first_medium_hours = first(&|o| o.news2.total >= 5 || o.news2.red_score);
        let first_high_hours = first(&|o| o.news2.total >= 7);
        let first_qsofa_hours = first(&|o| o.qsofa.positive == Some(true));
        let duration_hours = obs.last().map_or(0.0, |o| o.hours);
        let window_start = duration_hours - spec.trend_window_hours;
        let series: [(&str, VitalGetter); 5] = [
            ("respiratory rate", |v| v.respiratory_rate),
            ("SpO2", |v| v.spo2),
            ("systolic BP", |v| v.systolic_bp),
            ("pulse", |v| v.pulse),
            ("temperature", |v| v.temperature),
        ];
        let mut trends: Vec<VitalTrend> = series
            .iter()
            .filter_map(|(name, get)| {
                let p: Vec<(f64, f64)> = obs
                    .iter()
                    .filter_map(|o| Some((o.hours, get(&o.vitals)?)))
                    .collect();
                trend(name, &p, window_start)
            })
            .collect();
        let p: Vec<(f64, f64)> = obs
            .iter()
            .filter(|o| o.news2.complete)
            .map(|o| (o.hours, o.news2.total as f64))
            .collect();
        trends.extend(trend("NEWS2", &p, window_start));
        out.push(PatientTrajectory {
            patient,
            duration_hours,
            max_news2: obs.iter().map(|o| o.news2.total).max().unwrap_or(0),
            max_risk: obs.iter().filter_map(|o| o.news2.risk).max(),
            first_medium_hours,
            first_high_hours,
            first_qsofa_hours,
            late,
            due,
            trends,
            observations: obs,
        });
    }
    out
}
// @glassbox:end trajectories

fn trend(name: &str, p: &[(f64, f64)], window_start: f64) -> Option<VitalTrend> {
    let first = p.first()?.1;
    let recent: Vec<(f64, f64)> = p.iter().copied().filter(|x| x.0 >= window_start).collect();
    Some(VitalTrend {
        name: name.to_string(),
        n: p.len(),
        first,
        last: p.last()?.1,
        min: p.iter().map(|x| x.1).fold(f64::INFINITY, f64::min),
        max: p.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max),
        slope_per_hour: slope(p),
        recent_slope_per_hour: slope(&recent),
    })
}

// @glassbox:begin cohort_summary
/// Counts across patients, and the monitoring audit.
fn cohort_summary(patients: &[PatientTrajectory]) -> CohortSummary {
    let all = || patients.iter().flat_map(|p| p.observations.iter());
    let mut news2_counts = vec![0; 21];
    for o in all() {
        if o.news2.complete {
            news2_counts[o.news2.total as usize] += 1;
        }
    }
    let count = |r: Option<Risk>| patients.iter().filter(|p| p.max_risk == r).count();
    let mut late_by = Vec::new();
    let (mut due, mut late, mut high, mut unknown) = (0, 0, 0, 0);
    for o in all() {
        match (o.news2.risk, o.due_within_hours, o.next_after_hours) {
            (Some(Risk::High), _, _) => high += 1,
            (None, _, _) => unknown += 1,
            (_, Some(d), Some(n)) => {
                due += 1;
                if n > d + 1e-9 {
                    late += 1;
                    late_by.push(n - d);
                }
            }
            _ => {}
        }
    }
    CohortSummary {
        patients: patients.len(),
        observations: all().count(),
        complete: all().filter(|o| o.news2.complete).count(),
        news2_counts,
        max_risk_counts: vec![
            ("low".into(), count(Some(Risk::Low))),
            (
                "low-medium (red score)".into(),
                count(Some(Risk::LowMedium)),
            ),
            ("medium".into(), count(Some(Risk::Medium))),
            ("high".into(), count(Some(Risk::High))),
            ("unknown".into(), count(None)),
        ],
        patients_medium_or_above: patients
            .iter()
            .filter(|p| p.first_medium_hours.is_some())
            .count(),
        patients_high: patients
            .iter()
            .filter(|p| p.first_high_hours.is_some())
            .count(),
        patients_qsofa_positive: patients
            .iter()
            .filter(|p| p.first_qsofa_hours.is_some())
            .count(),
        median_hours_to_medium: median(
            patients
                .iter()
                .filter_map(|p| p.first_medium_hours.filter(|h| *h > 0.0))
                .collect(),
        ),
        audit: MonitoringAudit {
            due,
            on_time: due - late,
            late,
            median_hours_late: median(late_by),
            high_risk: high,
            unknown,
        },
    }
}
// @glassbox:end cohort_summary

/// Run an early-warning analysis on a table of repeated observations. Returns the result and
/// three GlassBox steps (read, score and follow, summarise).
pub fn run_ews(d: &Dataset, spec: &EwsSpec) -> Res<(EwsResult, Vec<StepRecord>)> {
    if !(spec.low_risk_interval_hours > 0.0 && spec.trend_window_hours > 0.0) {
        return Err("intervals and the trend window must be positive".into());
    }
    let mapped: Vec<String> = spec
        .vital_columns()
        .iter()
        .filter_map(|(k, c)| c.as_ref().map(|c| format!("{k}: {c}")))
        .collect();
    let mut s1 = StepBuilder::begin("ews_extract", "longitudinal", "Read the observations")
        .purpose("Turn each row into one time-stamped set of vital signs for one patient.")
        .method("Values are parsed by column; times are hours since each patient's first observation; values outside physiological limits are set missing and listed.")
        .implementation(Implementation::new(
            "rustclinica_longitudinal::trajectory::extract_observations",
            "crates/rustclinica-longitudinal/src/trajectory.rs",
            SOURCE,
        ))
        .parameters(serde_json::to_value(spec).unwrap_or_default())
        .input(d.n_rows(), d.n_cols(), &format!("{} rows; {}", d.n_rows(), mapped.join(", ")))
        .limitation("The column mapping is a guess unless the plan names the columns; check it.");
    let missing_params: Vec<&str> = spec
        .vital_columns()
        .iter()
        .take(7)
        .filter(|(_, c)| c.is_none())
        .map(|(k, _)| *k)
        .collect();
    let mut notes = Vec::new();
    if !missing_params.is_empty() {
        let n = format!(
            "No column for {}: NEWS2 is incomplete on every row, and its band is given only where the missing parameters could not change it.",
            missing_params.join(", ")
        );
        s1.warn(n.clone());
        notes.push(n);
    }
    if spec.spo2_scale.is_none() {
        notes.push("Every row uses SpO2 scale 1. Scale 2 applies only where a clinician prescribed a target of 88–92%; add a scale column to use it.".into());
    }
    let raw = extract_observations(d, spec, &mut s1)?;
    if raw.is_empty() {
        return Err("no row has both a patient and a usable time".into());
    }
    s1.output(raw.len(), 9, "observation sets");
    let mut steps = vec![s1.finish()];

    let mut s2 = StepBuilder::begin("ews_trajectories", "longitudinal", "Score NEWS2 and qSOFA and follow each patient")
        .purpose("Score every set of observations and follow each patient over time.")
        .method("NEWS2 (Royal College of Physicians, 2017) and qSOFA (Seymour et al., 2016) per observation; first times at medium and high risk; least-squares trends of each vital sign over the stay and the recent window; the NEWS2 monitoring frequency against the time to the next observations.")
        .implementation(Implementation::new("rustclinica_longitudinal::ews::news2", "crates/rustclinica-longitudinal/src/ews.rs", EWS_SOURCE))
        .implementation(Implementation::new("rustclinica_longitudinal::ews::qsofa", "crates/rustclinica-longitudinal/src/ews.rs", EWS_SOURCE))
        .implementation(Implementation::new(
            "rustclinica_longitudinal::trajectory::trajectories",
            "crates/rustclinica-longitudinal/src/trajectory.rs",
            SOURCE,
        ))
        .parameters(serde_json::json!({
            "low_risk_interval_hours": spec.low_risk_interval_hours,
            "trend_window_hours": spec.trend_window_hours,
        }))
        .input(raw.len(), 9, "observation sets")
        .limitation("NEWS2 and qSOFA are aids to clinical judgement, validated for adults; NEWS2 is not for children or pregnancy. A score from incomplete observations can understate risk.")
        .limitation("Trends are straight-line summaries; they do not forecast.");
    let patients = trajectories(raw, spec);
    s2.output(patients.len(), 0, "patient trajectories");
    steps.push(s2.finish());

    let mut s3 = StepBuilder::begin("ews_cohort", "longitudinal", "Summarise the cohort and audit monitoring")
        .purpose("Describe risk across patients and whether observations were repeated as often as NEWS2 recommends.")
        .method("Counts of patients by highest band; NEWS2 distribution; median time to the first medium-or-above score; observations followed later than due.")
        .implementation(Implementation::new(
            "rustclinica_longitudinal::trajectory::cohort_summary",
            "crates/rustclinica-longitudinal/src/trajectory.rs",
            SOURCE,
        ))
        .input(patients.len(), 0, "patient trajectories")
        .limitation("High-risk observations call for continuous monitoring, which a table of intermittent observations cannot show; they are counted, not audited.");
    let cohort = cohort_summary(&patients);
    if cohort.audit.unknown > 0 {
        s3.warn(format!(
            "{} observation(s) had too many missing values to give a band and are not audited.",
            cohort.audit.unknown
        ));
    }
    s3.output(cohort.patients, 0, "cohort summary");
    steps.push(s3.finish());
    Ok((
        EwsResult {
            spec: spec.clone(),
            cohort,
            patients,
            notes,
        },
        steps,
    ))
}

fn h(v: Option<f64>) -> String {
    v.map_or("—".into(), |x| format!("{x:.1}"))
}

/// The cohort table (one row per measure).
pub fn render_cohort(r: &EwsResult, format: TableFormat) -> String {
    let c = &r.cohort;
    let pct = |a: usize, b: usize| {
        if b == 0 {
            "—".to_string()
        } else {
            format!("{a} ({:.1}%)", 100.0 * a as f64 / b as f64)
        }
    };
    let mut rows: Vec<(bool, Vec<String>)> = vec![
        (false, vec!["Patients".into(), c.patients.to_string()]),
        (
            false,
            vec!["Observation sets".into(), c.observations.to_string()],
        ),
        (
            false,
            vec![
                "Complete NEWS2 (all seven parameters)".into(),
                pct(c.complete, c.observations),
            ],
        ),
        (
            false,
            vec!["Highest risk band, patients".into(), String::new()],
        ),
    ];
    for (k, v) in &c.max_risk_counts {
        rows.push((true, vec![k.clone(), pct(*v, c.patients)]));
    }
    rows.extend([
        (
            false,
            vec![
                "Reached medium risk or a red score".into(),
                pct(c.patients_medium_or_above, c.patients),
            ],
        ),
        (
            false,
            vec![
                "Reached high risk (NEWS2 ≥ 7)".into(),
                pct(c.patients_high, c.patients),
            ],
        ),
        (
            false,
            vec![
                "Positive qSOFA at any time".into(),
                pct(c.patients_qsofa_positive, c.patients),
            ],
        ),
        (
            false,
            vec![
                "Median hours to medium risk".into(),
                h(c.median_hours_to_medium),
            ],
        ),
        (
            false,
            vec![
                "Next observations on time".into(),
                pct(c.audit.on_time, c.audit.due),
            ],
        ),
        (
            false,
            vec![
                "Median hours late, when late".into(),
                h(c.audit.median_hours_late),
            ],
        ),
    ]);
    let notes = vec![format!(
        "NEWS2: Royal College of Physicians 2017; monitoring due within 12 h at 0, {} h at 1–4, 1 h at 5–6 or a red score; {} high-risk observation(s) need continuous monitoring and are not audited.",
        r.spec.low_risk_interval_hours, c.audit.high_risk
    )];
    render_grid(
        &["Measure".into(), "Value".into()],
        &rows,
        &notes,
        "Early-warning scores: cohort summary",
        format,
    )
}

/// One row per patient.
pub fn render_patients(r: &EwsResult, format: TableFormat) -> String {
    let head: Vec<String> = [
        "Patient",
        "Observations",
        "Hours",
        "Max NEWS2",
        "Highest band",
        "Hours to medium",
        "Hours to high",
        "Late",
        "NEWS2 trend /24 h",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let rows: Vec<(bool, Vec<String>)> = r
        .patients
        .iter()
        .map(|p| {
            let tr = p
                .trends
                .iter()
                .find(|t| t.name == "NEWS2")
                .and_then(|t| t.recent_slope_per_hour)
                .map_or("—".into(), |s| format!("{:+.1}", 24.0 * s));
            (
                false,
                vec![
                    p.patient.clone(),
                    p.observations.len().to_string(),
                    format!("{:.1}", p.duration_hours),
                    p.max_news2.to_string(),
                    p.max_risk.map_or("unknown".into(), |r| r.label().into()),
                    h(p.first_medium_hours),
                    h(p.first_high_hours),
                    format!("{}/{}", p.late, p.due),
                    tr,
                ],
            )
        })
        .collect();
    render_grid(&head, &rows, &["Late: observations followed later than the NEWS2 monitoring frequency, of those audited. Trend: least-squares slope of NEWS2 over the recent window.".into()], "Early-warning trajectories by patient", format)
}

/// The analysis as Markdown.
pub fn ews_markdown(r: &EwsResult) -> String {
    let mut out = String::from("## Early-warning scores\n\n");
    for n in &r.notes {
        out.push_str(&format!("> {n}\n\n"));
    }
    out.push_str(&render_cohort(r, TableFormat::Markdown));
    out.push('\n');
    out.push_str(&render_patients(r, TableFormat::Markdown));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ews::Risk;

    fn table(rows: &[[&str; 9]]) -> Dataset {
        let names = [
            "patient_id",
            "charted_at",
            "resp_rate",
            "spo2",
            "on_oxygen",
            "systolic_bp",
            "heart_rate",
            "acvpu",
            "temperature",
        ];
        let cols: Vec<Column> = (0..9)
            .map(|j| {
                if j == 0 || j == 1 || j == 4 || j == 7 {
                    Column::Categorical(
                        rows.iter()
                            .map(|r| (!r[j].is_empty()).then(|| r[j].to_string()))
                            .collect(),
                    )
                } else {
                    Column::Numeric(rows.iter().map(|r| r[j].parse().ok()).collect())
                }
            })
            .collect();
        Dataset::new(
            names.iter().map(|s| s.to_string()).collect(),
            cols,
            (0..rows.len()).collect(),
        )
        .unwrap()
    }

    #[test]
    fn follows_patients_and_audits_monitoring() {
        let d = table(&[
            // Patient A deteriorates: 0, then 3 (low; due in 6 h, came at 4 h), then 6 (medium;
            // due in 1 h, came at 3 h: late), then 9 (high).
            [
                "A",
                "2026-01-01 08:00",
                "16",
                "97",
                "no",
                "125",
                "72",
                "A",
                "36.8",
            ],
            [
                "A",
                "2026-01-01 20:00",
                "21",
                "95",
                "no",
                "120",
                "88",
                "A",
                "37.0",
            ],
            [
                "A",
                "2026-01-02 00:00",
                "23",
                "94",
                "no",
                "105",
                "112",
                "A",
                "38.0",
            ],
            [
                "A",
                "2026-01-02 03:00",
                "26",
                "92",
                "yes",
                "98",
                "118",
                "A",
                "38.6",
            ],
            // Patient B stays well; listed out of order; one implausible pulse.
            [
                "B",
                "2026-01-01 14:00",
                "14",
                "98",
                "no",
                "130",
                "400",
                "A",
                "36.5",
            ],
            [
                "B",
                "2026-01-01 09:00",
                "14",
                "98",
                "no",
                "130",
                "70",
                "A",
                "36.5",
            ],
            [
                "",
                "2026-01-01 10:00",
                "14",
                "98",
                "no",
                "130",
                "70",
                "A",
                "36.5",
            ],
        ]);
        let spec = EwsSpec::detect(&d).unwrap();
        assert_eq!(spec.patient, "patient_id");
        assert_eq!(spec.time, "charted_at");
        assert_eq!(spec.oxygen.as_deref(), Some("on_oxygen"));
        assert_eq!(spec.spo2.as_deref(), Some("spo2"));
        assert_eq!(spec.pulse.as_deref(), Some("heart_rate"));
        assert_eq!(spec.consciousness.as_deref(), Some("acvpu"));
        let (r, steps) = run_ews(&d, &spec).unwrap();
        assert_eq!(steps.len(), 3);
        assert!(steps.iter().all(|s| s
            .implementation
            .iter()
            .all(|i| !i.source.starts_with("// source markers"))));
        assert_eq!(
            steps[0].excluded_rows.len(),
            2,
            "{:?}",
            steps[0].excluded_rows
        );
        let a = &r.patients[0];
        let totals: Vec<u8> = a.observations.iter().map(|o| o.news2.total).collect();
        assert_eq!(totals, vec![0, 3, 6, 12]);
        assert_eq!(
            a.observations.iter().map(|o| o.hours).collect::<Vec<_>>(),
            vec![0.0, 12.0, 16.0, 19.0]
        );
        assert_eq!(
            (a.first_medium_hours, a.first_high_hours),
            (Some(16.0), Some(19.0))
        );
        assert_eq!(a.max_risk, Some(Risk::High));
        // 0 → due 12 h, next at 12 h (on time); 3 → due 6 h, next at 4 h; 6 → due 1 h, next at 3 h.
        assert_eq!((a.due, a.late), (3, 1));
        let b = &r.patients[1];
        assert_eq!(b.observations[0].time, "2026-01-01 09:00");
        assert_eq!(b.observations[1].vitals.pulse, None);
        assert!(!b.observations[1].news2.complete);
        assert_eq!(r.cohort.patients, 2);
        assert_eq!(r.cohort.audit.late, 1);
        assert_eq!(r.cohort.audit.median_hours_late, Some(2.0));
        assert_eq!(r.cohort.patients_high, 1);
        let rr = a
            .trends
            .iter()
            .find(|t| t.name == "respiratory rate")
            .unwrap();
        // Least-squares slope of (0,16), (12,21), (16,23), (19,26).
        let p = [(0.0, 16.0), (12.0, 21.0), (16.0, 23.0), (19.0, 26.0)];
        let (mt, my) = (47.0 / 4.0, 86.0 / 4.0);
        let sxy: f64 = p.iter().map(|q| (q.0 - mt) * (q.1 - my)).sum();
        let sxx: f64 = p.iter().map(|q| (q.0 - mt) * (q.0 - mt)).sum();
        assert!((rr.slope_per_hour.unwrap() - sxy / sxx).abs() < 1e-12);
        let md = ews_markdown(&r);
        assert!(md.contains("| A | 4 | 19.0 | 12 | high |"), "{md}");
        let csv = render_patients(&r, TableFormat::Csv);
        assert!(csv.lines().count() >= 3);
    }

    #[test]
    fn numeric_times_and_missing_columns() {
        let d = Dataset::new(
            vec!["subject".into(), "hours".into(), "resp_rate".into()],
            vec![
                Column::Categorical(vec![Some("1".into()), Some("1".into())]),
                Column::Numeric(vec![Some(0.0), Some(2.0)]),
                Column::Numeric(vec![Some(30.0), Some(16.0)]),
            ],
            vec![0, 1],
        )
        .unwrap();
        let spec = EwsSpec::detect(&d).unwrap();
        let (r, _) = run_ews(&d, &spec).unwrap();
        assert!(r.notes[0].contains("No column for SpO2"));
        // RR 30 scores 3; the six missing parameters could add up to 18 more, so the band is
        // unknown, but at least the red score is known.
        assert_eq!(r.patients[0].observations[0].news2.total, 3);
        assert_eq!(r.patients[0].observations[0].news2.risk, None);
        assert_eq!(r.cohort.audit.unknown, 2);
    }
}
