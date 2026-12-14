# ADR 0018: Clinical Deep Learning (Tabular MLP)

* Status: accepted
* Date: 2026-12-14

## Context

Clinical prediction benchmarks commonly compare penalised linear models and tree ensembles against
feed-forward neural networks (multi-layer perceptrons, MLPs) to test whether smooth non-linear
feature representations and higher-order interactions improve discrimination or calibration.
RustClinica's `rustclinica-ml` crate already provides ridge and elastic-net logistic regression,
CART decision trees, random forests and gradient-boosted trees (ADR 0010), all running identically
across native Rust, the CLI, the REST API and WebAssembly in the browser (ADR 0002), with exact
`results_sha256` reproducibility (ADR 0004) and compile-time GlassBox source inspection.

Before adding neural networks, we evaluated three implementation strategies against RustClinica's
engineering constraints:

1. **Burn** (`burn` + `burn-ndarray` / `burn-wgpu`)
2. **Candle** (`candle-core` + `candle-nn`)
3. **Pure-Rust deterministic tabular MLP engine in `rustclinica-ml`**

| Criterion | Burn | Candle | Pure-Rust `rustclinica-ml::neural_net` |
|---|---|---|---|
| **MSRV 1.80 compatibility** | Recent releases track newer toolchains and large proc-macro / `cubecl` trees that frequently exceed 1.80 | Frequently bumps MSRV and pulls BLAS/SIMD crates across targets | Compiles cleanly on MSRV 1.80 with zero new external crates |
| **`wasm32-unknown-unknown` zero-FFI portability** | `burn-ndarray` works on WASM with feature gating; GPU (`wgpu`) requires async WebGPU setup and diverges from native CPU | CPU-only WASM possible, but several ops and random streams rely on `rand`/platform math | Zero FFI, zero platform conditionals; identical execution path on native and `wasm32-unknown-unknown` |
| **WASM bundle size** | Large (+several MB uncompressed) from tensor runtime, autodiff graph and backend glue | Moderate-to-large (+1–3 MB) from tensor kernels and safetensors/BLAS abstractions | Negligible (~20 KB); no new workspace dependencies (ADR 0003) |
| **Deterministic `xoshiro256**` + `libm` reproducibility** | Backend-dependent RNG (`rand`), platform `libm`/SIMD reductions can drift between native and WASM | Platform `f64`/`f32` math and `rand` streams do not guarantee bit-identical native vs WASM hashes | Routes all randomness through `rustclinica_core::rng::Rng` (`xoshiro256**`) and all transcendentals (`exp`, `ln`, `tanh`) through `rustclinica_core::math` (`libm`), guaranteeing bit-identical `results_sha256` across native and WASM |
| **GlassBox `@glassbox` source visibility** | Training loop delegates to opaque autograd/backend kernels outside the repository | Forward/backward passes live inside external tensor crate internals | Entire forward pass, backpropagation, AdamW update, inverted dropout and early-stopping loop live in one audited function delimited by `@glassbox:begin fit_neural_net` / `@glassbox:end fit_neural_net` |

Tabular clinical datasets handled in-browser and in standard cohort studies typically have
10–200 preprocessed features and 100–50,000 rows, where a compact MLP (e.g. `[32, 16]` or
`[64, 32]`, 1,000–10,000 parameters) trains in milliseconds in pure Rust `f64` without GPU
acceleration.

## Decision

* **Tabular clinical MLPs live natively in `rustclinica-ml::neural_net`** with zero additional
  third-party dependencies:
  * Public types: `Activation` (`Relu`, `Gelu`, `Tanh` with exact analytic derivatives),
    `DenseLayer`, `NeuralNet`, and `fit_neural_net`.
  * Training uses binary cross-entropy loss, He normal (ReLU/GELU) and Xavier normal (Tanh/output)
    initialisation with output bias set to the training marginal log-odds, mini-batch AdamW
    (`beta1 = 0.9`, `beta2 = 0.999`, `eps = 1e-8`, decoupled L2 weight decay on weights only),
    inverted dropout, and deterministic stratified 15% internal validation early stopping when
    `n >= 40` (restoring the best validation weights).
  * `ModelConfig::NeuralNet` and `TrainedModel::NeuralNet` integrate directly into
    `rustclinica_ml::train`, `Classifier`, cross-validation, calibration, subgroup fairness,
    external validation, `Model::neural_net()`, the CLI, REST API, WASM and web UI.
* **Local explainability uses exact reverse-mode backpropagation + Integrated Gradients**
  (Sundararajan, Taly & Yan 2017):
  * `NeuralNet::input_gradient` computes exact analytic `d(logit)/d(x)` by backpropagation.
  * `NeuralNet::integrated_gradients(xi, steps)` integrates along the straight-line path from the
    zero baseline `0^p` (which corresponds to training-mean values under standardisation) using the
    Riemann midpoint rule on the log-odds scale.
  * `rustclinica_explainability::explain_instance` emits `LocalExplanation::PathAttribution` with
    `scale = "log_odds (integrated gradients)"` (50 midpoint steps), reusing the existing
    attribution contract across Rust, CLI, REST, WASM and UI.
* **Backend boundaries remain clean for future native GPU crates.** Because `rustclinica-engine`
  interacts with models exclusively through `Classifier`, `ModelConfig`, `TrainedModel` and
  `LocalExplanation`, future heavy workloads — such as 2D/3D medical imaging or long physiological
  sequence models — can live in optional feature-gated native crates backed by Burn or Candle
  without disturbing the zero-FFI WASM core or breaking deterministic tabular reproducibility.

## Consequences

* Tabular deep learning works everywhere RustClinica runs (native Rust, CLI, REST API, and
  browser WebAssembly) with no toolchain bump, no native C/CUDA dependencies, minimal WASM
  overhead and bit-for-bit identical `experiment_id` and `results_sha256` across platforms.
* Every GlassBox record for a neural network embeds the exact compiled `fit_neural_net` source,
  hyperparameters, `epochs_run`, `best_epoch`, `n_params`, `train_loss`, `val_loss` and explicit
  clinical modelling limitations (feature scaling sensitivity and small-cohort overfitting).
* Very large architectures (millions of parameters, convolutional imaging backbones or
  transformers) are out of scope for `rustclinica-ml::neural_net` and will be introduced only when
  a dedicated optional GPU-accelerated native backend crate is warranted.
