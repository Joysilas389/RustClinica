//! # rustclinica-longitudinal
//!
//! Longitudinal clinical intelligence: what repeated observations of the same patients show
//! over time.
//!
//! * [`ews`]: early-warning scores for one set of observations: NEWS2 (Royal College of
//!   Physicians, 2017) and qSOFA (Sepsis-3).
//! * [`trajectory`]: scores over time from a table of repeated observations: each patient's
//!   trajectory, first times at medium and high risk, vital-sign trends, a cohort summary and an
//!   audit of observation frequency against the NEWS2 monitoring recommendations.
//! * [`waveform`]: signal quality indices (kSQI, pSQI, basSQI, flat line, clipping, missing
//!   samples, heart-rate feasibility) and windowed features of ECG, PPG, respiration and other
//!   waveforms, as a table with one row per window for modelling.
//! * [`time`]: observation times as hours, from numbers or ISO 8601 date-times.
//! * [`sample`]: a synthetic ward observation chart for tutorials and tests.
//!
//! Early-warning scores are aids to clinical judgement for trained staff. They do not diagnose,
//! and nothing here changes a model, a care plan or a deployment on its own.

pub mod ews;
pub mod sample;
pub mod time;
pub mod trajectory;
pub mod waveform;

pub use ews::{news2, qsofa, Acvpu, News2, Qsofa, Risk, Spo2Scale, Vitals};
pub use trajectory::{run_ews, EwsResult, EwsSpec, PatientTrajectory};
pub use waveform::{run_waveform, SignalKind, WaveformResult, WaveformSpec};
