# ADR 0005: Apache License 2.0

* Status: accepted (2026-12-12); the project owner may revisit before external contributions arrive.

## Context
RustClinica is intended as an open-source ecosystem with institutional users. All current dependency
licences are Apache-2.0, MIT, BSL-1.0, Unlicense or Unicode-3.0.

## Decision
License the project under Apache-2.0: permissive, includes an explicit patent grant, and is compatible
with all current dependencies. Contributions are accepted under the same licence (inbound = outbound).

## Consequences
New dependencies must have Apache-2.0-compatible licences; copyleft dependencies need an ADR.
