# 6. Saving and reproducing experiments

**Goal:** keep a verifiable record of every experiment, and prove that it can be reproduced.

**Program:** `crates/rustclinica/examples/06_reproducibility.rs`.

## Two hashes

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/06_reproducibility.rs:hashes}}
```

The experiment id fingerprints the inputs (data, plan and engine version). The results hash
fingerprints the outputs. See [Reproducibility](../concepts/reproducibility.md).

## The experiment store

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/06_reproducibility.rs:store}}
```

The store is a directory of JSON files: one full record and one summary per experiment. Records are
readable without RustClinica, and loading re-checks the results hash.

## Reproduce

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/06_reproducibility.rs:reproduce}}
```

```text
reproduced exactly: true
```

The same check is available as `rustclinica reproduce data.csv <id>` and through the REST API.
Archive the record JSON with your study protocol: it contains the full plan, every result and the
GlassBox trace.
