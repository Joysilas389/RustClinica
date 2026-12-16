# Proteomics and omics in RustClinica

Research software, not a medical device. Use synthetic data, or real data only with the legal,
ethical and institutional authorisation it requires.

* [Methods explained](METHODS_EXPLAINED.md): what each method does, why, its assumptions,
  pitfalls and references.
* [Tutorial: predicting a pregnancy complication from plasma proteomics](../book/src/tutorials/25-omics-proteomics.md),
  backed by `crates/rustclinica/examples/25_omics_proteomics.rs`, which CI runs on every change.
* [v0.2 changelog](CHANGELOG_v0.2.md).
* [ADR 0023](../adr/0023-omics-module.md): design decisions and what is planned.
* Interfaces: the Omics entry in [INTERFACES.md](../INTERFACES.md).

Quick start from the command line:

```sh
rustclinica sample omics > olink.csv
rustclinica sample omics-clinical > clinical.csv
rustclinica omics-spec > spec.json          # edit to suit your study
rustclinica omics olink.csv clinical.csv spec.json > report.json
rustclinica omics-report olink.csv clinical.csv spec.json > report.md
```
