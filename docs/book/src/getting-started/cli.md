# The command line

The `rustclinica` binary runs the full pipeline on a CSV or Parquet file and prints JSON.

```sh
cargo install --path crates/rustclinica-cli      # or: cargo run -p rustclinica-cli -- <command>

rustclinica inspect data.csv > inspection.json   # profile, quality report, suggested plan
rustclinica config data.csv > plan.json          # just the suggested plan: edit it
rustclinica run data.csv plan.json > record.json # run; prints AUROC and hashes to stderr
rustclinica reproduce data.csv record.json       # re-run and compare results hashes
```

Files ending in `.parquet` are read as Apache Parquet. `rustclinica to-parquet data.csv data.parquet`
converts a CSV file.

## Saved experiments

```sh
rustclinica run data.csv plan.json --save         # also store it
rustclinica experiments list                      # newest first
rustclinica experiments compare 4993fd 70ae07     # plan and metric differences
rustclinica reproduce data.csv 4993fd             # reproduce a saved experiment by id prefix
```

Saved experiments go in `.rustclinica/experiments`, or the directory named by `RUSTCLINICA_STORE`.
See the [CLI reference](../reference/cli.md) for every command.
