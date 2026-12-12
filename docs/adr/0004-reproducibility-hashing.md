# ADR 0004: Deterministic execution and results hashing

* Status: accepted (2026-12-12)

## Context
Experiments must be reproducible months later and the same configuration must give the same answer in
the browser and natively.

## Decision
* Randomness only from `core::rng::Rng` (SplitMix64-seeded xoshiro256**) with the seed in the config.
* Transcendental functions via `core::math` (pure-Rust `libm`), never the platform maths library.
* `serde_json` with `float_roundtrip`, so records reload bit-exactly.
* `experiment_id` = SHA-256(dataset SHA-256, canonical config JSON, engine version);
  `results_sha256` = SHA-256 of the record with timings zeroed.

## Consequences
`verify_reproduction` can prove a re-run reproduced an experiment. Native and WebAssembly hashes match
(tested). Any future parallel or SIMD code must preserve operation order or be marked non-deterministic.
