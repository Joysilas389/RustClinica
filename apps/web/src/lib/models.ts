// Model families offered in the UI, with literature-based default settings.
import type { ModelConfig } from './types';

export type ModelType = ModelConfig['type'];

export const MODEL_FAMILIES: { type: ModelType; label: string; short: string; defaults: ModelConfig }[] = [
  { type: 'logistic_regression', label: 'Logistic regression (ridge / L2)', short: 'Logistic (ridge)', defaults: { type: 'logistic_regression', l2: 1, max_iter: 100, tol: 1e-8 } },
  { type: 'elastic_net_logistic', label: 'Penalised logistic regression (LASSO / elastic net)', short: 'LASSO / elastic net', defaults: { type: 'elastic_net_logistic', lambda: 5, alpha: 1, max_iter: 100, tol: 1e-7 } },
  { type: 'decision_tree', label: 'Decision tree (CART)', short: 'Decision tree', defaults: { type: 'decision_tree', max_depth: 4, min_samples_leaf: 20 } },
  { type: 'random_forest', label: 'Random forest', short: 'Random forest', defaults: { type: 'random_forest', n_trees: 100, max_depth: 6, min_samples_leaf: 5, seed: 20260101 } },
  { type: 'gradient_boosting', label: 'Gradient-boosted trees (XGBoost-style)', short: 'Gradient boosting', defaults: { type: 'gradient_boosting', n_estimators: 100, learning_rate: 0.05, max_depth: 2, min_samples_leaf: 20, subsample: 0.8, seed: 20260101 } },
];

export const modelLabel = (t: string) => MODEL_FAMILIES.find((m) => m.type === t)?.short ?? t.replace(/_/g, ' ');
