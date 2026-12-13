# Installation

RustClinica is a Cargo workspace. You need a stable Rust toolchain (1.80 or newer) from
[rustup.rs](https://rustup.rs).

## Use it as a library

Add the `rustclinica` crate to your project from the Git repository:

```toml
[dependencies]
rustclinica = { git = "https://github.com/Joysilas389/RustClinica" }
```

Then import the prelude:

```rust,noplayground
use rustclinica::prelude::*;
```

RustClinica has no Python, R or C dependencies. Everything, including linear algebra and the
random-number generator, is implemented in Rust.

## Work from a clone

```sh
git clone https://github.com/Joysilas389/RustClinica
cd RustClinica
cargo test --workspace                                   # run the test suite
cargo run -p rustclinica --example 01_quickstart         # run the first tutorial
```

The eleven tutorials in this book are runnable programs in `crates/rustclinica/examples/`. CI runs
every one of them, so the code you read here is the code that is tested.

## Optional components

| Component | Extra requirements |
|---|---|
| Command line (`rustclinica`) | none: `cargo install --path crates/rustclinica-cli` |
| REST server (`rustclinica-server`) | none: `cargo run --release -p rustclinica-api --bin rustclinica-server` |
| Web app (local build) | Node 22, the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.100 |

To build the web app locally:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.100
cd apps/web && npm ci && npm run build:wasm && npm run dev
```
