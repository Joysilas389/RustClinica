import { useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { EmptyState, PageHeader } from '../../components/ui';
import type { Activation, ColumnProfile, ModelConfig, PipelineConfig, SubgroupSpec } from '../../lib/types';
import { download } from '../../lib/format';
import { MODEL_FAMILIES, PENALTY_GRID } from '../../lib/models';

function Num({ label, value, onChange, step = 1, min, max, help, id }: { label: string; value: number; onChange: (v: number) => void; step?: number; min?: number; max?: number; help?: string; id: string }) {
  return (
    <div>
      <label className="form-label small fw-semibold" htmlFor={id}>{label}</label>
      <input id={id} type="number" className="form-control form-control-sm" value={value} step={step} min={min} max={max} onChange={(e) => onChange(Number(e.target.value))} />
      {help && <div className="form-text">{help}</div>}
    </div>
  );
}

function CutPoints({ id, value, onChange }: { id: string; value: number[]; onChange: (v: number[]) => void }) {
  const [text, setText] = useState(value.join(', '));
  const parsed = text.split(',').map((t) => t.trim()).filter(Boolean).map(Number);
  const valid = parsed.length > 0 && parsed.every((n, i) => Number.isFinite(n) && (i === 0 || n > parsed[i - 1]));
  return (
    <>
      <input id={id} className={`form-control form-control-sm ${valid ? '' : 'is-invalid'}`} value={text} inputMode="decimal"
        onChange={(e) => {
          setText(e.target.value);
          const p = e.target.value.split(',').map((t) => t.trim()).filter(Boolean).map(Number);
          if (p.length > 0 && p.every((n, i) => Number.isFinite(n) && (i === 0 || n > p[i - 1]))) onChange(p);
        }} />
      <div className={valid ? 'form-text' : 'invalid-feedback'}>{valid ? 'Band edges, comma-separated' : 'Enter increasing numbers, e.g. 40, 65, 80'}</div>
    </>
  );
}

function SubgroupEditor({ cols, config, onChange }: { cols: ColumnProfile[]; config: PipelineConfig; onChange: (s: SubgroupSpec[]) => void }) {
  const specs = config.subgroups ?? [];
  const used = new Set(specs.map((s) => s.column));
  const available = cols.filter((c) => c.name !== config.target && !config.id_columns.includes(c.name) && !used.has(c.name));
  const add = (name: string) => {
    const c = cols.find((x) => x.name === name);
    if (!c) return;
    onChange([...specs, c.kind === 'numeric' ? { column: name, cut_points: [c.q1 ?? 0, c.q3 ?? 1].filter((v, i, a) => i === 0 || v > a[0]) } : { column: name }]);
  };
  return (
    <div className="card mb-3">
      <div className="card-header fw-semibold">5 · Subgroup fairness screen</div>
      <div className="card-body">
        <p className="small text-body-secondary">
          Test-set performance is reported per group of each column below, and large gaps between groups are flagged. Subgroup columns do not
          need to be model features.
        </p>
        {specs.length === 0 && <p className="small">No subgroup columns: the fairness screen is off.</p>}
        {specs.map((s, i) => {
          const c = cols.find((x) => x.name === s.column);
          return (
            <div key={s.column} className="row g-2 align-items-start mb-2">
              <div className="col-sm-4 col-lg-3 pt-1 fw-semibold small text-break">{s.column} <span className="text-body-secondary fw-normal">({c?.kind ?? '?'})</span></div>
              <div className="col-sm-6 col-lg-7">
                {c?.kind === 'numeric' ? (
                  <CutPoints id={`cut-${i}`} value={s.cut_points ?? []} onChange={(cut_points) => onChange(specs.map((x, j) => (j === i ? { ...x, cut_points } : x)))} />
                ) : (
                  <div className="small text-body-secondary pt-1">One group per category; missing values form their own group.</div>
                )}
              </div>
              <div className="col-sm-2 text-sm-end">
                <button type="button" className="btn btn-sm btn-outline-secondary" aria-label={`Remove ${s.column}`} onClick={() => onChange(specs.filter((_, j) => j !== i))}>
                  <i className="bi bi-x-lg" aria-hidden="true" />
                </button>
              </div>
            </div>
          );
        })}
        {available.length > 0 && (
          <div className="mt-2" style={{ maxWidth: 320 }}>
            <label className="form-label small fw-semibold" htmlFor="add-subgroup">Add subgroup column</label>
            <select id="add-subgroup" className="form-select form-select-sm" value="" onChange={(e) => add(e.target.value)}>
              <option value="">Choose a column…</option>
              {available.map((c) => <option key={c.name} value={c.name}>{c.name} ({c.kind})</option>)}
            </select>
          </div>
        )}
      </div>
    </div>
  );
}

function ModelParams({ model, onChange }: { model: ModelConfig; onChange: (m: ModelConfig) => void }) {
  const col = 'col-sm-6 col-lg-4';
  switch (model.type) {
    case 'logistic_regression':
      return (
        <>
          <div className={col}><Num id="l2" label="L2 penalty λ" value={model.l2} step={0.1} min={0} onChange={(v) => onChange({ ...model, l2: v })} /></div>
          <div className={col}><Num id="iter" label="Max Newton iterations" value={model.max_iter} min={1} onChange={(v) => onChange({ ...model, max_iter: v })} /></div>
        </>
      );
    case 'elastic_net_logistic':
      return (
        <>
          <div className={col}><Num id="lambda" label="Penalty λ" value={model.lambda} step={0.5} min={0} onChange={(v) => onChange({ ...model, lambda: v })} help="Larger = more shrinkage" /></div>
          <div className={col}><Num id="alpha" label="Mixing α" value={model.alpha} step={0.1} min={0} max={1} onChange={(v) => onChange({ ...model, alpha: Math.max(0, Math.min(1, v)) })} help="1 = LASSO, 0 = ridge" /></div>
        </>
      );
    case 'decision_tree':
      return (
        <>
          <div className={col}><Num id="depth" label="Max depth" value={model.max_depth} min={1} max={12} onChange={(v) => onChange({ ...model, max_depth: v })} /></div>
          <div className={col}><Num id="leaf" label="Min samples per leaf" value={model.min_samples_leaf} min={1} onChange={(v) => onChange({ ...model, min_samples_leaf: v })} /></div>
        </>
      );
    case 'random_forest':
      return (
        <>
          <div className={col}><Num id="trees" label="Trees" value={model.n_trees} min={1} max={500} onChange={(v) => onChange({ ...model, n_trees: Math.max(1, Math.min(500, Math.floor(v))) })} /></div>
          <div className={col}><Num id="depth" label="Max depth" value={model.max_depth} min={1} max={16} onChange={(v) => onChange({ ...model, max_depth: v })} /></div>
          <div className={col}><Num id="leaf" label="Min samples per leaf" value={model.min_samples_leaf} min={1} onChange={(v) => onChange({ ...model, min_samples_leaf: v })} /></div>
        </>
      );
    case 'gradient_boosting':
      return (
        <>
          <div className={col}><Num id="rounds" label="Boosting rounds" value={model.n_estimators} min={1} max={1000} onChange={(v) => onChange({ ...model, n_estimators: Math.max(1, Math.min(1000, Math.floor(v))) })} /></div>
          <div className={col}><Num id="lr" label="Learning rate" value={model.learning_rate} step={0.01} min={0.001} max={1} onChange={(v) => onChange({ ...model, learning_rate: v })} /></div>
          <div className={col}><Num id="depth" label="Max depth" value={model.max_depth} min={1} max={8} onChange={(v) => onChange({ ...model, max_depth: v })} /></div>
          <div className={col}><Num id="leaf" label="Min samples per leaf" value={model.min_samples_leaf} min={1} onChange={(v) => onChange({ ...model, min_samples_leaf: v })} /></div>
          <div className={col}><Num id="sub" label="Row subsample" value={model.subsample} step={0.1} min={0.1} max={1} onChange={(v) => onChange({ ...model, subsample: Math.max(0.1, Math.min(1, v)) })} /></div>
        </>
      );
    case 'neural_net': {
      const presets: { label: string; value: string; layers: number[] }[] = [
        { label: '16 (compact, 1 hidden layer)', value: '16', layers: [16] },
        { label: '32, 16 (default, 2 hidden layers)', value: '32,16', layers: [32, 16] },
        { label: '64, 32 (wider, 2 hidden layers)', value: '64,32', layers: [64, 32] },
        { label: '64, 32, 16 (3 hidden layers)', value: '64,32,16', layers: [64, 32, 16] },
      ];
      const currentKey = model.hidden_layers.join(',');
      const hasCurrent = presets.some((p) => p.value === currentKey);
      return (
        <>
          <div className={col}>
            <label className="form-label small fw-semibold" htmlFor="nn-arch">Hidden layers</label>
            <select
              id="nn-arch"
              className="form-select form-select-sm"
              value={currentKey}
              onChange={(e) => {
                const chosen = presets.find((p) => p.value === e.target.value);
                if (chosen) onChange({ ...model, hidden_layers: chosen.layers });
              }}
            >
              {!hasCurrent && <option value={currentKey}>{model.hidden_layers.join(', ')} (custom)</option>}
              {presets.map((p) => <option key={p.value} value={p.value}>{p.label}</option>)}
            </select>
            <div className="form-text">Units per hidden layer</div>
          </div>
          <div className={col}>
            <label className="form-label small fw-semibold" htmlFor="nn-act">Activation</label>
            <select id="nn-act" className="form-select form-select-sm" value={model.activation} onChange={(e) => onChange({ ...model, activation: e.target.value as Activation })}>
              <option value="relu">ReLU</option>
              <option value="gelu">GELU</option>
              <option value="tanh">tanh</option>
            </select>
          </div>
          <div className={col}><Num id="nn-lr" label="Learning rate" value={model.learning_rate} step={0.001} min={0.0001} max={1} onChange={(v) => onChange({ ...model, learning_rate: v })} help="AdamW step size" /></div>
          <div className={col}><Num id="nn-wd" label="Weight decay" value={model.weight_decay} step={0.001} min={0} max={1} onChange={(v) => onChange({ ...model, weight_decay: Math.max(0, v) })} help="Decoupled L2 penalty" /></div>
          <div className={col}><Num id="nn-drop" label="Dropout" value={model.dropout} step={0.05} min={0} max={0.85} onChange={(v) => onChange({ ...model, dropout: Math.max(0, Math.min(0.89, v)) })} help="Fraction dropped (0 to < 0.9)" /></div>
          <div className={col}><Num id="nn-ep" label="Max epochs" value={model.epochs} min={1} max={1000} onChange={(v) => onChange({ ...model, epochs: Math.max(1, Math.min(1000, Math.floor(v))) })} /></div>
          <div className={col}><Num id="nn-bs" label="Batch size" value={model.batch_size} min={1} max={512} onChange={(v) => onChange({ ...model, batch_size: Math.max(1, Math.min(512, Math.floor(v))) })} /></div>
          <div className={col}><Num id="nn-pat" label="Early-stopping patience" value={model.patience} min={0} max={200} onChange={(v) => onChange({ ...model, patience: Math.max(0, Math.min(200, Math.floor(v))) })} help="Epochs without val loss improvement" /></div>
        </>
      );
    }
  }
}

export default function Experiment() {
  const { inspection, config, setConfig, runExperiment, busy, engineState } = useStore();
  const nav = useNavigate();
  const fileRef = useRef<HTMLInputElement>(null);
  if (!inspection || !config) {
    return (
      <>
        <PageHeader icon="bi-sliders" title="Experiment Design" />
        <EmptyState icon="bi-sliders" title="No dataset loaded" to="/app/data" cta="Go to Data Studio">
          The engine proposes a configuration from the dataset; you confirm the outcome, features and methods here.
        </EmptyState>
      </>
    );
  }
  const cols = inspection.profile.column_profiles;
  const set = (patch: Partial<PipelineConfig>) => setConfig({ ...config, ...patch });
  const penalised = (m: ModelConfig) => m.type === 'logistic_regression' || m.type === 'elastic_net_logistic';
  const setModel = (m: ModelConfig) => set({ model: m, tuning: penalised(m) ? config.tuning : undefined });
  const toggleFeature = (name: string) =>
    set({ features: config.features.includes(name) ? config.features.filter((f) => f !== name) : [...config.features, name].sort((a, b) => cols.findIndex((c) => c.name === a) - cols.findIndex((c) => c.name === b)) });
  const targetProfile = cols.find((c) => c.name === config.target);

  const run = async () => {
    const r = await runExperiment();
    if (r) nav('/app/results');
  };

  const importConfig = async (f?: File) => {
    if (!f) return;
    try {
      set(JSON.parse(await f.text()));
    } catch {
      alert('That file is not a valid configuration JSON.');
    }
  };

  return (
    <>
      <PageHeader
        icon="bi-sliders"
        title="Experiment Design"
        subtitle="Every choice here is recorded in the experiment configuration and in GlassBox."
        actions={
          <>
            <button className="btn btn-outline-secondary btn-sm" onClick={() => download('rustclinica-config.json', JSON.stringify(config, null, 2))}>
              <i className="bi bi-download me-1" aria-hidden="true" />Export config
            </button>
            <button className="btn btn-outline-secondary btn-sm" onClick={() => fileRef.current?.click()}>
              <i className="bi bi-upload me-1" aria-hidden="true" />Import config
            </button>
            <input ref={fileRef} type="file" accept="application/json,.json" className="d-none" aria-label="Configuration file" onChange={(e) => importConfig(e.target.files?.[0])} />
            <button className="btn btn-primary btn-sm" onClick={() => setConfig(inspection.suggested_config)}>Reset to suggestion</button>
          </>
        }
      />
      <div className="row g-3">
        <div className="col-xl-8">
          <div className="card mb-3">
            <div className="card-header fw-semibold">1 · Outcome and features</div>
            <div className="card-body">
              <div className="row g-3">
                <div className="col-sm-6">
                  <label className="form-label small fw-semibold" htmlFor="target">Outcome column</label>
                  <select id="target" className="form-select form-select-sm" value={config.target} onChange={(e) => set({ target: e.target.value, features: config.features.filter((f) => f !== e.target.value) })}>
                    {cols.map((c) => <option key={c.name} value={c.name}>{c.name}</option>)}
                  </select>
                </div>
                <div className="col-sm-6">
                  <label className="form-label small fw-semibold" htmlFor="pos">Positive class value</label>
                  <input id="pos" className="form-control form-control-sm" value={config.positive_label} onChange={(e) => set({ positive_label: e.target.value })} list="pos-values" />
                  <datalist id="pos-values">{targetProfile?.top_values.map(([v]) => <option key={v} value={v} />)}</datalist>
                  <div className="form-text">Observed values: {targetProfile?.top_values.map(([v, k]) => `${v} (${k})`).join(', ') || '—'}</div>
                </div>
              </div>
              <fieldset className="mt-3">
                <legend className="form-label small fw-semibold">Features ({config.features.length} selected)</legend>
                <div className="feature-grid">
                  {cols.filter((c) => c.name !== config.target).map((c) => {
                    const isId = config.id_columns.includes(c.name);
                    return (
                      <div className="form-check" key={c.name}>
                        <input className="form-check-input" type="checkbox" id={`f-${c.name}`} checked={config.features.includes(c.name)} disabled={isId} onChange={() => toggleFeature(c.name)} />
                        <label className="form-check-label small text-break" htmlFor={`f-${c.name}`}>
                          <span className="font-monospace">{c.name}</span>{' '}
                          {isId ? <span className="badge text-bg-warning">identifier</span> : <span className="text-body-secondary">({c.kind})</span>}
                        </label>
                      </div>
                    );
                  })}
                </div>
                <div className="form-text">Identifier columns are excluded from features and from duplicate comparison.</div>
              </fieldset>
            </div>
          </div>

          <div className="card mb-3">
            <div className="card-header fw-semibold">2 · Cleaning</div>
            <div className="card-body">
              <div className="row g-3 mb-3">
                <div className="col-sm-6">
                  <label className="form-label small fw-semibold" htmlFor="implausible">Implausible values</label>
                  <select id="implausible" className="form-select form-select-sm" value={config.implausible_action} onChange={(e) => set({ implausible_action: e.target.value as PipelineConfig['implausible_action'] })}>
                    <option value="set_missing">Set to missing (then impute)</option>
                    <option value="exclude_row">Exclude the row</option>
                    <option value="keep">Keep unchanged</option>
                  </select>
                </div>
                <div className="col-sm-6 d-flex align-items-end">
                  <div className="form-check form-switch">
                    <input className="form-check-input" type="checkbox" role="switch" id="dups" checked={config.drop_duplicates} onChange={(e) => set({ drop_duplicates: e.target.checked })} />
                    <label className="form-check-label small" htmlFor="dups">Exclude exact duplicate records</label>
                  </div>
                </div>
              </div>
              <div className="table-responsive">
                <table className="table table-sm align-middle mb-0">
                  <caption className="small">Plausibility rules (physiologically possible range, not normal range)</caption>
                  <thead><tr><th scope="col">Column</th><th scope="col">Min</th><th scope="col">Max</th><th scope="col">Unit</th><th scope="col"><span className="visually-hidden">Remove</span></th></tr></thead>
                  <tbody>
                    {config.plausibility_rules.map((r, i) => (
                      <tr key={r.column}>
                        <td className="font-monospace small">{r.column}</td>
                        <td style={{ minWidth: 90 }}><input aria-label={`${r.column} minimum`} type="number" className="form-control form-control-sm" value={r.min} onChange={(e) => set({ plausibility_rules: config.plausibility_rules.map((x, j) => (j === i ? { ...x, min: Number(e.target.value) } : x)) })} /></td>
                        <td style={{ minWidth: 90 }}><input aria-label={`${r.column} maximum`} type="number" className="form-control form-control-sm" value={r.max} onChange={(e) => set({ plausibility_rules: config.plausibility_rules.map((x, j) => (j === i ? { ...x, max: Number(e.target.value) } : x)) })} /></td>
                        <td className="small">{r.unit}</td>
                        <td><button className="btn btn-sm btn-outline-danger" aria-label={`Remove rule for ${r.column}`} onClick={() => set({ plausibility_rules: config.plausibility_rules.filter((_, j) => j !== i) })}><i className="bi bi-trash" aria-hidden="true" /></button></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          </div>

          <div className="card mb-3">
            <div className="card-header fw-semibold">3 · Split and preprocessing</div>
            <div className="card-body">
              <div className="row g-3">
                <div className="col-sm-6 col-lg-3"><Num id="tf" label="Test fraction" value={config.test_fraction} step={0.05} min={0.05} max={0.5} onChange={(v) => set({ test_fraction: v })} help={config.group_column ? 'Of patients, whole' : 'Stratified by outcome'} /></div>
                <div className="col-sm-6 col-lg-3"><Num id="seed" label="Random seed" value={config.seed} onChange={(v) => set({ seed: Math.max(0, Math.floor(v)) })} help="Recorded for reproduction" /></div>
                <div className="col-sm-6 col-lg-3">
                  <label className="form-label small fw-semibold" htmlFor="imp">Imputation</label>
                  <select id="imp" className="form-select form-select-sm" value={config.preprocess.imputation} onChange={(e) => set({ preprocess: { ...config.preprocess, imputation: e.target.value as 'median' | 'mean' } })}>
                    <option value="median">Training median</option>
                    <option value="mean">Training mean</option>
                  </select>
                </div>
                <div className="col-sm-6 col-lg-3">
                  <label className="form-label small fw-semibold" htmlFor="scl">Scaling</label>
                  <select id="scl" className="form-select form-select-sm" value={config.preprocess.scaling} onChange={(e) => set({ preprocess: { ...config.preprocess, scaling: e.target.value as 'standardize' | 'none' } })}>
                    <option value="standardize">Standardise (z-score)</option>
                    <option value="none">None</option>
                  </select>
                </div>
                <div className="col-sm-6 col-lg-6">
                  <label className="form-label small fw-semibold" htmlFor="grp">Keep each patient together</label>
                  <select id="grp" className="form-select form-select-sm" value={config.group_column ?? ''} onChange={(e) => set({ group_column: e.target.value || null, id_columns: e.target.value && !config.id_columns.includes(e.target.value) ? [...config.id_columns, e.target.value] : config.id_columns, features: config.features.filter((f) => f !== e.target.value) })}>
                    <option value="">No: one row per patient</option>
                    {config.id_columns.concat(config.features).map((c) => <option key={c} value={c}>By {c}</option>)}
                  </select>
                  <div className="form-text">With several rows per patient (a landmark dataset), the split and folds keep a patient's rows on one side.</div>
                </div>
                <div className="col-12">
                  <div className="form-check form-switch">
                    <input className="form-check-input" type="checkbox" role="switch" id="ind" checked={config.preprocess.add_missing_indicators} onChange={(e) => set({ preprocess: { ...config.preprocess, add_missing_indicators: e.target.checked } })} />
                    <label className="form-check-label small" htmlFor="ind">Add missingness indicator features</label>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <div className="card mb-3">
            <div className="card-header fw-semibold">4 · Model and evaluation</div>
            <div className="card-body">
              <div className="row g-3">
                <div className="col-sm-12 col-lg-8">
                  <label className="form-label small fw-semibold" htmlFor="model">Model</label>
                  <select id="model" className="form-select form-select-sm" value={config.model.type} onChange={(e) => setModel(MODEL_FAMILIES.find((m) => m.type === e.target.value)!.defaults)}>
                    {MODEL_FAMILIES.map((m) => <option key={m.type} value={m.type}>{m.label}</option>)}
                  </select>
                </div>
                <ModelParams model={config.model} onChange={setModel} />
                {penalised(config.model) && (
                  <div className="col-12">
                    <div className="form-check">
                      <input
                        id="tune"
                        className="form-check-input"
                        type="checkbox"
                        checked={!!config.tuning}
                        disabled={(config.cv_folds ?? 0) < 2}
                        onChange={(e) => set({ tuning: e.target.checked ? { penalties: PENALTY_GRID } : undefined })}
                      />
                      <label className="form-check-label small" htmlFor="tune">
                        Choose the penalty by cross-validation <span className="text-body-secondary">(11 values from 0.01 to 100, lowest held-out log loss; the value above is then ignored{(config.cv_folds ?? 0) < 2 ? '; needs 2 or more folds' : ''})</span>
                      </label>
                    </div>
                  </div>
                )}
                <div className="col-sm-6 col-lg-4"><Num id="thr" label="Decision threshold" value={config.threshold} step={0.05} min={0} max={1} onChange={(v) => set({ threshold: v })} help="For sensitivity, specificity, PPV, NPV" /></div>
                <div className="col-sm-6 col-lg-4"><Num id="cv" label="Cross-validation folds" value={config.cv_folds ?? 0} min={0} max={20} onChange={(v) => set({ cv_folds: Math.max(0, Math.min(20, Math.floor(v))) })} help="On the training partition; 0 = off" /></div>
                <div className="col-sm-6 col-lg-4"><Num id="rep" label="Permutation repeats" value={config.permutation_repeats} min={1} max={50} onChange={(v) => set({ permutation_repeats: v })} /></div>
              </div>
            </div>
          </div>
          <SubgroupEditor cols={cols} config={config} onChange={(subgroups) => set({ subgroups })} />
        </div>
        <div className="col-xl-4">
          <div className="card run-card">
            <div className="card-body">
              <h2 className="h6 fw-semibold">Run experiment</h2>
              <p className="small text-body-secondary">
                Pipeline: clean → stratified split → impute → encode → scale → train → cross-validate → evaluate → subgroup screen → explain. All statistics are fitted on
                the training partition only.
              </p>
              <button className="btn btn-primary w-100" onClick={run} disabled={busy || engineState !== 'ready' || config.features.length === 0}>
                {busy ? <><span className="spinner-border spinner-border-sm me-2" aria-hidden="true" />Running in Rust…</> : <><i className="bi bi-play-fill me-1" aria-hidden="true" />Run experiment</>}
              </button>
              {config.features.length === 0 && <div className="form-text text-danger">Select at least one feature.</div>}
              <details className="mt-3">
                <summary className="small">Configuration JSON</summary>
                <pre className="code-block small mt-2 mb-0 config-json" tabIndex={0}>{JSON.stringify(config, null, 2)}</pre>
              </details>
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
