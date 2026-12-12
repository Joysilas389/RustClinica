# ADR 0012: A domain-level `rustclinica` crate and a tested documentation site

* Status: accepted (2026-12-12)

## Context
Users asked for full documentation and tutorials on how to use RustClinica from code. Until now the
only Rust entry point was `rustclinica-engine`'s `PipelineConfig` and `run_pipeline`, which expose
every field at once and say little about the clinical workflow. RustClinica is a domain framework
for clinical prediction research, so its documentation should teach that workflow (outcome,
plausibility, leakage-safe evaluation, uncertainty, fairness, reproducibility), not generic ML.

## Decision
* **`rustclinica` crate.** A thin, domain-level facade: `Study` (load data, confirm the outcome and
  features, set rules and the split), `Model` (literature-based model constructors), `Experiment`
  (metrics with intervals, explanations, fairness, GlassBox, hashes) and `Comparison`. It only
  edits a `PipelineConfig` and wraps an `ExperimentRecord`, so it adds no computation and records
  stay identical to those from the CLI, API and browser. All lower crates are re-exported.
* **mdBook site** in `docs/book`, organised as getting started, concepts, seven tutorials, guides
  and reference. Tutorial code is included from `crates/rustclinica/examples` with anchors, and
  shown output is copied from real runs, so the text cannot drift from code that compiles.
* **CI** runs every example, builds the book (failing on warnings or missing includes) and builds
  rustdoc with `-D warnings`. **Pages** publishes the book at `/docs/` and rustdoc at `/api/`.
* The CLI binary keeps its `rustclinica` name but is excluded from rustdoc, where the library owns
  that name.

## Consequences
* A change to an example's output must be reflected in the tutorial text; CI checks the examples
  run, not that printed numbers match the prose.
* mdBook is a documentation-only dependency, downloaded as a pinned release in CI.
