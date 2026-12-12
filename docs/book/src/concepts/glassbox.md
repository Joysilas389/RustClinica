# GlassBox execution records

GlassBox is RustClinica's answer to the question "what exactly did the software do?". Every
pipeline step produces a `StepRecord` with:

* `purpose`: why the step exists, in plain language
* `method`: the algorithm, with formulas where relevant
* `implementation`: the Rust function and **the exact source code that ran**, embedded at compile time
* `parameters`: the settings used
* `input` and `output`: row and column counts
* `artifacts`: fitted statistics such as imputation values, coefficients, trees or per-fold results
* `value_changes` and `excluded_rows`: layer-2 provenance
* `warnings`: problems detected during this run (for example overfitting or non-convergence)
* `limitations`: known caveats of the method

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/05_explain_glassbox.rs:glassbox}}
```

The embedded source comes from `// @glassbox:begin name` / `// @glassbox:end name` markers in the
engine. A test fails if any step references source that cannot be found, so the record can never
point to code that does not exist.
