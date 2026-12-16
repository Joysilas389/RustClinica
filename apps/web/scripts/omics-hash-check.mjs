// Runs the omics case in validation/omics/wasm_native_hash.json through the WebAssembly build
// and checks that its results hash equals the native one (the same file is asserted by a Rust
// test in crates/rustclinica-engine/src/omics.rs). Run after `npm run build:wasm`.
import { readFileSync } from 'node:fs';
import { initSync, omics_sample_dataset, run_omics } from '../src/wasm-pkg/rustclinica_wasm.js';

const root = new URL('../../../', import.meta.url);
const kase = JSON.parse(readFileSync(new URL('validation/omics/wasm_native_hash.json', root), 'utf8'));
initSync({ module: readFileSync(new URL('apps/web/src/wasm-pkg/rustclinica_wasm_bg.wasm', root)) });
const data = JSON.parse(omics_sample_dataset(kase.participants, kase.proteins, false));
const report = JSON.parse(run_omics(data.omics_csv, data.clinical_csv, JSON.stringify(kase.spec)));
if (report.error) {
  console.error(`omics run failed in WebAssembly: ${report.error}`);
  process.exit(1);
}
const ok = report.results_sha256 === kase.results_sha256;
console.log(`${ok ? 'ok  ' : 'FAIL'} omics results hash  wasm=${report.results_sha256}  native=${kase.results_sha256}`);
process.exit(ok ? 0 : 1);
