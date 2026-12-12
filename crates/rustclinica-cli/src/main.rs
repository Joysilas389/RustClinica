//! `rustclinica` command-line interface (code-first access to the same engine the web app uses).
//!
//! Data files ending in `.parquet` are read as Apache Parquet; anything else is read as CSV.

use rustclinica_engine::{
    default_config, inspect_source, run_pipeline_source, verify_reproduction_source, DataSource,
    ExperimentRecord, PipelineConfig,
};
use std::process::ExitCode;

const USAGE: &str = "rustclinica — Rust-native clinical ML engine

USAGE:
  rustclinica sample                                   Print the synthetic sample dataset (CSV)
  rustclinica inspect <data>                           Profile + quality report + suggested config (JSON)
  rustclinica config <data>                            Print a suggested pipeline config (JSON)
  rustclinica run <data> [config.json]                 Run the pipeline, print the experiment record (JSON)
  rustclinica reproduce <data> <record.json>           Re-run a recorded experiment and compare hashes
  rustclinica to-parquet <data.csv> <out.parquet>      Convert a CSV file to Parquet
  rustclinica version

<data> is a .csv or .parquet file (chosen by extension).";

/// File contents, kept in the form the engine reads.
enum Input {
    Csv(String),
    Parquet(Vec<u8>),
}

impl Input {
    fn source(&self) -> DataSource<'_> {
        match self {
            Input::Csv(s) => DataSource::Csv(s),
            Input::Parquet(b) => DataSource::Parquet(b),
        }
    }
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))
}

fn read_data(path: &str) -> Result<Input, String> {
    if path.to_ascii_lowercase().ends_with(".parquet") {
        std::fs::read(path)
            .map(Input::Parquet)
            .map_err(|e| format!("cannot read {path}: {e}"))
    } else {
        read(path).map(Input::Csv)
    }
}

fn s<T: serde::Serialize>(v: &T) -> Result<String, String> {
    serde_json::to_string_pretty(v).map_err(|e| e.to_string())
}

fn suggested(input: &Input) -> Result<PipelineConfig, String> {
    let (d, _) = input.source().load().map_err(|e| e.to_string())?;
    Ok(default_config(&d))
}

fn run(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("sample") => Ok(rustclinica_engine::sample::generate()
            .trim_end()
            .to_string()),
        Some("version") => Ok(format!("rustclinica {}", env!("CARGO_PKG_VERSION"))),
        Some("inspect") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            s(&inspect_source(input.source()).map_err(|e| e.to_string())?)
        }
        Some("config") if args.len() == 2 => s(&suggested(&read_data(&args[1])?)?),
        Some("run") if args.len() == 2 || args.len() == 3 => {
            let input = read_data(&args[1])?;
            let cfg: PipelineConfig = match args.get(2) {
                Some(p) => {
                    serde_json::from_str(&read(p)?).map_err(|e| format!("invalid config: {e}"))?
                }
                None => suggested(&input)?,
            };
            let r = run_pipeline_source(input.source(), &cfg).map_err(|e| e.to_string())?;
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
            let input = read_data(&args[1])?;
            s(&verify_reproduction_source(input.source(), &rec).map_err(|e| e.to_string())?)
        }
        Some("to-parquet") if args.len() == 3 => {
            let (d, _) = rustclinica_data::read_csv(&read(&args[1])?, &Default::default())
                .map_err(|e| e.to_string())?;
            let bytes = rustclinica_data::write_parquet(&d).map_err(|e| e.to_string())?;
            std::fs::write(&args[2], &bytes)
                .map_err(|e| format!("cannot write {}: {e}", args[2]))?;
            Ok(format!(
                "wrote {} ({} rows, {} columns, {} bytes)",
                args[2],
                d.n_rows(),
                d.n_cols(),
                bytes.len()
            ))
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
