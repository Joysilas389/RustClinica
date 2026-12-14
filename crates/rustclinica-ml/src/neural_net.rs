//! Multi-layer perceptron (MLP) for tabular clinical prediction, with exact
//! backprop input gradients and Integrated Gradients local attribution.
//!
//! Pure Rust, deterministic across native and WebAssembly targets (all
//! transcendental calls route through [`rustclinica_core::math`] and all
//! randomness through [`rustclinica_core::rng::Rng`]).

use crate::logistic::sigmoid;
use crate::model::Classifier;
use rustclinica_core::math;
use rustclinica_core::rng::Rng;
use rustclinica_core::{Error, Result};
use serde::{Deserialize, Serialize};

/// Non-linear activation function used in hidden layers of [`NeuralNet`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activation {
    /// Rectified linear unit: `max(0, z)`.
    #[default]
    Relu,
    /// Gaussian error linear unit (tanh approximation, Hendrycks & Gimpel 2016).
    Gelu,
    /// Hyperbolic tangent: `tanh(z)`.
    Tanh,
}

/// Constant `sqrt(2 / pi)` used in the tanh approximation of GELU.
const SQRT_2_OVER_PI: f64 = 0.797_884_560_802_865_4;
/// Cubic coefficient in the tanh approximation of GELU.
const GELU_ALPHA: f64 = 0.044_715;

impl Activation {
    /// Evaluate the activation function at pre-activation `z`.
    #[inline]
    pub fn apply(self, z: f64) -> f64 {
        match self {
            Activation::Relu => {
                if z > 0.0 {
                    z
                } else {
                    0.0
                }
            }
            Activation::Gelu => {
                let u = SQRT_2_OVER_PI * (z + GELU_ALPHA * z * z * z);
                0.5 * z * (1.0 + math::tanh(u))
            }
            Activation::Tanh => math::tanh(z),
        }
    }

    /// Exact derivative of [`Self::apply`] with respect to pre-activation `z`.
    #[inline]
    pub fn derivative(self, z: f64) -> f64 {
        match self {
            Activation::Relu => {
                if z > 0.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Activation::Gelu => {
                let z2 = z * z;
                let u = SQRT_2_OVER_PI * (z + GELU_ALPHA * z2 * z);
                let t = math::tanh(u);
                let du_dz = SQRT_2_OVER_PI * (1.0 + 3.0 * GELU_ALPHA * z2);
                0.5 * (1.0 + t) + 0.5 * z * (1.0 - t * t) * du_dz
            }
            Activation::Tanh => {
                let t = math::tanh(z);
                1.0 - t * t
            }
        }
    }
}

/// One fully connected linear layer: `z = W x + b`.
///
/// `weights` has shape `[out_dim][in_dim]` and `bias` has length `out_dim`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DenseLayer {
    /// Weight matrix indexed as `weights[out_idx][in_idx]`.
    pub weights: Vec<Vec<f64>>,
    /// Bias vector of length `out_dim`.
    pub bias: Vec<f64>,
}

impl DenseLayer {
    /// Number of input features expected by this layer.
    pub fn in_dim(&self) -> usize {
        self.weights.first().map_or(0, Vec::len)
    }

    /// Number of output units produced by this layer.
    pub fn out_dim(&self) -> usize {
        self.bias.len()
    }

    /// Total number of trainable parameters (`out_dim * in_dim + out_dim`).
    pub fn n_params(&self) -> usize {
        self.weights.iter().map(Vec::len).sum::<usize>() + self.bias.len()
    }
}

/// Fitted tabular multi-layer perceptron (MLP) for binary classification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NeuralNet {
    /// Sequence of dense layers ending in a single-unit logit output layer.
    pub layers: Vec<DenseLayer>,
    /// Hidden-layer activation function.
    pub activation: Activation,
    /// Names of the preprocessed input features, in order.
    pub feature_names: Vec<String>,
    /// Number of training epochs actually executed (may be less than `epochs` if early-stopped).
    pub epochs_run: usize,
    /// 1-based epoch with the lowest validation loss (or final epoch when no validation split was used).
    pub best_epoch: usize,
    /// Mean binary cross-entropy loss on the training partition (eval mode) at the restored weights.
    pub train_loss: f64,
    /// Mean binary cross-entropy loss on the internal 15% stratified validation split, if used.
    pub val_loss: Option<f64>,
    /// Total number of trainable parameters across all layers.
    pub n_params: usize,
}

/// Numerically stable binary cross-entropy loss from a raw logit `z` and label `y` in `{0, 1}`.
#[inline]
fn bce_from_logit(z: f64, y: f64) -> f64 {
    let max_z = if z > 0.0 { z } else { 0.0 };
    max_z - z * y + math::ln(1.0 + math::exp(-z.abs()))
}

/// Evaluate a sequence of layers in inference mode (no dropout) to produce the scalar logit.
fn forward_logit(layers: &[DenseLayer], activation: Activation, xi: &[f64]) -> f64 {
    let n_layers = layers.len();
    let mut current: Vec<f64> = xi.to_vec();
    for (idx, layer) in layers.iter().enumerate() {
        let is_last = idx + 1 == n_layers;
        let mut next = Vec::with_capacity(layer.bias.len());
        for (w_row, &b) in layer.weights.iter().zip(&layer.bias) {
            let mut z = b;
            for (&w, &a) in w_row.iter().zip(&current) {
                z += w * a;
            }
            next.push(if is_last { z } else { activation.apply(z) });
        }
        current = next;
    }
    current.first().copied().unwrap_or(0.0)
}

/// Mean binary cross-entropy loss over the specified row indices (eval mode).
fn mean_bce(
    layers: &[DenseLayer],
    activation: Activation,
    x: &[Vec<f64>],
    y: &[f64],
    indices: &[usize],
) -> f64 {
    if indices.is_empty() {
        return 0.0;
    }
    let total: f64 = indices
        .iter()
        .map(|&i| bce_from_logit(forward_logit(layers, activation, &x[i]), y[i]))
        .sum();
    total / indices.len() as f64
}

// @glassbox:begin fit_neural_net
/// Fit a deterministic tabular MLP for binary classification using AdamW,
/// inverted dropout, and stratified 15% internal validation early stopping.
///
/// * **Initialisation**: He normal (`sqrt(2 / fan_in)`) for ReLU and GELU hidden
///   layers; Xavier normal (`sqrt(2 / (fan_in + fan_out))`) for Tanh hidden
///   layers and the output layer. Output bias is initialised to the training
///   marginal log-odds.
/// * **Optimisation**: Mini-batch AdamW (`beta1 = 0.9`, `beta2 = 0.999`,
///   `eps = 1e-8`) with decoupled L2 `weight_decay` on weights (not biases).
/// * **Early stopping**: When `x.len() >= 40`, a deterministic stratified 15%
///   internal validation split is held out; training stops after `patience`
///   epochs without validation loss improvement and restores the best weights.
#[allow(clippy::too_many_arguments)]
pub fn fit_neural_net(
    x: &[Vec<f64>],
    y: &[f64],
    feature_names: &[String],
    hidden_layers: &[usize],
    activation: Activation,
    learning_rate: f64,
    weight_decay: f64,
    dropout: f64,
    epochs: usize,
    batch_size: usize,
    patience: usize,
    seed: u64,
) -> Result<NeuralNet> {
    let n = x.len();
    if n == 0 || n != y.len() {
        return Err(Error::InsufficientData(
            "neural network needs matching non-empty X and y".into(),
        ));
    }
    let p = x[0].len();
    if p == 0 {
        return Err(Error::InsufficientData(
            "neural network requires at least one feature".into(),
        ));
    }
    if x.iter().any(|row| row.len() != p) {
        return Err(Error::Config(
            "all rows in X must have the same number of features".into(),
        ));
    }
    if hidden_layers.is_empty() {
        return Err(Error::Config(
            "hidden_layers must contain at least one layer".into(),
        ));
    }
    if hidden_layers.contains(&0) {
        return Err(Error::Config(
            "every hidden layer width must be at least 1".into(),
        ));
    }
    if !learning_rate.is_finite() || learning_rate <= 0.0 {
        return Err(Error::Config("learning_rate must be finite and > 0".into()));
    }
    if !weight_decay.is_finite() || weight_decay < 0.0 {
        return Err(Error::Config("weight_decay must be finite and >= 0".into()));
    }
    if !dropout.is_finite() || !(0.0..0.9).contains(&dropout) {
        return Err(Error::Config("dropout must be in [0.0, 0.9)".into()));
    }
    if epochs == 0 {
        return Err(Error::Config("epochs must be at least 1".into()));
    }
    if batch_size == 0 {
        return Err(Error::Config("batch_size must be at least 1".into()));
    }

    let mut rng = Rng::new(seed);

    // Deterministic stratified 15% internal validation split when n >= 40.
    let (mut train_idx, val_idx) = if n >= 40 {
        let mut pos: Vec<usize> = (0..n).filter(|&i| y[i] >= 0.5).collect();
        let mut neg: Vec<usize> = (0..n).filter(|&i| y[i] < 0.5).collect();
        rng.shuffle(&mut pos);
        rng.shuffle(&mut neg);
        let n_val_pos = if pos.len() >= 2 {
            ((pos.len() as f64) * 0.15)
                .round()
                .clamp(1.0, (pos.len() - 1) as f64) as usize
        } else {
            0
        };
        let n_val_neg = if neg.len() >= 2 {
            ((neg.len() as f64) * 0.15)
                .round()
                .clamp(1.0, (neg.len() - 1) as f64) as usize
        } else {
            0
        };
        let mut val = Vec::with_capacity(n_val_pos + n_val_neg);
        val.extend_from_slice(&pos[..n_val_pos]);
        val.extend_from_slice(&neg[..n_val_neg]);
        let mut tr = Vec::with_capacity(n - val.len());
        tr.extend_from_slice(&pos[n_val_pos..]);
        tr.extend_from_slice(&neg[n_val_neg..]);
        if val.is_empty() || tr.is_empty() {
            ((0..n).collect::<Vec<_>>(), Vec::new())
        } else {
            (tr, val)
        }
    } else {
        ((0..n).collect::<Vec<_>>(), Vec::new())
    };

    // Build layer dimensions: [p, hidden_layers..., 1].
    let mut dims = Vec::with_capacity(hidden_layers.len() + 2);
    dims.push(p);
    dims.extend_from_slice(hidden_layers);
    dims.push(1);
    let n_layers = dims.len() - 1;

    // Marginal log-odds on the training partition for output bias initialisation.
    let y_bar = (train_idx.iter().map(|&i| y[i]).sum::<f64>() / train_idx.len() as f64)
        .clamp(1e-6, 1.0 - 1e-6);
    let init_logit = math::ln(y_bar / (1.0 - y_bar));

    let mut layers: Vec<DenseLayer> = Vec::with_capacity(n_layers);
    for l in 0..n_layers {
        let in_d = dims[l];
        let out_d = dims[l + 1];
        let is_last = l + 1 == n_layers;
        let std = if is_last || matches!(activation, Activation::Tanh) {
            (2.0 / (in_d + out_d) as f64).sqrt()
        } else {
            (2.0 / in_d as f64).sqrt()
        };
        let weights = (0..out_d)
            .map(|_| (0..in_d).map(|_| rng.normal() * std).collect())
            .collect();
        let bias = if is_last {
            vec![init_logit]
        } else {
            vec![0.0; out_d]
        };
        layers.push(DenseLayer { weights, bias });
    }

    let n_params: usize = layers.iter().map(DenseLayer::n_params).sum();

    // AdamW moment buffers matching layer shapes.
    let mut m_w: Vec<Vec<Vec<f64>>> = layers
        .iter()
        .map(|l| vec![vec![0.0; l.in_dim()]; l.out_dim()])
        .collect();
    let mut v_w: Vec<Vec<Vec<f64>>> = layers
        .iter()
        .map(|l| vec![vec![0.0; l.in_dim()]; l.out_dim()])
        .collect();
    let mut m_b: Vec<Vec<f64>> = layers.iter().map(|l| vec![0.0; l.out_dim()]).collect();
    let mut v_b: Vec<Vec<f64>> = layers.iter().map(|l| vec![0.0; l.out_dim()]).collect();

    // Reusable gradient buffers.
    let mut g_w: Vec<Vec<Vec<f64>>> = layers
        .iter()
        .map(|l| vec![vec![0.0; l.in_dim()]; l.out_dim()])
        .collect();
    let mut g_b: Vec<Vec<f64>> = layers.iter().map(|l| vec![0.0; l.out_dim()]).collect();

    const BETA1: f64 = 0.9;
    const BETA2: f64 = 0.999;
    const EPS: f64 = 1e-8;
    let mut beta1_pow = 1.0_f64;
    let mut beta2_pow = 1.0_f64;

    let has_val = !val_idx.is_empty();
    let mut best_val_loss = if has_val {
        mean_bce(&layers, activation, x, y, &val_idx)
    } else {
        f64::INFINITY
    };
    let mut best_layers = layers.clone();
    let mut best_epoch = 1usize;
    let mut no_improve = 0usize;
    let mut epochs_run = 0usize;

    let keep_scale = if dropout > 0.0 {
        1.0 / (1.0 - dropout)
    } else {
        1.0
    };

    for epoch in 1..=epochs {
        epochs_run = epoch;
        rng.shuffle(&mut train_idx);

        for batch in train_idx.chunks(batch_size) {
            // Zero batch gradients.
            for l in 0..n_layers {
                for row in &mut g_w[l] {
                    row.fill(0.0);
                }
                g_b[l].fill(0.0);
            }

            let inv_b = 1.0 / batch.len() as f64;
            for &row_idx in batch {
                let xi = &x[row_idx];
                let yi = y[row_idx];

                // Forward pass storing pre-activations, post-dropout activations, and masks.
                let mut activations: Vec<Vec<f64>> = Vec::with_capacity(n_layers);
                let mut pre_acts: Vec<Vec<f64>> = Vec::with_capacity(n_layers - 1);
                let mut masks: Vec<Vec<f64>> = Vec::with_capacity(n_layers - 1);
                activations.push(xi.clone());

                let mut logit = 0.0;
                for (l, layer) in layers.iter().enumerate() {
                    let prev = &activations[l];
                    let is_last = l + 1 == n_layers;
                    let mut z = Vec::with_capacity(layer.out_dim());
                    for (w_row, &b) in layer.weights.iter().zip(&layer.bias) {
                        let mut sum = b;
                        for (&w, &a) in w_row.iter().zip(prev) {
                            sum += w * a;
                        }
                        z.push(sum);
                    }
                    if is_last {
                        logit = z[0];
                    } else {
                        let mut a = Vec::with_capacity(z.len());
                        let mut mask = Vec::with_capacity(z.len());
                        for &zv in &z {
                            let hv = activation.apply(zv);
                            if dropout > 0.0 {
                                if rng.next_f64() < dropout {
                                    mask.push(0.0);
                                    a.push(0.0);
                                } else {
                                    mask.push(keep_scale);
                                    a.push(hv * keep_scale);
                                }
                            } else {
                                mask.push(1.0);
                                a.push(hv);
                            }
                        }
                        pre_acts.push(z);
                        masks.push(mask);
                        activations.push(a);
                    }
                }

                // Backward pass: d(BCE)/d(logit) = sigmoid(logit) - y.
                let mut delta = vec![sigmoid(logit) - yi];
                for l in (0..n_layers).rev() {
                    let prev_a = &activations[l];
                    let layer = &layers[l];
                    for (j, &dj) in delta.iter().enumerate() {
                        g_b[l][j] += dj;
                        let gw_row = &mut g_w[l][j];
                        for (k, &ak) in prev_a.iter().enumerate() {
                            gw_row[k] += dj * ak;
                        }
                    }
                    if l > 0 {
                        let in_d = layer.in_dim();
                        let mut prev_delta = vec![0.0; in_d];
                        for (j, &dj) in delta.iter().enumerate() {
                            let w_row = &layer.weights[j];
                            for (k, &wjk) in w_row.iter().enumerate() {
                                prev_delta[k] += wjk * dj;
                            }
                        }
                        let z_prev = &pre_acts[l - 1];
                        let m_prev = &masks[l - 1];
                        for k in 0..in_d {
                            prev_delta[k] *= m_prev[k] * activation.derivative(z_prev[k]);
                        }
                        delta = prev_delta;
                    }
                }
            }

            // AdamW parameter update.
            beta1_pow *= BETA1;
            beta2_pow *= BETA2;
            let bc1 = 1.0 - beta1_pow;
            let bc2 = 1.0 - beta2_pow;
            let decay_factor = 1.0 - learning_rate * weight_decay;

            for l in 0..n_layers {
                let layer = &mut layers[l];
                for j in 0..layer.out_dim() {
                    let gb = g_b[l][j] * inv_b;
                    m_b[l][j] = BETA1 * m_b[l][j] + (1.0 - BETA1) * gb;
                    v_b[l][j] = BETA2 * v_b[l][j] + (1.0 - BETA2) * gb * gb;
                    let m_hat = m_b[l][j] / bc1;
                    let v_hat = v_b[l][j] / bc2;
                    layer.bias[j] -= learning_rate * m_hat / (v_hat.sqrt() + EPS);

                    let w_row = &mut layer.weights[j];
                    let gw_row = &g_w[l][j];
                    let mw_row = &mut m_w[l][j];
                    let vw_row = &mut v_w[l][j];
                    for k in 0..w_row.len() {
                        let gw = gw_row[k] * inv_b;
                        mw_row[k] = BETA1 * mw_row[k] + (1.0 - BETA1) * gw;
                        vw_row[k] = BETA2 * vw_row[k] + (1.0 - BETA2) * gw * gw;
                        let m_hat = mw_row[k] / bc1;
                        let v_hat = vw_row[k] / bc2;
                        w_row[k] =
                            w_row[k] * decay_factor - learning_rate * m_hat / (v_hat.sqrt() + EPS);
                    }
                }
            }
        }

        if has_val {
            let vl = mean_bce(&layers, activation, x, y, &val_idx);
            if vl < best_val_loss - 1e-7 {
                best_val_loss = vl;
                best_epoch = epoch;
                best_layers = layers.clone();
                no_improve = 0;
            } else {
                no_improve += 1;
                if patience > 0 && no_improve >= patience {
                    break;
                }
            }
        } else {
            best_epoch = epoch;
        }
    }

    if has_val {
        layers = best_layers;
    }

    let train_loss = mean_bce(&layers, activation, x, y, &train_idx);
    let val_loss = if has_val { Some(best_val_loss) } else { None };
    let names = if feature_names.len() == p {
        feature_names.to_vec()
    } else {
        (0..p).map(|j| format!("x{j}")).collect()
    };

    Ok(NeuralNet {
        layers,
        activation,
        feature_names: names,
        epochs_run,
        best_epoch,
        train_loss,
        val_loss,
        n_params,
    })
}
// @glassbox:end fit_neural_net

impl NeuralNet {
    /// Raw log-odds (pre-sigmoid) output for a single preprocessed input row.
    pub fn logit(&self, xi: &[f64]) -> f64 {
        forward_logit(&self.layers, self.activation, xi)
    }

    /// Exact gradient of [`Self::logit`] with respect to the input vector `xi`,
    /// computed by reverse-mode automatic differentiation (backpropagation).
    pub fn input_gradient(&self, xi: &[f64]) -> Vec<f64> {
        let n_layers = self.layers.len();
        if n_layers == 0 {
            return vec![0.0; xi.len()];
        }

        // Forward pass saving hidden pre-activations.
        let mut pre_acts: Vec<Vec<f64>> = Vec::with_capacity(n_layers.saturating_sub(1));
        let mut current: Vec<f64> = xi.to_vec();
        for (l, layer) in self.layers.iter().enumerate() {
            let is_last = l + 1 == n_layers;
            let mut z = Vec::with_capacity(layer.out_dim());
            for (w_row, &b) in layer.weights.iter().zip(&layer.bias) {
                let mut sum = b;
                for (&w, &a) in w_row.iter().zip(&current) {
                    sum += w * a;
                }
                z.push(sum);
            }
            if !is_last {
                let next: Vec<f64> = z.iter().map(|&zv| self.activation.apply(zv)).collect();
                pre_acts.push(z);
                current = next;
            }
        }

        // Backpropagate unit sensitivity from the scalar logit to the input layer.
        let mut delta = vec![1.0];
        for l in (0..n_layers).rev() {
            let layer = &self.layers[l];
            let in_d = layer.in_dim();
            let mut prev_delta = vec![0.0; in_d];
            for (j, &dj) in delta.iter().enumerate() {
                let w_row = &layer.weights[j];
                for (k, &wjk) in w_row.iter().enumerate() {
                    prev_delta[k] += wjk * dj;
                }
            }
            if l > 0 {
                let z_prev = &pre_acts[l - 1];
                for k in 0..in_d {
                    prev_delta[k] *= self.activation.derivative(z_prev[k]);
                }
            }
            delta = prev_delta;
        }
        delta
    }

    /// Integrated Gradients attribution (Sundararajan, Taly & Yan 2017) on the
    /// log-odds scale, integrated from the zero baseline `0^p` to `xi` using the
    /// Riemann midpoint rule with `steps` intervals.
    ///
    /// Returns `(baseline_logit, attributions, logit, probability)`.
    pub fn integrated_gradients(&self, xi: &[f64], steps: usize) -> (f64, Vec<f64>, f64, f64) {
        let steps = steps.max(1);
        let p = xi.len();
        let baseline = vec![0.0; p];
        let baseline_logit = self.logit(&baseline);
        let logit = self.logit(xi);
        let probability = sigmoid(logit);

        let mut grad_sum = vec![0.0; p];
        let mut interp = vec![0.0; p];
        for s in 0..steps {
            let alpha = (s as f64 + 0.5) / steps as f64;
            for j in 0..p {
                interp[j] = alpha * xi[j];
            }
            let g = self.input_gradient(&interp);
            for j in 0..p {
                grad_sum[j] += g[j];
            }
        }

        let inv_steps = 1.0 / steps as f64;
        let attributions: Vec<f64> = (0..p).map(|j| xi[j] * grad_sum[j] * inv_steps).collect();
        (baseline_logit, attributions, logit, probability)
    }
}

impl Classifier for NeuralNet {
    fn predict_proba(&self, xi: &[f64]) -> f64 {
        sigmoid(self.logit(xi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::auroc;

    fn xor_dataset(n: usize, seed: u64) -> (Vec<Vec<f64>>, Vec<f64>) {
        let mut r = Rng::new(seed);
        let mut x = Vec::with_capacity(n);
        let mut y = Vec::with_capacity(n);
        for _ in 0..n {
            let x1 = r.normal();
            let x2 = r.normal();
            let noise = 0.25 * r.normal();
            let label = if x1 * x2 + noise > 0.0 { 1.0 } else { 0.0 };
            x.push(vec![x1, x2]);
            y.push(label);
        }
        (x, y)
    }

    #[test]
    fn xor_interaction_achieves_high_auroc() {
        let (x_train, y_train) = xor_dataset(400, 101);
        let (x_test, y_test) = xor_dataset(200, 202);
        let names = vec!["x1".into(), "x2".into()];
        let nn = fit_neural_net(
            &x_train,
            &y_train,
            &names,
            &[16, 8],
            Activation::Relu,
            0.02,
            1e-4,
            0.0,
            120,
            32,
            20,
            42,
        )
        .unwrap();
        let preds = nn.predict_proba_batch(&x_test);
        let (auc, _) = auroc(&preds, &y_test).unwrap();
        assert!(auc > 0.90, "expected AUROC > 0.90 on XOR data, got {auc}");
    }

    #[test]
    fn exact_determinism_for_same_seed() {
        let (x, y) = xor_dataset(120, 7);
        let names = vec!["a".into(), "b".into()];
        let a = fit_neural_net(
            &x,
            &y,
            &names,
            &[12, 6],
            Activation::Gelu,
            0.01,
            1e-3,
            0.15,
            40,
            16,
            10,
            99,
        )
        .unwrap();
        let b = fit_neural_net(
            &x,
            &y,
            &names,
            &[12, 6],
            Activation::Gelu,
            0.01,
            1e-3,
            0.15,
            40,
            16,
            10,
            99,
        )
        .unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn input_gradient_matches_finite_differences() {
        let (x, y) = xor_dataset(80, 13);
        let names = vec!["x1".into(), "x2".into()];
        let probe = [0.73, -1.19];
        let eps = 1e-6;
        for act in [Activation::Relu, Activation::Gelu, Activation::Tanh] {
            let nn = fit_neural_net(
                &x,
                &y,
                &names,
                &[8, 4],
                act,
                0.01,
                1e-3,
                0.0,
                15,
                16,
                10,
                55,
            )
            .unwrap();
            let grad = nn.input_gradient(&probe);
            for j in 0..probe.len() {
                let mut plus = probe;
                let mut minus = probe;
                plus[j] += eps;
                minus[j] -= eps;
                let fd = (nn.logit(&plus) - nn.logit(&minus)) / (2.0 * eps);
                assert!(
                    (grad[j] - fd).abs() < 1e-5,
                    "activation {act:?} dim {j}: analytic={} fd={}",
                    grad[j],
                    fd
                );
            }
        }
    }

    #[test]
    fn integrated_gradients_satisfies_completeness() {
        let (x, y) = xor_dataset(100, 17);
        let names = vec!["x1".into(), "x2".into()];
        for act in [Activation::Relu, Activation::Gelu, Activation::Tanh] {
            let nn = fit_neural_net(
                &x,
                &y,
                &names,
                &[12, 6],
                act,
                0.01,
                1e-3,
                0.0,
                25,
                16,
                10,
                77,
            )
            .unwrap();
            let probe = [1.25, -0.85];
            let (base, attrs, logit, prob) = nn.integrated_gradients(&probe, 200);
            let sum_attr: f64 = attrs.iter().sum();
            let diff = (sum_attr - (logit - base)).abs();
            assert!(
                diff < 1e-2,
                "completeness error {diff} for {act:?}: sum={sum_attr}, logit-base={}",
                logit - base
            );
            assert!((prob - sigmoid(logit)).abs() < 1e-12);
        }
    }

    #[test]
    fn glassbox_source_marker_extracts_cleanly() {
        let src = include_str!("neural_net.rs");
        let imp = rustclinica_glassbox::Implementation::new(
            "rustclinica_ml::neural_net::fit_neural_net",
            "crates/rustclinica-ml/src/neural_net.rs",
            src,
        );
        assert!(!imp.source.contains("not found"), "{}", imp.source);
        assert!(imp.source.contains("pub fn fit_neural_net"));
    }

    #[test]
    fn config_validation_rejects_invalid_inputs() {
        let (x, y) = xor_dataset(50, 3);
        let names = vec!["x1".into(), "x2".into()];
        assert!(fit_neural_net(
            &x,
            &y,
            &names,
            &[],
            Activation::Relu,
            0.01,
            0.0,
            0.0,
            10,
            8,
            5,
            1
        )
        .is_err());
        assert!(fit_neural_net(
            &x,
            &y,
            &names,
            &[8, 0],
            Activation::Relu,
            0.01,
            0.0,
            0.0,
            10,
            8,
            5,
            1
        )
        .is_err());
        assert!(fit_neural_net(
            &x,
            &y,
            &names,
            &[8],
            Activation::Relu,
            0.0,
            0.0,
            0.0,
            10,
            8,
            5,
            1
        )
        .is_err());
        assert!(fit_neural_net(
            &x,
            &y,
            &names,
            &[8],
            Activation::Relu,
            0.01,
            -0.1,
            0.0,
            10,
            8,
            5,
            1
        )
        .is_err());
        assert!(fit_neural_net(
            &x,
            &y,
            &names,
            &[8],
            Activation::Relu,
            0.01,
            0.0,
            0.9,
            10,
            8,
            5,
            1
        )
        .is_err());
        assert!(fit_neural_net(
            &x,
            &y,
            &names,
            &[8],
            Activation::Relu,
            0.01,
            0.0,
            0.0,
            0,
            8,
            5,
            1
        )
        .is_err());
        assert!(fit_neural_net(
            &x,
            &y,
            &names,
            &[8],
            Activation::Relu,
            0.01,
            0.0,
            0.0,
            10,
            0,
            5,
            1
        )
        .is_err());
    }
}
