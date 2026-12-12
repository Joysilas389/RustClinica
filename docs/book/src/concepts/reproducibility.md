# Reproducibility

Every experiment record carries two hashes:

* **`experiment_id`** = SHA-256 of the dataset fingerprint, the analysis plan and the engine version.
  It identifies *what was asked*.
* **`results_sha256`** = SHA-256 of every deterministic result: metrics, model parameters,
  predictions and the GlassBox trace without timings. It identifies *what was obtained*.

RustClinica is deterministic by design:

* an in-house, seeded random-number generator (xoshiro256** seeded by SplitMix64),
* transcendental functions from a portable maths library, so x86, ARM and WebAssembly agree bit for bit,
* stable sorting and tie-breaking everywhere.

As a result, the same data, plan and engine version produce the same `results_sha256` natively and
in the browser. `Study::reproduce` (or `rustclinica reproduce`) re-runs a record and compares the hashes.

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/06_reproducibility.rs:reproduce}}
```

The experiment store also re-checks `results_sha256` when saving and loading, so a record edited by
hand is reported as tampered.
