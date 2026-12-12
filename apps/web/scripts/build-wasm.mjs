// Compile the Rust engine to WebAssembly and generate JS bindings into src/wasm-pkg.
// Requires: rustup target add wasm32-unknown-unknown; cargo install wasm-bindgen-cli --version 0.2.100
import { execSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const out = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../src/wasm-pkg');
const run = (cmd) => execSync(cmd, { cwd: root, stdio: 'inherit' });
run('cargo build --release --target wasm32-unknown-unknown -p rustclinica-wasm');
run(`wasm-bindgen --target web --out-dir "${out}" target/wasm32-unknown-unknown/release/rustclinica_wasm.wasm`);
console.log(`WebAssembly engine written to ${out}`);
