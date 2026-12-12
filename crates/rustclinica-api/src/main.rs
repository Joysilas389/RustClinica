//! `rustclinica-server`: serves the RustClinica REST API.
//!
//! ```text
//! rustclinica-server                          serve
//! rustclinica-server token <name> <role>      create a client token (role: viewer, analyst, admin)
//! rustclinica-server audit-verify [file]      check the audit log's hash chain
//! ```
//!
//! Configuration (environment variables, never committed):
//!
//! * `RUSTCLINICA_BIND`: listen address (default `127.0.0.1:8080`)
//! * `RUSTCLINICA_STORE`: experiment store directory (default `.rustclinica/experiments`)
//! * `RUSTCLINICA_TOKENS_FILE`: tokens file (`name:role:sha256` per line). Without
//!   it, authentication is off and the server only listens on a loopback address.
//! * `RUSTCLINICA_AUDIT_LOG`: audit log path (default `.rustclinica/audit.jsonl`)
//! * `RUSTCLINICA_SIGNING_KEY_FILE`: optional Ed25519 secret key (create it with
//!   `rustclinica keygen`); every saved experiment is then signed by the server
//! * `RUSTCLINICA_SIGNER`: the name written into the server's signatures
//!   (default `rustclinica-server`)

use rustclinica_api::{audit, auth, ApiConfig, ServerSigner};
use std::net::SocketAddr;
use std::process::ExitCode;

fn audit_path() -> String {
    std::env::var("RUSTCLINICA_AUDIT_LOG").unwrap_or_else(|_| ".rustclinica/audit.jsonl".into())
}

async fn serve() -> Result<(), String> {
    let bind = std::env::var("RUSTCLINICA_BIND").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
    let addr: SocketAddr = bind
        .parse()
        .map_err(|e| format!("RUSTCLINICA_BIND '{bind}' is not an address: {e}"))?;
    let tokens = match std::env::var("RUSTCLINICA_TOKENS_FILE") {
        Ok(path) => {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
            let reg = auth::TokenRegistry::parse(&text)?;
            if reg.is_empty() {
                return Err(format!("{path} lists no clients"));
            }
            Some(reg)
        }
        Err(_) => None,
    };
    if tokens.is_none() && !addr.ip().is_loopback() {
        return Err(format!(
            "refusing to listen on {addr} without authentication: set RUSTCLINICA_TOKENS_FILE \
             (create tokens with `rustclinica-server token <name> <role>`) or bind to 127.0.0.1"
        ));
    }
    let signing = match std::env::var(rustclinica_engine::signing::SIGNING_KEY_ENV) {
        Ok(path) => {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
            let key = rustclinica_engine::RecordSigner::from_hex(&text)
                .map_err(|e| format!("{path}: {e}"))?;
            let name = std::env::var(rustclinica_engine::signing::SIGNER_ENV)
                .unwrap_or_else(|_| "rustclinica-server".into());
            Some(ServerSigner { key, name })
        }
        Err(_) => None,
    };
    let store = rustclinica_store::Store::open_default().map_err(|e| e.to_string())?;
    let audit = audit::AuditLog::open(audit_path())?;
    eprintln!("experiment store: {}", store.root().display());
    eprintln!("audit log:        {}", audit.path().display());
    match &tokens {
        Some(t) => eprintln!("authentication:   {} client token(s)", t.len()),
        None => eprintln!("authentication:   OFF (loopback only)"),
    }
    match &signing {
        Some(s) => eprintln!("record signing:   key {} as \"{}\"", s.key.key_id(), s.name),
        None => eprintln!("record signing:   off"),
    }
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    eprintln!(
        "rustclinica-server {} listening on http://{addr}/api/v1",
        env!("CARGO_PKG_VERSION")
    );
    let app = rustclinica_api::app_with(ApiConfig {
        store: Some(store),
        auth: tokens,
        audit: Some(audit),
        signing,
    });
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| e.to_string())
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => serve().await,
        ["token", name, role] => (|| {
            if name.is_empty() || name.contains(':') {
                return Err("the name must be non-empty and contain no ':'".to_string());
            }
            let role: auth::Role = role.parse()?;
            let token = auth::new_token()?;
            println!("Token for {name} (shown once; give it to the client and store it as a secret):\n\n  {token}\n");
            println!(
                "Add this line to the file named by RUSTCLINICA_TOKENS_FILE:\n\n  {name}:{}:{}",
                format!("{role:?}").to_lowercase(),
                auth::hash_token(&token)
            );
            Ok(())
        })(),
        ["audit-verify"] | ["audit-verify", _] => {
            let path = args.get(1).cloned().unwrap_or_else(audit_path);
            audit::verify(std::path::Path::new(&path)).map(|n| {
                println!("{path}: {n} entries, hash chain intact");
            })
        }
        _ => Err(
            "usage: rustclinica-server [token <name> <viewer|analyst|admin> | audit-verify [file]]"
                .into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
