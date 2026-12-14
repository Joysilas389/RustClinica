//! # rustclinica-features
//!
//! Turns a cleaned [`rustclinica_core::Dataset`] into model-ready numeric
//! matrices (Layer 3) without leakage:
//!
//! 1. [`target::binary_target`] extracts the outcome.
//! 2. [`split::stratified_split`] (or [`split::grouped_split`], keeping each patient whole) splits rows *before* anything is fitted.
//! 3. [`preprocess::fit_transform`] fits imputation, encoding and scaling on the
//!    training partition only and applies the frozen transforms to the test partition.

pub mod preprocess;
pub mod split;
pub mod target;

pub use preprocess::{
    fit_transform, DesignMatrix, FittedPreprocessor, Imputation, PreprocessConfig, Scaling,
    TransformSummary,
};
pub use split::{grouped_kfold, grouped_split, stratified_kfold, stratified_split, Split};
pub use target::binary_target;
