import { useRef, useState } from 'react';
import { useStore } from '../../lib/store';
import { engine, type DataInput } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import { CalibrationChart, RocChart } from '../../components/charts';
import { download, fmt, pct, shortHash } from '../../lib/format';
import { modelLabel } from '../../lib/models';
import type { ValidationReport } from '../../lib/types';

const MAX_BYTES = 50 * 1024 * 1024;
const EXTERNAL_NAME = 'synthetic_deterioration_external.csv (second synthetic hospital)';
const nextFrame = () => new Promise((r) => setTimeout(r, 30));

function signed(v: number | null | undefined, digits = 2) {
  if (v === null || v === undefined || Number.isNaN(v)) return '–';
  return `${v > 0 ? '+' : ''}${v.toFixed(digits)}`;
}

function Report({ v }: { v: ValidationReport }) {
  const e = v.evaluation;
  const r = v.recalibration;
  const shifted = v.case_mix.features.filter((f) => f.flagged);
  return (
    <>
      <div className="row g-3 mb-4">
        <div className="col-6 col-lg-3">
          <Stat label="Validation AUROC" value={fmt(e.auroc)} hint={e.auroc_ci ? `95% CI ${fmt(e.auroc_ci[0])}–${fmt(e.auroc_ci[1])}` : undefined} />
        </div>
        <div className="col-6 col-lg-3"><Stat label="Calibration slope" value={fmt(e.calibration_slope)} hint="ideal 1" /></div>
        <div className="col-6 col-lg-3"><Stat label="Observed / expected" value={fmt(r.observed_expected_ratio)} hint="events ÷ sum of predicted risks; ideal 1" /></div>
        <div className="col-6 col-lg-3"><Stat label="Patients (outcome)" value={`${e.n} (${pct(e.prevalence)})`} hint={`development ${pct(v.case_mix.development_prevalence)}`} /></div>
      </div>

      {v.warnings.length > 0 && (
        <div className="alert alert-warning small">
          {v.warnings.map((w) => <div key={w}><i className="bi bi-exclamation-triangle me-1" aria-hidden="true" />{w}</div>)}
        </div>
      )}

      <div className="row g-4 mb-4">
        <div className="col-lg-6">
          <div className="card h-100">
            <div className="card-header fw-semibold">Development versus validation</div>
            <div className="table-responsive">
              <table className="table table-sm align-middle mb-0 data-table">
                <thead>
                  <tr>
                    <th scope="col">Metric</th>
                    <th scope="col" className="text-end">Dev. test</th>
                    <th scope="col" className="text-end">Validation</th>
                  </tr>
                </thead>
                <tbody>
                  {v.comparison.map((m) => (
                    <tr key={m.metric}>
                      <th scope="row" className="fw-normal">{m.metric}</th>
                      <td className="text-end">{fmt(m.development)}</td>
                      <td className="text-end fw-semibold">{fmt(m.validation)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="card-footer small text-body-secondary">Sensitivity and specificity at threshold {e.threshold}.</div>
          </div>
        </div>
        <div className="col-lg-6">
          <div className={`card h-100 ${r.recommended ? 'border-warning' : 'border-success-subtle'}`}>
            <div className="card-header fw-semibold">
              <i className={`bi ${r.recommended ? 'bi-exclamation-diamond text-warning' : 'bi-check-circle text-success'} me-1`} aria-hidden="true" />
              Recalibration {r.recommended ? 'suggested' : 'not needed'}
            </div>
            <div className="card-body small">
              <p>{r.note}</p>
              {r.recommended && (
                <p className="mb-0 font-monospace text-break">
                  logit(p<sub>new</sub>) = {fmt(r.intercept)} + {fmt(r.slope)} × logit(p)
                </p>
              )}
            </div>
            <div className="card-footer small text-body-secondary">Shown for review only. The model is never updated automatically.</div>
          </div>
        </div>
      </div>

      <div className="row g-4 mb-4">
        <div className="col-md-6">
          <div className="card h-100">
            <div className="card-header fw-semibold">Calibration in the validation cohort</div>
            <div className="card-body"><CalibrationChart bins={e.calibration_bins} label="Observed outcome rate against mean predicted risk by decile in the validation cohort" /></div>
          </div>
        </div>
        <div className="col-md-6">
          <div className="card h-100">
            <div className="card-header fw-semibold">ROC curve in the validation cohort</div>
            <div className="card-body"><RocChart points={e.roc_curve} label="ROC curve in the validation cohort" /></div>
          </div>
        </div>
      </div>

      <div className="card mb-4">
        <div className="card-header d-flex flex-wrap justify-content-between gap-2">
          <span className="fw-semibold">Case mix compared with development</span>
          <span className={`badge ${shifted.length ? 'text-bg-warning' : 'text-bg-success'}`}>
            {shifted.length ? `${shifted.length} feature${shifted.length > 1 ? 's' : ''} shifted` : 'No shift above threshold'}
          </span>
        </div>
        <div className="table-responsive">
          <table className="table table-sm align-middle mb-0 data-table">
            <thead>
              <tr>
                <th scope="col">Feature</th>
                <th scope="col" className="text-end">Median (dev → val)</th>
                <th scope="col" className="text-end">Missing (dev → val)</th>
                <th scope="col" className="text-end">Difference</th>
                <th scope="col">Note</th>
              </tr>
            </thead>
            <tbody>
              {v.case_mix.features.map((f) => (
                <tr key={f.feature}>
                  <th scope="row" className="fw-normal text-nowrap font-monospace">
                    {f.flagged && <i className="bi bi-exclamation-triangle-fill text-warning me-1" aria-label="Shifted" />}
                    {f.feature}
                  </th>
                  <td className="text-end text-nowrap">{f.kind === 'numeric' ? `${fmt(f.development_median, 2)} → ${fmt(f.validation_median, 2)}` : '–'}</td>
                  <td className="text-end text-nowrap">{pct(f.development_missing, 0)} → {pct(f.validation_missing, 0)}</td>
                  <td className="text-end">{f.kind === 'numeric' ? signed(f.difference) : fmt(f.difference, 2)}</td>
                  <td className="small text-body-secondary">{f.note}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="card-footer small text-body-secondary">
          Numeric: robust standardised difference of medians (pooled IQR / 1.349). Categorical: largest change in a category's share. Flagged above 0.10, or when
          missingness changes by more than 10 percentage points. Differences explain changes in performance; they do not by themselves make a model unsuitable.
        </div>
      </div>

      <div className="card mb-4">
        <div className="card-header fw-semibold">Record</div>
        <div className="card-body small">
          <div>Validation id <code>{shortHash(v.validation_id)}</code> · results <code>{shortHash(v.results_sha256)}</code> · dataset <code>{shortHash(v.dataset_sha256)}</code></div>
          <div className="mt-1">Steps: {v.trace.steps.map((s) => s.title).join(' → ')}</div>
          <button className="btn btn-sm btn-outline-secondary mt-2" onClick={() => download(`validation-${shortHash(v.validation_id)}.json`, JSON.stringify(v, null, 2))}>
            <i className="bi bi-download me-1" aria-hidden="true" />Download validation report (JSON)
          </button>
        </div>
      </div>
    </>
  );
}

export default function Validation() {
  const { record, engineState, validation, setValidation } = useStore();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!record) {
    return (
      <>
        <PageHeader icon="bi-hospital" title="External Validation" />
        <EmptyState icon="bi-hospital" title="No model to validate yet" to="/app/experiment" cta="Develop a model">
          Develop a model first. External validation then tests it, unchanged, on patients from another hospital or a later period.
        </EmptyState>
      </>
    );
  }

  const run = async (name: string, data: DataInput) => {
    setError(null);
    setBusy(true);
    await nextFrame();
    try {
      setValidation({ name, report: engine.validate(data, record) });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const onFile = async (f: File | undefined) => {
    if (!f) return;
    if (f.size > MAX_BYTES) {
      setError('Files over 50 MB are not supported in the browser demo.');
      return;
    }
    const data: DataInput = /\.parquet$/i.test(f.name)
      ? { kind: 'parquet', bytes: new Uint8Array(await f.arrayBuffer()) }
      : { kind: 'csv', text: await f.text() };
    await run(f.name, data);
  };

  const actions = (
    <>
      <input ref={input} type="file" accept=".csv,text/csv,.parquet" className="d-none" aria-label="Validation cohort, CSV or Parquet" onChange={(e) => onFile(e.target.files?.[0])} />
      <button className="btn btn-outline-primary" disabled={engineState !== 'ready' || busy} onClick={() => run(EXTERNAL_NAME, { kind: 'csv', text: engine.externalSampleDataset() })}>
        <i className="bi bi-lightning-charge me-1" aria-hidden="true" />Synthetic second hospital
      </button>
      <button className="btn btn-primary" disabled={engineState !== 'ready' || busy} onClick={() => input.current?.click()}>
        {busy ? <span className="spinner-border spinner-border-sm me-1" aria-hidden="true" /> : <i className="bi bi-upload me-1" aria-hidden="true" />}
        Validation cohort
      </button>
    </>
  );

  return (
    <>
      <PageHeader
        icon="bi-hospital"
        title="External Validation"
        subtitle={<>{modelLabel(record.config.model.type)} · experiment <code>{shortHash(record.experiment_id)}</code>{validation && <> · cohort {validation.name}</>}</>}
        actions={actions}
      />
      {error && <div className="alert alert-danger">{error}</div>}
      {validation ? (
        <Report v={validation.report} />
      ) : (
        <div className="card">
          <div className="card-body">
            <p>
              Test the current model on patients it has never seen. The validation cohort needs the outcome column and every feature the model uses, with the same names
              and units. Nothing is re-fitted: the development cleaning rules, fill values, encodings, scaling and coefficients are applied exactly as recorded.
            </p>
            <p className="mb-0 small text-body-secondary">
              Try it with the synthetic second hospital (800 simulated patients who are older, with more emergency admissions and a higher baseline risk). The data stay in
              your browser.
            </p>
          </div>
        </div>
      )}
    </>
  );
}
