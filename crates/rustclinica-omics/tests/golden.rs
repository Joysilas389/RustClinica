//! Comparisons with reference values computed in R by `validation/omics/make_golden.R` on the
//! synthetic fixture `tests/golden/fixture.csv` (120 samples × 40 proteins).
//!
//! Association results (glm and lm) agree to 1e-9 relative for linear models and 1e-5
//! relative for logistic models (both stop IRLS on a small change in deviance, at slightly
//! different points, and p-values amplify the difference).
//!
//! Elastic-net coefficients agree with glmnet (`thresh = 1e-14`) to 1e-6 absolute; AUROC,
//! its DeLong interval and the paired DeLong test agree with pROC to 1e-10.
//!
//! Tolerances: quantities computed in closed form (medians, IQRs) agree to 1e-12; iterative ones
//! (PCA by subspace iteration versus LAPACK SVD in `prcomp`) to 1e-8 absolute, after aligning
//! the arbitrary sign of each component.

use rustclinica_data::ingest::read_csv;
use rustclinica_omics::data::{import_wide, OmicsDataset, Scale, WideColumns};
use rustclinica_omics::linalg::quantile_sorted;
use rustclinica_omics::normalise::{
    fit_normaliser, normalise, plate_diagnostics, Imputation, NormaliseSpec,
};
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
        "normalise" => include_str!("golden/normalise.json"),
        "knn" => include_str!("golden/knn.json"),
        "association" => include_str!("golden/association.json"),
        "risk" => include_str!("golden/risk.json"),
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

fn opt_nums(v: &Value) -> Vec<Option<f64>> {
    v.as_array().unwrap().iter().map(|x| x.as_f64()).collect()
}

#[test]
fn plate_centring_matches_r() {
    let d = fixture();
    let g = golden("normalise");
    let spec = NormaliseSpec {
        plate_centring: true,
        ..Default::default()
    };
    let (o, _, _) = normalise(&d, &spec).unwrap();
    for (a, b) in o.values.iter().zip(opt_nums(&g["centred"])) {
        match (a, b) {
            (Some(a), Some(b)) => close(*a, b, 1e-12, "plate-centred value"),
            (None, None) => {}
            _ => panic!("missingness differs"),
        }
    }
}

#[test]
fn half_min_imputation_matches_r() {
    let d = fixture();
    let g = golden("normalise");
    let spec = NormaliseSpec {
        imputation: Imputation::HalfMin,
        ..Default::default()
    };
    let (o, _, _) = normalise(&d, &spec).unwrap();
    for (a, b) in o.values.iter().zip(opt_nums(&g["half_min"])) {
        close(a.unwrap(), b.unwrap(), 1e-12, "half-min value");
    }
}

#[test]
fn plate_r_squared_matches_lm() {
    let d = fixture();
    let g = golden("normalise");
    let diag = plate_diagnostics(&d);
    for (a, b) in diag.r_squared.iter().zip(nums(&g["plate_r_squared"])) {
        close(*a, b, 1e-10, "plate R²");
    }
}

#[test]
fn knn_imputation_matches_sklearn() {
    let d = fixture();
    let g = golden("knn");
    let train: Vec<usize> = (0..80).collect();
    let spec = NormaliseSpec {
        imputation: Imputation::Knn { k: 5 },
        ..Default::default()
    };
    let params = fit_normaliser(&d, &train, &spec).unwrap();
    let (o, _) = params.apply(&d).unwrap();
    let want = opt_nums(&g["imputed"]);
    let mut checked = 0;
    for (k, w) in want.iter().enumerate() {
        match w {
            Some(w) => {
                assert!(d.values[k].is_none());
                close(o.values[k].unwrap(), *w, 1e-10, "kNN-imputed value");
                checked += 1;
            }
            None => assert_eq!(o.values[k], d.values[k]),
        }
    }
    assert!(checked > 10, "only {checked} imputed values checked");
}

fn linked_fixture() -> rustclinica_omics::data::Linked {
    use rustclinica_omics::data::{link_clinical, LinkBy};
    let csv = include_str!("golden/fixture.csv");
    let (d, _) = read_csv(csv, &Default::default()).unwrap();
    let (l, _) = link_clinical(&fixture(), &d, "sample_id", LinkBy::Sample, true).unwrap();
    l
}

fn rel(a: f64, b: f64, tol: f64, what: &str) {
    assert!(
        (a - b).abs() <= tol * b.abs().max(1e-300),
        "{what}: rust {a} vs R {b} (relative tolerance {tol})"
    );
}

fn check_assoc(r: &rustclinica_omics::assoc::AssocResult, g: &Value, tol: f64) {
    assert_eq!(r.proteins.len(), 40);
    for (k, a) in r.proteins.iter().enumerate() {
        assert_eq!(a.n as f64, nums(&g["n"])[k]);
        rel(a.estimate, nums(&g["estimate"])[k], tol, "estimate");
        rel(a.std_error, nums(&g["se"])[k], tol, "standard error");
        rel(a.p_value, nums(&g["p"])[k], tol, "p-value");
        rel(a.ci.0, nums(&g["ci_low"])[k], tol, "CI low");
        rel(a.ci.1, nums(&g["ci_high"])[k], tol, "CI high");
        rel(a.q_value, nums(&g["q"])[k], tol, "BH q");
        rel(a.p_bonferroni, nums(&g["bonferroni"])[k], tol, "Bonferroni");
    }
}

#[test]
fn association_matches_glm_and_lm() {
    use rustclinica_omics::assoc::{associate, AssocSpec, Direction};
    use rustclinica_stats::regression::Family;
    let l = linked_fixture();
    let g = golden("association");
    let (r, _) = associate(
        &l,
        &AssocSpec::new("gdm", Family::Logistic, &["age", "bmi", "parity"]),
    )
    .unwrap();
    check_assoc(&r, &g["logistic"], 1e-5);
    let (r, _) = associate(
        &l,
        &AssocSpec::new("glucose_1h", Family::Linear, &["age", "bmi"]),
    )
    .unwrap();
    check_assoc(&r, &g["linear"], 1e-9);
    let mut spec = AssocSpec::new("bmi", Family::Linear, &["age"]);
    spec.direction = Direction::ProteinOnExposure;
    let (r, _) = associate(&l, &spec).unwrap();
    check_assoc(&r, &g["reverse"], 1e-9);
}

/// Mean-imputed, scaled columns (as R `scale`), row-major rows.
fn scaled(cols: Vec<Vec<Option<f64>>>) -> Vec<Vec<f64>> {
    let n = cols[0].len();
    let z: Vec<Vec<f64>> = cols
        .iter()
        .map(|c| {
            let obs: Vec<f64> = c.iter().flatten().copied().collect();
            let m = obs.iter().sum::<f64>() / obs.len() as f64;
            let v: Vec<f64> = c.iter().map(|x| x.unwrap_or(m)).collect();
            let sd = (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
            v.iter().map(|x| (x - m) / sd).collect()
        })
        .collect();
    (0..n).map(|i| z.iter().map(|c| c[i]).collect()).collect()
}

#[test]
fn elastic_net_path_matches_glmnet() {
    use rustclinica_ml::elastic_net::ElasticNetLogistic;
    let d = fixture();
    let l = linked_fixture();
    let g = golden("risk");
    let n = d.n_samples();
    let y: Vec<f64> = l
        .clinical
        .column("gdm")
        .unwrap()
        .as_numeric()
        .unwrap()
        .iter()
        .map(|v| v.unwrap())
        .collect();
    let prot: Vec<Vec<Option<f64>>> = (0..d.n_features()).map(|j| d.column(j)).collect();
    let clin: Vec<Vec<Option<f64>>> = ["age", "bmi", "parity"]
        .iter()
        .map(|c| l.clinical.column(c).unwrap().as_numeric().unwrap().to_vec())
        .collect();
    // glmnet's objective is the mean loss: our lambda = n × glmnet's.
    let lambdas: Vec<f64> = nums(&g["lambda_glmnet"])
        .iter()
        .map(|l| l * n as f64)
        .collect();
    let z = scaled(prot.clone());
    let ones = vec![1.0; z[0].len()];
    let path = ElasticNetLogistic::fit_path(&z, &y, &lambdas, 0.5, &ones, 1000, 1e-14).unwrap();
    for (m, want) in path.iter().zip(g["proteins_alpha_0_5"].as_array().unwrap()) {
        let want = nums(want);
        close(m.intercept, want[0], 1e-6, "intercept");
        for (a, b) in m.coefficients.iter().zip(&want[1..]) {
            close(*a, *b, 1e-6, "coefficient");
        }
    }
    // Clinical predictors unpenalised; glmnet rescales penalty factors to sum to p.
    let mut cols = clin;
    cols.extend(prot);
    let zc = scaled(cols);
    let s = g["penalty_factor_scale"].as_f64().unwrap();
    let pf: Vec<f64> = (0..zc[0].len())
        .map(|j| if j < 3 { 0.0 } else { s })
        .collect();
    let path = ElasticNetLogistic::fit_path(&zc, &y, &lambdas, 1.0, &pf, 1000, 1e-14).unwrap();
    for (m, want) in path.iter().zip(g["combined_lasso"].as_array().unwrap()) {
        let want = nums(want);
        close(m.intercept, want[0], 1e-6, "intercept");
        for (a, b) in m.coefficients.iter().zip(&want[1..]) {
            close(*a, *b, 1e-6, "coefficient");
        }
    }
}

#[test]
fn roc_and_delong_match_proc() {
    use rustclinica_core::{Column, Dataset};
    use rustclinica_stats::diagnostic::{roc, RocSpec};
    let d = fixture();
    let l = linked_fixture();
    let g = golden("risk");
    // pROC was given the mean-imputed proteins 1 and 2.
    let imputed = |j: usize| -> Vec<Option<f64>> {
        let c = d.column(j);
        let obs: Vec<f64> = c.iter().flatten().copied().collect();
        let m = obs.iter().sum::<f64>() / obs.len() as f64;
        c.iter().map(|v| Some(v.unwrap_or(m))).collect()
    };
    let ds = Dataset::new(
        vec!["y".into(), "a".into(), "b".into()],
        vec![
            l.clinical.column("gdm").unwrap().clone(),
            Column::Numeric(imputed(0)),
            Column::Numeric(imputed(1)),
        ],
        (1..=d.n_samples()).collect(),
    )
    .unwrap();
    let r = roc(
        &ds,
        &RocSpec {
            reference: "y".into(),
            reference_positive: None,
            markers: vec!["a".into(), "b".into()],
            directions: vec![],
        },
    )
    .unwrap();
    close(r.markers[0].auc, g["auc1"].as_f64().unwrap(), 1e-10, "AUC");
    close(r.markers[1].auc, g["auc2"].as_f64().unwrap(), 1e-10, "AUC");
    let ci = nums(&g["auc1_ci"]);
    close(r.markers[0].ci.0, ci[0], 1e-10, "DeLong CI low");
    close(r.markers[0].ci.1, ci[1], 1e-10, "DeLong CI high");
    close(
        r.comparisons[0].test.statistic,
        g["delong_z"].as_f64().unwrap(),
        1e-9,
        "DeLong z",
    );
    close(
        r.comparisons[0].test.p_value,
        g["delong_p"].as_f64().unwrap(),
        1e-10,
        "DeLong p",
    );
}
