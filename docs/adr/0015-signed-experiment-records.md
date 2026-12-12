# ADR 0015: Signed experiment records

* Status: accepted (2026-12-12)

## Context
`results_sha256` detects any change to a record, but anyone who changes a record can recompute it.
Research governance needs to know who produced or approved a result, and records travel between
the browser, the CLI, the server and collaborators by file.

## Decision
* **Ed25519** (`ed25519-dalek` 2, pure Rust, no default features: works natively and in
  WebAssembly with identical results). Signatures are deterministic.
* **Detached** `RecordSignature {statement, algorithm, public_key, key_id, signature}`. Signing never
  changes the record or its ids, so signed records reproduce exactly and old records stay valid.
* The signed bytes are the compact JSON of `SignedStatement {scheme, experiment_id, results_sha256,
  dataset_sha256, engine_version, signer, signed_at}`: all strings with a fixed field order, so the
  encoding is canonical without a separate canonicalisation scheme. `scheme`
  (`rustclinica.record-signature.v1`) versions the format.
* Signing refuses a record whose results hash does not match its contents.
* `verify_record` reports `record_intact`, `statement_matches`, `signature_valid` and `trusted`
  separately with plain-language problems. Trust is decided only against keys the verifier
  supplies (public keys or 16-hex key ids); without them `trusted` is null rather than assumed.
* Keys: `rustclinica keygen` writes 32 random bytes from the OS as hex to a new file with mode 600
  and refuses to overwrite. Secret keys are read from `RUSTCLINICA_SIGNING_KEY_FILE`; they are never
  accepted by the web app, the API or written to the store. `*.key` is git-ignored.
* Store: `<id>.signatures.json`, one signature per key (a newer one replaces the older), each
  verified before it is kept; deleted with the record.
* Server: with a key configured it signs every experiment it saves; it publishes its public key at
  `/signing-key` and accepts verified signatures from reviewers.

## Consequences
* `signer` and `signed_at` are claims by the key holder, not verified facts; documentation says so.
  Trusted timestamps (RFC 3161) and key revocation lists are possible future work.
* Validation reports are not yet signable; the same scheme can be extended with a `kind`.

## Related: deployment behind TLS
The server stays plain HTTP on loopback; TLS is terminated by nginx or Caddy (tested configurations
in `deploy/`). Because proxied requests appear local, a server without tokens now refuses requests
carrying `Forwarded`, `X-Forwarded-For`, `X-Forwarded-Proto` or `X-Real-IP` (403), except
`/health`.
