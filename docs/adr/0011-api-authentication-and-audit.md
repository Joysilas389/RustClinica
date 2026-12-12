# ADR 0011: Token authentication, roles and a hash-chained audit log for the API

* Status: accepted (2026-12-12)

## Context
ADR 0006 required authentication, access control and audit logging before the REST API is exposed
beyond one machine. The master prompt requires credentials to come from configuration, never the
repository, and auditable handling of clinical data.

## Decision
* **Tokens:** random 256-bit bearer tokens (`rcl_` + hex) from the operating system's random source.
  The server reads `name:role:sha256(token)` lines from `RUSTCLINICA_TOKENS_FILE`; plain tokens are
  never stored, and a line containing a token instead of a hash is rejected. Incoming tokens are
  hashed and compared against every entry in constant time.
* **Roles:** viewer (GET), analyst (inspect, run, reproduce, save) and admin (delete). `/health` is
  public. 401 for a missing or unknown token, 403 for an insufficient role.
* **Audit:** every routed request is appended to a JSON-lines log with principal, role, method, path
  (no query string), status and duration, plus the previous entry's SHA-256 and its own. Request
  bodies are never logged. If an entry cannot be written the request fails (fail closed), and the
  server refuses to append to a log whose chain is already broken. `audit-verify` checks the chain.
* **Safe default:** without a tokens file the server listens only on loopback addresses.

## Consequences
The API can be shared on a network behind a TLS-terminating reverse proxy. Not covered yet: token
expiry and rotation (edit the file and restart), per-user data isolation in the experiment store,
signed audit entries (the chain detects edits but someone with write access could rebuild it), and
integration with institutional identity providers (OIDC), which belong to the Phase 6 governance work.
