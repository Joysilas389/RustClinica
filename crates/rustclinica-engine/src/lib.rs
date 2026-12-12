//! # rustclinica-engine
//!
//! The single execution path for RustClinica workflows. The web app (through
//! WebAssembly), the CLI and future server/API all call [`run_pipeline`] with a
//! serialisable [`PipelineConfig`]; there is no second implementation.
//!
//! Pipeline (Phase 1):
//! ingest → quality assessment → cleaning → outcome extraction → stratified split
//! → imputation → encoding → scaling → training → evaluation (train & test)
//! → permutation importance → local explanations → experiment record.

pub mod config;
pub mod cv;
pub mod pipeline;
pub mod sample;
pub mod signing;
pub mod validation;

pub use config::{default_config, PipelineConfig, TuningConfig};
pub use pipeline::{
    inspect, inspect_source, run_pipeline, run_pipeline_source, verify_reproduction,
    verify_reproduction_source, DataSource, ExperimentRecord, Inspection, Prediction,
    ReproductionReport,
};
pub use signing::{verify_record, RecordSignature, RecordSigner, SignatureCheck, SignedStatement};
pub use validation::{validate_model, validate_model_source, ValidationReport};
