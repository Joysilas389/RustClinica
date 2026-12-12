# Deploying the server behind TLS

`rustclinica-server` speaks plain HTTP and is meant to listen on `127.0.0.1` only. To reach it from
other machines, put a reverse proxy in front of it that terminates TLS (HTTPS). This guide gives a
complete, tested setup with **nginx** or **Caddy**, a hardened **systemd** service, server tokens
and record signing. The configuration files are in the repository under `deploy/`.

> Running the server is not an authorisation to process patient data. Read
> [Security and data governance](governance.md) and obtain legal, ethical and institutional
> approval before any real data reach it.

## How the pieces fit

```text
client ──HTTPS──▶ nginx or Caddy (:443) ──HTTP──▶ rustclinica-server (127.0.0.1:8080)
                   TLS certificate                  tokens · audit log · store · signing key
```

* The proxy holds the TLS certificate, redirects plain HTTP and adds security headers.
* The server checks bearer tokens, writes the hash-chained audit log, keeps the experiment store
  and signs every experiment it saves.

**The server must run with tokens behind a proxy.** Seen from the server, every proxied request
comes from `127.0.0.1`. To stop an unauthenticated server from being published by accident, a
server without `RUSTCLINICA_TOKENS_FILE` refuses with 403 any request that carries proxy headers
(`Forwarded`, `X-Forwarded-For`, `X-Forwarded-Proto`, `X-Real-IP`). Only `/api/v1/health` stays
open, for monitoring.

## 1. Install and create the service account

```sh
cargo build --release -p rustclinica-api -p rustclinica-cli
sudo install -m 755 target/release/rustclinica-server target/release/rustclinica /usr/local/bin/
sudo useradd --system --home /var/lib/rustclinica --shell /usr/sbin/nologin rustclinica
sudo install -d -m 700 -o rustclinica -g rustclinica /etc/rustclinica
```

## 2. Secrets: tokens and the signing key

Both live in `/etc/rustclinica`, readable only by the service account, and never in a repository.

```sh
# One token per client; the token is shown once, the file keeps only its SHA-256.
rustclinica-server token alice analyst
echo 'alice:analyst:<sha256 from the output>' | sudo tee -a /etc/rustclinica/tokens

# The server's Ed25519 signing key (file mode 600). Publish the printed key id.
sudo -u rustclinica rustclinica keygen /etc/rustclinica/signing.key
sudo chmod 400 /etc/rustclinica/signing.key /etc/rustclinica/tokens
sudo chown rustclinica:rustclinica /etc/rustclinica/tokens
```

The signing key is optional. With it, every experiment the server saves gets a detached signature
from the server (see [tutorial 9](../tutorials/09-signed-records.md)). Give the key id to the people
who will verify records through a channel other than the server itself, for example your
institution's intranet or the study protocol.

## 3. Run the server with systemd

```ini
{{#include ../../../../deploy/systemd/rustclinica.service}}
```

```sh
sudo cp deploy/systemd/rustclinica.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now rustclinica
journalctl -u rustclinica -n 20
# authentication:   1 client token(s)
# record signing:   key 6c46e6fc98c5b93a as "RustClinica server (research group)"
```

`StateDirectory` creates `/var/lib/rustclinica` (mode 700) for the store and the audit log; the
hardening options leave the process no write access anywhere else.

## 4a. TLS with Caddy

Caddy obtains and renews a certificate automatically when the name resolves to the machine and
ports 80 and 443 are reachable.

```text
{{#include ../../../../deploy/caddy/Caddyfile}}
```

```sh
sudo cp deploy/caddy/Caddyfile /etc/caddy/Caddyfile   # then edit the host name
caddy validate --config /etc/caddy/Caddyfile
sudo systemctl reload caddy
```

## 4b. TLS with nginx

Get a certificate first, for example with Certbot (`certbot certonly --webroot` or
`--standalone`), or use one issued by your institution.

```nginx
{{#include ../../../../deploy/nginx/rustclinica.conf}}
```

```sh
sudo cp deploy/nginx/rustclinica.conf /etc/nginx/sites-available/rustclinica
sudo ln -s ../sites-available/rustclinica /etc/nginx/sites-enabled/
sudo nginx -t && sudo systemctl reload nginx
```

The protocol line allows TLS 1.2 and 1.3. For cipher suites, follow your institution's policy or
the Mozilla SSL Configuration Generator's "intermediate" profile. nginx's default access log
records the path and status but not request bodies; the API takes no query strings.

## 5. Check the deployment

```sh
H=https://rustclinica.example.org/api/v1
curl -s $H/health                                          # 200, versions
curl -s -o /dev/null -w '%{http_code}\n' $H/sample         # 401 without a token
curl -s -H "Authorization: Bearer $TOKEN" $H/signing-key   # the key id you published
curl -sI http://rustclinica.example.org/api/v1/health      # 301 to https
curl -sI $H/health | grep -i strict-transport-security
sudo -u rustclinica rustclinica-server audit-verify /var/lib/rustclinica/audit.jsonl
```

This setup was tested end to end with nginx 1.24 and Caddy 2.10: TLS 1.3 to the proxy, the HTTP
redirect, the security headers, 401 without a token, a run saved and signed through the proxy, the
403 from a server started without tokens, and an intact audit chain afterwards.

## Operations checklist

* Renew certificates automatically (Caddy does; for Certbot, check its timer) and monitor expiry.
* Back up `/var/lib/rustclinica` (store, signatures and audit log together) and keep the signing
  key's backup separate and offline.
* Run `audit-verify` routinely and after any incident.
* Rotate a token by issuing a new one and deleting the old line. Rotate the signing key by creating
  a new key, publishing the new key id with a start date, and keeping the old key id published for
  verifying older records.
* Patch the operating system, the proxy and RustClinica; rebuild from a reviewed commit.
* Restrict who can reach port 443 (VPN or firewall) when the server is for one research group.
