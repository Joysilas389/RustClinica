# Changelog

All notable changes are documented here. The format follows Keep a Changelog; versions follow SemVer.

## [0.1.0] - Unreleased

### Added
* Phase 0 architecture report, ADRs 0001–0005 and the shared interface registry.
* Rust workspace: `core`, `glassbox`, `data`, `quality`, `features`, `ml`, `explainability`, `engine`,
  `wasm`, `cli` crates implementing a complete clinical ML workflow with GlassBox execution records.
* Deterministic, platform-independent execution with experiment and results hashes; native and
  WebAssembly runs reproduce identically.
* Synthetic sample dataset with documented generating model and injected quality problems.
* React + TypeScript + Bootstrap 5 web app: animated landing page, Dashboard, Data Studio, Data
  Quality, Experiment Design, Model Evaluation, Explainability, GlassBox, Experiments and Roadmap.
* CI (fmt, clippy, tests, CLI reproduction, WebAssembly build, responsive layout check) and GitHub
  Pages deployment.
