//! Writes the small synthetic fixture that `validation/omics/make_golden.R` reads:
//! `crates/rustclinica-omics/tests/golden/fixture.csv` (120 samples × 40 proteins with the
//! clinical columns). Run from the repository root:
//! `cargo run -p rustclinica-omics --example make_fixture`.

use rustclinica_omics::sample::{synthetic_cohort, SyntheticSpec};

fn main() {
    let c = synthetic_cohort(&SyntheticSpec {
        participants: 120,
        proteins: 40,
        signal_proteins: 6,
        prevalence: 0.3,
        bad_per_kind: 0,
        seed: 42,
        ..Default::default()
    });
    let o = &c.omics;
    let clin = &c.clinical;
    let names = ["age", "bmi", "parity", "ga_weeks", "gdm", "glucose_1h"];
    let mut out = String::from("sample_id,plate");
    for n in names {
        out.push(',');
        out.push_str(n);
    }
    for f in &o.features {
        out.push(',');
        out.push_str(&f.id);
    }
    out.push('\n');
    for (i, s) in o.samples.iter().enumerate() {
        out.push_str(&s.sample_id);
        out.push(',');
        out.push_str(s.plate.as_deref().unwrap_or(""));
        for n in names {
            let v = clin.column(n).unwrap().as_numeric().unwrap()[i].unwrap();
            out.push_str(&format!(",{v}"));
        }
        for j in 0..o.n_features() {
            out.push(',');
            if let Some(v) = o.get(i, j) {
                out.push_str(&format!("{v}"));
            }
        }
        out.push('\n');
    }
    let path = "crates/rustclinica-omics/tests/golden/fixture.csv";
    std::fs::create_dir_all("crates/rustclinica-omics/tests/golden").unwrap();
    std::fs::write(path, out).unwrap();
    let truth = serde_json::to_string_pretty(&c.truth).unwrap();
    std::fs::write(
        "crates/rustclinica-omics/tests/golden/fixture_truth.json",
        truth,
    )
    .unwrap();
    println!("wrote {path}");
}
