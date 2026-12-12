//! Bearer-token authentication with three roles.
//!
//! Tokens are never stored: the tokens file holds one line per client,
//! `name:role:sha256-hex-of-token`, and incoming tokens are hashed and compared
//! in constant time. Create a token with `rustclinica-server token <name> <role>`
//! and keep the printed token in the client's secret store, never in the repository.

use sha2::{Digest, Sha256};

/// What a client may do. Each role includes the ones below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Read saved experiments and the sample dataset.
    Viewer,
    /// Also inspect data, run and reproduce experiments, and save them.
    Analyst,
    /// Also delete saved experiments.
    Admin,
}

impl std::str::FromStr for Role {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "viewer" => Ok(Role::Viewer),
            "analyst" => Ok(Role::Analyst),
            "admin" => Ok(Role::Admin),
            _ => Err(format!("unknown role '{s}' (viewer, analyst or admin)")),
        }
    }
}

/// An authenticated client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub name: String,
    pub role: Role,
}

/// The configured clients.
#[derive(Debug, Clone, Default)]
pub struct TokenRegistry {
    entries: Vec<(String, Role, [u8; 32])>,
}

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Lowercase hex SHA-256 of a token, as written in the tokens file.
pub fn hash_token(token: &str) -> String {
    digest(token).iter().map(|b| format!("{b:02x}")).collect()
}

/// A new random token (256 bits from the operating system).
pub fn new_token() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| format!("no system randomness: {e}"))?;
    Ok(format!(
        "rcl_{}",
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    ))
}

fn ct_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl TokenRegistry {
    /// Parse a tokens file. Blank lines and lines starting with `#` are ignored.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut entries = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split(':').collect();
            let [name, role, hash] = parts[..] else {
                return Err(format!(
                    "tokens file line {}: expected name:role:sha256",
                    n + 1
                ));
            };
            if name.is_empty() {
                return Err(format!("tokens file line {}: empty name", n + 1));
            }
            let role: Role = role
                .parse()
                .map_err(|e| format!("tokens file line {}: {e}", n + 1))?;
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!(
                    "tokens file line {}: the third field must be a 64-character SHA-256 hex digest (not the token itself)",
                    n + 1
                ));
            }
            let mut h = [0u8; 32];
            for (i, chunk) in hash.as_bytes().chunks(2).enumerate() {
                h[i] = u8::from_str_radix(std::str::from_utf8(chunk).unwrap_or("00"), 16)
                    .map_err(|e| format!("tokens file line {}: {e}", n + 1))?;
            }
            entries.push((name.to_string(), role, h));
        }
        Ok(Self { entries })
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The client holding `token`, if any. Every entry is compared, so timing
    /// does not reveal which entry (if any) matched.
    pub fn authenticate(&self, token: &str) -> Option<Principal> {
        let d = digest(token);
        let mut found = None;
        for (name, role, h) in &self.entries {
            if ct_eq(&d, h) && found.is_none() {
                found = Some(Principal {
                    name: name.clone(),
                    role: *role,
                });
            }
        }
        found
    }
}

/// The least role a request needs, or None for public endpoints.
pub fn required_role(method: &axum::http::Method, path: &str) -> Option<Role> {
    use axum::http::Method;
    if path == "/api/v1/health" {
        return None;
    }
    // Checking a signature only reads what the caller sends.
    if path == "/api/v1/signatures/verify" {
        return Some(Role::Viewer);
    }
    Some(match *method {
        Method::DELETE => Role::Admin,
        Method::GET | Method::HEAD => Role::Viewer,
        _ => Role::Analyst,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_authenticate() {
        let t = new_token().unwrap();
        let reg = TokenRegistry::parse(&format!("# clients\nalice:analyst:{}\n\n", hash_token(&t)))
            .unwrap();
        assert_eq!(reg.len(), 1);
        assert_eq!(
            reg.authenticate(&t).unwrap(),
            Principal {
                name: "alice".into(),
                role: Role::Analyst
            }
        );
        assert!(reg.authenticate("rcl_wrong").is_none());
    }

    #[test]
    fn rejects_plain_tokens_and_bad_roles() {
        assert!(TokenRegistry::parse("bob:analyst:rcl_secret")
            .unwrap_err()
            .contains("not the token itself"));
        assert!(TokenRegistry::parse(&format!("bob:root:{}", "a".repeat(64))).is_err());
        assert!(TokenRegistry::parse("just-one-field").is_err());
    }

    #[test]
    fn roles_are_ordered() {
        assert!(Role::Admin > Role::Analyst && Role::Analyst > Role::Viewer);
        use axum::http::Method;
        assert_eq!(required_role(&Method::GET, "/api/v1/health"), None);
        assert_eq!(
            required_role(&Method::POST, "/api/v1/experiments"),
            Some(Role::Analyst)
        );
        assert_eq!(
            required_role(&Method::DELETE, "/api/v1/experiments/abc"),
            Some(Role::Admin)
        );
    }
}
