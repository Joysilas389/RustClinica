//! `rustclinica` command-line interface (code-first access to the same engine the web app uses).
//!
//! Data files ending in `.parquet` are read as Apache Parquet; anything else is read as CSV.

use rustclinica_engine::signing::{self, RecordSignature, RecordSigner, SignatureCheck};
use rustclinica_engine::{
    analyze_source, default_statistics_config, verify_record, StatisticsConfig,
};
use rustclinica_engine::{
    default_config, inspect_source, run_pipeline_source, verify_reproduction_source, DataSource,
    ExperimentRecord, PipelineConfig,
};
use rustclinica_store::{compare, Store};
use std::process::ExitCode;

const USAGE: &str = "rustclinica — Rust-native clinical ML engine

USAGE:
  rustclinica sample [external|survival|diagnostic|signal|ward|monitor|inpatient|imaging|omics|omics-clinical] [--null]
                                                       Print the synthetic sample dataset (CSV; `imaging` is JSON);
                                                       `external` prints a second hospital's cohort for validation,
                                                       `survival` a two-year follow-up cohort, `diagnostic`
                                                       a diagnostic accuracy and agreement study, `signal`
                                                       a two-minute ECG and respiration recording (250 Hz),
                                                       `ward` a ward chart of repeated vital signs,
                                                       `monitor` four bedside-monitor recordings
                                                       (ECG, PPG, respiration at 125 Hz) with artefacts,
                                                       `inpatient` five-day courses of 300 inpatients,
                                                       `imaging` 24 synthetic 32x32 chest-radiograph phantoms
                                                       `omics` an Olink-like long export (300 participants ×
                                                       300 proteins, 3 plates) and `omics-clinical` its clinical
                                                       table; --null plants no protein signal
  rustclinica inspect <data>                           Profile + quality report + suggested config (JSON)
  rustclinica config <data>                            Print a suggested pipeline config (JSON)
  rustclinica run <data> [config.json] [--save]        Run the pipeline, print the experiment record (JSON);
                                                       --save also stores it in the experiment store
  rustclinica reproduce <data> <record.json | id>      Re-run a recorded or saved experiment and compare hashes
  rustclinica validate <data> <record.json | id>       Externally validate a developed model on new patients (JSON)
  rustclinica stats <data> [plan.json]                 Statistical analyses (Table 1, tests, correlations…) as JSON;
                                                       without a plan, Table 1 by the likely outcome
  rustclinica stats-report <data> [plan.json]          The same analyses as a Markdown report
  rustclinica stats-plan <data>                        Print the suggested statistics plan (JSON) to edit
  rustclinica power [plan.json]                       Sample size and power calculations (JSON); without a
                                                       plan, a starting plan of common designs
  rustclinica power-report [plan.json]                The same calculations as a Markdown report
  rustclinica power-plan                               Print the starting power plan (JSON) to edit
  rustclinica ews <data> [spec.json]                   NEWS2, qSOFA and trajectories from repeated observations
                                                       (JSON); without a spec the columns are found by name
  rustclinica ews-report <data> [spec.json] [--format F]
                                                       The same as Markdown, or the patient table as
                                                       F = markdown, html, latex or csv
  rustclinica ews-spec <data>                          Print the detected column mapping (JSON) to edit
  rustclinica waveform <data> [spec.json]              Signal quality and window features of recordings (JSON)
  rustclinica waveform-report <data> [spec.json] [--format F]
                                                       The same as Markdown, or the quality table in F
  rustclinica waveform-features <data> [spec.json]     The window feature table (CSV) for modelling
  rustclinica waveform-spec <data>                     Print the detected recording layout (JSON) to edit
  rustclinica landmark <data> [spec.json]              Leakage-safe landmark dataset: summary, audit and split (JSON)
  rustclinica landmark-report <data> [spec.json] [--format F]
                                                       The same as Markdown, or the landmark table in F
  rustclinica landmark-data <data> [spec.json]         The landmark dataset (CSV), ready for `run`
  rustclinica landmark-spec <data>                     Print the detected landmark design (JSON) to edit
  rustclinica mixed <data> [spec.json]                 Linear mixed model for repeated measures (JSON)
  rustclinica mixed-report <data> [spec.json] [--format F]
                                                       The same as Markdown, or the model table in F
  rustclinica mixed-spec <data>                        Print a suggested model (JSON) to edit
  rustclinica timeline <data> [spec.json] [--patient ID]
                                                       Single-patient clinical timeline: tracks, EWS, events
                                                       and landmark windows (JSON)
  rustclinica timeline-report <data> [spec.json] [--patient ID] [--format F]
                                                       The same as Markdown, or the tracks table in F
  rustclinica timeline-spec <data>                     Print the detected timeline spec (JSON) to edit
  rustclinica automl <data> [spec.json] [--preset P]   Clinical AutoML: leakage-safe multi-family search and
                                                       advisory leaderboard (JSON); P = quick, standard, thorough
  rustclinica automl-report <data> [spec.json] [--preset P] [--format F]
                                                       The same as Markdown, or the leaderboard table in F
  rustclinica automl-spec <data>                       Print the detected AutoML spec (JSON) to edit
  rustclinica imaging <images.json> [spec.json]        Clinical imaging QC and radiomics extraction (JSON)
  rustclinica imaging-report <images.json> [spec.json] [--format F]
                                                       The same as Markdown, or the radiomics feature table in F
  rustclinica omics <omics.csv> <clinical.csv> [spec.json]
                                                       Proteomics: import, link, QC, normalisation, protein
                                                       association and protein risk scores (JSON report);
                                                       without spec.json, the synthetic-cohort analysis
  rustclinica omics-qc | omics-assoc | omics-risk <omics.csv> <clinical.csv> [spec.json]
                                                       The same, stopping after QC and normalisation, or
                                                       running only association testing or only risk scores
  rustclinica omics-report <omics.csv> <clinical.csv> [spec.json]
                                                       The full omics report as Markdown
  rustclinica omics-spec                               Print the default omics spec (JSON) to edit
  rustclinica workflow-preset [NAME]                   Print a built-in Visual Workflow Studio DAG preset (JSON):
                                                       clinical_prediction (default), governed_automl,
                                                       longitudinal_landmark or omics_biomarker
  rustclinica workflow-validate <spec.json>            Validate a workflow DAG (JSON): cycles and clinical ordering
  rustclinica workflow-run <data> [spec.json] [--preset NAME]
                                                       Execute a clinical workflow DAG on <data> (JSON);
                                                       defaults to --preset clinical_prediction without spec.json
  rustclinica workflow-report <data> [spec.json] [--preset NAME] [--format F]
                                                       The same as Markdown, or the node summary table in F
  rustclinica sentinel <record.json> <reference_data> <deployment_data> [spec.json]
                                                       Post-deployment covariate shift, calibration, and
                                                       intersectional bias monitoring (JSON, advisory only)
  rustclinica sentinel-report <record.json> <reference_data> <deployment_data> [spec.json] [--format F]
                                                       The same as Markdown, or the drift table in F
  rustclinica registry list [--dir DIR]                List governed model cards in the Model Registry
  rustclinica registry register <record.json> --name NAME --intended-use TEXT [--dir DIR]
                                                       Register a Draft model card from an experiment record
  rustclinica registry promote <model_id> --to <stage> [--approver NAME --role ROLE --rationale TEXT] [--dir DIR]
                                                       Promote a model card (approved/deployed require human approval)
  rustclinica table1 <data> [group] [--format F]       Print Table 1 (group defaults to the outcome);
                                                       F = markdown (default), html, latex or csv
  rustclinica experiments list                         Saved experiments, newest first
  rustclinica experiments show <id>                    Print a saved record (integrity-checked)
  rustclinica experiments compare <id> <id>            Configuration and test-metric differences
  rustclinica experiments delete <id>                  Remove a saved experiment
  rustclinica keygen <secret.key>                      Create an Ed25519 signing key (file mode 600); prints
                                                       the public key and key id to share with verifiers
  rustclinica sign <record.json | id> [--signer NAME]  Sign a record with the key in $RUSTCLINICA_SIGNING_KEY_FILE
                                                       (or --key FILE); prints the detached signature (JSON) and,
                                                       for a saved experiment, also keeps it in the store
  rustclinica verify <record.json | id> [sig.json] [--trusted-key KEY]...
                                                       Check signatures: record intact, signature valid and for
                                                       this record, key trusted (KEY: public key or key id).
                                                       Without sig.json, checks the store's signatures.
                                                       Exits non-zero unless every check passes
  rustclinica to-parquet <data.csv> <out.parquet>      Convert a CSV file to Parquet
  rustclinica version

<data> is a .csv or .parquet file (chosen by extension). <id> is a saved experiment id or a
unique prefix of at least 6 characters. The store directory is $RUSTCLINICA_STORE, or
.rustclinica/experiments in the working directory. Keep secret keys out of repositories;
the signer name defaults to $RUSTCLINICA_SIGNER.";

/// Exit status for a command that ran but whose check failed.
struct CheckFailed(String);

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

/// `--flag value` pairs, in command-line order.
type Opts = Vec<(String, String)>;

/// Split `--flag value` options out of an argument list.
fn take_opts(args: &[String], flags: &[&str]) -> Result<(Vec<String>, Opts), String> {
    let mut rest = Vec::new();
    let mut opts = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if flags.contains(&a.as_str()) {
            let v = it.next().ok_or(format!("{a} needs a value"))?;
            opts.push((a.clone(), v.clone()));
        } else if a.starts_with("--") {
            return Err(format!("unknown option {a}\n\n{USAGE}"));
        } else {
            rest.push(a.clone());
        }
    }
    Ok((rest, opts))
}

fn opt<'a>(opts: &'a [(String, String)], flag: &str) -> Option<&'a str> {
    opts.iter()
        .rev()
        .find(|(f, _)| f == flag)
        .map(|(_, v)| v.as_str())
}

fn keygen(path: &str) -> Result<String, String> {
    let p = std::path::Path::new(path);
    if p.exists() {
        return Err(format!(
            "{path} already exists; refusing to overwrite a key"
        ));
    }
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| format!("no system randomness: {e}"))?;
    let signer = RecordSigner::from_bytes(&secret);
    let hex: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o
        .open(p)
        .map_err(|e| format!("cannot create {path}: {e}"))?;
    std::io::Write::write_all(&mut f, format!("{hex}\n").as_bytes())
        .map_err(|e| format!("cannot write {path}: {e}"))?;
    eprintln!("secret key written to {path}; keep it private and out of version control");
    s(&serde_json::json!({
        "algorithm": "ed25519",
        "public_key": signer.public_key_hex(),
        "key_id": signer.key_id(),
    }))
}

fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    signing::rfc3339_utc(secs)
}

fn sign(args: &[String]) -> Result<String, String> {
    let (rest, opts) = take_opts(args, &["--key", "--signer"])?;
    let [target] = rest.as_slice() else {
        return Err(USAGE.to_string());
    };
    let key_path = opt(&opts, "--key")
        .map(String::from)
        .or_else(|| std::env::var(signing::SIGNING_KEY_ENV).ok())
        .ok_or(format!(
            "no signing key: pass --key FILE or set {}",
            signing::SIGNING_KEY_ENV
        ))?;
    let signer_name = opt(&opts, "--signer")
        .map(String::from)
        .or_else(|| std::env::var(signing::SIGNER_ENV).ok())
        .ok_or(format!(
            "no signer name: pass --signer NAME or set {}",
            signing::SIGNER_ENV
        ))?;
    let signer =
        RecordSigner::from_hex(&read(&key_path)?).map_err(|e| format!("{key_path}: {e}"))?;
    let from_file = std::path::Path::new(target).is_file();
    let rec = record_arg(target)?;
    let sig = signer
        .sign(&rec, &signer_name, &now_rfc3339())
        .map_err(|e| e.to_string())?;
    if !from_file {
        store()?.add_signature(&sig).map_err(|e| e.to_string())?;
        eprintln!(
            "signature kept in the store with experiment {}",
            &rec.experiment_id[..12]
        );
    }
    eprintln!(
        "signed experiment {} as \"{}\" with key {}",
        &rec.experiment_id[..12],
        sig.statement.signer,
        sig.key_id
    );
    s(&sig)
}

fn verify(args: &[String]) -> Result<String, CheckFailed> {
    let (rest, opts) = take_opts(args, &["--trusted-key"]).map_err(CheckFailed)?;
    let trusted: Vec<String> = opts.into_iter().map(|(_, v)| v).collect();
    let (target, sig_file) = match rest.as_slice() {
        [t] => (t, None),
        [t, f] => (t, Some(f)),
        _ => return Err(CheckFailed(USAGE.to_string())),
    };
    let rec = record_arg(target).map_err(CheckFailed)?;
    let sigs: Vec<RecordSignature> = match sig_file {
        Some(f) => {
            let text = read(f).map_err(CheckFailed)?;
            match serde_json::from_str::<RecordSignature>(&text) {
                Ok(one) => vec![one],
                Err(_) => serde_json::from_str(&text).map_err(|e| {
                    CheckFailed(format!("{f}: not a signature or a list of signatures: {e}"))
                })?,
            }
        }
        None => store()
            .and_then(|st| st.signatures(target).map_err(|e| e.to_string()))
            .map_err(CheckFailed)?,
    };
    if sigs.is_empty() {
        return Err(CheckFailed(format!(
            "experiment {} has no signatures",
            &rec.experiment_id[..12]
        )));
    }
    let checks: Vec<SignatureCheck> = sigs
        .iter()
        .map(|sg| verify_record(&rec, sg, &trusted))
        .collect();
    for c in &checks {
        eprintln!(
            "{} key {} \"{}\" at {}{}",
            if c.valid { "VALID  " } else { "INVALID" },
            c.key_id,
            c.signer,
            c.signed_at,
            match c.trusted {
                Some(true) => " (trusted)",
                Some(false) => " (not trusted)",
                None => " (trust not checked: pass --trusted-key)",
            }
        );
        for p in &c.problems {
            eprintln!("  - {p}");
        }
    }
    let out = s(&checks).map_err(CheckFailed)?;
    if checks.iter().all(|c| c.valid) {
        Ok(out)
    } else {
        println!("{out}");
        Err(CheckFailed("signature verification failed".into()))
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
        Some("sample") if args.len() == 2 && args[1] == "diagnostic" => {
            Ok(rustclinica_engine::sample::generate_diagnostic()
                .trim_end()
                .to_string())
        }
        Some("sample") if args.len() == 2 && args[1] == "signal" => {
            Ok(rustclinica_engine::sample::generate_signal()
                .trim_end()
                .to_string())
        }
        Some("sample") if args.len() == 2 && args[1] == "ward" => {
            Ok(rustclinica_engine::sample::generate_ward()
                .trim_end()
                .to_string())
        }
        Some("sample") if args.len() == 2 && args[1] == "monitor" => {
            Ok(rustclinica_engine::sample::generate_monitor()
                .trim_end()
                .to_string())
        }
        Some("sample") if args.len() == 2 && args[1] == "inpatient" => {
            Ok(rustclinica_engine::sample::generate_inpatient()
                .trim_end()
                .to_string())
        }
        Some("sample")
            if (2..=3).contains(&args.len())
                && (args[1] == "omics" || args[1] == "omics-clinical")
                && args.get(2).map_or(true, |a| a == "--null") =>
        {
            let null = args.get(2).is_some();
            let (omics, clinical) = rustclinica_engine::omics_sample_dataset(300, 300, null);
            Ok(if args[1] == "omics" { omics } else { clinical }
                .trim_end()
                .to_string())
        }
        Some("omics-spec") if args.len() == 1 => s(&rustclinica_engine::OmicsSpec::sample()),
        Some(cmd @ ("omics" | "omics-qc" | "omics-assoc" | "omics-risk" | "omics-report"))
            if (3..=4).contains(&args.len()) =>
        {
            let omics = read(&args[1])?;
            let clinical = read(&args[2])?;
            let spec: rustclinica_engine::OmicsSpec = match args.get(3) {
                Some(p) => read_spec(p)?,
                None => rustclinica_engine::OmicsSpec::sample(),
            };
            let stage = match cmd {
                "omics-qc" => rustclinica_engine::OmicsStage::Qc,
                "omics-assoc" => rustclinica_engine::OmicsStage::Association,
                "omics-risk" => rustclinica_engine::OmicsStage::Risk,
                _ => rustclinica_engine::OmicsStage::All,
            };
            let r = rustclinica_engine::run_omics(&omics, &clinical, &spec.for_stage(stage))
                .map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}  samples {} → {} after QC, proteins {} → {}",
                &r.report_id[..12],
                &r.results_sha256[..12],
                r.samples_imported,
                r.qc.kept_samples.len(),
                r.proteins_imported,
                r.qc.kept_proteins.len(),
            );
            if cmd == "omics-report" {
                Ok(rustclinica_engine::omics_report_markdown(&r))
            } else {
                s(&r)
            }
        }
        Some("sample") if args.len() == 2 && args[1] == "imaging" => {
            Ok(rustclinica_engine::imaging_sample_dataset()
                .trim_end()
                .to_string())
        }
        Some(cmd @ ("imaging" | "imaging-report")) if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let format = take_format(&mut rest)?;
            if rest.len() > 1
                || (format.is_some() && cmd != "imaging-report")
                || rest.first().is_some_and(|a| a.starts_with("--"))
            {
                return Err(USAGE.to_string());
            }
            let images_json = read(&args[1])?;
            let spec: Option<rustclinica_imaging::ImagingSpec> =
                rest.first().map(|p| read_spec(p)).transpose()?;
            let r = rustclinica_engine::analyze_imaging_json(&images_json, spec.as_ref())
                .map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}  images {} (pass {}, warn {}, fail {})",
                &r.report_id[..12],
                &r.results_sha256[..12],
                r.result.n_images,
                r.result.n_pass,
                r.result.n_warn,
                r.result.n_fail,
            );
            match (cmd, format) {
                ("imaging-report", Some(f)) => {
                    Ok(rustclinica_imaging::render_features(&r.result, f))
                }
                ("imaging-report", None) => Ok(rustclinica_engine::imaging_report_markdown(&r)),
                _ => s(&r),
            }
        }
        Some("landmark-spec") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            match rustclinica_engine::suggest_landmark_source(input.source())
                .map_err(|e| e.to_string())?
            {
                Some(spec) => s(&spec),
                None => Err(
                    "no patient, time or event column found; write the specification by hand"
                        .into(),
                ),
            }
        }
        Some(cmd @ ("landmark" | "landmark-report" | "landmark-data")) if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let format = take_format(&mut rest)?;
            if rest.len() > 1 || (format.is_some() && cmd != "landmark-report") {
                return Err(USAGE.to_string());
            }
            let input = read_data(&args[1])?;
            let spec: Option<rustclinica_engine::landmark::LandmarkSpec> =
                rest.first().map(|p| read_spec(p)).transpose()?;
            let (r, csv) =
                rustclinica_engine::build_landmarks_source(input.source(), spec.as_ref())
                    .map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}  leakage audit {}",
                &r.report_id[..12],
                &r.results_sha256[..12],
                if r.result.audit.passed {
                    "passed"
                } else {
                    "FAILED"
                }
            );
            match (cmd, format) {
                ("landmark-report", Some(f)) => Ok(
                    rustclinica_longitudinal::landmark::render_landmarks(&r.result, f),
                ),
                ("landmark-report", None) => Ok(rustclinica_engine::landmark_report_markdown(&r)),
                ("landmark-data", _) => Ok(csv.trim_end().to_string()),
                _ => s(&r),
            }
        }
        Some("mixed-spec") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            match rustclinica_engine::suggest_mixed_source(input.source())
                .map_err(|e| e.to_string())?
            {
                Some(spec) => s(&spec),
                None => Err(
                    "no group and outcome columns found; write the specification by hand".into(),
                ),
            }
        }
        Some(cmd @ ("mixed" | "mixed-report")) if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let format = take_format(&mut rest)?;
            if rest.len() > 1 || (format.is_some() && cmd != "mixed-report") {
                return Err(USAGE.to_string());
            }
            let input = read_data(&args[1])?;
            let spec: Option<rustclinica_engine::mixed::MixedSpec> =
                rest.first().map(|p| read_spec(p)).transpose()?;
            let r = rustclinica_engine::analyze_mixed_source(input.source(), spec.as_ref())
                .map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}",
                &r.report_id[..12],
                &r.results_sha256[..12]
            );
            match (cmd, format) {
                ("mixed-report", Some(f)) => {
                    Ok(rustclinica_stats::mixed::render_mixed(&r.result, f))
                }
                ("mixed-report", None) => Ok(rustclinica_engine::mixed_report_markdown(&r)),
                _ => s(&r),
            }
        }
        Some("timeline-spec") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            match rustclinica_engine::suggest_timeline_source(input.source())
                .map_err(|e| e.to_string())?
            {
                Some(spec) => s(&spec),
                None => {
                    Err("no patient and time columns found; write the specification by hand".into())
                }
            }
        }
        Some(cmd @ ("timeline" | "timeline-report")) if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let format = take_format(&mut rest)?;
            let patient = take_flag_value(&mut rest, "--patient")?;
            if rest.len() > 1
                || (format.is_some() && cmd != "timeline-report")
                || rest.first().is_some_and(|a| a.starts_with("--"))
            {
                return Err(USAGE.to_string());
            }
            let input = read_data(&args[1])?;
            let mut spec: Option<rustclinica_engine::timeline::TimelineSpec> =
                rest.first().map(|p| read_spec(p)).transpose()?;
            if let Some(id) = patient {
                let mut resolved = match spec {
                    Some(s) => s,
                    None => rustclinica_engine::suggest_timeline_source(input.source())
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| {
                            "no patient and time columns found; write the specification by hand"
                                .to_string()
                        })?,
                };
                resolved.patient_id = Some(id);
                spec = Some(resolved);
            }
            let r = rustclinica_engine::analyze_timeline_source(input.source(), spec.as_ref())
                .map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}  patient {}  tracks {}",
                &r.report_id[..12],
                &r.results_sha256[..12],
                r.result.patient_id,
                r.result.tracks.len()
            );
            match (cmd, format) {
                ("timeline-report", Some(f)) => Ok(
                    rustclinica_longitudinal::timeline::render_tracks(&r.result, f),
                ),
                ("timeline-report", None) => Ok(rustclinica_engine::timeline_report_markdown(&r)),
                _ => s(&r),
            }
        }
        Some("automl-spec") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            match rustclinica_engine::suggest_automl_source(input.source())
                .map_err(|e| e.to_string())?
            {
                Some(spec) => s(&spec),
                None => {
                    Err("no binary outcome and predictor columns found; write the specification by hand".into())
                }
            }
        }
        Some(cmd @ ("automl" | "automl-report")) if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let format = take_format(&mut rest)?;
            let preset_str = take_flag_value(&mut rest, "--preset")?;
            if rest.len() > 1
                || (format.is_some() && cmd != "automl-report")
                || rest.first().is_some_and(|a| a.starts_with("--"))
            {
                return Err(USAGE.to_string());
            }
            let input = read_data(&args[1])?;
            let mut spec: Option<rustclinica_engine::AutoMlSpec> =
                rest.first().map(|p| read_spec(p)).transpose()?;
            if let Some(p) = preset_str {
                let preset: rustclinica_engine::SearchPreset =
                    serde_json::from_value(serde_json::Value::String(p.clone())).map_err(|_| {
                        format!("unknown preset '{p}': use quick, standard or thorough")
                    })?;
                let mut resolved = match spec {
                    Some(s) => s,
                    None => rustclinica_engine::suggest_automl_source(input.source())
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| {
                            "no binary outcome and predictor columns found; write the specification by hand"
                                .to_string()
                        })?,
                };
                resolved.preset = preset;
                spec = Some(resolved);
            }
            let r = rustclinica_engine::analyze_automl_source(input.source(), spec.as_ref())
                .map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            let top = &r.result.leaderboard[r.result.recommended_index];
            eprintln!(
                "report {}  results {}  advisory #1: {} (CV AUROC {:.3}, score {:.4})",
                &r.report_id[..12],
                &r.results_sha256[..12],
                top.name,
                top.cv_auroc,
                top.objective_score,
            );
            match (cmd, format) {
                ("automl-report", Some(f)) => {
                    Ok(rustclinica_engine::render_leaderboard(&r.result, f))
                }
                ("automl-report", None) => Ok(rustclinica_engine::automl_report_markdown(&r)),
                _ => s(&r),
            }
        }
        Some("workflow-preset") if (1..=2).contains(&args.len()) => {
            let name = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("clinical_prediction");
            let spec = rustclinica_engine::WorkflowSpec::preset(name)?;
            s(&spec)
        }
        Some("workflow-validate") if args.len() == 2 => {
            let spec: rustclinica_engine::WorkflowSpec = read_spec(&args[1])?;
            let v = rustclinica_engine::validate_workflow(&spec);
            eprintln!(
                "workflow '{}': {} ({} error(s), {} warning(s))",
                spec.name,
                if v.valid { "valid" } else { "INVALID" },
                v.errors.len(),
                v.warnings.len(),
            );
            s(&v)
        }
        Some(cmd @ ("workflow-run" | "workflow-report")) if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let format = take_format(&mut rest)?;
            let preset_str = take_flag_value(&mut rest, "--preset")?;
            if rest.len() > 1
                || (format.is_some() && cmd != "workflow-report")
                || rest.first().is_some_and(|a| a.starts_with("--"))
            {
                return Err(USAGE.to_string());
            }
            if rest.len() == 1 && preset_str.is_some() {
                return Err("give either a workflow spec file or --preset, not both".into());
            }
            let input = read_data(&args[1])?;
            let spec: rustclinica_engine::WorkflowSpec = match (rest.first(), preset_str.as_deref())
            {
                (Some(p), None) => read_spec(p)?,
                (None, Some(name)) => rustclinica_engine::WorkflowSpec::preset(name)?,
                (None, None) => rustclinica_engine::WorkflowSpec::preset("clinical_prediction")?,
                (Some(_), Some(_)) => unreachable!("checked above"),
            };
            let r = rustclinica_engine::run_workflow_source(input.source(), &spec)
                .map_err(|e| e.to_string())?;
            for w in &r.result.warnings {
                eprintln!("warning: {w}");
            }
            eprintln!(
                "report {}  results {}  nodes {} ({} ok, {} warn)",
                &r.report_id[..12],
                &r.results_sha256[..12],
                r.result.nodes.len(),
                r.result.n_succeeded,
                r.result.n_warnings,
            );
            match (cmd, format) {
                ("workflow-report", Some(f)) => {
                    Ok(rustclinica_engine::render_workflow_summary(&r.result, f))
                }
                ("workflow-report", None) => Ok(rustclinica_engine::workflow_report_markdown(&r)),
                _ => s(&r),
            }
        }
        Some("waveform-spec") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            match rustclinica_engine::suggest_waveform_source(input.source())
                .map_err(|e| e.to_string())?
            {
                Some(spec) => s(&spec),
                None => Err(
                    "no signal columns or sampling rate found; write the specification by hand"
                        .into(),
                ),
            }
        }
        Some(cmd @ ("waveform" | "waveform-report" | "waveform-features")) if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let mut format = None;
            if let Some(i) = rest.iter().position(|a| a == "--format") {
                let f = rest
                    .get(i + 1)
                    .ok_or("--format needs a value: markdown, html, latex or csv")?;
                format = Some(
                    serde_json::from_value::<rustclinica_stats::table_one::TableFormat>(
                        serde_json::Value::String(f.clone()),
                    )
                    .map_err(|_| {
                        format!("unknown format '{f}': use markdown, html, latex or csv")
                    })?,
                );
                rest.drain(i..=i + 1);
            }
            if rest.len() > 1 || (format.is_some() && cmd != "waveform-report") {
                return Err(USAGE.to_string());
            }
            let input = read_data(&args[1])?;
            let spec: Option<rustclinica_engine::waveform::WaveformSpec> = match rest.first() {
                Some(p) => Some(
                    serde_json::from_str(&read(p)?)
                        .map_err(|e| format!("invalid specification: {e}"))?,
                ),
                None => None,
            };
            let r = rustclinica_engine::analyze_waveform_source(input.source(), spec.as_ref())
                .map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}",
                &r.report_id[..12],
                &r.results_sha256[..12]
            );
            match (cmd, format) {
                ("waveform-report", Some(f)) => Ok(
                    rustclinica_longitudinal::waveform::render_quality(&r.result, f),
                ),
                ("waveform-report", None) => Ok(rustclinica_engine::waveform_report_markdown(&r)),
                ("waveform-features", _) => Ok(
                    rustclinica_longitudinal::waveform::feature_table_csv(&r.result)
                        .trim_end()
                        .to_string(),
                ),
                _ => s(&r),
            }
        }
        Some("ews-spec") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            match rustclinica_engine::suggest_ews_source(input.source())
                .map_err(|e| e.to_string())?
            {
                Some(spec) => s(&spec),
                None => {
                    Err("no patient and time columns found; write the specification by hand".into())
                }
            }
        }
        Some(cmd @ ("ews" | "ews-report")) if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let mut format = None;
            if let Some(i) = rest.iter().position(|a| a == "--format") {
                let f = rest
                    .get(i + 1)
                    .ok_or("--format needs a value: markdown, html, latex or csv")?;
                format = Some(
                    serde_json::from_value::<rustclinica_stats::table_one::TableFormat>(
                        serde_json::Value::String(f.clone()),
                    )
                    .map_err(|_| {
                        format!("unknown format '{f}': use markdown, html, latex or csv")
                    })?,
                );
                rest.drain(i..=i + 1);
            }
            if rest.len() > 1 || (format.is_some() && cmd == "ews") {
                return Err(USAGE.to_string());
            }
            let input = read_data(&args[1])?;
            let spec: Option<rustclinica_engine::longitudinal::EwsSpec> = match rest.first() {
                Some(p) => Some(
                    serde_json::from_str(&read(p)?)
                        .map_err(|e| format!("invalid specification: {e}"))?,
                ),
                None => None,
            };
            let r = rustclinica_engine::analyze_ews_source(input.source(), spec.as_ref())
                .map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}",
                &r.report_id[..12],
                &r.results_sha256[..12]
            );
            match (cmd, format) {
                ("ews-report", Some(f)) => Ok(
                    rustclinica_longitudinal::trajectory::render_patients(&r.result, f),
                ),
                ("ews-report", None) => Ok(rustclinica_engine::ews_report_markdown(&r)),
                _ => s(&r),
            }
        }
        Some("sample") if args.len() == 2 && args[1] == "survival" => {
            Ok(rustclinica_engine::sample::generate_survival()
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
        Some("keygen") if args.len() == 2 => keygen(&args[1]),
        Some("stats-plan") if args.len() == 2 => {
            let input = read_data(&args[1])?;
            let (d, _) = input.source().load().map_err(|e| e.to_string())?;
            s(&default_statistics_config(&d))
        }
        Some(cmd @ ("stats" | "stats-report")) if (2..=3).contains(&args.len()) => {
            let input = read_data(&args[1])?;
            let cfg: StatisticsConfig = match args.get(2) {
                Some(p) => {
                    serde_json::from_str(&read(p)?).map_err(|e| format!("invalid plan: {e}"))?
                }
                None => {
                    let (d, _) = input.source().load().map_err(|e| e.to_string())?;
                    default_statistics_config(&d)
                }
            };
            let r = analyze_source(input.source(), &cfg).map_err(|e| e.to_string())?;
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}",
                &r.report_id[..12],
                &r.results_sha256[..12]
            );
            if cmd == "stats-report" {
                Ok(rustclinica_engine::statistics_markdown(&r))
            } else {
                s(&r)
            }
        }
        Some("power-plan") if args.len() == 1 => s(&rustclinica_engine::default_power_plan()),
        Some(cmd @ ("power" | "power-report")) if args.len() <= 2 => {
            let plan: rustclinica_stats::power::PowerPlan = match args.get(1) {
                Some(p) => {
                    serde_json::from_str(&read(p)?).map_err(|e| format!("invalid plan: {e}"))?
                }
                None => rustclinica_engine::default_power_plan(),
            };
            let r = rustclinica_engine::plan_power(&plan);
            for st in &r.trace.steps {
                for w in &st.warnings {
                    eprintln!("{}: {w}", st.title);
                }
            }
            eprintln!(
                "report {}  results {}",
                &r.report_id[..12],
                &r.results_sha256[..12]
            );
            if cmd == "power-report" {
                Ok(rustclinica_engine::power_report_markdown(&r))
            } else {
                s(&r)
            }
        }
        Some("table1") if args.len() >= 2 => {
            let mut rest: Vec<String> = args[2..].to_vec();
            let mut format = rustclinica_stats::table_one::TableFormat::Markdown;
            if let Some(i) = rest.iter().position(|a| a == "--format") {
                let f = rest
                    .get(i + 1)
                    .ok_or("--format needs a value: markdown, html, latex or csv")?;
                format =
                    serde_json::from_value(serde_json::Value::String(f.clone())).map_err(|_| {
                        format!("unknown format '{f}': use markdown, html, latex or csv")
                    })?;
                rest.drain(i..i + 2);
            }
            if rest.len() > 1 {
                return Err(
                    "usage: rustclinica table1 <data> [group] [--format markdown|html|latex|csv]"
                        .into(),
                );
            }
            let input = read_data(&args[1])?;
            let (d, _) = input.source().load().map_err(|e| e.to_string())?;
            let mut cfg = default_statistics_config(&d);
            if let (Some(g), Some(rustclinica_stats::analysis::AnalysisSpec::TableOne(t))) =
                (rest.first(), cfg.plan.analyses.first_mut())
            {
                t.group = Some(g.clone());
            }
            let r = analyze_source(input.source(), &cfg).map_err(|e| e.to_string())?;
            match r.results.first().map(|x| &x.output) {
                Some(rustclinica_stats::analysis::AnalysisOutput::TableOne(t)) => {
                    Ok(rustclinica_stats::table_one::render(t, format))
                }
                _ => Err(r
                    .trace
                    .steps
                    .iter()
                    .flat_map(|s| s.warnings.clone())
                    .collect::<Vec<_>>()
                    .join("\n")),
            }
        }
        Some("sign") => sign(&args[1..]),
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
        Some(cmd @ ("sentinel" | "sentinel-report")) if args.len() >= 4 => {
            let mut rest: Vec<String> = args[4..].to_vec();
            let format = take_format(&mut rest)?;
            if rest.len() > 1 || (format.is_some() && cmd == "sentinel") {
                return Err(USAGE.to_string());
            }
            let rec = record_arg(&args[1])?;
            let ref_in = read_data(&args[2])?;
            let dep_in = read_data(&args[3])?;
            let spec: Option<rustclinica_engine::SentinelSpec> = match rest.first() {
                Some(p) => Some(read_spec(p)?),
                None => None,
            };
            let r = rustclinica_engine::analyze_sentinel_source(
                &rec,
                ref_in.source(),
                dep_in.source(),
                spec.as_ref(),
            )
            .map_err(|e| e.to_string())?;
            eprintln!(
                "sentinel status: {}  max_psi: {:.3}  report: {}  results: {}",
                r.result.status.as_str(),
                r.result.max_feature_psi,
                &r.report_id[..12],
                &r.results_sha256[..12]
            );
            for w in &r.result.warnings {
                eprintln!("warning: {w}");
            }
            match (cmd, format) {
                ("sentinel-report", Some(f)) => {
                    Ok(rustclinica_engine::render_drift_table(&r.result, f))
                }
                ("sentinel-report", None) => Ok(rustclinica_engine::sentinel_report_markdown(&r)),
                _ => s(&r),
            }
        }
        Some("registry") => registry_cmd(&args[1..]),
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

fn registry_cmd(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("list") => {
            let (rest, opts) = take_opts(&args[1..], &["--dir"])?;
            if !rest.is_empty() {
                return Err("usage: rustclinica registry list [--dir DIR]".into());
            }
            let dir = opt(&opts, "--dir").unwrap_or(rustclinica_store::DEFAULT_REGISTRY_DIR);
            let reg = rustclinica_store::ModelRegistry::open(dir)?;
            s(&reg.list()?)
        }
        Some("register") => {
            let (rest, opts) = take_opts(
                &args[1..],
                &["--name", "--intended-use", "--version", "--actor", "--dir"],
            )?;
            let [record_path] = rest.as_slice() else {
                return Err(
                    "usage: rustclinica registry register <record.json> --name NAME --intended-use TEXT [--dir DIR]"
                        .into(),
                );
            };
            let name = opt(&opts, "--name").ok_or("--name is required")?;
            let intended_use = opt(&opts, "--intended-use").ok_or("--intended-use is required")?;
            let version: u32 = match opt(&opts, "--version") {
                Some(v) => v
                    .parse()
                    .map_err(|_| format!("invalid --version '{v}': expected positive integer"))?,
                None => 1,
            };
            let actor = opt(&opts, "--actor")
                .map(String::from)
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_else(|| "cli-user".into());
            let dir = opt(&opts, "--dir").unwrap_or(rustclinica_store::DEFAULT_REGISTRY_DIR);
            let rec = record_arg(record_path)?;
            let model_family = serde_json::to_value(&rec.config.model)
                .ok()
                .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(String::from))
                .unwrap_or_else(|| "unknown".into());
            let card = rustclinica_store::create_model_card(
                name,
                version,
                &rec.experiment_id,
                &rec.results_sha256,
                &model_family,
                intended_use,
                rec.test_evaluation.auroc.unwrap_or(0.0),
                rec.test_evaluation.brier,
                &actor,
                &now_rfc3339(),
            )?;
            let reg = rustclinica_store::ModelRegistry::open(dir)?;
            let saved = reg.register(&card)?;
            s(&saved)
        }
        Some("promote") => {
            let (rest, opts) = take_opts(
                &args[1..],
                &[
                    "--to",
                    "--approver",
                    "--role",
                    "--rationale",
                    "--decision",
                    "--actor",
                    "--dir",
                ],
            )?;
            let [model_id] = rest.as_slice() else {
                return Err(
                    "usage: rustclinica registry promote <model_id> --to <stage> [--approver NAME --role ROLE --rationale TEXT] [--dir DIR]"
                        .into(),
                );
            };
            let to_raw = opt(&opts, "--to").ok_or("--to <stage> is required")?;
            let target: rustclinica_store::ModelStage = to_raw.parse()?;
            let now = now_rfc3339();
            let approval = match (
                opt(&opts, "--approver"),
                opt(&opts, "--role"),
                opt(&opts, "--rationale"),
            ) {
                (None, None, None) => None,
                (a, r, rat) => Some(rustclinica_store::GovernanceApproval {
                    approver: a.unwrap_or("").to_string(),
                    role: r.unwrap_or("").to_string(),
                    decision: opt(&opts, "--decision").unwrap_or("approved").to_string(),
                    rationale: rat.unwrap_or("").to_string(),
                    recorded_at: now.clone(),
                    signature_hex: None,
                }),
            };
            let actor = opt(&opts, "--actor")
                .or_else(|| opt(&opts, "--approver"))
                .map(String::from)
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_else(|| "cli-user".into());
            let dir = opt(&opts, "--dir").unwrap_or(rustclinica_store::DEFAULT_REGISTRY_DIR);
            let reg = rustclinica_store::ModelRegistry::open(dir)?;
            let updated = reg.promote(model_id, target, approval, &actor, &now)?;
            s(&updated)
        }
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("verify") {
        return match verify(&args[1..]) {
            Ok(out) => {
                println!("{out}");
                ExitCode::SUCCESS
            }
            Err(CheckFailed(e)) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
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

/// Remove `--format F` from the arguments and parse it.
fn take_format(
    rest: &mut Vec<String>,
) -> Result<Option<rustclinica_stats::table_one::TableFormat>, String> {
    let Some(i) = rest.iter().position(|a| a == "--format") else {
        return Ok(None);
    };
    let f = rest
        .get(i + 1)
        .ok_or("--format needs a value: markdown, html, latex or csv")?
        .clone();
    rest.drain(i..=i + 1);
    serde_json::from_value(serde_json::Value::String(f.clone()))
        .map(Some)
        .map_err(|_| format!("unknown format '{f}': use markdown, html, latex or csv"))
}

/// Remove `<flag> VALUE` from the arguments and return the value.
fn take_flag_value(rest: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    let Some(i) = rest.iter().position(|a| a == flag) else {
        return Ok(None);
    };
    let v = rest
        .get(i + 1)
        .ok_or_else(|| format!("{flag} needs a value"))?
        .clone();
    rest.drain(i..=i + 1);
    Ok(Some(v))
}

/// Read a JSON specification file.
fn read_spec<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, String> {
    serde_json::from_str(&read(path)?).map_err(|e| format!("invalid specification: {e}"))
}
