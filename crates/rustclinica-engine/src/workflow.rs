//! Visual Workflow Studio (ADR 0021): declarative clinical analysis DAGs compiled
//! onto the single RustClinica execution engine with GlassBox provenance.
//!
//! A [`WorkflowSpec`] is a serialisable directed acyclic graph of typed clinical
//! stages ([`NodeKind`]) connected by [`WorkflowEdge`]s. Every workflow is
//! validated deterministically (unique IDs, valid endpoints, Kahn's topological
//! sort for cycle detection, and clinical ordering rules) before execution.
//! Derived datasets (such as patient-grouped landmark tables) and trained
//! [`ExperimentRecord`]s flow downstream along the DAG so each stage executes
//! through the same leakage-safe engine used by the CLI, REST API, and browser
//! WebAssembly studio.

use crate::automl::{analyze_automl_source, suggest_automl_source, AutoMlObjective, SearchPreset};
use crate::config::default_config;
use crate::landmark::{build_landmarks_source, LandmarkSpec};
use crate::pipeline::{inspect_source, run_pipeline_source, DataSource, ExperimentRecord};
use crate::statistics::{analyze_source, default_statistics_config};
use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Error, Result, ENGINE_VERSION};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord, Trace};
use rustclinica_omics::assoc::{associate, AssocSpec};
use rustclinica_omics::data::{
    import_olink_long, import_wide, link_clinical, LinkBy, Linked, OlinkColumns, OmicsDataset,
    Scale, WideColumns,
};
use rustclinica_omics::normalise::{normalise, plate_diagnostics, NormaliseSpec};
use rustclinica_omics::qc::{run_qc, QcSpec};
use rustclinica_omics::risk::{risk_scores, ModelKind, RiskSpec};
use rustclinica_omics::sample::{synthetic_cohort, SyntheticSpec};
use rustclinica_quality::Severity;
use rustclinica_stats::analysis::{AnalysisOutput, AnalysisSpec};
use rustclinica_stats::table_one::{render_grid, TableFormat};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Version of the [`WorkflowReport`] JSON schema.
pub const WORKFLOW_SCHEMA_VERSION: u32 = 1;

/// Source of this module, embedded for GlassBox provenance inspection.
pub const SOURCE: &str = include_str!("workflow.rs");

const FILE: &str = "crates/rustclinica-engine/src/workflow.rs";

const GOVERNANCE_NOTICE: &str = "Research workflow output only — RustClinica Visual Workflow \
Studio executes deterministic, auditable research pipelines and never auto-deploys models or \
produces clinical directives. Independent external validation, calibration review, subgroup \
fairness audit, and institutional governance approval are required before any clinical use.";

/// Supported node types in a clinical workflow DAG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// Raw tabular dataset ingestion (root node with no incoming edges).
    DataSource,
    /// Read-only data-quality assessment (missingness, duplicates, plausibility).
    DataQuality,
    /// Baseline cohort characteristics table (Table 1).
    TableOne,
    /// Leakage-safe longitudinal landmark dataset construction.
    Landmarks,
    /// Full clinical prediction pipeline (split, preprocessing, training, CV, evaluation).
    TrainEvaluate,
    /// Leakage-safe multi-family Clinical AutoML search (advisory leaderboard).
    AutoMl,
    /// Subgroup fairness screening on an upstream trained model's held-out predictions.
    FairnessAudit,
    /// Import an omics export (or the synthetic cohort) and link it to the clinical table.
    OmicsImport,
    /// Sample and protein quality control of the upstream omics data.
    OmicsQc,
    /// Normalisation of the upstream omics data (fitted transformers).
    OmicsNormalise,
    /// Protein-by-protein association testing with false discovery rate control.
    OmicsAssociation,
    /// Protein risk scores by nested cross-validation (clinical vs proteins vs combined).
    OmicsRiskScore,
}

impl NodeKind {
    /// Human-readable label for reports and summary tables.
    pub fn label(&self) -> &'static str {
        match self {
            NodeKind::DataSource => "Data source",
            NodeKind::DataQuality => "Data quality",
            NodeKind::TableOne => "Table 1",
            NodeKind::Landmarks => "Landmarks",
            NodeKind::TrainEvaluate => "Train & evaluate",
            NodeKind::AutoMl => "Clinical AutoML",
            NodeKind::FairnessAudit => "Fairness audit",
            NodeKind::OmicsImport => "Omics import",
            NodeKind::OmicsQc => "Omics QC",
            NodeKind::OmicsNormalise => "Omics normalisation",
            NodeKind::OmicsAssociation => "Protein association",
            NodeKind::OmicsRiskScore => "Protein risk score",
        }
    }
}

/// Execution outcome of a single workflow node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    /// Node completed with no warnings.
    Succeeded,
    /// Node completed with one or more clinical or statistical warnings.
    Warning,
    /// Node was skipped without running.
    Skipped,
    /// Node failed during execution.
    Failed,
}

impl NodeStatus {
    /// Human-readable status label for reports and summary tables.
    pub fn label(&self) -> &'static str {
        match self {
            NodeStatus::Succeeded => "succeeded",
            NodeStatus::Warning => "warning",
            NodeStatus::Skipped => "skipped",
            NodeStatus::Failed => "failed",
        }
    }
}

/// A single typed stage in a [`WorkflowSpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowNode {
    /// Unique identifier for this node within the workflow.
    pub id: String,
    /// Human-readable display label shown on the canvas and in reports.
    pub label: String,
    /// Functional stage type executed by the engine.
    pub kind: NodeKind,
    /// Horizontal canvas coordinate in `[0..900]`.
    #[serde(default)]
    pub x: f64,
    /// Vertical canvas coordinate in `[0..340]`.
    #[serde(default)]
    pub y: f64,
    /// Optional stage-specific JSON parameters (e.g. `cv_folds`, `preset`, `group`).
    #[serde(default)]
    pub params: serde_json::Value,
}

/// A directed dependency edge between two nodes in a [`WorkflowSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowEdge {
    /// Source (upstream) node identifier.
    pub from: String,
    /// Target (downstream) node identifier.
    pub to: String,
    /// Optional human-readable data-flow label (e.g. `"cleaned cohort"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Complete, serialisable specification of a clinical analysis workflow DAG.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowSpec {
    /// Workflow name.
    pub name: String,
    /// Short description of the clinical analysis goal.
    #[serde(default)]
    pub description: String,
    /// Ordered list of workflow nodes.
    pub nodes: Vec<WorkflowNode>,
    /// Directed edges connecting upstream nodes to downstream consumers.
    pub edges: Vec<WorkflowEdge>,
}

impl WorkflowSpec {
    /// Names of all built-in clinical workflow presets.
    pub fn presets() -> &'static [&'static str] {
        &[
            "clinical_prediction",
            "governed_automl",
            "longitudinal_landmark",
            "omics_biomarker",
        ]
    }

    /// Construct one of the built-in clinical workflow presets with clean layout coordinates.
    pub fn preset(name: &str) -> std::result::Result<WorkflowSpec, String> {
        match name {
            "clinical_prediction" => Ok(WorkflowSpec {
                name: "Clinical prediction & fairness audit".into(),
                description: "Ingest a tabular cohort, assess data quality, generate baseline \
                    Table 1 characteristics, train and cross-validate a prediction model, and \
                    screen held-out subgroup fairness."
                    .into(),
                nodes: vec![
                    WorkflowNode {
                        id: "data".into(),
                        label: "Cohort data".into(),
                        kind: NodeKind::DataSource,
                        x: 40.0,
                        y: 150.0,
                        params: serde_json::json!({}),
                    },
                    WorkflowNode {
                        id: "quality".into(),
                        label: "Data quality".into(),
                        kind: NodeKind::DataQuality,
                        x: 240.0,
                        y: 150.0,
                        params: serde_json::json!({}),
                    },
                    WorkflowNode {
                        id: "table1".into(),
                        label: "Baseline Table 1".into(),
                        kind: NodeKind::TableOne,
                        x: 470.0,
                        y: 60.0,
                        params: serde_json::json!({}),
                    },
                    WorkflowNode {
                        id: "train".into(),
                        label: "Train & evaluate".into(),
                        kind: NodeKind::TrainEvaluate,
                        x: 470.0,
                        y: 230.0,
                        params: serde_json::json!({ "cv_folds": 3 }),
                    },
                    WorkflowNode {
                        id: "fairness".into(),
                        label: "Fairness audit".into(),
                        kind: NodeKind::FairnessAudit,
                        x: 710.0,
                        y: 230.0,
                        params: serde_json::json!({}),
                    },
                ],
                edges: vec![
                    WorkflowEdge {
                        from: "data".into(),
                        to: "quality".into(),
                        label: Some("raw cohort".into()),
                    },
                    WorkflowEdge {
                        from: "quality".into(),
                        to: "table1".into(),
                        label: Some("cohort".into()),
                    },
                    WorkflowEdge {
                        from: "quality".into(),
                        to: "train".into(),
                        label: Some("cleaned cohort".into()),
                    },
                    WorkflowEdge {
                        from: "train".into(),
                        to: "fairness".into(),
                        label: Some("test predictions".into()),
                    },
                ],
            }),
            "governed_automl" => Ok(WorkflowSpec {
                name: "Governed Clinical AutoML".into(),
                description: "Ingest a tabular cohort, assess data quality, and run a \
                    leakage-safe multi-family Clinical AutoML search (advisory leaderboard only)."
                    .into(),
                nodes: vec![
                    WorkflowNode {
                        id: "data".into(),
                        label: "Cohort data".into(),
                        kind: NodeKind::DataSource,
                        x: 70.0,
                        y: 155.0,
                        params: serde_json::json!({}),
                    },
                    WorkflowNode {
                        id: "quality".into(),
                        label: "Data quality".into(),
                        kind: NodeKind::DataQuality,
                        x: 340.0,
                        y: 155.0,
                        params: serde_json::json!({}),
                    },
                    WorkflowNode {
                        id: "automl".into(),
                        label: "Clinical AutoML (quick)".into(),
                        kind: NodeKind::AutoMl,
                        x: 620.0,
                        y: 155.0,
                        params: serde_json::json!({ "preset": "quick", "cv_folds": 3 }),
                    },
                ],
                edges: vec![
                    WorkflowEdge {
                        from: "data".into(),
                        to: "quality".into(),
                        label: Some("raw cohort".into()),
                    },
                    WorkflowEdge {
                        from: "quality".into(),
                        to: "automl".into(),
                        label: Some("cleaned cohort".into()),
                    },
                ],
            }),
            "longitudinal_landmark" => Ok(WorkflowSpec {
                name: "Longitudinal landmark prediction".into(),
                description: "Ingest repeated inpatient observations, check data quality, build \
                    a leakage-safe landmark dataset, and train a patient-grouped prediction model."
                    .into(),
                nodes: vec![
                    WorkflowNode {
                        id: "data".into(),
                        label: "Longitudinal chart".into(),
                        kind: NodeKind::DataSource,
                        x: 40.0,
                        y: 155.0,
                        params: serde_json::json!({}),
                    },
                    WorkflowNode {
                        id: "quality".into(),
                        label: "Data quality".into(),
                        kind: NodeKind::DataQuality,
                        x: 245.0,
                        y: 155.0,
                        params: serde_json::json!({}),
                    },
                    WorkflowNode {
                        id: "landmarks".into(),
                        label: "Landmark builder".into(),
                        kind: NodeKind::Landmarks,
                        x: 465.0,
                        y: 155.0,
                        params: serde_json::json!({}),
                    },
                    WorkflowNode {
                        id: "train".into(),
                        label: "Patient-grouped model".into(),
                        kind: NodeKind::TrainEvaluate,
                        x: 700.0,
                        y: 155.0,
                        params: serde_json::json!({ "cv_folds": 3 }),
                    },
                ],
                edges: vec![
                    WorkflowEdge {
                        from: "data".into(),
                        to: "quality".into(),
                        label: Some("repeated obs".into()),
                    },
                    WorkflowEdge {
                        from: "quality".into(),
                        to: "landmarks".into(),
                        label: Some("checked chart".into()),
                    },
                    WorkflowEdge {
                        from: "landmarks".into(),
                        to: "train".into(),
                        label: Some("patient-grouped landmarks".into()),
                    },
                ],
            }),
            "omics_biomarker" => {
                let node = |id: &str,
                            label: &str,
                            kind: NodeKind,
                            x: f64,
                            y: f64,
                            params: serde_json::Value| WorkflowNode {
                    id: id.into(),
                    label: label.into(),
                    kind,
                    x,
                    y,
                    params,
                };
                let edge = |from: &str, to: &str, label: &str| WorkflowEdge {
                    from: from.into(),
                    to: to.into(),
                    label: Some(label.into()),
                };
                Ok(WorkflowSpec {
                    name: "Omics biomarker discovery and risk score".into(),
                    description: "Import a plasma proteomics cohort (synthetic Olink-like data), \
                        run sample and protein QC, normalise, test each protein against GDM \
                        with false discovery rate control, and compare clinical, protein and \
                        combined risk scores by nested cross-validation."
                        .into(),
                    nodes: vec![
                        node(
                            "data",
                            "Clinical table",
                            NodeKind::DataSource,
                            40.0,
                            155.0,
                            serde_json::json!({}),
                        ),
                        node(
                            "import",
                            "Omics import",
                            NodeKind::OmicsImport,
                            230.0,
                            155.0,
                            serde_json::json!({"sample": {"participants": 300, "proteins": 200}}),
                        ),
                        node(
                            "qc",
                            "Omics QC",
                            NodeKind::OmicsQc,
                            420.0,
                            155.0,
                            serde_json::json!({}),
                        ),
                        node(
                            "normalise",
                            "Normalisation",
                            NodeKind::OmicsNormalise,
                            610.0,
                            80.0,
                            serde_json::json!({}),
                        ),
                        node(
                            "assoc",
                            "Protein association",
                            NodeKind::OmicsAssociation,
                            800.0,
                            80.0,
                            serde_json::json!({"variable": "gdm", "family": "logistic", "covariates": ["age", "bmi", "parity"]}),
                        ),
                        node(
                            "risk",
                            "Protein risk score",
                            NodeKind::OmicsRiskScore,
                            610.0,
                            235.0,
                            serde_json::json!({"outcome": "gdm", "clinical": ["age", "bmi", "parity"], "alphas": [1.0], "bootstrap": 500}),
                        ),
                    ],
                    edges: vec![
                        edge("data", "import", "clinical table"),
                        edge("import", "qc", "linked omics"),
                        edge("qc", "normalise", "QC-passed"),
                        edge("normalise", "assoc", "normalised"),
                        edge("qc", "risk", "QC-passed"),
                    ],
                })
            }
            _ => Err(format!(
                "unknown workflow preset '{name}': expected one of {}",
                Self::presets().join(", ")
            )),
        }
    }
}

/// Result of validating a [`WorkflowSpec`] before execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowValidation {
    /// `true` when the workflow has no structural or clinical ordering errors.
    pub valid: bool,
    /// Deterministic topological execution order of node IDs (empty when invalid).
    pub execution_order: Vec<String>,
    /// Blocking structural, cycle, or clinical-ordering errors.
    pub errors: Vec<String>,
    /// Non-blocking methodological advisories.
    pub warnings: Vec<String>,
}

/// A key-value metric emitted by a workflow node for display and reporting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricPair {
    /// Metric name (e.g. `"test_auroc"`, `"rows"`).
    pub key: String,
    /// Formatted metric value.
    pub value: String,
}

impl MetricPair {
    fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
}

/// Execution summary for a single node in a completed workflow run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowNodeResult {
    /// Node identifier matching [`WorkflowNode::id`].
    pub id: String,
    /// Human-readable node label.
    pub label: String,
    /// Stage type executed.
    pub kind: NodeKind,
    /// Final execution status.
    pub status: NodeStatus,
    /// One-line clinical summary of what this node produced.
    pub summary: String,
    /// Key metrics emitted by this node.
    pub metrics: Vec<MetricPair>,
    /// Stage-specific warnings raised during execution.
    pub warnings: Vec<String>,
}

/// Aggregated result of executing all nodes in a [`WorkflowSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowResult {
    /// Workflow name from the specification.
    pub name: String,
    /// Deterministic topological order in which nodes executed.
    pub execution_order: Vec<String>,
    /// Per-node execution results in execution order.
    pub nodes: Vec<WorkflowNodeResult>,
    /// Number of nodes that completed with [`NodeStatus::Succeeded`].
    pub n_succeeded: usize,
    /// Number of nodes that completed with [`NodeStatus::Warning`].
    pub n_warnings: usize,
    /// Aggregated workflow-level and node-level warnings.
    pub warnings: Vec<String>,
    /// Mandatory research-governance notice.
    pub governance_notice: String,
}

/// Complete, reproducible report of a Visual Workflow Studio run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowReport {
    /// Report JSON schema version ([`WORKFLOW_SCHEMA_VERSION`]).
    pub schema_version: u32,
    /// Engine version that produced this report.
    pub engine_version: String,
    /// Deterministic SHA-256 of dataset hash, canonical spec JSON, and engine version.
    pub report_id: String,
    /// SHA-256 of the raw input dataset bytes.
    pub dataset_sha256: String,
    /// Exact workflow specification executed.
    pub spec: WorkflowSpec,
    /// Structured workflow execution results.
    pub result: WorkflowResult,
    /// GlassBox provenance trace for validation, execution, and summarisation.
    pub trace: Trace,
    /// Deterministic SHA-256 of the report with timings zeroed.
    pub results_sha256: String,
}

/// Validate a [`WorkflowSpec`]: unique IDs, valid edge endpoints, cycle detection via
/// deterministic Kahn's topological sort, and clinical ordering rules.
pub fn validate_workflow(spec: &WorkflowSpec) -> WorkflowValidation {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if spec.nodes.is_empty() {
        errors.push("workflow must contain at least one node".into());
        return WorkflowValidation {
            valid: false,
            execution_order: Vec::new(),
            errors,
            warnings,
        };
    }

    // Check unique, non-empty node IDs and map ID -> (index, kind).
    let mut node_index: BTreeMap<String, usize> = BTreeMap::new();
    let mut node_kind: BTreeMap<String, NodeKind> = BTreeMap::new();
    let mut data_sources: Vec<String> = Vec::new();
    for (idx, n) in spec.nodes.iter().enumerate() {
        if n.id.trim().is_empty() {
            errors.push(format!("node at index {idx} has an empty id"));
            continue;
        }
        if node_index.contains_key(&n.id) {
            errors.push(format!("duplicate node id '{}'", n.id));
            continue;
        }
        node_index.insert(n.id.clone(), idx);
        node_kind.insert(n.id.clone(), n.kind);
        if n.kind == NodeKind::DataSource {
            data_sources.push(n.id.clone());
        }
    }

    if data_sources.is_empty() {
        errors.push("workflow must include a DataSource node".into());
    } else if data_sources.len() > 1 {
        warnings.push(format!(
            "workflow defines {} DataSource nodes ({}); all read the same input dataset",
            data_sources.len(),
            data_sources.join(", ")
        ));
    }

    // Build adjacency lists and in-degree counts deterministically.
    let mut outgoing: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut incoming: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
    for id in node_index.keys() {
        outgoing.insert(id.clone(), Vec::new());
        incoming.insert(id.clone(), Vec::new());
        in_degree.insert(id.clone(), 0);
    }

    let mut seen_edges: BTreeSet<(String, String)> = BTreeSet::new();
    for e in &spec.edges {
        let from_ok = node_index.contains_key(&e.from);
        let to_ok = node_index.contains_key(&e.to);
        if !from_ok {
            errors.push(format!("edge references unknown source node '{}'", e.from));
        }
        if !to_ok {
            errors.push(format!("edge references unknown target node '{}'", e.to));
        }
        if !from_ok || !to_ok {
            continue;
        }
        if e.from == e.to {
            errors.push(format!("self-loop on node '{}' is not allowed", e.from));
            continue;
        }
        if !seen_edges.insert((e.from.clone(), e.to.clone())) {
            warnings.push(format!("duplicate edge '{}' -> '{}' ignored", e.from, e.to));
            continue;
        }
        outgoing.get_mut(&e.from).unwrap().push(e.to.clone());
        incoming.get_mut(&e.to).unwrap().push(e.from.clone());
        *in_degree.get_mut(&e.to).unwrap() += 1;
    }

    // Clinical ordering rule 1: DataSource nodes must have no incoming edges.
    for ds_id in &data_sources {
        if in_degree.get(ds_id).copied().unwrap_or(0) > 0 {
            errors.push(format!(
                "DataSource node '{ds_id}' cannot have incoming edges"
            ));
        }
    }

    // Deterministic Kahn's topological sort keyed by declaration order (index, id).
    let mut ready: BTreeSet<(usize, String)> = BTreeSet::new();
    for (id, &deg) in &in_degree {
        if deg == 0 {
            ready.insert((node_index[id], id.clone()));
        }
    }
    let mut rem_degree = in_degree.clone();
    let mut order: Vec<String> = Vec::with_capacity(node_index.len());
    while let Some((_, u)) = ready.pop_first() {
        order.push(u.clone());
        if let Some(nbrs) = outgoing.get(&u) {
            for v in nbrs {
                let d = rem_degree.get_mut(v).unwrap();
                *d -= 1;
                if *d == 0 {
                    ready.insert((node_index[v], v.clone()));
                }
            }
        }
    }

    if order.len() != node_index.len() {
        let blocked: Vec<String> = rem_degree
            .iter()
            .filter(|(_, &d)| d > 0)
            .map(|(id, _)| id.clone())
            .collect();
        errors.push(format!(
            "workflow graph contains a cycle involving or blocked by: {}",
            blocked.join(", ")
        ));
    }

    // Helper: collect all ancestor node IDs for a given node.
    let ancestors_of = |start: &str| -> BTreeSet<String> {
        let mut visited = BTreeSet::new();
        let mut q = VecDeque::new();
        if let Some(parents) = incoming.get(start) {
            for p in parents {
                if visited.insert(p.clone()) {
                    q.push_back(p.clone());
                }
            }
        }
        while let Some(cur) = q.pop_front() {
            if let Some(parents) = incoming.get(&cur) {
                for p in parents {
                    if visited.insert(p.clone()) {
                        q.push_back(p.clone());
                    }
                }
            }
        }
        visited
    };

    // Clinical ordering rule 2: FairnessAudit must have an ancestor TrainEvaluate.
    for (id, &kind) in &node_kind {
        let anc = ancestors_of(id);
        if kind == NodeKind::FairnessAudit {
            let has_train = anc
                .iter()
                .any(|a| node_kind.get(a) == Some(&NodeKind::TrainEvaluate));
            if !has_train {
                errors.push(format!(
                    "FairnessAudit node '{id}' requires an upstream TrainEvaluate node"
                ));
            }
        }
        if matches!(
            kind,
            NodeKind::OmicsQc
                | NodeKind::OmicsNormalise
                | NodeKind::OmicsAssociation
                | NodeKind::OmicsRiskScore
        ) && !anc
            .iter()
            .any(|a| node_kind.get(a) == Some(&NodeKind::OmicsImport))
        {
            errors.push(format!(
                "{} node '{id}' requires an upstream OmicsImport node",
                kind.label()
            ));
        }
        if kind != NodeKind::DataSource && in_degree.get(id).copied().unwrap_or(0) == 0 {
            warnings.push(format!(
                "node '{id}' ({}) has no incoming edges; it will read the root dataset directly",
                kind.label()
            ));
        }
        if matches!(kind, NodeKind::TrainEvaluate | NodeKind::AutoMl) {
            let has_quality = anc
                .iter()
                .any(|a| node_kind.get(a) == Some(&NodeKind::DataQuality));
            if !has_quality {
                warnings.push(format!(
                    "modelling node '{id}' has no upstream DataQuality node; assess data quality before modelling"
                ));
            }
        }
    }

    let valid = errors.is_empty();
    WorkflowValidation {
        valid,
        execution_order: if valid { order } else { Vec::new() },
        errors,
        warnings,
    }
}

// @glassbox:begin validate_workflow_graph
/// Validate a workflow DAG and record a GlassBox step.
fn validate_workflow_graph(spec: &WorkflowSpec) -> Result<(WorkflowValidation, StepRecord)> {
    let validation = validate_workflow(spec);
    let mut step = StepBuilder::begin(
        "workflow_validate",
        "workflow",
        &format!("Validate workflow DAG '{}'", spec.name),
    )
    .purpose("Verify graph acyclicity, valid node connections, and clinical ordering rules before executing any analysis.")
    .method("Checks unique node identifiers, edge endpoint existence, absence of self-loops, deterministic Kahn's topological sort for cycle detection, DataSource root constraint, and TrainEvaluate ancestor requirement for FairnessAudit.")
    .implementation(Implementation::new(
        "rustclinica_engine::workflow::validate_workflow_graph",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "name": spec.name,
        "n_nodes": spec.nodes.len(),
        "n_edges": spec.edges.len(),
    }))
    .input(spec.nodes.len(), spec.edges.len(), "Workflow specification")
    .limitation("Graph validation enforces structural and clinical-ordering invariants; methodological appropriateness of specific model parameters remains the investigator's responsibility.");

    for w in &validation.warnings {
        step.warn(w.clone());
    }
    step.artifacts(serde_json::json!({
        "valid": validation.valid,
        "execution_order": validation.execution_order,
        "errors": validation.errors,
    }));
    step.output(
        validation.execution_order.len(),
        1,
        if validation.valid {
            "Valid acyclic workflow"
        } else {
            "Invalid workflow"
        },
    );

    if !validation.valid {
        return Err(Error::Config(format!(
            "invalid workflow '{}': {}",
            spec.name,
            validation.errors.join("; ")
        )));
    }
    Ok((validation, step.finish()))
}
// @glassbox:end validate_workflow_graph

/// Artifacts carried downstream from an executed workflow node.
struct NodeArtifact {
    derived_csv: Option<String>,
    experiment: Option<Box<ExperimentRecord>>,
    omics: Option<Box<OmicsState>>,
}

/// Omics data flowing along workflow edges.
#[derive(Clone)]
struct OmicsState {
    /// Linked omics and clinical data (after QC when an upstream QC node ran).
    linked: Linked,
    /// Normalised omics (when an upstream normalisation node ran) and its spec.
    normalised: Option<OmicsDataset>,
    normalise: NormaliseSpec,
}

/// The nearest upstream omics state.
fn find_upstream_omics<'a>(
    node_id: &str,
    parents: &BTreeMap<String, Vec<String>>,
    artifacts: &'a BTreeMap<String, NodeArtifact>,
) -> Option<&'a OmicsState> {
    let mut visited = BTreeSet::new();
    let mut q = VecDeque::new();
    if let Some(ps) = parents.get(node_id) {
        for p in ps {
            if visited.insert(p.clone()) {
                q.push_back(p.clone());
            }
        }
    }
    while let Some(cur) = q.pop_front() {
        if let Some(st) = artifacts.get(&cur).and_then(|a| a.omics.as_deref()) {
            return Some(st);
        }
        if let Some(ps) = parents.get(&cur) {
            for p in ps {
                if visited.insert(p.clone()) {
                    q.push_back(p.clone());
                }
            }
        }
    }
    None
}

fn node_params<T: serde::de::DeserializeOwned + Default>(node: &WorkflowNode) -> Result<T> {
    if node.params.is_null() || node.params.as_object().is_some_and(|o| o.is_empty()) {
        return Ok(T::default());
    }
    serde_json::from_value(node.params.clone())
        .map_err(|e| Error::Config(format!("node '{}': invalid parameters: {e}", node.id)))
}

fn omics_result(
    node: &WorkflowNode,
    summary: String,
    metrics: Vec<MetricPair>,
    warnings: Vec<String>,
    state: Option<OmicsState>,
) -> (WorkflowNodeResult, NodeArtifact) {
    (
        WorkflowNodeResult {
            id: node.id.clone(),
            label: node.label.clone(),
            kind: node.kind,
            status: node_status_from_warnings(&warnings),
            summary,
            metrics,
            warnings,
        },
        NodeArtifact {
            derived_csv: None,
            experiment: None,
            omics: state.map(Box::new),
        },
    )
}

/// Find direct parents of each node from the workflow edges.
fn build_parent_map(spec: &WorkflowSpec) -> BTreeMap<String, Vec<String>> {
    let mut parents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for n in &spec.nodes {
        parents.insert(n.id.clone(), Vec::new());
    }
    for e in &spec.edges {
        if let Some(list) = parents.get_mut(&e.to) {
            list.push(e.from.clone());
        }
    }
    parents
}

/// Walk upstream via BFS to find the nearest ancestor carrying a derived CSV dataset.
fn find_upstream_csv<'a>(
    node_id: &str,
    parents: &BTreeMap<String, Vec<String>>,
    artifacts: &'a BTreeMap<String, NodeArtifact>,
) -> Option<&'a str> {
    let mut visited = BTreeSet::new();
    let mut q = VecDeque::new();
    if let Some(ps) = parents.get(node_id) {
        for p in ps {
            if visited.insert(p.clone()) {
                q.push_back(p.clone());
            }
        }
    }
    while let Some(cur) = q.pop_front() {
        if let Some(art) = artifacts.get(&cur) {
            if let Some(csv) = art.derived_csv.as_deref() {
                return Some(csv);
            }
        }
        if let Some(ps) = parents.get(&cur) {
            for p in ps {
                if visited.insert(p.clone()) {
                    q.push_back(p.clone());
                }
            }
        }
    }
    None
}

/// Walk upstream via BFS to find the nearest ancestor `ExperimentRecord`.
fn find_upstream_experiment<'a>(
    node_id: &str,
    parents: &BTreeMap<String, Vec<String>>,
    artifacts: &'a BTreeMap<String, NodeArtifact>,
) -> Option<&'a ExperimentRecord> {
    let mut visited = BTreeSet::new();
    let mut q = VecDeque::new();
    if let Some(ps) = parents.get(node_id) {
        for p in ps {
            if visited.insert(p.clone()) {
                q.push_back(p.clone());
            }
        }
    }
    while let Some(cur) = q.pop_front() {
        if let Some(art) = artifacts.get(&cur) {
            if let Some(rec) = art.experiment.as_deref() {
                return Some(rec);
            }
        }
        if let Some(ps) = parents.get(&cur) {
            for p in ps {
                if visited.insert(p.clone()) {
                    q.push_back(p.clone());
                }
            }
        }
    }
    None
}

fn node_status_from_warnings(warnings: &[String]) -> NodeStatus {
    if warnings.is_empty() {
        NodeStatus::Succeeded
    } else {
        NodeStatus::Warning
    }
}

// @glassbox:begin execute_workflow_nodes
/// Execute every node in validated topological order, passing derived datasets and
/// experiment records along DAG edges.
fn execute_workflow_nodes(
    src: DataSource<'_>,
    dataset_sha256: &str,
    spec: &WorkflowSpec,
    execution_order: &[String],
) -> Result<(Vec<WorkflowNodeResult>, StepRecord)> {
    let nodes_by_id: BTreeMap<&str, &WorkflowNode> =
        spec.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let parents = build_parent_map(spec);
    let mut artifacts: BTreeMap<String, NodeArtifact> = BTreeMap::new();
    let mut results: Vec<WorkflowNodeResult> = Vec::with_capacity(execution_order.len());

    let (raw_root, _) = src.load()?;

    let mut step = StepBuilder::begin(
        "workflow_execute",
        "workflow",
        &format!("Execute {} workflow nodes in topological order", execution_order.len()),
    )
    .purpose("Run each clinical workflow stage through the unified RustClinica engine while propagating derived datasets (such as patient-grouped landmarks) and trained models downstream.")
    .method("Iterates over the validated Kahn topological order, resolving each node's effective DataSource (upstream derived CSV when present, else root input) and upstream ExperimentRecord for fairness auditing.")
    .implementation(Implementation::new(
        "rustclinica_engine::workflow::execute_workflow_nodes",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "execution_order": execution_order,
    }))
    .input(raw_root.n_rows(), raw_root.n_cols(), "Root cohort dataset")
    .limitation("Each node executes sequentially in topological order; node-level warnings are preserved in both per-node results and the workflow summary.");

    for id in execution_order {
        let node = nodes_by_id
            .get(id.as_str())
            .ok_or_else(|| Error::Config(format!("missing node '{id}' during execution")))?;
        let upstream_csv = find_upstream_csv(id, &parents, &artifacts);
        let eff_src = match upstream_csv {
            Some(csv) => DataSource::Csv(csv),
            None => src,
        };

        let (node_res, artifact) = match node.kind {
            NodeKind::DataSource => {
                let (ds, _) = eff_src.load()?;
                let summary = format!(
                    "Loaded {} rows × {} columns (SHA-256 {})",
                    ds.n_rows(),
                    ds.n_cols(),
                    &dataset_sha256[..12]
                );
                let metrics = vec![
                    MetricPair::new("rows", ds.n_rows().to_string()),
                    MetricPair::new("columns", ds.n_cols().to_string()),
                    MetricPair::new("dataset_sha256", dataset_sha256[..12].to_string()),
                ];
                (
                    WorkflowNodeResult {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        kind: node.kind,
                        status: NodeStatus::Succeeded,
                        summary,
                        metrics,
                        warnings: Vec::new(),
                    },
                    NodeArtifact {
                        derived_csv: None,
                        experiment: None,
                        omics: None,
                    },
                )
            }
            NodeKind::DataQuality => {
                let ins = inspect_source(eff_src)?;
                let n_issues = ins.quality.issues.len();
                let n_err = ins
                    .quality
                    .issues
                    .iter()
                    .filter(|i| i.severity == Severity::Error)
                    .count();
                let n_warn = ins
                    .quality
                    .issues
                    .iter()
                    .filter(|i| i.severity == Severity::Warning)
                    .count();
                let mut warnings = Vec::new();
                for issue in &ins.quality.issues {
                    if matches!(issue.severity, Severity::Warning | Severity::Error) {
                        warnings.push(issue.message.clone());
                    }
                }
                let summary = format!(
                    "Quality score {:.1}/100 across {} rows × {} cols ({n_issues} finding(s))",
                    ins.quality.score, ins.quality.rows, ins.quality.columns
                );
                let metrics = vec![
                    MetricPair::new("quality_score", format!("{:.1}", ins.quality.score)),
                    MetricPair::new("rows", ins.quality.rows.to_string()),
                    MetricPair::new("issues", n_issues.to_string()),
                    MetricPair::new("warnings_or_errors", (n_warn + n_err).to_string()),
                ];
                (
                    WorkflowNodeResult {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        kind: node.kind,
                        status: node_status_from_warnings(&warnings),
                        summary,
                        metrics,
                        warnings,
                    },
                    NodeArtifact {
                        derived_csv: None,
                        experiment: None,
                        omics: None,
                    },
                )
            }
            NodeKind::TableOne => {
                let (ds, _) = eff_src.load()?;
                let mut cfg = default_statistics_config(&ds);
                if let Some(group) = node.params.get("group").and_then(|v| v.as_str()) {
                    if let Some(AnalysisSpec::TableOne(t)) = cfg.plan.analyses.first_mut() {
                        t.group = Some(group.to_string());
                    }
                }
                let rep = analyze_source(eff_src, &cfg)?;
                let mut warnings = Vec::new();
                for st in &rep.trace.steps {
                    warnings.extend(st.warnings.clone());
                }
                let (n_vars, group_label) = match rep.results.first().map(|r| &r.output) {
                    Some(AnalysisOutput::TableOne(t)) => (
                        t.rows.len(),
                        t.group.clone().unwrap_or_else(|| "overall".to_string()),
                    ),
                    _ => (0, "overall".to_string()),
                };
                let summary = format!(
                    "Table 1 stratified by '{group_label}': {} rows analysed, {n_vars} baseline variables",
                    rep.rows_analysed
                );
                let metrics = vec![
                    MetricPair::new("rows_analysed", rep.rows_analysed.to_string()),
                    MetricPair::new("variables", n_vars.to_string()),
                    MetricPair::new("group", group_label),
                ];
                (
                    WorkflowNodeResult {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        kind: node.kind,
                        status: node_status_from_warnings(&warnings),
                        summary,
                        metrics,
                        warnings,
                    },
                    NodeArtifact {
                        derived_csv: None,
                        experiment: None,
                        omics: None,
                    },
                )
            }
            NodeKind::Landmarks => {
                let custom_spec: Option<LandmarkSpec> = if node.params.is_object()
                    && !node
                        .params
                        .as_object()
                        .map_or(true, serde_json::Map::is_empty)
                {
                    Some(serde_json::from_value(node.params.clone()).map_err(|e| {
                        Error::Config(format!(
                            "invalid Landmarks parameters on node '{}': {e}",
                            node.id
                        ))
                    })?)
                } else {
                    None
                };
                let (rep, landmark_csv) = build_landmarks_source(eff_src, custom_spec.as_ref())?;
                let mut warnings = Vec::new();
                if !rep.result.audit.passed {
                    warnings
                        .push("Landmark leakage audit FAILED — review observation timing.".into());
                }
                for st in &rep.trace.steps {
                    warnings.extend(st.warnings.clone());
                }
                let total_rows: usize = rep.result.landmarks.iter().map(|l| l.rows).sum();
                let n_landmarks = rep.result.landmarks.len();
                let audit_str = if rep.result.audit.passed {
                    "passed"
                } else {
                    "FAILED"
                };
                let summary = format!(
                    "Built {n_landmarks} landmarks ({total_rows} patient-landmark rows); leakage audit {audit_str}"
                );
                let metrics = vec![
                    MetricPair::new("landmarks", n_landmarks.to_string()),
                    MetricPair::new("rows", total_rows.to_string()),
                    MetricPair::new("group_column", rep.spec.patient.clone()),
                    MetricPair::new("leakage_audit", audit_str.to_string()),
                ];
                (
                    WorkflowNodeResult {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        kind: node.kind,
                        status: node_status_from_warnings(&warnings),
                        summary,
                        metrics,
                        warnings,
                    },
                    NodeArtifact {
                        derived_csv: Some(landmark_csv),
                        experiment: None,
                        omics: None,
                    },
                )
            }
            NodeKind::TrainEvaluate => {
                let (ds, _) = eff_src.load()?;
                let mut cfg = default_config(&ds);
                if let Some(k) = node.params.get("cv_folds").and_then(|v| v.as_u64()) {
                    cfg.cv_folds = k as usize;
                }
                if let Some(seed) = node.params.get("seed").and_then(|v| v.as_u64()) {
                    cfg.seed = seed;
                }
                if let Some(th) = node.params.get("threshold").and_then(|v| v.as_f64()) {
                    cfg.threshold = th;
                }
                if let Some(target) = node.params.get("target").and_then(|v| v.as_str()) {
                    cfg.target = target.to_string();
                    cfg.features.retain(|f| f != target);
                }
                if let Some(pos) = node.params.get("positive_label").and_then(|v| v.as_str()) {
                    cfg.positive_label = pos.to_string();
                }
                if let Some(grp) = node.params.get("group_column").and_then(|v| v.as_str()) {
                    cfg.group_column = Some(grp.to_string());
                    cfg.features.retain(|f| f != grp);
                }
                let rec = run_pipeline_source(eff_src, &cfg)?;
                let mut warnings = Vec::new();
                for st in &rec.trace.steps {
                    warnings.extend(st.warnings.clone());
                }
                let split_label = match &rec.config.group_column {
                    Some(g) => format!("patient-grouped ({g})"),
                    None => "stratified".to_string(),
                };
                let test_auc_str = rec
                    .test_evaluation
                    .auroc
                    .map_or_else(|| "n/a".to_string(), |a| format!("{a:.3}"));
                let cv_auc_str = rec
                    .cross_validation
                    .as_ref()
                    .and_then(|cv| cv.mean_auroc)
                    .map_or_else(|| "n/a".to_string(), |a| format!("{a:.3}"));
                let summary = format!(
                    "Outcome '{}' ({split_label}): test AUROC {test_auc_str}, CV AUROC {cv_auc_str}, Brier {:.4}",
                    rec.config.target, rec.test_evaluation.brier
                );
                let mut metrics = vec![
                    MetricPair::new("target", rec.config.target.clone()),
                    MetricPair::new("split", split_label),
                    MetricPair::new("test_auroc", test_auc_str),
                    MetricPair::new("cv_auroc", cv_auc_str),
                    MetricPair::new("test_brier", format!("{:.4}", rec.test_evaluation.brier)),
                    MetricPair::new("experiment_id", rec.experiment_id[..12].to_string()),
                ];
                if let Some(g) = &rec.config.group_column {
                    metrics.push(MetricPair::new("group_column", g.clone()));
                }
                (
                    WorkflowNodeResult {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        kind: node.kind,
                        status: node_status_from_warnings(&warnings),
                        summary,
                        metrics,
                        warnings,
                    },
                    NodeArtifact {
                        derived_csv: None,
                        experiment: Some(Box::new(rec)),
                        omics: None,
                    },
                )
            }
            NodeKind::AutoMl => {
                let mut spec = suggest_automl_source(eff_src)?.ok_or_else(|| {
                    Error::Config(format!(
                        "AutoMl node '{}' could not detect a binary outcome and predictors",
                        node.id
                    ))
                })?;
                if let Some(p) = node.params.get("preset").and_then(|v| v.as_str()) {
                    let parsed: SearchPreset = serde_json::from_value(serde_json::Value::String(
                        p.to_string(),
                    ))
                    .map_err(|_| {
                        Error::Config(format!("unknown AutoML preset '{p}' on node '{}'", node.id))
                    })?;
                    spec.preset = parsed;
                }
                if let Some(o) = node.params.get("objective").and_then(|v| v.as_str()) {
                    let parsed: AutoMlObjective = serde_json::from_value(
                        serde_json::Value::String(o.to_string()),
                    )
                    .map_err(|_| {
                        Error::Config(format!(
                            "unknown AutoML objective '{o}' on node '{}'",
                            node.id
                        ))
                    })?;
                    spec.objective = parsed;
                }
                if let Some(k) = node.params.get("cv_folds").and_then(|v| v.as_u64()) {
                    spec.cv_folds = k as usize;
                }
                if let Some(seed) = node.params.get("seed").and_then(|v| v.as_u64()) {
                    spec.seed = seed;
                }
                if let Some(nn) = node
                    .params
                    .get("include_neural_net")
                    .and_then(|v| v.as_bool())
                {
                    spec.include_neural_net = nn;
                }
                let rep = analyze_automl_source(eff_src, Some(&spec))?;
                let top = &rep.result.leaderboard[rep.result.recommended_index];
                let warnings = rep.result.warnings.clone();
                let summary = format!(
                    "Evaluated {} candidates ({}); advisory #1: {} (CV AUROC {:.3}, test AUROC {:.3})",
                    rep.result.n_candidates,
                    rep.spec.preset.label(),
                    top.name,
                    top.cv_auroc,
                    top.test_auroc
                );
                let metrics = vec![
                    MetricPair::new("preset", rep.spec.preset.label().to_string()),
                    MetricPair::new("candidates", rep.result.n_candidates.to_string()),
                    MetricPair::new("advisory_top", top.name.clone()),
                    MetricPair::new("cv_auroc", format!("{:.3}", top.cv_auroc)),
                    MetricPair::new("test_auroc", format!("{:.3}", top.test_auroc)),
                    MetricPair::new("objective_score", format!("{:.4}", top.objective_score)),
                ];
                (
                    WorkflowNodeResult {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        kind: node.kind,
                        status: node_status_from_warnings(&warnings),
                        summary,
                        metrics,
                        warnings,
                    },
                    NodeArtifact {
                        derived_csv: None,
                        experiment: None,
                        omics: None,
                    },
                )
            }
            NodeKind::OmicsImport => {
                // Parameters: {"sample": {"participants", "proteins", "null"}} for the synthetic
                // cohort, or {"omics_csv", "format": "olink_long" | "wide", "id_column",
                // "link_by"} with the clinical table from the root (or upstream) data.
                let p = &node.params;
                let mut warnings = vec![];
                let (omics, clinical) = if let Some(sp) = p.get("sample") {
                    let get =
                        |k: &str, d: u64| sp.get(k).and_then(|v| v.as_u64()).unwrap_or(d) as usize;
                    let c = synthetic_cohort(&SyntheticSpec {
                        participants: get("participants", 300),
                        proteins: get("proteins", 200),
                        null: sp.get("null").and_then(|v| v.as_bool()).unwrap_or(false),
                        ..Default::default()
                    });
                    warnings.push("Synthetic omics cohort and its clinical table were used; the root dataset is not linked.".into());
                    (c.omics, c.clinical)
                } else {
                    let csv = p.get("omics_csv").and_then(|v| v.as_str()).ok_or_else(|| {
                        Error::Config(format!(
                            "OmicsImport node '{}' needs \"omics_csv\" or \"sample\" parameters",
                            node.id
                        ))
                    })?;
                    let (od, _) = rustclinica_data::ingest::read_csv(csv, &Default::default())?;
                    let id_col = p
                        .get("id_column")
                        .and_then(|v| v.as_str())
                        .unwrap_or("sample_id");
                    let (o, _) = match p
                        .get("format")
                        .and_then(|v| v.as_str())
                        .unwrap_or("olink_long")
                    {
                        "wide" => import_wide(
                            &od,
                            &WideColumns {
                                sample_id: id_col.into(),
                                features: vec![],
                                plate: od.index_of("plate").ok().map(|_| "plate".into()),
                                participant: None,
                                timepoint: None,
                                metadata: vec![],
                                scale: Scale::Log2,
                            },
                        ),
                        _ => import_olink_long(&od, &OlinkColumns::detect(&od)),
                    }
                    .map_err(Error::Config)?;
                    let (ds, _) = eff_src.load()?;
                    (o, ds)
                };
                let id_col = p
                    .get("id_column")
                    .and_then(|v| v.as_str())
                    .unwrap_or("sample_id");
                let by = match p.get("link_by").and_then(|v| v.as_str()) {
                    Some("participant") => LinkBy::Participant,
                    _ => LinkBy::Sample,
                };
                let (linked, step_rec) =
                    link_clinical(&omics, &clinical, id_col, by, false).map_err(Error::Config)?;
                warnings.extend(step_rec.warnings);
                let summary = format!(
                    "Imported {} samples × {} proteins; {} linked to the clinical table",
                    omics.n_samples(),
                    omics.n_features(),
                    linked.omics.n_samples()
                );
                let metrics = vec![
                    MetricPair::new("samples", omics.n_samples().to_string()),
                    MetricPair::new("proteins", omics.n_features().to_string()),
                    MetricPair::new("linked", linked.omics.n_samples().to_string()),
                    MetricPair::new("unmatched_omics", linked.unmatched_omics.len().to_string()),
                ];
                omics_result(
                    node,
                    summary,
                    metrics,
                    warnings,
                    Some(OmicsState {
                        linked,
                        normalised: None,
                        normalise: NormaliseSpec::default(),
                    }),
                )
            }
            NodeKind::OmicsQc
            | NodeKind::OmicsNormalise
            | NodeKind::OmicsAssociation
            | NodeKind::OmicsRiskScore => {
                let st = find_upstream_omics(id, &parents, &artifacts).ok_or_else(|| {
                    Error::Config(format!(
                        "{} node '{}' requires an upstream OmicsImport node",
                        node.kind.label(),
                        node.id
                    ))
                })?;
                match node.kind {
                    NodeKind::OmicsQc => {
                        let qspec: QcSpec = node_params(node)?;
                        let (qc, rec) = run_qc(&st.linked.omics, &qspec).map_err(Error::Config)?;
                        let linked = Linked {
                            omics: qc.apply(&st.linked.omics),
                            clinical: st.linked.clinical.take_rows(&qc.kept_samples),
                            ..st.linked.clone()
                        };
                        let summary = format!(
                            "Kept {} of {} samples and {} of {} proteins",
                            qc.kept_samples.len(),
                            qc.samples.len(),
                            qc.kept_proteins.len(),
                            qc.proteins.len()
                        );
                        let mut metrics = vec![
                            MetricPair::new("samples_kept", qc.kept_samples.len().to_string()),
                            MetricPair::new("proteins_kept", qc.kept_proteins.len().to_string()),
                        ];
                        for (k, v) in &qc.summary {
                            metrics.push(MetricPair::new(k, v.to_string()));
                        }
                        omics_result(
                            node,
                            summary,
                            metrics,
                            rec.warnings,
                            Some(OmicsState {
                                linked,
                                normalised: None,
                                normalise: st.normalise.clone(),
                            }),
                        )
                    }
                    NodeKind::OmicsNormalise => {
                        let nspec: NormaliseSpec = node_params(node)?;
                        let before = plate_diagnostics(&st.linked.omics);
                        let (o, _, rec) =
                            normalise(&st.linked.omics, &nspec).map_err(Error::Config)?;
                        let after = plate_diagnostics(&o);
                        let summary = format!(
                            "Normalised {} samples × {} proteins; median plate R² {:.3} → {:.3}",
                            o.n_samples(),
                            o.n_features(),
                            before.median_r_squared,
                            after.median_r_squared
                        );
                        let metrics = vec![
                            MetricPair::new(
                                "plate_r2_before",
                                format!("{:.3}", before.median_r_squared),
                            ),
                            MetricPair::new(
                                "plate_r2_after",
                                format!("{:.3}", after.median_r_squared),
                            ),
                        ];
                        omics_result(
                            node,
                            summary,
                            metrics,
                            rec.warnings,
                            Some(OmicsState {
                                linked: st.linked.clone(),
                                normalised: Some(o),
                                normalise: nspec,
                            }),
                        )
                    }
                    NodeKind::OmicsAssociation => {
                        let aspec: AssocSpec = serde_json::from_value(node.params.clone()).map_err(|e| {
                            Error::Config(format!("node '{}': association parameters need at least \"variable\": {e}", node.id))
                        })?;
                        let l = Linked {
                            omics: st
                                .normalised
                                .clone()
                                .unwrap_or_else(|| st.linked.omics.clone()),
                            ..st.linked.clone()
                        };
                        let (r, rec) = associate(&l, &aspec).map_err(Error::Config)?;
                        let summary = format!(
                            "{} proteins tested against {}: {} significant at FDR {}, λ = {:.2}",
                            r.n_tested, aspec.variable, r.n_significant_fdr, aspec.fdr, r.inflation
                        );
                        let metrics = vec![
                            MetricPair::new("tested", r.n_tested.to_string()),
                            MetricPair::new("significant_fdr", r.n_significant_fdr.to_string()),
                            MetricPair::new(
                                "significant_bonferroni",
                                r.n_significant_bonferroni.to_string(),
                            ),
                            MetricPair::new("inflation", format!("{:.3}", r.inflation)),
                        ];
                        omics_result(node, summary, metrics, rec.warnings, None)
                    }
                    _ => {
                        let mut rspec: RiskSpec = serde_json::from_value(node.params.clone())
                            .map_err(|e| {
                                Error::Config(format!(
                                    "node '{}': invalid risk-score parameters: {e}",
                                    node.id
                                ))
                            })?;
                        if node.params.get("normalise").is_none() {
                            rspec.normalise = st.normalise.clone();
                        }
                        let (r, rec) = risk_scores(&st.linked, &rspec).map_err(Error::Config)?;
                        let auc = |k: ModelKind| {
                            r.performance
                                .iter()
                                .find(|p| p.kind == k)
                                .map_or(f64::NAN, |p| p.auroc)
                        };
                        let d = &r.comparisons[0];
                        let summary = format!(
                            "AUROC clinical {:.3}, proteins {:.3}, combined {:.3}; combined − clinical {:+.3} (bootstrap 95% CI {:.3} to {:.3})",
                            auc(ModelKind::Clinical), auc(ModelKind::Proteins), auc(ModelKind::Combined),
                            d.difference, d.bootstrap_ci.0, d.bootstrap_ci.1
                        );
                        let metrics = vec![
                            MetricPair::new(
                                "auroc_clinical",
                                format!("{:.3}", auc(ModelKind::Clinical)),
                            ),
                            MetricPair::new(
                                "auroc_proteins",
                                format!("{:.3}", auc(ModelKind::Proteins)),
                            ),
                            MetricPair::new(
                                "auroc_combined",
                                format!("{:.3}", auc(ModelKind::Combined)),
                            ),
                            MetricPair::new("delta_auroc", format!("{:+.3}", d.difference)),
                        ];
                        omics_result(node, summary, metrics, rec.warnings, None)
                    }
                }
            }
            NodeKind::FairnessAudit => {
                let rec = find_upstream_experiment(id, &parents, &artifacts).ok_or_else(|| {
                    Error::Config(format!(
                        "FairnessAudit node '{}' requires an upstream TrainEvaluate result",
                        node.id
                    ))
                })?;
                let mut warnings = Vec::new();
                let (summary, metrics) = match &rec.fairness {
                    Some(fairness) => {
                        let mut flagged_count = 0usize;
                        let mut max_auroc_gap: Option<f64> = None;
                        let mut columns = Vec::new();
                        for analysis in &fairness.analyses {
                            columns.push(analysis.column.clone());
                            warnings.extend(analysis.warnings.clone());
                            for gap in &analysis.gaps {
                                if gap.flagged {
                                    flagged_count += 1;
                                    warnings.push(format!(
                                        "Subgroup '{}' {} gap {:.3} ({} vs {}) exceeds {:.2}",
                                        analysis.column,
                                        gap.metric,
                                        gap.gap,
                                        gap.lowest_group,
                                        gap.highest_group,
                                        fairness.flag_gap
                                    ));
                                }
                                if gap.metric.eq_ignore_ascii_case("auroc") {
                                    max_auroc_gap = Some(match max_auroc_gap {
                                        Some(cur) => cur.max(gap.gap),
                                        None => gap.gap,
                                    });
                                }
                            }
                        }
                        let gap_str =
                            max_auroc_gap.map_or_else(|| "n/a".to_string(), |g| format!("{g:.3}"));
                        let summary = format!(
                            "Audited {} subgroup column(s) ({}): max AUROC gap {gap_str}, {flagged_count} flagged gap(s)",
                            columns.len(),
                            columns.join(", ")
                        );
                        let metrics = vec![
                            MetricPair::new("subgroups", columns.join(", ")),
                            MetricPair::new("max_auroc_gap", gap_str),
                            MetricPair::new("flagged_gaps", flagged_count.to_string()),
                        ];
                        (summary, metrics)
                    }
                    None => {
                        warnings.push(
                            "No sensitive subgroup columns were configured in the upstream model."
                                .into(),
                        );
                        (
                            "No subgroup columns configured for fairness screening".into(),
                            vec![
                                MetricPair::new("subgroups", "none"),
                                MetricPair::new("flagged_gaps", "0"),
                            ],
                        )
                    }
                };
                (
                    WorkflowNodeResult {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        kind: node.kind,
                        status: node_status_from_warnings(&warnings),
                        summary,
                        metrics,
                        warnings,
                    },
                    NodeArtifact {
                        derived_csv: None,
                        experiment: None,
                        omics: None,
                    },
                )
            }
        };

        for w in &node_res.warnings {
            step.warn(format!("[{}] {w}", node_res.id));
        }
        artifacts.insert(id.clone(), artifact);
        results.push(node_res);
    }

    step.artifacts(serde_json::json!({
        "nodes_executed": results.len(),
        "statuses": results.iter().map(|r| (&r.id, r.status)).collect::<Vec<_>>(),
    }));
    step.output(
        results.len(),
        1,
        &format!("Executed {} workflow node(s)", results.len()),
    );
    Ok((results, step.finish()))
}
// @glassbox:end execute_workflow_nodes

// @glassbox:begin summarize_workflow_run
/// Aggregate per-node outcomes, warnings, and governance notice into a [`WorkflowResult`].
fn summarize_workflow_run(
    spec: &WorkflowSpec,
    validation: &WorkflowValidation,
    nodes: Vec<WorkflowNodeResult>,
) -> (WorkflowResult, StepRecord) {
    let n_succeeded = nodes
        .iter()
        .filter(|n| n.status == NodeStatus::Succeeded)
        .count();
    let n_warnings = nodes
        .iter()
        .filter(|n| n.status == NodeStatus::Warning)
        .count();

    let mut warnings = validation.warnings.clone();
    for n in &nodes {
        for w in &n.warnings {
            warnings.push(format!("[{}] {w}", n.id));
        }
    }

    let mut step = StepBuilder::begin(
        "workflow_summarize",
        "workflow",
        "Summarise workflow execution and attach governance notice",
    )
    .purpose("Consolidate per-node statuses, warnings, and mandatory research-governance framing into an auditable workflow summary.")
    .method("Counts succeeded and warning nodes, aggregates validation and execution warnings in deterministic topological order, and attaches the governance notice.")
    .implementation(Implementation::new(
        "rustclinica_engine::workflow::summarize_workflow_run",
        FILE,
        SOURCE,
    ))
    .parameters(serde_json::json!({
        "workflow_name": spec.name,
        "n_nodes": nodes.len(),
    }))
    .input(nodes.len(), 1, "Executed workflow node results")
    .limitation("A passing workflow run confirms deterministic execution of the configured stages, not clinical readiness or external generalisability.");

    for w in &warnings {
        step.warn(w.clone());
    }
    step.artifacts(serde_json::json!({
        "n_succeeded": n_succeeded,
        "n_warnings": n_warnings,
        "total_warnings": warnings.len(),
        "governance_notice": GOVERNANCE_NOTICE,
    }));
    step.output(
        nodes.len(),
        1,
        &format!("{n_succeeded} succeeded, {n_warnings} with warnings"),
    );

    let result = WorkflowResult {
        name: spec.name.clone(),
        execution_order: validation.execution_order.clone(),
        nodes,
        n_succeeded,
        n_warnings,
        warnings,
        governance_notice: GOVERNANCE_NOTICE.to_string(),
    };
    (result, step.finish())
}
// @glassbox:end summarize_workflow_run

/// Execute a [`WorkflowSpec`] against any supported [`DataSource`] and return a reproducible
/// [`WorkflowReport`] with GlassBox provenance and deterministic hashes.
pub fn run_workflow_source(src: DataSource<'_>, spec: &WorkflowSpec) -> Result<WorkflowReport> {
    let dataset_sha256 = sha256_hex(src.bytes());
    let mut trace = Trace::default();

    let (validation, s1) = validate_workflow_graph(spec)?;
    trace.push(s1);

    let (node_results, s2) =
        execute_workflow_nodes(src, &dataset_sha256, spec, &validation.execution_order)?;
    trace.push(s2);

    let (result, s3) = summarize_workflow_run(spec, &validation, node_results);
    trace.push(s3);

    let spec_json = serde_json::to_string(spec).unwrap_or_default();
    let mut report = WorkflowReport {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("workflow\n{dataset_sha256}\n{spec_json}\n{ENGINE_VERSION}").as_bytes(),
        ),
        dataset_sha256,
        spec: spec.clone(),
        result,
        trace,
        results_sha256: String::new(),
    };
    report.results_sha256 = workflow_hash(&report);
    Ok(report)
}

/// Execute a [`WorkflowSpec`] against CSV text.
pub fn run_workflow_csv(csv: &str, spec: &WorkflowSpec) -> Result<WorkflowReport> {
    run_workflow_source(DataSource::Csv(csv), spec)
}

/// Compute the deterministic results SHA-256 hash of a [`WorkflowReport`] (timings excluded).
pub fn workflow_hash(r: &WorkflowReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

/// Render the per-node execution summary table of a [`WorkflowResult`] in a publication
/// [`TableFormat`].
pub fn render_workflow_summary(r: &WorkflowResult, format: TableFormat) -> String {
    let head: Vec<String> = vec!["Order", "Node", "Kind", "Status", "Key Metrics", "Summary"]
        .into_iter()
        .map(String::from)
        .collect();

    let rows: Vec<(bool, Vec<String>)> = r
        .nodes
        .iter()
        .enumerate()
        .map(|(idx, n)| {
            let metrics_str = n
                .metrics
                .iter()
                .map(|m| format!("{}={}", m.key, m.value))
                .collect::<Vec<_>>()
                .join("; ");
            (
                false,
                vec![
                    (idx + 1).to_string(),
                    format!("{} ({})", n.label, n.id),
                    n.kind.label().to_string(),
                    n.status.label().to_string(),
                    metrics_str,
                    n.summary.clone(),
                ],
            )
        })
        .collect();

    let notes = vec![
        format!("Execution order: {}.", r.execution_order.join(" -> ")),
        r.governance_notice.clone(),
    ];
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("Visual Workflow Studio summary — {}", r.name),
        format,
    )
}

/// Render a [`WorkflowReport`] as a Markdown report with provenance header, execution table,
/// and governance notice.
pub fn workflow_report_markdown(r: &WorkflowReport) -> String {
    let mut out = format!(
        "# Visual Workflow Studio report: {}\n\n\
         - Report: `{}`\n\
         - Dataset SHA-256: `{}`\n\
         - Results SHA-256: `{}`\n\
         - Engine: RustClinica {}\n\
         - Nodes: {} ({} succeeded, {} with warnings)\n\
         - Execution order: `{}`\n\n\
         > **Governance notice:** {}\n\n\
         ## Execution summary\n\n{}",
        r.result.name,
        r.report_id,
        r.dataset_sha256,
        r.results_sha256,
        r.engine_version,
        r.result.nodes.len(),
        r.result.n_succeeded,
        r.result.n_warnings,
        r.result.execution_order.join(" -> "),
        r.result.governance_notice,
        render_workflow_summary(&r.result, TableFormat::Markdown),
    );
    if !r.result.warnings.is_empty() {
        out.push_str("\n## Warnings\n\n");
        for w in &r.result.warnings {
            out.push_str(&format!("- {w}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{generate, generate_inpatient};

    #[test]
    fn cycle_detection_fails_validation_cleanly() {
        let cyclic = WorkflowSpec {
            name: "Cyclic test".into(),
            description: String::new(),
            nodes: vec![
                WorkflowNode {
                    id: "data".into(),
                    label: "Data".into(),
                    kind: NodeKind::DataSource,
                    x: 0.0,
                    y: 0.0,
                    params: serde_json::json!({}),
                },
                WorkflowNode {
                    id: "a".into(),
                    label: "Quality".into(),
                    kind: NodeKind::DataQuality,
                    x: 100.0,
                    y: 0.0,
                    params: serde_json::json!({}),
                },
                WorkflowNode {
                    id: "b".into(),
                    label: "Table 1".into(),
                    kind: NodeKind::TableOne,
                    x: 200.0,
                    y: 0.0,
                    params: serde_json::json!({}),
                },
            ],
            edges: vec![
                WorkflowEdge {
                    from: "data".into(),
                    to: "a".into(),
                    label: None,
                },
                WorkflowEdge {
                    from: "a".into(),
                    to: "b".into(),
                    label: None,
                },
                WorkflowEdge {
                    from: "b".into(),
                    to: "a".into(),
                    label: None,
                },
            ],
        };
        let v = validate_workflow(&cyclic);
        assert!(!v.valid);
        assert!(v.execution_order.is_empty());
        assert!(
            v.errors.iter().any(|e| e.contains("cycle")),
            "expected cycle error, got {:?}",
            v.errors
        );

        let err = run_workflow_csv(&generate(), &cyclic).unwrap_err();
        assert!(err.to_string().contains("cycle"));
    }

    #[test]
    fn clinical_prediction_preset_is_deterministic_and_glassbox_verified() {
        let csv = generate();
        let spec = WorkflowSpec::preset("clinical_prediction").unwrap();
        let v = validate_workflow(&spec);
        assert!(v.valid, "errors: {:?}", v.errors);
        assert_eq!(v.execution_order.len(), 5);

        let a = run_workflow_csv(&csv, &spec).unwrap();
        let b = run_workflow_csv(&csv, &spec).unwrap();
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.result.nodes.len(), 5);
        assert!(a
            .result
            .governance_notice
            .contains("Research workflow output"));

        // Verify all 3 GlassBox workflow steps have extracted source code.
        let wf_steps: Vec<&StepRecord> = a
            .trace
            .steps
            .iter()
            .filter(|s| s.stage == "workflow")
            .collect();
        assert_eq!(wf_steps.len(), 3);
        for st in wf_steps {
            assert!(!st.implementation.is_empty());
            for imp in &st.implementation {
                assert!(
                    !imp.source.is_empty() && !imp.source.contains("marker not found"),
                    "missing @glassbox excerpt for {}: {}",
                    imp.function,
                    imp.source
                );
            }
        }

        let md = workflow_report_markdown(&a);
        assert!(md.contains("# Visual Workflow Studio report"));
        assert!(md.contains("Governance notice"));
        let csv_tbl = render_workflow_summary(&a.result, TableFormat::Csv);
        assert!(csv_tbl.contains("Order,Node,Kind,Status"));
    }

    #[test]
    fn governed_automl_preset_runs_cleanly() {
        let csv = generate();
        let spec = WorkflowSpec::preset("governed_automl").unwrap();
        let rep = run_workflow_csv(&csv, &spec).unwrap();
        assert_eq!(rep.result.nodes.len(), 3);
        let automl_node = rep
            .result
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::AutoMl)
            .expect("AutoMl node");
        assert!(automl_node.metrics.iter().any(|m| m.key == "advisory_top"));
        assert!(automl_node
            .metrics
            .iter()
            .any(|m| m.key == "candidates" && m.value == "6"));
    }

    #[test]
    fn longitudinal_landmark_preset_uses_patient_grouped_cv() {
        let csv = generate_inpatient();
        let spec = WorkflowSpec::preset("longitudinal_landmark").unwrap();
        let rep = run_workflow_csv(&csv, &spec).unwrap();
        assert_eq!(rep.result.nodes.len(), 4);

        let lm_node = rep
            .result
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Landmarks)
            .expect("Landmarks node");
        assert!(lm_node
            .metrics
            .iter()
            .any(|m| m.key == "leakage_audit" && m.value == "passed"));

        let train_node = rep
            .result
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::TrainEvaluate)
            .expect("TrainEvaluate node");
        assert!(
            train_node
                .metrics
                .iter()
                .any(|m| m.key == "group_column" && m.value == "patient_id"),
            "expected patient_id group_column after Landmarks, got {:?}",
            train_node.metrics
        );
        assert!(train_node
            .metrics
            .iter()
            .any(|m| m.key == "split" && m.value.contains("patient-grouped")));
    }

    #[test]
    fn omics_biomarker_preset_runs_and_requires_an_import() {
        let (_, clinical) = crate::omics::omics_sample_dataset(40, 5, false);
        let spec = WorkflowSpec::preset("omics_biomarker").unwrap();
        let rep = run_workflow_csv(&clinical, &spec).unwrap();
        assert_eq!(rep.result.nodes.len(), 6);
        let risk = rep
            .result
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::OmicsRiskScore)
            .expect("risk node");
        assert!(risk.metrics.iter().any(|m| m.key == "auroc_combined"));
        let assoc = rep
            .result
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::OmicsAssociation)
            .unwrap();
        assert!(assoc
            .metrics
            .iter()
            .any(|m| m.key == "tested" && m.value != "0"));
        // An omics node without an upstream import is rejected.
        let mut bad = spec.clone();
        bad.edges.retain(|e| e.to != "qc");
        bad.edges.push(WorkflowEdge {
            from: "data".into(),
            to: "qc".into(),
            label: None,
        });
        let v = validate_workflow(&bad);
        assert!(!v.valid);
        assert!(v.errors.iter().any(|e| e.contains("OmicsImport")));
    }
}
