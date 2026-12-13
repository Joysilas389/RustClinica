//! Hypothesis tests, effect sizes and confidence intervals.
//!
//! Defaults follow R's `stats` package (and agree with SciPy): two-sided
//! alternatives, Welch's t-test for two groups, continuity corrections where R
//! applies them, exact Mann–Whitney and Wilcoxon p-values for small samples
//! without ties, and Fisher's two-sided rule `P ≤ P_obs·(1 + 1e-7)`.
//! Every result says which test ran, with its statistic, degrees of freedom,
//! p-value, an estimate with a 95% interval where one exists, an effect size
//! and plain-language notes on assumptions.

use crate::dist::{
    chi2_sf, f_sf, inc_beta, ln_gamma, normal_cdf, normal_quantile, t_quantile, t_two_sided,
};
use rustclinica_core::math::{exp, ln};
use serde::{Deserialize, Serialize};

/// Confidence level used throughout.
pub const LEVEL: f64 = 0.95;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Estimate {
    pub name: String,
    pub value: f64,
    /// 95% confidence interval, when one is defined.
    pub ci: Option<(f64, f64)>,
}

impl Estimate {
    fn new(name: &str, value: f64, ci: Option<(f64, f64)>) -> Self {
        Estimate {
            name: name.into(),
            value,
            ci,
        }
    }
}

/// The outcome of one hypothesis test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestResult {
    /// Human-readable test name, for example "Welch two-sample t-test".
    pub test: String,
    /// Symbol of the statistic: t, F, U, V, H, χ², z, W, r, ρ, τ.
    pub statistic_name: String,
    pub statistic: f64,
    pub df: Option<f64>,
    /// Second degrees of freedom (F tests).
    pub df2: Option<f64>,
    pub p_value: f64,
    /// Null hypothesis in words.
    pub null_hypothesis: String,
    pub estimate: Option<Estimate>,
    pub effect_size: Option<Estimate>,
    /// Sample size in each group (one entry for one-sample and paired tests).
    pub n: Vec<usize>,
    pub notes: Vec<String>,
    /// p-value adjusted for multiple comparisons across an analysis plan, when requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p_adjusted: Option<f64>,
}

/// Why a test could not be computed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestError(pub String);

impl std::fmt::Display for TestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for TestError {}

pub type Result<T> = std::result::Result<T, TestError>;

fn fail<T>(s: impl Into<String>) -> Result<T> {
    Err(TestError(s.into()))
}

fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}

fn var(x: &[f64]) -> f64 {
    let m = mean(x);
    x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (x.len() as f64 - 1.0)
}

fn sqrt(x: f64) -> f64 {
    x.sqrt()
}

fn z975() -> f64 {
    normal_quantile(0.5 + LEVEL / 2.0)
}

/// Mid-ranks (ties get the average rank), 1-based, plus the tie group sizes.
pub fn ranks(x: &[f64]) -> (Vec<f64>, Vec<usize>) {
    let mut idx: Vec<usize> = (0..x.len()).collect();
    idx.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut r = vec![0.0; x.len()];
    let mut ties = Vec::new();
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && x[idx[j + 1]] == x[idx[i]] {
            j += 1;
        }
        let avg = (i + j) as f64 / 2.0 + 1.0;
        for &k in &idx[i..=j] {
            r[k] = avg;
        }
        if j > i {
            ties.push(j - i + 1);
        }
        i = j + 1;
    }
    (r, ties)
}

// ---------------------------------------------------------------- t-tests

// @glassbox:begin one_sample_t
/// One-sample t-test of H0: mean = `mu`.
pub fn one_sample_t(x: &[f64], mu: f64) -> Result<TestResult> {
    let n = x.len();
    if n < 2 {
        return fail("a one-sample t-test needs at least 2 values");
    }
    let (m, s) = (mean(x), sqrt(var(x)));
    if s == 0.0 {
        return fail("all values are identical; the t statistic is undefined");
    }
    let se = s / sqrt(n as f64);
    let df = n as f64 - 1.0;
    let t = (m - mu) / se;
    let q = t_quantile(0.5 + LEVEL / 2.0, df);
    Ok(TestResult {
        test: "One-sample t-test".into(),
        statistic_name: "t".into(),
        statistic: t,
        df: Some(df),
        df2: None,
        p_value: t_two_sided(t, df),
        null_hypothesis: format!("the population mean equals {mu}"),
        estimate: Some(Estimate::new("mean", m, Some((m - q * se, m + q * se)))),
        effect_size: Some(Estimate::new("Cohen's d", (m - mu) / s, None)),
        n: vec![n],
        notes: vec!["Assumes approximately normal data, or a large sample.".into()],
        p_adjusted: None,
    })
}
// @glassbox:end one_sample_t

/// Paired t-test of H0: mean difference (x − y) = 0.
pub fn paired_t(x: &[f64], y: &[f64]) -> Result<TestResult> {
    if x.len() != y.len() {
        return fail("paired samples must have the same length");
    }
    let d: Vec<f64> = x.iter().zip(y).map(|(a, b)| a - b).collect();
    let mut r = one_sample_t(&d, 0.0)?;
    r.test = "Paired t-test".into();
    r.null_hypothesis = "the mean within-pair difference is 0".into();
    if let Some(e) = r.estimate.as_mut() {
        e.name = "mean difference".into();
    }
    if let Some(e) = r.effect_size.as_mut() {
        e.name = "Cohen's d_z".into();
    }
    r.notes = vec!["Assumes the within-pair differences are approximately normal.".into()];
    Ok(r)
}

// @glassbox:begin two_sample_t
/// Two-sample t-test of H0: mean(x) = mean(y). `equal_var = false` is Welch's
/// test (the default in R and recommended); `true` is Student's pooled test.
pub fn two_sample_t(x: &[f64], y: &[f64], equal_var: bool) -> Result<TestResult> {
    let (n1, n2) = (x.len(), y.len());
    if n1 < 2 || n2 < 2 {
        return fail("each group needs at least 2 values");
    }
    let (m1, m2, v1, v2) = (mean(x), mean(y), var(x), var(y));
    let (a, b) = (n1 as f64, n2 as f64);
    let (se, df) = if equal_var {
        let sp2 = ((a - 1.0) * v1 + (b - 1.0) * v2) / (a + b - 2.0);
        (sqrt(sp2 * (1.0 / a + 1.0 / b)), a + b - 2.0)
    } else {
        let (s1, s2) = (v1 / a, v2 / b);
        let df = (s1 + s2).powi(2) / (s1 * s1 / (a - 1.0) + s2 * s2 / (b - 1.0));
        (sqrt(s1 + s2), df)
    };
    if se == 0.0 {
        return fail("both groups have zero variance; the t statistic is undefined");
    }
    let diff = m1 - m2;
    let t = diff / se;
    let q = t_quantile(0.5 + LEVEL / 2.0, df);
    // Hedges' g: Cohen's d (pooled SD) with the small-sample correction J.
    let sp = sqrt(((a - 1.0) * v1 + (b - 1.0) * v2) / (a + b - 2.0));
    let d = diff / sp;
    let g = d * (1.0 - 3.0 / (4.0 * (a + b) - 9.0));
    let se_g = sqrt((a + b) / (a * b) + g * g / (2.0 * (a + b)));
    let z = z975();
    Ok(TestResult {
        test: if equal_var {
            "Student two-sample t-test (pooled variance)".into()
        } else {
            "Welch two-sample t-test".into()
        },
        statistic_name: "t".into(),
        statistic: t,
        df: Some(df),
        df2: None,
        p_value: t_two_sided(t, df),
        null_hypothesis: "the two population means are equal".into(),
        estimate: Some(Estimate::new(
            "difference in means",
            diff,
            Some((diff - q * se, diff + q * se)),
        )),
        effect_size: Some(Estimate::new(
            "Hedges' g",
            g,
            Some((g - z * se_g, g + z * se_g)),
        )),
        n: vec![n1, n2],
        p_adjusted: None,
        notes: vec![if equal_var {
            "Assumes normal data with equal variances; Welch's test is safer when variances differ."
                .into()
        } else {
            "Does not assume equal variances. Assumes approximately normal data or large groups."
                .into()
        }],
    })
}
// @glassbox:end two_sample_t

// ------------------------------------------------------------ rank tests

/// Exact distribution of the Mann–Whitney U for sizes m and n (no ties):
/// coefficients of the Gaussian binomial [m+n choose m]_q, as counts.
fn mann_whitney_counts(m: usize, n: usize) -> Vec<f64> {
    let max = m * n;
    let mut c = vec![0.0; max + 1];
    c[0] = 1.0;
    let mut deg = 0;
    for i in 1..=m {
        // multiply by (1 - q^(n+i))
        let s = n + i;
        let new_deg = deg + s;
        for u in (s..=new_deg.min(max)).rev() {
            c[u] -= c[u - s];
        }
        deg = new_deg.min(max);
        // divide by (1 - q^i): cumulative sum with stride i
        for u in i..=max {
            c[u] += c[u - i];
        }
    }
    c
}

/// Exact distribution of the Wilcoxon signed-rank V for n pairs (no ties, no zeros).
fn signed_rank_counts(n: usize) -> Vec<f64> {
    let max = n * (n + 1) / 2;
    let mut c = vec![0.0; max + 1];
    c[0] = 1.0;
    for k in 1..=n {
        for s in (k..=max).rev() {
            c[s] += c[s - k];
        }
    }
    c
}

/// Two-sided exact p from a discrete count distribution: 2·min(P(S ≤ s), P(S ≥ s)), capped at 1.
fn exact_two_sided(counts: &[f64], s: usize) -> f64 {
    let total: f64 = counts.iter().sum();
    let lower: f64 = counts[..=s].iter().sum::<f64>() / total;
    let upper: f64 = counts[s..].iter().sum::<f64>() / total;
    (2.0 * lower.min(upper)).min(1.0)
}

// @glassbox:begin mann_whitney
/// Mann–Whitney U (Wilcoxon rank-sum) test of H0: the two distributions are equal.
/// Exact p-value when both groups have fewer than 50 values and there are no
/// ties (as R); otherwise the normal approximation with tie and continuity
/// corrections.
pub fn mann_whitney(x: &[f64], y: &[f64]) -> Result<TestResult> {
    let (n1, n2) = (x.len(), y.len());
    if n1 == 0 || n2 == 0 {
        return fail("each group needs at least 1 value");
    }
    let all: Vec<f64> = x.iter().chain(y).copied().collect();
    let (r, ties) = ranks(&all);
    let r1: f64 = r[..n1].iter().sum();
    let (a, b) = (n1 as f64, n2 as f64);
    let u = r1 - a * (a + 1.0) / 2.0;
    let exact = n1 < 50 && n2 < 50 && ties.is_empty();
    let p = if exact {
        exact_two_sided(&mann_whitney_counts(n1, n2), u.round() as usize)
    } else {
        let n = a + b;
        let tie_term: f64 = ties.iter().map(|&t| (t * t * t - t) as f64).sum();
        let sd = sqrt(a * b / 12.0 * ((n + 1.0) - tie_term / (n * (n - 1.0))));
        if sd == 0.0 {
            1.0
        } else {
            let d = u - a * b / 2.0;
            let z = (d - 0.5 * d.signum()) / sd;
            (2.0 * normal_cdf(-z.abs())).min(1.0)
        }
    };
    let ps = u / (a * b);
    Ok(TestResult {
        test: "Mann–Whitney U test (Wilcoxon rank-sum)".into(),
        statistic_name: "U".into(),
        statistic: u,
        df: None,
        df2: None,
        p_value: p,
        null_hypothesis: "the two groups come from the same distribution".into(),
        estimate: Some(Estimate::new(
            "probability of superiority P(X > Y)",
            ps,
            None,
        )),
        effect_size: Some(Estimate::new(
            "rank-biserial correlation",
            2.0 * ps - 1.0,
            None,
        )),
        n: vec![n1, n2],
        p_adjusted: None,
        notes: vec![if exact {
            "Exact p-value (no ties, both groups under 50).".into()
        } else {
            "Normal approximation with tie and continuity corrections.".into()
        }],
    })
}
// @glassbox:end mann_whitney

// @glassbox:begin wilcoxon_signed_rank
/// Wilcoxon signed-rank test of H0: the differences are symmetric about 0.
/// `y = None` tests `x` itself against `mu`. Zero differences are dropped (as R).
pub fn wilcoxon_signed_rank(x: &[f64], y: Option<&[f64]>, mu: f64) -> Result<TestResult> {
    let d: Vec<f64> = match y {
        Some(y) if y.len() != x.len() => return fail("paired samples must have the same length"),
        Some(y) => x.iter().zip(y).map(|(a, b)| a - b - mu).collect(),
        None => x.iter().map(|a| a - mu).collect(),
    };
    let zeros = d.iter().filter(|v| **v == 0.0).count();
    let d: Vec<f64> = d.into_iter().filter(|v| *v != 0.0).collect();
    let n = d.len();
    if n == 0 {
        return fail("all differences are zero");
    }
    let abs: Vec<f64> = d.iter().map(|v| v.abs()).collect();
    let (r, ties) = ranks(&abs);
    let v: f64 = r
        .iter()
        .zip(&d)
        .filter(|(_, d)| **d > 0.0)
        .map(|(r, _)| r)
        .sum();
    let nf = n as f64;
    let total = nf * (nf + 1.0) / 2.0;
    let exact = n < 50 && ties.is_empty() && zeros == 0;
    let p = if exact {
        exact_two_sided(&signed_rank_counts(n), v.round() as usize)
    } else {
        let tie_term: f64 = ties.iter().map(|&t| (t * t * t - t) as f64).sum();
        let sd = sqrt(nf * (nf + 1.0) * (2.0 * nf + 1.0) / 24.0 - tie_term / 48.0);
        let dv = v - total / 2.0;
        let z = (dv - 0.5 * dv.signum()) / sd;
        (2.0 * normal_cdf(-z.abs())).min(1.0)
    };
    let mut notes = vec![if exact {
        "Exact p-value (no ties or zeros, fewer than 50 pairs).".to_string()
    } else {
        "Normal approximation with tie and continuity corrections.".to_string()
    }];
    if zeros > 0 {
        notes.push(format!("{zeros} zero difference(s) were dropped."));
    }
    Ok(TestResult {
        test: if y.is_some() {
            "Wilcoxon signed-rank test (paired)".into()
        } else {
            "Wilcoxon signed-rank test (one sample)".into()
        },
        statistic_name: "V".into(),
        statistic: v,
        df: None,
        df2: None,
        p_value: p,
        null_hypothesis: if y.is_some() {
            "the paired differences are symmetric about 0".into()
        } else {
            format!("the values are symmetric about {mu}")
        },
        estimate: None,
        effect_size: Some(Estimate::new(
            "matched-pairs rank-biserial correlation",
            (2.0 * v - total) / total,
            None,
        )),
        n: vec![n],
        notes,
        p_adjusted: None,
    })
}
// @glassbox:end wilcoxon_signed_rank

// ------------------------------------------------------------- k groups

// @glassbox:begin anova
/// One-way analysis of variance, H0: all group means are equal.
pub fn one_way_anova(groups: &[Vec<f64>]) -> Result<TestResult> {
    let k = groups.len();
    if k < 2 || groups.iter().any(|g| g.is_empty()) {
        return fail("ANOVA needs at least 2 non-empty groups");
    }
    let n: usize = groups.iter().map(Vec::len).sum();
    if n <= k {
        return fail("ANOVA needs more observations than groups");
    }
    let grand = groups.iter().flatten().sum::<f64>() / n as f64;
    let ssb: f64 = groups
        .iter()
        .map(|g| g.len() as f64 * (mean(g) - grand).powi(2))
        .sum();
    let ssw: f64 = groups
        .iter()
        .map(|g| {
            let m = mean(g);
            g.iter().map(|v| (v - m).powi(2)).sum::<f64>()
        })
        .sum();
    let (df1, df2) = ((k - 1) as f64, (n - k) as f64);
    if ssw == 0.0 {
        return fail("no variation within groups; F is undefined");
    }
    let f = (ssb / df1) / (ssw / df2);
    Ok(TestResult {
        test: "One-way ANOVA".into(),
        statistic_name: "F".into(),
        statistic: f,
        df: Some(df1),
        df2: Some(df2),
        p_value: f_sf(f, df1, df2),
        null_hypothesis: "all group means are equal".into(),
        estimate: None,
        effect_size: Some(Estimate::new("eta squared", ssb / (ssb + ssw), None)),
        n: groups.iter().map(Vec::len).collect(),
        notes: vec!["Assumes normal data with equal variances; Welch's ANOVA does not need equal variances.".into()],
        p_adjusted: None,
    })
}
// @glassbox:end anova

/// Welch's one-way ANOVA (unequal variances), H0: all group means are equal.
pub fn welch_anova(groups: &[Vec<f64>]) -> Result<TestResult> {
    let k = groups.len();
    if k < 2 || groups.iter().any(|g| g.len() < 2) {
        return fail("Welch's ANOVA needs at least 2 groups of at least 2 values");
    }
    let w: Vec<f64> = groups.iter().map(|g| g.len() as f64 / var(g)).collect();
    if w.iter().any(|v| !v.is_finite()) {
        return fail("a group has zero variance; Welch's ANOVA is undefined");
    }
    let sw: f64 = w.iter().sum();
    let mw = groups.iter().zip(&w).map(|(g, w)| w * mean(g)).sum::<f64>() / sw;
    let kf = k as f64;
    let a = groups
        .iter()
        .zip(&w)
        .map(|(g, w)| w * (mean(g) - mw).powi(2))
        .sum::<f64>()
        / (kf - 1.0);
    let tmp = groups
        .iter()
        .zip(&w)
        .map(|(g, w)| (1.0 - w / sw).powi(2) / (g.len() as f64 - 1.0))
        .sum::<f64>();
    let b = 1.0 + 2.0 * (kf - 2.0) / (kf * kf - 1.0) * tmp;
    let f = a / b;
    let (df1, df2) = (kf - 1.0, (kf * kf - 1.0) / (3.0 * tmp));
    Ok(TestResult {
        test: "Welch's one-way ANOVA".into(),
        statistic_name: "F".into(),
        statistic: f,
        df: Some(df1),
        df2: Some(df2),
        p_value: f_sf(f, df1, df2),
        null_hypothesis: "all group means are equal".into(),
        estimate: None,
        effect_size: None,
        n: groups.iter().map(Vec::len).collect(),
        notes: vec!["Does not assume equal variances.".into()],
        p_adjusted: None,
    })
}

// @glassbox:begin kruskal_wallis
/// Kruskal–Wallis rank test, H0: all groups come from the same distribution.
pub fn kruskal_wallis(groups: &[Vec<f64>]) -> Result<TestResult> {
    let k = groups.len();
    if k < 2 || groups.iter().any(|g| g.is_empty()) {
        return fail("Kruskal–Wallis needs at least 2 non-empty groups");
    }
    let all: Vec<f64> = groups.iter().flatten().copied().collect();
    let n = all.len() as f64;
    let (r, ties) = ranks(&all);
    let mut h = 0.0;
    let mut at = 0;
    for g in groups {
        let rs: f64 = r[at..at + g.len()].iter().sum();
        h += rs * rs / g.len() as f64;
        at += g.len();
    }
    h = 12.0 / (n * (n + 1.0)) * h - 3.0 * (n + 1.0);
    let c = 1.0 - ties.iter().map(|&t| (t * t * t - t) as f64).sum::<f64>() / (n * n * n - n);
    if c == 0.0 {
        return fail("all values are identical");
    }
    h /= c;
    let df = (k - 1) as f64;
    Ok(TestResult {
        test: "Kruskal–Wallis rank-sum test".into(),
        statistic_name: "H".into(),
        statistic: h,
        df: Some(df),
        df2: None,
        p_value: chi2_sf(h, df),
        null_hypothesis: "all groups come from the same distribution".into(),
        estimate: None,
        effect_size: Some(Estimate::new("epsilon squared", h / (n - 1.0), None)),
        n: groups.iter().map(Vec::len).collect(),
        notes: vec!["Chi-square approximation with tie correction.".into()],
        p_adjusted: None,
    })
}
// @glassbox:end kruskal_wallis

/// Brown–Forsythe (median-centred Levene) test, H0: all group variances are equal.
pub fn levene(groups: &[Vec<f64>]) -> Result<TestResult> {
    let dev: Vec<Vec<f64>> = groups
        .iter()
        .map(|g| {
            let mut s = g.clone();
            s.sort_by(|a, b| a.total_cmp(b));
            let med = rustclinica_data::stats::quantile_sorted(&s, 0.5).unwrap_or(0.0);
            g.iter().map(|v| (v - med).abs()).collect()
        })
        .collect();
    let mut r = one_way_anova(&dev)?;
    r.test = "Levene's test (Brown–Forsythe, median-centred)".into();
    r.null_hypothesis = "all group variances are equal".into();
    r.effect_size = None;
    r.notes = vec!["Robust to non-normal data.".into()];
    Ok(r)
}

// ----------------------------------------------------- categorical data

/// Expected counts under independence for an r×c table.
fn expected(table: &[Vec<f64>]) -> (Vec<Vec<f64>>, f64) {
    let total: f64 = table.iter().flatten().sum();
    let rows: Vec<f64> = table.iter().map(|r| r.iter().sum()).collect();
    let cols: Vec<f64> = (0..table[0].len())
        .map(|j| table.iter().map(|r| r[j]).sum())
        .collect();
    (
        rows.iter()
            .map(|ri| cols.iter().map(|cj| ri * cj / total).collect())
            .collect(),
        total,
    )
}

// @glassbox:begin chi_square
/// Pearson's chi-square test of independence for an r×c table of counts.
/// For a 2×2 table Yates' continuity correction is applied when `yates` is set
/// (R's default). Cramér's V uses the uncorrected statistic.
pub fn chi_square_independence(table: &[Vec<f64>], yates: bool) -> Result<TestResult> {
    let r = table.len();
    if r < 2 || table[0].len() < 2 || table.iter().any(|row| row.len() != table[0].len()) {
        return fail("a contingency table needs at least 2 rows and 2 columns");
    }
    let c = table[0].len();
    let (e, total) = expected(table);
    if e.iter().flatten().any(|v| *v == 0.0) {
        return fail("a row or column of the table is empty");
    }
    let correct = yates && r == 2 && c == 2;
    let mut chi2 = 0.0;
    let mut raw = 0.0;
    for i in 0..r {
        for j in 0..c {
            let d = (table[i][j] - e[i][j]).abs();
            raw += d * d / e[i][j];
            let d = if correct { (d - 0.5).max(0.0) } else { d };
            chi2 += d * d / e[i][j];
        }
    }
    let df = ((r - 1) * (c - 1)) as f64;
    let small = e.iter().flatten().filter(|v| **v < 5.0).count();
    let min_e = e.iter().flatten().copied().fold(f64::INFINITY, f64::min);
    let mut notes = Vec::new();
    if correct {
        notes.push("Yates' continuity correction applied (2×2 table).".into());
    }
    if small > 0 {
        notes.push(format!(
            "{small} of {} cells have an expected count below 5 (smallest {min_e:.2}); the chi-square approximation may be poor{}.",
            r * c,
            if r == 2 && c == 2 { ": prefer Fisher's exact test" } else { "" }
        ));
    }
    let k = r.min(c) as f64 - 1.0;
    Ok(TestResult {
        test: "Pearson's chi-square test of independence".into(),
        statistic_name: "χ²".into(),
        statistic: chi2,
        df: Some(df),
        df2: None,
        p_value: chi2_sf(chi2, df),
        null_hypothesis: "the two variables are independent".into(),
        estimate: None,
        effect_size: Some(Estimate::new("Cramér's V", sqrt(raw / (total * k)), None)),
        n: vec![total as usize],
        notes,
        p_adjusted: None,
    })
}
// @glassbox:end chi_square

/// Chi-square goodness-of-fit test of observed counts against expected proportions.
pub fn chi_square_gof(observed: &[f64], proportions: &[f64]) -> Result<TestResult> {
    if observed.len() < 2 || observed.len() != proportions.len() {
        return fail("give at least 2 categories, with one proportion per category");
    }
    let ps: f64 = proportions.iter().sum();
    if (ps - 1.0).abs() > 1e-6 || proportions.iter().any(|p| *p <= 0.0) {
        return fail("expected proportions must be positive and sum to 1");
    }
    let n: f64 = observed.iter().sum();
    let chi2: f64 = observed
        .iter()
        .zip(proportions)
        .map(|(o, p)| (o - n * p).powi(2) / (n * p))
        .sum();
    let df = (observed.len() - 1) as f64;
    let mut notes = Vec::new();
    if proportions.iter().any(|p| n * p < 5.0) {
        notes.push("Some expected counts are below 5; the approximation may be poor.".into());
    }
    Ok(TestResult {
        test: "Chi-square goodness-of-fit test".into(),
        statistic_name: "χ²".into(),
        statistic: chi2,
        df: Some(df),
        df2: None,
        p_value: chi2_sf(chi2, df),
        null_hypothesis: "the counts follow the expected proportions".into(),
        estimate: None,
        effect_size: None,
        n: vec![n as usize],
        notes,
        p_adjusted: None,
    })
}

fn ln_choose(n: f64, k: f64) -> f64 {
    ln_gamma(n + 1.0) - ln_gamma(k + 1.0) - ln_gamma(n - k + 1.0)
}

/// Odds ratio with Woolf's 95% interval; adds 0.5 to every cell when one is zero (Haldane–Anscombe).
pub fn odds_ratio(a: f64, b: f64, c: f64, d: f64) -> Estimate {
    let (a, b, c, d) = if a * b * c * d == 0.0 {
        (a + 0.5, b + 0.5, c + 0.5, d + 0.5)
    } else {
        (a, b, c, d)
    };
    let or = (a * d) / (b * c);
    let se = sqrt(1.0 / a + 1.0 / b + 1.0 / c + 1.0 / d);
    let z = z975();
    Estimate::new(
        "odds ratio",
        or,
        Some((exp(ln(or) - z * se), exp(ln(or) + z * se))),
    )
}

// @glassbox:begin fisher_exact
/// Fisher's exact test for a 2×2 table [[a, b], [c, d]] (two-sided, R's rule).
pub fn fisher_exact(a: u64, b: u64, c: u64, d: u64) -> Result<TestResult> {
    let (r1, c1, n) = (a + b, a + c, a + b + c + d);
    if n == 0 {
        return fail("the table is empty");
    }
    let lo = c1.saturating_sub(n - r1);
    let hi = r1.min(c1);
    let ln_p = |x: u64| {
        ln_choose(r1 as f64, x as f64) + ln_choose((n - r1) as f64, (c1 - x) as f64)
            - ln_choose(n as f64, c1 as f64)
    };
    let p_obs = ln_p(a);
    let mut p = 0.0;
    for x in lo..=hi {
        let lp = ln_p(x);
        if lp <= p_obs + ln(1.0 + 1e-7) {
            p += exp(lp);
        }
    }
    Ok(TestResult {
        test: "Fisher's exact test".into(),
        statistic_name: "a".into(),
        statistic: a as f64,
        df: None,
        df2: None,
        p_value: p.min(1.0),
        null_hypothesis: "the two variables are independent".into(),
        estimate: Some(odds_ratio(a as f64, b as f64, c as f64, d as f64)),
        effect_size: None,
        n: vec![n as usize],
        notes: vec![
            "Exact conditional test; the odds ratio is the sample estimate with Woolf's interval."
                .into(),
        ],
        p_adjusted: None,
    })
}
// @glassbox:end fisher_exact

// @glassbox:begin binomial
/// Exact binomial test of H0: P(success) = `p0`, with the Clopper–Pearson interval.
pub fn binomial_test(successes: u64, n: u64, p0: f64) -> Result<TestResult> {
    if n == 0 || successes > n || !(0.0..=1.0).contains(&p0) {
        return fail("need 0 ≤ successes ≤ n, n > 0 and 0 ≤ p0 ≤ 1");
    }
    let lp =
        |k: u64| ln_choose(n as f64, k as f64) + k as f64 * ln(p0) + (n - k) as f64 * ln(1.0 - p0);
    let p = if p0 == 0.0 || p0 == 1.0 {
        let expected = if p0 == 0.0 { 0 } else { n };
        if successes == expected {
            1.0
        } else {
            0.0
        }
    } else {
        let obs = lp(successes);
        (0..=n)
            .map(lp)
            .filter(|l| *l <= obs + ln(1.0 + 1e-7))
            .map(exp)
            .sum::<f64>()
            .min(1.0)
    };
    let est = successes as f64 / n as f64;
    Ok(TestResult {
        test: "Exact binomial test".into(),
        statistic_name: "successes".into(),
        statistic: successes as f64,
        df: None,
        df2: None,
        p_value: p,
        null_hypothesis: format!("the probability of success is {p0}"),
        estimate: Some(Estimate::new(
            "proportion",
            est,
            Some(clopper_pearson(successes, n)),
        )),
        effect_size: None,
        n: vec![n as usize],
        notes: vec!["Exact test; Clopper–Pearson (exact) interval.".into()],
        p_adjusted: None,
    })
}

/// Clopper–Pearson exact 95% interval for a proportion.
pub fn clopper_pearson(k: u64, n: u64) -> (f64, f64) {
    let alpha = 1.0 - LEVEL;
    let beta_q = |p: f64, a: f64, b: f64| {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if inc_beta(a, b, mid) < p {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };
    let (k, n) = (k as f64, n as f64);
    let lower = if k == 0.0 {
        0.0
    } else {
        beta_q(alpha / 2.0, k, n - k + 1.0)
    };
    let upper = if k == n {
        1.0
    } else {
        beta_q(1.0 - alpha / 2.0, k + 1.0, n - k)
    };
    (lower, upper)
}
// @glassbox:end binomial

// @glassbox:begin mcnemar
/// McNemar's test for paired binary outcomes, from the discordant counts
/// `b` (yes → no) and `c` (no → yes). Exact binomial when b + c < 25,
/// otherwise chi-square with continuity correction (R's default).
pub fn mcnemar(b: u64, c: u64) -> Result<TestResult> {
    let m = b + c;
    if m == 0 {
        return fail("there are no discordant pairs");
    }
    let (stat_name, stat, df, p, note) = if m < 25 {
        let r = binomial_test(b, m, 0.5)?;
        (
            "b".to_string(),
            b as f64,
            None,
            r.p_value,
            "Exact binomial version (fewer than 25 discordant pairs).",
        )
    } else {
        let d = (b as f64 - c as f64).abs() - 1.0;
        let chi2 = d.max(0.0).powi(2) / m as f64;
        (
            "χ²".to_string(),
            chi2,
            Some(1.0),
            chi2_sf(chi2, 1.0),
            "Chi-square with continuity correction.",
        )
    };
    let or = if c == 0 {
        f64::INFINITY
    } else {
        b as f64 / c as f64
    };
    Ok(TestResult {
        test: "McNemar's test".into(),
        statistic_name: stat_name,
        statistic: stat,
        df,
        df2: None,
        p_value: p,
        null_hypothesis: "the paired proportions are equal".into(),
        estimate: Some(Estimate::new("paired odds ratio b/c", or, None)),
        effect_size: None,
        n: vec![m as usize],
        notes: vec![note.into()],
        p_adjusted: None,
    })
}
// @glassbox:end mcnemar

// ------------------------------------------------------------ correlation

fn pearson_r(x: &[f64], y: &[f64]) -> f64 {
    let (mx, my) = (mean(x), mean(y));
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx) * (a - mx);
        syy += (b - my) * (b - my);
    }
    sxy / sqrt(sxx * syy)
}

fn check_pairs(x: &[f64], y: &[f64], min: usize) -> Result<()> {
    if x.len() != y.len() {
        return fail("the two variables must have the same length");
    }
    if x.len() < min {
        return fail(format!("correlation needs at least {min} complete pairs"));
    }
    Ok(())
}

// @glassbox:begin correlation
/// Pearson's product-moment correlation with a t test and Fisher-z 95% interval.
pub fn pearson(x: &[f64], y: &[f64]) -> Result<TestResult> {
    check_pairs(x, y, 3)?;
    let r = pearson_r(x, y);
    if !r.is_finite() {
        return fail("a variable is constant; the correlation is undefined");
    }
    let n = x.len() as f64;
    let df = n - 2.0;
    let t = r * sqrt(df / (1.0 - r * r).max(f64::MIN_POSITIVE));
    let ci = if n > 3.0 {
        let z = libm::atanh(r.clamp(-0.999_999_999_999, 0.999_999_999_999));
        let se = 1.0 / sqrt(n - 3.0);
        Some((libm::tanh(z - z975() * se), libm::tanh(z + z975() * se)))
    } else {
        None
    };
    Ok(TestResult {
        test: "Pearson correlation".into(),
        statistic_name: "t".into(),
        statistic: t,
        df: Some(df),
        df2: None,
        p_value: if r.abs() >= 1.0 {
            0.0
        } else {
            t_two_sided(t, df)
        },
        null_hypothesis: "the correlation is 0".into(),
        estimate: Some(Estimate::new("r", r, ci)),
        effect_size: None,
        n: vec![x.len()],
        notes: vec![
            "Measures linear association; assumes approximately bivariate normal data.".into(),
        ],
        p_adjusted: None,
    })
}

/// Spearman's rank correlation, with the t approximation for the p-value.
pub fn spearman(x: &[f64], y: &[f64]) -> Result<TestResult> {
    check_pairs(x, y, 3)?;
    let (rx, _) = ranks(x);
    let (ry, _) = ranks(y);
    let mut res = pearson(&rx, &ry)?;
    let rho = res.estimate.as_ref().map(|e| e.value).unwrap_or(0.0);
    res.test = "Spearman rank correlation".into();
    res.estimate = Some(Estimate::new("ρ", rho, None));
    res.notes = vec!["Measures monotonic association; t approximation for the p-value.".into()];
    Ok(res)
}

/// Kendall's τ-b with the normal approximation (tie-corrected variance).
pub fn kendall(x: &[f64], y: &[f64]) -> Result<TestResult> {
    check_pairs(x, y, 3)?;
    let n = x.len();
    let mut s = 0.0;
    for i in 0..n {
        for j in i + 1..n {
            let a = (x[i] - x[j]).signum() * if x[i] == x[j] { 0.0 } else { 1.0 };
            let b = (y[i] - y[j]).signum() * if y[i] == y[j] { 0.0 } else { 1.0 };
            s += a * b;
        }
    }
    let tie_sums = |v: &[f64]| {
        let (_, t) = ranks(v);
        let t: Vec<f64> = t.into_iter().map(|c| c as f64).collect();
        (
            t.iter().map(|c| c * (c - 1.0) / 2.0).sum::<f64>(),
            t.iter().map(|c| c * (c - 1.0) * (c - 2.0)).sum::<f64>(),
            t.iter()
                .map(|c| c * (c - 1.0) * (2.0 * c + 5.0))
                .sum::<f64>(),
        )
    };
    let (xt, x0, x1) = tie_sums(x);
    let (yt, y0, y1) = tie_sums(y);
    let nf = n as f64;
    let n0 = nf * (nf - 1.0) / 2.0;
    let denom = sqrt((n0 - xt) * (n0 - yt));
    if denom == 0.0 {
        return fail("a variable is constant; the correlation is undefined");
    }
    let tau = s / denom;
    let m = nf * (nf - 1.0);
    let v = (m * (2.0 * nf + 5.0) - x1 - y1) / 18.0
        + 2.0 * xt * yt / m
        + x0 * y0 / (9.0 * m * (nf - 2.0));
    let z = s / sqrt(v);
    Ok(TestResult {
        test: "Kendall rank correlation (τ-b)".into(),
        statistic_name: "z".into(),
        statistic: z,
        df: None,
        df2: None,
        p_value: (2.0 * normal_cdf(-z.abs())).min(1.0),
        null_hypothesis: "the correlation is 0".into(),
        estimate: Some(Estimate::new("τ-b", tau, None)),
        effect_size: None,
        n: vec![n],
        notes: vec!["Normal approximation with tie-corrected variance.".into()],
        p_adjusted: None,
    })
}
// @glassbox:end correlation

// ---------------------------------------------------------------- normality

fn poly(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, v| acc * x + v)
}

// @glassbox:begin shapiro_wilk
/// Shapiro–Wilk test of normality (Royston's 1995 algorithm AS R94, 3 ≤ n ≤ 5000).
pub fn shapiro_wilk(x: &[f64]) -> Result<TestResult> {
    let n = x.len();
    if !(3..=5000).contains(&n) {
        return fail("Shapiro–Wilk needs between 3 and 5000 values");
    }
    let mut s = x.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let range = s[n - 1] - s[0];
    if range == 0.0 {
        return fail("all values are identical");
    }
    let nn2 = n / 2;
    let an = n as f64;
    let mut a = vec![0.0; nn2 + 1]; // 1-based
    if n == 3 {
        a[1] = std::f64::consts::FRAC_1_SQRT_2;
    } else {
        let an25 = an + 0.25;
        let mut summ2 = 0.0;
        for (i, ai) in a.iter_mut().enumerate().skip(1) {
            *ai = normal_quantile((i as f64 - 0.375) / an25);
            summ2 += *ai * *ai;
        }
        summ2 *= 2.0;
        let ssumm2 = sqrt(summ2);
        let rsn = 1.0 / sqrt(an);
        let c1 = [0.0, 0.221157, -0.147981, -2.07119, 4.434685, -2.706056];
        let c2 = [0.0, 0.042981, -0.293762, -1.752461, 5.682633, -3.582633];
        let a1 = poly(&c1, rsn) - a[1] / ssumm2;
        let (i1, fac) = if n > 5 {
            let a2 = -a[2] / ssumm2 + poly(&c2, rsn);
            let fac = sqrt(
                (summ2 - 2.0 * a[1] * a[1] - 2.0 * a[2] * a[2])
                    / (1.0 - 2.0 * a1 * a1 - 2.0 * a2 * a2),
            );
            a[2] = a2;
            (3, fac)
        } else {
            let fac = sqrt((summ2 - 2.0 * a[1] * a[1]) / (1.0 - 2.0 * a1 * a1));
            (2, fac)
        };
        a[1] = a1;
        for ai in a.iter_mut().skip(i1) {
            *ai = -*ai / fac;
        }
    }
    let m = mean(&s);
    let ssq: f64 = s.iter().map(|v| (v - m).powi(2)).sum();
    let num: f64 = (1..=nn2).map(|i| a[i].abs() * (s[n - i] - s[i - 1])).sum();
    let w = (num * num / ssq).min(1.0);
    let p = if n == 3 {
        let pi6 = 6.0 / std::f64::consts::PI;
        let stqr = std::f64::consts::PI / 3.0;
        (pi6 * (libm::asin(sqrt(w)) - stqr)).max(0.0)
    } else {
        let w1 = ln(1.0 - w);
        let (y, mu, sigma) = if n <= 11 {
            let gamma = poly(&[-2.273, 0.459], an);
            if w1 >= gamma {
                return Ok(sw_result(w, 1e-99, n));
            }
            (
                -ln(gamma - w1),
                poly(&[0.544, -0.39978, 0.025054, -6.714e-4], an),
                exp(poly(&[1.3822, -0.77857, 0.062767, -0.0020322], an)),
            )
        } else {
            let xx = ln(an);
            (
                w1,
                poly(&[-1.5861, -0.31082, -0.083751, 0.0038915], xx),
                exp(poly(&[-0.4803, -0.082676, 0.0030302], xx)),
            )
        };
        normal_cdf(-(y - mu) / sigma)
    };
    Ok(sw_result(w, p, n))
}
// @glassbox:end shapiro_wilk

fn sw_result(w: f64, p: f64, n: usize) -> TestResult {
    TestResult {
        test: "Shapiro–Wilk normality test".into(),
        statistic_name: "W".into(),
        statistic: w,
        df: None,
        df2: None,
        p_value: p,
        null_hypothesis: "the data come from a normal distribution".into(),
        estimate: None,
        effect_size: None,
        n: vec![n],
        p_adjusted: None,
        notes: vec![
            "A small p-value suggests non-normality. In large samples trivial departures are significant; look at the distribution too.".into(),
        ],
    }
}

// ------------------------------------------------- 2×2 effect measures

/// Risk difference, risk ratio and odds ratio for exposed [a events, b non-events]
/// versus unexposed [c events, d non-events], with 95% intervals (Wald for the
/// difference, log-scale for the ratios).
pub fn two_by_two_measures(a: f64, b: f64, c: f64, d: f64) -> Vec<Estimate> {
    let z = z975();
    let (n1, n0) = (a + b, c + d);
    let mut out = Vec::new();
    if n1 > 0.0 && n0 > 0.0 {
        let (p1, p0) = (a / n1, c / n0);
        let rd = p1 - p0;
        let se = sqrt(p1 * (1.0 - p1) / n1 + p0 * (1.0 - p0) / n0);
        out.push(Estimate::new(
            "risk difference",
            rd,
            Some((rd - z * se, rd + z * se)),
        ));
        if a > 0.0 && c > 0.0 {
            let rr = p1 / p0;
            let se = sqrt(1.0 / a - 1.0 / n1 + 1.0 / c - 1.0 / n0);
            out.push(Estimate::new(
                "risk ratio",
                rr,
                Some((exp(ln(rr) - z * se), exp(ln(rr) + z * se))),
            ));
        }
    }
    out.push(odds_ratio(a, b, c, d));
    out
}

// ------------------------------------------------- multiple comparisons

/// Methods for adjusting p-values for multiple comparisons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Adjustment {
    None,
    Bonferroni,
    Holm,
    Hochberg,
    /// Benjamini–Hochberg false discovery rate.
    BenjaminiHochberg,
    /// Benjamini–Yekutieli false discovery rate (any dependence).
    BenjaminiYekutieli,
}

impl Adjustment {
    /// Human-readable name, as used in methods sections.
    pub fn label(self) -> &'static str {
        match self {
            Adjustment::None => "no",
            Adjustment::Bonferroni => "Bonferroni",
            Adjustment::Holm => "Holm",
            Adjustment::Hochberg => "Hochberg",
            Adjustment::BenjaminiHochberg => "Benjamini–Hochberg (false discovery rate)",
            Adjustment::BenjaminiYekutieli => "Benjamini–Yekutieli (false discovery rate)",
        }
    }
}

// @glassbox:begin adjust
/// Adjusted p-values, in the input order (as R's `p.adjust`).
pub fn adjust_p(p: &[f64], method: Adjustment) -> Vec<f64> {
    let m = p.len();
    if m == 0 {
        return vec![];
    }
    let mf = m as f64;
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let mut out = vec![0.0; m];
    match method {
        Adjustment::None => out.copy_from_slice(p),
        Adjustment::Bonferroni => {
            for i in 0..m {
                out[i] = (p[i] * mf).min(1.0);
            }
        }
        Adjustment::Holm => {
            let mut running: f64 = 0.0;
            for (rank, &i) in order.iter().enumerate() {
                running = running.max((mf - rank as f64) * p[i]);
                out[i] = running.min(1.0);
            }
        }
        Adjustment::Hochberg => {
            let mut running: f64 = 1.0;
            for (rank, &i) in order.iter().enumerate().rev() {
                running = running.min((mf - rank as f64) * p[i]);
                out[i] = running.min(1.0);
            }
        }
        Adjustment::BenjaminiHochberg | Adjustment::BenjaminiYekutieli => {
            let q = if method == Adjustment::BenjaminiYekutieli {
                (1..=m).map(|i| 1.0 / i as f64).sum::<f64>()
            } else {
                1.0
            };
            let mut running: f64 = 1.0;
            for (rank, &i) in order.iter().enumerate().rev() {
                running = running.min(q * mf / (rank as f64 + 1.0) * p[i]);
                out[i] = running.min(1.0);
            }
        }
    }
    out
}
// @glassbox:end adjust

/// Wilson 95% interval for a proportion.
pub fn wilson(k: f64, n: f64) -> (f64, f64) {
    if n == 0.0 {
        return (0.0, 1.0);
    }
    let z = z975();
    let p = k / n;
    let denom = 1.0 + z * z / n;
    let centre = (p + z * z / (2.0 * n)) / denom;
    let half = z * sqrt(p * (1.0 - p) / n + z * z / (4.0 * n * n)) / denom;
    ((centre - half).max(0.0), (centre + half).min(1.0))
}

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("tests.rs");

#[cfg(test)]
mod reference {
    //! Reference values computed with SciPy 1.18 and statsmodels (see the
    //! comments); tolerances reflect the algorithms, not rounding luck.
    use super::*;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b}");
    }

    const X: [f64; 12] = [5.1, 4.9, 6.2, 5.8, 6.0, 5.5, 5.3, 6.8, 4.7, 5.9, 6.1, 5.6];
    const Y: [f64; 10] = [6.3, 5.9, 7.1, 6.6, 7.0, 6.4, 5.8, 7.4, 6.9, 6.1];

    #[test]
    fn t_tests() {
        let w = two_sample_t(&X, &Y, false).unwrap();
        close(w.statistic, WELCH_T, 1e-10);
        close(w.df.unwrap(), WELCH_DF, 1e-9);
        close(w.p_value, WELCH_P, 1e-10);
        let s = two_sample_t(&X, &Y, true).unwrap();
        close(s.statistic, STUDENT_T, 1e-10);
        close(s.p_value, STUDENT_P, 1e-10);
        let o = one_sample_t(&X, 5.0).unwrap();
        close(o.statistic, ONE_T, 1e-10);
        close(o.p_value, ONE_P, 1e-10);
        let p = paired_t(&X[..10], &Y).unwrap();
        close(p.statistic, PAIRED_T, 1e-10);
        close(p.p_value, PAIRED_P, 1e-10);
    }

    #[test]
    fn rank_tests() {
        let m = mann_whitney(&X, &Y).unwrap();
        close(m.statistic, MW_U, 1e-12);
        close(m.p_value, MW_P_XY, 1e-10);
        let a = [1.1, 2.3, 3.5, 4.2, 5.9];
        let b = [2.0, 6.1, 7.3, 8.8, 9.4, 10.2];
        let m = mann_whitney(&a, &b).unwrap();
        close(m.statistic, MW_U_EXACT, 1e-12);
        close(m.p_value, MW_P_EXACT, 1e-12);
        let tied = [1.0, 2.0, 2.0, 3.0, 4.0, 4.0, 5.0];
        let tied2 = [2.0, 3.0, 4.0, 4.0, 6.0, 7.0];
        let m = mann_whitney(&tied, &tied2).unwrap();
        close(m.p_value, MW_P_ASYMP, 1e-10);
        let p1 = [12.0, 15.0, 9.0, 20.0, 17.0, 11.0, 14.0, 22.0, 18.0, 13.0];
        let p2 = [10.0, 16.0, 4.0, 13.0, 11.0, 8.0, 18.0, 11.0, 9.0, 1.0];
        let w = wilcoxon_signed_rank(&p1, Some(&p2), 0.0).unwrap();
        // SciPy reports min(V+, V−); RustClinica reports V+ as R does.
        close(w.statistic.min(55.0 - w.statistic), WSR_V, 1e-12);
        close(w.p_value, WSR_P, 1e-12);
        let q1 = [3.0, 5.0, 5.0, 8.0, 9.0, 2.0, 7.0, 6.0, 4.0, 10.0, 12.0, 3.0];
        let q2 = [1.0, 2.0, 4.0, 5.0, 9.0, 4.0, 3.0, 3.0, 6.0, 6.0, 7.0, 1.0];
        let w = wilcoxon_signed_rank(&q1, Some(&q2), 0.0).unwrap();
        close(w.p_value, WSR_P_ASYMP, 1e-10);
        let _ = WSR_V_ASYMP;
        let k = kruskal_wallis(&[X.to_vec(), Y.to_vec(), tied.to_vec()]).unwrap();
        close(k.statistic, KW_H, 1e-10);
        close(k.p_value, KW_P, 1e-10);
    }

    #[test]
    fn anova_family() {
        let g = [X.to_vec(), Y.to_vec(), vec![5.0, 5.5, 6.5, 6.0, 5.2, 6.1]];
        let a = one_way_anova(&g).unwrap();
        close(a.statistic, ANOVA_F, 1e-10);
        close(a.p_value, ANOVA_P, 1e-10);
        let w = welch_anova(&g).unwrap();
        close(w.statistic, WELCH_F, 1e-9);
        close(w.df2.unwrap(), WELCH_DF2, 1e-8);
        close(w.p_value, WELCH_ANOVA_P, 1e-9);
        let l = levene(&g).unwrap();
        close(l.statistic, LEVENE_F, 1e-10);
        close(l.p_value, LEVENE_P, 1e-10);
    }

    #[test]
    fn categorical() {
        let t = vec![vec![12.0, 5.0], vec![7.0, 15.0]];
        let c = chi_square_independence(&t, true).unwrap();
        close(c.statistic, CHI_YATES, 1e-10);
        close(c.p_value, CHI_YATES_P, 1e-10);
        let c = chi_square_independence(&t, false).unwrap();
        close(c.statistic, CHI_RAW, 1e-10);
        let t3 = vec![vec![10.0, 20.0, 30.0], vec![25.0, 15.0, 12.0]];
        let c = chi_square_independence(&t3, true).unwrap();
        close(c.statistic, CHI_23, 1e-10);
        close(c.p_value, CHI_23_P, 1e-10);
        let f = fisher_exact(12, 5, 7, 15).unwrap();
        close(f.p_value, FISHER_P, 1e-10);
        let f = fisher_exact(3, 1, 1, 3).unwrap();
        close(f.p_value, FISHER_SMALL_P, 1e-10);
        let b = binomial_test(7, 20, 0.5).unwrap();
        close(b.p_value, BINOM_P, 1e-10);
        let (lo, hi) = b.estimate.unwrap().ci.unwrap();
        close(lo, CP_LO, 1e-8);
        close(hi, CP_HI, 1e-8);
        close(mcnemar(5, 15).unwrap().p_value, MCNEMAR_EXACT_P, 1e-10);
        close(mcnemar(10, 25).unwrap().statistic, MCNEMAR_CHI2, 1e-12);
        let g = chi_square_gof(&[18.0, 22.0, 30.0], &[0.25, 0.25, 0.5]).unwrap();
        close(g.p_value, GOF_P, 1e-10);
    }

    #[test]
    fn correlations() {
        let x = &X[..10];
        let p = pearson(x, &Y).unwrap();
        close(p.estimate.as_ref().unwrap().value, PEARSON_R, 1e-12);
        close(p.p_value, PEARSON_P, 1e-10);
        let s = spearman(x, &Y).unwrap();
        close(s.estimate.as_ref().unwrap().value, SPEARMAN_R, 1e-12);
        close(s.p_value, SPEARMAN_P, 1e-10);
        let xt = [1.0, 2.0, 2.0, 3.0, 4.0, 5.0, 5.0, 6.0];
        let yt = [2.0, 1.0, 3.0, 3.0, 5.0, 4.0, 6.0, 6.0];
        let k = kendall(&xt, &yt).unwrap();
        close(k.estimate.as_ref().unwrap().value, KENDALL_TAU, 1e-12);
        close(k.p_value, KENDALL_P, 1e-10);
    }

    #[test]
    fn normality() {
        let sw = shapiro_wilk(&X).unwrap();
        close(sw.statistic, SW_W, 1e-6);
        close(sw.p_value, SW_P, 1e-4);
        let skewed = [
            1.0, 1.1, 1.2, 1.3, 1.5, 1.8, 2.4, 3.5, 5.9, 9.8, 15.0, 30.0, 2.0, 1.4, 1.1,
        ];
        let sw = shapiro_wilk(&skewed).unwrap();
        close(sw.statistic, SW_W2, 1e-6);
        close(sw.p_value, SW_P2, 1e-5);
        let sw = shapiro_wilk(&[1.0, 2.0, 4.0]).unwrap();
        close(sw.statistic, SW_W3, 1e-10);
        close(sw.p_value, SW_P3, 1e-8);
        let expo: Vec<f64> = (0..1000)
            .map(|i| -ln(1.0 - (i as f64 + 0.5) / 1000.0))
            .collect();
        let sw = shapiro_wilk(&expo).unwrap();
        close(sw.statistic, SW_W4, 1e-6);
        assert!(sw.p_value > 0.0, "tiny p-values must not underflow to 0");
        assert!(
            (sw.p_value / SW_P4 - 1.0).abs() < 1e-3,
            "{} vs {}",
            sw.p_value,
            SW_P4
        );
    }

    #[test]
    fn multiplicity() {
        let p = [0.01, 0.04, 0.03, 0.005, 0.2];
        let check = |m: Adjustment, want: [f64; 5]| {
            for (a, b) in adjust_p(&p, m).iter().zip(want) {
                close(*a, b, 1e-12);
            }
        };
        check(Adjustment::Bonferroni, [0.05, 0.2, 0.15, 0.025, 1.0]);
        check(Adjustment::Holm, HOLM);
        check(Adjustment::Hochberg, HOCHBERG);
        check(Adjustment::BenjaminiHochberg, BH);
        check(Adjustment::BenjaminiYekutieli, BY);
    }

    include!("reference_values.rs");
}
