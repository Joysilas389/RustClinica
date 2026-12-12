# ADR 0001: Rust workspace with layered crates

* Status: accepted (2026-12-12)

## Context
The repository was empty. The platform must be Rust-native at its computational core, extensible to
many workspaces, and must not grow empty placeholder modules.

## Decision
A single Cargo workspace under `crates/`, layered strictly: `core` → `glassbox` → `data`/`quality`/
`features`/`ml` → `explainability` → `engine` → bindings (`wasm`, `cli`, later `api`). Crates may depend only on
layers below them. A crate is created only when it has working, tested functionality and an entry in
`docs/INTERFACES.md`. The frontend lives in `apps/web`.

## Consequences
Clear ownership and no cyclic dependencies; one execution path (`engine`) for every front end. Adding a
capability means adding a crate below `engine` and a pipeline step, not a parallel implementation.
