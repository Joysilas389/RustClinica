//! Signed experiment records.
//!
//! A record's `results_sha256` already proves that its contents were not
//! changed after they were produced, but anyone can recompute that hash for a
//! changed record. A signature adds *who*: an Ed25519 key holder states that
//! they produced (or reviewed and approve) a specific experiment, and anyone
//! with the public key can check it.
//!
//! The signature is **detached**: it is a separate JSON document, so signing
//! never changes the record, its `experiment_id` or its `results_sha256`.
//!
//! What is signed is a [`SignedStatement`], serialised as compact JSON with its
//! fields in declaration order (all strings, so the bytes are canonical):
//! the scheme, the experiment id, the results and dataset hashes, the engine
//! version, the signer's name and the signing time.
//!
//! Verification ([`verify_record`]) checks four things separately and reports
//! each: the record's results hash is intact, the statement names this record,
//! the signature is valid for the embedded public key, and (when trusted keys
//! are given) the key is one of them. A valid signature from an unknown key
//! proves only that *someone* holding that key signed it; trust comes from
//! comparing the key id with one obtained through a separate channel.
//!
//! Secret keys never belong in a repository or a browser. The CLI and server
//! read them from a file named by `RUSTCLINICA_SIGNING_KEY_FILE`; the web app
//! only verifies.

use crate::pipeline::{results_hash, ExperimentRecord};
use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _, VerifyingKey};
use rustclinica_core::hash::sha256_hex;
use serde::{Deserialize, Serialize};

/// Identifies the statement format; changes if the signed fields change.
pub const SIGNATURE_SCHEME: &str = "rustclinica.record-signature.v1";
/// Environment variable naming the file that holds a hex-encoded secret key.
pub const SIGNING_KEY_ENV: &str = "RUSTCLINICA_SIGNING_KEY_FILE";
/// Environment variable with the signer's name (person or service).
pub const SIGNER_ENV: &str = "RUSTCLINICA_SIGNER";

/// The exact content that is signed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedStatement {
    pub scheme: String,
    pub experiment_id: String,
    pub results_sha256: String,
    pub dataset_sha256: String,
    pub engine_version: String,
    /// Who signed: a person, team or service, as the signer chose to name it.
    pub signer: String,
    /// RFC 3339 UTC time given by the signer (not verified by anyone).
    pub signed_at: String,
}

/// A detached signature over a [`SignedStatement`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordSignature {
    pub statement: SignedStatement,
    /// Always `ed25519`.
    pub algorithm: String,
    /// Hex-encoded 32-byte Ed25519 public key.
    pub public_key: String,
    /// First 16 hex characters of the SHA-256 of the public key bytes.
    pub key_id: String,
    /// Hex-encoded 64-byte signature over the statement's canonical JSON.
    pub signature: String,
}

/// The result of checking a signature against a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureCheck {
    /// The record's contents still match its results hash.
    pub record_intact: bool,
    /// The statement names this record (id, results, dataset, engine version).
    pub statement_matches: bool,
    /// The signature is valid for the embedded public key.
    pub signature_valid: bool,
    /// Whether the key is one of the trusted keys; `None` when none were given.
    pub trusted: Option<bool>,
    pub key_id: String,
    pub signer: String,
    pub signed_at: String,
    /// All checks passed (and, when trusted keys were given, the key is trusted).
    pub valid: bool,
    /// Plain-language reasons for every failed check.
    pub problems: Vec<String>,
}

/// Errors from key handling and signing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SigningError(pub String);

impl std::fmt::Display for SigningError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SigningError {}

fn err(s: impl Into<String>) -> SigningError {
    SigningError(s.into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex<const N: usize>(s: &str, what: &str) -> Result<[u8; N], SigningError> {
    let s = s.trim();
    if s.len() != N * 2 || !s.is_ascii() {
        return Err(err(format!("{what} must be {} hex characters", N * 2)));
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16)
            .map_err(|_| err(format!("{what} is not valid hex")))?;
    }
    Ok(out)
}

/// Key id of a public key: the first 16 hex characters of its SHA-256.
pub fn key_id(public_key: &[u8; 32]) -> String {
    sha256_hex(public_key)[..16].to_string()
}

/// A signing key held in memory. Created from 32 secret bytes (generate them
/// with a cryptographically secure source, as `rustclinica keygen` does) or
/// from their hex encoding.
pub struct RecordSigner {
    key: SigningKey,
}

impl RecordSigner {
    pub fn from_bytes(secret: &[u8; 32]) -> Self {
        RecordSigner {
            key: SigningKey::from_bytes(secret),
        }
    }

    /// From a hex-encoded 32-byte secret key (surrounding whitespace ignored).
    pub fn from_hex(secret_hex: &str) -> Result<Self, SigningError> {
        Ok(Self::from_bytes(&unhex::<32>(secret_hex, "secret key")?))
    }

    /// Hex-encoded public key, to publish for verifiers.
    pub fn public_key_hex(&self) -> String {
        hex(self.key.verifying_key().as_bytes())
    }

    pub fn key_id(&self) -> String {
        key_id(self.key.verifying_key().as_bytes())
    }

    /// Sign a record. Refuses a record whose contents no longer match its results hash.
    pub fn sign(
        &self,
        record: &ExperimentRecord,
        signer: &str,
        signed_at: &str,
    ) -> Result<RecordSignature, SigningError> {
        let recomputed = results_hash(record);
        if recomputed != record.results_sha256 {
            return Err(err(format!(
                "refusing to sign experiment {}: its results hash {} does not match its contents ({recomputed})",
                record.experiment_id, record.results_sha256
            )));
        }
        if signer.trim().is_empty() {
            return Err(err("the signer name must not be empty"));
        }
        let statement = statement_for(record, signer.trim(), signed_at);
        let sig = self.key.sign(&canonical(&statement)?);
        Ok(RecordSignature {
            statement,
            algorithm: "ed25519".into(),
            public_key: self.public_key_hex(),
            key_id: self.key_id(),
            signature: hex(&sig.to_bytes()),
        })
    }
}

fn statement_for(record: &ExperimentRecord, signer: &str, signed_at: &str) -> SignedStatement {
    SignedStatement {
        scheme: SIGNATURE_SCHEME.into(),
        experiment_id: record.experiment_id.clone(),
        results_sha256: record.results_sha256.clone(),
        dataset_sha256: record.dataset_sha256.clone(),
        engine_version: record.engine_version.clone(),
        signer: signer.into(),
        signed_at: signed_at.into(),
    }
}

/// The bytes that are signed: compact JSON of the statement.
pub fn canonical(statement: &SignedStatement) -> Result<Vec<u8>, SigningError> {
    serde_json::to_vec(statement).map_err(|e| err(e.to_string()))
}

/// Check that a signature is valid, matches this record and the record is
/// intact. `trusted_keys` are hex public keys or key ids; leave it empty to
/// check the signature without deciding trust (`trusted` is then `None`).
pub fn verify_record(
    record: &ExperimentRecord,
    sig: &RecordSignature,
    trusted_keys: &[String],
) -> SignatureCheck {
    let mut problems = Vec::new();
    let recomputed = results_hash(record);
    let record_intact = recomputed == record.results_sha256;
    if !record_intact {
        problems.push(format!(
            "the record was changed after it was produced: results hash {} recomputes as {recomputed}",
            record.results_sha256
        ));
    }
    let st = &sig.statement;
    let mut statement_matches = st.scheme == SIGNATURE_SCHEME;
    if !statement_matches {
        problems.push(format!("unknown signature scheme '{}'", st.scheme));
    }
    for (field, signed, actual) in [
        ("experiment id", &st.experiment_id, &record.experiment_id),
        ("results hash", &st.results_sha256, &record.results_sha256),
        ("dataset hash", &st.dataset_sha256, &record.dataset_sha256),
        ("engine version", &st.engine_version, &record.engine_version),
    ] {
        if signed != actual {
            statement_matches = false;
            problems.push(format!(
                "the signature is for a different record: signed {field} {signed}, record has {actual}"
            ));
        }
    }
    let signature_valid = match check_signature(sig) {
        Ok(()) => true,
        Err(e) => {
            problems.push(e.0);
            false
        }
    };
    let trusted = if trusted_keys.is_empty() {
        None
    } else {
        let pk = sig.public_key.trim().to_ascii_lowercase();
        let ok = trusted_keys.iter().any(|t| {
            let t = t.trim().to_ascii_lowercase();
            t == pk || t == sig.key_id
        });
        if !ok {
            problems.push(format!(
                "key {} is not one of the {} trusted key(s)",
                sig.key_id,
                trusted_keys.len()
            ));
        }
        Some(ok)
    };
    SignatureCheck {
        record_intact,
        statement_matches,
        signature_valid,
        trusted,
        key_id: sig.key_id.clone(),
        signer: st.signer.clone(),
        signed_at: st.signed_at.clone(),
        valid: record_intact && statement_matches && signature_valid && trusted != Some(false),
        problems,
    }
}

/// Check the signature itself against its embedded public key and key id.
pub fn check_signature(sig: &RecordSignature) -> Result<(), SigningError> {
    if sig.algorithm != "ed25519" {
        return Err(err(format!("unsupported algorithm '{}'", sig.algorithm)));
    }
    let pk_bytes = unhex::<32>(&sig.public_key.to_ascii_lowercase(), "public key")?;
    if key_id(&pk_bytes) != sig.key_id {
        return Err(err(format!(
            "key id {} does not belong to the embedded public key ({})",
            sig.key_id,
            key_id(&pk_bytes)
        )));
    }
    let pk = VerifyingKey::from_bytes(&pk_bytes).map_err(|_| err("invalid Ed25519 public key"))?;
    let s = Signature::from_bytes(&unhex::<64>(
        &sig.signature.to_ascii_lowercase(),
        "signature",
    )?);
    pk.verify(&canonical(&sig.statement)?, &s)
        .map_err(|_| err("the signature does not match the signed statement"))
}

/// Format seconds since the Unix epoch as an RFC 3339 UTC time
/// (`YYYY-MM-DDTHH:MM:SSZ`), without a date library.
pub fn rfc3339_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{default_config, run_pipeline};
    use rustclinica_data::read_csv;

    fn record() -> ExperimentRecord {
        let csv = crate::sample::generate();
        let (d, _) = read_csv(&csv, &Default::default()).unwrap();
        let cfg = default_config(&d);
        run_pipeline(&csv, &cfg).unwrap()
    }

    #[test]
    fn sign_and_verify_round_trip_and_tamper_detection() {
        let rec = record();
        let signer = RecordSigner::from_bytes(&[7u8; 32]);
        let sig = signer
            .sign(&rec, "Test signer", "2026-12-12T00:00:00Z")
            .unwrap();
        assert_eq!(sig.key_id.len(), 16);
        let ok = verify_record(&rec, &sig, &[]);
        assert!(ok.valid && ok.signature_valid && ok.record_intact && ok.statement_matches);
        assert_eq!(ok.trusted, None);

        // Trusted by key id and by public key; untrusted otherwise.
        assert_eq!(
            verify_record(&rec, &sig, std::slice::from_ref(&sig.key_id)).trusted,
            Some(true)
        );
        assert!(verify_record(&rec, &sig, &[signer.public_key_hex()]).valid);
        let other = RecordSigner::from_bytes(&[9u8; 32]);
        let untrusted = verify_record(&rec, &sig, &[other.key_id()]);
        assert_eq!(untrusted.trusted, Some(false));
        assert!(!untrusted.valid);

        // Changing the signed statement breaks the signature.
        let mut forged = sig.clone();
        forged.statement.signer = "Someone else".into();
        let c = verify_record(&rec, &forged, &[]);
        assert!(!c.signature_valid && !c.valid);

        // A signature moved to another record does not match it.
        let mut rec2 = rec.clone();
        rec2.test_evaluation.brier += 0.01;
        rec2.results_sha256 = results_hash(&rec2);
        let c = verify_record(&rec2, &sig, &[]);
        assert!(c.signature_valid && !c.statement_matches && !c.valid);

        // A changed record fails its integrity check, and cannot be signed.
        let mut tampered = rec.clone();
        tampered.test_evaluation.brier += 0.01;
        assert!(!verify_record(&tampered, &sig, &[]).record_intact);
        assert!(signer.sign(&tampered, "x", "t").is_err());

        // A swapped public key with the original key id is caught.
        let mut swapped = sig.clone();
        swapped.public_key = other.public_key_hex();
        assert!(!verify_record(&rec, &swapped, &[]).signature_valid);
    }

    #[test]
    fn signing_is_deterministic_and_keys_round_trip() {
        let rec = record();
        let a = RecordSigner::from_hex(&"0b".repeat(32)).unwrap();
        let b = RecordSigner::from_bytes(&[0x0b; 32]);
        assert_eq!(a.public_key_hex(), b.public_key_hex());
        let s1 = a.sign(&rec, "x", "2026-01-01T00:00:00Z").unwrap();
        let s2 = b.sign(&rec, "x", "2026-01-01T00:00:00Z").unwrap();
        assert_eq!(s1, s2);
        assert!(RecordSigner::from_hex("abc").is_err());
        let json = serde_json::to_string(&s1).unwrap();
        let back: RecordSignature = serde_json::from_str(&json).unwrap();
        assert!(verify_record(&rec, &back, &[]).valid);
    }

    #[test]
    fn rfc3339_known_values() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339_utc(1_797_120_000), "2026-12-13T00:00:00Z");
        assert_eq!(rfc3339_utc(1_797_120_000 + 3_723), "2026-12-13T01:02:03Z");
    }
}
