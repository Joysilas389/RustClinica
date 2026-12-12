// Typed access to the Rust engine compiled to WebAssembly (crates/rustclinica-wasm).
// All computation happens in Rust; this file only loads the module and parses JSON.
import init, * as wasm from '../wasm-pkg/rustclinica_wasm.js';
import wasmUrl from '../wasm-pkg/rustclinica_wasm_bg.wasm?url';
import type { ExperimentRecord, Inspection, PipelineConfig, ReproductionReport, ValidationReport } from './types';

let ready: Promise<void> | null = null;

export function loadEngine(): Promise<void> {
  ready ??= init({ module_or_path: wasmUrl }).then(() => undefined);
  return ready;
}

export class EngineError extends Error {}

function parse<T>(json: string): T {
  const v = JSON.parse(json);
  if (v && typeof v === 'object' && 'error' in v && Object.keys(v).length === 1) {
    throw new EngineError(String(v.error));
  }
  return v as T;
}

/** A dataset as the engine reads it: CSV text or the raw bytes of an Apache Parquet file. */
export type DataInput = { kind: 'csv'; text: string } | { kind: 'parquet'; bytes: Uint8Array };

export const engine = {
  version: () => wasm.engine_version(),
  sampleDataset: () => wasm.sample_dataset(),
  externalSampleDataset: () => wasm.external_sample_dataset(),
  inspect: (d: DataInput) =>
    parse<Inspection>(d.kind === 'csv' ? wasm.inspect_dataset(d.text) : wasm.inspect_parquet(d.bytes)),
  run: (d: DataInput, cfg: PipelineConfig) => {
    const c = JSON.stringify(cfg);
    return parse<ExperimentRecord>(d.kind === 'csv' ? wasm.run_experiment(d.text, c) : wasm.run_experiment_parquet(d.bytes, c));
  },
  reproduce: (d: DataInput, record: ExperimentRecord) => {
    const r = JSON.stringify(record);
    return parse<ReproductionReport>(
      d.kind === 'csv' ? wasm.reproduce_experiment(d.text, r) : wasm.reproduce_experiment_parquet(d.bytes, r),
    );
  },
  /** External validation: the recorded model, unchanged, on new patients. */
  validate: (d: DataInput, record: ExperimentRecord) => {
    const r = JSON.stringify(record);
    return parse<ValidationReport>(
      d.kind === 'csv' ? wasm.validate_experiment(d.text, r) : wasm.validate_experiment_parquet(d.bytes, r),
    );
  },
};
