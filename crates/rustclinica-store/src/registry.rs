//! Governed clinical model registry (ADR 0022): immutable model cards,
//! explicit lifecycle transitions, mandatory human governance approval for
//! `approved` and `deployed` stages, and an append-only audit trail.
//!
//! Stateless helpers ([`create_model_card`] and [`promote_model_card`]) are
//! pure Rust and compile to `wasm32-unknown-unknown` for browser governance
//! workflows, while [`ModelRegistry`] persists model cards as atomic JSON files
//! on disk for CLI and server deployments.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Lifecycle stage of a registered clinical prediction model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelStage {
    /// Newly registered model card awaiting external or internal validation review.
    Draft,
    /// Model has completed validation review and is eligible for governance approval.
    Validated,
    /// Model has received explicit human clinical governance approval.
    Approved,
    /// Model is approved and marked for clinical deployment monitoring.
    Deployed,
    /// Model has been retired from active use.
    Retired,
}

impl ModelStage {
    /// Lowercase snake-case label for display and audit entries.
    pub fn as_str(&self) -> &'static str {
        match self {
            ModelStage::Draft => "draft",
            ModelStage::Validated => "validated",
            ModelStage::Approved => "approved",
            ModelStage::Deployed => "deployed",
            ModelStage::Retired => "retired",
        }
    }
}

impl fmt::Display for ModelStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ModelStage {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "draft" => Ok(ModelStage::Draft),
            "validated" => Ok(ModelStage::Validated),
            "approved" => Ok(ModelStage::Approved),
            "deployed" => Ok(ModelStage::Deployed),
            "retired" => Ok(ModelStage::Retired),
            other => Err(format!(
                "unknown model stage '{other}': expected draft, validated, approved, deployed, or retired"
            )),
        }
    }
}

/// Human governance sign-off required before a model can enter [`ModelStage::Approved`]
/// or [`ModelStage::Deployed`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceApproval {
    /// Full name or institutional identifier of the human approver.
    pub approver: String,
    /// Clinical or governance role (e.g. `"Clinical Safety Officer"`, `"IRB Chair"`).
    pub role: String,
    /// Explicit governance decision (e.g. `"approved"`, `"conditional_approval"`).
    pub decision: String,
    /// Written clinical and statistical rationale supporting the decision.
    pub rationale: String,
    /// RFC 3339 UTC timestamp when the approval was recorded.
    pub recorded_at: String,
    /// Optional detached cryptographic signature hex digest for the approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature_hex: Option<String>,
}

/// One append-only audit trail entry recording a lifecycle event on a [`ModelCard`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryEvent {
    /// RFC 3339 UTC timestamp of the event.
    pub timestamp: String,
    /// Short action identifier (e.g. `"registered"`, `"promoted"`).
    pub action: String,
    /// Previous lifecycle stage (`None` for initial registration).
    pub from_stage: Option<ModelStage>,
    /// New lifecycle stage after this event.
    pub to_stage: ModelStage,
    /// Human actor or service principal performing the action.
    pub actor: String,
    /// Free-text governance note or rationale summary.
    pub note: String,
}

/// Governed model card linking a trained experiment record to its clinical
/// intended use, headline test performance, approvals, and audit trail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelCard {
    /// Deterministic registry identifier (safe for filenames and URLs).
    pub model_id: String,
    /// Human-readable model name.
    pub name: String,
    /// Positive integer version number (`>= 1`).
    pub version: u32,
    /// Current lifecycle stage.
    pub stage: ModelStage,
    /// Experiment ID (`ExperimentRecord::experiment_id`) that produced this model.
    pub experiment_id: String,
    /// Results integrity hash (`ExperimentRecord::results_sha256`).
    pub results_sha256: String,
    /// Model family description (e.g. `"logistic_regression"`, `"random_forest"`).
    pub model_family: String,
    /// Explicit intended clinical use and population scope.
    pub intended_use: String,
    /// Held-out test AUROC from the development experiment.
    pub test_auroc: f64,
    /// Held-out test Brier score from the development experiment.
    pub test_brier: f64,
    /// Recorded human governance approvals.
    pub approvals: Vec<GovernanceApproval>,
    /// Chronological append-only audit trail of lifecycle transitions.
    pub audit_trail: Vec<RegistryEvent>,
}

fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "model".to_string()
    } else {
        trimmed
    }
}

fn validate_model_id(id: &str) -> std::result::Result<(), String> {
    if id.is_empty()
        || id.contains("..")
        || id.contains('/')
        || id.contains('\\')
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!(
            "invalid model_id '{id}': only ASCII letters, digits, '-', and '_' are allowed"
        ));
    }
    Ok(())
}

/// Create a new [`ModelCard`] in [`ModelStage::Draft`] with an initial registration
/// audit event. Pure Rust and compatible with `wasm32-unknown-unknown`.
#[allow(clippy::too_many_arguments)]
pub fn create_model_card(
    name: &str,
    version: u32,
    experiment_id: &str,
    results_sha256: &str,
    model_family: &str,
    intended_use: &str,
    test_auroc: f64,
    test_brier: f64,
    actor: &str,
    timestamp: &str,
) -> std::result::Result<ModelCard, String> {
    if name.trim().is_empty() {
        return Err("model name must not be empty".to_string());
    }
    if version == 0 {
        return Err("model version must be >= 1".to_string());
    }
    if experiment_id.trim().is_empty() {
        return Err("experiment_id must not be empty".to_string());
    }
    if results_sha256.trim().is_empty() {
        return Err("results_sha256 must not be empty".to_string());
    }
    if intended_use.trim().is_empty() {
        return Err("intended_use must not be empty".to_string());
    }
    if actor.trim().is_empty() {
        return Err("actor must not be empty".to_string());
    }

    let slug = slugify(name);
    let short_exp: String = experiment_id
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    let model_id = if short_exp.is_empty() {
        format!("{slug}-v{version}")
    } else {
        format!("{slug}-v{version}-{short_exp}")
    };

    let event = RegistryEvent {
        timestamp: timestamp.trim().to_string(),
        action: "registered".to_string(),
        from_stage: None,
        to_stage: ModelStage::Draft,
        actor: actor.trim().to_string(),
        note: format!(
            "Registered model '{}' v{} from experiment {}",
            name.trim(),
            version,
            experiment_id.trim()
        ),
    };

    Ok(ModelCard {
        model_id,
        name: name.trim().to_string(),
        version,
        stage: ModelStage::Draft,
        experiment_id: experiment_id.trim().to_string(),
        results_sha256: results_sha256.trim().to_string(),
        model_family: model_family.trim().to_string(),
        intended_use: intended_use.trim().to_string(),
        test_auroc,
        test_brier,
        approvals: Vec::new(),
        audit_trail: vec![event],
    })
}

fn is_valid_transition(from: ModelStage, to: ModelStage) -> bool {
    matches!(
        (from, to),
        (ModelStage::Draft, ModelStage::Validated)
            | (ModelStage::Draft, ModelStage::Retired)
            | (ModelStage::Validated, ModelStage::Approved)
            | (ModelStage::Validated, ModelStage::Retired)
            | (ModelStage::Approved, ModelStage::Deployed)
            | (ModelStage::Approved, ModelStage::Retired)
            | (ModelStage::Deployed, ModelStage::Retired)
    )
}

const APPROVAL_REQUIRED_ERR: &str =
    "Governance approval (approver, role, and rationale) is required to promote a model to approved or deployed";

/// Promote a [`ModelCard`] to `target` stage, enforcing lifecycle transitions
/// and mandatory human governance approval for [`ModelStage::Approved`] and
/// [`ModelStage::Deployed`]. Pure Rust and compatible with `wasm32-unknown-unknown`.
pub fn promote_model_card(
    card: &ModelCard,
    target: ModelStage,
    approval: Option<GovernanceApproval>,
    actor: &str,
    timestamp: &str,
) -> std::result::Result<ModelCard, String> {
    if actor.trim().is_empty() {
        return Err("actor must not be empty".to_string());
    }
    if card.stage == target {
        return Err(format!(
            "model '{}' is already in stage '{}'",
            card.model_id, target
        ));
    }
    if !is_valid_transition(card.stage, target) {
        return Err(format!(
            "invalid stage transition from '{}' to '{}' for model '{}'",
            card.stage, target, card.model_id
        ));
    }

    let requires_approval = matches!(target, ModelStage::Approved | ModelStage::Deployed);
    if requires_approval {
        match &approval {
            Some(a)
                if !a.approver.trim().is_empty()
                    && !a.role.trim().is_empty()
                    && !a.rationale.trim().is_empty() => {}
            _ => return Err(APPROVAL_REQUIRED_ERR.to_string()),
        }
    }

    let mut next = card.clone();
    let from_stage = next.stage;
    next.stage = target;

    let note = if let Some(mut app) = approval {
        if app.recorded_at.trim().is_empty() {
            app.recorded_at = timestamp.trim().to_string();
        }
        if app.decision.trim().is_empty() {
            app.decision = "approved".to_string();
        }
        let summary = format!(
            "Promoted {} -> {} with governance approval by {} ({}): {}",
            from_stage,
            target,
            app.approver.trim(),
            app.role.trim(),
            app.rationale.trim()
        );
        next.approvals.push(app);
        summary
    } else {
        format!("Promoted {} -> {}", from_stage, target)
    };

    next.audit_trail.push(RegistryEvent {
        timestamp: timestamp.trim().to_string(),
        action: if target == ModelStage::Retired {
            "retired".to_string()
        } else {
            "promoted".to_string()
        },
        from_stage: Some(from_stage),
        to_stage: target,
        actor: actor.trim().to_string(),
        note,
    });

    Ok(next)
}

/// Default directory for the file-backed [`ModelRegistry`].
pub const DEFAULT_REGISTRY_DIR: &str = ".rustclinica/registry";

/// File-backed model registry storing each [`ModelCard`] as `<model_id>.card.json`.
#[derive(Debug, Clone)]
pub struct ModelRegistry {
    dir: PathBuf,
}

impl ModelRegistry {
    /// Open (creating if needed) a file-backed model registry at `dir`.
    pub fn open(dir: impl Into<PathBuf>) -> std::result::Result<Self, String> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("cannot create registry directory {}: {e}", dir.display()))?;
        Ok(Self { dir })
    }

    /// Directory path of this registry.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn card_path(&self, model_id: &str) -> PathBuf {
        self.dir.join(format!("{model_id}.card.json"))
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> std::result::Result<(), String> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path)
            .map_err(|e| format!("cannot rename {} to {}: {e}", tmp.display(), path.display()))
    }

    /// Register a new [`ModelCard`] on disk. Refuses to overwrite an existing model ID.
    pub fn register(&self, card: &ModelCard) -> std::result::Result<ModelCard, String> {
        validate_model_id(&card.model_id)?;
        let path = self.card_path(&card.model_id);
        if path.exists() {
            return Err(format!(
                "model '{}' is already registered in {}",
                card.model_id,
                self.dir.display()
            ));
        }
        let bytes = serde_json::to_vec_pretty(card)
            .map_err(|e| format!("failed to serialize model card: {e}"))?;
        self.write_atomic(&path, &bytes)?;
        Ok(card.clone())
    }

    /// List all registered model cards, sorted by `model_id`.
    pub fn list(&self) -> std::result::Result<Vec<ModelCard>, String> {
        let mut cards = Vec::new();
        let entries = std::fs::read_dir(&self.dir)
            .map_err(|e| format!("cannot read registry directory {}: {e}", self.dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("cannot read registry entry: {e}"))?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.ends_with(".card.json") {
                continue;
            }
            let bytes =
                std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            let card: ModelCard = serde_json::from_slice(&bytes)
                .map_err(|e| format!("invalid model card {}: {e}", path.display()))?;
            cards.push(card);
        }
        cards.sort_by(|a, b| a.model_id.cmp(&b.model_id));
        Ok(cards)
    }

    /// Load a single [`ModelCard`] by `model_id`.
    pub fn get(&self, model_id: &str) -> std::result::Result<ModelCard, String> {
        validate_model_id(model_id)?;
        let path = self.card_path(model_id);
        let bytes = std::fs::read(&path).map_err(|e| {
            format!(
                "model '{model_id}' not found in {}: {e}",
                self.dir.display()
            )
        })?;
        serde_json::from_slice(&bytes)
            .map_err(|e| format!("invalid model card {}: {e}", path.display()))
    }

    /// Promote a persisted [`ModelCard`] to `target`, persisting the updated card atomically.
    pub fn promote(
        &self,
        model_id: &str,
        target: ModelStage,
        approval: Option<GovernanceApproval>,
        actor: &str,
        timestamp: &str,
    ) -> std::result::Result<ModelCard, String> {
        let current = self.get(model_id)?;
        let updated = promote_model_card(&current, target, approval, actor, timestamp)?;
        let bytes = serde_json::to_vec_pretty(&updated)
            .map_err(|e| format!("failed to serialize model card: {e}"))?;
        self.write_atomic(&self.card_path(model_id), &bytes)?;
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_card() -> ModelCard {
        create_model_card(
            "Sepsis Deterioration Risk",
            1,
            "abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890",
            "1111222233334444555566667777888899990000aaaabbbbccccddddeeeeffff",
            "logistic_regression",
            "Adult inpatient deterioration risk stratification (research use only)",
            0.84,
            0.12,
            "dr.ada",
            "2026-12-14T10:00:00Z",
        )
        .unwrap()
    }

    fn sample_approval() -> GovernanceApproval {
        GovernanceApproval {
            approver: "Dr. Grace Hopper".into(),
            role: "Clinical Safety Officer".into(),
            decision: "approved".into(),
            rationale: "External validation AUROC 0.82, calibration O:E 1.04, no unaddressed subgroup gaps.".into(),
            recorded_at: "2026-12-14T12:00:00Z".into(),
            signature_hex: None,
        }
    }

    #[test]
    fn full_lifecycle_requires_human_approval_for_approved_and_deployed() {
        let draft = sample_card();
        assert_eq!(draft.stage, ModelStage::Draft);
        assert_eq!(draft.audit_trail.len(), 1);

        // Cannot skip directly from Draft to Approved.
        assert!(promote_model_card(
            &draft,
            ModelStage::Approved,
            Some(sample_approval()),
            "dr.ada",
            "2026-12-14T11:00:00Z",
        )
        .is_err());

        // Draft -> Validated succeeds without formal governance approval.
        let validated = promote_model_card(
            &draft,
            ModelStage::Validated,
            None,
            "dr.ada",
            "2026-12-14T11:00:00Z",
        )
        .unwrap();
        assert_eq!(validated.stage, ModelStage::Validated);

        // Validated -> Approved without approval MUST be rejected.
        let err = promote_model_card(
            &validated,
            ModelStage::Approved,
            None,
            "dr.ada",
            "2026-12-14T12:00:00Z",
        )
        .unwrap_err();
        assert!(err.contains("Governance approval"), "{err}");

        // Validated -> Approved with empty rationale MUST be rejected.
        let mut incomplete = sample_approval();
        incomplete.rationale = "   ".into();
        assert!(promote_model_card(
            &validated,
            ModelStage::Approved,
            Some(incomplete),
            "dr.ada",
            "2026-12-14T12:00:00Z",
        )
        .is_err());

        // Validated -> Approved with full approval succeeds.
        let approved = promote_model_card(
            &validated,
            ModelStage::Approved,
            Some(sample_approval()),
            "dr.ada",
            "2026-12-14T12:00:00Z",
        )
        .unwrap();
        assert_eq!(approved.stage, ModelStage::Approved);
        assert_eq!(approved.approvals.len(), 1);

        // Approved -> Deployed without approval MUST be rejected.
        assert!(promote_model_card(
            &approved,
            ModelStage::Deployed,
            None,
            "dr.ada",
            "2026-12-14T13:00:00Z",
        )
        .is_err());

        // Approved -> Deployed with approval succeeds.
        let deployed = promote_model_card(
            &approved,
            ModelStage::Deployed,
            Some(sample_approval()),
            "dr.ada",
            "2026-12-14T13:00:00Z",
        )
        .unwrap();
        assert_eq!(deployed.stage, ModelStage::Deployed);
        assert_eq!(deployed.approvals.len(), 2);

        // Deployed -> Retired succeeds.
        let retired = promote_model_card(
            &deployed,
            ModelStage::Retired,
            None,
            "dr.ada",
            "2026-12-14T14:00:00Z",
        )
        .unwrap();
        assert_eq!(retired.stage, ModelStage::Retired);
        assert_eq!(retired.audit_trail.len(), 5);

        // Retired is terminal.
        assert!(promote_model_card(
            &retired,
            ModelStage::Draft,
            None,
            "dr.ada",
            "2026-12-14T15:00:00Z",
        )
        .is_err());
    }

    #[test]
    fn file_backed_registry_registers_lists_and_promotes() {
        let dir =
            std::env::temp_dir().join(format!("rustclinica-registry-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let reg = ModelRegistry::open(&dir).unwrap();

        let card = sample_card();
        let saved = reg.register(&card).unwrap();
        assert_eq!(saved.model_id, card.model_id);
        assert_eq!(reg.list().unwrap().len(), 1);
        assert_eq!(reg.get(&card.model_id).unwrap().stage, ModelStage::Draft);

        let validated = reg
            .promote(
                &card.model_id,
                ModelStage::Validated,
                None,
                "dr.ada",
                "2026-12-14T11:00:00Z",
            )
            .unwrap();
        assert_eq!(validated.stage, ModelStage::Validated);

        // Unapproved promotion to Approved fails and leaves disk state unchanged.
        assert!(reg
            .promote(
                &card.model_id,
                ModelStage::Approved,
                None,
                "dr.ada",
                "2026-12-14T12:00:00Z",
            )
            .is_err());
        assert_eq!(
            reg.get(&card.model_id).unwrap().stage,
            ModelStage::Validated
        );

        let approved = reg
            .promote(
                &card.model_id,
                ModelStage::Approved,
                Some(sample_approval()),
                "dr.ada",
                "2026-12-14T12:00:00Z",
            )
            .unwrap();
        assert_eq!(approved.stage, ModelStage::Approved);
        assert_eq!(reg.get(&card.model_id).unwrap().approvals.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
