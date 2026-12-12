# ADR 0003: Minimal dependencies; small in-house numerics for Phase 1

* Status: accepted (2026-12-12)

## Context
Candidate libraries (Polars, ndarray, faer, Linfa, SmartCore, statrs) are mature but large, and their
WebAssembly support and determinism vary. Phase 1 needs only: CSV parsing, descriptive statistics, a
small SPD solver, logistic regression, CART and metrics.

## Decision
Use `csv`, `serde`, `serde_json`, `thiserror`, `sha2`, `libm`, `web-time`, `wasm-bindgen`. Implement the
Phase 1 numerics in-house (Cholesky solver, IRLS, CART, AUROC, Wilson), each with reference-value or
mathematical-property tests.

## Consequences
Small WebAssembly bundle (~1 MB, ~315 KB gzipped), full control over determinism, and inspectable code for
GlassBox. Revisit when needed: `faer` for larger linear algebra, Polars/Arrow for columnar analytics at scale,
Burn/Candle for deep learning, `statrs` for distributions in the statistics crate.
