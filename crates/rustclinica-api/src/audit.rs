//! Append-only, hash-chained audit log of API requests.
//!
//! One JSON object per line. Each entry records who called which endpoint,
//! when, and with what result, plus the SHA-256 of the previous entry, so a
//! deleted, inserted or edited line breaks the chain and is found by
//! [`verify`]. Request bodies (datasets) are never logged, and query strings
//! are dropped.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub seq: u64,
    /// Milliseconds since the Unix epoch (UTC).
    pub time_unix_ms: u64,
    pub principal: String,
    pub role: Option<String>,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub duration_ms: u64,
    pub prev_sha256: String,
    /// SHA-256 of this entry serialised with `entry_sha256` empty.
    pub entry_sha256: String,
}

fn entry_hash(e: &AuditEntry) -> String {
    let mut c = e.clone();
    c.entry_sha256 = String::new();
    let json = serde_json::to_string(&c).unwrap_or_default();
    Sha256::digest(json.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct Tail {
    file: std::fs::File,
    seq: u64,
    last: String,
}

/// An open audit log.
pub struct AuditLog {
    path: PathBuf,
    tail: Mutex<Tail>,
}

/// What to record about one request.
pub struct Event<'a> {
    pub principal: &'a str,
    pub role: Option<&'a str>,
    pub method: &'a str,
    pub path: &'a str,
    pub status: u16,
    pub duration_ms: u64,
}

impl AuditLog {
    /// Open (creating if needed) and continue the chain from its last entry.
    /// Refuses to append to a log whose chain is already broken.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let (seq, last) = if path.exists() {
            let n = verify(&path)?;
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let last = text
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .and_then(|l| serde_json::from_str::<AuditEntry>(l).ok())
                .map(|e| e.entry_sha256)
                .unwrap_or_else(|| GENESIS.to_string());
            (n as u64, last)
        } else {
            (0, GENESIS.to_string())
        };
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self {
            path,
            tail: Mutex::new(Tail { file, seq, last }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append one entry. Errors are returned so the caller can fail closed.
    pub fn record(&self, ev: Event) -> Result<(), String> {
        let mut t = self
            .tail
            .lock()
            .map_err(|_| "audit log lock poisoned".to_string())?;
        let time_unix_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let mut e = AuditEntry {
            seq: t.seq + 1,
            time_unix_ms,
            principal: ev.principal.to_string(),
            role: ev.role.map(String::from),
            method: ev.method.to_string(),
            path: ev.path.to_string(),
            status: ev.status,
            duration_ms: ev.duration_ms,
            prev_sha256: t.last.clone(),
            entry_sha256: String::new(),
        };
        e.entry_sha256 = entry_hash(&e);
        let line = serde_json::to_string(&e).map_err(|e| e.to_string())?;
        writeln!(t.file, "{line}")
            .and_then(|_| t.file.flush())
            .map_err(|err| format!("audit write failed: {err}"))?;
        t.seq = e.seq;
        t.last = e.entry_sha256;
        Ok(())
    }
}

/// Check every entry's hash and the chain; returns the number of entries.
pub fn verify(path: &Path) -> Result<usize, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut prev = GENESIS.to_string();
    let mut n = 0;
    for (i, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let e: AuditEntry = serde_json::from_str(line)
            .map_err(|err| format!("line {}: not an audit entry: {err}", i + 1))?;
        if e.seq != n as u64 + 1 {
            return Err(format!(
                "line {}: sequence {} where {} was expected (entry missing or inserted)",
                i + 1,
                e.seq,
                n + 1
            ));
        }
        if e.prev_sha256 != prev {
            return Err(format!(
                "line {}: chain broken (previous entry changed or removed)",
                i + 1
            ));
        }
        if entry_hash(&e) != e.entry_sha256 {
            return Err(format!("line {}: entry was modified", i + 1));
        }
        prev = e.entry_sha256;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(path: &str, status: u16) -> Event<'_> {
        Event {
            principal: "alice",
            role: Some("analyst"),
            method: "GET",
            path,
            status,
            duration_ms: 1,
        }
    }

    #[test]
    fn chain_survives_reopen_and_detects_edits() {
        let p =
            std::env::temp_dir().join(format!("rustclinica-audit-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let log = AuditLog::open(&p).unwrap();
        log.record(ev("/api/v1/experiments", 200)).unwrap();
        log.record(ev("/api/v1/experiments/abc", 404)).unwrap();
        drop(log);
        let log = AuditLog::open(&p).unwrap();
        log.record(ev("/api/v1/sample", 200)).unwrap();
        assert_eq!(verify(&p).unwrap(), 3);

        let text = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, text.replace("\"status\":404", "\"status\":200")).unwrap();
        assert!(verify(&p).unwrap_err().contains("modified"));
        let lines: Vec<&str> = text.lines().collect();
        std::fs::write(&p, format!("{}\n{}\n", lines[0], lines[2])).unwrap();
        assert!(verify(&p).is_err());
        assert!(
            AuditLog::open(&p).is_err(),
            "must not append to a broken chain"
        );
        std::fs::remove_file(&p).unwrap();
    }
}
