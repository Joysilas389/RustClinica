# ADR 0008: A file-backed, integrity-checked experiment store

* Status: accepted (2026-12-12)

## Context
Experiment records lived only in the browser's local storage or in files the user managed by hand.
Phase 1 needs records that persist across sessions and can be listed, reloaded, compared and
reproduced by id from the CLI and the REST API.

## Decision
Add `rustclinica-store`, a directory of plain JSON files: `<id>.record.json` (the full record) and
`<id>.summary.json` (for listing). Writes go to a temporary file and are renamed into place; the
summary is written after the record, so only complete records are listed. Ids must be 64-character
hex digests, which also rules out path traversal. `save` and `load` recompute `results_sha256` and
refuse records that do not match it, so edits made outside the engine are detected. Saving an
identical record again is a no-op; a conflicting record under the same id is refused.

No database is used yet. Plain files need no server or C library, stay readable without
RustClinica, and are enough for one user or one server process.

## Consequences
The store assumes one writer at a time and has no access control of its own: protect the directory
with file-system permissions. The integrity check detects accidental or careless edits; it is not a
signature, so it does not stop someone who recomputes the hash. Signed records, multi-user access
and a SQLite/PostgreSQL backend belong with the governance layer.
