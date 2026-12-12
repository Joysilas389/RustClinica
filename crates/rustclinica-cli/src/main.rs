//! `rustclinica` command-line interface (code-first access to the same engine the web app uses).
//!
//! Data files ending in `.parquet` are read as Apache Parquet; anything else is read as CSV.

use rustclinica_engine::{
    default_config, inspect_source, run_pipeline_source, verify_reproduction_source, DataSource,
    ExperimentRecord, PipelineConfig,
};
use rustclinica_store::{compare, Store};
use std::process::ExitCode;

const USAGE: &str = "rustclinica — Rust-native clinical ML engine

USAGE:
  rustclinica sample [external]                        Print the synthetic sample dataset (CSV); `external`
                                                       prints a second hospital's cohort for validation
  rustclinica inspect <data>                           Profile + quality report + suggested config (JSON)
  rustclinica config <data>                            Print a suggested pipeline config (JSON)
  rustclinica run <data> [config.json] [--save]        Run the pipeline, print the experiment record (JSON);
                                                       --save also stores it in the experiment store
  rustclinica reproduce <data> <record.json | id>      Re-run a recorded or saved experiment and compare hashes
  rustclinica validate <data> <record.json | id>       Externally validate a developed model on new patients (JSON)
  rustclinica experiments list                         Saved experiments, newest first
  rustclinica experiments show <id>                    Print a saved record (integrity-checked)
  rustclinica experiments compare <id> <id>            Configuration and test-metric differences
  rustclinica experiments delete <id>                  Remove a saved experiment
  rustclinica to-parquet <data.csv> <out.parquet>      Convert a CSV file to Parquet
  rustclinica version

<data> is a .csv or .parquet file (chosen by extension). <id> is a saved experiment id or a
unique prefix of at least 6 characters. The store directory is $RUSTCLINICA_STORE, or
.rustclinica/experiments in the working directory.";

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

fn store() -> Result<Store, String> {
    Store::open_default().map_err(|e| e.to_string())
}

/// A record from a JSON file, or else from the store by id.
fn record_arg(arg: &str) -> Result<ExperimentRecord, String> {
    if std::path::Path::new(arg).is_file() {
        serde_json::from_str(&read(arg)?).map_err(|e| format!("invalid record: {e}"))
    } else {
        store()?.load(arg).map_err(|e| e.to_string())
    }
}

fn experiments(args: &[String]) -> Result<String, String> {
    match (args.first().map(String::as_str), args.len()) {
        (Some("list"), 1) => {
            let list = store()?.list().map_err(|e| e.to_string())?;
            if list.is_empty() {
                return Ok("no saved experiments".into());
            }
            let mut out = format!(
                "{:<14} {:<20} {:>6} {:>7} {:>7}  {}\n",
                "ID", "MODEL", "TEST N", "AUROC", "BRIER", "DATASET"
            );
            for e in list {
                out.push_str(&format!(
                    "{:<14} {:<20} {:>6} {:>7} {:>7.4}  {}\n",
                    &e.experiment_id[..12],
                    e.model,
                    e.test_n,
                    e.test_auroc.map_or("–".into(), |a| format!("{a:.4}")),
                    e.test_brier,
                    e.dataset_name
                        .unwrap_or_else(|| format!("sha256 {}", &e.dataset_sha256[..12]))
                ));
            }
            Ok(out.trim_end().to_string())
        }
        (Some("show"), 2) => s(&store()?.load(&args[1]).map_err(|e| e.to_string())?),
        (Some("compare"), 3) => {
            let st = store()?;
            let a = st.load(&args[1]).map_err(|e| e.to_string())?;
            let b = st.load(&args[2]).map_err(|e| e.to_string())?;
            s(&compare(&a, &b))
        }
        (Some("delete"), 2) => {
            let id = store()?.delete(&args[1]).map_err(|e| e.to_string())?;
            Ok(format!("deleted {id}"))
        }
        _ => Err(USAGE.to_string()),
    }
}

fn suggested(input: &Input) -> Result<PipelineConfig, String> {
    let (d, _) = input.source().load().map_err(|e| e.to_string())?;
    Ok(default_config(&d))
}

fn run(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("sample") if args.len() == 1 => Ok(rustclinica_engine::sample::generate()
            .trim_end()
            .to_string()),
        Some("sample") if args.len() == 2 && args[1] == "external" => {
            Ok(rustclinica_engine::sample::generate_external()
                .trim_end()
                .to_string())
        }
        Some("validate") if args.len() == 3 => {
            let rec = record_arg(&args[2])?;
            let input = read_data(&args[1])?;
            let v = rustclinica_engine::validate_model_source(input.source(), &rec)
                .map_err(|e| e.to_string())?;
            let f = |x: Option<f64>| x.map_or("n/a".to_string(), |v| format!("{v:.3}"));
            eprintln!(
                "validation AUROC: {}  calibration slope: {}  O/E: {}  recalibration suggested: {}",
                f(v.evaluation.auroc),
                f(v.evaluation.calibration_slope),
                f(v.recalibration.observed_expected_ratio),
                if v.recalibration.recommended {
                    "yes"
                } else {
                    "no"
                }
            );
            for w in &v.warnings {
                eprintln!("warning: {w}");
            }
            s(&v)
        }
        Some("version") => Ok(format!("rustclinica {}", env!("CARGO_PKG_VERSION"))),
        Some("inspect") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            s(&inspect_source(input.source()).map_err(|e| e.to_string())?)
        }
        Some("config") if args.len() == 2 => s(&suggested(&read_data(&args[1])?)?),
        Some("experiments") => experiments(&args[1..]),
        Some("run") if (2..=4).contains(&args.len()) => {
            let save = args.iter().skip(2).any(|a| a == "--save");
            let args: Vec<String> = args.iter().filter(|a| *a != "--save").cloned().collect();
            if args.len() > 3 {
                return Err(USAGE.to_string());
            }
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
            if save {
                let name = std::path::Path::new(&args[1])
                    .file_name()
                    .and_then(|n| n.to_str());
                let o = store()?.save(&r, name).map_err(|e| e.to_string())?;
                eprintln!(
                    "{} in {}",
                    if o.created { "saved" } else { "already saved" },
                    store()?.root().display()
                );
            }
            s(&r)
        }
        Some("reproduce") if args.len() == 3 => {
            let rec = record_arg(&args[2])?;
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
