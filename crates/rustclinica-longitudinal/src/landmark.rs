//! Leakage-safe landmark datasets: one row per patient still at risk at each landmark time,
//! with features computed only from what was recorded up to that time and the outcome taken
//! from the horizon that follows (van Houwelingen, 2007).
//!
//! A model trained on a landmark dataset answers the question a clinician asks at the bedside:
//! "for this patient, observed until now, what is the chance of the event in the next H hours?"
//! The builder enforces the conditions that make that honest. A feature never sees a value
//! recorded after the landmark. A patient whose event came before the landmark, or who had
//! left, is not at risk and contributes no row. A patient who left during the horizon without
//! the event has an unknown outcome and is excluded (or, if the plan says so, counted as
//! negative). The train/test split keeps each patient's rows together.

use crate::time::{parse_datetime_hours, TimeUnit};
use crate::trajectory::{number, slope, text};
use rustclinica_core::{Column, Dataset};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_stats::table_one::{render_grid, TableFormat};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Res<T> = std::result::Result<T, String>;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("landmark.rs");

/// Where the event comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventSource {
    /// A row-level indicator (1/0, yes/no, true/false): the event happened at the time of the
    /// first row where it is set.
    Indicator { column: String },
    /// A column holding the event time, in the same format as the time column, on any row of
    /// the patient (blank when there was no event).
    Time { column: String },
}

impl EventSource {
    pub fn column(&self) -> &str {
        match self {
            EventSource::Indicator { column } | EventSource::Time { column } => column,
        }
    }
}

/// What a patient who leaves during the horizon without the event counts as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Censoring {
    /// Unknown outcome: the row is left out and counted.
    #[default]
    Exclude,
    /// No event: appropriate only when leaving means the event can no longer happen (for
    /// in-hospital deterioration, discharge alive).
    Negative,
}

/// Where hours are counted from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeOrigin {
    /// Each patient's first observation.
    #[default]
    FirstObservation,
    /// The recorded numbers themselves (already hours since admission, say).
    AsRecorded,
}

/// A summary of one predictor's history up to the landmark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Summary {
    /// The most recent value.
    Last,
    /// Hours from the most recent value to the landmark.
    HoursSinceLast,
    Mean,
    Min,
    Max,
    /// Least-squares slope per hour (two or more distinct times).
    Slope,
    /// Number of values recorded.
    Count,
}

impl Summary {
    pub const ALL: [Summary; 7] = [
        Summary::Last,
        Summary::HoursSinceLast,
        Summary::Mean,
        Summary::Min,
        Summary::Max,
        Summary::Slope,
        Summary::Count,
    ];
    pub fn suffix(self) -> &'static str {
        match self {
            Summary::Last => "last",
            Summary::HoursSinceLast => "hours_since_last",
            Summary::Mean => "mean",
            Summary::Min => "min",
            Summary::Max => "max",
            Summary::Slope => "slope_per_hour",
            Summary::Count => "count",
        }
    }
}

/// The landmark design.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LandmarkSpec {
    pub patient: String,
    pub time: String,
    /// Unit of a numeric time column (date-times need none).
    #[serde(default)]
    pub time_unit: TimeUnit,
    #[serde(default)]
    pub time_origin: TimeOrigin,
    /// Time-varying numeric columns, summarised up to each landmark.
    pub predictors: Vec<String>,
    /// Patient-level columns (age, sex): the first value recorded at or before the landmark.
    #[serde(default)]
    pub baseline: Vec<String>,
    pub event: EventSource,
    /// Landmark times, hours from the origin.
    pub landmarks: Vec<f64>,
    /// Prediction horizon after each landmark, hours: the outcome is the event in (L, L + H].
    pub horizon_hours: f64,
    /// Use only values from the last this-many hours before the landmark (all history if unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookback_hours: Option<f64>,
    #[serde(default = "all_summaries")]
    pub summaries: Vec<Summary>,
    /// A column with the time observation ended (discharge, say), in the time column's format.
    /// Without it, follow-up ends at the patient's last row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up_end: Option<String>,
    #[serde(default)]
    pub censoring: Censoring,
    /// Share of patients held out for testing.
    #[serde(default = "quarter")]
    pub test_fraction: f64,
    #[serde(default = "default_seed")]
    pub seed: u64,
}

fn all_summaries() -> Vec<Summary> {
    Summary::ALL.to_vec()
}
fn quarter() -> f64 {
    0.25
}
fn default_seed() -> u64 {
    20_260_101
}

impl LandmarkSpec {
    /// Guess the design from column names and contents: a patient and a time column, an event
    /// indicator, time-varying numeric predictors and patient-level baseline columns. Landmarks
    /// at 24, 48 and 72 hours with a 24-hour horizon. `None` without a patient, a time and an
    /// event column.
    pub fn detect(d: &Dataset) -> Option<LandmarkSpec> {
        let ews = crate::trajectory::EwsSpec::detect(d)?;
        let (patient, time) = (ews.patient, ews.time);
        let lower = |n: &str| n.to_ascii_lowercase();
        let event = d
            .names()
            .iter()
            .find(|n| {
                let l = lower(n);
                [
                    "deterior", "event", "outcome", "death", "died", "icu", "transfer", "arrest",
                    "escalat",
                ]
                .iter()
                .any(|k| l.contains(k))
                    && !l.contains("time")
                    && !l.contains("hour")
            })?
            .clone();
        let (predictors, baseline) = classify_columns(d, &patient, &[&time, &event]);
        let numeric_time = matches!(d.column(&time).ok()?, Column::Numeric(_));
        Some(LandmarkSpec {
            patient,
            time,
            time_unit: TimeUnit::Hours,
            time_origin: if numeric_time {
                TimeOrigin::AsRecorded
            } else {
                TimeOrigin::FirstObservation
            },
            predictors,
            baseline,
            event: EventSource::Indicator { column: event },
            landmarks: vec![24.0, 48.0, 72.0],
            horizon_hours: 24.0,
            lookback_hours: None,
            summaries: all_summaries(),
            follow_up_end: None,
            censoring: Censoring::Exclude,
            test_fraction: quarter(),
            seed: default_seed(),
        })
    }

    /// The name of the outcome column.
    pub fn outcome_column(&self) -> String {
        format!("event_within_{}h", fmt_hours(self.horizon_hours))
    }
}

/// Split the columns other than the patient and `skip` into time-varying numeric predictors and
/// patient-level (constant within every patient) baseline columns.
pub fn classify_columns(d: &Dataset, patient: &str, skip: &[&str]) -> (Vec<String>, Vec<String>) {
    let (mut predictors, mut baseline) = (Vec::new(), Vec::new());
    let Ok(pc) = d.column(patient) else {
        return (predictors, baseline);
    };
    for (name, col) in d.names().iter().zip(d.columns()) {
        if name == patient || skip.contains(&name.as_str()) {
            continue;
        }
        let mut first: BTreeMap<String, String> = BTreeMap::new();
        let mut constant = true;
        for i in 0..col.len() {
            let (Some(p), Some(v)) = (text(pc, i), text(col, i)) else {
                continue;
            };
            if first.entry(p).or_insert_with(|| v.clone()) != &v {
                constant = false;
                break;
            }
        }
        if constant {
            baseline.push(name.clone());
        } else if matches!(col, Column::Numeric(_)) {
            predictors.push(name.clone());
        }
    }
    (predictors, baseline)
}

fn fmt_hours(h: f64) -> String {
    if h.fract() == 0.0 {
        format!("{h:.0}")
    } else {
        format!("{h}")
    }
}

/// Patients and rows at one landmark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LandmarkSummary {
    pub landmark_hours: f64,
    /// Patients still at risk (no event yet, still observed) who give a row.
    pub rows: usize,
    pub events: usize,
    pub negatives: usize,
    /// Left during the horizon without the event (excluded, or counted negative).
    pub censored: usize,
    /// Not at risk: the event came at or before the landmark.
    pub event_before: usize,
    /// Not at risk: follow-up ended before the landmark.
    pub left_before: usize,
    /// Event share among the rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prevalence: Option<f64>,
}

/// The checks that the dataset holds no information from after each landmark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeakageAudit {
    /// Observations summarised into features, over all landmark rows.
    pub observations_used: usize,
    /// Observations of at-risk patients recorded after the landmark and therefore ignored.
    pub observations_after_landmark: usize,
    /// Observations before the lookback window, ignored.
    pub observations_before_lookback: usize,
    /// Landmark rows whose features used any value from after the landmark (must be 0).
    pub rows_using_future_values: usize,
    /// Landmark rows whose outcome window began at or before the landmark (must be 0).
    pub rows_with_outcome_before_landmark: usize,
    /// Patients with rows in both the training and the test partition (must be 0).
    pub patients_in_both_partitions: usize,
    /// Largest time from a used observation to its landmark, hours (≤ 0 for every row).
    pub latest_used_minus_landmark: f64,
    pub passed: bool,
}

/// The patient-grouped split.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitSummary {
    pub train_rows: usize,
    pub test_rows: usize,
    pub train_patients: usize,
    pub test_patients: usize,
    pub train_events: usize,
    pub test_events: usize,
}

/// Missing values of one feature column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureMissing {
    pub column: String,
    pub missing: usize,
    pub fraction: f64,
}

/// A landmark dataset and what was done to build it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LandmarkResult {
    pub spec: LandmarkSpec,
    pub patients: usize,
    pub patients_with_event: usize,
    pub rows: usize,
    pub columns: Vec<String>,
    pub outcome_column: String,
    pub feature_columns: Vec<String>,
    pub landmarks: Vec<LandmarkSummary>,
    pub audit: LeakageAudit,
    pub split: SplitSummary,
    pub missing: Vec<FeatureMissing>,
    /// The first rows of the dataset as text, for display.
    pub preview: Vec<Vec<String>>,
    pub notes: Vec<String>,
}

struct Obs {
    t: f64,
    values: Vec<Option<f64>>,
    baseline: Vec<Option<String>>,
}

struct Patient {
    id: String,
    obs: Vec<Obs>,
    event: Option<f64>,
    end: f64,
}

fn truthy(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "yes" | "y" | "true" | "t" => Some(true),
        "0" | "no" | "n" | "false" | "f" => Some(false),
        x => x.parse::<f64>().ok().map(|v| v != 0.0),
    }
}

/// A patient's observations, earliest event time and latest end of follow-up while reading.
type Gathered = (Vec<Obs>, Option<f64>, Option<f64>);

// @glassbox:begin read_patients
/// Group the rows by patient in time order, with each patient's event time and end of
/// follow-up, in hours from the chosen origin.
fn read_patients(d: &Dataset, spec: &LandmarkSpec, step: &mut StepBuilder) -> Res<Vec<Patient>> {
    let col = |name: &str| d.column(name).map_err(|e| e.to_string());
    let pc = col(&spec.patient)?;
    let tc = col(&spec.time)?;
    let ec = col(spec.event.column())?;
    let fc = spec.follow_up_end.as_deref().map(col).transpose()?;
    let preds = spec
        .predictors
        .iter()
        .map(|c| col(c))
        .collect::<Res<Vec<_>>>()?;
    let bases = spec
        .baseline
        .iter()
        .map(|c| col(c))
        .collect::<Res<Vec<_>>>()?;
    for (name, c) in spec.predictors.iter().zip(&preds) {
        if !matches!(c, Column::Numeric(_)) {
            return Err(format!("predictor {name} is not numeric"));
        }
    }
    let to_hours = |c: &Column, i: usize| -> Option<f64> {
        match c {
            Column::Numeric(v) => v[i].map(|x| spec.time_unit.hours(x)),
            Column::Categorical(v) => v[i].as_deref().and_then(|s| {
                parse_datetime_hours(s)
                    .or_else(|| s.trim().parse().ok().map(|x| spec.time_unit.hours(x)))
            }),
        }
    };
    let mut by: BTreeMap<String, Gathered> = BTreeMap::new();
    for i in 0..d.n_rows() {
        let row = d.row_ids()[i];
        let Some(p) = text(pc, i) else {
            step.exclude(row, "no patient");
            continue;
        };
        let Some(t) = to_hours(tc, i) else {
            step.exclude(row, "no usable time");
            continue;
        };
        let e = by.entry(p).or_insert_with(|| (Vec::new(), None, None));
        match &spec.event {
            EventSource::Indicator { .. } => {
                if text(ec, i).as_deref().and_then(truthy) == Some(true) {
                    e.1 = Some(e.1.map_or(t, |x: f64| x.min(t)));
                }
            }
            EventSource::Time { .. } => {
                if let Some(et) = to_hours(ec, i) {
                    e.1 = Some(e.1.map_or(et, |x: f64| x.min(et)));
                }
            }
        }
        if let Some(f) = fc.and_then(|c| to_hours(c, i)) {
            e.2 = Some(e.2.map_or(f, |x: f64| x.max(f)));
        }
        e.0.push(Obs {
            t,
            values: preds.iter().map(|c| number(c, i)).collect(),
            baseline: bases.iter().map(|c| text(c, i)).collect(),
        });
    }
    let mut out = Vec::with_capacity(by.len());
    for (id, (mut obs, event, end)) in by {
        obs.sort_by(|a, b| a.t.total_cmp(&b.t));
        let origin = match spec.time_origin {
            TimeOrigin::FirstObservation => obs[0].t,
            TimeOrigin::AsRecorded => 0.0,
        };
        for o in &mut obs {
            o.t -= origin;
        }
        let event = event.map(|e| e - origin);
        let last = obs.last().map_or(0.0, |o| o.t);
        let end = end
            .map(|e| e - origin)
            .unwrap_or(last)
            .max(last)
            .max(event.unwrap_or(f64::NEG_INFINITY));
        out.push(Patient {
            id,
            obs,
            event,
            end,
        });
    }
    Ok(out)
}
// @glassbox:end read_patients

struct Built {
    patient: String,
    landmark: f64,
    baseline: Vec<Option<String>>,
    features: Vec<Option<f64>>,
    outcome: f64,
}

// @glassbox:begin landmark_rows
/// One row per patient at risk at each landmark. Features use only observations with
/// time ≤ L (and ≥ L − lookback); the outcome is the event in (L, L + H]. Every row is checked
/// against both rules as it is built.
fn landmark_rows(
    patients: &[Patient],
    spec: &LandmarkSpec,
) -> (Vec<Built>, Vec<LandmarkSummary>, LeakageAudit) {
    let h = spec.horizon_hours;
    let mut rows = Vec::new();
    let mut summaries = Vec::new();
    let mut audit = LeakageAudit {
        observations_used: 0,
        observations_after_landmark: 0,
        observations_before_lookback: 0,
        rows_using_future_values: 0,
        rows_with_outcome_before_landmark: 0,
        patients_in_both_partitions: 0,
        latest_used_minus_landmark: f64::NEG_INFINITY,
        passed: true,
    };
    for &l in &spec.landmarks {
        let mut s = LandmarkSummary {
            landmark_hours: l,
            rows: 0,
            events: 0,
            negatives: 0,
            censored: 0,
            event_before: 0,
            left_before: 0,
            prevalence: None,
        };
        for p in patients {
            if p.event.is_some_and(|e| e <= l) {
                s.event_before += 1;
                continue;
            }
            if p.end < l || p.obs[0].t > l {
                s.left_before += 1;
                continue;
            }
            let outcome = match p.event {
                Some(e) if e <= l + h => 1.0,
                _ if p.end >= l + h => 0.0,
                _ => {
                    s.censored += 1;
                    match spec.censoring {
                        Censoring::Exclude => continue,
                        Censoring::Negative => 0.0,
                    }
                }
            };
            // The history the features may see.
            let from = spec.lookback_hours.map_or(f64::NEG_INFINITY, |w| l - w);
            let seen: Vec<&Obs> = p.obs.iter().filter(|o| o.t <= l && o.t >= from).collect();
            audit.observations_after_landmark += p.obs.iter().filter(|o| o.t > l).count();
            audit.observations_before_lookback += p.obs.iter().filter(|o| o.t < from).count();
            audit.observations_used += seen.len();
            let latest = seen.iter().map(|o| o.t).fold(f64::NEG_INFINITY, f64::max);
            audit.latest_used_minus_landmark = audit.latest_used_minus_landmark.max(latest - l);
            if latest > l {
                audit.rows_using_future_values += 1;
            }
            if p.event.is_some_and(|e| e <= l) {
                audit.rows_with_outcome_before_landmark += 1;
            }
            let mut features = Vec::with_capacity(spec.predictors.len() * spec.summaries.len());
            for k in 0..spec.predictors.len() {
                let pts: Vec<(f64, f64)> = seen
                    .iter()
                    .filter_map(|o| o.values[k].map(|v| (o.t, v)))
                    .collect();
                let n = pts.len();
                for sm in &spec.summaries {
                    features.push(match sm {
                        Summary::Last => pts.last().map(|p| p.1),
                        Summary::HoursSinceLast => pts.last().map(|p| l - p.0),
                        Summary::Mean => {
                            (n > 0).then(|| pts.iter().map(|p| p.1).sum::<f64>() / n as f64)
                        }
                        Summary::Min => pts.iter().map(|p| p.1).reduce(f64::min),
                        Summary::Max => pts.iter().map(|p| p.1).reduce(f64::max),
                        Summary::Slope => slope(&pts),
                        Summary::Count => Some(n as f64),
                    });
                }
            }
            let baseline = (0..spec.baseline.len())
                .map(|k| {
                    p.obs
                        .iter()
                        .filter(|o| o.t <= l)
                        .find_map(|o| o.baseline[k].clone())
                })
                .collect();
            if outcome == 1.0 {
                s.events += 1;
            } else {
                s.negatives += 1;
            }
            s.rows += 1;
            rows.push(Built {
                patient: p.id.clone(),
                landmark: l,
                baseline,
                features,
                outcome,
            });
        }
        s.prevalence = (s.rows > 0).then(|| s.events as f64 / s.rows as f64);
        summaries.push(s);
    }
    if !audit.latest_used_minus_landmark.is_finite() {
        audit.latest_used_minus_landmark = 0.0;
    }
    audit.passed =
        audit.rows_using_future_values == 0 && audit.rows_with_outcome_before_landmark == 0;
    (rows, summaries, audit)
}
// @glassbox:end landmark_rows

/// Build a landmark dataset. Returns the dataset (patient, landmark, baseline columns,
/// features, outcome, split), a summary and three GlassBox steps (read, build and audit,
/// patient-grouped split).
pub fn build_landmarks(
    d: &Dataset,
    spec: &LandmarkSpec,
) -> Res<(Dataset, LandmarkResult, Vec<StepRecord>)> {
    if spec.landmarks.is_empty() {
        return Err("give at least one landmark time".into());
    }
    if spec.landmarks.iter().any(|l| !l.is_finite() || *l < 0.0) {
        return Err("landmark times must be zero or more hours".into());
    }
    if spec.horizon_hours.is_nan() || spec.horizon_hours <= 0.0 {
        return Err("the horizon must be positive".into());
    }
    if spec.lookback_hours.is_some_and(|w| w.is_nan() || w <= 0.0) {
        return Err("the lookback window must be positive".into());
    }
    if spec.predictors.is_empty() && spec.baseline.is_empty() {
        return Err("choose at least one predictor or baseline column".into());
    }
    if spec.summaries.is_empty() && !spec.predictors.is_empty() {
        return Err("choose at least one summary".into());
    }
    let mut landmarks = spec.landmarks.clone();
    landmarks.sort_by(f64::total_cmp);
    landmarks.dedup();
    let spec = &LandmarkSpec {
        landmarks,
        ..spec.clone()
    };

    let mut s1 = StepBuilder::begin("landmark_read", "longitudinal", "Read each patient's observations and event")
        .purpose("Put each patient's rows in time order and find when the event happened and when follow-up ended.")
        .method("Times become hours from the chosen origin. The event time is the first row with the indicator set (or the earliest event time recorded); follow-up ends at the last row, the event, or the end-of-follow-up column, whichever is latest.")
        .implementation(Implementation::new("rustclinica_longitudinal::landmark::read_patients", "crates/rustclinica-longitudinal/src/landmark.rs", SOURCE))
        .parameters(serde_json::to_value(spec).unwrap_or_default())
        .input(d.n_rows(), d.n_cols(), "rows of repeated observations")
        .limitation("Without an end-of-follow-up column, a patient is assumed observed until the last row; a patient discharged long after the last row looks censored earlier than they were.");
    let patients = read_patients(d, spec, &mut s1)?;
    if patients.is_empty() {
        return Err("no row has both a patient and a usable time".into());
    }
    let with_event = patients.iter().filter(|p| p.event.is_some()).count();
    s1.output(
        patients.len(),
        0,
        &format!("{} patients, {} with the event", patients.len(), with_event),
    );
    let mut steps = vec![s1.finish()];

    let mut s2 = StepBuilder::begin("landmark_build", "longitudinal", "Build the landmark rows and audit for leakage")
        .purpose("Make one row per patient at risk at each landmark, from information available at that moment only.")
        .method("At landmark L a patient is at risk if the event has not happened by L and follow-up reaches L. Each predictor is summarised over observations with time ≤ L (and within the lookback window): last value, hours since it, mean, minimum, maximum, least-squares slope per hour and count. The outcome is 1 if the event falls in (L, L + H], 0 if follow-up reaches L + H without it; otherwise the patient left during the horizon and the row is excluded (or counted negative). Every row is checked: no value after L, no outcome at or before L.")
        .implementation(Implementation::new("rustclinica_longitudinal::landmark::landmark_rows", "crates/rustclinica-longitudinal/src/landmark.rs", SOURCE))
        .parameters(serde_json::json!({
            "landmarks_hours": spec.landmarks,
            "horizon_hours": spec.horizon_hours,
            "lookback_hours": spec.lookback_hours,
            "summaries": spec.summaries,
            "censoring": spec.censoring,
        }))
        .input(patients.len(), spec.predictors.len(), "patients")
        .limitation("A patient contributes a row at every landmark they survive event-free, so rows are not independent: split and cross-validate by patient (the pipeline's group column).")
        .limitation("Feature summaries describe what was charted, and how often something is charted reflects clinical concern: missingness and counts carry information and can differ between hospitals.")
        .limitation("Excluding patients who left during the horizon assumes their leaving is unrelated to the outcome.");
    let (built, summaries, mut audit) = landmark_rows(&patients, spec);
    if built.is_empty() {
        return Err(
            "no patient is at risk at any landmark: check the landmark times and the time unit"
                .into(),
        );
    }
    for s in &summaries {
        if s.rows == 0 {
            s2.warn(format!(
                "No patient is at risk at {} h.",
                fmt_hours(s.landmark_hours)
            ));
        } else if s.events < 10 {
            s2.warn(format!(
                "Only {} event(s) at {} h: estimates for this landmark will be imprecise.",
                s.events,
                fmt_hours(s.landmark_hours)
            ));
        }
    }

    // Assemble the dataset.
    let outcome_column = spec.outcome_column();
    let mut feature_columns = Vec::new();
    for p in &spec.predictors {
        for s in &spec.summaries {
            feature_columns.push(format!("{p}_{}", s.suffix()));
        }
    }
    let n = built.len();
    let y: Vec<f64> = built.iter().map(|b| b.outcome).collect();
    let groups: Vec<String> = built.iter().map(|b| b.patient.clone()).collect();
    let row_ids: Vec<usize> = (0..n).collect();
    let (split, split_step) =
        rustclinica_features::grouped_split(&y, &groups, &row_ids, spec.test_fraction, spec.seed)
            .map_err(|e| e.to_string())?;
    let mut in_test = vec![false; n];
    for &i in &split.test {
        in_test[i] = true;
    }
    {
        let train: std::collections::BTreeSet<&str> =
            split.train.iter().map(|&i| groups[i].as_str()).collect();
        audit.patients_in_both_partitions = split
            .test
            .iter()
            .map(|&i| groups[i].as_str())
            .filter(|g| train.contains(g))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        audit.passed &= audit.patients_in_both_partitions == 0;
    }
    let mut names = vec![spec.patient.clone(), "landmark_hours".to_string()];
    let mut cols = vec![
        Column::Categorical(built.iter().map(|b| Some(b.patient.clone())).collect()),
        Column::Numeric(built.iter().map(|b| Some(b.landmark)).collect()),
    ];
    for (k, b) in spec.baseline.iter().enumerate() {
        let vals: Vec<Option<String>> = built.iter().map(|r| r.baseline[k].clone()).collect();
        let numeric: Option<Vec<Option<f64>>> = vals
            .iter()
            .map(|v| match v {
                None => Some(None),
                Some(s) => s.trim().parse::<f64>().ok().map(Some),
            })
            .collect();
        names.push(b.clone());
        cols.push(match numeric {
            Some(v) if matches!(d.column(b), Ok(Column::Numeric(_))) => Column::Numeric(v),
            _ => Column::Categorical(vals),
        });
    }
    for (k, f) in feature_columns.iter().enumerate() {
        names.push(f.clone());
        cols.push(Column::Numeric(
            built.iter().map(|r| r.features[k]).collect(),
        ));
    }
    names.push(outcome_column.clone());
    cols.push(Column::Numeric(y.iter().map(|v| Some(*v)).collect()));
    names.push("split".into());
    cols.push(Column::Categorical(
        in_test
            .iter()
            .map(|&t| Some(if t { "test" } else { "train" }.to_string()))
            .collect(),
    ));
    for (i, name) in names.iter().enumerate() {
        if names[..i].contains(name) {
            return Err(format!(
                "two output columns would be called {name}: rename the input column"
            ));
        }
    }
    let ds = Dataset::new(names.clone(), cols, row_ids).map_err(|e| e.to_string())?;

    if !audit.passed {
        s2.warn("The leakage audit failed: see the audit counts.");
    }
    s2.artifacts(serde_json::to_value(&audit).unwrap_or_default());
    s2.output(
        n,
        names.len(),
        &format!(
            "{n} landmark rows; leakage audit {}",
            if audit.passed { "passed" } else { "FAILED" }
        ),
    );
    steps.push(s2.finish());
    steps.push(split_step);

    let count = |idx: &[usize]| {
        idx.iter()
            .map(|&i| groups[i].as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    let split_summary = SplitSummary {
        train_rows: split.train.len(),
        test_rows: split.test.len(),
        train_patients: count(&split.train),
        test_patients: count(&split.test),
        train_events: split.train.iter().filter(|&&i| y[i] == 1.0).count(),
        test_events: split.test.iter().filter(|&&i| y[i] == 1.0).count(),
    };
    let missing = feature_columns
        .iter()
        .map(|f| {
            let m = ds.column(f).map(|c| c.missing_count()).unwrap_or(0);
            FeatureMissing {
                column: f.clone(),
                missing: m,
                fraction: m as f64 / n as f64,
            }
        })
        .collect::<Vec<_>>();
    let preview = (0..n.min(12))
        .map(|i| {
            ds.columns()
                .iter()
                .map(|c| match c {
                    Column::Numeric(v) => v[i].map_or(String::new(), |x| {
                        if x.fract() == 0.0 {
                            format!("{x:.0}")
                        } else {
                            format!("{x:.3}")
                        }
                    }),
                    Column::Categorical(v) => v[i].clone().unwrap_or_default(),
                })
                .collect()
        })
        .collect();

    let mut notes = Vec::new();
    let censored: usize = summaries.iter().map(|s| s.censored).sum();
    if censored > 0 {
        notes.push(match spec.censoring {
            Censoring::Exclude => format!("{censored} patient-landmark(s) left follow-up during the horizon without the event and were excluded: their outcome is unknown."),
            Censoring::Negative => format!("{censored} patient-landmark(s) left follow-up during the horizon without the event and were counted as negative, as the plan asks."),
        });
    }
    notes.push(format!(
        "Each patient contributes up to {} rows. Train and test models with the patient column as the group column, so a patient's rows stay together.",
        spec.landmarks.len()
    ));
    if !spec.predictors.is_empty() && spec.summaries.contains(&Summary::Count) {
        notes.push("Counts and hours since the last value describe how often staff measured, which follows clinical concern; check that a model does not lean on them alone.".into());
    }
    let result = LandmarkResult {
        spec: spec.clone(),
        patients: patients.len(),
        patients_with_event: with_event,
        rows: n,
        columns: names,
        outcome_column,
        feature_columns,
        landmarks: summaries,
        audit,
        split: split_summary,
        missing,
        preview,
        notes,
    };
    Ok((ds, result, steps))
}

/// The dataset as CSV.
pub fn dataset_csv(d: &Dataset) -> String {
    let esc = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = d
        .names()
        .iter()
        .map(|n| esc(n))
        .collect::<Vec<_>>()
        .join(",");
    out.push('\n');
    for i in 0..d.n_rows() {
        let row: Vec<String> = d
            .columns()
            .iter()
            .map(|c| match c {
                Column::Numeric(v) => v[i].map_or(String::new(), |x| format!("{x}")),
                Column::Categorical(v) => v[i].as_deref().map_or(String::new(), esc),
            })
            .collect();
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Patients and outcomes at each landmark.
pub fn render_landmarks(r: &LandmarkResult, format: TableFormat) -> String {
    let head: Vec<String> = [
        "Landmark (h)",
        "Rows",
        "Events",
        "Event rate",
        "No event",
        "Left during horizon",
        "Event before landmark",
        "Not observed at landmark",
    ]
    .map(String::from)
    .to_vec();
    let mut rows: Vec<(bool, Vec<String>)> = r
        .landmarks
        .iter()
        .map(|s| {
            (
                false,
                vec![
                    fmt_hours(s.landmark_hours),
                    s.rows.to_string(),
                    s.events.to_string(),
                    s.prevalence
                        .map_or("—".into(), |p| format!("{:.1}%", 100.0 * p)),
                    s.negatives.to_string(),
                    s.censored.to_string(),
                    s.event_before.to_string(),
                    s.left_before.to_string(),
                ],
            )
        })
        .collect();
    let events: usize = r.landmarks.iter().map(|s| s.events).sum();
    rows.push((
        false,
        vec![
            "All".into(),
            r.rows.to_string(),
            events.to_string(),
            format!("{:.1}%", 100.0 * events as f64 / r.rows.max(1) as f64),
            r.landmarks
                .iter()
                .map(|s| s.negatives)
                .sum::<usize>()
                .to_string(),
            r.landmarks
                .iter()
                .map(|s| s.censored)
                .sum::<usize>()
                .to_string(),
            "".into(),
            "".into(),
        ],
    ));
    let notes = vec![format!(
        "Outcome: the event within {} h after the landmark. {} patients, {} with the event. Features use only values recorded at or before each landmark{}.",
        fmt_hours(r.spec.horizon_hours),
        r.patients,
        r.patients_with_event,
        r.spec.lookback_hours.map_or(String::new(), |w| format!(", within the previous {} h", fmt_hours(w)))
    )];
    render_grid(&head, &rows, &notes, "Landmark dataset", format)
}

/// The leakage audit and the patient-grouped split.
pub fn render_audit(r: &LandmarkResult, format: TableFormat) -> String {
    let a = &r.audit;
    let ok = |v: bool| if v { "pass" } else { "FAIL" }.to_string();
    let s = &r.split;
    let rows: Vec<(bool, Vec<String>)> = vec![
        (
            false,
            vec![
                "Rows using a value recorded after the landmark".into(),
                a.rows_using_future_values.to_string(),
                ok(a.rows_using_future_values == 0),
            ],
        ),
        (
            false,
            vec![
                "Rows with the outcome at or before the landmark".into(),
                a.rows_with_outcome_before_landmark.to_string(),
                ok(a.rows_with_outcome_before_landmark == 0),
            ],
        ),
        (
            false,
            vec![
                "Patients in both training and test".into(),
                a.patients_in_both_partitions.to_string(),
                ok(a.patients_in_both_partitions == 0),
            ],
        ),
        (
            false,
            vec![
                "Latest value used, hours after its landmark".into(),
                format!("{:.2}", a.latest_used_minus_landmark),
                ok(a.latest_used_minus_landmark <= 0.0),
            ],
        ),
        (
            false,
            vec![
                "Observations summarised".into(),
                a.observations_used.to_string(),
                String::new(),
            ],
        ),
        (
            false,
            vec![
                "Observations after the landmark, ignored".into(),
                a.observations_after_landmark.to_string(),
                String::new(),
            ],
        ),
        (
            false,
            vec![
                "Observations before the lookback window, ignored".into(),
                a.observations_before_lookback.to_string(),
                String::new(),
            ],
        ),
        (
            false,
            vec![
                "Training: rows, patients, events".into(),
                format!("{}, {}, {}", s.train_rows, s.train_patients, s.train_events),
                String::new(),
            ],
        ),
        (
            false,
            vec![
                "Test: rows, patients, events".into(),
                format!("{}, {}, {}", s.test_rows, s.test_patients, s.test_events),
                String::new(),
            ],
        ),
    ];
    let head = ["Check", "Value", "Result"].map(String::from).to_vec();
    render_grid(
        &head,
        &rows,
        &[format!(
            "Patient-grouped split: {:.0}% of patients held out, seed {}.",
            100.0 * r.spec.test_fraction,
            r.spec.seed
        )],
        "Leakage audit",
        format,
    )
}

/// The dataset summary as Markdown, with its notes.
pub fn landmark_markdown(r: &LandmarkResult) -> String {
    let mut out = format!("## Landmark dataset: {}\n\n", r.outcome_column);
    for n in &r.notes {
        out.push_str(&format!("> {n}\n\n"));
    }
    out.push_str(&render_landmarks(r, TableFormat::Markdown));
    out.push('\n');
    out.push_str(&render_audit(r, TableFormat::Markdown));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[(&str, f64, Option<f64>, &str, &str)]) -> Dataset {
        Dataset::new(
            vec![
                "patient_id".into(),
                "hours".into(),
                "hr".into(),
                "sex".into(),
                "event".into(),
            ],
            vec![
                Column::Categorical(rows.iter().map(|r| Some(r.0.to_string())).collect()),
                Column::Numeric(rows.iter().map(|r| Some(r.1)).collect()),
                Column::Numeric(rows.iter().map(|r| r.2).collect()),
                Column::Categorical(rows.iter().map(|r| Some(r.3.to_string())).collect()),
                Column::Numeric(rows.iter().map(|r| Some(r.4.parse().unwrap())).collect()),
            ],
            (0..rows.len()).collect(),
        )
        .unwrap()
    }

    fn spec() -> LandmarkSpec {
        LandmarkSpec {
            patient: "patient_id".into(),
            time: "hours".into(),
            time_unit: TimeUnit::Hours,
            time_origin: TimeOrigin::AsRecorded,
            predictors: vec!["hr".into()],
            baseline: vec!["sex".into()],
            event: EventSource::Indicator {
                column: "event".into(),
            },
            landmarks: vec![24.0, 48.0],
            horizon_hours: 24.0,
            lookback_hours: None,
            summaries: Summary::ALL.to_vec(),
            follow_up_end: None,
            censoring: Censoring::Exclude,
            test_fraction: 0.25,
            seed: 1,
        }
    }

    #[test]
    fn features_never_see_the_future() {
        let d = table(&[
            // A: event at 40 h. At 24 h: rows 0, 12, 20 used; outcome 1. Not at risk at 48 h.
            ("A", 0.0, Some(80.0), "F", "0"),
            ("A", 12.0, Some(90.0), "F", "0"),
            ("A", 20.0, Some(100.0), "F", "0"),
            ("A", 30.0, Some(130.0), "F", "0"),
            ("A", 40.0, Some(150.0), "F", "1"),
            // B: no event, followed to 80 h: negative at 24 and 48 h.
            ("B", 0.0, Some(70.0), "M", "0"),
            ("B", 24.0, None, "M", "0"),
            ("B", 50.0, Some(72.0), "M", "0"),
            ("B", 80.0, Some(71.0), "M", "0"),
            // C: no event, last seen at 60 h: negative at 24, censored at 48 h.
            ("C", 0.0, Some(88.0), "F", "0"),
            ("C", 60.0, Some(85.0), "F", "0"),
            // D: last seen at 10 h: left before 24 h.
            ("D", 0.0, Some(60.0), "M", "0"),
            ("D", 10.0, Some(61.0), "M", "0"),
        ]);
        let (ds, r, steps) = build_landmarks(&d, &spec()).unwrap();
        assert_eq!(steps.len(), 3);
        assert!(r.audit.passed);
        let l24 = &r.landmarks[0];
        assert_eq!(
            (l24.rows, l24.events, l24.negatives, l24.left_before),
            (3, 1, 2, 1)
        );
        let l48 = &r.landmarks[1];
        assert_eq!(
            (l48.rows, l48.events, l48.censored, l48.event_before),
            (1, 0, 1, 1)
        );
        assert_eq!(r.rows, 4);
        // A at 24 h: last 100 at 20 h, mean 90, slope 1 per hour, three values.
        let get = |c: &str, i: usize| ds.column(c).unwrap().as_numeric().unwrap()[i];
        assert_eq!(get("hr_last", 0), Some(100.0));
        assert_eq!(get("hr_hours_since_last", 0), Some(4.0));
        assert_eq!(get("hr_mean", 0), Some(90.0));
        // Slope of (0, 80), (12, 90), (20, 100): 200 / 202.67 per hour.
        assert!((get("hr_slope_per_hour", 0).unwrap() - 600.0 / 608.0).abs() < 1e-12);
        assert_eq!(get("hr_count", 0), Some(3.0));
        assert_eq!(get("event_within_24h", 0), Some(1.0));
        // B at 24 h: the blank at 24 h is not a value; last is 70 from 0 h.
        assert_eq!(get("hr_last", 1), Some(70.0));
        assert_eq!(get("hr_hours_since_last", 1), Some(24.0));
        assert_eq!(get("hr_slope_per_hour", 1), None);
        // Observations after each landmark were ignored, never used.
        assert!(r.audit.observations_after_landmark > 0);
        assert!(r.audit.latest_used_minus_landmark <= 0.0);
        // Baseline column and split.
        assert_eq!(
            ds.column("sex").unwrap().as_categorical().unwrap()[0].as_deref(),
            Some("F")
        );
        assert!(ds.column("split").is_ok());
        let md = landmark_markdown(&r);
        assert!(
            md.contains("| Rows using a value recorded after the landmark | 0 | pass |"),
            "{md}"
        );
    }

    #[test]
    fn lookback_censoring_and_event_times() {
        let d = table(&[
            ("A", 0.0, Some(80.0), "F", "0"),
            ("A", 20.0, Some(100.0), "F", "0"),
            ("C", 0.0, Some(88.0), "F", "0"),
            ("C", 30.0, Some(85.0), "F", "0"),
        ]);
        let mut s = spec();
        s.landmarks = vec![24.0];
        s.lookback_hours = Some(12.0);
        s.censoring = Censoring::Negative;
        let (ds, r, _) = build_landmarks(&d, &s).unwrap();
        // A left at 20 h (before 24): not at risk. C seen at 30 h, censored but counted negative.
        assert_eq!(r.rows, 1);
        assert_eq!(r.landmarks[0].censored, 1);
        // C's only value in (12, 24] is none: features are missing, count is 0.
        let c = ds.column("hr_count").unwrap().as_numeric().unwrap()[0];
        assert_eq!(c, Some(0.0));
        assert_eq!(r.audit.observations_before_lookback, 1);

        // Event-time column, date-times and origin at the first observation.
        let d = Dataset::new(
            vec![
                "pid".into(),
                "charted".into(),
                "lac".into(),
                "event_time".into(),
            ],
            vec![
                Column::Categorical(
                    ["X", "X", "X", "Y", "Y"]
                        .iter()
                        .map(|s| Some(s.to_string()))
                        .collect(),
                ),
                Column::Categorical(
                    [
                        "2026-01-01 08:00",
                        "2026-01-02 06:00",
                        "2026-01-02 09:00",
                        "2026-01-05 00:00",
                        "2026-01-08 00:00",
                    ]
                    .iter()
                    .map(|s| Some(s.to_string()))
                    .collect(),
                ),
                Column::Numeric(vec![Some(1.0), Some(2.0), Some(4.0), Some(1.0), Some(1.1)]),
                Column::Categorical(vec![
                    None,
                    None,
                    Some("2026-01-02 20:00".into()),
                    None,
                    None,
                ]),
            ],
            (0..5).collect(),
        )
        .unwrap();
        let s = LandmarkSpec {
            patient: "pid".into(),
            time: "charted".into(),
            time_origin: TimeOrigin::FirstObservation,
            predictors: vec!["lac".into()],
            baseline: vec![],
            event: EventSource::Time {
                column: "event_time".into(),
            },
            landmarks: vec![24.0],
            ..spec()
        };
        let (ds, r, _) = build_landmarks(&d, &s).unwrap();
        // X: origin 08:00 day 1, landmark 08:00 day 2, event at 36 h: within 24 h. Only the
        // 06:00 value (22 h) is used, not the 09:00 one (25 h).
        assert_eq!(r.landmarks[0].events, 1);
        assert_eq!(
            ds.column("lac_last").unwrap().as_numeric().unwrap()[0],
            Some(2.0)
        );
        assert_eq!(
            ds.column("lac_count").unwrap().as_numeric().unwrap()[0],
            Some(2.0)
        );
        assert_eq!(r.rows, 2);
    }

    #[test]
    fn synthetic_cohort_detects_and_builds() {
        let csv = crate::sample::inpatient_course_csv(300, 2034);
        let (d, _) = rustclinica_data::ingest::read_csv(&csv, &Default::default()).unwrap();
        let s = LandmarkSpec::detect(&d).unwrap();
        assert_eq!(s.patient, "patient_id");
        assert_eq!(s.time, "hours");
        assert_eq!(s.event.column(), "deteriorated");
        assert_eq!(s.baseline, vec!["age", "sex"]);
        assert_eq!(
            s.predictors,
            vec!["heart_rate", "resp_rate", "sbp", "lactate", "creatinine"]
        );
        assert_eq!(s.time_origin, TimeOrigin::AsRecorded);
        let (ds, r, _) = build_landmarks(&d, &s).unwrap();
        assert!(r.audit.passed);
        assert_eq!(r.audit.patients_in_both_partitions, 0);
        assert!(
            r.landmarks.iter().all(|l| l.events >= 5),
            "{:?}",
            r.landmarks
        );
        assert_eq!(ds.n_cols(), 2 + 2 + 5 * 7 + 2);
        // Rows that go on to deteriorate look worse at the landmark.
        let hr = ds.column("heart_rate_last").unwrap().as_numeric().unwrap();
        let y = ds.column("event_within_24h").unwrap().as_numeric().unwrap();
        let mean = |cls: f64| {
            let v: Vec<f64> = (0..ds.n_rows())
                .filter(|&i| y[i] == Some(cls))
                .filter_map(|i| hr[i])
                .collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        assert!(mean(1.0) > mean(0.0) + 8.0, "{} {}", mean(1.0), mean(0.0));
        let csv = dataset_csv(&ds);
        assert_eq!(csv.lines().count(), ds.n_rows() + 1);
    }
}
