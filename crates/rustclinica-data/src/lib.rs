//! # rustclinica-data
//!
//! * [`ingest`]: CSV import with explicit missing-value tokens and type inference.
//! * [`stats`]: descriptive statistics used by profiling and elsewhere.
//! * [`profile`]: per-column dataset profiles for the Data Studio.
//!
//! Further formats (Parquet, Arrow, FHIR, OMOP) are planned as additional
//! ingestion modules producing the same [`rustclinica_core::Dataset`] contract.

pub mod ingest;
pub mod parquet;
pub mod profile;
pub mod stats;

pub use ingest::{read_csv, IngestOptions};
pub use parquet::{read_parquet, write_parquet};
pub use profile::{profile_dataset, ColumnProfile, DatasetProfile};
