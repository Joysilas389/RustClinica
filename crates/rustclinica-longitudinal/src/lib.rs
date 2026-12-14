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
//! * [`landmark`]: leakage-safe landmark datasets for prediction models: one row per patient at
//!   risk at each landmark time, features from data recorded up to then, the outcome from the
//!   horizon after it, an audit that no later value was used, and a patient-grouped split.
//! * [`timeline`]: single-patient clinical timeline combining vital-sign and laboratory tracks
//!   with adult reference ranges and PELT change points, NEWS2/qSOFA trajectory, clinical events
//!   and state changes, and landmark risk-window context.
//! * [`time`]: observation times as hours, from numbers or ISO 8601 date-times.
//! * [`sample`]: synthetic ward charts, monitor recordings and inpatient courses for tutorials
//!   and tests.
//!
//! Early-warning scores are aids to clinical judgement for trained staff. They do not diagnose,
//! and nothing here changes a model, a care plan or a deployment on its own.

pub mod ews;
pub mod landmark;
pub mod sample;
pub mod time;
pub mod timeline;
pub mod trajectory;
pub mod waveform;

pub use ews::{news2, qsofa, Acvpu, News2, Qsofa, Risk, Spo2Scale, Vitals};
pub use landmark::{build_landmarks, LandmarkResult, LandmarkSpec};
pub use timeline::{build_timeline, TimelineResult, TimelineSpec};
pub use trajectory::{run_ews, EwsResult, EwsSpec, PatientTrajectory};
pub use waveform::{run_waveform, SignalKind, WaveformResult, WaveformSpec};
