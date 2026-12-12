//! `rustclinica-server`: serves the RustClinica REST API.
//!
//! Configuration: `RUSTCLINICA_BIND` (default `127.0.0.1:8080`).

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let bind = std::env::var("RUSTCLINICA_BIND").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    eprintln!("rustclinica-server {} listening on http://{bind}/api/v1 (no authentication: do not expose publicly)", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, rustclinica_api::app())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}
