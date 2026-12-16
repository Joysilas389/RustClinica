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
//! | POST | `/api/v1/experiments/validate` | `{csv, record}` or `{csv, experiment_id}` | `ValidationReport` (external validation on new data) |
//! | GET | `/api/v1/experiments` | – | `[ExperimentSummary]`, newest first |
//! | GET | `/api/v1/experiments/{id}` | – | `ExperimentRecord` (integrity-checked) |
//! | DELETE | `/api/v1/experiments/{id}` | – | `{deleted: id}` |
//! | GET | `/api/v1/experiments/{a}/compare/{b}` | – | `ExperimentComparison` |
//! | POST | `/api/v1/statistics` | `{csv \| parquet_base64, config?}` | `StatisticsReport` (Table 1 by the outcome when `config` is omitted) |
//! | POST | `/api/v1/statistics/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/power` | `{plan?}` | `PowerReport` (a starting plan of common designs when `plan` is omitted) |
//! | POST | `/api/v1/power/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/ews` | `{csv \| parquet_base64, spec?}` | `EwsReport`: NEWS2, qSOFA and trajectories (columns found by name when `spec` is omitted) |
//! | POST | `/api/v1/ews/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/waveform` | `{csv \| parquet_base64, spec?}` | `WaveformReport`: signal quality and window features of recordings (layout found by name when `spec` is omitted) |
//! | POST | `/api/v1/waveform/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/waveform/features` | same | the window feature table (`text/csv`) |
//! | POST | `/api/v1/landmark` | `{csv \| parquet_base64, spec?}` | `LandmarkReport`: landmark summary, leakage audit and patient-grouped split (design found by name when `spec` is omitted) |
//! | POST | `/api/v1/landmark/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/landmark/dataset` | same | the landmark dataset (`text/csv`), ready for `/api/v1/run` |
//! | POST | `/api/v1/mixed` | `{csv \| parquet_base64, spec?}` | `MixedReport`: linear mixed model for repeated measures (suggested from the columns when `spec` is omitted) |
//! | POST | `/api/v1/mixed/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/timeline` | `{csv \| parquet_base64, spec?, patient_id?}` | `TimelineReport`: single-patient clinical timeline with tracks, EWS, events and landmark windows (auto-detected when `spec` is omitted) |
//! | POST | `/api/v1/timeline/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/automl` | `{csv \| parquet_base64, spec?, preset?}` | `AutoMlReport`: leakage-safe multi-family Clinical AutoML search and advisory leaderboard (auto-detected when `spec` is omitted) |
//! | POST | `/api/v1/automl/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/imaging` | `{images, spec?}` | `ImagingReport`: clinical imaging QC and IBSI-inspired radiomics feature extraction |
//! | POST | `/api/v1/imaging/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/omics` | `{omics_csv, clinical_csv, spec?}` | `OmicsReport`: proteomics import, linking, QC, normalisation, protein association and protein risk scores (the synthetic-cohort analysis when `spec` is omitted) |
//! | POST | `/api/v1/omics/qc` | same | `OmicsReport` stopping after QC and normalisation |
//! | POST | `/api/v1/omics/assoc` | same | `OmicsReport` with association testing only |
//! | POST | `/api/v1/omics/risk` | same | `OmicsReport` with risk scores only |
//! | POST | `/api/v1/omics/report` | same | the full report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/workflow/validate` | `WorkflowSpec` | `WorkflowValidation`: DAG cycle detection and clinical ordering validation |
//! | POST | `/api/v1/workflow/run` | `{csv \| parquet_base64, spec?, preset?}` | `WorkflowReport`: executed clinical workflow DAG with per-node metrics and GlassBox trace |
//! | POST | `/api/v1/workflow/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/sentinel` | `{record, reference_csv, deployment_csv, spec?}` | `SentinelReport`: advisory post-deployment covariate shift, calibration & intersectional bias |
//! | POST | `/api/v1/sentinel/report` | same | the report as Markdown (`text/markdown`) |
//! | POST | `/api/v1/registry/card` | `{record, name, version?, intended_use, actor?, timestamp?}` | `ModelCard` in `draft` stage |
//! | POST | `/api/v1/registry/promote` | `{card, target, approval?, actor?, timestamp?}` | promoted `ModelCard` (422 if approval missing for `approved`/`deployed`) |
//! | GET | `/api/v1/experiments/{id}/signatures` | – | `[RecordSignature]` kept with a saved experiment |
//! | POST | `/api/v1/experiments/{id}/signatures` | `RecordSignature` | `{stored: bool}` (checked before it is kept) |
//! | POST | `/api/v1/signatures/verify` | `{record, signature, trusted_keys?}` | `SignatureCheck` (viewer role) |
//! | GET | `/api/v1/signing-key` | – | `{algorithm, public_key, key_id, signer}`, 404 without a key |
//!
//! `{id}` is a full experiment id or a unique prefix of at least 6 characters.
//! The store endpoints answer 404 `{"error"}` when the server runs without a
//! store ([`app`]); the server binary opens one at `RUSTCLINICA_STORE`.
//!
//! Errors are `{"error": "..."}` with status 400 (unreadable request) or 422
//! (the engine rejected the data or configuration).
//!
//! ## Data formats
//!
//! `POST /inspect` takes CSV text, or Parquet bytes when the content type is
//! `application/vnd.apache.parquet` or `application/octet-stream`. Run and
//! reproduce requests take either `csv` (text) or `parquet_base64` (standard
//! base64 of the file).
//!
//! ## Security
//!
//! With a token registry ([`ApiConfig::auth`]) every endpoint except `/health`
//! needs `Authorization: Bearer <token>`; roles are `viewer` (GET), `analyst`
//! (inspect, run, reproduce, save) and `admin` (delete). Missing or unknown
//! tokens get 401, insufficient roles 403. With an audit log
//! ([`ApiConfig::audit`]) every request is appended to a hash-chained log; if
//! the log cannot be written the request fails (fail closed). The server binary
//! refuses to listen on a non-loopback address without tokens, and without
//! tokens it refuses (403) any request carrying reverse-proxy headers
//! (`Forwarded`, `X-Forwarded-For`, `X-Forwarded-Proto`, `X-Real-IP`), so a
//! loopback server cannot be published through a proxy unauthenticated.
//!
//! With a signing key ([`ApiConfig::signing`]) every experiment the server saves
//! is signed by the server's key, as a detached Ed25519 signature kept with the
//! record (`rustclinica_engine::signing`); the server never sees a client's key. This is
//! research software: transport security (TLS) must come from a reverse proxy,
//! and identifiable patient data needs institutional approval before use.

pub mod audit;
pub mod auth;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::HeaderMap;
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use rustclinica_engine::pipeline::RECORD_SCHEMA_VERSION;
use rustclinica_engine::{
    default_config, inspect_source, run_pipeline_source, verify_record, verify_reproduction_source,
    DataSource, ExperimentRecord, PipelineConfig, RecordSignature, RecordSigner, SignatureCheck,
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

/// Server configuration. All parts are optional; see the crate docs.
#[derive(Default)]
pub struct ApiConfig {
    pub store: Option<Store>,
    pub auth: Option<auth::TokenRegistry>,
    pub audit: Option<audit::AuditLog>,
    /// Server signing key and the signer name written into its signatures.
    pub signing: Option<ServerSigner>,
}

/// The server's own signing identity.
pub struct ServerSigner {
    pub key: RecordSigner,
    pub name: String,
}

/// Shared server state.
#[derive(Clone, Default)]
pub struct AppState {
    store: Option<Arc<Store>>,
    auth: Option<Arc<auth::TokenRegistry>>,
    audit: Option<Arc<audit::AuditLog>>,
    signing: Option<Arc<ServerSigner>>,
}

/// A dataset received in a request.
enum Input {
    Csv(String),
    Parquet(Vec<u8>),
}

impl Input {
    fn from_fields(csv: Option<String>, parquet_base64: Option<String>) -> Result<Input, ApiError> {
        match (csv, parquet_base64) {
            (Some(c), None) => Ok(Input::Csv(c)),
            (None, Some(b)) => base64::engine::general_purpose::STANDARD
                .decode(b.trim())
                .map(Input::Parquet)
                .map_err(|e| {
                    ApiError(
                        StatusCode::BAD_REQUEST,
                        format!("parquet_base64 is not valid base64: {e}"),
                    )
                }),
            _ => Err(ApiError(
                StatusCode::BAD_REQUEST,
                "give exactly one of `csv` or `parquet_base64`".into(),
            )),
        }
    }

    fn source(&self) -> DataSource<'_> {
        match self {
            Input::Csv(s) => DataSource::Csv(s),
            Input::Parquet(b) => DataSource::Parquet(b),
        }
    }
}

/// Authenticate, authorise and audit every request.
async fn guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let started = std::time::Instant::now();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let needed = auth::required_role(&method, &path);
    let mut who: (String, Option<String>) = ("anonymous".into(), None);
    // Without tokens the server is meant for this machine only. A request that
    // arrived through a reverse proxy would otherwise reach it unauthenticated.
    let forwarded = [
        "forwarded",
        "x-forwarded-for",
        "x-forwarded-proto",
        "x-real-ip",
    ]
    .iter()
    .any(|h| req.headers().contains_key(*h));
    let denied = match (&state.auth, needed) {
        (None, Some(_)) if forwarded => Some(ApiError(
            StatusCode::FORBIDDEN,
            "this server runs without authentication and only answers local clients; \
             behind a reverse proxy, set RUSTCLINICA_TOKENS_FILE"
                .into(),
        )),
        (Some(reg), Some(role)) => {
            let token = req
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "));
            match token.and_then(|t| reg.authenticate(t.trim())) {
                None => Some(ApiError(
                    StatusCode::UNAUTHORIZED,
                    "missing or unknown bearer token".into(),
                )),
                Some(p) => {
                    let ok = p.role >= role;
                    who = (p.name.clone(), Some(format!("{:?}", p.role).to_lowercase()));
                    (!ok).then(|| {
                        ApiError(
                            StatusCode::FORBIDDEN,
                            format!("this action needs the {role:?} role",).to_lowercase(),
                        )
                    })
                }
            }
        }
        _ => None,
    };
    let response = match denied {
        Some(e) => e.into_response(),
        None => next.run(req).await,
    };
    if let Some(log) = &state.audit {
        let ev = audit::Event {
            principal: &who.0,
            role: who.1.as_deref(),
            method: method.as_str(),
            path: &path,
            status: response.status().as_u16(),
            duration_ms: started.elapsed().as_millis() as u64,
        };
        if let Err(e) = log.record(ev) {
            return ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("request not completed: {e}"),
            )
            .into_response();
        }
    }
    response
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

async fn inspect_handler(
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<rustclinica_engine::Inspection>, ApiError> {
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let input = if ct.contains("parquet") || ct.contains("octet-stream") {
        Input::Parquet(body.to_vec())
    } else {
        Input::Csv(String::from_utf8(body.to_vec()).map_err(|_| {
            ApiError(StatusCode::BAD_REQUEST, "CSV body is not valid UTF-8 (send Parquet with Content-Type: application/vnd.apache.parquet)".into())
        })?)
    };
    blocking(move || {
        inspect_source(input.source())
            .map(Json)
            .map_err(unprocessable)
    })
    .await
}

#[derive(Deserialize)]
struct RunRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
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
    let signing = state.signing.clone();
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    blocking(move || {
        let cfg = match req.config {
            Some(c) => c,
            None => default_config(&input.source().load().map_err(unprocessable)?.0),
        };
        let record = run_pipeline_source(input.source(), &cfg).map_err(unprocessable)?;
        if let Some(store) = store {
            store.save(&record, req.dataset_name.as_deref())?;
            if let Some(sv) = signing {
                let sig = sv
                    .key
                    .sign(&record, &sv.name, &now_rfc3339())
                    .map_err(unprocessable)?;
                store.add_signature(&sig)?;
            }
        }
        Ok(Json(record))
    })
    .await
}

#[derive(Deserialize)]
struct ReproduceRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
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
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    blocking(move || {
        let record = match (req.record, store, req.experiment_id) {
            (Some(r), _, _) => *r,
            (None, Some(st), Some(id)) => st.load(&id)?,
            _ => unreachable!("checked above"),
        };
        verify_reproduction_source(input.source(), &record)
            .map(Json)
            .map_err(unprocessable)
    })
    .await
}

#[derive(Deserialize)]
struct StatisticsRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
    config: Option<rustclinica_engine::StatisticsConfig>,
}

fn run_statistics(
    req: StatisticsRequest,
) -> Result<rustclinica_engine::StatisticsReport, ApiError> {
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    let cfg = match req.config {
        Some(c) => c,
        None => rustclinica_engine::default_statistics_config(
            &input.source().load().map_err(unprocessable)?.0,
        ),
    };
    rustclinica_engine::analyze_source(input.source(), &cfg).map_err(unprocessable)
}

/// Run a Statistical Studio plan (Table 1, tests, correlations…) on a dataset.
async fn statistics_handler(
    Json(req): Json<StatisticsRequest>,
) -> Result<Json<rustclinica_engine::StatisticsReport>, ApiError> {
    blocking(move || run_statistics(req).map(Json)).await
}

/// The same analyses as a Markdown report (text/markdown).
async fn statistics_report_handler(
    Json(req): Json<StatisticsRequest>,
) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_statistics(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::statistics_markdown(&r),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct WaveformRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
    spec: Option<rustclinica_engine::waveform::WaveformSpec>,
}

fn run_waveform(req: WaveformRequest) -> Result<rustclinica_engine::WaveformReport, ApiError> {
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    rustclinica_engine::analyze_waveform_source(input.source(), req.spec.as_ref())
        .map_err(unprocessable)
}

/// Signal quality indices and windowed features of physiological recordings.
async fn waveform_handler(
    Json(req): Json<WaveformRequest>,
) -> Result<Json<rustclinica_engine::WaveformReport>, ApiError> {
    blocking(move || run_waveform(req).map(Json)).await
}

/// The same analysis as a Markdown report (text/markdown).
async fn waveform_report_handler(Json(req): Json<WaveformRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_waveform(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::waveform_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

/// The window feature table (text/csv), one row per window, for modelling.
async fn waveform_features_handler(Json(req): Json<WaveformRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_waveform(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
            rustclinica_longitudinal::waveform::feature_table_csv(&r.result),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct LandmarkRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
    spec: Option<rustclinica_engine::landmark::LandmarkSpec>,
}

fn run_landmark(
    req: LandmarkRequest,
) -> Result<(rustclinica_engine::LandmarkReport, String), ApiError> {
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    rustclinica_engine::build_landmarks_source(input.source(), req.spec.as_ref())
        .map_err(unprocessable)
}

/// A leakage-safe landmark dataset: its summary, leakage audit and patient-grouped split.
async fn landmark_handler(
    Json(req): Json<LandmarkRequest>,
) -> Result<Json<rustclinica_engine::LandmarkReport>, ApiError> {
    blocking(move || run_landmark(req).map(|(r, _)| Json(r))).await
}

/// The same as a Markdown report (text/markdown).
async fn landmark_report_handler(Json(req): Json<LandmarkRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let (r, _) = run_landmark(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::landmark_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

/// The landmark dataset itself (text/csv).
async fn landmark_dataset_handler(Json(req): Json<LandmarkRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let (_, csv) = run_landmark(req)?;
        Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], csv).into_response())
    })
    .await
}

#[derive(Deserialize)]
struct MixedRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
    spec: Option<rustclinica_engine::mixed::MixedSpec>,
}

fn run_mixed(req: MixedRequest) -> Result<rustclinica_engine::MixedReport, ApiError> {
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    rustclinica_engine::analyze_mixed_source(input.source(), req.spec.as_ref())
        .map_err(unprocessable)
}

/// A linear mixed model for repeated measures.
async fn mixed_handler(
    Json(req): Json<MixedRequest>,
) -> Result<Json<rustclinica_engine::MixedReport>, ApiError> {
    blocking(move || run_mixed(req).map(Json)).await
}

/// The same as a Markdown report (text/markdown).
async fn mixed_report_handler(Json(req): Json<MixedRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_mixed(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::mixed_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct TimelineRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
    spec: Option<rustclinica_engine::timeline::TimelineSpec>,
    patient_id: Option<String>,
}

fn run_timeline(req: TimelineRequest) -> Result<rustclinica_engine::TimelineReport, ApiError> {
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    let mut spec = req.spec;
    if let Some(id) = req.patient_id {
        let mut resolved = match spec {
            Some(s) => s,
            None => rustclinica_engine::suggest_timeline_source(input.source())
                .map_err(unprocessable)?
                .ok_or_else(|| {
                    unprocessable(
                        "no patient and time columns found; name them in the specification",
                    )
                })?,
        };
        resolved.patient_id = Some(id);
        spec = Some(resolved);
    }
    rustclinica_engine::analyze_timeline_source(input.source(), spec.as_ref())
        .map_err(unprocessable)
}

/// A single-patient clinical timeline with tracks, EWS, events, and landmark risk windows.
async fn timeline_handler(
    Json(req): Json<TimelineRequest>,
) -> Result<Json<rustclinica_engine::TimelineReport>, ApiError> {
    blocking(move || run_timeline(req).map(Json)).await
}

/// The same as a Markdown report (text/markdown).
async fn timeline_report_handler(Json(req): Json<TimelineRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_timeline(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::timeline_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct AutoMlRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
    spec: Option<rustclinica_engine::AutoMlSpec>,
    preset: Option<rustclinica_engine::SearchPreset>,
}

fn run_automl(req: AutoMlRequest) -> Result<rustclinica_engine::AutoMlReport, ApiError> {
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    let mut spec = req.spec;
    if let Some(preset) = req.preset {
        let mut resolved = match spec {
            Some(s) => s,
            None => rustclinica_engine::suggest_automl_source(input.source())
                .map_err(unprocessable)?
                .ok_or_else(|| {
                    unprocessable(
                        "no binary outcome and predictor columns found; provide an AutoMlSpec",
                    )
                })?,
        };
        resolved.preset = preset;
        spec = Some(resolved);
    }
    rustclinica_engine::analyze_automl_source(input.source(), spec.as_ref()).map_err(unprocessable)
}

/// Leakage-safe multi-family Clinical AutoML search and advisory leaderboard.
async fn automl_handler(
    Json(req): Json<AutoMlRequest>,
) -> Result<Json<rustclinica_engine::AutoMlReport>, ApiError> {
    blocking(move || run_automl(req).map(Json)).await
}

/// The same Clinical AutoML report as Markdown (text/markdown).
async fn automl_report_handler(Json(req): Json<AutoMlRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_automl(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::automl_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct ImagingRequest {
    images: Vec<rustclinica_imaging::ClinicalImage>,
    #[serde(default)]
    spec: Option<rustclinica_imaging::ImagingSpec>,
}

fn run_imaging(req: ImagingRequest) -> Result<rustclinica_engine::ImagingReport, ApiError> {
    let images_json = serde_json::to_string(&req.images)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    rustclinica_engine::analyze_imaging_json(&images_json, req.spec.as_ref()).map_err(unprocessable)
}

/// Clinical imaging quality control and radiomics extraction.
async fn imaging_handler(
    Json(req): Json<ImagingRequest>,
) -> Result<Json<rustclinica_engine::ImagingReport>, ApiError> {
    blocking(move || run_imaging(req).map(Json)).await
}

/// The same clinical imaging report as Markdown (text/markdown).
async fn imaging_report_handler(Json(req): Json<ImagingRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_imaging(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::imaging_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct OmicsRequest {
    omics_csv: String,
    clinical_csv: String,
    #[serde(default)]
    spec: Option<rustclinica_engine::OmicsSpec>,
}

fn run_omics_request(
    req: OmicsRequest,
    stage: rustclinica_engine::OmicsStage,
) -> Result<rustclinica_engine::OmicsReport, ApiError> {
    let spec = req
        .spec
        .unwrap_or_else(rustclinica_engine::OmicsSpec::sample)
        .for_stage(stage);
    rustclinica_engine::run_omics(&req.omics_csv, &req.clinical_csv, &spec).map_err(unprocessable)
}

async fn omics_stage(
    req: OmicsRequest,
    stage: rustclinica_engine::OmicsStage,
) -> Result<Json<rustclinica_engine::OmicsReport>, ApiError> {
    blocking(move || run_omics_request(req, stage).map(Json)).await
}

/// Proteomics analysis: everything the spec configures.
async fn omics_handler(
    Json(req): Json<OmicsRequest>,
) -> Result<Json<rustclinica_engine::OmicsReport>, ApiError> {
    omics_stage(req, rustclinica_engine::OmicsStage::All).await
}

/// Proteomics analysis stopping after QC and normalisation.
async fn omics_qc_handler(
    Json(req): Json<OmicsRequest>,
) -> Result<Json<rustclinica_engine::OmicsReport>, ApiError> {
    omics_stage(req, rustclinica_engine::OmicsStage::Qc).await
}

/// Proteomics analysis with association testing only.
async fn omics_assoc_handler(
    Json(req): Json<OmicsRequest>,
) -> Result<Json<rustclinica_engine::OmicsReport>, ApiError> {
    omics_stage(req, rustclinica_engine::OmicsStage::Association).await
}

/// Proteomics analysis with risk scores only.
async fn omics_risk_handler(
    Json(req): Json<OmicsRequest>,
) -> Result<Json<rustclinica_engine::OmicsReport>, ApiError> {
    omics_stage(req, rustclinica_engine::OmicsStage::Risk).await
}

/// The full proteomics report as Markdown (text/markdown).
async fn omics_report_handler(Json(req): Json<OmicsRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_omics_request(req, rustclinica_engine::OmicsStage::All)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::omics_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct WorkflowRunRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
    #[serde(default)]
    spec: Option<rustclinica_engine::WorkflowSpec>,
    #[serde(default)]
    preset: Option<String>,
}

fn run_workflow_req(
    req: WorkflowRunRequest,
) -> Result<rustclinica_engine::WorkflowReport, ApiError> {
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    let spec = match (req.spec, req.preset.as_deref()) {
        (Some(s), None) => s,
        (None, Some(name)) => {
            rustclinica_engine::WorkflowSpec::preset(name).map_err(unprocessable)?
        }
        (None, None) => rustclinica_engine::WorkflowSpec::preset("clinical_prediction")
            .map_err(unprocessable)?,
        (Some(_), Some(_)) => {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "give either `spec` or `preset`, not both".into(),
            ))
        }
    };
    rustclinica_engine::run_workflow_source(input.source(), &spec).map_err(unprocessable)
}

/// Validate a Visual Workflow Studio DAG specification.
async fn workflow_validate_handler(
    Json(spec): Json<rustclinica_engine::WorkflowSpec>,
) -> Result<Json<rustclinica_engine::WorkflowValidation>, ApiError> {
    blocking(move || Ok(Json(rustclinica_engine::validate_workflow(&spec)))).await
}

/// Execute a Visual Workflow Studio DAG on CSV or Parquet data.
async fn workflow_run_handler(
    Json(req): Json<WorkflowRunRequest>,
) -> Result<Json<rustclinica_engine::WorkflowReport>, ApiError> {
    blocking(move || run_workflow_req(req).map(Json)).await
}

/// Execute a Visual Workflow Studio DAG and return the Markdown report (text/markdown).
async fn workflow_report_handler(
    Json(req): Json<WorkflowRunRequest>,
) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_workflow_req(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::workflow_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct EwsRequest {
    csv: Option<String>,
    parquet_base64: Option<String>,
    spec: Option<rustclinica_engine::longitudinal::EwsSpec>,
}

fn run_ews(req: EwsRequest) -> Result<rustclinica_engine::EwsReport, ApiError> {
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    rustclinica_engine::analyze_ews_source(input.source(), req.spec.as_ref()).map_err(unprocessable)
}

/// Early-warning scores and trajectories from repeated observations.
async fn ews_handler(
    Json(req): Json<EwsRequest>,
) -> Result<Json<rustclinica_engine::EwsReport>, ApiError> {
    blocking(move || run_ews(req).map(Json)).await
}

/// The same analysis as a Markdown report (text/markdown).
async fn ews_report_handler(Json(req): Json<EwsRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        let r = run_ews(req)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::ews_report_markdown(&r),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct PowerRequest {
    #[serde(default)]
    plan: Option<rustclinica_engine::power::PowerPlan>,
}

fn run_power(req: PowerRequest) -> rustclinica_engine::PowerReport {
    let plan = req
        .plan
        .unwrap_or_else(rustclinica_engine::default_power_plan);
    rustclinica_engine::plan_power(&plan)
}

/// Sample size and power calculations; no data are needed.
async fn power_handler(
    Json(req): Json<PowerRequest>,
) -> Result<Json<rustclinica_engine::PowerReport>, ApiError> {
    blocking(move || Ok(Json(run_power(req)))).await
}

/// The same calculations as a Markdown report (text/markdown).
async fn power_report_handler(Json(req): Json<PowerRequest>) -> Result<Response, ApiError> {
    blocking(move || {
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::power_report_markdown(&run_power(req)),
        )
            .into_response())
    })
    .await
}

/// Externally validate a developed model (given inline or by saved id) on new data.
async fn validate_handler(
    State(state): State<AppState>,
    Json(req): Json<ReproduceRequest>,
) -> Result<Json<rustclinica_engine::ValidationReport>, ApiError> {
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
    let input = Input::from_fields(req.csv, req.parquet_base64)?;
    blocking(move || {
        let record = match (req.record, store, req.experiment_id) {
            (Some(r), _, _) => *r,
            (None, Some(st), Some(id)) => st.load(&id)?,
            _ => unreachable!("checked above"),
        };
        rustclinica_engine::validate_model_source(input.source(), &record)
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

fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    rustclinica_engine::signing::rfc3339_utc(secs)
}

async fn signatures_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<RecordSignature>>, ApiError> {
    let store = state.store()?;
    blocking(move || Ok(Json(store.signatures(&id)?))).await
}

async fn add_signature_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(sig): Json<RecordSignature>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let store = state.store()?;
    blocking(move || {
        let full = store.resolve(&id)?;
        if sig.statement.experiment_id != full {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                format!(
                    "the signature is for experiment {}, not {full}",
                    sig.statement.experiment_id
                ),
            ));
        }
        Ok(Json(
            serde_json::json!({ "stored": store.add_signature(&sig)? }),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct VerifyRequest {
    record: Box<ExperimentRecord>,
    signature: RecordSignature,
    #[serde(default)]
    trusted_keys: Vec<String>,
}

async fn verify_signature_handler(
    Json(req): Json<VerifyRequest>,
) -> Result<Json<SignatureCheck>, ApiError> {
    blocking(move || {
        Ok(Json(verify_record(
            &req.record,
            &req.signature,
            &req.trusted_keys,
        )))
    })
    .await
}

async fn signing_key_handler(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let sv = state.signing.clone().ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "this server has no signing key".into(),
        )
    })?;
    Ok(Json(serde_json::json!({
        "algorithm": "ed25519",
        "public_key": sv.key.public_key_hex(),
        "key_id": sv.key.key_id(),
        "signer": sv.name,
    })))
}

#[derive(Deserialize)]
struct SentinelRequest {
    record: Box<ExperimentRecord>,
    reference_csv: String,
    deployment_csv: String,
    #[serde(default)]
    spec: Option<rustclinica_engine::SentinelSpec>,
}

async fn sentinel_handler(
    Json(req): Json<SentinelRequest>,
) -> Result<Json<rustclinica_engine::SentinelReport>, ApiError> {
    blocking(move || {
        rustclinica_engine::analyze_sentinel_csv(
            &req.record,
            &req.reference_csv,
            &req.deployment_csv,
            req.spec.as_ref(),
        )
        .map(Json)
        .map_err(unprocessable)
    })
    .await
}

async fn sentinel_report_handler(
    Json(req): Json<SentinelRequest>,
) -> Result<([(header::HeaderName, &'static str); 1], String), ApiError> {
    blocking(move || {
        let report = rustclinica_engine::analyze_sentinel_csv(
            &req.record,
            &req.reference_csv,
            &req.deployment_csv,
            req.spec.as_ref(),
        )
        .map_err(unprocessable)?;
        Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            rustclinica_engine::sentinel_report_markdown(&report),
        ))
    })
    .await
}

fn default_card_version() -> u32 {
    1
}

fn default_actor() -> String {
    "api-user".to_string()
}

#[derive(Deserialize)]
struct RegistryCardRequest {
    record: Box<ExperimentRecord>,
    name: String,
    #[serde(default = "default_card_version")]
    version: u32,
    intended_use: String,
    #[serde(default = "default_actor")]
    actor: String,
    #[serde(default)]
    timestamp: Option<String>,
}

async fn registry_card_handler(
    Json(req): Json<RegistryCardRequest>,
) -> Result<Json<rustclinica_store::ModelCard>, ApiError> {
    blocking(move || {
        let model_family = serde_json::to_value(&req.record.config.model)
            .ok()
            .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(String::from))
            .unwrap_or_else(|| "unknown".into());
        let ts = req.timestamp.unwrap_or_else(now_rfc3339);
        rustclinica_store::create_model_card(
            &req.name,
            req.version,
            &req.record.experiment_id,
            &req.record.results_sha256,
            &model_family,
            &req.intended_use,
            req.record.test_evaluation.auroc.unwrap_or(0.0),
            req.record.test_evaluation.brier,
            &req.actor,
            &ts,
        )
        .map(Json)
        .map_err(unprocessable)
    })
    .await
}

#[derive(Deserialize)]
struct RegistryPromoteRequest {
    card: rustclinica_store::ModelCard,
    target: rustclinica_store::ModelStage,
    #[serde(default)]
    approval: Option<rustclinica_store::GovernanceApproval>,
    #[serde(default = "default_actor")]
    actor: String,
    #[serde(default)]
    timestamp: Option<String>,
}

async fn registry_promote_handler(
    Json(req): Json<RegistryPromoteRequest>,
) -> Result<Json<rustclinica_store::ModelCard>, ApiError> {
    blocking(move || {
        let ts = req.timestamp.unwrap_or_else(now_rfc3339);
        rustclinica_store::promote_model_card(&req.card, req.target, req.approval, &req.actor, &ts)
            .map(Json)
            .map_err(unprocessable)
    })
    .await
}

/// The API router without an experiment store (store endpoints answer 404).
pub fn app() -> Router {
    app_with_store(None)
}

/// The API router, optionally backed by an experiment store (no auth, no audit).
pub fn app_with_store(store: Option<Store>) -> Router {
    app_with(ApiConfig {
        store,
        ..Default::default()
    })
}

/// The API router with every option.
pub fn app_with(cfg: ApiConfig) -> Router {
    let state = AppState {
        store: cfg.store.map(Arc::new),
        auth: cfg.auth.filter(|a| !a.is_empty()).map(Arc::new),
        audit: cfg.audit.map(Arc::new),
        signing: cfg.signing.map(Arc::new),
    };
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/sample", get(sample))
        .route("/api/v1/inspect", post(inspect_handler))
        .route("/api/v1/experiments", post(run_handler).get(list_handler))
        .route("/api/v1/experiments/reproduce", post(reproduce_handler))
        .route("/api/v1/experiments/validate", post(validate_handler))
        .route(
            "/api/v1/experiments/{id}",
            get(get_handler).delete(delete_handler),
        )
        .route("/api/v1/experiments/{a}/compare/{b}", get(compare_handler))
        .route(
            "/api/v1/experiments/{id}/signatures",
            get(signatures_handler).post(add_signature_handler),
        )
        .route("/api/v1/signatures/verify", post(verify_signature_handler))
        .route("/api/v1/signing-key", get(signing_key_handler))
        .route("/api/v1/statistics", post(statistics_handler))
        .route("/api/v1/statistics/report", post(statistics_report_handler))
        .route("/api/v1/power", post(power_handler))
        .route("/api/v1/power/report", post(power_report_handler))
        .route("/api/v1/ews", post(ews_handler))
        .route("/api/v1/ews/report", post(ews_report_handler))
        .route("/api/v1/waveform", post(waveform_handler))
        .route("/api/v1/waveform/report", post(waveform_report_handler))
        .route("/api/v1/waveform/features", post(waveform_features_handler))
        .route("/api/v1/landmark", post(landmark_handler))
        .route("/api/v1/landmark/report", post(landmark_report_handler))
        .route("/api/v1/landmark/dataset", post(landmark_dataset_handler))
        .route("/api/v1/mixed", post(mixed_handler))
        .route("/api/v1/mixed/report", post(mixed_report_handler))
        .route("/api/v1/timeline", post(timeline_handler))
        .route("/api/v1/timeline/report", post(timeline_report_handler))
        .route("/api/v1/automl", post(automl_handler))
        .route("/api/v1/automl/report", post(automl_report_handler))
        .route("/api/v1/imaging", post(imaging_handler))
        .route("/api/v1/imaging/report", post(imaging_report_handler))
        .route("/api/v1/omics", post(omics_handler))
        .route("/api/v1/omics/qc", post(omics_qc_handler))
        .route("/api/v1/omics/assoc", post(omics_assoc_handler))
        .route("/api/v1/omics/risk", post(omics_risk_handler))
        .route("/api/v1/omics/report", post(omics_report_handler))
        .route("/api/v1/workflow/validate", post(workflow_validate_handler))
        .route("/api/v1/workflow/run", post(workflow_run_handler))
        .route("/api/v1/workflow/report", post(workflow_report_handler))
        .route("/api/v1/sentinel", post(sentinel_handler))
        .route("/api/v1/sentinel/report", post(sentinel_report_handler))
        .route("/api/v1/registry/card", post(registry_card_handler))
        .route("/api/v1/registry/promote", post(registry_promote_handler))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(axum::middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}
