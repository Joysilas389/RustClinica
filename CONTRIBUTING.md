# Contributing to RustClinica

Thank you for helping. RustClinica handles clinical research workflows, so correctness and
transparency come before features.

## Ground rules

* Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/INTERFACES.md](docs/INTERFACES.md) first.
  New crates or changed public contracts need an interface-registry entry (and an ADR for lasting decisions).
* Computation belongs in Rust crates. The frontend only presents engine output.
* Every computational step must produce a GlassBox `StepRecord`; mark the implementing function with
  `// @glassbox:begin name` / `// @glassbox:end name` and embed the file with `include_str!`.
* Never silently change source data: record each change (`ValueChange`) or exclusion (`RowExclusion`).
* Randomness only through `rustclinica_core::rng::Rng`; transcendental maths through `rustclinica_core::math`.
* Statistical methods need tests against reference values or mathematical properties, not just "it runs".
* Frontend: Bootstrap 5 components and utilities only; layouts must pass `npm run test:layout`.
* Never commit real patient data, secrets or credentials.

## Before opening a pull request

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd apps/web && npm run build:wasm && npm run build
```

Describe what changed, how it was tested, and any limitations. By contributing you agree that your
contribution is licensed under Apache-2.0.
