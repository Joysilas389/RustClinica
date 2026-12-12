//! `rustclinica` command-line interface (code-first access to the same engine the web app uses).

use rustclinica_engine::{
    default_config, inspect, run_pipeline, verify_reproduction, ExperimentRecord, PipelineConfig,
};
use std::process::ExitCode;

const USAGE: &str = "rustclinica — Rust-native clinical ML engine

USAGE:
  rustclinica sample                                   Print the synthetic sample dataset (CSV)
  rustclinica inspect <data.csv>                       Profile + quality report + suggested config (JSON)
  rustclinica config <data.csv>                        Print a suggested pipeline config (JSON)
  rustclinica run <data.csv> [config.json]             Run the pipeline, print the experiment record (JSON)
  rustclinica reproduce <data.csv> <record.json>       Re-run a recorded experiment and compare hashes
  rustclinica version";

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))
}

fn s<T: serde::Serialize>(v: &T) -> Result<String, String> {
    serde_json::to_string_pretty(v).map_err(|e| e.to_string())
}

fn run(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("sample") => Ok(rustclinica_engine::sample::generate()
            .trim_end()
            .to_string()),
        Some("version") => Ok(format!("rustclinica {}", env!("CARGO_PKG_VERSION"))),
        Some("inspect") if args.len() == 2 => {
            s(&inspect(&read(&args[1])?).map_err(|e| e.to_string())?)
        }
        Some("config") if args.len() == 2 => {
            let (d, _) = rustclinica_data::read_csv(&read(&args[1])?, &Default::default())
                .map_err(|e| e.to_string())?;
            s(&default_config(&d))
        }
        Some("run") if args.len() == 2 || args.len() == 3 => {
            let csv = read(&args[1])?;
            let cfg: PipelineConfig = match args.get(2) {
                Some(p) => {
                    serde_json::from_str(&read(p)?).map_err(|e| format!("invalid config: {e}"))?
                }
                None => default_config(
                    &rustclinica_data::read_csv(&csv, &Default::default())
                        .map_err(|e| e.to_string())?
                        .0,
                ),
            };
            let r = run_pipeline(&csv, &cfg).map_err(|e| e.to_string())?;
            eprintln!(
                "test AUROC: {:?}  experiment: {}  results: {}",
                r.test_evaluation.auroc,
                &r.experiment_id[..12],
                &r.results_sha256[..12]
            );
            s(&r)
        }
        Some("reproduce") if args.len() == 3 => {
            let rec: ExperimentRecord = serde_json::from_str(&read(&args[2])?)
                .map_err(|e| format!("invalid record: {e}"))?;
            s(&verify_reproduction(&read(&args[1])?, &rec).map_err(|e| e.to_string())?)
        }
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(out) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
