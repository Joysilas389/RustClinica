// Typed access to the Rust engine compiled to WebAssembly (crates/rustclinica-wasm).
// All computation happens in Rust; this file only loads the module and parses JSON.
import init, * as wasm from '../wasm-pkg/rustclinica_wasm.js';
import wasmUrl from '../wasm-pkg/rustclinica_wasm_bg.wasm?url';
import type { ExperimentRecord, Inspection, PipelineConfig, ReproductionReport } from './types';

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

export const engine = {
  version: () => wasm.engine_version(),
  sampleDataset: () => wasm.sample_dataset(),
  inspect: (csv: string) => parse<Inspection>(wasm.inspect_dataset(csv)),
  run: (csv: string, cfg: PipelineConfig) => parse<ExperimentRecord>(wasm.run_experiment(csv, JSON.stringify(cfg))),
  reproduce: (csv: string, record: ExperimentRecord) =>
    parse<ReproductionReport>(wasm.reproduce_experiment(csv, JSON.stringify(record))),
};
