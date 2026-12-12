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
//! | POST | `/api/v1/experiments` | `{csv, config?}` | `ExperimentRecord` (suggested config when omitted) |
//! | POST | `/api/v1/experiments/reproduce` | `{csv, record}` | `ReproductionReport` |
//!
//! Errors are `{"error": "..."}` with status 400 (unreadable request) or 422
//! (the engine rejected the data or configuration).
//!
//! **Security:** v0.1 has no authentication or access control. The server binds
//! to `127.0.0.1` by default and must not be exposed to untrusted networks or
//! used with identifiable patient data until the governance layer (Phase 6) exists.

use axum::extract::DefaultBodyLimit;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rustclinica_engine::pipeline::RECORD_SCHEMA_VERSION;
use rustclinica_engine::{
    default_config, inspect, run_pipeline, verify_reproduction, ExperimentRecord, PipelineConfig,
};
use serde::Deserialize;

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
}

async fn run_handler(Json(req): Json<RunRequest>) -> Result<Json<ExperimentRecord>, ApiError> {
    blocking(move || {
        let cfg = match req.config {
            Some(c) => c,
            None => default_config(
                &rustclinica_data::read_csv(&req.csv, &Default::default())
                    .map_err(unprocessable)?
                    .0,
            ),
        };
        run_pipeline(&req.csv, &cfg)
            .map(Json)
            .map_err(unprocessable)
    })
    .await
}

#[derive(Deserialize)]
struct ReproduceRequest {
    csv: String,
    record: Box<ExperimentRecord>,
}

async fn reproduce_handler(
    Json(req): Json<ReproduceRequest>,
) -> Result<Json<rustclinica_engine::pipeline::ReproductionReport>, ApiError> {
    blocking(move || {
        verify_reproduction(&req.csv, &req.record)
            .map(Json)
            .map_err(unprocessable)
    })
    .await
}

/// The API router. Used by the server binary and by tests.
pub fn app() -> Router {
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/sample", get(sample))
        .route("/api/v1/inspect", post(inspect_handler))
        .route("/api/v1/experiments", post(run_handler))
        .route("/api/v1/experiments/reproduce", post(reproduce_handler))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}
