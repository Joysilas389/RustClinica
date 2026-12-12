import { useRef, useState } from 'react';
import { engine } from '../lib/engine';
import type { ExperimentRecord, SignatureCheck } from '../lib/types';

const TRUSTED_KEY = 'rustclinica.trustedKeys.v1';

function readTrusted(): string {
  try {
    return localStorage.getItem(TRUSTED_KEY) ?? '';
  } catch {
    return '';
  }
}

const split = (s: string) => s.split(/[\s,]+/).map((k) => k.trim().toLowerCase()).filter(Boolean);

function Flag({ ok, label }: { ok: boolean | null; label: string }) {
  const cls = ok === null ? 'text-bg-secondary' : ok ? 'text-bg-success' : 'text-bg-danger';
  const icon = ok === null ? 'bi-dash-circle' : ok ? 'bi-check-circle' : 'bi-x-circle';
  return (
    <span className={`badge ${cls} d-inline-flex align-items-center gap-1`}>
      <i className={`bi ${icon}`} aria-hidden="true" />
      {label}
    </span>
  );
}

/**
 * Check detached Ed25519 signatures against the current record. Verification
 * runs in the Rust engine; the browser never holds a signing key.
 */
export default function SignaturePanel({ record }: { record: ExperimentRecord }) {
  const fileRef = useRef<HTMLInputElement>(null);
  const [trusted, setTrusted] = useState(readTrusted);
  const [checks, setChecks] = useState<SignatureCheck[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const saveTrusted = (v: string) => {
    setTrusted(v);
    try {
      localStorage.setItem(TRUSTED_KEY, v);
    } catch {
      /* storage unavailable: keep for this visit only */
    }
  };

  const check = async (f?: File) => {
    if (!f) return;
    setError(null);
    setChecks(null);
    try {
      const text = await f.text();
      const parsed: unknown = JSON.parse(text);
      const list = Array.isArray(parsed) ? parsed : [parsed];
      if (!list.length) throw new Error('the file holds no signatures');
      setChecks(list.map((s) => engine.verifySignature(record, JSON.stringify(s), split(trusted))));
    } catch (e) {
      setError(`Could not check the signature: ${e instanceof Error ? e.message : e}`);
    } finally {
      if (fileRef.current) fileRef.current.value = '';
    }
  };

  return (
    <div className="card mb-4">
      <div className="card-header fw-semibold d-flex align-items-center gap-2">
        <i className="bi bi-patch-check text-primary" aria-hidden="true" />
        Signatures
      </div>
      <div className="card-body">
        <p className="small text-body-secondary">
          A signature shows <em>who</em> vouched for this exact experiment. Sign with the command line or a RustClinica server
          (<code>rustclinica sign record.json</code>), then check the <code>.sig.json</code> file here. Keys are never handled in the browser.
        </p>
        <div className="row g-2 mb-3">
          <div className="col-md-8">
            <label htmlFor="trustedKeys" className="form-label small fw-semibold">Trusted keys</label>
            <input
              id="trustedKeys"
              className="form-control form-control-sm font-monospace"
              placeholder="key ids or public keys, separated by spaces or commas"
              value={trusted}
              onChange={(e) => saveTrusted(e.target.value)}
            />
            <div className="form-text">Get these from the signer through a separate channel. Without any, trust is not decided.</div>
          </div>
          <div className="col-md-4 d-grid align-self-start">
            <span className="form-label small d-none d-md-block" aria-hidden="true">&nbsp;</span>
            <button className="btn btn-outline-primary btn-sm" onClick={() => fileRef.current?.click()}>
              <i className="bi bi-shield-lock me-1" aria-hidden="true" />
              Check a signature file
            </button>
            <input ref={fileRef} type="file" accept=".json,application/json" className="d-none" aria-label="Signature file" onChange={(e) => check(e.target.files?.[0])} />
          </div>
        </div>
        {error && <div className="alert alert-warning small mb-0" role="status">{error}</div>}
        {checks && (
          <ul className="list-unstyled mb-0 d-grid gap-2" aria-live="polite">
            {checks.map((c, i) => (
              <li key={i} className={`sig-result ${c.valid ? 'ok' : 'bad'}`}>
                <div className="d-flex flex-wrap align-items-center gap-2 mb-1">
                  <strong className="me-1">{c.valid ? 'Valid signature' : 'Signature not accepted'}</strong>
                  <span className="small text-body-secondary">
                    {c.signer} · {c.signed_at} · key <code>{c.key_id}</code>
                  </span>
                </div>
                <div className="d-flex flex-wrap gap-1">
                  <Flag ok={c.record_intact} label="record intact" />
                  <Flag ok={c.statement_matches} label="for this record" />
                  <Flag ok={c.signature_valid} label="signature valid" />
                  <Flag ok={c.trusted} label={c.trusted === null ? 'trust not checked' : c.trusted ? 'trusted key' : 'untrusted key'} />
                </div>
                {c.problems.length > 0 && (
                  <ul className="small mt-2 mb-0 text-break">
                    {c.problems.map((p) => <li key={p}>{p}</li>)}
                  </ul>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
