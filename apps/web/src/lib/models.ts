// Model families offered in the UI, with literature-based default settings.
import type { ModelConfig } from './types';

export type ModelType = ModelConfig['type'];

export const MODEL_FAMILIES: { type: ModelType; label: string; short: string; defaults: ModelConfig }[] = [
  { type: 'logistic_regression', label: 'Logistic regression (ridge / L2)', short: 'Logistic (ridge)', defaults: { type: 'logistic_regression', l2: 1, max_iter: 100, tol: 1e-8 } },
  { type: 'elastic_net_logistic', label: 'Penalised logistic regression (LASSO / elastic net)', short: 'LASSO / elastic net', defaults: { type: 'elastic_net_logistic', lambda: 5, alpha: 1, max_iter: 100, tol: 1e-7 } },
  { type: 'decision_tree', label: 'Decision tree (CART)', short: 'Decision tree', defaults: { type: 'decision_tree', max_depth: 4, min_samples_leaf: 20 } },
  { type: 'random_forest', label: 'Random forest', short: 'Random forest', defaults: { type: 'random_forest', n_trees: 100, max_depth: 6, min_samples_leaf: 5, seed: 20260101 } },
  { type: 'gradient_boosting', label: 'Gradient-boosted trees (XGBoost-style)', short: 'Gradient boosting', defaults: { type: 'gradient_boosting', n_estimators: 100, learning_rate: 0.05, max_depth: 2, min_samples_leaf: 20, subsample: 0.8, seed: 20260101 } },
  { type: 'neural_net', label: 'Neural network (MLP)', short: 'MLP', defaults: { type: 'neural_net', hidden_layers: [32, 16], activation: 'relu', learning_rate: 0.01, weight_decay: 0.001, dropout: 0.1, epochs: 120, batch_size: 32, patience: 15, seed: 42 } },
];

/** Mirrors TuningConfig::default_grid in the Rust engine. */
export const PENALTY_GRID = [0.01, 0.0251, 0.0631, 0.1585, 0.3981, 1, 2.5119, 6.3096, 15.8489, 39.8107, 100];

export const modelLabel = (t: string) => MODEL_FAMILIES.find((m) => m.type === t)?.short ?? t.replace(/_/g, ' ');
