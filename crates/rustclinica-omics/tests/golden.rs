//! Comparisons with reference values computed in R by `validation/omics/make_golden.R` on the
//! synthetic fixture `tests/golden/fixture.csv` (120 samples × 40 proteins).
//!
//! Tolerances: quantities computed in closed form (medians, IQRs) agree to 1e-12; iterative ones
//! (PCA by subspace iteration versus LAPACK SVD in `prcomp`) to 1e-8 absolute, after aligning
//! the arbitrary sign of each component.

use rustclinica_data::ingest::read_csv;
use rustclinica_omics::data::{import_wide, OmicsDataset, Scale, WideColumns};
use rustclinica_omics::linalg::quantile_sorted;
use rustclinica_omics::qc::pca_scores;
use serde_json::Value;

pub const CLINICAL: [&str; 6] = ["age", "bmi", "parity", "ga_weeks", "gdm", "glucose_1h"];

fn fixture() -> OmicsDataset {
    let csv = include_str!("golden/fixture.csv");
    let (d, _) = read_csv(csv, &Default::default()).unwrap();
    let cols = WideColumns {
        sample_id: "sample_id".into(),
        features: vec![],
        plate: Some("plate".into()),
        participant: None,
        timepoint: None,
        metadata: CLINICAL.iter().map(|s| s.to_string()).collect(),
        scale: Scale::Log2,
    };
    import_wide(&d, &cols).unwrap().0
}

fn golden(name: &str) -> Value {
    let text = match name {
        "qc" => include_str!("golden/qc.json"),
        _ => unreachable!(),
    };
    serde_json::from_str(text).unwrap()
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!(
        (a - b).abs() <= tol,
        "{what}: rust {a} vs R {b} (tolerance {tol})"
    );
}

#[test]
fn qc_pca_matches_prcomp() {
    let d = fixture();
    assert_eq!((d.n_samples(), d.n_features()), (120, 40));
    let g = golden("qc");
    let all_s: Vec<usize> = (0..d.n_samples()).collect();
    let all_p: Vec<usize> = (0..d.n_features()).collect();
    let (scores, summary) = pca_scores(&d, &all_s, &all_p).unwrap();
    assert!(summary.converged);
    for (c, key) in ["pc1", "pc2"].iter().enumerate() {
        let r = nums(&g[key]);
        let dot: f64 = r.iter().zip(&scores).map(|(a, s)| a * s[c]).sum();
        let sign = if dot < 0.0 { -1.0 } else { 1.0 };
        for (i, want) in r.iter().enumerate() {
            close(sign * scores[i][c], *want, 1e-8, key);
        }
        close(summary.sdev[c], nums(&g["sdev"])[c], 1e-10, "sdev");
        close(
            summary.variance_explained[c],
            nums(&g["variance_explained"])[c],
            1e-12,
            "variance explained",
        );
    }
}

#[test]
fn qc_median_and_iqr_match_r() {
    let d = fixture();
    let g = golden("qc");
    let (med, iqr) = (nums(&g["median"]), nums(&g["iqr"]));
    for i in 0..d.n_samples() {
        let mut v: Vec<f64> = (0..d.n_features()).filter_map(|j| d.get(i, j)).collect();
        v.sort_by(|a, b| a.total_cmp(b));
        close(quantile_sorted(&v, 0.5), med[i], 1e-12, "median");
        close(
            quantile_sorted(&v, 0.75) - quantile_sorted(&v, 0.25),
            iqr[i],
            1e-12,
            "IQR",
        );
    }
}
