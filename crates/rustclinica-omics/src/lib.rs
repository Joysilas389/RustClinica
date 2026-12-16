//! # rustclinica-omics
//!
//! Proteomics and other omics analysis: high-dimensional molecular measurements (for example
//! plasma proteins from Olink or SomaScan) alongside a clinical table.
//!
//! * [`data`]: the [`OmicsDataset`] data model (samples × features with explicit missing values,
//!   below-LOD and QC-warning flags, plate and panel metadata), importers for Olink long exports,
//!   SomaScan tidy exports and generic wide matrices, and [`link_clinical`] to join a clinical
//!   table by sample or participant.
//! * [`qc`]: sample and protein quality control ([`run_qc`]): missing and below-LOD shares,
//!   platform QC warnings, near-zero variance, principal-component outliers and per-panel
//!   median/IQR outliers, with every exclusion and its reasons recorded.
//! * [`mod@normalise`]: fitted transformers ([`fit_normaliser`], then [`NormaliseParams::apply`]):
//!   log2, below-LOD handling, plate median centring and imputation (half-minimum or kNN), and
//!   [`plate_diagnostics`].
//! * [`assoc`]: protein-by-protein association testing ([`associate`]): logistic or linear,
//!   adjusted for covariates and plate, per-SD estimates, Benjamini–Hochberg and Bonferroni,
//!   volcano and Manhattan plot data.
//! * [`risk`]: protein risk scores ([`risk_scores`]): clinical, proteins and combined models by
//!   nested cross-validation with elastic net, AUROC with DeLong intervals, AUROC differences by
//!   DeLong and paired bootstrap, calibration, selection frequencies, frozen models and external
//!   validation ([`validate_risk_model`]).
//! * [`linalg`]: the leading eigenpairs of a symmetric matrix and type-7 quantiles.
//! * [`sample`]: a synthetic Olink-like cohort with plate effects, missing values, values below
//!   the limit of detection, a few bad samples and planted protein–outcome associations, with the
//!   truth recorded, for tutorials and tests.
//!
//! Every step returns a GlassBox [`StepRecord`](rustclinica_glassbox::StepRecord), so each
//! import decision, exclusion and transformation is visible with the source that made it.
//!
//! This is research software, not a medical device. Synthetic data only ships with it; using
//! real participant data needs the appropriate legal, ethical and institutional approval.

pub mod assoc;
pub mod data;
pub mod linalg;
pub mod normalise;
pub mod qc;
pub mod risk;
pub mod sample;

pub use assoc::{associate, AssocResult, AssocSpec, Direction, ProteinAssoc};
pub use data::{
    import_olink_long, import_somascan_tidy, import_wide, link_clinical, FeatureMeta, LinkBy,
    Linked, OlinkColumns, OmicsDataset, Platform, SampleMeta, Scale, WideColumns,
};
pub use normalise::{
    fit_normaliser, normalise, plate_diagnostics, Imputation, LodHandling, NormaliseParams,
    NormaliseSpec, PlateDiagnostics, UnseenPlate,
};
pub use qc::{pca_scores, run_qc, PcaSummary, ProteinQc, QcResult, QcSpec, SampleQc};
pub use risk::{
    fit_risk_model, risk_scores, validate_risk_model, ModelKind, RiskModel, RiskResult, RiskSpec,
};
pub use sample::{synthetic_cohort, SyntheticCohort, SyntheticSpec, Truth};
