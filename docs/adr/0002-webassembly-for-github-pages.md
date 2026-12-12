# ADR 0002: Run the engine as WebAssembly for the GitHub Pages demo

* Status: accepted (2026-12-12)

## Context
The project owner wants progress visible immediately on GitHub Pages, which serves static files only,
so no Rust server can run there. Reimplementing computation in TypeScript would violate the Rust-native
principle and break GlassBox source correspondence.

## Decision
Compile `rustclinica-engine` to `wasm32-unknown-unknown` through `rustclinica-wasm` (wasm-bindgen 0.2.100,
JSON-string interface) and load it in the React app. The CLI and future Axum API use the same engine.

## Consequences
The demo runs real Rust in the browser and data never leaves the device. Crates in the engine's
dependency tree must compile to WebAssembly (no threads, filesystem or OS clock; `web-time` is used for
timings). Very large datasets need the future server deployment.
