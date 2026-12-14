# 20. Clinical deep learning (MLP)

**Goal:** train a deterministic tabular multi-layer perceptron (MLP) with AdamW regularisation and
early stopping, compare it side by side with penalised logistic regression and tree ensembles on
the exact same split and cross-validation folds, inspect per-patient Integrated Gradients
attributions on the log-odds scale, and verify GlassBox provenance and bit-for-bit reproducibility.

**Program:** `crates/rustclinica/examples/20_deep_learning.rs`. Run it with
`cargo run --release -p rustclinica --example 20_deep_learning`.

This tutorial uses RustClinica's built-in synthetic inpatient deterioration dataset
(`rustclinica::sample_dataset()`, 1,208 simulated rows before cleaning). Every row is synthetic;
no row is a real person, and RustClinica is research software — not a medical device.

## Training a tabular clinical MLP

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/20_deep_learning.rs:train_mlp}}
```

```text
Neural network (MLP) · experiment 3bdb34cdaf9e
Test patients: 299 (outcome prevalence 14.7%)
AUROC:             0.769 (95% CI 0.683–0.854)
CV AUROC (train):  0.753
Brier score:       0.1094
Calibration slope: 0.717
Sensitivity:       0.227 (0.128–0.370) at threshold 0.5
Specificity:       0.965 (0.934–0.981)
Top features:      age, systolic_bp, spo2, creatinine, sex=M
Fairness flag:     age: sensitivity gap 0.400 (40 to <65 vs 65 to <80)
Fairness flag:     age: auroc gap 0.169 (<40 vs ≥80)
Fairness flag:     sex: sensitivity gap 0.122 (F vs M)
Fairness flag:     sex: ppv gap 0.261 (F vs M)

Architecture: 1217 trainable parameters, stopped at epoch 26 (best epoch 11), train loss 0.2619, val loss 0.3421
```

`Model::neural_net()` configures a compact tabular MLP (`[32, 16]` hidden units, ReLU activation,
learning rate `0.01`, weight decay `1e-3`, dropout `0.1`, up to `120` epochs, batch size `32`,
patience `15`, seed `42`). You can customise any field on `ModelConfig::NeuralNet`, including
choosing `Activation::Relu`, `Activation::Gelu` or `Activation::Tanh`.

Two regularisation mechanisms guard against overfitting on small clinical cohorts:

* **AdamW with decoupled L2 weight decay** (`beta1 = 0.9`, `beta2 = 0.999`, `eps = 1e-8`): weight
  decay shrinks weight matrices directly (`w <- w * (1 - lr * weight_decay) - lr * m_hat / (sqrt(v_hat) + eps)`)
  without penalising biases, alongside inverted dropout during training. Hidden weights use He
  normal initialisation for ReLU/GELU and Xavier normal for Tanh and the output layer; the output
  bias starts at the training marginal log-odds so initial probabilities are well centred.
* **Stratified early stopping:** whenever the training set has at least 40 rows, `fit_neural_net`
  holds out a deterministic stratified 15% internal validation split. After each epoch it evaluates
  mean binary cross-entropy on that validation split in eval mode (dropout disabled), stops if
  validation loss does not improve for `patience` consecutive epochs, and restores the weights from
  `best_epoch`. Above, training stopped at epoch 26 and restored the epoch 11 weights (`val loss
  0.3421`).

Because neural networks are sensitive to feature scale, RustClinica's default preprocessing
standardises numeric predictors using training-only mean and standard deviation before fitting.

## Comparing against classical clinical models

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/20_deep_learning.rs:compare_models}}
```

```text
Model               CV AUROC     AUROC            95% CI    Brier   Slope
Logistic (ridge)       0.762     0.794       0.712–0.876   0.1045   0.973
Random forest          0.754     0.769       0.684–0.855   0.1078   1.154
Gradient boosting      0.748     0.776       0.691–0.860   0.1101   0.842
Neural network (MLP)     0.753     0.769       0.683–0.854   0.1094   0.717
```

Always benchmark a neural network against penalised logistic regression and tree ensembles on the
exact same split, preprocessing and cross-validation folds. On moderate-sized tabular clinical
datasets without strong higher-order interactions, ridge logistic regression often achieves equal
or better discrimination and noticeably better calibration (here, slope `0.973` vs `0.717` for the
MLP). Deep learning is worth choosing when non-linear interactions demonstrably improve
out-of-sample performance and calibration — never by default.

## Local explanations with Integrated Gradients

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/20_deep_learning.rs:explain_ig}}
```

```text
Highest-risk test patient (row 541, outcome 1, predicted risk 87.6%):
Scale: log_odds (integrated gradients)  baseline=-1.816  baseline+sum=1.900  logit=1.957
  systolic_bp              +1.1330
  creatinine               +1.0651
  heart_rate               +0.5803
  wbc                      +0.4422
  diabetes=yes             -0.4179
  age                      +0.3525
```

For `TrainedModel::NeuralNet`, `explain_instance` computes **Integrated Gradients** (Sundararajan,
Taly & Yan 2017) on the log-odds scale using exact reverse-mode backpropagation
(`NeuralNet::input_gradient`):

* The baseline is the zero vector `0^p` in the preprocessed feature space, which corresponds to the
  training-set mean for standardised numeric features and the reference level for one-hot encoded
  categories (`baseline = -1.816` log-odds here).
* Gradients are averaged along the straight line `alpha * x` for `alpha in (0, 1)` using the
  Riemann midpoint rule (50 intervals in `explain_instance`) and multiplied by `x_j`.
* By the **completeness axiom** of Integrated Gradients, the baseline plus the sum of feature
  attributions equals the model's log-odds prediction up to numerical quadrature error (here,
  `baseline + sum = 1.900` vs exact `logit = 1.957`, which maps through the sigmoid to `87.6%`).

As with all post-hoc attributions, Integrated Gradients explains how the fitted network arrived at
its score for this patient; it does not establish causal effects.

## GlassBox transparency and reproducibility

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/20_deep_learning.rs:provenance}}
```

```text
GlassBox train step: Train model (1 implementation block(s))
experiment_id:  3bdb34cdaf9e
results_sha256: be5cc99da5eb
```

Even when the model itself is a neural network, the workflow stays transparent:

* The `train` GlassBox step embeds the exact compiled `fit_neural_net` Rust source via
  `@glassbox:begin fit_neural_net` / `@glassbox:end fit_neural_net`, records every hyperparameter
  and training artefact (`epochs_run`, `best_epoch`, `n_params`, `train_loss`, `val_loss`), and
  attaches explicit limitations about feature scaling and small-cohort overfitting.
* All randomness (validation split, weight initialisation, mini-batch shuffling, dropout masks)
  flows through `rustclinica_core::rng::Rng` (`xoshiro256**`) and all transcendental functions
  through `rustclinica_core::math` (`libm`), so repeated runs — across native Rust, the CLI, the
  REST API and WebAssembly in the browser — produce identical `experiment_id` and `results_sha256`
  hashes.

## Limitations and disclaimer

The numbers above come from a **synthetic dataset** generated for software verification and
teaching. They do not represent clinical performance on real patients. Before using any model in a
clinical research study, validate on real institutional data with appropriate governance, external
validation and calibration checks (see [Tutorial 8](08-external-validation.md) and
[ADR 0018](https://github.com/Joysilas389/RustClinica/blob/main/docs/adr/0018-clinical-deep-learning.md)).
