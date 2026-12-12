use rustclinica_engine::{default_config, run_pipeline, sample, ExperimentRecord};
use rustclinica_store::{compare, Store, StoreError};
use std::path::PathBuf;
use std::sync::OnceLock;

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rustclinica-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn records() -> &'static (ExperimentRecord, ExperimentRecord) {
    static R: OnceLock<(ExperimentRecord, ExperimentRecord)> = OnceLock::new();
    R.get_or_init(|| {
        let csv = sample::generate();
        let (d, _) = rustclinica_data::read_csv(&csv, &Default::default()).unwrap();
        let mut cfg = default_config(&d);
        cfg.cv_folds = 0;
        let a = run_pipeline(&csv, &cfg).unwrap();
        cfg.model = rustclinica_ml::ModelConfig::DecisionTree {
            max_depth: 4,
            min_samples_leaf: 20,
        };
        let b = run_pipeline(&csv, &cfg).unwrap();
        (a, b)
    })
}

#[test]
fn save_list_load_delete() {
    let dir = temp_dir("roundtrip");
    let store = Store::open(&dir).unwrap();
    let (a, b) = records();
    let first = store.save(a, Some("sample.csv")).unwrap();
    assert!(first.created);
    assert_eq!(first.summary.dataset_name.as_deref(), Some("sample.csv"));
    assert_eq!(first.summary.model, "logistic_regression");
    // Saving the identical record again is a no-op.
    let again = store.save(a, Some("renamed.csv")).unwrap();
    assert!(!again.created);
    assert_eq!(again.summary, first.summary);
    store.save(b, None).unwrap();
    let list = store.list().unwrap();
    assert_eq!(list.len(), 2);

    let loaded = store.load(&a.experiment_id[..8]).unwrap();
    assert_eq!(loaded.results_sha256, a.results_sha256);
    assert_eq!(
        serde_json::to_string(&loaded).unwrap(),
        serde_json::to_string(a).unwrap()
    );

    assert_eq!(store.delete(&b.experiment_id).unwrap(), b.experiment_id);
    assert_eq!(store.list().unwrap().len(), 1);
    assert!(matches!(
        store.load(&b.experiment_id),
        Err(StoreError::NotFound(_))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tampered_records_are_detected() {
    let dir = temp_dir("tamper");
    let store = Store::open(&dir).unwrap();
    let (a, _) = records();
    // An edited record cannot be saved...
    let mut edited = a.clone();
    edited.test_evaluation.auroc = Some(0.99);
    assert!(matches!(
        store.save(&edited, None),
        Err(StoreError::Tampered { .. })
    ));
    // ...and an edit made on disk is reported on load.
    store.save(a, None).unwrap();
    let path = dir.join(format!("{}.record.json", a.experiment_id));
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["test_evaluation"]["brier"] = serde_json::json!(0.01);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(matches!(
        store.load(&a.experiment_id),
        Err(StoreError::Tampered { .. })
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ids_are_validated() {
    let dir = temp_dir("ids");
    let store = Store::open(&dir).unwrap();
    for bad in ["../etc", "abc", "ZZZZZZZZ", "abcdef/../x"] {
        assert!(
            matches!(store.load(bad), Err(StoreError::Invalid(_))),
            "{bad}"
        );
    }
    assert!(matches!(
        store.load("abcdef12"),
        Err(StoreError::NotFound(_))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn comparison_lists_config_and_metric_differences() {
    let (a, b) = records();
    let c = compare(a, b);
    assert!(c.same_dataset && c.same_engine_version);
    let paths: Vec<&str> = c
        .config_differences
        .iter()
        .map(|d| d.path.as_str())
        .collect();
    assert!(paths.contains(&"model.type"), "{paths:?}");
    assert!(!paths.contains(&"seed"));
    let auroc = c.test_metrics.iter().find(|m| m.metric == "auroc").unwrap();
    assert_eq!(
        auroc.difference,
        Some(b.test_evaluation.auroc.unwrap() - a.test_evaluation.auroc.unwrap())
    );
    let self_cmp = compare(a, a);
    assert!(self_cmp.config_differences.is_empty());
    assert!(self_cmp
        .test_metrics
        .iter()
        .all(|m| m.difference.unwrap_or(0.0) == 0.0));
}

#[test]
fn signatures_are_checked_kept_per_key_and_deleted_with_the_record() {
    use rustclinica_engine::RecordSigner;
    let dir = temp_dir("signatures");
    let store = Store::open(&dir).unwrap();
    let (a, b) = records();
    store.save(a, None).unwrap();
    assert!(store.signatures(&a.experiment_id).unwrap().is_empty());

    let k1 = RecordSigner::from_bytes(&[1; 32]);
    let s1 = k1.sign(a, "Reviewer one", "2026-12-12T10:00:00Z").unwrap();
    assert!(store.add_signature(&s1).unwrap());
    assert!(
        !store.add_signature(&s1).unwrap(),
        "same signature is a no-op"
    );
    let k2 = RecordSigner::from_bytes(&[2; 32]);
    store
        .add_signature(&k2.sign(a, "Reviewer two", "2026-12-12T11:00:00Z").unwrap())
        .unwrap();
    // A newer signature from the same key replaces the older one.
    let s1b = k1.sign(a, "Reviewer one", "2026-12-12T12:00:00Z").unwrap();
    assert!(store.add_signature(&s1b).unwrap());
    let sigs = store.signatures(&a.experiment_id[..8]).unwrap();
    assert_eq!(sigs.len(), 2);
    assert!(sigs.contains(&s1b) && !sigs.contains(&s1));

    // A forged signature, or one for an unsaved record, is refused.
    let mut forged = s1b.clone();
    forged.statement.signer = "Someone else".into();
    assert!(store.add_signature(&forged).is_err());
    assert!(matches!(
        store.add_signature(&k1.sign(b, "x", "t").unwrap()),
        Err(StoreError::NotFound(_))
    ));

    store.delete(&a.experiment_id).unwrap();
    assert!(!dir
        .join(format!("{}.signatures.json", a.experiment_id))
        .exists());
    let _ = std::fs::remove_dir_all(&dir);
}
