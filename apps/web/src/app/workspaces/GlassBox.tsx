import { useState } from 'react';
import { useStore } from '../../lib/store';
import { EmptyState, PageHeader } from '../../components/ui';
import TraceView from '../../components/TraceView';
import { shortHash } from '../../lib/format';

type Source = 'experiment' | 'statistics';

export default function GlassBox() {
  const { record, statsReport } = useStore();
  const [pick, setPick] = useState<Source>(record ? 'experiment' : 'statistics');
  const source: Source | null = pick === 'experiment' ? (record ? 'experiment' : statsReport ? 'statistics' : null) : statsReport ? 'statistics' : record ? 'experiment' : null;
  if (!source) {
    return (
      <>
        <PageHeader icon="bi-eye" title="GlassBox" />
        <EmptyState icon="bi-eye" title="Nothing to inspect yet" to="/app/experiment" cta="Run an experiment">
          GlassBox records every step of an experiment or a statistical analysis: inputs, method, parameters, the Rust source that
          executed, changed values, excluded rows, warnings and timings.
        </EmptyState>
      </>
    );
  }
  const steps = source === 'experiment' ? record!.trace.steps : statsReport!.trace.steps;
  const total = steps.reduce((a, b) => a + b.duration_ms, 0);
  const subtitle =
    source === 'experiment' ? (
      <>Execution record of experiment <code>{shortHash(record!.experiment_id)}</code> · {steps.length} steps · {total.toFixed(1)} ms in the Rust engine</>
    ) : (
      <>Execution record of statistical report <code>{shortHash(statsReport!.report_id)}</code> · {steps.length} steps · {total.toFixed(1)} ms in the Rust engine</>
    );
  return (
    <>
      <PageHeader
        icon="bi-eye"
        title="GlassBox"
        subtitle={subtitle}
        actions={
          record && statsReport ? (
            <div className="btn-group" role="group" aria-label="Record to inspect">
              <button type="button" className={`btn btn-sm ${source === 'experiment' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setPick('experiment')} aria-pressed={source === 'experiment'}>
                <i className="bi bi-cpu me-1" aria-hidden="true" />Experiment
              </button>
              <button type="button" className={`btn btn-sm ${source === 'statistics' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setPick('statistics')} aria-pressed={source === 'statistics'}>
                <i className="bi bi-calculator me-1" aria-hidden="true" />Statistics
              </button>
            </div>
          ) : undefined
        }
      />
      <TraceView key={source} steps={steps} />
    </>
  );
}
