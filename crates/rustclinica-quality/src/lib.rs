//! # rustclinica-quality
//!
//! * [`rules`]: configurable clinical plausibility rules.
//! * [`mod@assess`]: a read-only data-quality assessment. It never changes data.
//! * [`mod@clean`]: explicit, configured cleaning (duplicate removal, handling of
//!   implausible values, exclusion of rows without an outcome). Every changed
//!   value and excluded row is recorded in GlassBox with its reason.

pub mod assess;
pub mod clean;
pub mod rules;

pub use assess::{assess, Issue, QualityReport, Severity};
pub use clean::{clean, CleaningConfig, ImplausibleAction};
pub use rules::{default_rules_for, PlausibilityRule};
