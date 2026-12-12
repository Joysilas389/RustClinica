# Security policy

## Reporting a vulnerability

Please do not open a public issue for security problems. Use GitHub's private vulnerability reporting
(Security tab → "Report a vulnerability") on this repository. Include steps to reproduce and the
affected version. We aim to acknowledge reports within 7 days.

## Scope and data handling

* The GitHub Pages demo processes data entirely in the browser; nothing is uploaded.
* Do not load identifiable patient data into public demos. Use of clinical data requires appropriate
  legal, ethical and institutional authorisation.
* The repository must never contain secrets, API keys, credentials or real patient data. Configuration
  is supplied through environment variables (see `apps/web/.env.example`).
* `rustclinica-server` supports bearer-token authentication with three roles (viewer, analyst, admin)
  and a hash-chained audit log. Tokens are created with `rustclinica-server token <name> <role>`; only
  their SHA-256 hashes go in the tokens file (`RUSTCLINICA_TOKENS_FILE`), which must be kept out of
  the repository. Without a tokens file the server only listens on a loopback address.
* The server does not terminate TLS: put it behind a reverse proxy that does. The audit log detects
  edits and deletions but is not signed, and the experiment store has no per-user isolation. Treat
  v0.1 as research software, not a production or multi-tenant clinical system.
