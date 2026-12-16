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

    let ext = rustclinica_engine::sample::generate_external();
    let (s, val) = call_app(
        &app,
        "POST",
        "/api/v1/experiments/validate",
        serde_json::json!({ "csv": ext, "experiment_id": &id[..8] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{val}");
    assert_eq!(val["experiment_id"], id.as_str());
    assert!(val["evaluation"]["auroc"].as_f64().unwrap() > 0.7);
    let (s, err) = call_app(
        &app,
        "POST",
        "/api/v1/experiments/validate",
        serde_json::json!({ "csv": ext }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{err}");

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

async fn call_auth(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    content_type: &str,
    body: Vec<u8>,
) -> (StatusCode, serde_json::Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", content_type);
    if let Some(t) = token {
        b = b.header("authorization", format!("Bearer {t}"));
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

#[tokio::test]
async fn tokens_roles_and_audit_log() {
    use rustclinica_api::{audit, auth, ApiConfig};
    let dir = std::env::temp_dir().join(format!("rustclinica-api-auth-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (viewer, analyst, admin) = (
        auth::new_token().unwrap(),
        auth::new_token().unwrap(),
        auth::new_token().unwrap(),
    );
    let reg = auth::TokenRegistry::parse(&format!(
        "v:viewer:{}\na:analyst:{}\nroot:admin:{}\n",
        auth::hash_token(&viewer),
        auth::hash_token(&analyst),
        auth::hash_token(&admin)
    ))
    .unwrap();
    let log_path = dir.join("audit.jsonl");
    let app = rustclinica_api::app_with(ApiConfig {
        store: Some(rustclinica_store::Store::open(dir.join("store")).unwrap()),
        auth: Some(reg),
        audit: Some(audit::AuditLog::open(&log_path).unwrap()),
        signing: None,
    });
    let json = "application/json";
    // Health is public; everything else needs a token.
    assert_eq!(
        call_auth(&app, "GET", "/api/v1/health", None, json, vec![])
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call_auth(&app, "GET", "/api/v1/experiments", None, json, vec![])
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call_auth(
            &app,
            "GET",
            "/api/v1/experiments",
            Some("rcl_nope"),
            json,
            vec![]
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call_auth(
            &app,
            "GET",
            "/api/v1/experiments",
            Some(&viewer),
            json,
            vec![]
        )
        .await
        .0,
        StatusCode::OK
    );
    // Viewers cannot run experiments; analysts can.
    let run = serde_json::json!({ "csv": CSV, "save": true })
        .to_string()
        .into_bytes();
    let (s, v) = call_auth(
        &app,
        "POST",
        "/api/v1/experiments",
        Some(&viewer),
        json,
        run.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    let (s, rec) = call_auth(
        &app,
        "POST",
        "/api/v1/experiments",
        Some(&analyst),
        json,
        run,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let id = rec["experiment_id"].as_str().unwrap().to_string();
    // Only admins delete.
    let uri = format!("/api/v1/experiments/{id}");
    assert_eq!(
        call_auth(&app, "DELETE", &uri, Some(&analyst), json, vec![])
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call_auth(&app, "DELETE", &uri, Some(&admin), json, vec![])
            .await
            .0,
        StatusCode::OK
    );

    // Every request is in the audit log, with who and what, and the chain verifies.
    let n = audit::verify(&log_path).unwrap();
    assert_eq!(n, 8);
    let text = std::fs::read_to_string(&log_path).unwrap();
    assert!(text.contains("\"principal\":\"root\"") && text.contains("\"status\":403"));
    assert!(
        !text.contains("patient_id"),
        "request bodies must never be logged"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn parquet_inspect_run_and_reproduce() {
    use base64::Engine as _;
    let (d, _) = rustclinica_data::read_csv(CSV, &Default::default()).unwrap();
    let pq = rustclinica_data::write_parquet(&d).unwrap();
    let app = rustclinica_api::app();
    let (s, ins) = call_auth(
        &app,
        "POST",
        "/api/v1/inspect",
        None,
        "application/vnd.apache.parquet",
        pq.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{ins}");
    assert_eq!(ins["profile"]["rows"], 1208);
    let b64 = base64::engine::general_purpose::STANDARD.encode(&pq);
    let body = serde_json::json!({ "parquet_base64": b64 })
        .to_string()
        .into_bytes();
    let (s, rec) = call_auth(
        &app,
        "POST",
        "/api/v1/experiments",
        None,
        "application/json",
        body,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{rec}");
    let body = serde_json::json!({ "parquet_base64": b64, "record": rec })
        .to_string()
        .into_bytes();
    let (s, rep) = call_auth(
        &app,
        "POST",
        "/api/v1/experiments/reproduce",
        None,
        "application/json",
        body,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(rep["reproduced"], true);
    // Both or neither data field is a client error.
    let body = serde_json::json!({ "csv": CSV, "parquet_base64": b64 })
        .to_string()
        .into_bytes();
    assert_eq!(
        call_auth(
            &app,
            "POST",
            "/api/v1/experiments",
            None,
            "application/json",
            body
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn server_signs_saved_experiments_and_checks_signatures() {
    use rustclinica_api::{ApiConfig, ServerSigner};
    use rustclinica_engine::RecordSigner;
    let dir = std::env::temp_dir().join(format!("rustclinica-api-sign-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server_key = RecordSigner::from_bytes(&[5; 32]);
    let server_key_id = server_key.key_id();
    let app = rustclinica_api::app_with(ApiConfig {
        store: Some(rustclinica_store::Store::open(&dir).unwrap()),
        signing: Some(ServerSigner {
            key: server_key,
            name: "Test server".into(),
        }),
        ..Default::default()
    });
    let null = serde_json::Value::Null;

    let (s, key) = call_app(&app, "GET", "/api/v1/signing-key", null.clone()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(key["key_id"], server_key_id.as_str());

    let (s, rec) = call_app(
        &app,
        "POST",
        "/api/v1/experiments",
        serde_json::json!({ "csv": CSV, "save": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let id = rec["experiment_id"].as_str().unwrap().to_string();
    let uri = format!("/api/v1/experiments/{}/signatures", &id[..10]);

    let (s, sigs) = call_app(&app, "GET", &uri, null.clone()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(sigs.as_array().unwrap().len(), 1);
    assert_eq!(sigs[0]["statement"]["signer"], "Test server");

    // A reviewer signs offline and uploads the signature.
    let record: rustclinica_engine::ExperimentRecord = serde_json::from_value(rec.clone()).unwrap();
    let reviewer = RecordSigner::from_bytes(&[6; 32]);
    let rsig = reviewer
        .sign(&record, "Reviewer", "2026-12-12T12:00:00Z")
        .unwrap();
    let (s, out) = call_app(&app, "POST", &uri, serde_json::to_value(&rsig).unwrap()).await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["stored"], true);
    let (_, sigs) = call_app(&app, "GET", &uri, null.clone()).await;
    assert_eq!(sigs.as_array().unwrap().len(), 2);

    // A forged signature is refused.
    let mut forged = serde_json::to_value(&rsig).unwrap();
    forged["statement"]["signer"] = "Someone else".into();
    let (s, _) = call_app(&app, "POST", &uri, forged).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Verification, trusted and untrusted.
    let (s, check) = call_app(
        &app,
        "POST",
        "/api/v1/signatures/verify",
        serde_json::json!({ "record": rec, "signature": rsig, "trusted_keys": [reviewer.key_id()] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(check["valid"], true);
    assert_eq!(check["trusted"], true);
    let (_, check) = call_app(
        &app,
        "POST",
        "/api/v1/signatures/verify",
        serde_json::json!({ "record": rec, "signature": rsig, "trusted_keys": [server_key_id] }),
    )
    .await;
    assert_eq!(check["valid"], false);
    assert_eq!(check["trusted"], false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn unauthenticated_server_refuses_proxied_requests() {
    let app = rustclinica_api::app();
    let req = |h: Option<&str>| {
        let mut b = Request::builder().method("GET").uri("/api/v1/sample");
        if let Some(h) = h {
            b = b.header(h, "203.0.113.7");
        }
        b.body(Body::empty()).unwrap()
    };
    let res = app.clone().oneshot(req(None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    for h in [
        "x-forwarded-for",
        "forwarded",
        "x-real-ip",
        "x-forwarded-proto",
    ] {
        let res = app.clone().oneshot(req(Some(h))).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "{h}");
    }
    // Health stays open (monitoring through the proxy).
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .header("x-forwarded-for", "203.0.113.7")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn statistics_endpoint_runs_a_plan() {
    let app = rustclinica_api::app();
    let (s, rep) = call_app(
        &app,
        "POST",
        "/api/v1/statistics",
        serde_json::json!({ "csv": CSV }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{rep}");
    assert_eq!(rep["results"][0]["output"]["kind"], "table_one");
    let plan = serde_json::json!({
        "analyses": [
            { "type": "compare_groups", "variable": "lactate", "group": "outcome", "method": "mann_whitney" },
            { "type": "association", "row": "diabetes", "column": "outcome" }
        ],
        "adjustment": "holm"
    });
    let (s, rep) = call_app(
        &app,
        "POST",
        "/api/v1/statistics",
        serde_json::json!({ "csv": CSV, "config": plan }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{rep}");
    assert_eq!(rep["results"].as_array().unwrap().len(), 2);
    assert!(rep["results"][1]["output"]["test"]["p_adjusted"]
        .as_f64()
        .is_some());
    let (s, _) = call_app(
        &app,
        "POST",
        "/api/v1/statistics",
        serde_json::json!({ "csv": CSV, "config": { "analyses": [{ "type": "nope" }] } }),
    )
    .await;
    assert!(s.is_client_error());
    // Markdown report.
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/statistics/report")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({ "csv": CSV, "config": plan }).to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/markdown"));
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let md = String::from_utf8(body.to_vec()).unwrap();
    assert!(
        md.starts_with("# Statistical report") && md.contains("Holm adjustment"),
        "{md}"
    );
}

#[tokio::test]
async fn power_endpoint_solves_a_plan() {
    let app = rustclinica_api::app();
    let (s, rep) = call_app(&app, "POST", "/api/v1/power", serde_json::json!({})).await;
    assert_eq!(s, StatusCode::OK, "{rep}");
    assert_eq!(rep["results"].as_array().unwrap().len(), 4);
    let plan = serde_json::json!({ "calculations": [
        { "design": "two_means", "difference": 5, "sd": 10 },
        { "design": "correlation", "r": 0.3, "solve_for": "power", "n": 60 },
        { "design": "two_proportions", "p1": 0.3, "p2": 3.0 }
    ]});
    let (s, rep) = call_app(
        &app,
        "POST",
        "/api/v1/power",
        serde_json::json!({ "plan": plan }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{rep}");
    assert_eq!(rep["results"][0]["result"]["n_total"], 128);
    assert!((rep["results"][1]["result"]["power"].as_f64().unwrap() - 0.6469).abs() < 1e-4);
    // The impossible third calculation is reported, not computed.
    assert_eq!(rep["results"].as_array().unwrap().len(), 2);
    assert!(rep["trace"]["steps"][2]["warnings"][0]
        .as_str()
        .unwrap()
        .starts_with("Not computed"));
}

#[tokio::test]
async fn waveform_endpoints_score_quality_and_features() {
    let csv = rustclinica_longitudinal::sample::monitor_recordings_csv(2, 30.0, 125.0, 9);
    let body = serde_json::json!({ "csv": csv }).to_string();
    let (s, v, text) = call("POST", "/api/v1/waveform", "application/json", body.clone()).await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["result"]["records"].as_array().unwrap().len(), 2);
    assert_eq!(v["result"]["windows"].as_array().unwrap().len(), 6);
    let (s, _, text) = call(
        "POST",
        "/api/v1/waveform/features",
        "application/json",
        body,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(text.starts_with("record_id,window,start_s,end_s,acceptable,"));
    assert_eq!(text.lines().count(), 7);
    let (s, _, _) = call(
        "POST",
        "/api/v1/waveform",
        "application/json",
        serde_json::json!({ "csv": "a,b\n1,2\n" }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn landmark_and_mixed_endpoints() {
    let csv = rustclinica_longitudinal::sample::inpatient_course_csv(80, 11);
    let body = serde_json::json!({ "csv": csv }).to_string();
    let (s, v, text) = call("POST", "/api/v1/landmark", "application/json", body.clone()).await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["result"]["audit"]["passed"], true);
    assert_eq!(v["result"]["landmarks"].as_array().unwrap().len(), 3);
    let (s, _, text) = call(
        "POST",
        "/api/v1/landmark/dataset",
        "application/json",
        body.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(text.starts_with("patient_id,landmark_hours,age,sex,heart_rate_last,"));
    let (s, v, text) = call("POST", "/api/v1/mixed", "application/json", body).await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["spec"]["outcome"], "creatinine");
    assert_eq!(v["result"]["n_groups"], 80);
    let (s, _, _) = call(
        "POST",
        "/api/v1/landmark",
        "application/json",
        serde_json::json!({ "csv": "a,b\n1,2\n" }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn timeline_endpoints() {
    let csv = rustclinica_longitudinal::sample::inpatient_course_csv(40, 11);
    let body = serde_json::json!({ "csv": csv }).to_string();
    let (s, v, text) = call("POST", "/api/v1/timeline", "application/json", body.clone()).await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["result"]["n_patients"], 40);
    assert!(!v["result"]["tracks"].as_array().unwrap().is_empty());
    assert!(!v["result"]["landmarks"].as_array().unwrap().is_empty());
    assert_eq!(v["trace"]["steps"].as_array().unwrap().len(), 4);

    // Markdown report.
    let (s, _, md) = call("POST", "/api/v1/timeline/report", "application/json", body).await;
    assert_eq!(s, StatusCode::OK, "{md}");
    assert!(md.starts_with("# Patient timeline report"), "{md}");
    assert!(md.contains("Cohort patient roster"), "{md}");

    // Explicit patient_id override.
    let target_id = v["result"]["patients"][1]["patient_id"]
        .as_str()
        .unwrap()
        .to_string();
    let (s, v2, text) = call(
        "POST",
        "/api/v1/timeline",
        "application/json",
        serde_json::json!({ "csv": csv, "patient_id": target_id }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v2["result"]["patient_id"], target_id);
    assert_eq!(v2["spec"]["patient_id"], target_id);

    // Invalid input -> 422 Unprocessable Entity.
    let (s, _, _) = call(
        "POST",
        "/api/v1/timeline",
        "application/json",
        serde_json::json!({ "csv": "a,b\n1,2\n" }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn automl_endpoints() {
    let csv = rustclinica_engine::sample::generate();
    let body = serde_json::json!({
        "csv": csv,
        "spec": {
            "outcome": "outcome",
            "positive_class": "1",
            "id_columns": ["patient_id"],
            "sensitive_columns": ["sex", "age"],
            "cv_folds": 3,
            "preset": "quick",
            "objective": "clinical_composite"
        }
    })
    .to_string();

    let (s, v, text) = call("POST", "/api/v1/automl", "application/json", body.clone()).await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["result"]["n_candidates"], 6);
    assert_eq!(v["result"]["leaderboard"].as_array().unwrap().len(), 6);
    assert_eq!(v["result"]["leaderboard"][0]["rank"], 1);
    assert!(v["result"]["governance_notice"]
        .as_str()
        .unwrap()
        .contains("Advisory ranking only"));
    assert_eq!(v["trace"]["steps"].as_array().unwrap().len(), 4);

    // Markdown report.
    let (s, _, md) = call("POST", "/api/v1/automl/report", "application/json", body).await;
    assert_eq!(s, StatusCode::OK, "{md}");
    assert!(md.starts_with("# Clinical AutoML report"), "{md}");
    assert!(md.contains("Governance notice"), "{md}");
    assert!(md.contains("Candidate leaderboard"), "{md}");

    // Invalid input -> 422 Unprocessable Entity.
    let (s, _, _) = call(
        "POST",
        "/api/v1/automl",
        "application/json",
        serde_json::json!({ "csv": "a,b\n1,2\n" }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn imaging_endpoints() {
    let images = rustclinica_imaging::sample::imaging_sample_cohort(8, 42);
    let body = serde_json::json!({ "images": images }).to_string();

    let (s, v, text) = call("POST", "/api/v1/imaging", "application/json", body.clone()).await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["result"]["n_images"], 8);
    assert_eq!(v["result"]["n_pass"], 6);
    assert_eq!(v["trace"]["steps"].as_array().unwrap().len(), 3);
    assert!(v["result"]["radiomics_csv"]
        .as_str()
        .unwrap()
        .starts_with("image_id,modality,label,qc_status,"));

    // Markdown report.
    let (s, _, md) = call("POST", "/api/v1/imaging/report", "application/json", body).await;
    assert_eq!(s, StatusCode::OK, "{md}");
    assert!(md.starts_with("# Clinical imaging report"), "{md}");
    assert!(md.contains("Quality control"), "{md}");
    assert!(md.contains("Radiomics features"), "{md}");

    // Empty image cohort -> 422 Unprocessable Entity.
    let (s, _, _) = call(
        "POST",
        "/api/v1/imaging",
        "application/json",
        serde_json::json!({ "images": [] }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn omics_endpoints() {
    let (omics, clinical) = rustclinica_engine::omics_sample_dataset(80, 12, false);
    let mut spec = rustclinica_engine::OmicsSpec::sample();
    if let Some(r) = spec.risk.as_mut() {
        r.outer_folds = 3;
        r.inner_folds = 3;
        r.bootstrap = 50;
        r.n_lambda = 8;
    }
    let body = serde_json::json!({ "omics_csv": omics, "clinical_csv": clinical, "spec": spec })
        .to_string();
    let (s, v, text) = call("POST", "/api/v1/omics", "application/json", body.clone()).await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["samples_imported"], 80);
    assert!(v["association"].is_object() && v["risk"].is_object());
    let (s, v, _) = call("POST", "/api/v1/omics/qc", "application/json", body.clone()).await;
    assert_eq!(s, StatusCode::OK);
    assert!(v.get("association").is_none() && v.get("risk").is_none());
    let (s, v, _) = call(
        "POST",
        "/api/v1/omics/assoc",
        "application/json",
        body.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["association"].is_object() && v.get("risk").is_none());
    let (s, _, md) = call("POST", "/api/v1/omics/report", "application/json", body).await;
    assert_eq!(s, StatusCode::OK, "{md}");
    assert!(md.starts_with("# Omics report"), "{md}");
    // An omics table with no matching clinical IDs -> 422.
    let (s, _, _) = call(
        "POST",
        "/api/v1/omics/qc",
        "application/json",
        serde_json::json!({ "omics_csv": omics, "clinical_csv": "sample_id,age\nX1,30\n" })
            .to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn workflow_endpoints() {
    let spec = rustclinica_engine::WorkflowSpec::preset("clinical_prediction").unwrap();
    let (s, v, text) = call(
        "POST",
        "/api/v1/workflow/validate",
        "application/json",
        serde_json::to_string(&spec).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["valid"], true);
    assert_eq!(v["execution_order"].as_array().unwrap().len(), 5);

    let csv = rustclinica_engine::sample::generate();
    let body = serde_json::json!({
        "csv": csv,
        "preset": "clinical_prediction"
    })
    .to_string();

    let (s, v, text) = call(
        "POST",
        "/api/v1/workflow/run",
        "application/json",
        body.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(v["result"]["nodes"].as_array().unwrap().len(), 5);
    assert_eq!(v["trace"]["steps"].as_array().unwrap().len(), 3);
    assert!(v["result"]["governance_notice"]
        .as_str()
        .unwrap()
        .contains("Research workflow output"));

    // Markdown report.
    let (s, _, md) = call("POST", "/api/v1/workflow/report", "application/json", body).await;
    assert_eq!(s, StatusCode::OK, "{md}");
    assert!(md.starts_with("# Visual Workflow Studio report"), "{md}");
    assert!(md.contains("Governance notice"), "{md}");
    assert!(md.contains("Execution summary"), "{md}");

    // Unknown preset -> 422 Unprocessable Entity.
    let (s, _, _) = call(
        "POST",
        "/api/v1/workflow/run",
        "application/json",
        serde_json::json!({ "csv": csv, "preset": "nonexistent" }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn sentinel_and_registry_endpoints() {
    let ref_csv = rustclinica_engine::sample::generate();
    let dep_csv = rustclinica_engine::sample::generate_external();

    // Train a baseline model via POST /api/v1/experiments.
    let (s, rec, text) = call(
        "POST",
        "/api/v1/experiments",
        "application/json",
        serde_json::json!({ "csv": ref_csv }).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{text}");

    // Run Sentinel monitoring.
    let sentinel_body = serde_json::json!({
        "record": rec,
        "reference_csv": ref_csv,
        "deployment_csv": dep_csv
    })
    .to_string();
    let (s, rep, text) = call(
        "POST",
        "/api/v1/sentinel",
        "application/json",
        sentinel_body.clone(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(rep["result"]["status"], "action_required");
    assert!(rep["result"]["intersectional_bias"]["strata"]
        .as_array()
        .is_some_and(|a| !a.is_empty()));
    assert!(rep["result"]["governance_notice"]
        .as_str()
        .unwrap()
        .contains("never automatically retrains"));

    // Sentinel Markdown report.
    let (s, _, md) = call(
        "POST",
        "/api/v1/sentinel/report",
        "application/json",
        sentinel_body,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{md}");
    assert!(md.starts_with("# Sentinel Monitoring Report"), "{md}");
    assert!(md.contains("Intersectional bias audit"), "{md}");

    // Model Registry: create card -> Draft.
    let (s, draft, text) = call(
        "POST",
        "/api/v1/registry/card",
        "application/json",
        serde_json::json!({
            "record": rec,
            "name": "Inpatient Deterioration Risk",
            "version": 1,
            "intended_use": "Adult ward risk stratification (research only)",
            "actor": "dr.ada",
            "timestamp": "2026-12-14T10:00:00Z"
        })
        .to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(draft["stage"], "draft");

    // Promote Draft -> Validated (no approval required).
    let (s, validated, text) = call(
        "POST",
        "/api/v1/registry/promote",
        "application/json",
        serde_json::json!({
            "card": draft,
            "target": "validated",
            "actor": "dr.ada",
            "timestamp": "2026-12-14T11:00:00Z"
        })
        .to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(validated["stage"], "validated");

    // Promote Validated -> Approved WITHOUT approval -> 422 Unprocessable Entity.
    let (s, err_body, _) = call(
        "POST",
        "/api/v1/registry/promote",
        "application/json",
        serde_json::json!({
            "card": validated,
            "target": "approved",
            "actor": "dr.ada",
            "timestamp": "2026-12-14T12:00:00Z"
        })
        .to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{err_body}");
    assert!(err_body["error"]
        .as_str()
        .unwrap()
        .contains("Governance approval"));

    // Promote Validated -> Approved WITH human approval -> 200 OK.
    let (s, approved, text) = call(
        "POST",
        "/api/v1/registry/promote",
        "application/json",
        serde_json::json!({
            "card": validated,
            "target": "approved",
            "approval": {
                "approver": "Dr. Grace Hopper",
                "role": "Clinical Safety Officer",
                "decision": "approved",
                "rationale": "Reviewed external validation and intersectional bias audit.",
                "recorded_at": "2026-12-14T12:00:00Z"
            },
            "actor": "dr.grace",
            "timestamp": "2026-12-14T12:00:00Z"
        })
        .to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{text}");
    assert_eq!(approved["stage"], "approved");
    assert_eq!(approved["approvals"].as_array().unwrap().len(), 1);
}
