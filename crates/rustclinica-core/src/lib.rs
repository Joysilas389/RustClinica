//! # rustclinica-core
//!
//! Shared foundations for every RustClinica crate:
//!
//! * [`dataset`]: the columnar [`Dataset`] contract (with source-row lineage).
//! * [`error`]: the shared [`Error`] type.
//! * [`rng`]: a small, fully deterministic PRNG so experiments reproduce bit-for-bit
//!   on every platform (native and WebAssembly).
//! * [`linalg`]: the minimal dense linear algebra needed by Phase 1 models.
//! * [`hash`]: content hashing used by experiment records.
//!
//! This crate has no knowledge of statistics, models or the UI. Every other crate
//! depends on it; it depends on nothing internal.

pub mod dataset;
pub mod error;
pub mod hash;
pub mod linalg;
pub mod math;
pub mod rng;

pub use dataset::{Column, ColumnKind, Dataset, Value};
pub use error::{Error, Result};

/// Version of the RustClinica engine, recorded in every experiment.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
