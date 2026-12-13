//! Statistical signal processing for physiological recordings.
//!
//! * **Filtering:** Butterworth low-pass, high-pass, band-pass and band-stop filters designed
//!   as second-order sections (analogue prototype, bilinear transform with pre-warping),
//!   applied causally or forward–backward for zero phase with odd-extension padding, as
//!   `scipy.signal.butter(..., output="sos")` and `sosfiltfilt`.
//! * **Detrending:** constant or linear, as `scipy.signal.detrend`.
//! * **Spectra:** an FFT for any length (radix-2, or Bluestein's algorithm), the periodogram,
//!   Welch's averaged periodogram and the spectrogram, with density scaling as SciPy.
//! * **ECG:** R-peak detection (Pan–Tompkins style: band-pass, derivative, squaring,
//!   moving-window integration, adaptive thresholds and refinement on the raw signal).
//! * **Heart rate variability:** time domain (mean NN, SDNN, RMSSD, SDSD, pNN50, heart rate)
//!   and frequency domain (VLF, LF and HF power by Welch's method on the evenly resampled
//!   tachogram, LF/HF ratio), following the 1996 Task Force standards.
//! * **Autocorrelation** with Bartlett's 95% bands and the Ljung–Box test.
//! * **Change points** in the mean (and optionally the variance) by PELT, as `ruptures`.
//!
//! All transcendental functions go through `libm`, so results are identical natively and in
//! WebAssembly.

use crate::dist::{chi2_sf, normal_quantile};
use crate::tests::TestResult;
use rustclinica_core::math::{cos, ln, log10, sin, tan};
use serde::{Deserialize, Serialize};

type Res<T> = std::result::Result<T, String>;

const PI: f64 = std::f64::consts::PI;

// ---------------------------------------------------------------------------------------
// Complex numbers and the FFT
// ---------------------------------------------------------------------------------------

/// A complex number.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const fn new(re: f64, im: f64) -> Self {
        Complex { re, im }
    }
    fn add(self, o: Complex) -> Complex {
        Complex::new(self.re + o.re, self.im + o.im)
    }
    fn sub(self, o: Complex) -> Complex {
        Complex::new(self.re - o.re, self.im - o.im)
    }
    fn mul(self, o: Complex) -> Complex {
        Complex::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
    fn scale(self, s: f64) -> Complex {
        Complex::new(self.re * s, self.im * s)
    }
    fn div(self, o: Complex) -> Complex {
        let d = o.re * o.re + o.im * o.im;
        Complex::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
    fn conj(self) -> Complex {
        Complex::new(self.re, -self.im)
    }
    fn norm_sqr(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
    fn abs(self) -> f64 {
        self.norm_sqr().sqrt()
    }
    /// Principal square root.
    fn sqrt(self) -> Complex {
        let r = self.abs();
        let re = ((r + self.re) / 2.0).max(0.0).sqrt();
        let im = ((r - self.re) / 2.0).max(0.0).sqrt();
        Complex::new(re, if self.im < 0.0 { -im } else { im })
    }
    fn expi(theta: f64) -> Complex {
        Complex::new(cos(theta), sin(theta))
    }
}

fn fft_pow2(a: &mut [Complex], inverse: bool) {
    let n = a.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            a.swap(i, j);
        }
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        // Twiddles computed directly (not by recurrence) for accuracy.
        let tw: Vec<Complex> = (0..half)
            .map(|k| Complex::expi(sign * 2.0 * PI * k as f64 / len as f64))
            .collect();
        for start in (0..n).step_by(len) {
            for k in 0..half {
                let u = a[start + k];
                let v = a[start + k + half].mul(tw[k]);
                a[start + k] = u.add(v);
                a[start + k + half] = u.sub(v);
            }
        }
        len <<= 1;
    }
}

/// Discrete Fourier transform of any length (unnormalised, e^{−2πikn/N}).
pub fn fft(x: &[Complex]) -> Vec<Complex> {
    let n = x.len();
    if n <= 1 {
        return x.to_vec();
    }
    if n.is_power_of_two() {
        let mut a = x.to_vec();
        fft_pow2(&mut a, false);
        return a;
    }
    // Bluestein: a DFT of length n as a convolution of length m ≥ 2n − 1 (a power of two).
    let m = (2 * n - 1).next_power_of_two();
    let w: Vec<Complex> = (0..n)
        .map(|k| {
            // k² mod 2n keeps the angle small and accurate.
            let kk = ((k as u128 * k as u128) % (2 * n as u128)) as f64;
            Complex::expi(-PI * kk / n as f64)
        })
        .collect();
    let mut a = vec![Complex::default(); m];
    for k in 0..n {
        a[k] = x[k].mul(w[k]);
    }
    let mut b = vec![Complex::default(); m];
    b[0] = w[0].conj();
    for k in 1..n {
        b[k] = w[k].conj();
        b[m - k] = w[k].conj();
    }
    fft_pow2(&mut a, false);
    fft_pow2(&mut b, false);
    for k in 0..m {
        a[k] = a[k].mul(b[k]);
    }
    fft_pow2(&mut a, true);
    (0..n)
        .map(|k| a[k].scale(1.0 / m as f64).mul(w[k]))
        .collect()
}

/// The non-negative-frequency half of the DFT of a real signal (n / 2 + 1 values).
pub fn rfft(x: &[f64]) -> Vec<Complex> {
    let c: Vec<Complex> = x.iter().map(|&v| Complex::new(v, 0.0)).collect();
    let mut f = fft(&c);
    f.truncate(x.len() / 2 + 1);
    f
}

// ---------------------------------------------------------------------------------------
// Detrending and windows
// ---------------------------------------------------------------------------------------

/// How to remove a trend before spectral analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detrend {
    None,
    /// Subtract the mean.
    #[default]
    Constant,
    /// Subtract the least-squares line.
    Linear,
}

/// Remove a constant or linear trend, as `scipy.signal.detrend`.
pub fn detrend(x: &[f64], kind: Detrend) -> Vec<f64> {
    let n = x.len();
    match kind {
        Detrend::None => x.to_vec(),
        Detrend::Constant => {
            let m = x.iter().sum::<f64>() / n.max(1) as f64;
            x.iter().map(|v| v - m).collect()
        }
        Detrend::Linear => {
            if n < 2 {
                return vec![0.0; n];
            }
            let tm = (n as f64 - 1.0) / 2.0;
            let xm = x.iter().sum::<f64>() / n as f64;
            let (mut sxy, mut sxx) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                let t = i as f64 - tm;
                sxy += t * (v - xm);
                sxx += t * t;
            }
            let b = sxy / sxx;
            x.iter()
                .enumerate()
                .map(|(i, v)| v - xm - b * (i as f64 - tm))
                .collect()
        }
    }
}

/// The periodic Hann window (as `scipy.signal.get_window("hann", n)`).
pub fn hann(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| 0.5 - 0.5 * cos(2.0 * PI * i as f64 / n as f64))
        .collect()
}

// ---------------------------------------------------------------------------------------
// Spectra
// ---------------------------------------------------------------------------------------

/// A one-sided power spectral density.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Psd {
    pub frequencies: Vec<f64>,
    /// Power per hertz (signal units² / Hz).
    pub power: Vec<f64>,
}

fn segment_psd(seg: &[f64], window: &[f64], fs: f64, det: Detrend) -> Vec<f64> {
    let d = detrend(seg, det);
    let xw: Vec<f64> = d.iter().zip(window).map(|(a, b)| a * b).collect();
    let n = seg.len();
    let scale = 1.0 / (fs * window.iter().map(|w| w * w).sum::<f64>());
    let mut p: Vec<f64> = rfft(&xw).iter().map(|c| c.norm_sqr() * scale).collect();
    let last = p.len() - 1;
    // Double every bin except DC and (for even n) Nyquist.
    let end = if n % 2 == 0 { last } else { last + 1 };
    for v in p.iter_mut().take(end).skip(1) {
        *v *= 2.0;
    }
    p
}

/// Welch's averaged periodogram with a Hann window, as
/// `scipy.signal.welch(x, fs, window="hann", nperseg, noverlap)`. A `nperseg` longer than the
/// signal is shortened to its length.
pub fn welch(x: &[f64], fs: f64, nperseg: usize, noverlap: usize, det: Detrend) -> Res<Psd> {
    if x.len() < 2 {
        return Err("the signal needs at least two samples".into());
    }
    let nperseg = nperseg.min(x.len()).max(2);
    let noverlap = noverlap.min(nperseg - 1);
    let step = nperseg - noverlap;
    let count = (x.len() - noverlap) / step;
    let w = hann(nperseg);
    let mut acc = vec![0.0; nperseg / 2 + 1];
    for s in 0..count {
        let p = segment_psd(&x[s * step..s * step + nperseg], &w, fs, det);
        for (a, b) in acc.iter_mut().zip(p) {
            *a += b;
        }
    }
    Ok(Psd {
        frequencies: (0..acc.len())
            .map(|k| k as f64 * fs / nperseg as f64)
            .collect(),
        power: acc.into_iter().map(|v| v / count as f64).collect(),
    })
}

/// The raw periodogram (rectangular window), as `scipy.signal.periodogram`.
pub fn periodogram(x: &[f64], fs: f64, det: Detrend) -> Res<Psd> {
    if x.len() < 2 {
        return Err("the signal needs at least two samples".into());
    }
    let w = vec![1.0; x.len()];
    let p = segment_psd(x, &w, fs, det);
    Ok(Psd {
        frequencies: (0..p.len())
            .map(|k| k as f64 * fs / x.len() as f64)
            .collect(),
        power: p,
    })
}

/// A spectrogram: power spectral density in successive Hann-windowed segments, as
/// `scipy.signal.spectrogram(x, fs, window="hann", nperseg, noverlap)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spectrogram {
    pub frequencies: Vec<f64>,
    /// Segment centres in seconds.
    pub times: Vec<f64>,
    /// `power[t][f]`, units² / Hz.
    pub power: Vec<Vec<f64>>,
}

pub fn spectrogram(
    x: &[f64],
    fs: f64,
    nperseg: usize,
    noverlap: usize,
    det: Detrend,
) -> Res<Spectrogram> {
    if x.len() < 2 {
        return Err("the signal needs at least two samples".into());
    }
    let nperseg = nperseg.min(x.len()).max(2);
    let noverlap = noverlap.min(nperseg - 1);
    let step = nperseg - noverlap;
    let count = (x.len() - noverlap) / step;
    let w = hann(nperseg);
    let mut power = Vec::with_capacity(count);
    let mut times = Vec::with_capacity(count);
    for s in 0..count {
        power.push(segment_psd(&x[s * step..s * step + nperseg], &w, fs, det));
        times.push((s * step) as f64 / fs + nperseg as f64 / 2.0 / fs);
    }
    Ok(Spectrogram {
        frequencies: (0..nperseg / 2 + 1)
            .map(|k| k as f64 * fs / nperseg as f64)
            .collect(),
        times,
        power,
    })
}

/// Power between two frequencies by the trapezoidal rule on a PSD (units²).
pub fn band_power(psd: &Psd, lo: f64, hi: f64) -> f64 {
    let f = &psd.frequencies;
    let mut total = 0.0;
    for i in 1..f.len() {
        let (a, b) = (f[i - 1], f[i]);
        if b <= lo || a >= hi {
            continue;
        }
        // Clip the interval to [lo, hi] with linear interpolation of the density.
        let interp =
            |t: f64| psd.power[i - 1] + (psd.power[i] - psd.power[i - 1]) * (t - a) / (b - a);
        let (x0, x1) = (a.max(lo), b.min(hi));
        total += 0.5 * (interp(x0) + interp(x1)) * (x1 - x0);
    }
    total
}

// ---------------------------------------------------------------------------------------
// Butterworth filters
// ---------------------------------------------------------------------------------------

/// Filter type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterKind {
    Lowpass,
    Highpass,
    Bandpass,
    Bandstop,
}

/// A digital filter as second-order sections `[b0, b1, b2, 1, a1, a2]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sos {
    pub sections: Vec<[f64; 6]>,
}

fn prod(v: &[Complex]) -> Complex {
    v.iter().fold(Complex::new(1.0, 0.0), |a, &b| a.mul(b))
}

// @glassbox:begin butterworth
/// Design a Butterworth filter of order `order` with cutoff(s) in hertz, as
/// `scipy.signal.butter(order, cutoffs, btype, fs=fs, output="sos")` (the same transfer
/// function; poles are paired with conjugates).
pub fn butterworth(order: usize, kind: FilterKind, cutoffs: &[f64], fs: f64) -> Res<Sos> {
    if !(1..=12).contains(&order) {
        return Err("the filter order must be between 1 and 12".into());
    }
    let need = match kind {
        FilterKind::Lowpass | FilterKind::Highpass => 1,
        _ => 2,
    };
    if cutoffs.len() != need {
        return Err(format!(
            "a {kind:?} filter needs {need} cutoff frequenc{}",
            if need == 1 { "y" } else { "ies" }
        )
        .to_lowercase());
    }
    let nyq = fs / 2.0;
    if cutoffs.iter().any(|&c| !(c > 0.0 && c < nyq)) {
        return Err(format!(
            "cutoffs must be between 0 and the Nyquist frequency ({nyq} Hz)"
        ));
    }
    if need == 2 && cutoffs[0] >= cutoffs[1] {
        return Err("the low cutoff must be below the high cutoff".into());
    }
    // Analogue prototype: poles on the left half of the unit circle, no zeros, gain 1.
    let n = order as i64;
    let mut p: Vec<Complex> = (0..order as i64)
        .map(|i| {
            let m = (-n + 1 + 2 * i) as f64;
            Complex::expi(PI * m / (2.0 * n as f64)).scale(-1.0)
        })
        .collect();
    let mut z: Vec<Complex> = Vec::new();
    let mut k = 1.0;
    // Pre-warp (normalised to fs = 2, as SciPy).
    let warped: Vec<f64> = cutoffs
        .iter()
        .map(|&c| 4.0 * tan(PI * (c / nyq) / 2.0))
        .collect();
    let degree = p.len() - z.len();
    match kind {
        FilterKind::Lowpass => {
            let wo = warped[0];
            z = z.iter().map(|v| v.scale(wo)).collect();
            p = p.iter().map(|v| v.scale(wo)).collect();
            k *= wo.powi(degree as i32);
        }
        FilterKind::Highpass => {
            let wo = Complex::new(warped[0], 0.0);
            let kz = prod(&z.iter().map(|v| v.scale(-1.0)).collect::<Vec<_>>());
            let kp = prod(&p.iter().map(|v| v.scale(-1.0)).collect::<Vec<_>>());
            k *= kz.div(kp).re;
            z = z.iter().map(|v| wo.div(*v)).collect();
            p = p.iter().map(|v| wo.div(*v)).collect();
            z.extend(std::iter::repeat(Complex::default()).take(degree));
        }
        FilterKind::Bandpass => {
            let (w1, w2) = (warped[0], warped[1]);
            let wo = (w1 * w2).sqrt();
            let bw = w2 - w1;
            let split = |v: &[Complex]| -> Vec<Complex> {
                let lp: Vec<Complex> = v.iter().map(|x| x.scale(bw / 2.0)).collect();
                let mut out: Vec<Complex> = lp
                    .iter()
                    .map(|x| x.add(x.mul(*x).sub(Complex::new(wo * wo, 0.0)).sqrt()))
                    .collect();
                out.extend(
                    lp.iter()
                        .map(|x| x.sub(x.mul(*x).sub(Complex::new(wo * wo, 0.0)).sqrt())),
                );
                out
            };
            z = split(&z);
            p = split(&p);
            z.extend(std::iter::repeat(Complex::default()).take(degree));
            k *= bw.powi(degree as i32);
        }
        FilterKind::Bandstop => {
            let (w1, w2) = (warped[0], warped[1]);
            let wo = (w1 * w2).sqrt();
            let bw = w2 - w1;
            let kz = prod(&z.iter().map(|v| v.scale(-1.0)).collect::<Vec<_>>());
            let kp = prod(&p.iter().map(|v| v.scale(-1.0)).collect::<Vec<_>>());
            k *= kz.div(kp).re;
            let split = |v: &[Complex]| -> Vec<Complex> {
                let hs: Vec<Complex> = v
                    .iter()
                    .map(|x| Complex::new(bw / 2.0, 0.0).div(*x))
                    .collect();
                let mut out: Vec<Complex> = hs
                    .iter()
                    .map(|x| x.add(x.mul(*x).sub(Complex::new(wo * wo, 0.0)).sqrt()))
                    .collect();
                out.extend(
                    hs.iter()
                        .map(|x| x.sub(x.mul(*x).sub(Complex::new(wo * wo, 0.0)).sqrt())),
                );
                out
            };
            z = split(&z);
            p = split(&p);
            for _ in 0..degree {
                z.push(Complex::new(0.0, wo));
                z.push(Complex::new(0.0, -wo));
            }
        }
    }
    // Bilinear transform (fs = 2, so 2·fs = 4).
    let f2 = Complex::new(4.0, 0.0);
    let degree = p.len() - z.len();
    let kz = prod(&z.iter().map(|v| f2.sub(*v)).collect::<Vec<_>>());
    let kp = prod(&p.iter().map(|v| f2.sub(*v)).collect::<Vec<_>>());
    k *= kz.div(kp).re;
    let mut zd: Vec<Complex> = z.iter().map(|v| f2.add(*v).div(f2.sub(*v))).collect();
    let pd: Vec<Complex> = p.iter().map(|v| f2.add(*v).div(f2.sub(*v))).collect();
    zd.extend(std::iter::repeat(Complex::new(-1.0, 0.0)).take(degree));
    Ok(Sos {
        sections: pair_sections(&zd, &pd, k),
    })
}
// @glassbox:end butterworth

/// Group conjugate poles (and zeros) into second-order sections; a lone real pole forms a
/// first-order section. The gain goes into the first section.
fn pair_sections(z: &[Complex], p: &[Complex], k: f64) -> Vec<[f64; 6]> {
    let tol = 1e-9;
    let mut poles: Vec<Complex> = p.to_vec();
    // Upper-half-plane poles stand for their conjugate pair; real poles alone.
    let mut pairs: Vec<(Complex, Option<Complex>)> = Vec::new();
    poles.sort_by(|a, b| a.re.total_cmp(&b.re).then(a.im.total_cmp(&b.im)));
    let mut reals: Vec<Complex> = poles
        .iter()
        .filter(|c| c.im.abs() <= tol)
        .copied()
        .collect();
    for c in poles.iter().filter(|c| c.im > tol) {
        pairs.push((*c, Some(c.conj())));
    }
    while reals.len() >= 2 {
        let a = reals.remove(0);
        let b = reals.remove(0);
        pairs.push((a, Some(b)));
    }
    if let Some(a) = reals.pop() {
        pairs.push((a, None));
    }
    // Zeros, similarly: conjugate pairs, then real zeros two at a time.
    let mut zr: Vec<Complex> = z.iter().filter(|c| c.im.abs() <= tol).copied().collect();
    zr.sort_by(|a, b| a.re.total_cmp(&b.re));
    let mut zc: Vec<Complex> = z.iter().filter(|c| c.im > tol).copied().collect();
    let mut sections = Vec::new();
    for (pa, pb) in pairs.iter() {
        let a = match pb {
            Some(pb) => {
                let s = pa.add(*pb);
                let q = pa.mul(*pb);
                [1.0, -s.re, q.re]
            }
            None => [1.0, -pa.re, 0.0],
        };
        let b = if pb.is_some() {
            if let Some(c) = zc.pop() {
                [1.0, -2.0 * c.re, c.norm_sqr()]
            } else if zr.len() >= 2 {
                // One zero from each end keeps +1 and −1 together in band-pass filters.
                let z1 = zr.remove(0);
                let z2 = zr.pop().unwrap();
                [1.0, -(z1.re + z2.re), z1.re * z2.re]
            } else if let Some(z1) = zr.pop() {
                [1.0, -z1.re, 0.0]
            } else {
                [1.0, 0.0, 0.0]
            }
        } else if let Some(z1) = zr.pop() {
            [1.0, -z1.re, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        sections.push([b[0], b[1], b[2], a[0], a[1], a[2]]);
    }
    if let Some(s) = sections.first_mut() {
        s[0] *= k;
        s[1] *= k;
        s[2] *= k;
    }
    sections
}

/// Apply the filter causally (direct form II transposed), from initial states `zi`.
pub fn sosfilt(sos: &Sos, x: &[f64], zi: Option<&[[f64; 2]]>) -> Vec<f64> {
    let mut y = x.to_vec();
    for (si, s) in sos.sections.iter().enumerate() {
        let (mut z0, mut z1) = zi.map(|z| (z[si][0], z[si][1])).unwrap_or((0.0, 0.0));
        for v in y.iter_mut() {
            let xin = *v;
            let out = s[0] * xin + z0;
            z0 = s[1] * xin - s[4] * out + z1;
            z1 = s[2] * xin - s[5] * out;
            *v = out;
        }
    }
    y
}

/// Steady-state initial conditions for a unit step, as `scipy.signal.sosfilt_zi`.
pub fn sosfilt_zi(sos: &Sos) -> Vec<[f64; 2]> {
    let mut scale = 1.0;
    sos.sections
        .iter()
        .map(|s| {
            let (b0, b1, b2, a1, a2) = (s[0], s[1], s[2], s[4], s[5]);
            // Solve [[1 + a1, −1], [a2, 1]] zi = [b1 − a1 b0, b2 − a2 b0].
            let (r0, r1) = (b1 - a1 * b0, b2 - a2 * b0);
            let det = (1.0 + a1) + a2;
            let z0 = (r0 + r1) / det;
            let z1 = r1 - a2 * z0;
            let out = [scale * z0, scale * z1];
            scale *= (b0 + b1 + b2) / (1.0 + a1 + a2);
            out
        })
        .collect()
}

// @glassbox:begin filtfilt
/// Zero-phase filtering: forward then backward, with odd extension of 3 × the number of taps
/// at each end and steady-state initial conditions, as `scipy.signal.sosfiltfilt`.
pub fn sosfiltfilt(sos: &Sos, x: &[f64]) -> Res<Vec<f64>> {
    let n_sec = sos.sections.len();
    let zeros_b2 = sos.sections.iter().filter(|s| s[2] == 0.0).count();
    let zeros_a2 = sos.sections.iter().filter(|s| s[5] == 0.0).count();
    let ntaps = 2 * n_sec + 1 - zeros_b2.min(zeros_a2);
    let pad = 3 * ntaps;
    if x.len() <= pad {
        return Err(format!(
            "zero-phase filtering of this order needs more than {pad} samples"
        ));
    }
    let n = x.len();
    let mut ext = Vec::with_capacity(n + 2 * pad);
    for i in (1..=pad).rev() {
        ext.push(2.0 * x[0] - x[i]);
    }
    ext.extend_from_slice(x);
    for i in 1..=pad {
        ext.push(2.0 * x[n - 1] - x[n - 1 - i]);
    }
    let zi = sosfilt_zi(sos);
    let scaled = |v: f64| -> Vec<[f64; 2]> { zi.iter().map(|z| [z[0] * v, z[1] * v]).collect() };
    let mut y = sosfilt(sos, &ext, Some(&scaled(ext[0])));
    y.reverse();
    let mut y = sosfilt(sos, &y, Some(&scaled(y[0])));
    y.reverse();
    Ok(y[pad..pad + n].to_vec())
}
// @glassbox:end filtfilt

/// Magnitude response |H(f)| of the filter at the given frequencies (Hz).
pub fn sos_response(sos: &Sos, fs: f64, freqs: &[f64]) -> Vec<f64> {
    freqs
        .iter()
        .map(|&f| {
            let w = 2.0 * PI * f / fs;
            let e1 = Complex::expi(-w);
            let e2 = Complex::expi(-2.0 * w);
            let mut h = Complex::new(1.0, 0.0);
            for s in &sos.sections {
                let num = Complex::new(s[0], 0.0)
                    .add(e1.scale(s[1]))
                    .add(e2.scale(s[2]));
                let den = Complex::new(s[3], 0.0)
                    .add(e1.scale(s[4]))
                    .add(e2.scale(s[5]));
                h = h.mul(num.div(den));
            }
            h.abs()
        })
        .collect()
}

/// Decibels of a power value, floored at −300 dB.
pub fn db(power: f64) -> f64 {
    10.0 * log10(power.max(1e-30))
}

// ---------------------------------------------------------------------------------------
// Autocorrelation
// ---------------------------------------------------------------------------------------

/// Sample autocorrelation, Bartlett's bands and the Ljung–Box test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Autocorrelation {
    /// r(0) … r(max_lag); r(0) = 1.
    pub acf: Vec<f64>,
    /// Half-width of the 95% band at each lag under the hypothesis that later
    /// autocorrelations are zero (Bartlett).
    pub band: Vec<f64>,
    pub ljung_box: TestResult,
}

// @glassbox:begin autocorrelation
/// Autocorrelation up to `max_lag` (as `statsmodels.tsa.stattools.acf`, not adjusted), with
/// Bartlett's 95% bands and the Ljung–Box test over lags 1 … `max_lag`.
pub fn autocorrelation(x: &[f64], max_lag: usize) -> Res<Autocorrelation> {
    let n = x.len();
    if n < 4 {
        return Err("autocorrelation needs at least four samples".into());
    }
    let max_lag = max_lag.clamp(1, n - 2);
    let m = x.iter().sum::<f64>() / n as f64;
    let d: Vec<f64> = x.iter().map(|v| v - m).collect();
    let c0: f64 = d.iter().map(|v| v * v).sum();
    if c0 == 0.0 {
        return Err("the signal is constant".into());
    }
    let acf: Vec<f64> = (0..=max_lag)
        .map(|k| (0..n - k).map(|t| d[t] * d[t + k]).sum::<f64>() / c0)
        .collect();
    let z = normal_quantile(0.975);
    let mut cum = 0.0;
    let band: Vec<f64> = (0..=max_lag)
        .map(|k| {
            if k == 0 {
                return 0.0;
            }
            let b = z * ((1.0 + 2.0 * cum) / n as f64).sqrt();
            cum += acf[k] * acf[k];
            b
        })
        .collect();
    let nf = n as f64;
    let q = nf
        * (nf + 2.0)
        * (1..=max_lag)
            .map(|k| acf[k] * acf[k] / (nf - k as f64))
            .sum::<f64>();
    let ljung_box = TestResult {
        test: "Ljung–Box test".into(),
        statistic_name: "Q".into(),
        statistic: q,
        df: Some(max_lag as f64),
        df2: None,
        p_value: chi2_sf(q, max_lag as f64),
        null_hypothesis: format!("no autocorrelation up to lag {max_lag}"),
        estimate: None,
        effect_size: None,
        n: vec![n],
        notes: vec!["Assumes evenly spaced samples. Small p-values mean the samples are not independent; ordinary tests that assume independence then understate uncertainty.".into()],
        p_adjusted: None,
    };
    Ok(Autocorrelation {
        acf,
        band,
        ljung_box,
    })
}
// @glassbox:end autocorrelation

// ---------------------------------------------------------------------------------------
// Change points
// ---------------------------------------------------------------------------------------

/// What a change point changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeCost {
    /// The mean (least squares, `ruptures` model "l2").
    #[default]
    Mean,
    /// The mean and the variance (Gaussian likelihood, `ruptures` model "normal").
    MeanVariance,
}

struct Prefix {
    s1: Vec<f64>,
    s2: Vec<f64>,
}

impl Prefix {
    fn new(x: &[f64]) -> Self {
        let mut s1 = vec![0.0; x.len() + 1];
        let mut s2 = vec![0.0; x.len() + 1];
        for (i, v) in x.iter().enumerate() {
            s1[i + 1] = s1[i] + v;
            s2[i + 1] = s2[i] + v * v;
        }
        Prefix { s1, s2 }
    }
    fn cost(&self, a: usize, b: usize, kind: ChangeCost) -> f64 {
        let n = (b - a) as f64;
        let s1 = self.s1[b] - self.s1[a];
        let s2 = self.s2[b] - self.s2[a];
        let ss = (s2 - s1 * s1 / n).max(0.0);
        match kind {
            ChangeCost::Mean => ss,
            ChangeCost::MeanVariance => n * ln(ss / n + 1e-6),
        }
    }
}

// @glassbox:begin pelt
/// Optimal segmentation by PELT (Killick, Fearnhead and Eckley 2012), as
/// `ruptures.Pelt(model, min_size, jump=1).predict(pen)`. Returns the end of each segment
/// (the last is `x.len()`).
pub fn pelt(x: &[f64], kind: ChangeCost, min_size: usize, penalty: f64) -> Res<Vec<usize>> {
    let n = x.len();
    let min_size = min_size.max(match kind {
        ChangeCost::Mean => 1,
        ChangeCost::MeanVariance => 2,
    });
    if n < 2 * min_size {
        return Err(format!(
            "change-point detection needs at least {} samples",
            2 * min_size
        ));
    }
    if !(penalty > 0.0 && penalty.is_finite()) {
        return Err("the penalty must be positive".into());
    }
    let pre = Prefix::new(x);
    // best[t] = optimal cost of x[0..t]; prev[t] = start of its last segment.
    let mut best = vec![f64::INFINITY; n + 1];
    let mut prev = vec![usize::MAX; n + 1];
    best[0] = 0.0;
    let mut admissible: Vec<usize> = Vec::new();
    let ends: Vec<usize> = (min_size..n).chain(std::iter::once(n)).collect();
    for &end in &ends {
        admissible.push(end - min_size);
        let mut cands: Vec<(usize, f64)> = Vec::with_capacity(admissible.len());
        for &t in &admissible {
            if t != 0 && !best[t].is_finite() {
                continue;
            }
            cands.push((t, best[t] + pre.cost(t, end, kind) + penalty));
        }
        if let Some(&(t, v)) = cands
            .iter()
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        {
            best[end] = v;
            prev[end] = t;
        }
        // Prune starts that can never be optimal again.
        let keep: Vec<usize> = cands
            .iter()
            .filter(|(_, v)| *v <= best[end] + penalty)
            .map(|(t, _)| *t)
            .collect();
        admissible = keep;
    }
    let mut out = Vec::new();
    let mut e = n;
    while e > 0 {
        out.push(e);
        e = prev[e];
        if e == usize::MAX {
            return Err("no valid segmentation".into());
        }
    }
    out.reverse();
    Ok(out)
}
// @glassbox:end pelt

/// A robust noise SD from successive differences: MAD(Δx) / (0.6745 √2).
pub fn noise_sd(x: &[f64]) -> f64 {
    let mut d: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
    if d.is_empty() {
        return 0.0;
    }
    let med = median(&mut d);
    let mut dev: Vec<f64> = d.iter().map(|v| (v - med).abs()).collect();
    median(&mut dev) / (0.674_489_750_196_081_7 * std::f64::consts::SQRT_2)
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// The BIC-style default penalty: 2 σ² ln n for a change in mean (σ from successive
/// differences), 2 ln n for a change in mean and variance (2 parameters per segment).
pub fn default_penalty(x: &[f64], kind: ChangeCost) -> f64 {
    let n = x.len().max(2) as f64;
    match kind {
        ChangeCost::Mean => {
            let s = noise_sd(x);
            2.0 * s.max(1e-12).powi(2) * ln(n)
        }
        ChangeCost::MeanVariance => 2.0 * ln(n),
    }
}

// ---------------------------------------------------------------------------------------
// ECG R peaks and heart rate variability
// ---------------------------------------------------------------------------------------

// @glassbox:begin r_peaks
/// Detect R peaks in an ECG sampled at `fs` Hz (Pan–Tompkins style): 5–15 Hz zero-phase
/// band-pass, derivative, squaring, 150 ms moving-window integration, adaptive signal and
/// noise thresholds with a 250 ms refractory period and search-back for missed beats, then
/// the exact peak on the band-passed ECG. Returns sample indices.
pub fn r_peaks(ecg: &[f64], fs: f64) -> Res<Vec<usize>> {
    if fs < 50.0 {
        return Err("R-peak detection needs a sampling rate of at least 50 Hz".into());
    }
    if (ecg.len() as f64) < 3.0 * fs {
        return Err("R-peak detection needs at least 3 seconds of ECG".into());
    }
    let sos = butterworth(2, FilterKind::Bandpass, &[5.0, 15.0], fs)?;
    let mut bp = sosfiltfilt(&sos, ecg)?;
    // Polarity: make the dominant QRS deflection positive.
    let (mx, mn) = bp
        .iter()
        .fold((f64::MIN, f64::MAX), |(a, b), &v| (a.max(v), b.min(v)));
    if -mn > mx * 1.3 {
        for v in bp.iter_mut() {
            *v = -*v;
        }
    }
    let n = bp.len();
    let mut sq = vec![0.0; n];
    for i in 1..n - 1 {
        let d = (bp[i + 1] - bp[i - 1]) * fs / 2.0;
        sq[i] = d * d;
    }
    // Centred moving-window integration (150 ms).
    let w = ((0.15 * fs).round() as usize).max(1);
    let half = w / 2;
    let mut pre = vec![0.0; n + 1];
    for i in 0..n {
        pre[i + 1] = pre[i] + sq[i];
    }
    let mwi: Vec<f64> = (0..n)
        .map(|i| {
            let a = i.saturating_sub(half);
            let b = (i + half + 1).min(n);
            (pre[b] - pre[a]) / (b - a) as f64
        })
        .collect();
    // Local maxima of the integrated signal at least 200 ms apart (largest kept).
    let refractory = (0.25 * fs) as usize;
    let mut cands: Vec<usize> = (1..n - 1)
        .filter(|&i| mwi[i] > mwi[i - 1] && mwi[i] >= mwi[i + 1])
        .collect();
    cands.sort_by(|&a, &b| mwi[b].total_cmp(&mwi[a]).then(a.cmp(&b)));
    let mut kept: Vec<usize> = Vec::new();
    let min_gap = (0.2 * fs) as usize;
    let mut taken = vec![false; n];
    for c in cands {
        let lo = c.saturating_sub(min_gap);
        let hi = (c + min_gap).min(n - 1);
        if (lo..=hi).any(|j| taken[j]) {
            continue;
        }
        taken[c] = true;
        kept.push(c);
    }
    kept.sort_unstable();
    // Adaptive thresholds, learned over the first two seconds.
    let learn = ((2.0 * fs) as usize).min(n);
    let mut spk = 0.25 * mwi[..learn].iter().cloned().fold(0.0, f64::max);
    let mut npk = 0.5 * mwi[..learn].iter().sum::<f64>() / learn as f64;
    let mut beats: Vec<usize> = Vec::new();
    let mut rr_recent: Vec<f64> = Vec::new();
    let mut noise_peaks: Vec<usize> = Vec::new();
    for &c in &kept {
        let thr = npk + 0.25 * (spk - npk);
        let after_refractory = beats.last().map_or(true, |&b| c - b > refractory);
        if mwi[c] > thr && after_refractory {
            // Search back for a missed beat when this interval is long.
            if let (Some(&last), true) = (beats.last(), rr_recent.len() >= 2) {
                let mean_rr = rr_recent.iter().sum::<f64>() / rr_recent.len() as f64;
                if (c - last) as f64 > 1.66 * mean_rr {
                    if let Some(&m) = noise_peaks
                        .iter()
                        .filter(|&&p| p > last + refractory && p + refractory < c)
                        .max_by(|&&a, &&b| mwi[a].total_cmp(&mwi[b]))
                    {
                        if mwi[m] > 0.5 * thr {
                            rr_recent.push((m - last) as f64);
                            beats.push(m);
                            spk = 0.25 * mwi[m] + 0.75 * spk;
                        }
                    }
                }
            }
            if let Some(&last) = beats.last() {
                rr_recent.push((c - last) as f64);
                if rr_recent.len() > 8 {
                    rr_recent.remove(0);
                }
            }
            beats.push(c);
            spk = 0.125 * mwi[c] + 0.875 * spk;
            noise_peaks.clear();
        } else {
            npk = 0.125 * mwi[c] + 0.875 * npk;
            noise_peaks.push(c);
        }
    }
    // The R peak: the maximum of the band-passed ECG within ±75 ms.
    let r = ((0.075 * fs) as usize).max(1);
    let mut peaks: Vec<usize> = beats
        .iter()
        .map(|&b| {
            let lo = b.saturating_sub(r);
            let hi = (b + r).min(n - 1);
            (lo..=hi)
                .max_by(|&a, &c| bp[a].total_cmp(&bp[c]))
                .unwrap_or(b)
        })
        .collect();
    peaks.dedup();
    if peaks.len() < 3 {
        return Err(
            "fewer than three beats were found; check the sampling rate and the lead".into(),
        );
    }
    Ok(peaks)
}
// @glassbox:end r_peaks

/// Heart rate variability (Task Force of the ESC and NASPE, 1996).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hrv {
    /// Beats (R peaks) used, or RR intervals given.
    pub beats: usize,
    /// Intervals kept as normal-to-normal (NN).
    pub nn_intervals: usize,
    /// Intervals excluded as artefacts or ectopic beats.
    pub excluded: usize,
    /// Recording length covered by the intervals, seconds.
    pub duration_s: f64,
    pub mean_nn_ms: f64,
    pub sdnn_ms: f64,
    pub rmssd_ms: f64,
    pub sdsd_ms: f64,
    pub nn50: usize,
    pub pnn50: f64,
    pub mean_hr_bpm: f64,
    pub sd_hr_bpm: f64,
    /// Frequency domain (ms²), when the recording is long enough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency: Option<HrvFrequency>,
    /// Tachogram: (time of the beat in seconds, NN interval in ms).
    pub tachogram: Vec<(f64, f64)>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HrvFrequency {
    pub vlf_ms2: f64,
    pub lf_ms2: f64,
    pub hf_ms2: f64,
    pub total_ms2: f64,
    pub lf_hf: f64,
    pub lf_nu: f64,
    pub hf_nu: f64,
    pub lf_peak_hz: f64,
    pub hf_peak_hz: f64,
    /// The PSD of the tachogram (ms²/Hz) up to 0.5 Hz.
    pub psd: Psd,
}

/// Linear interpolation of (x, y) at `at`, clamped at the ends (as `numpy.interp`).
fn interp(xs: &[f64], ys: &[f64], at: f64) -> f64 {
    if at <= xs[0] {
        return ys[0];
    }
    if at >= xs[xs.len() - 1] {
        return ys[ys.len() - 1];
    }
    let j = xs.partition_point(|&v| v <= at);
    let (x0, x1, y0, y1) = (xs[j - 1], xs[j], ys[j - 1], ys[j]);
    y0 + (y1 - y0) * (at - x0) / (x1 - x0)
}

fn mean_sd(v: &[f64]) -> (f64, f64) {
    let n = v.len() as f64;
    let m = v.iter().sum::<f64>() / n;
    let s = if v.len() > 1 {
        (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0)).sqrt()
    } else {
        0.0
    };
    (m, s)
}

// @glassbox:begin hrv
/// Heart rate variability from RR intervals in milliseconds (in recording order).
///
/// Intervals outside 300–2,000 ms, or more than 20% from the median of the five intervals
/// around them, are excluded as artefacts or ectopic beats; successive differences use only
/// pairs of adjacent kept intervals. The frequency domain uses the NN tachogram resampled at
/// 4 Hz by linear interpolation and Welch's method (Hann, 256-sample segments, 50% overlap),
/// with power integrated over VLF 0.0033–0.04 Hz, LF 0.04–0.15 Hz and HF 0.15–0.4 Hz.
pub fn hrv(rr_ms: &[f64]) -> Res<Hrv> {
    if rr_ms.len() < 3 {
        return Err("HRV needs at least three RR intervals".into());
    }
    let n = rr_ms.len();
    let ok: Vec<bool> = (0..n)
        .map(|i| {
            let v = rr_ms[i];
            if !(300.0..=2000.0).contains(&v) || !v.is_finite() {
                return false;
            }
            let lo = i.saturating_sub(2);
            let hi = (i + 3).min(n);
            let mut around: Vec<f64> = (lo..hi)
                .map(|j| rr_ms[j])
                .filter(|x| (300.0..=2000.0).contains(x))
                .collect();
            if around.is_empty() {
                return false;
            }
            let med = median(&mut around);
            (v - med).abs() <= 0.2 * med
        })
        .collect();
    let nn: Vec<f64> = (0..n).filter(|&i| ok[i]).map(|i| rr_ms[i]).collect();
    if nn.len() < 3 {
        return Err("fewer than three normal intervals remain after artefact removal".into());
    }
    let diffs: Vec<f64> = (1..n)
        .filter(|&i| ok[i] && ok[i - 1])
        .map(|i| rr_ms[i] - rr_ms[i - 1])
        .collect();
    let (mean_nn, sdnn) = mean_sd(&nn);
    let rmssd = if diffs.is_empty() {
        f64::NAN
    } else {
        (diffs.iter().map(|d| d * d).sum::<f64>() / diffs.len() as f64).sqrt()
    };
    let (_, sdsd) = mean_sd(&diffs);
    let nn50 = diffs.iter().filter(|d| d.abs() > 50.0).count();
    let pnn50 = if diffs.is_empty() {
        f64::NAN
    } else {
        100.0 * nn50 as f64 / diffs.len() as f64
    };
    let hr: Vec<f64> = nn.iter().map(|v| 60_000.0 / v).collect();
    let (mean_hr, sd_hr) = mean_sd(&hr);
    // Beat times from the cumulative RR (all intervals, so gaps keep their real timing).
    let mut t = 0.0;
    let mut times = Vec::with_capacity(n);
    for &v in rr_ms {
        t += v / 1000.0;
        times.push(t);
    }
    let duration = t;
    let tachogram: Vec<(f64, f64)> = (0..n)
        .filter(|&i| ok[i])
        .map(|i| (times[i], rr_ms[i]))
        .collect();
    let mut notes = Vec::new();
    if n - nn.len() > 0 {
        notes.push(format!(
            "{} of {} intervals excluded as artefacts or ectopic beats (outside 300–2,000 ms or more than 20% from the local median).",
            n - nn.len(),
            n
        ));
    }
    let frequency = if duration >= 60.0 {
        let tx: Vec<f64> = tachogram.iter().map(|p| p.0).collect();
        let ty: Vec<f64> = tachogram.iter().map(|p| p.1).collect();
        let fs = 4.0;
        let count = ((tx[tx.len() - 1] - tx[0]) * fs).floor() as usize + 1;
        let grid: Vec<f64> = (0..count)
            .map(|k| interp(&tx, &ty, tx[0] + k as f64 / fs))
            .collect();
        let psd = welch(&grid, fs, 256, 128, Detrend::Constant)?;
        let vlf = band_power(&psd, 0.0033, 0.04);
        let lf = band_power(&psd, 0.04, 0.15);
        let hf = band_power(&psd, 0.15, 0.4);
        let peak = |lo: f64, hi: f64| {
            psd.frequencies
                .iter()
                .zip(&psd.power)
                .filter(|(f, _)| **f >= lo && **f < hi)
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(f, _)| *f)
                .unwrap_or(f64::NAN)
        };
        let keep = psd.frequencies.iter().filter(|f| **f <= 0.5).count();
        if duration < 300.0 {
            notes.push("Frequency-domain measures from less than 5 minutes: LF is unreliable below 2 minutes and VLF needs longer recordings; compare only recordings of equal length.".into());
        }
        Some(HrvFrequency {
            vlf_ms2: vlf,
            lf_ms2: lf,
            hf_ms2: hf,
            total_ms2: vlf + lf + hf,
            lf_hf: lf / hf,
            lf_nu: 100.0 * lf / (lf + hf),
            hf_nu: 100.0 * hf / (lf + hf),
            lf_peak_hz: peak(0.04, 0.15),
            hf_peak_hz: peak(0.15, 0.4),
            psd: Psd {
                frequencies: psd.frequencies[..keep].to_vec(),
                power: psd.power[..keep].to_vec(),
            },
        })
    } else {
        notes.push(
            "Recording shorter than 60 s: frequency-domain measures are not computed.".into(),
        );
        None
    };
    notes.push(
        "HRV depends on breathing, posture, time of day and medication; compare like with like."
            .into(),
    );
    Ok(Hrv {
        beats: n + 1,
        nn_intervals: nn.len(),
        excluded: n - nn.len(),
        duration_s: duration,
        mean_nn_ms: mean_nn,
        sdnn_ms: sdnn,
        rmssd_ms: rmssd,
        sdsd_ms: sdsd,
        nn50,
        pnn50,
        mean_hr_bpm: mean_hr,
        sd_hr_bpm: sd_hr,
        frequency,
        tachogram,
        notes,
    })
}
// @glassbox:end hrv

// ---------------------------------------------------------------------------------------
// Synthetic ECG
// ---------------------------------------------------------------------------------------

/// A synthetic single-lead ECG, for tests, tutorials and demonstrations only.
#[derive(Debug, Clone, PartialEq)]
pub struct SyntheticEcg {
    pub fs: f64,
    /// Millivolts.
    pub ecg: Vec<f64>,
    /// Respiration (arbitrary units), breathing at `resp_hz`.
    pub respiration: Vec<f64>,
    /// True R-peak sample indices.
    pub r_peaks: Vec<usize>,
    /// True RR intervals, ms.
    pub rr_ms: Vec<f64>,
}

/// Build a synthetic ECG: PQRST waves as Gaussians around each beat; RR intervals with
/// respiratory sinus arrhythmia (`resp_hz`), a 0.1 Hz Mayer wave and random jitter; the heart
/// rate steps from `hr_bpm.0` to `hr_bpm.1` half-way through; baseline wander, 50 Hz mains
/// interference and white noise. Deterministic for a seed.
pub fn synthetic_ecg(
    fs: f64,
    seconds: f64,
    hr_bpm: (f64, f64),
    resp_hz: f64,
    seed: u64,
) -> SyntheticEcg {
    let mut rng = rustclinica_core::rng::Rng::new(seed);
    let n = (fs * seconds) as usize;
    let mut beats = Vec::new();
    let mut t = 0.4;
    while t < seconds - 0.6 {
        beats.push(t);
        let hr = if t < seconds / 2.0 {
            hr_bpm.0
        } else {
            hr_bpm.1
        };
        let base = 60.0 / hr;
        let rr = base * (1.0 + 0.06 * sin(2.0 * PI * resp_hz * t) + 0.03 * sin(2.0 * PI * 0.1 * t))
            + 0.012 * rng.normal();
        t += rr;
    }
    // (offset s, amplitude mV, width s)
    let waves = [
        (-0.20, 0.15, 0.025),
        (-0.03, -0.12, 0.010),
        (0.0, 1.20, 0.012),
        (0.03, -0.28, 0.010),
    ];
    let mut ecg = vec![0.0; n];
    for (k, &b) in beats.iter().enumerate() {
        let rr = if k + 1 < beats.len() {
            beats[k + 1] - b
        } else {
            0.8
        };
        let mut wv: Vec<(f64, f64, f64)> = waves.to_vec();
        wv.push((0.28 * rr.sqrt(), 0.32, 0.06));
        let lo = (((b - 0.4) * fs).max(0.0)) as usize;
        let hi = (((b + 0.6) * fs) as usize).min(n);
        for (i, v) in ecg.iter_mut().enumerate().take(hi).skip(lo) {
            let ti = i as f64 / fs - b;
            for &(mu, a, sd) in &wv {
                let z = (ti - mu) / sd;
                *v += a * rustclinica_core::math::exp(-0.5 * z * z);
            }
        }
    }
    let mut resp = vec![0.0; n];
    for i in 0..n {
        let ti = i as f64 / fs;
        ecg[i] += 0.12 * sin(2.0 * PI * resp_hz * ti)
            + 0.04 * sin(2.0 * PI * 50.0 * ti)
            + 0.02 * rng.normal();
        resp[i] = sin(2.0 * PI * resp_hz * ti) + 0.05 * rng.normal();
    }
    let r_peaks: Vec<usize> = beats.iter().map(|b| (b * fs).round() as usize).collect();
    let rr_ms = beats.windows(2).map(|w| 1000.0 * (w[1] - w[0])).collect();
    SyntheticEcg {
        fs,
        ecg,
        respiration: resp,
        r_peaks,
        rr_ms,
    }
}

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("signal.rs");

#[cfg(test)]
mod tests {
    use super::*;
    // Reference values are printed by Python at full precision; some equal named constants.
    #[allow(clippy::approx_constant)]
    mod reference {
        include!("reference_signal.rs");
    }
    use reference::*;

    fn close_all(a: &[f64], b: &[f64], tol: f64, what: &str) {
        assert_eq!(a.len(), b.len(), "{what}: length");
        let scale = b.iter().fold(1.0f64, |m, v| m.max(v.abs()));
        for (i, (x, y)) in a.iter().zip(b).enumerate() {
            assert!((x - y).abs() <= tol * scale, "{what}[{i}]: {x} vs {y}");
        }
    }

    #[test]
    fn fft_and_detrend_match_numpy_and_scipy() {
        let f = rfft(&SIG);
        close_all(
            &f.iter().map(|c| c.re).collect::<Vec<_>>(),
            &RFFT_RE,
            1e-12,
            "rfft re",
        );
        close_all(
            &f.iter().map(|c| c.im).collect::<Vec<_>>(),
            &RFFT_IM,
            1e-12,
            "rfft im",
        );
        let c: Vec<Complex> = SIG[..100].iter().map(|&v| Complex::new(v, 0.0)).collect();
        let f = fft(&c);
        close_all(
            &f.iter().map(|c| c.re).collect::<Vec<_>>(),
            &FFT100_RE,
            1e-12,
            "fft100 re",
        );
        close_all(
            &f.iter().map(|c| c.im).collect::<Vec<_>>(),
            &FFT100_IM,
            1e-12,
            "fft100 im",
        );
        close_all(
            &detrend(&SIG, Detrend::Linear),
            &DETREND_LINEAR,
            1e-12,
            "detrend",
        );
    }

    #[test]
    fn butterworth_filters_match_scipy() {
        let freqs = [0.5, 1.0, 5.0, 10.0, 20.0, 40.0];
        for (sos, ff, sf, resp) in [
            (
                butterworth(4, FilterKind::Lowpass, &[10.0], 100.0),
                &FILTFILT_LOW[..],
                &SOSFILT_LOW[..],
                &RESPONSE_LOW[..],
            ),
            (
                butterworth(3, FilterKind::Highpass, &[0.5], 100.0),
                &FILTFILT_HIGH[..],
                &SOSFILT_HIGH[..],
                &RESPONSE_HIGH[..],
            ),
            (
                butterworth(2, FilterKind::Bandpass, &[5.0, 15.0], 100.0),
                &FILTFILT_BAND[..],
                &SOSFILT_BAND[..],
                &RESPONSE_BAND[..],
            ),
            (
                butterworth(4, FilterKind::Bandstop, &[8.0, 12.0], 100.0),
                &FILTFILT_STOP[..],
                &SOSFILT_STOP[..],
                &RESPONSE_STOP[..],
            ),
            (
                butterworth(5, FilterKind::Lowpass, &[3.0], 100.0),
                &FILTFILT_LOW5[..],
                &SOSFILT_LOW5[..],
                &RESPONSE_LOW5[..],
            ),
        ] {
            let sos = sos.unwrap();
            close_all(&sos_response(&sos, 100.0, &freqs), resp, 1e-10, "response");
            close_all(&sosfilt(&sos, &SIG, None), sf, 1e-9, "sosfilt");
            close_all(&sosfiltfilt(&sos, &SIG).unwrap(), ff, 1e-9, "sosfiltfilt");
        }
        assert!(butterworth(4, FilterKind::Bandpass, &[10.0], 100.0).is_err());
        assert!(butterworth(4, FilterKind::Lowpass, &[60.0], 100.0).is_err());
    }

    #[test]
    fn spectra_match_scipy() {
        close_all(
            &welch(&SIG, 100.0, 256, 128, Detrend::Constant)
                .unwrap()
                .power,
            &WELCH,
            1e-11,
            "welch",
        );
        close_all(
            &welch(&SIG[..999], 100.0, 200, 50, Detrend::Linear)
                .unwrap()
                .power,
            &WELCH_ODD,
            1e-11,
            "welch odd",
        );
        close_all(
            &periodogram(&SIG, 100.0, Detrend::Constant).unwrap().power,
            &PERIODOGRAM,
            1e-11,
            "periodogram",
        );
        let s = spectrogram(&SIG, 100.0, 128, 64, Detrend::Constant).unwrap();
        close_all(&s.times, &SPEC_TIMES, 1e-12, "spectrogram times");
        close_all(&s.power.concat(), &SPEC, 1e-11, "spectrogram");
    }

    #[test]
    fn autocorrelation_matches_statsmodels() {
        let a = autocorrelation(&SIG, 20).unwrap();
        close_all(&a.acf, &ACF, 1e-12, "acf");
        let a10 = autocorrelation(&SIG, 10).unwrap();
        assert!((a10.ljung_box.statistic - LJUNGBOX[0]).abs() < 1e-9 * LJUNGBOX[0]);
        assert!((a.ljung_box.statistic - LJUNGBOX[2]).abs() < 1e-9 * LJUNGBOX[2]);
        // p-values are tiny here; both are effectively zero.
        assert!(a.ljung_box.p_value <= LJUNGBOX[3].max(1e-300) * 1.0001 + 1e-300);
        assert!(a.band[1] > 0.0 && a.band[2] > a.band[1]);
    }

    #[test]
    fn pelt_matches_ruptures() {
        let as_usize = |v: &[f64]| v.iter().map(|x| *x as usize).collect::<Vec<_>>();
        assert_eq!(
            pelt(&CP_SIGNAL, ChangeCost::Mean, 5, 0.3).unwrap(),
            as_usize(&CP_PEN_0_3)
        );
        assert_eq!(
            pelt(&CP_SIGNAL, ChangeCost::Mean, 5, 3.0).unwrap(),
            as_usize(&CP_PEN_3_0)
        );
        assert_eq!(
            pelt(&CP_SIGNAL, ChangeCost::Mean, 5, 50.0).unwrap(),
            as_usize(&CP_PEN_50_0)
        );
        assert_eq!(
            pelt(&CPV_SIGNAL, ChangeCost::MeanVariance, 10, 20.0).unwrap(),
            as_usize(&CPV_PEN_20)
        );
        // The default penalty finds the true changes.
        let pen = default_penalty(&CP_SIGNAL, ChangeCost::Mean);
        assert_eq!(
            pelt(&CP_SIGNAL, ChangeCost::Mean, 5, pen).unwrap(),
            vec![150, 260, 400, 500]
        );
    }

    #[test]
    fn hrv_matches_task_force_definitions() {
        let h = hrv(&RR).unwrap();
        assert_eq!(h.nn_intervals as f64, HRV_TIME[0]);
        assert_eq!(h.excluded, 2);
        let got = [
            h.mean_nn_ms,
            h.sdnn_ms,
            h.rmssd_ms,
            h.sdsd_ms,
            h.nn50 as f64,
            h.pnn50,
            h.mean_hr_bpm,
            h.sd_hr_bpm,
        ];
        close_all(&got, &HRV_TIME[1..], 1e-12, "hrv time");
        let f = h.frequency.unwrap();
        close_all(
            &[f.vlf_ms2, f.lf_ms2, f.hf_ms2, f.lf_hf],
            &HRV_FREQ,
            1e-9,
            "hrv freq",
        );
        assert!((f.hf_peak_hz - 0.25).abs() < 0.02, "{}", f.hf_peak_hz);
    }

    #[test]
    fn r_peaks_found_in_synthetic_ecg() {
        for (fs, hr, seed) in [
            (250.0, (62.0, 84.0), 1u64),
            (500.0, (95.0, 120.0), 2),
            (128.0, (55.0, 70.0), 3),
        ] {
            let s = synthetic_ecg(fs, 90.0, hr, 0.25, seed);
            let found = r_peaks(&s.ecg, fs).unwrap();
            let tol = (0.02 * fs) as i64;
            let tp = s
                .r_peaks
                .iter()
                .filter(|&&t| found.iter().any(|&f| (f as i64 - t as i64).abs() <= tol))
                .count();
            assert_eq!(tp, s.r_peaks.len(), "fs {fs}: sensitivity");
            assert_eq!(found.len(), s.r_peaks.len(), "fs {fs}: false positives");
            // Inverted lead.
            let inv: Vec<f64> = s.ecg.iter().map(|v| -v).collect();
            assert_eq!(
                r_peaks(&inv, fs).unwrap().len(),
                s.r_peaks.len(),
                "fs {fs}: inverted"
            );
            // HRV from detected peaks is close to HRV from the true beats.
            let rr: Vec<f64> = found
                .windows(2)
                .map(|w| 1000.0 * (w[1] - w[0]) as f64 / fs)
                .collect();
            let a = hrv(&rr).unwrap();
            let b = hrv(&s.rr_ms).unwrap();
            assert!((a.mean_nn_ms - b.mean_nn_ms).abs() < 1.0);
            assert!(
                (a.sdnn_ms - b.sdnn_ms).abs() < 0.05 * b.sdnn_ms + 1.0,
                "{} vs {}",
                a.sdnn_ms,
                b.sdnn_ms
            );
        }
        assert!(r_peaks(&[0.0; 100], 250.0).is_err());
    }
}
