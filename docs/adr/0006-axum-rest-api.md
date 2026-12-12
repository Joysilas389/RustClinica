# ADR 0006: Axum for the REST API

* Status: accepted (2026-12-12)

## Context
Institutional deployments need a server path for datasets too large or too sensitive for a browser,
and for integration with other systems. The master prompt lists Tokio and Axum as candidates.

## Decision
Add `rustclinica-api` using Axum 0.8 on Tokio. Handlers are thin: they deserialise the same serde
contracts and call `rustclinica_engine` in `spawn_blocking`. Routes are versioned under `/api/v1`.
The server binds to `127.0.0.1` by default because v0.1 has no authentication.

## Consequences
One engine and one contract across browser, CLI and server (a test asserts identical results hashes).
Authentication, RBAC, audit logging and persistent storage must be added before any network exposure.
(Persistent storage was added in ADR 0008, authentication, roles and audit logging in ADR 0011.)
