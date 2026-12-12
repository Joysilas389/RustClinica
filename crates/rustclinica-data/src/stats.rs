//! Descriptive statistics over present (non-missing) values.

/// Arithmetic mean, `None` for an empty slice.
pub fn mean(x: &[f64]) -> Option<f64> {
    if x.is_empty() {
        None
    } else {
        Some(x.iter().sum::<f64>() / x.len() as f64)
    }
}

/// Sample standard deviation (n - 1 denominator), `None` when n < 2.
pub fn sd(x: &[f64]) -> Option<f64> {
    if x.len() < 2 {
        return None;
    }
    let m = mean(x)?;
    Some((x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (x.len() - 1) as f64).sqrt())
}

/// Quantile using linear interpolation between order statistics
/// (Hyndman & Fan type 7, the default in R and NumPy). `sorted` must be ascending.
pub fn quantile_sorted(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() || !(0.0..=1.0).contains(&p) {
        return None;
    }
    let h = (sorted.len() - 1) as f64 * p;
    let lo = h.floor() as usize;
    let hi = h.ceil() as usize;
    Some(sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo]))
}

/// Present values of an optional slice, sorted ascending.
pub fn present_sorted(x: &[Option<f64>]) -> Vec<f64> {
    let mut v: Vec<f64> = x.iter().flatten().copied().collect();
    v.sort_by(|a, b| a.total_cmp(b));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_values() {
        // Reference values match R: mean, sd, quantile(type = 7).
        let x = [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0];
        assert_eq!(mean(&x), Some(5.0));
        assert!((sd(&x).unwrap() - 2.138089935299395).abs() < 1e-12);
        assert_eq!(quantile_sorted(&x, 0.5), Some(4.5));
        assert_eq!(quantile_sorted(&x, 0.25), Some(4.0));
        assert!((quantile_sorted(&x, 0.75).unwrap() - 5.5).abs() < 1e-12);
    }

    #[test]
    fn degenerate_inputs() {
        assert_eq!(mean(&[]), None);
        assert_eq!(sd(&[1.0]), None);
        assert_eq!(quantile_sorted(&[3.0], 0.9), Some(3.0));
    }
}
