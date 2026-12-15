//! # rustclinica-store
//!
//! A persisted experiment store: saves complete [`ExperimentRecord`]s to a
//! directory so experiments outlive a session and can be listed, reloaded,
//! verified and compared from the CLI and the REST API.
//!
//! ## Layout
//!
//! ```text
//! <root>/
//!   <experiment_id>.record.json    the full record, exactly as the engine produced it
//!   <experiment_id>.summary.json   a small summary used for listing
//! ```
//!
//! Plain JSON files keep records readable and diffable without RustClinica and
//! need no database server or C library. Every write goes to a temporary file
//! that is then renamed, so a crash never leaves a half-written record behind;
//! the summary is written last, so a record is listed only once it is complete.
//!
//! ## Integrity
//!
//! An experiment's id is a hash of its dataset, configuration and engine
//! version, and its `results_sha256` is a hash of every deterministic result.
//! [`Store::save`] refuses a record whose results hash does not match its
//! contents, and [`Store::load`] checks it again, so a record edited on disk is
//! reported as tampered rather than silently trusted.
//!
//! The store is for one writer at a time (one CLI process or one API server).
//! It holds no credentials and applies no access control: protect the
//! directory with file-system permissions, and keep identifiable data out of it
//! unless your governance process allows it.

pub mod compare;
pub mod registry;

pub use compare::{compare, ConfigDifference, ExperimentComparison, MetricComparison};
pub use registry::{
    create_model_card, promote_model_card, GovernanceApproval, ModelCard, ModelRegistry,
    ModelStage, RegistryEvent, DEFAULT_REGISTRY_DIR,
};

use rustclinica_engine::pipeline::results_hash;
use rustclinica_engine::signing::RecordSignature;
use rustclinica_engine::ExperimentRecord;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Environment variable naming the store directory.
pub const STORE_ENV: &str = "RUSTCLINICA_STORE";
/// Directory used when [`STORE_ENV`] is not set (relative to the working directory).
pub const DEFAULT_DIR: &str = ".rustclinica/experiments";
/// The shortest id prefix accepted by [`Store::resolve`].
pub const MIN_PREFIX: usize = 6;

/// Errors from the experiment store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("store I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{0}")]
    Invalid(String),
    #[error("no saved experiment matches '{0}'")]
    NotFound(String),
    #[error("'{prefix}' matches {count} saved experiments; give more characters")]
    Ambiguous { prefix: String, count: usize },
    #[error(
        "experiment {id} failed its integrity check: stored results hash {stored}, \
         recomputed {recomputed}. The record was changed after it was produced."
    )]
    Tampered {
        id: String,
        stored: String,
        recomputed: String,
    },
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// What `list` shows for each saved experiment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentSummary {
    pub experiment_id: String,
    pub results_sha256: String,
    pub dataset_sha256: String,
    /// A label for the dataset (for example its file name), supplied when saving.
    pub dataset_name: Option<String>,
    /// Seconds since the Unix epoch (UTC) when the record was first saved.
    pub saved_at_unix: u64,
    pub engine_version: String,
    /// `logistic_regression` or `decision_tree`.
    pub model: String,
    pub target: String,
    pub n_features: usize,
    pub test_n: usize,
    pub test_auroc: Option<f64>,
    pub test_brier: f64,
    pub cv_mean_auroc: Option<f64>,
}

impl ExperimentSummary {
    fn of(r: &ExperimentRecord, dataset_name: Option<String>, saved_at_unix: u64) -> Self {
        let model = serde_json::to_value(&r.config.model)
            .ok()
            .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(String::from))
            .unwrap_or_else(|| "unknown".into());
        ExperimentSummary {
            experiment_id: r.experiment_id.clone(),
            results_sha256: r.results_sha256.clone(),
            dataset_sha256: r.dataset_sha256.clone(),
            dataset_name,
            saved_at_unix,
            engine_version: r.engine_version.clone(),
            model,
            target: r.config.target.clone(),
            n_features: r.config.features.len(),
            test_n: r.test_evaluation.n,
            test_auroc: r.test_evaluation.auroc,
            test_brier: r.test_evaluation.brier,
            cv_mean_auroc: r.cross_validation.as_ref().and_then(|c| c.mean_auroc),
        }
    }
}

/// Outcome of [`Store::save`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveOutcome {
    pub summary: ExperimentSummary,
    /// False when an identical record (same id and results hash) was already saved.
    pub created: bool,
}

/// A directory of saved experiment records.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> StoreError + '_ {
    move |source| StoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// An experiment id is a lowercase SHA-256 hex digest. Checking this also stops
/// an id from being used as a path (no separators or `..` can pass).
fn is_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_id(id: &str) -> Result<()> {
    if id.len() == 64 && is_hex(id) {
        Ok(())
    } else {
        Err(StoreError::Invalid(format!(
            "'{id}' is not an experiment id (64 lowercase hex characters)"
        )))
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Store {
    /// Open (creating if needed) a store rooted at `root`.
    pub fn open(root: impl Into<PathBuf>) -> Result<Store> {
        let root = root.into();
        std::fs::create_dir_all(&root).map_err(io(&root))?;
        Ok(Store { root })
    }

    /// Open the store named by `RUSTCLINICA_STORE`, or [`DEFAULT_DIR`].
    pub fn open_default() -> Result<Store> {
        Store::open(
            std::env::var_os(STORE_ENV).map_or_else(|| PathBuf::from(DEFAULT_DIR), PathBuf::from),
        )
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn record_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.record.json"))
    }

    fn signatures_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.signatures.json"))
    }

    fn summary_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.summary.json"))
    }

    fn write_atomic(&self, path: &Path, contents: &[u8]) -> Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, contents).map_err(io(&tmp))?;
        std::fs::rename(&tmp, path).map_err(io(path))
    }

    fn read_summary(&self, id: &str) -> Result<Option<ExperimentSummary>> {
        let path = self.summary_path(id);
        match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|e| StoreError::Invalid(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(&path)(e)),
        }
    }

    /// Save a record. Saving the same experiment again is a no-op that keeps the
    /// original save time; a record whose results hash does not match its
    /// contents, or that conflicts with a saved record of the same id, is refused.
    pub fn save(
        &self,
        record: &ExperimentRecord,
        dataset_name: Option<&str>,
    ) -> Result<SaveOutcome> {
        validate_id(&record.experiment_id)?;
        let recomputed = results_hash(record);
        if recomputed != record.results_sha256 {
            return Err(StoreError::Tampered {
                id: record.experiment_id.clone(),
                stored: record.results_sha256.clone(),
                recomputed,
            });
        }
        let id = &record.experiment_id;
        if let Some(existing) = self.read_summary(id)? {
            if existing.results_sha256 == record.results_sha256 {
                return Ok(SaveOutcome {
                    summary: existing,
                    created: false,
                });
            }
            return Err(StoreError::Invalid(format!(
                "experiment {id} is already saved with different results ({} vs {}); \
                 the same data, configuration and engine version should reproduce exactly",
                &existing.results_sha256[..12],
                &record.results_sha256[..12]
            )));
        }
        let summary = ExperimentSummary::of(record, dataset_name.map(String::from), now_unix());
        let rec = serde_json::to_vec(record).map_err(|e| StoreError::Invalid(e.to_string()))?;
        self.write_atomic(&self.record_path(id), &rec)?;
        let sum =
            serde_json::to_vec_pretty(&summary).map_err(|e| StoreError::Invalid(e.to_string()))?;
        self.write_atomic(&self.summary_path(id), &sum)?;
        Ok(SaveOutcome {
            summary,
            created: true,
        })
    }

    /// Summaries of every saved experiment, newest first (ties by id).
    pub fn list(&self) -> Result<Vec<ExperimentSummary>> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&self.root).map_err(io(&self.root))? {
            let entry = entry.map_err(io(&self.root))?;
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".summary.json")) else {
                continue;
            };
            if validate_id(id).is_err() {
                continue;
            }
            if let Some(s) = self.read_summary(id)? {
                out.push(s);
            }
        }
        out.sort_by(|a, b| {
            b.saved_at_unix
                .cmp(&a.saved_at_unix)
                .then_with(|| a.experiment_id.cmp(&b.experiment_id))
        });
        Ok(out)
    }

    /// Expand a full id or a unique prefix (at least [`MIN_PREFIX`] characters).
    pub fn resolve(&self, id_or_prefix: &str) -> Result<String> {
        let p = id_or_prefix.trim().to_ascii_lowercase();
        if p.len() < MIN_PREFIX || p.len() > 64 || !is_hex(&p) {
            return Err(StoreError::Invalid(format!(
                "'{id_or_prefix}' is not an experiment id or a prefix of at least {MIN_PREFIX} hex characters"
            )));
        }
        let matches: Vec<String> = self
            .list()?
            .into_iter()
            .map(|s| s.experiment_id)
            .filter(|id| id.starts_with(&p))
            .collect();
        match matches.len() {
            0 => Err(StoreError::NotFound(id_or_prefix.to_string())),
            1 => Ok(matches.into_iter().next().unwrap_or_default()),
            count => Err(StoreError::Ambiguous { prefix: p, count }),
        }
    }

    /// The summary of one saved experiment.
    pub fn summary(&self, id_or_prefix: &str) -> Result<ExperimentSummary> {
        let id = self.resolve(id_or_prefix)?;
        self.read_summary(&id)?.ok_or(StoreError::NotFound(id))
    }

    /// Load a saved record and verify its results hash.
    pub fn load(&self, id_or_prefix: &str) -> Result<ExperimentRecord> {
        let id = self.resolve(id_or_prefix)?;
        let path = self.record_path(&id);
        let bytes = std::fs::read(&path).map_err(io(&path))?;
        let record: ExperimentRecord = serde_json::from_slice(&bytes)
            .map_err(|e| StoreError::Invalid(format!("{}: {e}", path.display())))?;
        let recomputed = results_hash(&record);
        if record.experiment_id != id || recomputed != record.results_sha256 {
            return Err(StoreError::Tampered {
                id,
                stored: record.results_sha256,
                recomputed,
            });
        }
        Ok(record)
    }

    /// Delete a saved experiment. Returns the id that was removed.
    pub fn delete(&self, id_or_prefix: &str) -> Result<String> {
        let id = self.resolve(id_or_prefix)?;
        // Summary first, so an interrupted delete never lists a missing record.
        for path in [
            self.summary_path(&id),
            self.record_path(&id),
            self.signatures_path(&id),
        ] {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io(&path)(e)),
            }
        }
        Ok(id)
    }

    /// Signatures kept for a saved experiment (possibly none), oldest first.
    /// Each is checked on its own (valid for its key and for this record);
    /// whether its key is trusted is for the caller to decide.
    pub fn signatures(&self, id_or_prefix: &str) -> Result<Vec<RecordSignature>> {
        let id = self.resolve(id_or_prefix)?;
        let path = self.signatures_path(&id);
        let sigs: Vec<RecordSignature> = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b)
                .map_err(|e| StoreError::Invalid(format!("{}: {e}", path.display())))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(io(&path)(e)),
        };
        for s in &sigs {
            if s.statement.experiment_id != id {
                return Err(StoreError::Invalid(format!(
                    "{}: holds a signature for experiment {}",
                    path.display(),
                    s.statement.experiment_id
                )));
            }
        }
        Ok(sigs)
    }

    /// Attach a signature to a saved experiment. The signature must verify and
    /// name the saved record exactly; a second signature from the same key
    /// replaces the first. Returns whether the stored set changed.
    pub fn add_signature(&self, sig: &RecordSignature) -> Result<bool> {
        let record = self.load(&sig.statement.experiment_id)?;
        let check = rustclinica_engine::verify_record(&record, sig, &[]);
        if !check.valid {
            return Err(StoreError::Invalid(format!(
                "signature not stored: {}",
                check.problems.join("; ")
            )));
        }
        let id = record.experiment_id;
        let mut sigs = self.signatures(&id)?;
        if sigs.iter().any(|s| s == sig) {
            return Ok(false);
        }
        sigs.retain(|s| s.key_id != sig.key_id);
        sigs.push(sig.clone());
        let bytes =
            serde_json::to_vec_pretty(&sigs).map_err(|e| StoreError::Invalid(e.to_string()))?;
        self.write_atomic(&self.signatures_path(&id), &bytes)?;
        Ok(true)
    }
}
