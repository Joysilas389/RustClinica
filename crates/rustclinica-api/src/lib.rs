//! # rustclinica-api
//!
//! A versioned JSON REST API over [`rustclinica_engine`]. It exposes the same
//! contracts as the WebAssembly bindings and the CLI (see `docs/INTERFACES.md`),
//! so a workflow configured in the browser can be run on a server unchanged.
//!
//! | Method | Path | Body | Response |
//! |---|---|---|---|
//! | GET | `/api/v1/health` | – | `{status, engine_version, record_schema_version}` |
//! | GET | `/api/v1/sample` | – | synthetic sample dataset (`text/csv`) |
//! | POST | `/api/v1/inspect` | CSV text | `Inspection` |
//! | POST | `/api/v1/experiments` | `{csv, config?, save?, dataset_name?}` | `ExperimentRecord` (suggested config when omitted; `save: true` stores it) |
//! | POST | `/api/v1/experiments/reproduce` | `{csv, record}` or `{csv, experiment_id}` | `ReproductionReport` |
//! | GET | `/api/v1/experiments` | – | `[ExperimentSummary]`, newest first |
//! | GET | `/api/v1/experiments/{id}` | – | `ExperimentRecord` (integrity-checked) |
//! | DELETE | `/api/v1/experiments/{id}` | – | `{deleted: id}` |
//! | GET | `/api/v1/experiments/{a}/compare/{b}` | – | `ExperimentComparison` |
//!
//! `{id}` is a full experiment id or a unique prefix of at least 6 characters.
//! The store endpoints answer 404 `{"error"}` when the server runs without a
//! store ([`app`]); the server binary opens one at `RUSTCLINICA_STORE`.
//!
//! Errors are `{"error": "..."}` with status 400 (unreadable request) or 422
//! (the engine rejected the data or configuration).
//!
//! **Security:** v0.1 has no authentication or access control. The server binds
//! to `127.0.0.1` by default and must not be exposed to untrusted networks or
//! used with identifiable patient data until the governance layer (Phase 6) exists.

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rustclinica_engine::pipeline::RECORD_SCHEMA_VERSION;
use rustclinica_engine::{
    default_config, inspect, run_pipeline, verify_reproduction, ExperimentRecord, PipelineConfig,
};
use rustclinica_store::{compare, ExperimentComparison, ExperimentSummary, Store, StoreError};
use serde::Deserialize;
use std::sync::Arc;

/// Maximum request body (64 MiB).
pub const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

/// An API error rendered as `{"error": message}`.
#[derive(Debug)]
pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

fn unprocessable(e: impl std::fmt::Display) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        let status = match &e {
            StoreError::NotFound(_) => StatusCode::NOT_FOUND,
            StoreError::Invalid(_) | StoreError::Ambiguous { .. } => StatusCode::BAD_REQUEST,
            StoreError::Tampered { .. } => StatusCode::CONFLICT,
            StoreError::Io { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        };
        ApiError(status, e.to_string())
    }
}

/// Shared server state: the experiment store, when one is configured.
#[derive(Clone, Default)]
pub struct AppState {
    store: Option<Arc<Store>>,
}

impl AppState {
    fn store(&self) -> Result<Arc<Store>, ApiError> {
        self.store.clone().ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                "this server runs without an experiment store".into(),
            )
        })
    }
}

/// Run CPU-bound engine work off the async runtime.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("engine task failed: {e}"),
        )
    })?
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "engine_version": rustclinica_engine::pipeline::ENGINE_VERSION_STR,
        "record_schema_version": RECORD_SCHEMA_VERSION,
    }))
}

async fn sample() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
        rustclinica_engine::sample::generate(),
    )
}

async fn inspect_handler(csv: String) -> Result<Json<rustclinica_engine::Inspection>, ApiError> {
    blocking(move || inspect(&csv).map(Json).map_err(unprocessable)).await
}

#[derive(Deserialize)]
struct RunRequest {
    csv: String,
    config: Option<PipelineConfig>,
    #[serde(default)]
    save: bool,
    dataset_name: Option<String>,
}

async fn run_handler(
    State(state): State<AppState>,
    Json(req): Json<RunRequest>,
) -> Result<Json<ExperimentRecord>, ApiError> {
    let store = if req.save { Some(state.store()?) } else { None };
    blocking(move || {
        let cfg = match req.config {
            Some(c) => c,
            None => default_config(
                &rustclinica_data::read_csv(&req.csv, &Default::default())
                    .map_err(unprocessable)?
                    .0,
            ),
        };
        let record = run_pipeline(&req.csv, &cfg).map_err(unprocessable)?;
        if let Some(store) = store {
            store.save(&record, req.dataset_name.as_deref())?;
        }
        Ok(Json(record))
    })
    .await
}

#[derive(Deserialize)]
struct ReproduceRequest {
    csv: String,
    record: Option<Box<ExperimentRecord>>,
    experiment_id: Option<String>,
}

async fn reproduce_handler(
    State(state): State<AppState>,
    Json(req): Json<ReproduceRequest>,
) -> Result<Json<rustclinica_engine::pipeline::ReproductionReport>, ApiError> {
    let store = match (&req.record, &req.experiment_id) {
        (None, Some(_)) => Some(state.store()?),
        (None, None) => {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "give either `record` or `experiment_id`".into(),
            ))
        }
        _ => None,
    };
    blocking(move || {
        let record = match (req.record, store, req.experiment_id) {
            (Some(r), _, _) => *r,
            (None, Some(st), Some(id)) => st.load(&id)?,
            _ => unreachable!("checked above"),
        };
        verify_reproduction(&req.csv, &record)
            .map(Json)
            .map_err(unprocessable)
    })
    .await
}

async fn list_handler(
    State(state): State<AppState>,
) -> Result<Json<Vec<ExperimentSummary>>, ApiError> {
    let store = state.store()?;
    blocking(move || Ok(Json(store.list()?))).await
}

async fn get_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ExperimentRecord>, ApiError> {
    let store = state.store()?;
    blocking(move || Ok(Json(store.load(&id)?))).await
}

async fn delete_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let store = state.store()?;
    blocking(move || Ok(Json(serde_json::json!({ "deleted": store.delete(&id)? })))).await
}

async fn compare_handler(
    State(state): State<AppState>,
    Path((a, b)): Path<(String, String)>,
) -> Result<Json<ExperimentComparison>, ApiError> {
    let store = state.store()?;
    blocking(move || Ok(Json(compare(&store.load(&a)?, &store.load(&b)?)))).await
}

/// The API router without an experiment store (store endpoints answer 404).
pub fn app() -> Router {
    app_with_store(None)
}

/// The API router, optionally backed by an experiment store.
pub fn app_with_store(store: Option<Store>) -> Router {
    let state = AppState {
        store: store.map(Arc::new),
    };
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/sample", get(sample))
        .route("/api/v1/inspect", post(inspect_handler))
        .route("/api/v1/experiments", post(run_handler).get(list_handler))
        .route("/api/v1/experiments/reproduce", post(reproduce_handler))
        .route(
            "/api/v1/experiments/{id}",
            get(get_handler).delete(delete_handler),
        )
        .route("/api/v1/experiments/{a}/compare/{b}", get(compare_handler))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(state)
}
