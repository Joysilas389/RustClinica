import { useRef, useState } from 'react';
import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine, parseRecord, recordJson } from '../../lib/engine';
import { EmptyState, PageHeader } from '../../components/ui';
import { download, fmt, shortHash } from '../../lib/format';
import type { HistoryEntry } from '../../lib/types';
import { modelLabel } from '../../lib/models';
import SignaturePanel from '../../components/SignaturePanel';

interface Outcome {
  ok: boolean;
  text: string;
}

export default function Experiments() {
  const { record, history, dataset, inspection, setRecord, setConfig, removeHistory, openStored, clearStored, keepOwn, setKeepOwn } = useStore();
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [busy, setBusy] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);

  const reproduce = (h: HistoryEntry) => {
    if (!dataset || !inspection) {
      setOutcome({ ok: false, text: 'Load the dataset this experiment used first (Data Studio).' });
      return;
    }
    if (inspection.dataset_sha256 !== h.dataset_sha256) {
      setOutcome({ ok: false, text: `The loaded dataset (${shortHash(inspection.dataset_sha256)}) is not the one this experiment used (${shortHash(h.dataset_sha256)}).` });
      return;
    }
    setBusy(true);
    setTimeout(() => {
      try {
        const r = engine.run(dataset.data, h.config);
        const same = r.results_sha256 === h.results_sha256;
        setOutcome({
          ok: same,
          text: same
            ? `Reproduced exactly: results hash ${shortHash(r.results_sha256)} matches the original.`
            : `Results differ: original ${shortHash(h.results_sha256)}, re-run ${shortHash(r.results_sha256)}. Check the engine version.`,
        });
        setRecord(r);
      } catch (e) {
        setOutcome({ ok: false, text: String(e) });
      } finally {
        setBusy(false);
      }
    }, 20);
  };

  const open = async (h: HistoryEntry) => {
    const problem = await openStored(h.experiment_id);
    setOutcome(
      problem
        ? { ok: false, text: problem }
        : { ok: true, text: `Opened ${modelLabel(h.model)} experiment ${shortHash(h.experiment_id)}; integrity check passed. Results, explanations, fairness and GlassBox now show this experiment.` },
    );
  };

  const importRecord = async (f?: File) => {
    if (!f) return;
    try {
      const text = await f.text();
      const r = parseRecord(text);
      if (!r.trace || !r.results_sha256) throw new Error('not an experiment record');
      const check = engine.checkRecord(text);
      if (!check.intact) throw new Error(`its contents do not match its results hash (${shortHash(check.results_sha256)} recorded, ${shortHash(check.recomputed)} recomputed); it may have been edited`);
      setRecord(r);
      setConfig(r.config);
      setOutcome({ ok: true, text: `Loaded record ${shortHash(r.experiment_id)} for inspection; integrity check passed. To verify the results themselves, load its dataset and press Reproduce.` });
    } catch (e) {
      setOutcome({ ok: false, text: `Could not read experiment record: ${e instanceof Error ? e.message : e}` });
    }
  };

  const verifyCurrent = () => {
    if (!record || !dataset) return;
    setBusy(true);
    setTimeout(() => {
      try {
        const rep = engine.reproduce(dataset.data, record);
        setOutcome({
          ok: rep.reproduced,
          text: rep.reproduced
            ? `Reproduced exactly: ${shortHash(rep.reproduced_results_sha256)}.`
            : `Not reproduced. Dataset matches: ${rep.dataset_matches}; engine version matches: ${rep.engine_version_matches}; original ${shortHash(rep.original_results_sha256)}, re-run ${shortHash(rep.reproduced_results_sha256)}.`,
        });
      } catch (e) {
        setOutcome({ ok: false, text: String(e) });
      } finally {
        setBusy(false);
      }
    }, 20);
  };

  return (
    <>
      <PageHeader
        icon="bi-journal-check"
        title="Experiments"
        subtitle="Experiment tracking and reproducibility. Each record is identified by hashes of its data, configuration and results."
        actions={
          <>
            <button className="btn btn-outline-secondary btn-sm" onClick={() => fileRef.current?.click()}><i className="bi bi-upload me-1" aria-hidden="true" />Open record</button>
            <input ref={fileRef} type="file" accept=".json,application/json" className="d-none" aria-label="Experiment record file" onChange={(e) => importRecord(e.target.files?.[0])} />
          </>
        }
      />
      {outcome && (
        <div className={`alert ${outcome.ok ? 'alert-success' : 'alert-warning'} d-flex gap-2`} role="status">
          <i className={`bi ${outcome.ok ? 'bi-check-circle' : 'bi-exclamation-triangle'}`} aria-hidden="true" />
          <div className="text-break">{outcome.text}</div>
        </div>
      )}
      {record && (
        <div className="card mb-4">
          <div className="card-header fw-semibold">Current experiment</div>
          <div className="card-body">
            <dl className="row small mb-3">
              <dt className="col-sm-3">Experiment ID</dt><dd className="col-sm-9"><code className="text-break">{record.experiment_id}</code></dd>
              <dt className="col-sm-3">Dataset SHA-256</dt><dd className="col-sm-9"><code className="text-break">{record.dataset_sha256}</code></dd>
              <dt className="col-sm-3">Results SHA-256</dt><dd className="col-sm-9"><code className="text-break">{record.results_sha256}</code></dd>
              <dt className="col-sm-3">Engine</dt><dd className="col-sm-9">rustclinica v{record.engine_version} · record schema v{record.schema_version}</dd>
            </dl>
            <div className="d-flex flex-wrap gap-2">
              <button className="btn btn-primary btn-sm" disabled={!dataset || busy} onClick={verifyCurrent}>
                {busy ? <span className="spinner-border spinner-border-sm me-1" aria-hidden="true" /> : <i className="bi bi-arrow-repeat me-1" aria-hidden="true" />}Reproduce now
              </button>
              <button className="btn btn-outline-secondary btn-sm" onClick={() => download(`rustclinica-experiment-${shortHash(record.experiment_id)}.json`, recordJson(record))}><i className="bi bi-download me-1" aria-hidden="true" />Download full record</button>
              <button className="btn btn-outline-secondary btn-sm" onClick={() => download(`rustclinica-config-${shortHash(record.experiment_id)}.json`, JSON.stringify(record.config, null, 2))}><i className="bi bi-filetype-json me-1" aria-hidden="true" />Download config</button>
              <Link className="btn btn-outline-secondary btn-sm" to="/app/glassbox"><i className="bi bi-eye me-1" aria-hidden="true" />GlassBox</Link>
            </div>
            <p className="small text-body-secondary mt-3 mb-0">
              To reproduce outside the browser: <code>cargo run -p rustclinica-cli -- reproduce data.csv record.json</code> (or a <code>.parquet</code> file). The engine uses
              a platform-independent maths library, so native and WebAssembly runs give identical results hashes.
            </p>
          </div>
        </div>
      )}
      {record && <SignaturePanel record={record} />}
      {history.length === 0 ? (
        <EmptyState icon="bi-journal" title="No experiments recorded in this browser" to="/app/experiment" cta="Design an experiment" />
      ) : (
        <div className="card">
          <div className="card-header fw-semibold">History (stored in this browser)</div>
          <div className="card-body small border-bottom">
            <p className="mb-2">
              Full records (results, explanations, GlassBox) are kept in this browser so you can reopen them after a reload, and the latest one reopens automatically. They
              never leave this device, and each is integrity-checked in Rust when opened. Records from the synthetic sample are always kept. Records from your own data
              include patient-level predictions and a preview of the first rows, so they are kept only if you allow it.
            </p>
            <div className="d-flex flex-wrap gap-3 align-items-center">
              <div className="form-check form-switch mb-0">
                <input id="keepOwn" className="form-check-input" type="checkbox" role="switch" checked={keepOwn} onChange={(e) => setKeepOwn(e.target.checked)} />
                <label className="form-check-label" htmlFor="keepOwn">Keep full records for my own data on this device</label>
              </div>
              <button className="btn btn-sm btn-outline-danger" disabled={!history.some((h) => h.stored)} onClick={() => clearStored().then(() => setOutcome({ ok: true, text: 'All stored records were deleted from this browser.' }))}>
                <i className="bi bi-trash me-1" aria-hidden="true" />Delete all stored records
              </button>
            </div>
          </div>
          <div className="table-responsive">
            <table className="table table-sm align-middle mb-0 data-table">
              <thead><tr><th scope="col">When</th><th scope="col">Dataset</th><th scope="col">Model</th><th scope="col" className="text-end">Test AUROC</th><th scope="col">Results hash</th><th scope="col"><span className="visually-hidden">Actions</span></th></tr></thead>
              <tbody>
                {history.map((h) => (
                  <tr key={h.experiment_id}>
                    <td className="small text-nowrap">{new Date(h.created_at).toLocaleString()}</td>
                    <td className="small text-truncate" style={{ maxWidth: 200 }} title={h.dataset_name}>{h.dataset_name}</td>
                    <td className="small">{modelLabel(h.model)}</td>
                    <td className="text-end">{fmt(h.test_auroc)}</td>
                    <td><code className="small">{shortHash(h.results_sha256)}</code></td>
                    <td className="text-end text-nowrap">
                      {h.stored && (
                        <button className="btn btn-sm btn-primary me-1" disabled={busy || record?.experiment_id === h.experiment_id} onClick={() => open(h)}>
                          {record?.experiment_id === h.experiment_id ? 'Opened' : 'Open'}
                        </button>
                      )}
                      <button className="btn btn-sm btn-outline-primary me-1" disabled={busy} onClick={() => reproduce(h)}>Reproduce</button>
                      <button className="btn btn-sm btn-outline-danger" aria-label="Remove from history" onClick={() => removeHistory(h.experiment_id)}><i className="bi bi-trash" aria-hidden="true" /></button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </>
  );
}
