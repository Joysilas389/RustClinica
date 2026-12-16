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

pub mod automl;
pub mod config;
pub mod cv;
pub mod imaging;
pub mod landmark;
pub mod longitudinal;
pub mod mixed;
pub mod omics;
pub mod pipeline;
pub mod power;
pub mod sample;
pub mod sentinel;
pub mod signing;
pub mod statistics;
pub mod timeline;
pub mod validation;
pub mod waveform;
pub mod workflow;

pub use automl::{
    analyze_automl_csv, analyze_automl_source, automl_hash, automl_report_markdown,
    render_leaderboard, suggest_automl_source, AutoMlCandidateSpec, AutoMlObjective, AutoMlReport,
    AutoMlResult, AutoMlSpec, CandidateResult, SearchPreset, AUTOML_SCHEMA_VERSION,
};
pub use config::{default_config, PipelineConfig, TuningConfig};
pub use imaging::{
    analyze_imaging_json, imaging_hash, imaging_report_markdown, imaging_sample_dataset,
    ImagingReport, IMAGING_SCHEMA_VERSION,
};
pub use landmark::{
    build_landmarks_csv, build_landmarks_source, landmark_hash, landmark_report_markdown,
    suggest_landmark_source, LandmarkReport,
};
pub use longitudinal::{
    analyze_ews, analyze_ews_source, ews_hash, ews_report_markdown, suggest_ews_source, EwsReport,
};
pub use mixed::{
    analyze_mixed, analyze_mixed_source, mixed_hash, mixed_report_markdown, suggest_mixed,
    suggest_mixed_source, MixedReport,
};
pub use omics::{
    omics_hash, omics_report_markdown, omics_sample_dataset, run_omics, OmicsFormat, OmicsReport,
    OmicsSpec, OmicsStage, OMICS_SCHEMA_VERSION,
};
pub use pipeline::{
    inspect, inspect_source, run_pipeline, run_pipeline_source, verify_reproduction,
    verify_reproduction_source, DataSource, ExperimentRecord, Inspection, Prediction,
    ReproductionReport,
};
pub use power::{default_power_plan, plan_power, power_hash, power_report_markdown, PowerReport};
pub use sentinel::{
    analyze_sentinel_csv, analyze_sentinel_source, render_drift_table, render_intersectional_table,
    sentinel_hash, sentinel_report_markdown, DriftLevel, FeatureDrift, SentinelReport,
    SentinelResult, SentinelSpec, SentinelStatus, SENTINEL_SCHEMA_VERSION,
};
pub use signing::{verify_record, RecordSignature, RecordSigner, SignatureCheck, SignedStatement};
pub use statistics::{
    analyze, analyze_source, default_statistics_config, statistics_hash, statistics_markdown,
    StatisticsConfig, StatisticsReport,
};
pub use timeline::{
    analyze_timeline_csv, analyze_timeline_source, suggest_timeline_source, timeline_hash,
    timeline_report_markdown, TimelineReport, TIMELINE_SCHEMA_VERSION,
};
pub use validation::{validate_model, validate_model_source, ValidationReport};
pub use waveform::{
    analyze_waveform, analyze_waveform_source, suggest_waveform_source, waveform_hash,
    waveform_report_markdown, WaveformReport,
};
pub use workflow::{
    render_workflow_summary, run_workflow_csv, run_workflow_source, validate_workflow,
    workflow_hash, workflow_report_markdown, MetricPair, NodeKind, NodeStatus, WorkflowEdge,
    WorkflowNode, WorkflowNodeResult, WorkflowReport, WorkflowResult, WorkflowSpec,
    WorkflowValidation, WORKFLOW_SCHEMA_VERSION,
};
