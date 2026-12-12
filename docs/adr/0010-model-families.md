# ADR 0010: Model families for clinical prediction

* Status: accepted (2026-12-12)

## Context
The user asked for models that are widely accepted, adopted and tested in clinical AI research. For
tabular clinical prediction, the methodological literature and systematic reviews point to a small set:

* **Logistic regression with shrinkage** (ridge, LASSO, elastic net) is the reference approach in
  prediction-model guidance (for example the TRIPOD+AI reporting guideline, Collins et al., BMJ 2024,
  and work by Riley, Steyerberg and colleagues on sample size and shrinkage).
* **Tree-based methods**: classification trees, random forests (Breiman 2001) and gradient boosting
  (Friedman 2001; XGBoost, Chen & Guestrin 2016) are the most frequently used machine-learning
  methods in clinical prediction studies. A systematic review of 71 studies (Christodoulou et al.,
  J Clin Epidemiol 2019) found that classification trees, random forests, neural networks and support
  vector machines were the most common, and found no average performance benefit of machine learning
  over logistic regression.

## Decision
Offer five families, all implemented in Rust in `rustclinica-ml`:

1. Ridge logistic regression (Newton–Raphson), unchanged.
2. Elastic-net logistic regression (LASSO when α = 1) by IRLS with coordinate descent, following
   glmnet (Friedman, Hastie & Tibshirani 2010). With α = 0 it reproduces the ridge fit (tested).
3. CART decision tree, unchanged.
4. Random forest: bootstrap samples, √p features per split by default, Laplace-smoothed leaves,
   probability averaging and out-of-bag AUROC.
5. Gradient-boosted trees for log-loss with Newton leaf values and second-order split gain (λ = 1),
   optional row subsampling.

All are deterministic for a given seed (in-house PRNG, libm maths), so native and WebAssembly runs
reproduce. Ensemble predictions are explained with Saabas path attribution, which sums exactly to the
prediction but is not a Shapley value; the UI says so. The Model Evaluation page can train all five on
the same split and preprocessing and recommends choosing on cross-validated performance.

Support vector machines are deferred: they do not produce probabilities without an extra calibration
step (Platt scaling), which matters for clinical risk prediction. Neural networks belong to the deep
learning work in Phase 3.

## Consequences
Records for random forests are larger (about 2 MB for 100 trees on the sample) because every tree is
stored for reproducibility and inspection. λ for the elastic net is set by the user; choosing it by
cross-validation, early stopping for boosting and TreeSHAP explanations are follow-ups.
