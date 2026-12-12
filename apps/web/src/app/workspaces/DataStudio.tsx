import { useRef, useState } from 'react';
import { useStore } from '../../lib/store';
import type { DataInput } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import { Histogram } from '../../components/charts';
import { fmt, shortHash } from '../../lib/format';

const MAX_BYTES = 50 * 1024 * 1024;

export default function DataStudio() {
  const { engineState, dataset, inspection, loadSample, loadData } = useStore();
  const input = useRef<HTMLInputElement>(null);
  const [fileError, setFileError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const onFile = async (f: File | undefined) => {
    setFileError(null);
    if (!f) return;
    if (f.size > MAX_BYTES) {
      setFileError('Files over 50 MB are not supported in the browser demo.');
      return;
    }
    setLoading(true);
    const data: DataInput = /\.parquet$/i.test(f.name)
      ? { kind: 'parquet', bytes: new Uint8Array(await f.arrayBuffer()) }
      : { kind: 'csv', text: await f.text() };
    setTimeout(() => {
      loadData(f.name, data);
      setLoading(false);
    }, 20);
  };

  const actions = (
    <>
      <button className="btn btn-outline-primary" disabled={engineState !== 'ready'} onClick={loadSample}>
        <i className="bi bi-lightning-charge me-1" aria-hidden="true" />
        Synthetic sample
      </button>
      <button className="btn btn-primary" disabled={engineState !== 'ready' || loading} onClick={() => input.current?.click()}>
        {loading ? <span className="spinner-border spinner-border-sm me-1" aria-hidden="true" /> : <i className="bi bi-upload me-1" aria-hidden="true" />}
        Import CSV or Parquet
      </button>
      <input ref={input} type="file" accept=".csv,text/csv,.parquet" className="d-none" aria-label="CSV or Parquet file" onChange={(e) => onFile(e.target.files?.[0])} />
    </>
  );

  return (
    <>
      <PageHeader icon="bi-database" title="Clinical Data Studio" subtitle="Import, profile and explore a dataset. The original data (Layer 1) is never modified." actions={actions} />
      {fileError && <div className="alert alert-warning">{fileError}</div>}
      <div className="alert alert-light border small d-flex gap-2">
        <i className="bi bi-shield-lock text-primary" aria-hidden="true" />
        <div>
          Files are read and processed locally in your browser. Only use data you are authorised to analyse; do not load identifiable
          patient data into a public demo.
        </div>
      </div>
      {!inspection || !dataset ? (
        <EmptyState icon="bi-table" title="No dataset loaded">
          Import a CSV with a header row or an Apache Parquet file, or load the synthetic deterioration sample. CSV cells that are empty
          or equal to NA, N/A, NaN, NULL, ? or . are treated as missing; Parquet nulls are missing. Parquet files compressed with zstd
          are not supported in the browser; use Snappy, gzip, LZ4, Brotli or no compression.
        </EmptyState>
      ) : (
        <>
          <div className="row g-3 mb-4">
            <div className="col-6 col-lg-3"><Stat label="Rows" value={inspection.profile.rows.toLocaleString()} /></div>
            <div className="col-6 col-lg-3"><Stat label="Columns" value={inspection.profile.columns} /></div>
            <div className="col-6 col-lg-3"><Stat label="Missing cells" value={inspection.profile.missing_cells.toLocaleString()} /></div>
            <div className="col-6 col-lg-3"><Stat label="SHA-256" value={<code className="fs-6">{shortHash(inspection.dataset_sha256)}</code>} hint="content fingerprint" /></div>
          </div>
          <div className="card mb-4">
            <div className="card-header fw-semibold">Columns</div>
            <div className="table-responsive">
              <table className="table table-sm table-hover align-middle mb-0 data-table">
                <thead>
                  <tr>
                    <th scope="col">Column</th>
                    <th scope="col">Type</th>
                    <th scope="col" className="text-end">Missing</th>
                    <th scope="col" className="text-end">Unique</th>
                    <th scope="col" className="text-end">Mean (SD)</th>
                    <th scope="col" className="text-end">Median [IQR]</th>
                    <th scope="col" className="text-end">Range</th>
                    <th scope="col" style={{ minWidth: 160 }}>Distribution</th>
                  </tr>
                </thead>
                <tbody>
                  {inspection.profile.column_profiles.map((c) => (
                    <tr key={c.name}>
                      <th scope="row" className="font-monospace small">{c.name}</th>
                      <td><span className={`badge ${c.kind === 'numeric' ? 'text-bg-primary' : 'text-bg-secondary'}`}>{c.kind}</span></td>
                      <td className="text-end text-nowrap">{c.missing} <span className="text-body-secondary small">({c.missing_pct.toFixed(1)}%)</span></td>
                      <td className="text-end">{c.unique}</td>
                      <td className="text-end text-nowrap">{c.kind === 'numeric' ? `${fmt(c.mean, 2)} (${fmt(c.sd, 2)})` : '—'}</td>
                      <td className="text-end text-nowrap">{c.kind === 'numeric' ? `${fmt(c.median, 2)} [${fmt(c.q1, 2)}, ${fmt(c.q3, 2)}]` : '—'}</td>
                      <td className="text-end text-nowrap">{c.kind === 'numeric' ? `${fmt(c.min, 2)} – ${fmt(c.max, 2)}` : '—'}</td>
                      <td>
                        {c.kind === 'numeric' ? (
                          <div className="mini-chart"><Histogram bins={c.histogram} label={`Histogram of ${c.name}`} /></div>
                        ) : (
                          <div className="small text-truncate" style={{ maxWidth: 220 }} title={c.top_values.map(([v, k]) => `${v}: ${k}`).join(', ')}>
                            {c.top_values.slice(0, 4).map(([v, k]) => `${v} (${k})`).join(' · ')}
                          </div>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
          <div className="card">
            <div className="card-header fw-semibold d-flex justify-content-between">
              <span>Preview</span>
              <span className="small text-body-secondary fw-normal">first {inspection.profile.preview.length} rows · original values</span>
            </div>
            <div className="table-responsive preview-scroll">
              <table className="table table-sm table-striped mb-0 small data-table">
                <thead className="sticky-top">
                  <tr>
                    <th scope="col">Row</th>
                    {inspection.profile.column_profiles.map((c) => <th scope="col" key={c.name} className="font-monospace">{c.name}</th>)}
                  </tr>
                </thead>
                <tbody>
                  {inspection.profile.preview.map(([rid, cells]) => (
                    <tr key={rid}>
                      <td className="text-body-secondary">{rid}</td>
                      {cells.map((v, i) => <td key={i} className={v === '<missing>' ? 'text-danger-emphasis fst-italic' : ''}>{v === '<missing>' ? 'missing' : v}</td>)}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </>
      )}
    </>
  );
}
