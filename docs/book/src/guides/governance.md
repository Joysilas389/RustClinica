# Security and data governance

RustClinica is research software for developing and evaluating clinical prediction models. It is
not a medical device, has no regulatory clearance, and must not be used to make decisions about
individual patients.

## Design principles

RustClinica is built to make clinicians and researchers **more capable, not more dependent**.

* **The person decides.** The engine computes, measures and explains; it never chooses an outcome,
  approves a model or acts on a patient. Outcome, features and plausibility rules are confirmed by
  a person, and every suggestion is labelled as a suggestion.
* **Show the working.** Every number comes with the GlassBox record of the step and the real Rust
  source that produced it, so a result can be checked rather than trusted.
* **Show the uncertainty.** Metrics are reported with confidence intervals, calibration and
  subgroup gaps, not as single scores.
* **Nothing changes by itself.** Models are never retrained, replaced or deployed automatically.
  Any change creates a new experiment with a new id; it does not overwrite the old one.
* **A tool among tools.** The same engine is available as a library, a CLI and an authenticated
  REST API, so it can sit inside a wider clinical workflow, including agentic systems, as a
  component whose every call is logged and reproducible, not as a black box that speaks for
  itself.

## Before using real data

* Obtain the approvals your institution and jurisdiction require (for example ethics committee or
  IRB approval, data-protection review and a data-sharing agreement) before analysing any
  identifiable or pseudonymised patient data.
* Use the minimum data needed. Remove direct identifiers where you can; mark any remaining record
  identifiers as `id_columns` so they are never used as predictors.
* Prefer running on infrastructure your institution approves. The web app runs entirely in the
  browser (data is never uploaded); the CLI and the `rustclinica` crate run locally.

## Secrets and configuration

* Never commit data, tokens, keys or credentials to a repository. All server settings come from
  environment variables (see [REST API and deployment](rest-api.md)).
* The server stores only SHA-256 hashes of client tokens. Treat the token itself as a secret.
* Signing keys (`rustclinica keygen`) are secrets too: keep them in a private file named by
  `RUSTCLINICA_SIGNING_KEY_FILE`, with a separate offline backup. The web app never handles them.
  `*.key` files are ignored by git in this repository.
* The experiment store contains configurations and metrics, not the dataset, but configurations
  name your columns and records include the dataset's SHA-256 hash. Protect the store accordingly.

## What is recorded

| Artefact | Contains | Does not contain |
|---|---|---|
| Experiment record | configuration, dataset hash, metrics, GlassBox steps, model parameters | rows of patient data |
| Audit log | time, client, role, method, path, status, duration | request bodies, query strings |
| Record signature | experiment id, results and dataset hashes, engine version, signer name, time, public key | any record content beyond those hashes |
| GlassBox step | inputs and outputs summarised (counts, statistics), source code | individual patient rows |

In the web app, full experiment records are kept in the browser's IndexedDB so they survive a
reload. They never leave the device. Records from the synthetic sample are kept automatically;
records from your own data contain patient-level predictions and a preview of the first rows, so
they are kept only after you switch on **Keep full records for my own data on this device**
(Experiments page), and **Delete all stored records** removes them. On shared computers, leave it
off. Every stored or imported record is integrity-checked in Rust before it is shown.

Model parameters can in principle reveal information about training data (for example tree split
thresholds). Review records before sharing them outside the approved research team.

## Reporting

When you publish a model developed with RustClinica, report it following
[TRIPOD+AI](https://www.tripod-statement.org/) (Collins et al., 2024). The experiment record gives
you most of what is needed: the cohort flow (exclusions and their reasons), handling of missing
data, the model specification, performance with intervals and calibration, and subgroup results.
External validation in new patients is required before any claim about clinical usefulness.

## Reporting a vulnerability

See `SECURITY.md` in the repository.
