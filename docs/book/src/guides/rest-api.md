# REST API and deployment

`rustclinica-server` exposes the same engine over HTTP, for teams that want to call RustClinica
from other tools (R, Python, a notebook or a hospital research platform) without linking Rust.
Every computation still happens in the Rust engine; responses are the same JSON records that the
CLI and the `rustclinica` crate produce.

## Start the server

```sh
cargo run --release -p rustclinica-api --bin rustclinica-server
# experiment store: .rustclinica/experiments
# audit log:        .rustclinica/audit.jsonl
# authentication:   OFF (loopback only)
# rustclinica-server 0.2.0 listening on http://127.0.0.1:8080/api/v1
```

Configuration comes only from environment variables, so nothing secret is ever committed:

| Variable | Default | Meaning |
|---|---|---|
| `RUSTCLINICA_BIND` | `127.0.0.1:8080` | Listen address. |
| `RUSTCLINICA_STORE` | `.rustclinica/experiments` | Experiment store directory. |
| `RUSTCLINICA_TOKENS_FILE` | (unset) | Client tokens file. Without it authentication is off and the server only listens on a loopback address. |
| `RUSTCLINICA_AUDIT_LOG` | `.rustclinica/audit.jsonl` | Hash-chained audit log. |

## Endpoints

All paths start with `/api/v1`.

| Method | Path | Role | Body | Returns |
|---|---|---|---|---|
| GET | `/health` | none | | engine and record-schema versions |
| GET | `/sample` | viewer | | the synthetic sample dataset as CSV |
| POST | `/inspect` | analyst | CSV text, or Parquet bytes with `Content-Type: application/vnd.apache.parquet` | profile, quality report, suggested configuration |
| POST | `/experiments` | analyst | `{csv \| parquet_base64, config?, save?, dataset_name?}` | `ExperimentRecord` (the suggested configuration when `config` is omitted) |
| GET | `/experiments` | viewer | | saved experiment summaries, newest first |
| GET | `/experiments/{id}` | viewer | | a saved record, integrity-checked |
| DELETE | `/experiments/{id}` | admin | | `{ "deleted": "<full id>" }` |
| GET | `/experiments/{a}/compare/{b}` | viewer | | configuration and metric differences |
| POST | `/experiments/reproduce` | analyst | `{csv \| parquet_base64, record}` or `{…, experiment_id}` | reproduction report: hashes match or not |
| GET | `/experiments/{id}/signatures` | viewer | | detached signatures kept with a saved experiment |
| POST | `/experiments/{id}/signatures` | analyst | a `RecordSignature` (from `rustclinica sign`) | `{ "stored": bool }`; refused unless it verifies for this record |
| POST | `/signatures/verify` | viewer | `{record, signature, trusted_keys?}` | `SignatureCheck` |
| GET | `/signing-key` | viewer | | the server's `{algorithm, public_key, key_id, signer}`; 404 without a key |
| POST | `/statistics` | analyst | `{csv \| parquet_base64, config?}` | `StatisticsReport`; Table 1 by the outcome when `config` is omitted ([Statistical Studio](statistics.md)) |
| POST | `/statistics/report` | analyst | same | the report as Markdown (`text/markdown`) |
| POST | `/power` | analyst | `{plan?}` | `PowerReport`; a starting plan of common designs when `plan` is omitted ([tutorial 14](../tutorials/14-power.md)) |
| POST | `/power/report` | analyst | same | the report as Markdown (`text/markdown`) |
| POST | `/experiments/validate` | analyst | `{csv \| parquet_base64, record}` or `{…, experiment_id}` | external validation report for new patients ([tutorial 8](../tutorials/08-external-validation.md)) |

`{id}` accepts a full experiment id or a unique prefix of at least six characters. Request bodies
are limited to 64 MiB. Errors return `{"error": "<message>"}`: 400 for a malformed request,
401 and 403 for authentication, 404 for an unknown experiment, 422 when the data or
configuration cannot be analysed (for example a missing outcome column).

## Examples

```sh
# Inspect a CSV file
curl -s --data-binary @data.csv -H 'Content-Type: text/csv' \
  http://127.0.0.1:8080/api/v1/inspect | jq '.quality.issues | length'

# Run with your plan and save the result
jq -n --rawfile csv data.csv --slurpfile cfg plan.json \
  '{csv: $csv, config: $cfg[0], save: true, dataset_name: "cohort-2024"}' \
  | curl -s -H 'Content-Type: application/json' --data-binary @- \
      http://127.0.0.1:8080/api/v1/experiments | jq '.experiment_id'

# Parquet input for a run
jq -n --arg pq "$(base64 -w0 data.parquet)" '{parquet_base64: $pq}' \
  | curl -s -H 'Content-Type: application/json' --data-binary @- \
      http://127.0.0.1:8080/api/v1/experiments > record.json
```

From Python, without any RustClinica Python package:

```python
import requests
with open("data.csv") as f:
    record = requests.post("http://127.0.0.1:8080/api/v1/experiments",
                           json={"csv": f.read()}).json()
print(record["experiment_id"])
```

## Authentication

Create one token per client and role. The server stores only the token's SHA-256 hash.

```sh
rustclinica-server token alice analyst
# Token for alice (shown once; give it to the client and store it as a secret):
#   rcl_…
# Add this line to the file named by RUSTCLINICA_TOKENS_FILE:
#   alice:analyst:<sha256>
```

Roles are ordered: **viewer** may read (GET), **analyst** may also inspect, run, reproduce and
save, **admin** may also delete. Clients send `Authorization: Bearer <token>`. A missing or
unknown token gets 401, a role that is too low gets 403. `/health` needs no token.

```sh
export RUSTCLINICA_TOKENS_FILE=/etc/rustclinica/tokens
export RUSTCLINICA_BIND=0.0.0.0:8080
rustclinica-server
```

The server refuses to listen on a non-loopback address unless a tokens file is set.

## Audit log

Every request is appended to the audit log: time, client name, role, method, path, status and
duration. Request bodies (your data) and query strings are never logged. Each entry includes the
SHA-256 of the previous one, so editing, deleting or inserting a line breaks the chain. If the log
cannot be written, the request fails rather than going unrecorded.

```sh
rustclinica-server audit-verify
# .rustclinica/audit.jsonl: 42 entries, hash chain intact
```

## Signed records

With `RUSTCLINICA_SIGNING_KEY_FILE` set (create the key with `rustclinica keygen`), the server signs
every experiment it saves with a detached Ed25519 signature, named by `RUSTCLINICA_SIGNER`
(default `rustclinica-server`). Reviewers can sign offline with their own key and upload the
signature. See [tutorial 9](../tutorials/09-signed-records.md).

## Deployment checklist

* Put the server behind a reverse proxy that terminates TLS; the server itself speaks plain HTTP.
  [Deploying the server behind TLS](deployment-tls.md) has tested nginx, Caddy and systemd
  configurations. Without tokens, the server refuses proxied requests (403).
* Keep the tokens file and the store outside the repository, with file permissions limited to the
  service account.
* Back up the store and the audit log together, and run `audit-verify` as part of routine checks.
* Read [Security and data governance](governance.md) before using any real patient data.
