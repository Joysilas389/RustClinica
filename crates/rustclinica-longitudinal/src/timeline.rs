//! Single-patient clinical timeline: vital-sign and laboratory tracks with adult reference
//! ranges and PELT change-point segmentation, early-warning score trajectory (NEWS2 and qSOFA),
//! clinical event/intervention/state-change markers, and landmark risk-window context.

use crate::ews::{news2, qsofa, Acvpu, Risk, Spo2Scale, Vitals};
use crate::time::{parse_datetime_hours, TimeUnit};
use crate::trajectory::{number, slope, text, EwsSpec};
use rustclinica_core::{Column, Dataset};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_stats::signal::{default_penalty, pelt, ChangeCost};
use rustclinica_stats::table_one::{render_grid, TableFormat};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

type Res<T> = std::result::Result<T, String>;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("timeline.rs");

fn default_horizon() -> f64 {
    24.0
}

fn default_min_segment() -> usize {
    4
}

/// Specification for building a single-patient clinical timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineSpec {
    /// Patient identifier column.
    pub patient: String,
    /// Observation time column (numeric or ISO 8601 date-time).
    pub time: String,
    /// Unit of a numeric time column (date-times need none).
    #[serde(default)]
    pub time_unit: TimeUnit,
    /// Target patient identifier; if `None` or empty, the highest-acuity patient is selected
    /// deterministically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<String>,
    /// Numeric vital-sign columns to extract as tracks.
    #[serde(default)]
    pub vitals: Vec<String>,
    /// Numeric laboratory columns to extract as tracks.
    #[serde(default)]
    pub labs: Vec<String>,
    /// Clinical event or intervention columns (binary indicators or labels).
    #[serde(default)]
    pub events: Vec<String>,
    /// Categorical clinical state columns (e.g. ACVPU, SpO2 scale, ward, notes).
    #[serde(default)]
    pub states: Vec<String>,
    /// Optional early-warning score mapping for computing NEWS2 and qSOFA over time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ews: Option<EwsSpec>,
    /// Landmark times (hours) at which to evaluate risk windows for the selected patient.
    #[serde(default)]
    pub landmark_times_hours: Vec<f64>,
    /// Prediction horizon after each landmark, in hours (default 24).
    #[serde(default = "default_horizon")]
    pub landmark_horizon_hours: f64,
    /// Minimum segment length (observations) for PELT change-point detection (default 4).
    #[serde(default = "default_min_segment")]
    pub min_segment: usize,
}

/// Clinical role of a numeric time-series track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackRole {
    /// Bedside physiological vital sign.
    Vital,
    /// Laboratory measurement.
    Lab,
}

impl TrackRole {
    fn label(self) -> &'static str {
        match self {
            TrackRole::Vital => "vital",
            TrackRole::Lab => "lab",
        }
    }
}

/// Reference-range classification of a single measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RangeFlag {
    /// Within the adult reference range.
    Normal,
    /// Below the lower reference limit.
    Low,
    /// Above the upper reference limit.
    High,
    /// No reference range is known for this track.
    Unknown,
}

/// Adult reference range for a vital sign or laboratory measurement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferenceRange {
    /// Lower bound of the reference range (inclusive).
    pub low: f64,
    /// Upper bound of the reference range (inclusive).
    pub high: f64,
    /// Measurement unit (e.g. `bpm`, `mmol/L`, `mg/dL`).
    pub unit: String,
    /// Short clinical note describing the reference range.
    pub note: String,
}

impl ReferenceRange {
    fn classify(&self, value: f64) -> RangeFlag {
        if value < self.low {
            RangeFlag::Low
        } else if value > self.high {
            RangeFlag::High
        } else {
            RangeFlag::Normal
        }
    }
}

/// One observation on a vital-sign or laboratory track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackPoint {
    /// Observation time, in hours.
    pub time_hours: f64,
    /// Original recorded timestamp text, if the time column is categorical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// Observed numeric value.
    pub value: f64,
    /// Reference-range classification.
    pub flag: RangeFlag,
}

/// Summary of one piecewise segment of a track between PELT change points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrendSegment {
    /// Time of the first point in the segment, hours.
    pub start_hours: f64,
    /// Time of the last point in the segment, hours.
    pub end_hours: f64,
    /// Number of observations in the segment.
    pub n: usize,
    /// Arithmetic mean of the segment values.
    pub mean: f64,
    /// Sample standard deviation of the segment values (`0.0` when `n < 2`).
    pub sd: f64,
    /// Least-squares slope per hour across the segment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_per_hour: Option<f64>,
}

/// Time-series track for one vital sign or laboratory measurement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineTrack {
    /// Source column name.
    pub column: String,
    /// Whether the track is a vital sign or laboratory measurement.
    pub role: TrackRole,
    /// Adult reference range, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_range: Option<ReferenceRange>,
    /// Time-ordered observations on this track.
    pub points: Vec<TrackPoint>,
    /// Minimum observed value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// Maximum observed value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Most recent observed value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<f64>,
    /// Count of points outside the reference range (`Low` or `High`).
    pub out_of_range: usize,
    /// Times (hours) where PELT detected a mean shift.
    pub change_points_hours: Vec<f64>,
    /// Segment summaries induced by the detected change points.
    pub segments: Vec<TrendSegment>,
}

/// Early-warning score snapshot at one observation time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EwsPoint {
    /// Observation time, in hours.
    pub time_hours: f64,
    /// Original recorded timestamp text, if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// Aggregate NEWS2 score (0–20), if at least one NEWS2 parameter was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub news2: Option<u8>,
    /// NEWS2 clinical risk band, if determinable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<Risk>,
    /// Aggregate qSOFA score (0–3), if at least one qSOFA parameter was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qsofa: Option<u8>,
    /// Whether qSOFA is positive (≥ 2), if determinable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qsofa_high: Option<bool>,
    /// Number of NEWS2 components measured at this observation (0–7).
    pub measured_components: u8,
    /// Whether any single NEWS2 parameter scored 3 (a red score).
    pub any_red_score: bool,
}

/// Category of an event marker along the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// Clinical outcome or deterioration event.
    Event,
    /// Clinical intervention (e.g. supplemental oxygen).
    Intervention,
    /// Transition in a categorical clinical state (e.g. ACVPU change).
    StateChange,
}

impl EventKind {
    fn label(self) -> &'static str {
        match self {
            EventKind::Event => "event",
            EventKind::Intervention => "intervention",
            EventKind::StateChange => "state_change",
        }
    }
}

/// One clinical event, intervention, or state-change marker along the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventMarker {
    /// Time of the marker, hours.
    pub time_hours: f64,
    /// Original recorded timestamp text, if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// Source column name.
    pub column: String,
    /// Human-readable description of the event or transition.
    pub label: String,
    /// Category of the marker.
    pub kind: EventKind,
}

/// Patient status at a landmark risk window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LandmarkStatus {
    /// Patient was at risk at the landmark and had the event within the horizon.
    AtRiskEvent,
    /// Patient was at risk at the landmark and remained event-free through the horizon.
    AtRiskEventFree,
    /// Patient was at risk at the landmark but follow-up ended before the horizon without an event.
    AtRiskCensored,
    /// The clinical event occurred at or before the landmark.
    EventBeforeLandmark,
    /// Patient was not yet observed (or follow-up had already ended) at the landmark.
    NotYetObserved,
    /// No clinical outcome event column was configured.
    NoEventColumn,
}

impl LandmarkStatus {
    fn label(self) -> &'static str {
        match self {
            LandmarkStatus::AtRiskEvent => "at risk (event in horizon)",
            LandmarkStatus::AtRiskEventFree => "at risk (event-free)",
            LandmarkStatus::AtRiskCensored => "at risk (censored)",
            LandmarkStatus::EventBeforeLandmark => "event before landmark",
            LandmarkStatus::NotYetObserved => "not observed at landmark",
            LandmarkStatus::NoEventColumn => "no event column",
        }
    }
}

/// Evaluation of one landmark prediction window for the selected patient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LandmarkContext {
    /// Landmark time, hours.
    pub landmark_hours: f64,
    /// Prediction horizon after the landmark, hours.
    pub horizon_hours: f64,
    /// Whether the patient was at risk at this landmark.
    pub at_risk: bool,
    /// Outcome classification for this landmark window.
    pub status: LandmarkStatus,
    /// Earliest clinical event time for the patient, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_hours: Option<f64>,
    /// Patient's last observation time, hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_observation_hours: Option<f64>,
}

/// A static patient-level key-value attribute (e.g. age or sex).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValue {
    /// Attribute name.
    pub key: String,
    /// Attribute value.
    pub value: String,
}

/// Summary of one patient in the cohort roster.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatientSummary {
    /// Patient identifier.
    pub patient_id: String,
    /// Number of valid observations recorded for this patient.
    pub observations: usize,
    /// Earliest observation time, hours.
    pub first_hours: f64,
    /// Latest observation time, hours.
    pub last_hours: f64,
    /// Duration from first to last observation, hours.
    pub span_hours: f64,
    /// Highest NEWS2 score observed, if EWS was computed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_news2: Option<u8>,
    /// Highest NEWS2 clinical risk band observed, if EWS was computed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_risk: Option<Risk>,
    /// Total number of clinical event, intervention, and state-change markers.
    pub event_count: usize,
    /// Total number of out-of-range observations across vital and lab tracks.
    pub out_of_range_count: usize,
    /// Static patient-level baseline attributes.
    pub baseline: Vec<KeyValue>,
}

/// Full clinical timeline for one selected patient plus cohort roster context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineResult {
    /// Selected patient identifier.
    pub patient_id: String,
    /// Total number of patients in the dataset.
    pub n_patients: usize,
    /// Number of observations for the selected patient.
    pub observations: usize,
    /// Earliest observation time for the selected patient, hours.
    pub first_hours: f64,
    /// Latest observation time for the selected patient, hours.
    pub last_hours: f64,
    /// Span from first to last observation, hours.
    pub span_hours: f64,
    /// Static baseline attributes for the selected patient.
    pub baseline: Vec<KeyValue>,
    /// Vital-sign and laboratory tracks for the selected patient.
    pub tracks: Vec<TimelineTrack>,
    /// Early-warning score trajectory for the selected patient.
    pub ews: Vec<EwsPoint>,
    /// Peak NEWS2 score for the selected patient.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_news2: Option<u8>,
    /// Peak NEWS2 risk band for the selected patient.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_risk: Option<Risk>,
    /// Least-squares slope of NEWS2 per hour over the selected patient's stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ews_slope_per_hour: Option<f64>,
    /// Clinical events, interventions, and state changes for the selected patient.
    pub events: Vec<EventMarker>,
    /// Landmark risk-window evaluations for the selected patient.
    pub landmarks: Vec<LandmarkContext>,
    /// Roster summary across all patients in the dataset.
    pub patients: Vec<PatientSummary>,
    /// Non-fatal warnings raised while building the timeline.
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------------------
// Column classification & adult reference ranges
// ---------------------------------------------------------------------------------------

fn has_any(l: &str, keys: &[&str]) -> bool {
    keys.iter().any(|k| l.contains(k))
}

fn has_token(l: &str, tokens: &[&str]) -> bool {
    l.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| tokens.contains(&tok))
}

fn is_vital_name(l: &str) -> bool {
    if l.contains("scale") {
        return false;
    }
    has_any(
        l,
        &[
            "heart_rate",
            "pulse",
            "resp_rate",
            "respiratory",
            "spo2",
            "sao2",
            "o2sat",
            "o2_sat",
            "sats",
            "saturation",
            "systolic",
            "sbp",
            "sys_bp",
            "bp_sys",
            "diastolic",
            "dbp",
            "dia_bp",
            "bp_dia",
            "mean_arterial",
            "temperature",
            "temp",
        ],
    ) || has_token(l, &["hr", "rr", "map"])
}

fn is_lab_name(l: &str) -> bool {
    has_any(
        l,
        &[
            "lactate",
            "creatinine",
            "creat",
            "leukocyte",
            "hemoglobin",
            "haemoglobin",
            "platelet",
            "bilirubin",
            "sodium",
            "potassium",
            "glucose",
            "urea",
            "troponin",
            "albumin",
            "procalcitonin",
            "bicarb",
            "d_dimer",
        ],
    ) || has_token(
        l,
        &[
            "wbc", "hb", "hgb", "plt", "crp", "bili", "na", "k", "gluc", "bun", "trop", "pct",
            "inr", "ptt", "ast", "alt", "hco3", "ph", "pao2", "paco2",
        ],
    )
}

fn is_outcome_event_name(l: &str) -> bool {
    !has_any(l, &["time", "hour", "date"])
        && has_any(
            l,
            &[
                "deterior", "event", "outcome", "death", "died", "mortal", "icu", "sepsis",
                "arrest", "transfer", "escalat", "readmit", "shock", "intubat", "ventilat",
            ],
        )
}

fn is_intervention_name(l: &str) -> bool {
    !has_any(l, &["spo2", "sao2", "sat", "scale"])
        && has_any(
            l,
            &[
                "on_oxygen",
                "oxygen",
                "supplemental",
                "intervention",
                "vasopressor",
                "pressor",
                "antibiotic",
                "fluid",
                "bolus",
                "treatment",
                "medication",
                "therapy",
                "dialysis",
                "transfusion",
            ],
        )
}

fn is_state_name(l: &str) -> bool {
    has_any(
        l,
        &[
            "acvpu",
            "avpu",
            "conscious",
            "gcs",
            "mental",
            "spo2_scale",
            "scale",
            "rhythm",
            "ward",
            "note",
            "status",
            "disposition",
        ],
    )
}

fn is_static_baseline_name(l: &str) -> bool {
    has_token(
        l,
        &[
            "age",
            "sex",
            "gender",
            "race",
            "ethnicity",
            "bmi",
            "height",
            "weight",
            "frailty",
        ],
    ) || has_any(l, &["comorbid", "charlson", "smoking", "smoker"])
}

fn is_constant_within_patient(d: &Dataset, pc: &Column, col: &Column) -> bool {
    let mut first: BTreeMap<String, String> = BTreeMap::new();
    for i in 0..d.n_rows() {
        let (Some(p), Some(v)) = (text(pc, i), text(col, i)) else {
            continue;
        };
        if first.entry(p).or_insert_with(|| v.clone()) != &v {
            return false;
        }
    }
    !first.is_empty()
}

/// Built-in adult reference range for common vital signs and laboratory values.
pub fn reference_range_for(column: &str, values: &[f64]) -> Option<ReferenceRange> {
    let l = column.to_ascii_lowercase();
    let rr = |low: f64, high: f64, unit: &str, note: &str| {
        Some(ReferenceRange {
            low,
            high,
            unit: unit.to_string(),
            note: note.to_string(),
        })
    };
    if has_any(&l, &["heart_rate", "pulse"]) || has_token(&l, &["hr"]) {
        return rr(60.0, 100.0, "bpm", "Adult resting heart rate");
    }
    if has_any(&l, &["resp_rate", "respiratory"]) || has_token(&l, &["rr"]) {
        return rr(12.0, 20.0, "/min", "Adult resting respiratory rate");
    }
    if has_any(
        &l,
        &["spo2", "sao2", "o2sat", "o2_sat", "sats", "saturation"],
    ) && !l.contains("scale")
    {
        return rr(96.0, 100.0, "%", "Adult SpO2 on room air (Scale 1)");
    }
    if has_any(&l, &["systolic", "sbp", "sys_bp", "bp_sys"]) {
        return rr(90.0, 140.0, "mmHg", "Adult systolic blood pressure");
    }
    if has_any(&l, &["diastolic", "dbp", "dia_bp", "bp_dia"]) {
        return rr(60.0, 90.0, "mmHg", "Adult diastolic blood pressure");
    }
    if has_any(&l, &["mean_arterial"]) || has_token(&l, &["map"]) {
        return rr(65.0, 105.0, "mmHg", "Adult mean arterial pressure");
    }
    if has_any(&l, &["temperature", "temp"]) {
        return rr(36.1, 38.0, "°C", "Adult core body temperature");
    }
    if l.contains("lactate") {
        return rr(0.5, 2.0, "mmol/L", "Adult venous/arterial lactate");
    }
    if has_any(&l, &["creatinine", "creat"]) {
        // Distinguish SI (µmol/L, typically 45–110) from conventional US (mg/dL, typically 0.6–1.3).
        let high_units = values.iter().any(|&v| v > 20.0);
        if high_units {
            return rr(45.0, 110.0, "µmol/L", "Adult serum creatinine (SI)");
        }
        return rr(0.6, 1.3, "mg/dL", "Adult serum creatinine");
    }
    if has_token(&l, &["wbc"]) || l.contains("leukocyte") {
        return rr(4.0, 11.0, "10^9/L", "Adult white blood cell count");
    }
    if has_any(&l, &["hemoglobin", "haemoglobin"]) || has_token(&l, &["hb", "hgb"]) {
        return rr(12.0, 17.5, "g/dL", "Adult hemoglobin");
    }
    if l.contains("platelet") || has_token(&l, &["plt"]) {
        return rr(150.0, 400.0, "10^9/L", "Adult platelet count");
    }
    if has_any(&l, &["glucose", "gluc"]) {
        let mg_dl = values.iter().any(|&v| v > 35.0);
        if mg_dl {
            return rr(70.0, 140.0, "mg/dL", "Adult blood glucose");
        }
        return rr(3.9, 7.8, "mmol/L", "Adult blood glucose");
    }
    if has_token(&l, &["crp"]) {
        return rr(0.0, 5.0, "mg/L", "Adult C-reactive protein");
    }
    if l.contains("sodium") || has_token(&l, &["na"]) {
        return rr(135.0, 145.0, "mmol/L", "Adult serum sodium");
    }
    if l.contains("potassium") || has_token(&l, &["k"]) {
        return rr(3.5, 5.0, "mmol/L", "Adult serum potassium");
    }
    if l.contains("bilirubin") || has_token(&l, &["bili"]) {
        return rr(0.1, 1.2, "mg/dL", "Adult total bilirubin");
    }
    if l.contains("urea") || has_token(&l, &["bun"]) {
        return rr(2.5, 7.8, "mmol/L", "Adult blood urea");
    }
    None
}

impl TimelineSpec {
    /// Detect a clinical timeline specification from column names and data types.
    ///
    /// Returns `None` if no patient identifier or observation time column can be identified.
    pub fn detect(d: &Dataset) -> Option<TimelineSpec> {
        let ews_guess = EwsSpec::detect(d)?;
        let patient = ews_guess.patient.clone();
        let time = ews_guess.time.clone();
        let pc = d.column(&patient).ok()?;
        let tc = d.column(&time).ok()?;

        let mut vitals = Vec::new();
        let mut labs = Vec::new();
        let mut events = Vec::new();
        let mut states = Vec::new();
        let mut has_outcome_event = false;

        for (name, col) in d.names().iter().zip(d.columns()) {
            if name == &patient || name == &time {
                continue;
            }
            let l = name.to_ascii_lowercase();
            let numeric = matches!(col, Column::Numeric(_));

            if is_outcome_event_name(&l) {
                events.push(name.clone());
                has_outcome_event = true;
            } else if is_intervention_name(&l) {
                events.push(name.clone());
            } else if is_state_name(&l) {
                states.push(name.clone());
            } else if is_vital_name(&l) && numeric {
                vitals.push(name.clone());
            } else if is_lab_name(&l) && numeric {
                labs.push(name.clone());
            } else if is_static_baseline_name(&l) || is_constant_within_patient(d, pc, col) {
                // Static patient-level attributes are captured in PatientSummary.baseline.
            } else if numeric {
                labs.push(name.clone());
            } else {
                states.push(name.clone());
            }
        }

        let has_any_ews_col = ews_guess.respiratory_rate.is_some()
            || ews_guess.spo2.is_some()
            || ews_guess.oxygen.is_some()
            || ews_guess.systolic_bp.is_some()
            || ews_guess.pulse.is_some()
            || ews_guess.consciousness.is_some()
            || ews_guess.temperature.is_some();
        let ews = has_any_ews_col.then_some(ews_guess);

        let landmark_times_hours = if has_outcome_event {
            let max_span = estimate_max_span_hours(d, pc, tc, TimeUnit::Hours);
            let candidates = [6.0, 12.0, 24.0, 48.0];
            let mut times: Vec<f64> = candidates
                .iter()
                .copied()
                .filter(|&h| h <= max_span)
                .collect();
            if times.is_empty() && max_span > 0.0 {
                times.push((max_span / 2.0).round().max(1.0));
            }
            times
        } else {
            Vec::new()
        };

        Some(TimelineSpec {
            patient,
            time,
            time_unit: TimeUnit::Hours,
            patient_id: None,
            vitals,
            labs,
            events,
            states,
            ews,
            landmark_times_hours,
            landmark_horizon_hours: default_horizon(),
            min_segment: default_min_segment(),
        })
    }
}

fn parse_time_cell(tc: &Column, i: usize, unit: TimeUnit) -> Option<(f64, Option<String>, bool)> {
    match tc {
        Column::Numeric(v) => v[i]
            .filter(|x| x.is_finite())
            .map(|x| (unit.hours(x), None, false)),
        Column::Categorical(v) => {
            let s = v[i].as_deref()?;
            if let Some(h) = parse_datetime_hours(s) {
                Some((h, Some(s.to_string()), true))
            } else {
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .map(|x| (unit.hours(x), Some(s.to_string()), false))
            }
        }
    }
}

fn estimate_max_span_hours(d: &Dataset, pc: &Column, tc: &Column, unit: TimeUnit) -> f64 {
    let mut bounds: BTreeMap<String, (f64, f64, bool)> = BTreeMap::new();
    for i in 0..d.n_rows() {
        let Some(p) = text(pc, i) else {
            continue;
        };
        let Some((h, _, is_dt)) = parse_time_cell(tc, i, unit) else {
            continue;
        };
        bounds
            .entry(p)
            .and_modify(|e| {
                e.0 = e.0.min(h);
                e.1 = e.1.max(h);
                e.2 |= is_dt;
            })
            .or_insert((h, h, is_dt));
    }
    bounds
        .values()
        .map(|&(lo, hi, is_dt)| if is_dt { hi - lo } else { hi })
        .fold(0.0_f64, f64::max)
}

fn parse_truthy(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "yes" | "y" | "true" | "t" | "o2" | "oxygen" | "on" => Some(true),
        "0" | "no" | "n" | "false" | "f" | "air" | "room air" | "ra" | "off" => Some(false),
        other => other
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v != 0.0),
    }
}

fn parse_oxygen(s: &str) -> Option<bool> {
    let t = s.trim().to_ascii_lowercase();
    match t.as_str() {
        "yes" | "y" | "true" | "t" | "o2" | "oxygen" | "on" => Some(true),
        "no" | "n" | "false" | "f" | "air" | "room air" | "ra" | "off" => Some(false),
        _ => t.parse::<f64>().ok().filter(|v| *v >= 0.0).map(|v| v > 0.0),
    }
}

fn plausible(v: Option<f64>, lo: f64, hi: f64) -> Option<f64> {
    v.filter(|x| (lo..=hi).contains(x))
}

#[derive(Clone)]
struct ObsRow {
    dataset_index: usize,
    time_hours: f64,
    timestamp: Option<String>,
}

struct RosterData {
    rows_by_patient: BTreeMap<String, Vec<ObsRow>>,
    patients: Vec<PatientSummary>,
    selected_patient: String,
    baseline_cols: Vec<String>,
}

fn compute_ews_for_rows(d: &Dataset, rows: &[ObsRow], ews_spec: &EwsSpec) -> Res<Vec<EwsPoint>> {
    let opt = |c: &Option<String>| -> Res<Option<&Column>> {
        c.as_deref()
            .map(|n| d.column(n).map_err(|e| e.to_string()))
            .transpose()
    };
    let rr = opt(&ews_spec.respiratory_rate)?;
    let sp = opt(&ews_spec.spo2)?;
    let ox = opt(&ews_spec.oxygen)?;
    let sbp = opt(&ews_spec.systolic_bp)?;
    let hr = opt(&ews_spec.pulse)?;
    let cons = opt(&ews_spec.consciousness)?;
    let temp = opt(&ews_spec.temperature)?;
    let scale_col = opt(&ews_spec.spo2_scale)?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let i = r.dataset_index;
        let vitals = Vitals {
            respiratory_rate: plausible(rr.and_then(|c| number(c, i)), 0.0, 80.0),
            spo2: plausible(sp.and_then(|c| number(c, i)), 40.0, 100.0),
            on_oxygen: ox
                .and_then(|c| text(c, i))
                .as_deref()
                .and_then(parse_oxygen),
            systolic_bp: plausible(sbp.and_then(|c| number(c, i)), 30.0, 300.0),
            pulse: plausible(hr.and_then(|c| number(c, i)), 15.0, 300.0),
            consciousness: cons
                .and_then(|c| text(c, i))
                .as_deref()
                .and_then(Acvpu::parse),
            temperature: plausible(temp.and_then(|c| number(c, i)), 25.0, 45.0),
        };
        let scale = if scale_col.and_then(|c| number(c, i)) == Some(2.0) {
            Spo2Scale::Scale2
        } else {
            Spo2Scale::Scale1
        };
        let n2 = news2(&vitals, scale);
        let qs = qsofa(&vitals);
        let measured_components = (7usize.saturating_sub(n2.missing.len())) as u8;
        let qsofa_measured = vitals.respiratory_rate.is_some()
            || vitals.systolic_bp.is_some()
            || vitals.consciousness.is_some();
        out.push(EwsPoint {
            time_hours: r.time_hours,
            timestamp: r.timestamp.clone(),
            news2: (measured_components > 0).then_some(n2.total),
            risk: n2.risk,
            qsofa: qsofa_measured.then_some(qs.score),
            qsofa_high: qs.positive,
            measured_components,
            any_red_score: n2.red_score,
        });
    }
    Ok(out)
}

fn extract_events_for_rows(
    d: &Dataset,
    rows: &[ObsRow],
    spec: &TimelineSpec,
) -> Res<Vec<EventMarker>> {
    let mut markers = Vec::new();

    for col_name in &spec.events {
        let col = d.column(col_name).map_err(|e| e.to_string())?;
        let l = col_name.to_ascii_lowercase();
        let kind = if is_intervention_name(&l) {
            EventKind::Intervention
        } else {
            EventKind::Event
        };
        let mut prev_bool: Option<bool> = None;
        let mut prev_label: Option<String> = None;

        for r in rows {
            let Some(val) = text(col, r.dataset_index) else {
                continue;
            };
            if let Some(b) = parse_truthy(&val) {
                match kind {
                    EventKind::Event => {
                        if b && prev_bool != Some(true) {
                            markers.push(EventMarker {
                                time_hours: r.time_hours,
                                timestamp: r.timestamp.clone(),
                                column: col_name.clone(),
                                label: col_name.replace('_', " "),
                                kind,
                            });
                        }
                    }
                    EventKind::Intervention => {
                        if b && prev_bool != Some(true) {
                            markers.push(EventMarker {
                                time_hours: r.time_hours,
                                timestamp: r.timestamp.clone(),
                                column: col_name.clone(),
                                label: format!("{} started", col_name.replace('_', " ")),
                                kind,
                            });
                        } else if !b && prev_bool == Some(true) {
                            markers.push(EventMarker {
                                time_hours: r.time_hours,
                                timestamp: r.timestamp.clone(),
                                column: col_name.clone(),
                                label: format!("{} stopped", col_name.replace('_', " ")),
                                kind,
                            });
                        }
                    }
                    EventKind::StateChange => {}
                }
                prev_bool = Some(b);
            } else {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() && prev_label.as_deref() != Some(trimmed.as_str()) {
                    markers.push(EventMarker {
                        time_hours: r.time_hours,
                        timestamp: r.timestamp.clone(),
                        column: col_name.clone(),
                        label: trimmed.clone(),
                        kind,
                    });
                    prev_label = Some(trimmed);
                }
            }
        }
    }

    for col_name in &spec.states {
        let col = d.column(col_name).map_err(|e| e.to_string())?;
        let mut prev: Option<String> = None;
        for r in rows {
            let Some(val) = text(col, r.dataset_index) else {
                continue;
            };
            let trimmed = val.trim().to_string();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(old) = &prev {
                if old != &trimmed {
                    markers.push(EventMarker {
                        time_hours: r.time_hours,
                        timestamp: r.timestamp.clone(),
                        column: col_name.clone(),
                        label: format!("{old} → {trimmed}"),
                        kind: EventKind::StateChange,
                    });
                }
            }
            prev = Some(trimmed);
        }
    }

    markers.sort_by(|a, b| {
        a.time_hours
            .total_cmp(&b.time_hours)
            .then_with(|| a.column.cmp(&b.column))
            .then_with(|| a.label.cmp(&b.label))
    });
    Ok(markers)
}

fn count_out_of_range_for_rows(
    d: &Dataset,
    rows: &[ObsRow],
    track_cols: &[(String, Option<ReferenceRange>)],
) -> Res<usize> {
    let mut total = 0;
    for (col_name, range) in track_cols {
        let Some(rr) = range else {
            continue;
        };
        let col = d.column(col_name).map_err(|e| e.to_string())?;
        for r in rows {
            if let Some(v) = number(col, r.dataset_index).filter(|x| x.is_finite()) {
                if matches!(rr.classify(v), RangeFlag::Low | RangeFlag::High) {
                    total += 1;
                }
            }
        }
    }
    Ok(total)
}

// @glassbox:begin timeline_roster
/// Build the patient roster, parse and order observation times, record excluded rows, and select
/// the target patient (either explicitly requested or deterministically by highest acuity).
fn timeline_roster(d: &Dataset, spec: &TimelineSpec, step: &mut StepBuilder) -> Res<RosterData> {
    let pc = d.column(&spec.patient).map_err(|e| e.to_string())?;
    let tc = d.column(&spec.time).map_err(|e| e.to_string())?;

    // Identify static baseline columns (not patient/time/tracks/events/states and constant per patient).
    let mut assigned: BTreeSet<&str> = BTreeSet::new();
    assigned.insert(spec.patient.as_str());
    assigned.insert(spec.time.as_str());
    for c in &spec.vitals {
        assigned.insert(c.as_str());
    }
    for c in &spec.labs {
        assigned.insert(c.as_str());
    }
    for c in &spec.events {
        assigned.insert(c.as_str());
    }
    for c in &spec.states {
        assigned.insert(c.as_str());
    }
    let baseline_cols: Vec<String> = d
        .names()
        .iter()
        .zip(d.columns())
        .filter(|(n, col)| {
            !assigned.contains(n.as_str())
                && (is_static_baseline_name(&n.to_ascii_lowercase())
                    || is_constant_within_patient(d, pc, col))
        })
        .map(|(n, _)| n.clone())
        .collect();

    // Group raw rows by patient.
    type RawObs = (usize, usize, f64, Option<String>, bool);
    let mut raw_by_patient: BTreeMap<String, Vec<RawObs>> = BTreeMap::new();
    for i in 0..d.n_rows() {
        let row_id = d.row_ids()[i];
        let Some(pid) = text(pc, i).filter(|s| !s.trim().is_empty()) else {
            step.exclude(row_id, "missing patient identifier");
            continue;
        };
        let Some((abs_hours, ts, is_dt)) = parse_time_cell(tc, i, spec.time_unit) else {
            step.exclude(row_id, "missing or unparseable observation time");
            continue;
        };
        raw_by_patient
            .entry(pid)
            .or_default()
            .push((i, row_id, abs_hours, ts, is_dt));
    }
    if raw_by_patient.is_empty() {
        return Err("no row has both a patient identifier and a usable observation time".into());
    }

    // Precompute reference ranges across the dataset for out-of-range counts.
    let track_ranges: Vec<(String, Option<ReferenceRange>)> = spec
        .vitals
        .iter()
        .chain(spec.labs.iter())
        .map(|name| {
            let vals: Vec<f64> = d
                .column(name)
                .ok()
                .map(|c| {
                    (0..d.n_rows())
                        .filter_map(|i| number(c, i).filter(|x| x.is_finite()))
                        .collect()
                })
                .unwrap_or_default();
            (name.clone(), reference_range_for(name, &vals))
        })
        .collect();

    let mut rows_by_patient: BTreeMap<String, Vec<ObsRow>> = BTreeMap::new();
    let mut patients = Vec::with_capacity(raw_by_patient.len());

    for (pid, mut raw) in raw_by_patient {
        raw.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.1.cmp(&b.1)));
        let is_dt = raw.iter().any(|r| r.4);
        let origin = if is_dt { raw[0].2 } else { 0.0 };
        let obs_rows: Vec<ObsRow> = raw
            .into_iter()
            .map(|(idx, _row_id, abs_h, ts, _)| ObsRow {
                dataset_index: idx,
                time_hours: abs_h - origin,
                timestamp: ts,
            })
            .collect();

        let first_hours = obs_rows.first().map_or(0.0, |r| r.time_hours);
        let last_hours = obs_rows.last().map_or(0.0, |r| r.time_hours);
        let span_hours = (last_hours - first_hours).max(0.0);

        let (peak_news2, peak_risk) = if let Some(ews_spec) = &spec.ews {
            let pts = compute_ews_for_rows(d, &obs_rows, ews_spec)?;
            (
                pts.iter().filter_map(|p| p.news2).max(),
                pts.iter().filter_map(|p| p.risk).max(),
            )
        } else {
            (None, None)
        };

        let events = extract_events_for_rows(d, &obs_rows, spec)?;
        let out_of_range_count = count_out_of_range_for_rows(d, &obs_rows, &track_ranges)?;

        let mut baseline = Vec::new();
        for bcol in &baseline_cols {
            if let Ok(col) = d.column(bcol) {
                if let Some(val) = obs_rows.iter().find_map(|r| text(col, r.dataset_index)) {
                    baseline.push(KeyValue {
                        key: bcol.clone(),
                        value: val,
                    });
                }
            }
        }

        patients.push(PatientSummary {
            patient_id: pid.clone(),
            observations: obs_rows.len(),
            first_hours,
            last_hours,
            span_hours,
            peak_news2,
            peak_risk,
            event_count: events.len(),
            out_of_range_count,
            baseline,
        });
        rows_by_patient.insert(pid, obs_rows);
    }

    let selected_patient = match spec.patient_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => {
            if !rows_by_patient.contains_key(id) {
                return Err(format!(
                    "patient '{id}' not found in column '{}'",
                    spec.patient
                ));
            }
            id.to_string()
        }
        _ => patients
            .iter()
            .min_by_key(|p| {
                (
                    Reverse(p.event_count > 0),
                    Reverse(p.peak_news2.unwrap_or(0)),
                    Reverse(p.out_of_range_count),
                    p.patient_id.as_str(),
                )
            })
            .map(|p| p.patient_id.clone())
            .ok_or_else(|| "no patients available".to_string())?,
    };

    Ok(RosterData {
        rows_by_patient,
        patients,
        selected_patient,
        baseline_cols,
    })
}
// @glassbox:end timeline_roster

fn segment_summary(slice: &[TrackPoint]) -> TrendSegment {
    let n = slice.len();
    let start_hours = slice.first().map_or(0.0, |p| p.time_hours);
    let end_hours = slice.last().map_or(0.0, |p| p.time_hours);
    let mean = if n > 0 {
        slice.iter().map(|p| p.value).sum::<f64>() / n as f64
    } else {
        0.0
    };
    let sd = if n >= 2 {
        let ss: f64 = slice.iter().map(|p| (p.value - mean).powi(2)).sum();
        (ss / (n - 1) as f64).sqrt()
    } else {
        0.0
    };
    let pairs: Vec<(f64, f64)> = slice.iter().map(|p| (p.time_hours, p.value)).collect();
    TrendSegment {
        start_hours,
        end_hours,
        n,
        mean,
        sd,
        slope_per_hour: slope(&pairs),
    }
}

// @glassbox:begin timeline_tracks
/// Extract vital-sign and laboratory tracks for the selected patient, classify values against
/// adult reference ranges, detect mean change points with PELT, and summarise each segment.
fn timeline_tracks(d: &Dataset, rows: &[ObsRow], spec: &TimelineSpec) -> Res<Vec<TimelineTrack>> {
    let mut tracks = Vec::with_capacity(spec.vitals.len() + spec.labs.len());
    let specs: Vec<(&String, TrackRole)> = spec
        .vitals
        .iter()
        .map(|c| (c, TrackRole::Vital))
        .chain(spec.labs.iter().map(|c| (c, TrackRole::Lab)))
        .collect();

    let min_seg = spec.min_segment.max(1);

    for (col_name, role) in specs {
        let col = d.column(col_name).map_err(|e| e.to_string())?;
        let raw_vals: Vec<f64> = rows
            .iter()
            .filter_map(|r| number(col, r.dataset_index).filter(|x| x.is_finite()))
            .collect();
        let reference_range = reference_range_for(col_name, &raw_vals);

        let mut points = Vec::with_capacity(raw_vals.len());
        for r in rows {
            if let Some(value) = number(col, r.dataset_index).filter(|x| x.is_finite()) {
                let flag = reference_range
                    .as_ref()
                    .map_or(RangeFlag::Unknown, |rr| rr.classify(value));
                points.push(TrackPoint {
                    time_hours: r.time_hours,
                    timestamp: r.timestamp.clone(),
                    value,
                    flag,
                });
            }
        }

        let min = points.iter().map(|p| p.value).reduce(f64::min);
        let max = points.iter().map(|p| p.value).reduce(f64::max);
        let last = points.last().map(|p| p.value);
        let out_of_range = points
            .iter()
            .filter(|p| matches!(p.flag, RangeFlag::Low | RangeFlag::High))
            .count();

        let vals: Vec<f64> = points.iter().map(|p| p.value).collect();
        let mut change_points_hours = Vec::new();
        let mut segments = Vec::new();

        if !points.is_empty() {
            let ends = if vals.len() >= 2 * min_seg {
                let pen = default_penalty(&vals, ChangeCost::Mean);
                if pen > 0.0 && pen.is_finite() {
                    pelt(&vals, ChangeCost::Mean, min_seg, pen).unwrap_or_else(|_| vec![vals.len()])
                } else {
                    vec![vals.len()]
                }
            } else {
                vec![vals.len()]
            };

            let mut start = 0;
            for &end in &ends {
                if end > start && end <= points.len() {
                    segments.push(segment_summary(&points[start..end]));
                    if end < points.len() {
                        change_points_hours.push(points[end].time_hours);
                    }
                    start = end;
                }
            }
        }

        tracks.push(TimelineTrack {
            column: col_name.clone(),
            role,
            reference_range,
            points,
            min,
            max,
            last,
            out_of_range,
            change_points_hours,
            segments,
        });
    }

    Ok(tracks)
}
// @glassbox:end timeline_tracks

struct ContextData {
    ews: Vec<EwsPoint>,
    peak_news2: Option<u8>,
    peak_risk: Option<Risk>,
    ews_slope_per_hour: Option<f64>,
    events: Vec<EventMarker>,
    landmarks: Vec<LandmarkContext>,
}

// @glassbox:begin timeline_context
/// Compute the selected patient's NEWS2/qSOFA trajectory, extract clinical event and state-change
/// markers, and evaluate landmark risk windows.
fn timeline_context(d: &Dataset, rows: &[ObsRow], spec: &TimelineSpec) -> Res<ContextData> {
    let ews = if let Some(ews_spec) = &spec.ews {
        compute_ews_for_rows(d, rows, ews_spec)?
    } else {
        Vec::new()
    };
    let peak_news2 = ews.iter().filter_map(|p| p.news2).max();
    let peak_risk = ews.iter().filter_map(|p| p.risk).max();
    let ews_pairs: Vec<(f64, f64)> = ews
        .iter()
        .filter_map(|p| p.news2.map(|s| (p.time_hours, s as f64)))
        .collect();
    let ews_slope_per_hour = slope(&ews_pairs);

    let events = extract_events_for_rows(d, rows, spec)?;

    let has_event_col = spec
        .events
        .iter()
        .any(|c| !is_intervention_name(&c.to_ascii_lowercase()));
    let event_hours = events
        .iter()
        .filter(|e| e.kind == EventKind::Event)
        .map(|e| e.time_hours)
        .reduce(f64::min);
    let first_hours = rows.first().map_or(0.0, |r| r.time_hours);
    let last_observation_hours = rows.last().map(|r| r.time_hours);
    let last = last_observation_hours.unwrap_or(0.0);

    let mut landmark_times = spec.landmark_times_hours.clone();
    landmark_times.sort_by(f64::total_cmp);
    landmark_times.dedup();

    let h = spec.landmark_horizon_hours;
    let mut landmarks = Vec::with_capacity(landmark_times.len());
    for l in landmark_times {
        let (at_risk, status) = if !has_event_col {
            (false, LandmarkStatus::NoEventColumn)
        } else if event_hours.is_some_and(|e| e <= l) {
            (false, LandmarkStatus::EventBeforeLandmark)
        } else if first_hours > l || last < l {
            (false, LandmarkStatus::NotYetObserved)
        } else if event_hours.is_some_and(|e| e <= l + h) {
            (true, LandmarkStatus::AtRiskEvent)
        } else if last >= l + h {
            (true, LandmarkStatus::AtRiskEventFree)
        } else {
            (true, LandmarkStatus::AtRiskCensored)
        };
        landmarks.push(LandmarkContext {
            landmark_hours: l,
            horizon_hours: h,
            at_risk,
            status,
            event_hours,
            last_observation_hours,
        });
    }

    Ok(ContextData {
        ews,
        peak_news2,
        peak_risk,
        ews_slope_per_hour,
        events,
        landmarks,
    })
}
// @glassbox:end timeline_context

/// Build a single-patient clinical timeline from a longitudinal observation table.
///
/// Returns the structured [`TimelineResult`] alongside three GlassBox [`StepRecord`]s:
/// `timeline_roster`, `timeline_tracks`, and `timeline_context`.
pub fn build_timeline(d: &Dataset, spec: &TimelineSpec) -> Res<(TimelineResult, Vec<StepRecord>)> {
    if spec.min_segment == 0 {
        return Err("min_segment must be at least 1".into());
    }
    if !(spec.landmark_horizon_hours > 0.0 && spec.landmark_horizon_hours.is_finite()) {
        return Err("landmark_horizon_hours must be positive and finite".into());
    }

    let mut warnings = Vec::new();

    // Step 1: Patient roster & selection
    let mut s1 = StepBuilder::begin(
        "timeline_roster",
        "longitudinal",
        "Build patient roster and select target patient",
    )
    .purpose("Group observations by patient, order by time, summarise cohort acuity, and select the target patient.")
    .method("Rows missing a patient identifier or usable timestamp are excluded. Numeric times are converted using the configured unit; ISO 8601 date-times are expressed as hours since each patient's first observation. When no patient is specified, the highest-acuity patient is selected deterministically (event presence, peak NEWS2, out-of-range count, lexical ID).")
    .implementation(Implementation::new(
        "rustclinica_longitudinal::timeline::timeline_roster",
        "crates/rustclinica-longitudinal/src/timeline.rs",
        SOURCE,
    ))
    .parameters(serde_json::to_value(spec).unwrap_or_default())
    .input(d.n_rows(), d.n_cols(), "longitudinal observation rows")
    .limitation("Automatic patient selection prioritises acuity; review the full cohort roster when auditing ward-level patterns.");

    let roster = timeline_roster(d, spec, &mut s1)?;
    let selected_rows = roster
        .rows_by_patient
        .get(&roster.selected_patient)
        .ok_or_else(|| format!("selected patient '{}' missing", roster.selected_patient))?;
    let selected_summary = roster
        .patients
        .iter()
        .find(|p| p.patient_id == roster.selected_patient)
        .ok_or_else(|| "selected patient summary missing".to_string())?
        .clone();

    if !roster.baseline_cols.is_empty() {
        s1.artifacts(serde_json::json!({
            "selected_patient": roster.selected_patient,
            "baseline_columns": roster.baseline_cols,
        }));
    }
    s1.output(
        roster.patients.len(),
        d.n_cols(),
        &format!(
            "{} patients; selected {} ({} observations)",
            roster.patients.len(),
            roster.selected_patient,
            selected_rows.len()
        ),
    );
    let mut steps = vec![s1.finish()];

    // Step 2: Vital & lab tracks with reference ranges and PELT change points
    let mut s2 = StepBuilder::begin(
        "timeline_tracks",
        "longitudinal",
        "Extract vital and lab tracks with reference ranges and change points",
    )
    .purpose("Assemble vital-sign and laboratory time series for the selected patient, flag values outside adult reference ranges, and segment level shifts.")
    .method("Values are flagged against adult reference ranges where known. Tracks with at least 2 × min_segment observations and a positive finite BIC-style penalty are segmented using PELT (mean-shift cost) to identify change points and per-segment means, SDs, and slopes.")
    .implementation(Implementation::new(
        "rustclinica_longitudinal::timeline::timeline_tracks",
        "crates/rustclinica-longitudinal/src/timeline.rs",
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "patient_id": roster.selected_patient,
        "vitals": spec.vitals,
        "labs": spec.labs,
        "min_segment": spec.min_segment,
    }))
    .input(
        selected_rows.len(),
        spec.vitals.len() + spec.labs.len(),
        "selected patient observations",
    )
    .limitation("Built-in reference ranges are general adult ranges and do not account for pregnancy, paediatrics, or individualised clinical targets.")
    .limitation("PELT mean-shift segmentation is descriptive and depends on sampling density and min_segment.");

    let tracks = timeline_tracks(d, selected_rows, spec)?;
    let total_cp: usize = tracks.iter().map(|t| t.change_points_hours.len()).sum();
    let total_oor: usize = tracks.iter().map(|t| t.out_of_range).sum();
    if tracks.is_empty() {
        let w = "No vital-sign or laboratory track columns were configured.".to_string();
        s2.warn(w.clone());
        warnings.push(w);
    }
    s2.output(
        tracks.len(),
        0,
        &format!(
            "{} tracks; {} out-of-range point(s); {} change point(s)",
            tracks.len(),
            total_oor,
            total_cp
        ),
    );
    steps.push(s2.finish());

    // Step 3: EWS trajectory, event markers, and landmark risk windows
    let mut s3 = StepBuilder::begin(
        "timeline_context",
        "longitudinal",
        "Compute early-warning trajectory, events, and landmark windows",
    )
    .purpose("Overlay NEWS2/qSOFA scores, clinical events and state transitions, and landmark risk-window status on the patient's timeline.")
    .method("NEWS2 (RCP 2017) and qSOFA (Sepsis-3) are scored at each observation when an EWS mapping is present. Event indicators, interventions, and categorical state transitions are extracted chronologically, and each configured landmark window (L, L + H] is classified.")
    .implementation(Implementation::new(
        "rustclinica_longitudinal::timeline::timeline_context",
        "crates/rustclinica-longitudinal/src/timeline.rs",
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "patient_id": roster.selected_patient,
        "events": spec.events,
        "states": spec.states,
        "landmark_times_hours": spec.landmark_times_hours,
        "landmark_horizon_hours": spec.landmark_horizon_hours,
    }))
    .input(selected_rows.len(), 0, "selected patient observations")
    .limitation("Early-warning scores are decision aids for trained clinicians; incomplete observations can understate risk.");

    let ctx = timeline_context(d, selected_rows, spec)?;
    if spec.ews.is_none() {
        let w = "No EWS column mapping provided; NEWS2 and qSOFA trajectories were skipped."
            .to_string();
        s3.warn(w.clone());
        warnings.push(w);
    }
    s3.output(
        ctx.events.len(),
        ctx.landmarks.len(),
        &format!(
            "{} EWS points; {} event marker(s); {} landmark window(s)",
            ctx.ews.len(),
            ctx.events.len(),
            ctx.landmarks.len()
        ),
    );
    steps.push(s3.finish());

    let result = TimelineResult {
        patient_id: selected_summary.patient_id,
        n_patients: roster.patients.len(),
        observations: selected_summary.observations,
        first_hours: selected_summary.first_hours,
        last_hours: selected_summary.last_hours,
        span_hours: selected_summary.span_hours,
        baseline: selected_summary.baseline,
        tracks,
        ews: ctx.ews,
        peak_news2: ctx.peak_news2,
        peak_risk: ctx.peak_risk,
        ews_slope_per_hour: ctx.ews_slope_per_hour,
        events: ctx.events,
        landmarks: ctx.landmarks,
        patients: roster.patients,
        warnings,
    };

    Ok((result, steps))
}

// ---------------------------------------------------------------------------------------
// Table & Markdown renderers
// ---------------------------------------------------------------------------------------

fn fmt_opt(v: Option<f64>) -> String {
    v.map_or("—".into(), |x| format!("{x:.1}"))
}

/// Render the vital-sign and laboratory tracks summary table.
pub fn render_tracks(r: &TimelineResult, format: TableFormat) -> String {
    let head: Vec<String> = [
        "Track",
        "Role",
        "N",
        "Min",
        "Max",
        "Last",
        "Reference",
        "Out of range",
        "Change points (h)",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let rows: Vec<(bool, Vec<String>)> = r
        .tracks
        .iter()
        .map(|t| {
            let ref_str = t.reference_range.as_ref().map_or("—".into(), |rr| {
                format!("{:.1}–{:.1} {}", rr.low, rr.high, rr.unit)
            });
            let cp_str = if t.change_points_hours.is_empty() {
                "—".into()
            } else {
                t.change_points_hours
                    .iter()
                    .map(|h| format!("{h:.1}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            (
                false,
                vec![
                    t.column.clone(),
                    t.role.label().into(),
                    t.points.len().to_string(),
                    fmt_opt(t.min),
                    fmt_opt(t.max),
                    fmt_opt(t.last),
                    ref_str,
                    t.out_of_range.to_string(),
                    cp_str,
                ],
            )
        })
        .collect();
    render_grid(
        &head,
        &rows,
        &["Reference ranges are general adult ranges; change points are PELT mean shifts.".into()],
        &format!("Patient {} — clinical tracks", r.patient_id),
        format,
    )
}

/// Render the chronological event, intervention, and state-change markers table.
pub fn render_events(r: &TimelineResult, format: TableFormat) -> String {
    let head: Vec<String> = ["Time (h)", "Timestamp", "Column", "Kind", "Event"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let rows: Vec<(bool, Vec<String>)> = r
        .events
        .iter()
        .map(|e| {
            (
                false,
                vec![
                    format!("{:.1}", e.time_hours),
                    e.timestamp.clone().unwrap_or_else(|| "—".into()),
                    e.column.clone(),
                    e.kind.label().into(),
                    e.label.clone(),
                ],
            )
        })
        .collect();
    render_grid(
        &head,
        &rows,
        &[],
        &format!("Patient {} — events and state changes", r.patient_id),
        format,
    )
}

/// Render the cohort patient roster table.
pub fn render_patients(r: &TimelineResult, format: TableFormat) -> String {
    let head: Vec<String> = [
        "Patient",
        "Observations",
        "Span (h)",
        "Peak NEWS2",
        "Peak risk",
        "Events",
        "Out of range",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let rows: Vec<(bool, Vec<String>)> = r
        .patients
        .iter()
        .map(|p| {
            (
                false,
                vec![
                    p.patient_id.clone(),
                    p.observations.to_string(),
                    format!("{:.1}", p.span_hours),
                    p.peak_news2.map_or("—".into(), |n| n.to_string()),
                    p.peak_risk.map_or("—".into(), |rk| rk.label().into()),
                    p.event_count.to_string(),
                    p.out_of_range_count.to_string(),
                ],
            )
        })
        .collect();
    render_grid(
        &head,
        &rows,
        &[format!("Selected patient: {}.", r.patient_id)],
        "Cohort patient roster",
        format,
    )
}

/// Render a complete Markdown summary of the patient timeline.
pub fn timeline_markdown(r: &TimelineResult) -> String {
    let mut out = format!("## Patient timeline: {}\n\n", r.patient_id);
    out.push_str(&format!(
        "- **Observations:** {} ({:.1} h to {:.1} h; span {:.1} h)\n",
        r.observations, r.first_hours, r.last_hours, r.span_hours
    ));
    if !r.baseline.is_empty() {
        let base: Vec<String> = r
            .baseline
            .iter()
            .map(|kv| format!("{} = {}", kv.key, kv.value))
            .collect();
        out.push_str(&format!("- **Baseline:** {}\n", base.join(", ")));
    }
    if let Some(peak) = r.peak_news2 {
        let risk = r.peak_risk.map_or("unknown", Risk::label);
        let slope_txt = r
            .ews_slope_per_hour
            .map_or(String::new(), |s| format!(" (slope {:+.2}/h)", s));
        out.push_str(&format!(
            "- **Peak NEWS2:** {} ({}){}\n",
            peak, risk, slope_txt
        ));
    }
    out.push('\n');
    for w in &r.warnings {
        out.push_str(&format!("> {w}\n\n"));
    }
    if !r.tracks.is_empty() {
        out.push_str("### Clinical tracks\n\n");
        out.push_str(&render_tracks(r, TableFormat::Markdown));
        out.push('\n');
    }
    if !r.events.is_empty() {
        out.push_str("### Events and state changes\n\n");
        out.push_str(&render_events(r, TableFormat::Markdown));
        out.push('\n');
    }
    if !r.landmarks.is_empty() {
        out.push_str("### Landmark risk windows\n\n");
        let head: Vec<String> = ["Landmark (h)", "Horizon (h)", "At risk", "Status"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let rows: Vec<(bool, Vec<String>)> = r
            .landmarks
            .iter()
            .map(|l| {
                (
                    false,
                    vec![
                        format!("{:.1}", l.landmark_hours),
                        format!("{:.1}", l.horizon_hours),
                        if l.at_risk { "yes" } else { "no" }.into(),
                        l.status.label().into(),
                    ],
                )
            })
            .collect();
        out.push_str(&render_grid(
            &head,
            &rows,
            &[],
            "Landmark risk windows",
            TableFormat::Markdown,
        ));
        out.push('\n');
    }
    out.push_str("### Cohort patient roster\n\n");
    out.push_str(&render_patients(r, TableFormat::Markdown));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{inpatient_course_csv, ward_observations_csv};

    fn load_csv_str(csv: &str) -> Result<Dataset, String> {
        rustclinica_data::ingest::read_csv(csv, &Default::default())
            .map(|(d, _)| d)
            .map_err(|e| e.to_string())
    }

    #[test]
    fn ward_observations_timeline_detect_and_build() {
        let csv = ward_observations_csv(20, 42);
        let d = load_csv_str(&csv).unwrap();
        let spec = TimelineSpec::detect(&d).expect("spec detected");
        assert_eq!(spec.patient, "patient_id");
        assert_eq!(spec.time, "charted_at");
        assert!(spec.vitals.contains(&"heart_rate".to_string()));
        assert!(spec.vitals.contains(&"resp_rate".to_string()));
        assert!(spec.vitals.contains(&"spo2".to_string()));
        assert!(spec.vitals.contains(&"systolic_bp".to_string()));
        assert!(spec.vitals.contains(&"temperature".to_string()));
        assert!(spec.events.contains(&"on_oxygen".to_string()));
        assert!(spec.states.contains(&"acvpu".to_string()));
        assert!(spec.states.contains(&"spo2_scale".to_string()));
        assert!(spec.ews.is_some());

        let (r, steps) = build_timeline(&d, &spec).unwrap();
        assert_eq!(r.n_patients, 20);
        assert_eq!(r.patients.len(), 20);
        assert!(r.observations > 0);
        assert_eq!(r.tracks.len(), spec.vitals.len());
        assert!(!r.ews.is_empty());
        assert!(r.peak_news2.is_some());
        assert_eq!(steps.len(), 3);
        for s in &steps {
            assert!(!s.implementation.is_empty());
            for imp in &s.implementation {
                assert!(
                    !imp.source.starts_with("// source markers"),
                    "missing GlassBox markers for {}: {}",
                    imp.function,
                    imp.source
                );
            }
        }
    }

    #[test]
    fn inpatient_course_timeline_vitals_labs_and_landmarks() {
        let csv = inpatient_course_csv(20, 42);
        let d = load_csv_str(&csv).unwrap();
        let spec = TimelineSpec::detect(&d).expect("spec detected");
        assert_eq!(spec.patient, "patient_id");
        assert_eq!(spec.time, "hours");
        assert!(spec.vitals.contains(&"heart_rate".to_string()));
        assert!(spec.vitals.contains(&"resp_rate".to_string()));
        assert!(spec.vitals.contains(&"sbp".to_string()));
        assert!(spec.labs.contains(&"lactate".to_string()));
        assert!(spec.labs.contains(&"creatinine".to_string()));
        assert!(spec.events.contains(&"deteriorated".to_string()));
        assert!(!spec.vitals.contains(&"age".to_string()));
        assert!(!spec.labs.contains(&"age".to_string()));
        assert!(!spec.landmark_times_hours.is_empty());

        let (r, steps) = build_timeline(&d, &spec).unwrap();
        assert_eq!(r.n_patients, 20);
        assert!(r.baseline.iter().any(|kv| kv.key == "age"));
        assert!(r.baseline.iter().any(|kv| kv.key == "sex"));
        // Verify reference ranges and roles
        let lac = r
            .tracks
            .iter()
            .find(|t| t.column == "lactate")
            .expect("lactate track");
        assert_eq!(lac.role, TrackRole::Lab);
        let lac_rr = lac.reference_range.as_ref().expect("lactate range");
        assert_eq!(lac_rr.unit, "mmol/L");
        let cr = r
            .tracks
            .iter()
            .find(|t| t.column == "creatinine")
            .expect("creatinine track");
        assert_eq!(cr.reference_range.as_ref().unwrap().unit, "mg/dL");
        // Verify at least one out-of-range flag on highest-acuity patient
        assert!(r.tracks.iter().any(|t| t.out_of_range > 0));
        // Verify landmarks and events
        assert!(!r.landmarks.is_empty());
        assert!(r.events.iter().any(|e| e.kind == EventKind::Event));
        // Verify GlassBox markers
        assert_eq!(steps.len(), 3);
        for s in &steps {
            for imp in &s.implementation {
                assert!(!imp.source.starts_with("// source markers"));
            }
        }
    }

    #[test]
    fn pelt_detects_step_change_on_synthetic_track() {
        let mut rng = rustclinica_core::rng::Rng::new(7);
        let mut pid = Vec::new();
        let mut hrs = Vec::new();
        let mut hr = Vec::new();
        for i in 0..20 {
            pid.push(Some("P1".to_string()));
            hrs.push(Some(i as f64));
            let base = if i < 10 { 70.0 } else { 125.0 };
            hr.push(Some(base + 1.5 * rng.normal()));
        }
        let d = Dataset::new(
            vec!["patient_id".into(), "hours".into(), "heart_rate".into()],
            vec![
                Column::Categorical(pid),
                Column::Numeric(hrs),
                Column::Numeric(hr),
            ],
            (0..20).collect(),
        )
        .unwrap();
        let spec = TimelineSpec::detect(&d).unwrap();
        let (r, _) = build_timeline(&d, &spec).unwrap();
        let track = r
            .tracks
            .iter()
            .find(|t| t.column == "heart_rate")
            .expect("heart_rate track");
        assert_eq!(track.change_points_hours, vec![10.0]);
        assert_eq!(track.segments.len(), 2);
        assert!((track.segments[0].mean - 70.0).abs() < 3.0);
        assert!((track.segments[1].mean - 125.0).abs() < 3.0);
        assert_eq!(track.out_of_range, 10);
    }

    #[test]
    fn invalid_patient_id_returns_error() {
        let csv = ward_observations_csv(5, 7);
        let d = load_csv_str(&csv).unwrap();
        let mut spec = TimelineSpec::detect(&d).unwrap();
        spec.patient_id = Some("NONEXISTENT".into());
        let err = build_timeline(&d, &spec).unwrap_err();
        assert!(err.contains("NONEXISTENT"), "{err}");
    }

    #[test]
    fn renderers_produce_all_table_formats_and_markdown() {
        let csv = inpatient_course_csv(10, 99);
        let d = load_csv_str(&csv).unwrap();
        let spec = TimelineSpec::detect(&d).unwrap();
        let (r, _) = build_timeline(&d, &spec).unwrap();

        for fmt in [
            TableFormat::Markdown,
            TableFormat::Html,
            TableFormat::Latex,
            TableFormat::Csv,
        ] {
            let t = render_tracks(&r, fmt);
            let expected_track = if fmt == TableFormat::Latex {
                "heart\\_rate"
            } else {
                "heart_rate"
            };
            assert!(t.contains(expected_track), "{fmt:?}: {t}");
            let e = render_events(&r, fmt);
            assert!(!e.is_empty(), "{fmt:?}");
            let p = render_patients(&r, fmt);
            assert!(p.contains(&r.patient_id), "{fmt:?}: {p}");
        }

        let md = timeline_markdown(&r);
        assert!(md.contains(&format!("## Patient timeline: {}", r.patient_id)));
        assert!(md.contains("Landmark risk windows"));
        assert!(md.contains("Cohort patient roster"));
    }
}
