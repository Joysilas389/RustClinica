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
* RustClinica v0.1 (including `rustclinica-server`, which binds to localhost by default) has no
  authentication, access control or audit storage: it is not suitable for
  multi-user or production deployment yet. These are planned for the server deployment (Phase 6).
