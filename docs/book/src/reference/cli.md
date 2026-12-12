# CLI reference

```text
rustclinica sample [external]                        Print the synthetic sample dataset (CSV); `external`
                                                     prints a second hospital's cohort for validation
rustclinica inspect <data>                           Profile + quality report + suggested config (JSON)
rustclinica config <data>                            Print a suggested pipeline config (JSON)
rustclinica run <data> [config.json] [--save]        Run the pipeline, print the experiment record (JSON);
                                                     --save also stores it in the experiment store
rustclinica reproduce <data> <record.json | id>      Re-run a recorded or saved experiment and compare hashes
rustclinica validate <data> <record.json | id>       Externally validate a developed model on new patients (JSON)
rustclinica experiments list                         Saved experiments, newest first
rustclinica experiments show <id>                    Print a saved record (integrity-checked)
rustclinica experiments compare <id> <id>            Configuration and test-metric differences
rustclinica experiments delete <id>                  Remove a saved experiment
rustclinica to-parquet <data.csv> <out.parquet>      Convert a CSV file to Parquet
rustclinica version
```

* `<data>` is a `.csv` or `.parquet` file, chosen by extension.
* `<id>` is a saved experiment id or a unique prefix of at least six hex characters.
* JSON goes to standard output; progress and summaries go to standard error, so output can be
  piped (`rustclinica run data.csv plan.json | jq .test_evaluation`).
* `run` without a configuration file uses the suggested configuration. Always review it first with
  `rustclinica config`.
* `reproduce` prints a report; its `reproduced` field is `true` only when the results hash matches
  (`dataset_matches` and `engine_version_matches` explain a mismatch).

## Environment

| Variable | Default | Meaning |
|---|---|---|
| `RUSTCLINICA_STORE` | `.rustclinica/experiments` | Experiment store directory. |

## Server

The REST server is a separate binary, `rustclinica-server`:

```text
rustclinica-server                          serve (see RUSTCLINICA_* variables)
rustclinica-server token <name> <role>      create a client token (viewer, analyst, admin)
rustclinica-server audit-verify [file]      check the audit log's hash chain
```

See [REST API and deployment](../guides/rest-api.md).
