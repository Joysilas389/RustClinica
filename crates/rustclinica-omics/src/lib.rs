//! # rustclinica-omics
//!
//! Proteomics and other omics analysis: high-dimensional molecular measurements (for example
//! plasma proteins from Olink or SomaScan) alongside a clinical table.
//!
//! * [`data`]: the [`OmicsDataset`] data model (samples × features with explicit missing values,
//!   below-LOD and QC-warning flags, plate and panel metadata), importers for Olink long exports,
//!   SomaScan tidy exports and generic wide matrices, and [`link_clinical`] to join a clinical
//!   table by sample or participant.
//! * [`sample`]: a synthetic Olink-like cohort with plate effects, missing values, values below
//!   the limit of detection, a few bad samples and planted protein–outcome associations, with the
//!   truth recorded, for tutorials and tests.
//!
//! Every step returns a GlassBox [`StepRecord`](rustclinica_glassbox::StepRecord), so each
//! import decision, exclusion and transformation is visible with the source that made it.
//!
//! This is research software, not a medical device. Synthetic data only ships with it; using
//! real participant data needs the appropriate legal, ethical and institutional approval.

pub mod data;
pub mod sample;

pub use data::{
    import_olink_long, import_somascan_tidy, import_wide, link_clinical, FeatureMeta, LinkBy,
    Linked, OlinkColumns, OmicsDataset, Platform, SampleMeta, Scale, WideColumns,
};
pub use sample::{synthetic_cohort, SyntheticCohort, SyntheticSpec, Truth};
