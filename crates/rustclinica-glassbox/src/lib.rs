//! # rustclinica-glassbox
//!
//! GlassBox is RustClinica's execution-inspection system. Every important
//! computational operation produces a [`StepRecord`] that answers:
//!
//! 1. What entered the step ([`StepRecord::input`]).
//! 2. What operation was performed and why ([`StepRecord::title`], [`StepRecord::purpose`]).
//! 3. Which mathematical method was used ([`StepRecord::method`]).
//! 4. Which parameters were applied ([`StepRecord::parameters`]).
//! 5. Which Rust implementation executed it ([`StepRecord::implementation`]): the
//!    source shown is extracted at compile time with `include_str!` from the very
//!    file that was compiled into the running engine, between
//!    `// @glassbox:begin <name>` and `// @glassbox:end <name>` markers. It is not
//!    generated or paraphrased.
//! 6. What was produced ([`StepRecord::output`], [`StepRecord::artifacts`]).
//! 7. Which values changed and which rows were excluded, with reasons.
//! 8. Warnings, limitations and timing.

use rustclinica_core::Value;
use serde::{Deserialize, Serialize};
use web_time::Instant;

/// Maximum number of individual value changes stored per step. The total count is
/// always recorded; the cap only bounds record size.
pub const MAX_VALUE_CHANGES: usize = 500;

/// The Rust code that performed a step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Implementation {
    /// Fully-qualified Rust path, e.g. `rustclinica_features::impute::fit_imputer`.
    pub function: String,
    /// Repository-relative source file.
    pub source_file: String,
    /// The exact source of the function as compiled into this engine build.
    pub source: String,
}

impl Implementation {
    /// Build an implementation reference. `file_source` must be the `include_str!`
    /// of `source_file`; the snippet is the region between the markers named after
    /// the last path segment of `function`.
    pub fn new(function: &str, source_file: &str, file_source: &str) -> Self {
        let name = function.rsplit("::").next().unwrap_or(function);
        Self {
            function: function.to_string(),
            source_file: source_file.to_string(),
            source: extract_snippet(file_source, name).unwrap_or_else(|| {
                format!("// source markers for `{name}` not found in {source_file}")
            }),
        }
    }
}

/// Extract the code between `// @glassbox:begin name` and `// @glassbox:end name`.
pub fn extract_snippet(file_source: &str, name: &str) -> Option<String> {
    let begin = format!("// @glassbox:begin {name}");
    let end = format!("// @glassbox:end {name}");
    let start = file_source.find(&begin)? + begin.len();
    let stop = start + file_source[start..].find(&end)?;
    let body = &file_source[start..stop];
    // drop leading newline and common indentation
    let lines: Vec<&str> = body.trim_start_matches('\n').trim_end().lines().collect();
    let indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    Some(
        lines
            .iter()
            .map(|l| {
                if l.len() >= indent {
                    &l[indent..]
                } else {
                    l.trim()
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// Shape of the data entering or leaving a step.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DataSummary {
    pub rows: usize,
    pub columns: usize,
    pub description: String,
}

/// One cell changed by a step (Layer 2 provenance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValueChange {
    /// 1-based row number in the original source file.
    pub row_id: usize,
    pub column: String,
    pub original: Value,
    pub new: Value,
    pub reason: String,
}

/// One row excluded by a step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowExclusion {
    /// 1-based row number in the original source file.
    pub row_id: usize,
    pub reason: String,
}

/// Complete execution record of one computational step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepRecord {
    pub id: String,
    pub stage: String,
    pub title: String,
    pub purpose: String,
    pub method: String,
    pub implementation: Vec<Implementation>,
    pub parameters: serde_json::Value,
    pub input: DataSummary,
    pub output: DataSummary,
    /// Intermediate outputs (fitted statistics, encodings, coefficients, ...).
    pub artifacts: serde_json::Value,
    pub value_changes: Vec<ValueChange>,
    pub value_changes_total: usize,
    pub excluded_rows: Vec<RowExclusion>,
    pub warnings: Vec<String>,
    pub limitations: Vec<String>,
    /// Wall-clock duration. Excluded from reproducibility hashes.
    pub duration_ms: f64,
}

/// Builder used by engine code while a step executes.
pub struct StepBuilder {
    record: StepRecord,
    started: Instant,
}

impl StepBuilder {
    pub fn begin(id: &str, stage: &str, title: &str) -> Self {
        Self {
            record: StepRecord {
                id: id.into(),
                stage: stage.into(),
                title: title.into(),
                purpose: String::new(),
                method: String::new(),
                implementation: vec![],
                parameters: serde_json::Value::Null,
                input: DataSummary::default(),
                output: DataSummary::default(),
                artifacts: serde_json::Value::Null,
                value_changes: vec![],
                value_changes_total: 0,
                excluded_rows: vec![],
                warnings: vec![],
                limitations: vec![],
                duration_ms: 0.0,
            },
            started: Instant::now(),
        }
    }
    pub fn purpose(mut self, s: &str) -> Self {
        self.record.purpose = s.into();
        self
    }
    pub fn method(mut self, s: &str) -> Self {
        self.record.method = s.into();
        self
    }
    pub fn implementation(mut self, imp: Implementation) -> Self {
        self.record.implementation.push(imp);
        self
    }
    /// Add an implementation once the step has started (when it depends on a choice made inside the step).
    pub fn add_implementation(&mut self, imp: Implementation) {
        self.record.implementation.push(imp);
    }
    pub fn parameters(mut self, p: serde_json::Value) -> Self {
        self.record.parameters = p;
        self
    }
    pub fn input(mut self, rows: usize, columns: usize, description: &str) -> Self {
        self.record.input = DataSummary {
            rows,
            columns,
            description: description.into(),
        };
        self
    }
    pub fn limitation(mut self, s: &str) -> Self {
        self.record.limitations.push(s.into());
        self
    }
    pub fn warn(&mut self, s: impl Into<String>) {
        self.record.warnings.push(s.into());
    }
    pub fn change(&mut self, c: ValueChange) {
        self.record.value_changes_total += 1;
        if self.record.value_changes.len() < MAX_VALUE_CHANGES {
            self.record.value_changes.push(c);
        }
    }
    pub fn exclude(&mut self, row_id: usize, reason: impl Into<String>) {
        self.record.excluded_rows.push(RowExclusion {
            row_id,
            reason: reason.into(),
        });
    }
    pub fn artifacts(&mut self, a: serde_json::Value) {
        self.record.artifacts = a;
    }
    pub fn output(&mut self, rows: usize, columns: usize, description: &str) {
        self.record.output = DataSummary {
            rows,
            columns,
            description: description.into(),
        };
    }
    pub fn finish(mut self) -> StepRecord {
        self.record.duration_ms = self.started.elapsed().as_secs_f64() * 1000.0;
        self.record
    }
}

/// An ordered execution trace.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    pub steps: Vec<StepRecord>,
}

impl Trace {
    pub fn push(&mut self, s: StepRecord) {
        self.steps.push(s);
    }
    /// The trace with timings zeroed: the deterministic part used for reproducibility hashing.
    pub fn without_timings(&self) -> Trace {
        let mut t = self.clone();
        for s in &mut t.steps {
            s.duration_ms = 0.0;
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SELF_SOURCE: &str = include_str!("lib.rs");

    // @glassbox:begin example_fn
    fn example_fn(x: f64) -> f64 {
        x * 2.0
    }
    // @glassbox:end example_fn

    #[test]
    fn extracts_real_source() {
        assert_eq!(example_fn(2.0), 4.0);
        let imp = Implementation::new("tests::example_fn", "src/lib.rs", SELF_SOURCE);
        assert!(
            imp.source.starts_with("fn example_fn(x: f64) -> f64 {"),
            "{}",
            imp.source
        );
        assert!(imp.source.contains("x * 2.0"));
    }

    #[test]
    fn missing_marker_is_reported_not_faked() {
        let imp = Implementation::new("nope", "src/lib.rs", SELF_SOURCE);
        assert!(imp.source.contains("not found"));
    }

    #[test]
    fn change_cap_keeps_total() {
        let mut b = StepBuilder::begin("s", "test", "t");
        for i in 0..(MAX_VALUE_CHANGES + 10) {
            b.change(ValueChange {
                row_id: i,
                column: "c".into(),
                original: Value::Missing,
                new: Value::Number(1.0),
                reason: "r".into(),
            });
        }
        let r = b.finish();
        assert_eq!(r.value_changes.len(), MAX_VALUE_CHANGES);
        assert_eq!(r.value_changes_total, MAX_VALUE_CHANGES + 10);
    }
}
