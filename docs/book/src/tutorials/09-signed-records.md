# 9. Signed experiment records

**Goal:** sign an experiment so that others can check who vouched for it, and check a signature
you receive.

**Program:** `crates/rustclinica/examples/09_signed_records.rs`. Run it with
`cargo run -p rustclinica --example 09_signed_records`.

Every record already carries a `results_sha256`, so any change to it is detected. But anyone can
recompute that hash after changing a record. A signature adds **who**: the holder of an Ed25519
key states that this exact experiment (its id, results hash, dataset hash and engine version) is
theirs, or that they reviewed and approve it. Anyone with the public key can check the statement;
nobody without the secret key can make one.

Signatures are **detached**: a separate small JSON file. Signing never changes the record, its
`experiment_id` or its `results_sha256`, so a signed record still reproduces exactly.

## Keys

Create a key once with the CLI. The secret key goes to a private file (mode 600); the public key
and its short **key id** are what you share.

```sh
rustclinica keygen ~/.config/rustclinica/signing.key
# secret key written to …/signing.key; keep it private and out of version control
# { "algorithm": "ed25519", "key_id": "b57cf9f511ccbe2b", "public_key": "3174a1ab…" }
```

In Rust, load it from the file named by `RUSTCLINICA_SIGNING_KEY_FILE`:

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/09_signed_records.rs:key}}
```

## Sign

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/09_signed_records.rs:sign}}
```

```json
{
  "statement": {
    "scheme": "rustclinica.record-signature.v1",
    "experiment_id": "c9a16f6acd823cc01682d3560e644476232f2a6d2c13c0f5bd3a2e6654848c5d",
    "results_sha256": "40b7b89d576b18fb354ba699eb4832e95a930e1af3c6c3185994438519b34f0b",
    "dataset_sha256": "2813cd033d24f4c105a3410a9d02bf44ec1fc49c5f189f9caebd7d3a6ff8db04",
    "engine_version": "0.2.0",
    "signer": "Tutorial reader",
    "signed_at": "2026-12-12T09:00:00Z"
  },
  "algorithm": "ed25519",
  "public_key": "197f6b23e16c8532c6abc838facd5ea789be0c76b2920334039bfa8b3d368d61",
  "key_id": "b600306cfa76723f",
  "signature": "6581fed7…"
}
```

The signed bytes are the compact JSON of `statement`. `signer` and `signed_at` are the signer's
own words: the signature proves the key holder wrote them, not that they are true.

## Verify

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/09_signed_records.rs:verify}}
```

```text
valid: true  intact: true  matches: true  signature: true  trusted: Some(true)
```

Verification reports four checks separately:

| Check | Fails when |
|---|---|
| `record_intact` | the record was changed after it was produced |
| `statement_matches` | the signature belongs to a different experiment |
| `signature_valid` | the statement was edited, or the signature or key was swapped |
| `trusted` | the key is not one you trust (`None` when you gave no trusted keys) |

**Trust is your decision.** A valid signature from an unknown key proves only that someone with
that key signed it. Get key ids from the signer through a separate channel (a protocol document,
your institution's directory) and pass them as trusted keys.

## A changed record fails

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/09_signed_records.rs:tamper}}
```

```text
after a change: valid = false
  - the record was changed after it was produced: results hash 40b7b89d… recomputes as 50961e67…
```

## From the command line

```sh
export RUSTCLINICA_SIGNING_KEY_FILE=~/.config/rustclinica/signing.key
export RUSTCLINICA_SIGNER="Dr A. Researcher, Example Hospital"

rustclinica sign record.json > record.sig.json        # a record file
rustclinica sign c9a16f6acd82                         # a saved experiment: kept in the store too
rustclinica verify record.json record.sig.json --trusted-key b57cf9f511ccbe2b
# VALID   key b57cf9f511ccbe2b "Dr A. Researcher, Example Hospital" at 2026-12-12T22:09:00Z (trusted)
rustclinica verify c9a16f6acd82 --trusted-key b57cf9f511ccbe2b   # every signature in the store
```

`verify` exits with a non-zero status unless every check passes, so it can gate a script. A
saved experiment can carry several signatures, one per key: for example the analyst's, then a
reviewer's.

## On the server and in the browser

* A server started with `RUSTCLINICA_SIGNING_KEY_FILE` signs every experiment it saves.
  `GET /api/v1/signing-key` shows its key id, `GET /api/v1/experiments/{id}/signatures` lists
  signatures, and reviewers can add their own with `POST` to the same path. See
  [Deploying the server behind TLS](../guides/deployment-tls.md).
* The web app checks signatures but never signs: on **Experiments**, enter trusted key ids and
  choose a `.sig.json` file. Secret keys never enter the browser.
