//! HTTP-level tests of the REST API against the real engine.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

const CSV: &str = include_str!("../../../examples/data/synthetic_deterioration.csv");

async fn call(
    method: &str,
    uri: &str,
    content_type: &str,
    body: String,
) -> (StatusCode, serde_json::Value, String) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", content_type)
        .body(Body::from(body))
        .unwrap();
    let res = rustclinica_api::app().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    (
        status,
        serde_json::from_str(&text).unwrap_or(serde_json::Value::Null),
        text,
    )
}

#[tokio::test]
async fn health_and_sample() {
    let (s, v, _) = call("GET", "/api/v1/health", "application/json", String::new()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["status"], "ok");
    let (s, _, text) = call("GET", "/api/v1/sample", "text/plain", String::new()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(text, CSV);
}

#[tokio::test]
async fn inspect_csv() {
    let (s, v, _) = call("POST", "/api/v1/inspect", "text/csv", CSV.to_string()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["profile"]["rows"], 1208);
    assert_eq!(v["suggested_config"]["target"], "outcome");
}

#[tokio::test]
async fn run_and_reproduce_match_the_engine() {
    let (s, rec, _) = call(
        "POST",
        "/api/v1/experiments",
        "application/json",
        serde_json::json!({ "csv": CSV }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // identical to calling the engine directly: one execution path
    let (d, _) = rustclinica_data::read_csv(CSV, &Default::default()).unwrap();
    let direct =
        rustclinica_engine::run_pipeline(CSV, &rustclinica_engine::default_config(&d)).unwrap();
    assert_eq!(rec["results_sha256"], direct.results_sha256);
    let (s, rep, _) = call(
        "POST",
        "/api/v1/experiments/reproduce",
        "application/json",
        serde_json::json!({ "csv": CSV, "record": rec }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(rep["reproduced"], true);
}

#[tokio::test]
async fn errors_are_json() {
    let (s, v, _) = call("POST", "/api/v1/inspect", "text/csv", "a,b\n".into()).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v["error"].as_str().unwrap().contains("no data rows"));
    let mut cfg = serde_json::to_value(rustclinica_engine::default_config(
        &rustclinica_data::read_csv(CSV, &Default::default())
            .unwrap()
            .0,
    ))
    .unwrap();
    cfg["features"]
        .as_array_mut()
        .unwrap()
        .push("outcome".into());
    let (s, v, _) = call(
        "POST",
        "/api/v1/experiments",
        "application/json",
        serde_json::json!({ "csv": CSV, "config": cfg }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v["error"].as_str().unwrap().contains("leakage"));
    let (s, _, _) = call(
        "POST",
        "/api/v1/experiments",
        "application/json",
        "{not json".into(),
    )
    .await;
    assert!(s.is_client_error());
}

async fn call_app(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

#[tokio::test]
async fn experiment_store_endpoints() {
    let dir = std::env::temp_dir().join(format!("rustclinica-api-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = rustclinica_api::app_with_store(Some(rustclinica_store::Store::open(&dir).unwrap()));
    let null = serde_json::Value::Null;

    let (s, rec) = call_app(
        &app,
        "POST",
        "/api/v1/experiments",
        serde_json::json!({ "csv": CSV, "save": true, "dataset_name": "sample.csv" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{rec}");
    let id = rec["experiment_id"].as_str().unwrap().to_string();

    let (s, list) = call_app(&app, "GET", "/api/v1/experiments", null.clone()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(list[0]["experiment_id"], id.as_str());
    assert_eq!(list[0]["dataset_name"], "sample.csv");

    let (s, got) = call_app(
        &app,
        "GET",
        &format!("/api/v1/experiments/{}", &id[..10]),
        null.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(got["results_sha256"], rec["results_sha256"]);

    let (s, rep) = call_app(
        &app,
        "POST",
        "/api/v1/experiments/reproduce",
        serde_json::json!({ "csv": CSV, "experiment_id": &id[..8] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{rep}");
    assert_eq!(rep["reproduced"], true);

    let (s, cmp) = call_app(
        &app,
        "GET",
        &format!("/api/v1/experiments/{id}/compare/{id}"),
        null.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(cmp["config_differences"], serde_json::json!([]));

    let (s, _) = call_app(&app, "GET", "/api/v1/experiments/..%2Fetc", null.clone()).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, del) = call_app(
        &app,
        "DELETE",
        &format!("/api/v1/experiments/{id}"),
        null.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(del["deleted"], id.as_str());
    let (s, _) = call_app(
        &app,
        "GET",
        &format!("/api/v1/experiments/{id}"),
        null.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn store_endpoints_without_store_are_404() {
    let app = rustclinica_api::app();
    let (s, v) = call_app(&app, "GET", "/api/v1/experiments", serde_json::Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(v["error"]
        .as_str()
        .unwrap()
        .contains("without an experiment store"));
}
