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
