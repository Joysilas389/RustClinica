# ADR 0007: Parquet ingestion with the pure-Rust `parquet` crate

* Status: accepted (2026-12-12)

## Context
Clinical data is often exported as Apache Parquet. Ingestion must behave identically in the native
engine and in the WebAssembly build that powers the browser demo, so that results hashes reproduce.

## Decision
Read Parquet with the Apache `parquet` crate (Apache-2.0) with default features off and only the
pure-Rust codecs enabled: Snappy, gzip (`flate2` with its Rust backend), LZ4 and Brotli. Zstandard is
left out because its C library does not build for `wasm32-unknown-unknown`, and enabling it natively
only would let a file load on the CLI but fail in the browser. Arrow is not pulled in; rows are read
through the record API and typed into the existing `Dataset` contract (numeric or categorical).
Nested columns and non-UTF-8 binary values are rejected with a clear message.

## Consequences
One reader for every build. The WebAssembly module grows (about 3.5 MB before wasm-bindgen). Users with
zstd-compressed files must re-save them with another codec until a pure-Rust zstd decoder is adopted.
The REST API remains CSV-only in this change.
