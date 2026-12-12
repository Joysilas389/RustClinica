//! Clinical plausibility rules.
//!
//! A plausibility rule bounds values that are *physiologically possible*, not
//! *normal*. Values outside the bounds are almost certainly entry or unit errors.
//! The built-in defaults are deliberately wide heuristics for demonstration and
//! must be reviewed against local units and clinical context before use; they are
//! not validated reference ranges.

use rustclinica_core::{ColumnKind, Dataset};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlausibilityRule {
    pub column: String,
    pub min: f64,
    pub max: f64,
    pub unit: String,
    pub rationale: String,
}

/// (name aliases, min, max, unit, rationale)
const DEFAULTS: &[(&[&str], f64, f64, &str, &str)] = &[
    (
        &["age", "age_years"],
        0.0,
        120.0,
        "years",
        "Human lifespan bound",
    ),
    (
        &["heart_rate", "hr", "pulse"],
        20.0,
        300.0,
        "beats/min",
        "Outside this range is incompatible with sustained circulation or is a recording error",
    ),
    (
        &["systolic_bp", "sbp"],
        40.0,
        300.0,
        "mmHg",
        "Physiologically possible systolic pressure",
    ),
    (
        &["diastolic_bp", "dbp"],
        10.0,
        200.0,
        "mmHg",
        "Physiologically possible diastolic pressure",
    ),
    (
        &["temperature", "temp_c", "temp"],
        25.0,
        45.0,
        "°C",
        "Survivable core temperature range (Celsius)",
    ),
    (
        &["resp_rate", "respiratory_rate", "rr"],
        2.0,
        80.0,
        "breaths/min",
        "Physiologically possible respiratory rate",
    ),
    (
        &["spo2", "oxygen_saturation"],
        30.0,
        100.0,
        "%",
        "Saturation cannot exceed 100%",
    ),
    (
        &["wbc", "white_cell_count"],
        0.0,
        500.0,
        "10^9/L",
        "Includes extreme leukaemic counts",
    ),
    (
        &["lactate"],
        0.0,
        30.0,
        "mmol/L",
        "Upper bound of reported survivable lactate",
    ),
    (
        &["creatinine"],
        0.0,
        30.0,
        "mg/dL",
        "Assumes mg/dL; µmol/L data would need a different rule",
    ),
    (&["bmi"], 8.0, 120.0, "kg/m²", "Recorded human BMI extremes"),
];

/// Default rules for the numeric columns of `d` whose names match a known alias
/// (case-insensitive).
pub fn default_rules_for(d: &Dataset) -> Vec<PlausibilityRule> {
    let mut out = vec![];
    for (name, col) in d.names().iter().zip(d.columns()) {
        if col.kind() != ColumnKind::Numeric {
            continue;
        }
        let lname = name.to_lowercase();
        if let Some((_, min, max, unit, why)) = DEFAULTS
            .iter()
            .find(|(aliases, ..)| aliases.contains(&lname.as_str()))
        {
            out.push(PlausibilityRule {
                column: name.clone(),
                min: *min,
                max: *max,
                unit: unit.to_string(),
                rationale: why.to_string(),
            });
        }
    }
    out
}
