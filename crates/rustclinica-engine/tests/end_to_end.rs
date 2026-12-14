//! End-to-end tests of the Phase 1 clinical ML workflow on the synthetic dataset.

use rustclinica_engine::sample::generate;
use rustclinica_engine::{default_config, inspect, run_pipeline, verify_reproduction};
use rustclinica_ml::ModelConfig;

const COMMITTED: &str = include_str!("../../../examples/data/synthetic_deterioration.csv");

#[test]
fn committed_sample_matches_generator() {
    assert_eq!(COMMITTED, generate(), "regenerate with: cargo run -p rustclinica-cli -- sample > examples/data/synthetic_deterioration.csv");
}

#[test]
fn inspection_finds_injected_problems() {
    let ins = inspect(COMMITTED).unwrap();
    assert_eq!(ins.profile.rows, 1208);
    let checks: Vec<&str> = ins
        .quality
        .issues
        .iter()
        .map(|i| i.check.as_str())
        .collect();
    assert!(checks.contains(&"duplicates"));
    assert!(checks.contains(&"plausibility"));
    assert!(checks.contains(&"missingness"));
    let dup = ins
        .quality
        .issues
        .iter()
        .find(|i| i.check == "duplicates")
        .unwrap();
    assert_eq!(dup.affected_count, 8);
    assert_eq!(ins.suggested_config.target, "outcome");
    assert_eq!(ins.suggested_config.id_columns, vec!["patient_id"]);
}

#[test]
fn full_workflow_runs_and_is_traced() {
    let (d, _) = rustclinica_data::read_csv(COMMITTED, &Default::default()).unwrap();
    let cfg = default_config(&d);
    let r = run_pipeline(COMMITTED, &cfg).unwrap();
    // 1208 rows − 8 duplicates − 4 missing outcomes
    let clean = r.trace.steps.iter().find(|s| s.id == "clean").unwrap();
    assert_eq!(clean.output.rows, 1196);
    assert_eq!(clean.excluded_rows.len(), 12);
    assert_eq!(
        clean.value_changes_total, 6,
        "six injected implausible values set to missing"
    );
    let auc = r.test_evaluation.auroc.unwrap();
    assert!(auc > 0.70 && auc < 0.95, "test AUROC {auc}");
    assert_eq!(r.test_predictions.len(), r.test_evaluation.n);
    // every step names real source code
    for s in &r.trace.steps {
        for imp in &s.implementation {
            assert!(
                !imp.source.contains("not found"),
                "{} -> {}",
                s.id,
                imp.function
            );
        }
    }
    let ids: Vec<&str> = r.trace.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "ingest",
            "quality",
            "clean",
            "split",
            "impute",
            "encode",
            "scale",
            "train",
            "cross_validate",
            "evaluate_train",
            "evaluate_test",
            "subgroup_performance",
            "permutation_importance",
            "local_explanations"
        ]
    );
    // the fairness screen covers the suggested subgroups (sex, age bands)
    let f = r
        .fairness
        .as_ref()
        .expect("subgroups are suggested for the sample");
    let cols: Vec<&str> = f.analyses.iter().map(|a| a.column.as_str()).collect();
    assert_eq!(cols, ["age", "sex"]);
    let n: usize = f.analyses[1].groups.iter().map(|g| g.n).sum();
    assert_eq!(n, r.test_evaluation.n);
    // coefficient signs must agree with the documented generating model
    if let rustclinica_ml::TrainedModel::LogisticRegression(m) = &r.model {
        let beta = |name: &str| {
            m.coefficients[r
                .preprocessor
                .feature_names
                .iter()
                .position(|f| f == name)
                .unwrap()]
        };
        assert!(beta("age") > 0.0);
        assert!(beta("systolic_bp") < 0.0);
        assert!(beta("lactate") > 0.0);
        assert!(beta("diabetes=yes") > 0.0);
    } else {
        panic!("default model should be logistic regression");
    }
}

#[test]
fn experiments_reproduce_exactly() {
    let (d, _) = rustclinica_data::read_csv(COMMITTED, &Default::default()).unwrap();
    let cfg = default_config(&d);
    let r = run_pipeline(COMMITTED, &cfg).unwrap();
    let rep = verify_reproduction(COMMITTED, &r).unwrap();
    assert!(rep.reproduced && rep.dataset_matches);
    let mut other = cfg.clone();
    other.seed += 1;
    assert_ne!(
        run_pipeline(COMMITTED, &other).unwrap().results_sha256,
        r.results_sha256
    );
}

#[test]
fn cross_validation_reports_every_fold() {
    let (d, _) = rustclinica_data::read_csv(COMMITTED, &Default::default()).unwrap();
    let cfg = default_config(&d);
    assert_eq!(cfg.cv_folds, 5);
    let r = run_pipeline(COMMITTED, &cfg).unwrap();
    let cv = r.cross_validation.as_ref().unwrap();
    assert_eq!(cv.results.len(), 5);
    let train_rows = r
        .trace
        .steps
        .iter()
        .find(|s| s.id == "split")
        .unwrap()
        .artifacts["train_rows"]
        .as_u64()
        .unwrap() as usize;
    assert_eq!(
        cv.results.iter().map(|f| f.validation_rows).sum::<usize>(),
        train_rows
    );
    let m = cv.mean_auroc.unwrap();
    assert!(m > 0.65 && m < 0.95, "cv AUROC {m}");
    let mut off = cfg.clone();
    off.cv_folds = 0;
    let r2 = run_pipeline(COMMITTED, &off).unwrap();
    assert!(r2.cross_validation.is_none());
    assert!(r2.trace.steps.iter().all(|s| s.id != "cross_validate"));
    let mut bad = cfg.clone();
    bad.cv_folds = 50;
    assert!(run_pipeline(COMMITTED, &bad).is_err());
}

#[test]
fn decision_tree_workflow() {
    let (d, _) = rustclinica_data::read_csv(COMMITTED, &Default::default()).unwrap();
    let mut cfg = default_config(&d);
    cfg.model = ModelConfig::DecisionTree {
        max_depth: 4,
        min_samples_leaf: 20,
    };
    let r = run_pipeline(COMMITTED, &cfg).unwrap();
    assert!(r.test_evaluation.auroc.unwrap() > 0.6);
}

#[test]
fn leakage_is_rejected() {
    let (d, _) = rustclinica_data::read_csv(COMMITTED, &Default::default()).unwrap();
    let mut cfg = default_config(&d);
    cfg.features.push("outcome".into());
    assert!(run_pipeline(COMMITTED, &cfg).is_err());
    let mut cfg = default_config(&d);
    cfg.features.push("patient_id".into());
    assert!(run_pipeline(COMMITTED, &cfg).is_err());
}

#[test]
fn record_round_trips_through_json() {
    let (d, _) = rustclinica_data::read_csv(COMMITTED, &Default::default()).unwrap();
    let r = run_pipeline(COMMITTED, &default_config(&d)).unwrap();
    let json = serde_json::to_string(&r).unwrap();
    let back: rustclinica_engine::ExperimentRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(
        rustclinica_engine::pipeline::results_hash(&back),
        r.results_sha256
    );
}

#[test]
fn parquet_input_gives_the_same_model_as_csv() {
    use rustclinica_engine::{run_pipeline_source, DataSource};
    let (d, _) = rustclinica_data::read_csv(COMMITTED, &Default::default()).unwrap();
    let pq = rustclinica_data::write_parquet(&d).unwrap();
    let cfg = default_config(&d);
    let a = run_pipeline(COMMITTED, &cfg).unwrap();
    let b = run_pipeline_source(DataSource::Parquet(&pq), &cfg).unwrap();
    // different bytes, so different dataset hash; identical data, so identical results
    assert_ne!(a.dataset_sha256, b.dataset_sha256);
    assert_eq!(a.test_evaluation, b.test_evaluation);
    assert_eq!(a.model, b.model);
    assert_eq!(b.trace.steps[0].title, "Import Parquet dataset");
    let rep = rustclinica_engine::verify_reproduction_source(DataSource::Parquet(&pq), &b).unwrap();
    assert!(rep.reproduced);
}

#[test]
fn configs_without_subgroups_keep_their_serialised_form() {
    let csv = rustclinica_engine::sample::generate();
    let (d, _) = rustclinica_data::read_csv(&csv, &Default::default()).unwrap();
    let mut cfg = rustclinica_engine::default_config(&d);
    cfg.subgroups.clear();
    let json = serde_json::to_string(&cfg).unwrap();
    assert!(!json.contains("subgroups"));
    let r = rustclinica_engine::run_pipeline(&csv, &cfg).unwrap();
    assert!(r.fairness.is_none());
    assert!(!serde_json::to_string(&r).unwrap().contains("\"fairness\""));
}

#[test]
fn bad_subgroup_specs_are_rejected() {
    let csv = rustclinica_engine::sample::generate();
    let (d, _) = rustclinica_data::read_csv(&csv, &Default::default()).unwrap();
    let mut cfg = rustclinica_engine::default_config(&d);
    cfg.subgroups = vec![rustclinica_bias::SubgroupSpec {
        column: "heart_rate".into(),
        cut_points: vec![],
    }];
    let e = rustclinica_engine::run_pipeline(&csv, &cfg)
        .unwrap_err()
        .to_string();
    assert!(e.contains("cut_points"), "{e}");
    cfg.subgroups[0].column = "outcome".into();
    assert!(rustclinica_engine::run_pipeline(&csv, &cfg).is_err());
}

#[test]
fn every_model_family_runs_explains_and_reproduces() {
    use rustclinica_ml::ModelConfig;
    let csv = rustclinica_engine::sample::generate();
    let (d, _) = rustclinica_data::read_csv(&csv, &Default::default()).unwrap();
    let mut cfg = rustclinica_engine::default_config(&d);
    cfg.cv_folds = 0;
    cfg.permutation_repeats = 2;
    let models = [
        ModelConfig::ElasticNetLogistic {
            lambda: 5.0,
            alpha: 1.0,
            max_iter: 100,
            tol: 1e-7,
        },
        ModelConfig::RandomForest {
            n_trees: 50,
            max_depth: 6,
            min_samples_leaf: 5,
            max_features: None,
            seed: 7,
        },
        ModelConfig::GradientBoosting {
            n_estimators: 60,
            learning_rate: 0.1,
            max_depth: 3,
            min_samples_leaf: 10,
            subsample: 0.8,
            seed: 7,
        },
    ];
    for m in models {
        cfg.model = m.clone();
        let r = rustclinica_engine::run_pipeline(&csv, &cfg).unwrap();
        let auc = r.test_evaluation.auroc.unwrap();
        assert!((0.65..0.95).contains(&auc), "{m:?}: AUROC {auc}");
        for s in &r.trace.steps {
            for imp in &s.implementation {
                assert!(
                    !imp.source.contains("not found"),
                    "{} -> {}",
                    s.id,
                    imp.function
                );
            }
        }
        // Local explanations decompose each prediction exactly.
        for p in r.test_predictions.iter().take(25) {
            match &p.explanation {
                rustclinica_explainability::local::LocalExplanation::PathAttribution {
                    baseline,
                    contributions,
                    prediction,
                    ..
                } => {
                    let s: f64 = baseline + contributions.iter().map(|c| c.1).sum::<f64>();
                    assert!((s - prediction).abs() < 1e-9);
                }
                rustclinica_explainability::local::LocalExplanation::Additive {
                    intercept,
                    contributions,
                    log_odds,
                    ..
                } => {
                    let s: f64 = intercept + contributions.iter().map(|c| c.1).sum::<f64>();
                    assert!((s - log_odds).abs() < 1e-9);
                }
                other => panic!("unexpected explanation {other:?}"),
            }
        }
        assert!(
            rustclinica_engine::verify_reproduction(&csv, &r)
                .unwrap()
                .reproduced
        );
    }
}

#[test]
fn penalty_tuning_selects_by_cross_validation_and_reproduces() {
    let csv = generate();
    let (d, _) = rustclinica_data::read_csv(&csv, &Default::default()).unwrap();
    let mut cfg = default_config(&d);
    cfg.model = ModelConfig::ElasticNetLogistic {
        lambda: 1.0,
        alpha: 1.0,
        max_iter: 100,
        tol: 1e-7,
    };
    cfg.tuning = Some(rustclinica_engine::TuningConfig::default_grid());
    let r = run_pipeline(&csv, &cfg).unwrap();
    let t = r.tuning.as_ref().expect("tuning result");
    assert_eq!(t.results.len(), 11);
    let best = t
        .results
        .iter()
        .min_by(|a, b| a.mean_log_loss.total_cmp(&b.mean_log_loss))
        .unwrap();
    assert_eq!(t.selected_penalty, best.penalty);
    // The fitted model uses the selected penalty, and larger penalties keep fewer features.
    match &r.model {
        rustclinica_ml::TrainedModel::ElasticNetLogistic(m) => {
            assert_eq!(m.lambda, t.selected_penalty)
        }
        other => panic!("unexpected model {other:?}"),
    }
    assert!(t.results.first().unwrap().mean_nonzero >= t.results.last().unwrap().mean_nonzero);
    assert!(r.trace.steps.iter().any(|s| s.id == "tune_penalty"));
    assert!(verify_reproduction(&csv, &r).unwrap().reproduced);
}

#[test]
fn tuning_is_omitted_when_unset_and_rejected_for_trees() {
    let csv = generate();
    let (d, _) = rustclinica_data::read_csv(&csv, &Default::default()).unwrap();
    let mut cfg = default_config(&d);
    assert!(!serde_json::to_string(&cfg).unwrap().contains("tuning"));
    let r = run_pipeline(&csv, &cfg).unwrap();
    assert!(!serde_json::to_string(&r).unwrap().contains("\"tuning\""));
    cfg.model = ModelConfig::DecisionTree {
        max_depth: 3,
        min_samples_leaf: 20,
    };
    cfg.tuning = Some(rustclinica_engine::TuningConfig::default_grid());
    assert!(run_pipeline(&csv, &cfg).is_err());
    cfg.model = ModelConfig::LogisticRegression {
        l2: 1.0,
        max_iter: 100,
        tol: 1e-8,
    };
    cfg.cv_folds = 0;
    assert!(run_pipeline(&csv, &cfg).is_err());
}

#[test]
fn neural_net_workflow_reproduces_and_explains() {
    let csv = generate();
    let (d, _) = rustclinica_data::read_csv(&csv, &Default::default()).unwrap();
    let mut cfg = default_config(&d);
    cfg.cv_folds = 0;
    cfg.permutation_repeats = 2;
    cfg.model = ModelConfig::NeuralNet {
        hidden_layers: vec![32, 16],
        activation: rustclinica_ml::Activation::Relu,
        learning_rate: 0.01,
        weight_decay: 1e-3,
        dropout: 0.1,
        epochs: 120,
        batch_size: 32,
        patience: 15,
        seed: 42,
    };
    let r = run_pipeline(&csv, &cfg).unwrap();
    let auc = r.test_evaluation.auroc.unwrap();
    assert!(
        auc > 0.70,
        "expected NeuralNet test AUROC > 0.70, got {auc}"
    );
    assert!(!r.test_predictions.is_empty());
    for s in &r.trace.steps {
        for imp in &s.implementation {
            assert!(
                !imp.source.contains("not found"),
                "{} -> {}",
                s.id,
                imp.function
            );
        }
    }
    for p in r.test_predictions.iter().take(20) {
        match &p.explanation {
            rustclinica_explainability::local::LocalExplanation::PathAttribution {
                scale,
                baseline,
                contributions,
                prediction,
                ..
            } => {
                assert_eq!(scale, "log_odds (integrated gradients)");
                assert!(!contributions.is_empty());
                let s: f64 = baseline + contributions.iter().map(|c| c.1).sum::<f64>();
                assert!(
                    (s - prediction).abs() < 0.15,
                    "IG completeness error: {}",
                    (s - prediction).abs()
                );
            }
            other => panic!("expected PathAttribution for NeuralNet, got {other:?}"),
        }
    }
    let r2 = run_pipeline(&csv, &cfg).unwrap();
    assert_eq!(r.experiment_id, r2.experiment_id);
    assert_eq!(r.results_sha256, r2.results_sha256);
    assert!(verify_reproduction(&csv, &r).unwrap().reproduced);
}
