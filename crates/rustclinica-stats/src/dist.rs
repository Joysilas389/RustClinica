//! Probability distributions used by the hypothesis tests and power calculations.
//!
//! Everything is pure Rust over `libm`, so results are bit-identical natively and
//! in WebAssembly. Accuracy is checked against SciPy reference values in the
//! tests (absolute error below 1e-10 for probabilities in normal use).

use rustclinica_core::math::{exp, ln};

/// Natural logarithm of the gamma function for x > 0 (Lanczos, g = 7, n = 9).
pub fn ln_gamma(x: f64) -> f64 {
    const G: f64 = 7.0;
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        // Reflection: Γ(x)Γ(1−x) = π / sin(πx).
        let pi = std::f64::consts::PI;
        return ln(pi / libm::sin(pi * x).abs()) - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = C[0];
    let t = x + G + 0.5;
    for (i, c) in C.iter().enumerate().skip(1) {
        a += c / (x + i as f64);
    }
    0.5 * ln(2.0 * std::f64::consts::PI) + (x + 0.5) * ln(t) - t + ln(a)
}

/// Continued fraction for the incomplete beta function (modified Lentz).
fn beta_cf(a: f64, b: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let (qab, qap, qam) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..=10_000 {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

/// Regularised incomplete beta function I_x(a, b).
pub fn inc_beta(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ln_front = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * ln(x) + b * ln(1.0 - x);
    let front = exp(ln_front);
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_cf(a, b, x) / a
    } else {
        1.0 - front * beta_cf(b, a, 1.0 - x) / b
    }
}

/// Regularised upper incomplete gamma function Q(a, x) = 1 − P(a, x).
pub fn inc_gamma_q(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    let ln_front = -x + a * ln(x) - ln_gamma(a);
    if x < a + 1.0 {
        // Series for P.
        let mut sum = 1.0 / a;
        let mut term = sum;
        let mut ap = a;
        for _ in 0..10_000 {
            ap += 1.0;
            term *= x / ap;
            sum += term;
            if term.abs() < sum.abs() * 1e-17 {
                break;
            }
        }
        1.0 - sum * exp(ln_front)
    } else {
        // Continued fraction for Q (modified Lentz).
        const TINY: f64 = 1e-300;
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / TINY;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..=10_000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < TINY {
                d = TINY;
            }
            c = b + an / c;
            if c.abs() < TINY {
                c = TINY;
            }
            d = 1.0 / d;
            let del = d * c;
            h *= del;
            if (del - 1.0).abs() < 1e-16 {
                break;
            }
        }
        exp(ln_front) * h
    }
}

/// Standard normal cumulative distribution function.
pub fn normal_cdf(z: f64) -> f64 {
    0.5 * libm::erfc(-z / std::f64::consts::SQRT_2)
}

/// Standard normal quantile (Wichura's AS 241, about 16 significant digits).
// The coefficients are kept exactly as published.
#[allow(clippy::excessive_precision, clippy::inconsistent_digit_grouping)]
pub fn normal_quantile(p: f64) -> f64 {
    if p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    let q = p - 0.5;
    if q.abs() <= 0.425 {
        let r = 0.180625 - q * q;
        return q
            * (((((((r * 2509.080_928_730_122_7 + 33430.575_583_588_128) * r
                + 67265.770_927_008_7)
                * r
                + 45921.953_931_549_87)
                * r
                + 13731.693_765_509_461)
                * r
                + 1971.590_950_306_551_3)
                * r
                + 133.141_667_891_784_38)
                * r
                + 3.387_132_872_796_366_5)
            / (((((((r * 5226.495_278_852_545 + 28729.085_735_721_943) * r
                + 39307.895_800_092_71)
                * r
                + 21213.794_301_586_597)
                * r
                + 5394.196_021_424_751)
                * r
                + 687.187_007_492_057_9)
                * r
                + 42.313_330_701_600_91)
                * r
                + 1.0);
    }
    let mut r = if q < 0.0 { p } else { 1.0 - p };
    r = libm::sqrt(-ln(r));
    let v = if r <= 5.0 {
        r -= 1.6;
        (((((((r * 7.745_450_142_783_414e-4 + 0.022_723_844_989_269_184) * r
            + 0.241_780_725_177_450_6)
            * r
            + 1.270_458_252_452_368_4)
            * r
            + 3.647_848_324_763_204_5)
            * r
            + 5.769_497_221_460_691)
            * r
            + 4.630_337_846_156_546)
            * r
            + 1.423_437_110_749_683_5)
            / (((((((r * 1.050_750_071_644_416_9e-9 + 5.475_938_084_995_345e-4) * r
                + 0.015_198_666_563_616_457)
                * r
                + 0.148_103_976_427_480_08)
                * r
                + 0.689_767_334_985_1)
                * r
                + 1.676_384_830_183_803_8)
                * r
                + 2.053_191_626_637_759)
                * r
                + 1.0)
    } else {
        r -= 5.0;
        (((((((r * 2.010_334_399_292_288_1e-7 + 2.711_555_568_743_487_6e-5) * r
            + 0.001_242_660_947_388_078_4)
            * r
            + 0.026_532_189_526_576_124)
            * r
            + 0.296_560_571_828_504_9)
            * r
            + 1.784_826_539_917_291_3)
            * r
            + 5.463_784_911_164_114)
            * r
            + 6.657_904_643_501_103)
            / (((((((r * 2.044_263_103_389_939_7e-15 + 1.421_511_758_316_446e-7) * r
                + 1.846_318_317_510_054_8e-5)
                * r
                + 7.868_691_311_456_133e-4)
                * r
                + 0.014_875_361_290_850_615)
                * r
                + 0.136_929_880_922_735_8)
                * r
                + 0.599_832_206_555_888)
                * r
                + 1.0)
    };
    if q < 0.0 {
        -v
    } else {
        v
    }
}

/// Student's t cumulative distribution function.
pub fn t_cdf(t: f64, df: f64) -> f64 {
    let tail = 0.5 * inc_beta(df / 2.0, 0.5, df / (df + t * t));
    if t > 0.0 {
        1.0 - tail
    } else {
        tail
    }
}

/// Two-sided p-value for a t statistic.
pub fn t_two_sided(t: f64, df: f64) -> f64 {
    inc_beta(df / 2.0, 0.5, df / (df + t * t)).min(1.0)
}

/// Student's t quantile, by bisection on [`t_cdf`] (deterministic, ~1e-12).
pub fn t_quantile(p: f64, df: f64) -> f64 {
    if p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    if p < 0.5 {
        return -t_quantile(1.0 - p, df);
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    while t_cdf(hi, df) < p {
        lo = hi;
        hi *= 2.0;
        if hi > 1e12 {
            return hi;
        }
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if t_cdf(mid, df) < p {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 1e-13 * hi.max(1.0) {
            break;
        }
    }
    0.5 * (lo + hi)
}

/// Upper tail of the chi-square distribution, P(X ≥ x).
pub fn chi2_sf(x: f64, df: f64) -> f64 {
    inc_gamma_q(df / 2.0, x / 2.0)
}

/// Quantile of the F distribution with `d1` and `d2` degrees of freedom (which may be
/// fractional), by bisection on the regularised incomplete beta function.
pub fn f_quantile(p: f64, d1: f64, d2: f64) -> f64 {
    if p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    // X = d1 F / (d1 F + d2) is Beta(d1/2, d2/2).
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if inc_beta(d1 / 2.0, d2 / 2.0, mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let x = 0.5 * (lo + hi);
    d2 * x / (d1 * (1.0 - x))
}

/// Upper tail of the F distribution, P(X ≥ f).
pub fn f_sf(f: f64, d1: f64, d2: f64) -> f64 {
    if f <= 0.0 {
        return 1.0;
    }
    inc_beta(d2 / 2.0, d1 / 2.0, d2 / (d2 + d1 * f))
}

/// Cumulative distribution function of the noncentral t distribution, P(T ≤ t), with
/// `df` degrees of freedom (which may be fractional) and noncentrality `delta`.
///
/// Lenth's algorithm AS 243 (1989): the twin Poisson-weighted series of incomplete beta
/// functions, summed until the error bound is below 1e-14. For |delta| > 37, where the
/// Poisson weights underflow, it uses the normal approximation of Abramowitz and Stegun
/// 26.7.10 (the probabilities there are within 1e-6 of 0 or 1 in power calculations).
pub fn nct_cdf(t: f64, df: f64, delta: f64) -> f64 {
    if delta == 0.0 {
        return t_cdf(t, df);
    }
    if delta.abs() > 37.0 {
        let z = (t * (1.0 - 1.0 / (4.0 * df)) - delta) / (1.0 + t * t / (2.0 * df)).sqrt();
        return normal_cdf(z);
    }
    let (tt, del, neg) = if t < 0.0 {
        (-t, -delta, true)
    } else {
        (t, delta, false)
    };
    let x = tt * tt / (tt * tt + df);
    let mut total = 0.0;
    if x > 0.0 {
        let lambda = del * del;
        let mut p = 0.5 * exp(-0.5 * lambda);
        let mut q = (2.0 / std::f64::consts::PI).sqrt() * p * del;
        let mut s = 0.5 - p;
        let mut a = 0.5;
        let b = 0.5 * df;
        let rxb = exp(b * ln(1.0 - x));
        let albeta = ln_gamma(a) + ln_gamma(b) - ln_gamma(a + b);
        let mut xodd = inc_beta(a, b, x);
        let mut godd = 2.0 * rxb * exp(a * ln(x) - albeta);
        let mut xeven = 1.0 - rxb;
        let mut geven = b * x * rxb;
        total = p * xodd + q * xeven;
        let mut en = 1.0;
        for _ in 0..5000 {
            a += 1.0;
            xodd -= godd;
            xeven -= geven;
            godd *= x * (a + b - 1.0) / a;
            geven *= x * (a + b - 0.5) / (a + 0.5);
            p *= lambda / (2.0 * en);
            q *= lambda / (2.0 * en + 1.0);
            s -= p;
            en += 1.0;
            total += p * xodd + q * xeven;
            if 2.0 * s * (xodd - godd) <= 1e-14 {
                break;
            }
        }
    }
    total += normal_cdf(-del);
    let total = total.clamp(0.0, 1.0);
    if neg {
        1.0 - total
    } else {
        total
    }
}

/// Upper tail of the noncentral F distribution, P(F ≥ f), with `d1` and `d2` degrees of
/// freedom and noncentrality `lambda`: the Poisson(λ/2) mixture of central beta tails,
/// summed outwards from the largest weight until the remaining weight is below 1e-15.
pub fn ncf_sf(f: f64, d1: f64, d2: f64, lambda: f64) -> f64 {
    if f <= 0.0 {
        return 1.0;
    }
    if lambda <= 0.0 {
        return f_sf(f, d1, d2);
    }
    let y = d1 * f / (d1 * f + d2);
    let h = lambda / 2.0;
    let mode = h.floor();
    let weight = |j: f64| exp(-h + j * ln(h) - ln_gamma(j + 1.0));
    let term = |j: f64| weight(j) * (1.0 - inc_beta(d1 / 2.0 + j, d2 / 2.0, y));
    let mut total = 0.0;
    let mut used = 0.0;
    let mut j = mode;
    // Downwards from the mode (including it), then upwards.
    loop {
        total += term(j);
        used += weight(j);
        if j == 0.0 || weight(j) < 1e-17 {
            break;
        }
        j -= 1.0;
    }
    let mut j = mode + 1.0;
    while 1.0 - used > 1e-15 && j < mode + 100_000.0 {
        let w = weight(j);
        total += term(j);
        used += w;
        if w < 1e-17 && j > mode + 10.0 {
            break;
        }
        j += 1.0;
    }
    total.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b}");
    }

    // Reference values from SciPy 1.18 (scipy.special / scipy.stats).
    #[test]
    fn gamma_and_beta() {
        close(ln_gamma(0.5), 0.5723649429247001, 1e-13);
        close(ln_gamma(10.0), 12.801827480081469, 1e-12);
        close(ln_gamma(123.4), 469.3360974421906, 1e-10);
        close(inc_beta(2.0, 3.0, 0.4), 0.5248, 1e-13);
        close(inc_beta(0.5, 7.5, 0.05), 0.6117140988441078, 1e-12);
        close(inc_gamma_q(3.0, 2.0), 0.6766764161830634, 1e-13);
        close(inc_gamma_q(10.0, 25.0), 0.0002214766382487835, 1e-15);
    }

    #[test]
    fn normal() {
        close(normal_cdf(1.959963984540054), 0.975, 1e-15);
        close(normal_cdf(-3.5), 0.00023262907903552502, 1e-17);
        close(normal_quantile(0.975), 1.959963984540054, 1e-14);
        close(normal_quantile(1e-10), -6.361340902404056, 1e-12);
    }

    #[test]
    fn t_chi2_f() {
        close(t_cdf(2.0, 5.0), 0.9490302605850709, 1e-13);
        close(t_two_sided(2.5, 12.3), 0.027492775039948656, 1e-12);
        close(t_quantile(0.975, 10.0), 2.228138851986274, 1e-10);
        close(t_quantile(0.975, 3.7), 2.8675207071911895, 1e-10);
        close(chi2_sf(3.84, 1.0), 0.05004352124870519, 1e-13);
        close(chi2_sf(20.0, 7.0), 0.005569683072945574, 1e-13);
        close(f_sf(3.2, 2.0, 40.0), 0.051385456071628095, 1e-12);
    }

    #[test]
    fn noncentral_t_and_f_match_scipy() {
        // scipy.stats.nct.cdf and scipy.stats.ncf.sf (SciPy 1.18).
        for (t, df, d, want) in [
            (2.0, 10.0, 1.5, 0.6591540724421909),
            (-1.3, 7.5, 0.8, 0.02510863218205904),
            (1.97, 198.0, 2.5, 0.29808904167856165),
            (0.5, 3.0, -1.2, 0.9485633248112533),
            (3.2, 40.0, 5.0, 0.04337497155922646),
            (1.0, 5.0, 0.0, 0.8183912661754386),
        ] {
            close(nct_cdf(t, df, d), want, 1e-11);
        }
        for (f, d1, d2, l, want) in [
            (2.5, 3.0, 40.0, 6.0, 0.5481613541166706),
            (3.1, 2.0, 27.0, 12.5, 0.8793929247965436),
            (1.2, 5.0, 100.0, 0.7, 0.39239084843061384),
            (2.0, 4.0, 95.0, 40.0, 0.9999169092264615),
        ] {
            close(ncf_sf(f, d1, d2, l), want, 1e-11);
        }
    }
}
