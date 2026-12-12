# Data layers and lineage

RustClinica never edits your data in place. It keeps three layers:

1. **Original data (layer 1)**: the file exactly as loaded. Its SHA-256 is the dataset fingerprint.
2. **Recorded changes (layer 2)**: every value changed and every row excluded by cleaning, each with
   the original value, the new value and the reason.
3. **Model-ready data (layer 3)**: imputed, encoded and scaled matrices, rebuilt from layers 1 and 2
   on every run.

Every row carries its **source row id**, its 1-based position in the original file. Quality issues,
value changes, exclusions and individual predictions all refer to it. So a statement like "row 641:
systolic_bp 0 → missing (outside plausible range 40–300 mmHg)" can always be checked against the
source file.

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/02_data_quality.rs:changes}}
```

The audit trail holds up to 500 value changes per step. The exact total is always kept in
`value_changes_total`.
