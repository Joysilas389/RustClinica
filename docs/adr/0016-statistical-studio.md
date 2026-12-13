# ADR 0016: Statistical Studio

* Status: accepted
* Date: 2026-12-13
* Progress: all six parts delivered: part 1 (descriptives and tests), part 2 (regression), part 3 (survival), part 4 (diagnostic accuracy and agreement), part 5 (sample size and power) and part 6 (statistical signal processing)

## Context

Clinical research needs inferential statistics as much as prediction: a baseline table, group
comparisons, associations and correlations, reported with estimates, intervals and effect sizes,
and adjusted for multiple comparisons. The engine had descriptive statistics only. Researchers also
need tables and figures they can put straight into a manuscript.

## Decision

* A new crate, `rustclinica-stats`, implements distributions, tests, Table 1 and serialisable
  analysis plans in pure Rust, using libm for determinism. It has no Python and no other
  statistics library at runtime.
* Every test is checked against SciPy and statsmodels. A development-only script produces the
  reference values, which are committed as Rust constants.
* A plan (`AnalysisPlan`) is data, not code. The same JSON runs from Rust, the CLI, REST and the
  browser. One adjustment covers every p-value in the plan except Table 1's, which are descriptive.
* Automatic test choice is allowed, but it is always disclosed with its evidence in the GlassBox
  step's warnings.
* A failed analysis is reported as "Not computed" with its reason. It never aborts the plan and is
  never silently dropped.
* The report has a content-derived `report_id` and a `results_sha256` that excludes timings, as
  experiments do.
* Tables are rendered in Rust: Markdown, HTML, LaTeX and CSV. Figures are rendered by the web app
  from engine results and export as inlined SVG or as PNG with a pHYs chunk at 300 or 600 dpi.
  Exporting a figure computes nothing new.
* The Studio is delivered in parts. Each part ships end to end (engine, CLI, API, web, docs, tests)
  and is merged when complete:
  1. descriptives and tests (this ADR)
  2. regression
  3. survival
  4. diagnostic accuracy and agreement
  5. sample size and power
  6. statistical signal processing

## Consequences

* Users get one consistent, auditable statistics surface, and its numbers match the reference
  implementations.
* Adding a test means adding a reference value, a GlassBox marker and an `AnalysisSpec` variant.
  The variant is a breaking change to the plan schema only if an existing field changes.
* p-values that underflow double precision are reported as `< 1e-300`.
