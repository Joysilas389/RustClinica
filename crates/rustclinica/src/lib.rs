//! # RustClinica
//!
//! A Rust-native framework for **clinical prediction research**: building,
//! evaluating, explaining and reproducing models that estimate a patient's risk
//! of a clinical outcome (deterioration, readmission, mortality, complications)
//! from tabular data. It is a domain framework, not a general-purpose ML library:
//! every workflow is shaped by what clinical prediction studies need.
//!
//! * **Data quality first**: physiological plausibility rules, duplicates and
//!   missingness are assessed and every change is recorded against the
//!   original row.
//! * **Leakage-safe by construction**: the outcome and identifiers can never be
//!   features; imputation, encoding and scaling are fitted on training rows only.
//! * **Uncertainty everywhere**: AUROC with confidence intervals, Wilson
//!   intervals for sensitivity and specificity, calibration slope and intercept.
//! * **Fairness screen**: performance by patient subgroup with gap flags.
//! * **Statistical Studio**: Table 1, hypothesis tests with effect sizes and
//!   intervals, correlations, multiple-comparison adjustment, linear, logistic and
//!   Poisson regression, Kaplan–Meier curves, Cox proportional hazards, diagnostic
//!   accuracy, ROC comparison and agreement (kappa, Bland–Altman, ICC).
//! * **Statistical signal processing**: Butterworth filters, Welch spectra and
//!   spectrograms, ECG R-peak detection, heart rate variability, autocorrelation and
//!   change points.
//! * **Early-warning scores and trajectories** ([`Study::early_warning`]): NEWS2 and qSOFA
//!   on repeated observations, each patient's escalations and vital-sign trends, and an audit
//!   of observation frequency.
//! * **Signal quality and waveform features** ([`Study::waveforms`]): kSQI, pSQI, basSQI,
//!   flat-line, clipping and heart-rate checks on windows of ECG, PPG and respiration, and a
//!   feature table with one row per window for modelling.
//! * **Landmark datasets** ([`Study::landmarks`]): one row per patient at risk at each
//!   landmark time, features from data recorded up to then, the outcome from the horizon after
//!   it, a leakage audit and patient-grouped splits ([`Study::group_by`]).
//! * **Linear mixed models** ([`Study::mixed_model`]): random intercepts and slopes per patient,
//!   REML or ML, variance components, intraclass correlation and per-patient effects.
//! * **Patient timelines** ([`Study::timeline`]): vital-sign and laboratory tracks with adult
//!   reference ranges and PELT change points, NEWS2/qSOFA trajectory, clinical events and
//!   landmark risk-window context.
//! * **Sample size and power** ([`power`]): means, proportions, ANOVA, correlation,
//!   survival, AUC and diagnostic precision, solved for size, power or effect.
//! * **GlassBox**: each step records its method, parameters, limitations and the
//!   exact Rust source that ran.
//! * **Reproducible**: experiment and results hashes; native and WebAssembly runs
//!   give identical results.
//!
//! ## Quick start
//!
//! ```
//! use rustclinica::prelude::*;
//!
//! # fn main() -> rustclinica::Result<()> {
//! // A synthetic deterioration dataset ships with RustClinica (no real patients).
//! let study = Study::from_csv(&rustclinica::sample_dataset())?
//!     .outcome("outcome", "1")?
//!     .id_columns(["patient_id"])?
//!     .cv_folds(5);
//!
//! let experiment = study.run(Model::logistic())?;
//! println!("{}", experiment.summary());
//! assert!(experiment.auroc().unwrap() > 0.7);
//! # Ok(())
//! # }
//! ```
//!
//! See the [user guide and tutorials](https://joysilas389.github.io/RustClinica/docs/)
//! for complete clinical workflows. The lower-level crates are re-exported
//! (for example [`engine`], [`ml`], [`glassbox`]) for full control.
//!
//! RustClinica is research software. It is not a medical device and its output
//! must not be used for clinical decisions without appropriate validation,
//! governance and approval.

mod automl;
mod early_warning;
mod experiment;
#[path = "imaging.rs"]
mod imaging_study;
mod landmarks;
mod model;
#[path = "omics.rs"]
mod omics_study;
mod sentinel;
mod statistics;
mod study;
mod timeline;
mod validation;
mod waveforms;
mod workflow;

pub mod power;
pub use automl::AutoMl;
pub use early_warning::EarlyWarning;
pub use experiment::{Comparison, Experiment};
pub use imaging_study::ImagingStudy;
pub use landmarks::{Landmarks, MixedModel};
pub use model::Model;
pub use omics_study::{OmicsRun, OmicsStudy};
pub use rustclinica_bias::IntersectionalAudit;
pub use rustclinica_engine::{
    validate_workflow, AutoMlObjective, AutoMlSpec, DriftLevel, NodeKind, NodeStatus, SearchPreset,
    SentinelSpec, SentinelStatus, WorkflowEdge, WorkflowNode, WorkflowSpec, WorkflowValidation,
};
pub use rustclinica_store::{
    create_model_card, promote_model_card, GovernanceApproval, ModelCard, ModelStage,
};
pub use sentinel::SentinelMonitor;
pub use statistics::{p_text, Analysis, Statistics};
pub use study::{Study, Subgroup};
pub use timeline::Timeline;
pub use validation::Validation;
pub use waveforms::Waveforms;
pub use workflow::WorkflowRun;

pub use rustclinica_bias as bias;
pub use rustclinica_core as core;
pub use rustclinica_data as data;
pub use rustclinica_engine as engine;
pub use rustclinica_explainability as explainability;
pub use rustclinica_features as features;
pub use rustclinica_glassbox as glassbox;
pub use rustclinica_imaging as imaging;
pub use rustclinica_longitudinal as longitudinal;
pub use rustclinica_ml as ml;
pub use rustclinica_omics as omics;
pub use rustclinica_quality as quality;
pub use rustclinica_stats as stats;
pub use rustclinica_store as store;

pub use rustclinica_core::{Error, Result};

/// The synthetic sample dataset (1,208 rows; no real patients) as CSV text.
pub fn sample_dataset() -> String {
    rustclinica_engine::sample::generate()
}

/// A synthetic external validation cohort from a second simulated hospital
/// (800 patients; older, more emergency admissions, higher risk; no real patients).
pub fn external_sample_dataset() -> String {
    rustclinica_engine::sample::generate_external()
}

/// A synthetic two-year follow-up cohort for survival analysis (600 patients,
/// `time_days` and `died`; no real patients).
pub fn survival_sample_dataset() -> String {
    rustclinica_engine::sample::generate_survival()
}

/// A synthetic diagnostic-accuracy and method-comparison study (400 patients: a reference
/// standard, a rapid test, markers, paired methods and repeated ratings; no real patients).
pub fn diagnostic_sample_dataset() -> String {
    rustclinica_engine::sample::generate_diagnostic()
}

/// A synthetic two-minute recording at 250 Hz: a single-lead ECG (`ecg_mv`) whose heart rate
/// steps from 66 to 84 bpm half-way, and a respiration trace (no real patients).
pub fn signal_sample_dataset() -> String {
    rustclinica_engine::sample::generate_signal()
}

/// A synthetic ward observation chart: repeated vital signs of 40 adult inpatients over two to
/// three days, some of whom deteriorate (no real patients).
pub fn ward_sample_dataset() -> String {
    rustclinica_engine::sample::generate_ward()
}

/// Synthetic bedside-monitor recordings: four one-minute recordings at 125 Hz with a
/// single-lead ECG, a PPG and a respiration trace, three of them with artefacts (lead off,
/// motion, muscle noise, saturation, a detached probe, a gap); no real patients.
pub fn monitor_sample_dataset() -> String {
    rustclinica_engine::sample::generate_monitor()
}

/// Synthetic inpatient courses: 300 adults observed every 4–8 hours for up to five days from
/// admission, about a fifth of whom deteriorate (no real patients).
pub fn inpatient_sample_dataset() -> String {
    rustclinica_engine::sample::generate_inpatient()
}

/// Synthetic clinical imaging cohort: 24 deterministic 32×32 chest-radiograph-like phantoms
/// across four phenotypes (`normal`, `focal_opacity`, `cardiomegaly`, `low_quality_noisy`),
/// serialized as JSON (no real patients).
pub fn imaging_sample_dataset() -> String {
    rustclinica_engine::imaging_sample_dataset()
}

/// Everything needed for typical studies: `use rustclinica::prelude::*;`
pub mod prelude {
    pub use crate::power::PowerSpecExt;
    pub use crate::{
        create_model_card, promote_model_card, validate_workflow, Analysis, AutoMl,
        AutoMlObjective, AutoMlSpec, Comparison, DriftLevel, EarlyWarning, Experiment,
        GovernanceApproval, ImagingStudy, IntersectionalAudit, Landmarks, MixedModel, Model,
        ModelCard, ModelStage, NodeKind, NodeStatus, OmicsRun, OmicsStudy, SearchPreset,
        SentinelMonitor, SentinelSpec, SentinelStatus, Statistics, Study, Subgroup, Timeline,
        Validation, Waveforms, WorkflowEdge, WorkflowNode, WorkflowRun, WorkflowSpec,
        WorkflowValidation,
    };
    pub use rustclinica_engine::{OmicsFormat, OmicsSpec};
    pub use rustclinica_imaging::{ClinicalImage, ImagingSpec, QcStatus, RoiBox};
    pub use rustclinica_longitudinal::landmark::{Censoring, EventSource, Summary, TimeOrigin};
    pub use rustclinica_longitudinal::timeline::{EventKind, LandmarkStatus, RangeFlag, TrackRole};
    pub use rustclinica_longitudinal::waveform::{Channel, QualityThresholds};
    pub use rustclinica_longitudinal::{
        EwsSpec, LandmarkSpec, Risk, SignalKind, Spo2Scale, TimelineSpec, WaveformSpec,
    };
    pub use rustclinica_ml::Activation;
    pub use rustclinica_omics::{
        AssocSpec, Imputation, LinkBy, LodHandling, ModelKind, NormaliseSpec, QcSpec, RiskSpec,
    };
    pub use rustclinica_quality::{ImplausibleAction, Severity};
    pub use rustclinica_stats::analysis::{
        AssociationMethod, CorrelationMethod, GroupMethod, PairedMethod,
    };
    pub use rustclinica_stats::diagnostic::{Direction, KappaWeights};
    pub use rustclinica_stats::mixed::{MixedMethod, MixedSpec};
    pub use rustclinica_stats::regression::{Family, RegressionSpec};
    pub use rustclinica_stats::signal::{ChangeCost, Detrend, FilterKind};
    pub use rustclinica_stats::signal_analysis::{Band, SpectrumMethod};
    pub use rustclinica_stats::survival::{CoxSpec, LogRankWeight, SurvivalSpec};
    pub use rustclinica_stats::table_one::TableFormat;
    pub use rustclinica_stats::tests::Adjustment;
    pub use rustclinica_store::Store;
}
