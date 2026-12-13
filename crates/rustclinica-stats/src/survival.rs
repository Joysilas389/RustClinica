//! Survival analysis: Kaplan–Meier estimates, log-rank tests and Cox
//! proportional-hazards regression with a check of the proportional-hazards
//! assumption.
//!
//! * **Kaplan–Meier:** survival with Greenwood variance and log(−log)
//!   ("exponential Greenwood") 95% intervals, median survival with its
//!   interval, survival at chosen times, and the numbers at risk.
//! * **Log-rank:** the k-group test, optionally weighted (Gehan–Breslow
//!   "Wilcoxon" or Tarone–Ware), with observed and expected events per group.
//! * **Cox:** Efron's method for tied event times; hazard ratios with Wald
//!   intervals; likelihood-ratio, Wald and score tests; Harrell's
//!   concordance; and the Grambsch–Therneau test of proportional hazards on
//!   scaled Schoenfeld residuals against the rank of event time.
//!
//! The time column must be positive; the event column is binary (the event
//! value defaults to the last level, e.g. `1`). Rows with a missing time,
//! event, group or predictor are left out and counted.

use crate::dist::{chi2_sf, normal_cdf, normal_quantile};
use crate::regression::{build, fmt_num, fmt_p, Family, RegressionSpec};
use crate::table_one::{labels, ordered_levels};
use crate::table_one::{render_grid, TableFormat};
use crate::tests::{Estimate, TestResult};
use rustclinica_core::math::{exp, ln};
use rustclinica_core::{Column, Dataset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Res<T> = std::result::Result<T, String>;

/// Weights for the log-rank family of tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogRankWeight {
    /// Equal weights: most powerful under proportional hazards.
    #[default]
    LogRank,
    /// Gehan–Breslow (generalised Wilcoxon): weights by the number at risk, emphasising early differences.
    Wilcoxon,
    /// Tarone–Ware: weights by the square root of the number at risk.
    TaroneWare,
}

/// Kaplan–Meier estimates, overall or by group, with a log-rank test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurvivalSpec {
    pub time: String,
    pub event: String,
    /// The event value (default: the last level of the event column).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub weight: LogRankWeight,
    /// Times at which to report survival (e.g. 30 days, 1 year).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub times: Vec<f64>,
}

/// One time point of a Kaplan–Meier curve (an event or censoring time).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KmStep {
    pub time: f64,
    pub at_risk: usize,
    pub events: usize,
    pub censored: usize,
    pub survival: f64,
    pub lower: f64,
    pub upper: f64,
}

/// Survival at a chosen time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurvivalAt {
    pub time: f64,
    /// `None` beyond the last follow-up time.
    pub survival: Option<f64>,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    pub at_risk: usize,
}

/// The Kaplan–Meier curve of one group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KmCurve {
    pub label: String,
    pub n: usize,
    pub events: usize,
    /// Median survival time; `None` when survival never falls to 0.5.
    pub median: Option<f64>,
    pub median_ci: (Option<f64>, Option<f64>),
    pub steps: Vec<KmStep>,
    pub at_times: Vec<SurvivalAt>,
    /// Events observed and expected under the null hypothesis (unweighted), with a log-rank test.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_expected: Option<(f64, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurvivalResult {
    pub time: String,
    pub event: String,
    pub event_level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub n: usize,
    pub n_excluded: usize,
    pub curves: Vec<KmCurve>,
    /// Log-rank (or weighted) test across groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<TestResult>,
    pub notes: Vec<String>,
}

/// Cox proportional-hazards regression.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoxSpec {
    pub time: String,
    pub event: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_level: Option<String>,
    pub predictors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categorical: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reference: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HazardRatio {
    pub name: String,
    pub term: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    pub coefficient: f64,
    pub std_error: f64,
    pub z: f64,
    pub p_value: f64,
    pub hazard_ratio: f64,
    pub ci: (f64, f64),
}

/// Grambsch–Therneau test for one covariate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhTest {
    pub name: String,
    pub statistic: f64,
    pub p_value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoxResult {
    pub time: String,
    pub event: String,
    pub event_level: String,
    pub n: usize,
    pub n_excluded: usize,
    pub events: usize,
    pub coefficients: Vec<HazardRatio>,
    pub log_likelihood: f64,
    pub null_log_likelihood: f64,
    /// Likelihood-ratio, Wald and score tests of all coefficients.
    pub tests: Vec<TestResult>,
    /// Likelihood-ratio test per predictor (all its categories together).
    pub term_tests: Vec<TestResult>,
    pub concordance: Option<f64>,
    /// −2 log partial likelihood + 2p.
    pub aic: f64,
    pub ph_tests: Vec<PhTest>,
    /// Event time and scaled Schoenfeld residuals, one per covariate, for plotting β(t)
    /// (at most 1,000 events, evenly thinned).
    pub schoenfeld: Vec<(f64, Vec<f64>)>,
    pub iterations: usize,
    pub converged: bool,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------- inputs

fn event_indicator(
    d: &Dataset,
    event: &str,
    level: &Option<String>,
) -> Res<(Vec<Option<f64>>, String)> {
    let c = d.column(event).map_err(|e| e.to_string())?;
    let lab = labels(c);
    let lv = ordered_levels(&lab);
    if lv.is_empty() || lv.len() > 2 {
        return Err(format!(
            "the event column '{event}' must have two values (event and censored); it has {}",
            lv.len()
        ));
    }
    let ev = level.clone().unwrap_or_else(|| lv[lv.len() - 1].clone());
    if !lv.contains(&ev) {
        return Err(format!("'{ev}' is not a value of '{event}'"));
    }
    Ok((
        lab.iter()
            .map(|v| v.as_ref().map(|v| if *v == ev { 1.0 } else { 0.0 }))
            .collect(),
        ev,
    ))
}

fn times(d: &Dataset, time: &str) -> Res<Vec<Option<f64>>> {
    match d.column(time).map_err(|e| e.to_string())? {
        Column::Numeric(v) => {
            if v.iter().flatten().any(|t| *t < 0.0 || !t.is_finite()) {
                return Err(format!(
                    "follow-up times in '{time}' must be zero or positive"
                ));
            }
            Ok(v.clone())
        }
        _ => Err(format!("the time column '{time}' must be numeric")),
    }
}

// ---------------------------------------------------------------- Kaplan–Meier

fn km_curve(label: String, t: &[f64], e: &[f64], at: &[f64], z: f64) -> KmCurve {
    let mut idx: Vec<usize> = (0..t.len()).collect();
    idx.sort_by(|&a, &b| t[a].total_cmp(&t[b]));
    let n = t.len();
    let mut steps = Vec::new();
    let mut s = 1.0;
    let mut gw = 0.0;
    let mut at_risk = n;
    let mut k = 0;
    while k < n {
        let time = t[idx[k]];
        let mut d = 0;
        let mut c = 0;
        while k < n && t[idx[k]] == time {
            if e[idx[k]] == 1.0 {
                d += 1;
            } else {
                c += 1;
            }
            k += 1;
        }
        let nr = at_risk as f64;
        if d > 0 {
            s *= 1.0 - d as f64 / nr;
            if at_risk > d {
                gw += d as f64 / (nr * (nr - d as f64));
            } else {
                gw = f64::INFINITY;
            }
        }
        let (lo, hi) = if s >= 1.0 {
            (1.0, 1.0)
        } else if s <= 0.0 || !gw.is_finite() {
            (0.0, 0.0)
        } else {
            let v = ln(s);
            (
                exp(-exp(ln(-v) - z * gw.sqrt() / v)),
                exp(-exp(ln(-v) + z * gw.sqrt() / v)),
            )
        };
        steps.push(KmStep {
            time,
            at_risk,
            events: d,
            censored: c,
            survival: s,
            lower: lo,
            upper: hi,
        });
        at_risk -= d + c;
    }
    let first = |f: &dyn Fn(&KmStep) -> bool| steps.iter().find(|st| f(st)).map(|st| st.time);
    let median = first(&|st| st.survival <= 0.5);
    let median_ci = (first(&|st| st.lower <= 0.5), first(&|st| st.upper <= 0.5));
    let last = steps.last().map(|s| s.time).unwrap_or(0.0);
    let at_times = at
        .iter()
        .map(|&time| {
            let risk = t.iter().filter(|&&x| x >= time).count();
            if time > last {
                return SurvivalAt {
                    time,
                    survival: None,
                    lower: None,
                    upper: None,
                    at_risk: risk,
                };
            }
            let st = steps.iter().rev().find(|st| st.time <= time);
            match st {
                Some(st) => SurvivalAt {
                    time,
                    survival: Some(st.survival),
                    lower: Some(st.lower),
                    upper: Some(st.upper),
                    at_risk: risk,
                },
                None => SurvivalAt {
                    time,
                    survival: Some(1.0),
                    lower: Some(1.0),
                    upper: Some(1.0),
                    at_risk: risk,
                },
            }
        })
        .collect();
    KmCurve {
        label,
        n,
        events: e.iter().filter(|&&v| v == 1.0).count(),
        median,
        median_ci,
        steps,
        at_times,
        observed_expected: None,
    }
}

/// Solve a small symmetric system by Gaussian elimination with partial pivoting.
fn solve(mut a: Vec<f64>, mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for c in 0..n {
        let piv = (c..n).max_by(|&i, &j| a[i * n + c].abs().total_cmp(&a[j * n + c].abs()))?;
        if a[piv * n + c].abs() < 1e-12 {
            return None;
        }
        if piv != c {
            for k in 0..n {
                a.swap(c * n + k, piv * n + k);
            }
            b.swap(c, piv);
        }
        for r in c + 1..n {
            let f = a[r * n + c] / a[c * n + c];
            for k in c..n {
                a[r * n + k] -= f * a[c * n + k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|k| a[r * n + k] * x[k]).sum();
        x[r] = (b[r] - s) / a[r * n + r];
    }
    Some(x)
}

fn inverse(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut inv = vec![0.0; n * n];
    for j in 0..n {
        let mut e = vec![0.0; n];
        e[j] = 1.0;
        let c = solve(a.to_vec(), e, n)?;
        for i in 0..n {
            inv[i * n + j] = c[i];
        }
    }
    Some(inv)
}

/// k-sample (weighted) log-rank test; also returns observed and expected events per group.
fn log_rank(
    t: &[f64],
    e: &[f64],
    g: &[usize],
    k: usize,
    weight: LogRankWeight,
) -> (TestResult, Vec<(f64, f64)>) {
    let mut times: Vec<f64> = t
        .iter()
        .zip(e)
        .filter(|(_, &e)| e == 1.0)
        .map(|(t, _)| *t)
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    let mut z = vec![0.0; k];
    let mut v = vec![0.0; k * k];
    let mut oe = vec![(0.0, 0.0); k];
    for &time in &times {
        let mut n_g = vec![0.0; k];
        let mut d_g = vec![0.0; k];
        for i in 0..t.len() {
            if t[i] >= time {
                n_g[g[i]] += 1.0;
                if t[i] == time && e[i] == 1.0 {
                    d_g[g[i]] += 1.0;
                }
            }
        }
        let n: f64 = n_g.iter().sum();
        let d: f64 = d_g.iter().sum();
        let w = match weight {
            LogRankWeight::LogRank => 1.0,
            LogRankWeight::Wilcoxon => n,
            LogRankWeight::TaroneWare => n.sqrt(),
        };
        for a in 0..k {
            let exp_a = n_g[a] * d / n;
            z[a] += w * (d_g[a] - exp_a);
            oe[a].0 += d_g[a];
            oe[a].1 += exp_a;
            if n > 1.0 {
                for b in 0..k {
                    let delta = if a == b { 1.0 } else { 0.0 };
                    v[a * k + b] +=
                        w * w * d * (n - d) / (n - 1.0) * n_g[a] / n * (delta - n_g[b] / n);
                }
            }
        }
    }
    let m = k - 1;
    let vm: Vec<f64> = (0..m)
        .flat_map(|a| (0..m).map(move |b| (a, b)))
        .map(|(a, b)| v[a * k + b])
        .collect();
    let stat = solve(vm, z[..m].to_vec(), m)
        .map(|x| x.iter().zip(&z[..m]).map(|(a, b)| a * b).sum::<f64>())
        .unwrap_or(f64::NAN);
    let name = match weight {
        LogRankWeight::LogRank => "Log-rank test",
        LogRankWeight::Wilcoxon => "Gehan–Breslow (generalised Wilcoxon) test",
        LogRankWeight::TaroneWare => "Tarone–Ware test",
    };
    (
        TestResult {
            test: name.into(),
            statistic_name: "χ²".into(),
            statistic: stat,
            df: Some(m as f64),
            df2: None,
            p_value: chi2_sf(stat, m as f64),
            null_hypothesis: "the survival curves are the same in every group".into(),
            estimate: None,
            effect_size: None,
            n: g.iter().fold(vec![0; k], |mut acc, &x| {
                acc[x] += 1;
                acc
            }),
            notes: vec![match weight {
                LogRankWeight::LogRank => "Most powerful when hazards are proportional; check that the curves do not cross.".into(),
                _ => "Weighted towards early event times.".into(),
            }],
            p_adjusted: None,
        },
        oe,
    )
}

// @glassbox:begin kaplan_meier
/// Kaplan–Meier curves, overall or by group, with a log-rank test when grouped.
pub fn kaplan_meier(d: &Dataset, spec: &SurvivalSpec) -> Res<SurvivalResult> {
    let time = times(d, &spec.time)?;
    let (event, level) = event_indicator(d, &spec.event, &spec.event_level)?;
    let group: Option<Vec<Option<String>>> = match &spec.group {
        Some(g) => Some(labels(d.column(g).map_err(|e| e.to_string())?)),
        None => None,
    };
    let mut t = Vec::new();
    let mut e = Vec::new();
    let mut g = Vec::new();
    for i in 0..d.n_rows() {
        let (Some(ti), Some(ei)) = (time[i], event[i]) else {
            continue;
        };
        let gi = match &group {
            Some(v) => match &v[i] {
                Some(x) => x.clone(),
                None => continue,
            },
            None => String::new(),
        };
        t.push(ti);
        e.push(ei);
        g.push(gi);
    }
    let n = t.len();
    if n == 0 {
        return Err("no rows with both a follow-up time and an event value".into());
    }
    let z = normal_quantile(0.975);
    let mut notes = Vec::new();
    let n_excluded = d.n_rows() - n;
    if n_excluded > 0 {
        notes.push(format!(
            "{n_excluded} row(s) with a missing time, event or group were left out."
        ));
    }
    let levels: Vec<String> = match &group {
        Some(_) => ordered_levels(&g.iter().cloned().map(Some).collect::<Vec<_>>()),
        None => vec![String::new()],
    };
    if levels.len() > 12 {
        return Err(format!(
            "'{}' has {} groups; at most 12 curves are drawn",
            spec.group.clone().unwrap_or_default(),
            levels.len()
        ));
    }
    let gi: Vec<usize> = g
        .iter()
        .map(|x| levels.iter().position(|l| l == x).unwrap_or(0))
        .collect();
    let mut curves: Vec<KmCurve> = levels
        .iter()
        .enumerate()
        .map(|(k, l)| {
            let tt: Vec<f64> = (0..n).filter(|&i| gi[i] == k).map(|i| t[i]).collect();
            let ee: Vec<f64> = (0..n).filter(|&i| gi[i] == k).map(|i| e[i]).collect();
            let label = if spec.group.is_some() {
                l.clone()
            } else {
                "All".into()
            };
            km_curve(label, &tt, &ee, &spec.times, z)
        })
        .collect();
    let test = if levels.len() >= 2 {
        let (tr, oe) = log_rank(&t, &e, &gi, levels.len(), spec.weight);
        for (c, x) in curves.iter_mut().zip(oe) {
            c.observed_expected = Some(x);
        }
        Some(tr)
    } else {
        None
    };
    for c in &curves {
        if c.events == 0 {
            notes.push(format!(
                "No events in group '{}': its curve stays at 1.",
                c.label
            ));
        }
    }
    Ok(SurvivalResult {
        time: spec.time.clone(),
        event: spec.event.clone(),
        event_level: level,
        group: spec.group.clone(),
        n,
        n_excluded,
        curves,
        test,
        notes,
    })
}
// @glassbox:end kaplan_meier

// ---------------------------------------------------------------- Cox

struct CoxFit {
    beta: Vec<f64>,
    info: Vec<f64>,
    loglik: f64,
    iterations: usize,
    converged: bool,
}

/// Efron partial log-likelihood, gradient and information at `beta`.
fn efron(
    x: &[f64],
    p: usize,
    t: &[f64],
    e: &[f64],
    order: &[usize],
    beta: &[f64],
) -> (f64, Vec<f64>, Vec<f64>) {
    let n = t.len();
    let eta: Vec<f64> = (0..n)
        .map(|i| (0..p).map(|j| x[i * p + j] * beta[j]).sum())
        .collect();
    let r: Vec<f64> = eta.iter().map(|&v| exp(v)).collect();
    let mut s0 = 0.0;
    let mut s1 = vec![0.0; p];
    let mut s2 = vec![0.0; p * p];
    let mut ll = 0.0;
    let mut grad = vec![0.0; p];
    let mut info = vec![0.0; p * p];
    let mut k = 0;
    // `order` sorts by time, descending: the risk set grows as we go.
    while k < n {
        let time = t[order[k]];
        let mut deaths = Vec::new();
        while k < n && t[order[k]] == time {
            let i = order[k];
            s0 += r[i];
            for a in 0..p {
                s1[a] += r[i] * x[i * p + a];
                for b in 0..p {
                    s2[a * p + b] += r[i] * x[i * p + a] * x[i * p + b];
                }
            }
            if e[i] == 1.0 {
                deaths.push(i);
            }
            k += 1;
        }
        if deaths.is_empty() {
            continue;
        }
        let dn = deaths.len() as f64;
        let mut d0 = 0.0;
        let mut d1 = vec![0.0; p];
        let mut d2 = vec![0.0; p * p];
        for &i in &deaths {
            d0 += r[i];
            ll += eta[i];
            for a in 0..p {
                d1[a] += r[i] * x[i * p + a];
                grad[a] += x[i * p + a];
                for b in 0..p {
                    d2[a * p + b] += r[i] * x[i * p + a] * x[i * p + b];
                }
            }
        }
        for l in 0..deaths.len() {
            let f = l as f64 / dn;
            let den = s0 - f * d0;
            ll -= ln(den);
            for a in 0..p {
                let m1a = (s1[a] - f * d1[a]) / den;
                grad[a] -= m1a;
                for b in 0..p {
                    let m1b = (s1[b] - f * d1[b]) / den;
                    info[a * p + b] += (s2[a * p + b] - f * d2[a * p + b]) / den - m1a * m1b;
                }
            }
        }
    }
    (ll, grad, info)
}

fn cox_fit(x: &[f64], p: usize, t: &[f64], e: &[f64], order: &[usize]) -> Res<CoxFit> {
    let mut beta = vec![0.0; p];
    let (mut ll, mut grad, mut info) = efron(x, p, t, e, order, &beta);
    let mut converged = false;
    let mut iterations = 0;
    for it in 1..=60 {
        iterations = it;
        let step = solve(info.clone(), grad.clone(), p).ok_or("the predictors are collinear (or a category has no events): the Cox model cannot be estimated")?;
        let mut scale = 1.0;
        let (mut nb, mut nll, mut ng, mut ni);
        loop {
            nb = beta
                .iter()
                .zip(&step)
                .map(|(b, s)| b + scale * s)
                .collect::<Vec<_>>();
            (nll, ng, ni) = efron(x, p, t, e, order, &nb);
            if nll.is_finite() && nll >= ll - 1e-12 || scale < 1e-6 {
                break;
            }
            scale /= 2.0;
        }
        let change = (nll - ll).abs();
        let max_step = step.iter().map(|s| (s * scale).abs()).fold(0.0, f64::max);
        beta = nb;
        ll = nll;
        grad = ng;
        info = ni;
        if change < 1e-10 && max_step < 1e-7 {
            converged = true;
            break;
        }
    }
    Ok(CoxFit {
        beta,
        info,
        loglik: ll,
        iterations,
        converged,
    })
}

// @glassbox:begin cox
/// Cox proportional-hazards regression (Efron ties) with a proportional-hazards check.
pub fn cox(d: &Dataset, spec: &CoxSpec) -> Res<CoxResult> {
    let (event, level) = event_indicator(d, &spec.event, &spec.event_level)?;
    times(d, &spec.time)?;
    let rs = RegressionSpec {
        outcome: spec.time.clone(),
        predictors: spec.predictors.clone(),
        family: Family::Linear,
        positive_level: None,
        exposure: None,
        categorical: spec.categorical.clone(),
        reference: spec.reference.clone(),
    };
    let (des, _) = build(d, &rs, &[&event])?;
    let n = des.y.len();
    // Drop the intercept and centre the covariates (the coefficients are unchanged).
    let p = des.p - 1;
    let mut x = vec![0.0; n * p];
    for j in 0..p {
        let m = (0..n).map(|i| des.x[i * des.p + j + 1]).sum::<f64>() / n as f64;
        for i in 0..n {
            x[i * p + j] = des.x[i * des.p + j + 1] - m;
        }
    }
    let t = des.y.clone();
    let e: Vec<f64> = des.index.iter().map(|&i| event[i].unwrap_or(0.0)).collect();
    let events = e.iter().filter(|&&v| v == 1.0).count();
    if events == 0 {
        return Err("there are no events: a Cox model cannot be estimated".into());
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| t[b].total_cmp(&t[a]));
    let f = cox_fit(&x, p, &t, &e, &order)?;
    let cov = inverse(&f.info, p).ok_or("the information matrix is singular")?;
    let (ll0, u0, i0) = efron(&x, p, &t, &e, &order, &vec![0.0; p]);
    let z975 = normal_quantile(0.975);
    let names = &des.names[1..];
    let mut coefficients = Vec::new();
    let mut notes = Vec::new();
    for j in 0..p {
        let b = f.beta[j];
        let se = cov[j * p + j].sqrt();
        let z = b / se;
        if b.abs() > 10.0 && se > 50.0 {
            notes.push(format!("'{}' has a very large coefficient and standard error: likely monotone likelihood (no events in a category).", names[j]));
        }
        coefficients.push(HazardRatio {
            name: names[j].clone(),
            term: des.terms[j + 1].clone(),
            level: des.levels[j + 1].clone(),
            coefficient: b,
            std_error: se,
            z,
            p_value: (2.0 * normal_cdf(-z.abs())).min(1.0),
            hazard_ratio: exp(b),
            ci: (exp(b - z975 * se), exp(b + z975 * se)),
        });
    }
    if !f.converged {
        notes.push(format!(
            "The fit did not converge in {} iterations; estimates are unreliable.",
            f.iterations
        ));
    }
    let pf = p as f64;
    let lr = (2.0 * (f.loglik - ll0)).max(0.0);
    let wald: f64 = (0..p)
        .map(|a| {
            (0..p)
                .map(|b| f.beta[a] * f.info[a * p + b] * f.beta[b])
                .sum::<f64>()
        })
        .sum();
    let score = solve(i0, u0.clone(), p)
        .map(|s| s.iter().zip(&u0).map(|(a, b)| a * b).sum::<f64>())
        .unwrap_or(f64::NAN);
    let mk = |name: &str, stat: f64| TestResult {
        test: name.into(),
        statistic_name: "χ²".into(),
        statistic: stat,
        df: Some(pf),
        df2: None,
        p_value: chi2_sf(stat, pf),
        null_hypothesis: "all hazard ratios equal 1".into(),
        estimate: None,
        effect_size: None,
        n: vec![n],
        notes: vec![],
        p_adjusted: None,
    };
    let tests = vec![
        mk("Likelihood-ratio test", lr),
        mk("Wald test", wald),
        mk("Score (log-rank) test", score),
    ];

    // Likelihood-ratio test per predictor.
    let mut term_tests = Vec::new();
    for term in &spec.predictors {
        let keep: Vec<usize> = (0..p).filter(|&j| &des.terms[j + 1] != term).collect();
        let df = p - keep.len();
        let ll_r = if keep.is_empty() {
            ll0
        } else {
            let xr: Vec<f64> = (0..n)
                .flat_map(|i| keep.iter().map(move |&j| (i, j)))
                .map(|(i, j)| x[i * p + j])
                .collect();
            cox_fit(&xr, keep.len(), &t, &e, &order)?.loglik
        };
        let stat = (2.0 * (f.loglik - ll_r)).max(0.0);
        term_tests.push(TestResult {
            test: format!("Likelihood-ratio test of {term}"),
            statistic_name: "χ²".into(),
            statistic: stat,
            df: Some(df as f64),
            df2: None,
            p_value: chi2_sf(stat, df as f64),
            null_hypothesis: format!(
                "{term} is not associated with the hazard, given the other predictors"
            ),
            estimate: None,
            effect_size: None,
            n: vec![n],
            notes: vec![],
            p_adjusted: None,
        });
    }

    // Harrell's concordance: higher risk should go with earlier events.
    let risk: Vec<f64> = (0..n)
        .map(|i| (0..p).map(|j| x[i * p + j] * f.beta[j]).sum())
        .collect();
    let concordance = if n <= 10_000 {
        let (mut conc, mut total) = (0.0, 0.0);
        for i in 0..n {
            if e[i] != 1.0 {
                continue;
            }
            for j in 0..n {
                if t[i] < t[j] || (t[i] == t[j] && e[j] == 0.0 && i != j) {
                    total += 1.0;
                    if risk[i] > risk[j] {
                        conc += 1.0;
                    } else if risk[i] == risk[j] {
                        conc += 0.5;
                    }
                }
            }
        }
        (total > 0.0).then(|| conc / total)
    } else {
        notes.push("Concordance is not computed above 10,000 rows.".into());
        None
    };

    // Scaled Schoenfeld residuals and the Grambsch–Therneau test (rank of event time).
    let r: Vec<f64> = risk.iter().map(|&v| exp(v)).collect();
    let mut resid: Vec<(f64, Vec<f64>)> = Vec::new();
    for i in 0..n {
        if e[i] != 1.0 {
            continue;
        }
        let mut s0 = 0.0;
        let mut s1 = vec![0.0; p];
        for k in 0..n {
            if t[k] >= t[i] {
                s0 += r[k];
                for a in 0..p {
                    s1[a] += r[k] * x[k * p + a];
                }
            }
        }
        let raw: Vec<f64> = (0..p).map(|a| x[i * p + a] - s1[a] / s0).collect();
        let scaled: Vec<f64> = (0..p)
            .map(|a| {
                events as f64 * (0..p).map(|b| raw[b] * cov[b * p + a]).sum::<f64>() + f.beta[a]
            })
            .collect();
        resid.push((t[i], scaled));
    }
    let et: Vec<f64> = resid.iter().map(|r| r.0).collect();
    let (rk, _) = crate::tests::ranks(&et);
    let mean_rk = rk.iter().sum::<f64>() / rk.len() as f64;
    let tc: Vec<f64> = rk.iter().map(|v| v - mean_rk).collect();
    let stt: f64 = tc.iter().map(|v| v * v).sum();
    let mut ph_tests = Vec::new();
    for j in 0..p {
        let num: f64 = tc
            .iter()
            .zip(&resid)
            .map(|(a, r)| a * (r.1[j] - f.beta[j]))
            .sum();
        let stat = num * num / (events as f64 * cov[j * p + j] * stt);
        let pv = chi2_sf(stat, 1.0);
        if pv < 0.05 {
            notes.push(format!(
                "The proportional-hazards assumption may not hold for '{}' (Grambsch–Therneau p = {pv:.3}): its hazard ratio may change over time. Look at its Schoenfeld residual plot; consider stratifying or a time interaction.",
                names[j]
            ));
        }
        ph_tests.push(PhTest {
            name: names[j].clone(),
            statistic: stat,
            p_value: pv,
        });
    }
    let schoenfeld: Vec<(f64, Vec<f64>)> = {
        let step = resid.len().div_ceil(1000).max(1);
        resid.iter().step_by(step).cloned().collect()
    };
    let epp = events as f64 / pf;
    if epp < 10.0 {
        notes.push(format!("{epp:.1} events per parameter (fewer than 10): hazard ratios may be biased and overfitted."));
    }
    if des.n_excluded > 0 {
        notes.push(format!(
            "{} row(s) with a missing time, event or predictor were left out.",
            des.n_excluded
        ));
    }
    if order.windows(2).any(|w| t[w[0]] == t[w[1]]) {
        notes.push("Tied event times are handled with Efron's method.".into());
    }
    Ok(CoxResult {
        time: spec.time.clone(),
        event: spec.event.clone(),
        event_level: level,
        n,
        n_excluded: des.n_excluded,
        events,
        coefficients,
        log_likelihood: f.loglik,
        null_log_likelihood: ll0,
        tests,
        term_tests,
        concordance,
        aic: -2.0 * f.loglik + 2.0 * pf,
        ph_tests,
        schoenfeld,
        iterations: f.iterations,
        converged: f.converged,
        notes,
    })
}
// @glassbox:end cox

/// A time: whole numbers without decimals (days, months), others to 3 decimals.
fn time_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e9 {
        format!("{v:.0}")
    } else {
        fmt_num(v)
    }
}

/// "p = 0.012" or "p < 0.001".
fn p_eq(label: &str, p: f64) -> String {
    if p < 0.001 {
        format!("{label} < 0.001")
    } else {
        format!("{label} = {}", fmt_p(p))
    }
}

fn time_text(v: Option<f64>) -> String {
    match v {
        Some(v) => time_num(v),
        None => "NR".into(),
    }
}

fn median_text(c: &KmCurve) -> String {
    match c.median {
        Some(m) => format!(
            "{} ({} to {})",
            time_num(m),
            time_text(c.median_ci.0),
            time_text(c.median_ci.1)
        ),
        None => "Not reached".into(),
    }
}

fn at_text(a: &SurvivalAt) -> String {
    match (a.survival, a.lower, a.upper) {
        (Some(s), Some(lo), Some(hi)) => {
            format!("{:.1}% ({:.1} to {:.1})", 100.0 * s, 100.0 * lo, 100.0 * hi)
        }
        _ => "—".into(),
    }
}

fn test_line(t: &TestResult) -> String {
    format!(
        "{}: {} = {:.3}, df = {}, {}{}",
        t.test,
        t.statistic_name,
        t.statistic,
        t.df.unwrap_or(0.0),
        p_eq("p", t.p_value),
        t.p_adjusted
            .map(|a| format!(" ({})", p_eq("adjusted p", a)))
            .unwrap_or_default()
    )
}

/// Kaplan–Meier results as Markdown: one row per curve with median survival,
/// survival at the requested times and, when grouped, the log-rank test.
pub fn km_markdown(r: &SurvivalResult) -> String {
    let mut out = format!(
        "n = {} ({} excluded for missing values); event: {} = {}\n\n",
        r.n, r.n_excluded, r.event, r.event_level
    );
    let at: Vec<f64> = r
        .curves
        .first()
        .map(|c| c.at_times.iter().map(|a| a.time).collect())
        .unwrap_or_default();
    let grouped = r.test.is_some();
    out.push_str("| Group | n | Events | Median (95% CI) |");
    for t in &at {
        out.push_str(&format!(" S({}) (95% CI) |", time_num(*t)));
    }
    if grouped {
        out.push_str(" Observed / expected |");
    }
    out.push_str(&format!(
        "\n|{}|\n",
        vec!["---"; 4 + at.len() + grouped as usize].join("|")
    ));
    for c in &r.curves {
        out.push_str(&format!(
            "| {} | {} | {} | {} |",
            c.label,
            c.n,
            c.events,
            median_text(c)
        ));
        for a in &c.at_times {
            out.push_str(&format!(" {} |", at_text(a)));
        }
        if let Some((o, e)) = c.observed_expected {
            out.push_str(&format!(" {o:.0} / {e:.2} |"));
        }
        out.push('\n');
    }
    out.push('\n');
    if let Some(t) = &r.test {
        out.push_str(&format!("- {}\n", test_line(t)));
    }
    out.push_str("- 95% intervals by the log(−log) Greenwood method; NR: not reached.\n");
    out
}

/// A Cox model as Markdown: hazard ratios, global and per-predictor tests,
/// concordance and the proportional-hazards check.
pub fn cox_markdown(r: &CoxResult) -> String {
    let mut out = format!(
        "n = {} ({} excluded for missing values); {} events ({} = {})\n\n| Term | Hazard ratio (95% CI) | Coefficient | SE | z | p |\n|---|---|---|---|---|---|\n",
        r.n, r.n_excluded, r.events, r.event, r.event_level
    );
    for c in &r.coefficients {
        out.push_str(&format!(
            "| {} | {} ({} to {}) | {} | {} | {:.2} | {} |\n",
            c.name,
            fmt_num(c.hazard_ratio),
            fmt_num(c.ci.0),
            fmt_num(c.ci.1),
            fmt_num(c.coefficient),
            fmt_num(c.std_error),
            c.z,
            fmt_p(c.p_value)
        ));
    }
    out.push_str("\nTests of each predictor:\n\n");
    for t in &r.term_tests {
        out.push_str(&format!("- {}\n", test_line(t)));
    }
    out.push_str("\nModel:\n\n");
    for t in &r.tests {
        out.push_str(&format!("- {}\n", test_line(t)));
    }
    out.push_str(&format!(
        "- Partial log-likelihood {:.3} (null {:.3}); AIC {:.2}{}\n",
        r.log_likelihood,
        r.null_log_likelihood,
        r.aic,
        r.concordance
            .map(|c| format!("; concordance (Harrell's C) {c:.3}"))
            .unwrap_or_default()
    ));
    out.push_str("\nProportional hazards (Grambsch–Therneau, rank of time):\n\n");
    for t in &r.ph_tests {
        out.push_str(&format!(
            "- {}: χ² = {:.3}, df = 1, {}\n",
            t.name,
            t.statistic,
            p_eq("p", t.p_value)
        ));
    }
    out
}

/// The Kaplan–Meier summary table in a publication format.
pub fn render_km(r: &SurvivalResult, format: TableFormat) -> String {
    let at: Vec<f64> = r
        .curves
        .first()
        .map(|c| c.at_times.iter().map(|a| a.time).collect())
        .unwrap_or_default();
    let mut head: Vec<String> = vec![
        r.group.clone().unwrap_or_else(|| "Cohort".into()),
        "n".into(),
        "Events".into(),
        "Median survival (95% CI)".into(),
    ];
    head.extend(
        at.iter()
            .map(|t| format!("Survival at {} (95% CI), %", time_num(*t))),
    );
    let rows: Vec<(bool, Vec<String>)> = r
        .curves
        .iter()
        .map(|c| {
            let mut row = vec![
                c.label.clone(),
                c.n.to_string(),
                c.events.to_string(),
                median_text(c),
            ];
            row.extend(c.at_times.iter().map(at_text));
            (false, row)
        })
        .collect();
    let mut notes = vec![format!("Kaplan–Meier estimates; time = {}, event: {} = {}. 95% intervals by the log(−log) Greenwood method; NR, not reached.", r.time, r.event, r.event_level)];
    if let Some(t) = &r.test {
        notes.push(format!("{}.", test_line(t)));
    }
    render_grid(
        &head,
        &rows,
        &notes,
        &format!(
            "Survival by {}",
            r.group.clone().unwrap_or_else(|| "cohort".into())
        ),
        format,
    )
}

/// The hazard-ratio table in a publication format, with reference levels shown.
pub fn render_cox(r: &CoxResult, format: TableFormat) -> String {
    let head = vec![
        "Predictor".to_string(),
        "Hazard ratio (95% CI)".into(),
        "p".into(),
    ];
    let mut rows = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for c in &r.coefficients {
        let est = format!("{:.2} ({:.2} to {:.2})", c.hazard_ratio, c.ci.0, c.ci.1);
        match &c.level {
            Some(level) => {
                if !seen.contains(&c.term.as_str()) {
                    seen.push(&c.term);
                    rows.push((false, vec![c.term.clone(), String::new(), String::new()]));
                    let reference = c
                        .name
                        .rsplit_once("(vs ")
                        .map(|(_, x)| x.trim_end_matches(')').to_string())
                        .unwrap_or_default();
                    rows.push((true, vec![reference, "Reference".into(), String::new()]));
                }
                rows.push((true, vec![level.clone(), est, fmt_p(c.p_value)]));
            }
            None => rows.push((false, vec![c.name.clone(), est, fmt_p(c.p_value)])),
        }
    }
    let mut notes = vec![format!(
        "n = {}, {} events. Cox proportional-hazards model (Efron ties); 95% Wald confidence intervals.{}",
        r.n,
        r.events,
        r.concordance.map(|c| format!(" Harrell's C = {c:.3}.")).unwrap_or_default()
    )];
    let worst = r.ph_tests.iter().map(|t| t.p_value).fold(1.0, f64::min);
    if !r.ph_tests.is_empty() {
        notes.push(format!(
            "Proportional-hazards check (Grambsch–Therneau): smallest {}.",
            p_eq("p", worst)
        ));
    }
    render_grid(
        &head,
        &rows,
        &notes,
        &format!("Cox regression of time to {}", r.event),
        format,
    )
}

impl From<&HazardRatio> for Estimate {
    fn from(h: &HazardRatio) -> Self {
        Estimate {
            name: "hazard ratio".into(),
            value: h.hazard_ratio,
            ci: Some(h.ci),
        }
    }
}

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("survival.rs");

#[cfg(test)]
mod tests {
    use super::*;
    mod reference {
        include!("reference_survival.rs");
    }
    use reference::*;

    fn data() -> Dataset {
        let num = |v: &[f64]| Column::Numeric(v.iter().map(|&x| Some(x)).collect());
        let grp = Column::Categorical(
            DATA_GRP
                .iter()
                .map(|&g| Some(["a", "b", "c"][g as usize].to_string()))
                .collect(),
        );
        Dataset::new(
            ["age", "lac", "grp", "t", "ev", "tw"]
                .map(String::from)
                .to_vec(),
            vec![
                num(&DATA_AGE),
                num(&DATA_LAC),
                grp,
                num(&DATA_T),
                num(&DATA_EV),
                num(&DATA_TW),
            ],
            (1..=DATA_AGE.len()).collect(),
        )
        .unwrap()
    }

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol * b.abs().max(1.0), "{a} vs {b}");
    }

    fn km(group: Option<&str>, weight: LogRankWeight) -> SurvivalResult {
        let spec = SurvivalSpec {
            time: "tw".into(),
            event: "ev".into(),
            event_level: None,
            group: group.map(String::from),
            weight,
            times: vec![5.0, 10.0, 100.0],
        };
        kaplan_meier(&data(), &spec).unwrap()
    }

    #[test]
    fn kaplan_meier_matches_lifelines() {
        let r = km(None, LogRankWeight::LogRank);
        let c = &r.curves[0];
        assert_eq!(c.steps.len(), KM_TIME.len());
        for (k, st) in c.steps.iter().enumerate() {
            assert_eq!(st.time, KM_TIME[k]);
            assert_eq!(st.at_risk as f64, KM_AT_RISK[k]);
            close(st.survival, KM_S[k], 1e-10);
            close(st.lower, KM_LO[k], 1e-9);
            close(st.upper, KM_HI[k], 1e-9);
        }
        assert_eq!(c.median, Some(KM_MEDIAN));
        assert_eq!(c.median_ci, (Some(KM_MEDIAN_LO), Some(KM_MEDIAN_HI)));
        assert!(r.test.is_none());
        // Survival at a fixed time carries forward the last step; past follow-up it is unknown.
        assert_eq!(c.at_times[0].survival, Some(c.steps[4].survival));
        assert_eq!(c.at_times[2].survival, None);
    }

    #[test]
    fn grouped_curves_and_log_rank_tests_match_lifelines() {
        let r = km(Some("grp"), LogRankWeight::LogRank);
        assert_eq!(
            r.curves
                .iter()
                .map(|c| c.label.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        let b = &r.curves[1];
        for (k, st) in b.steps.iter().enumerate() {
            close(st.survival, KMB_S[k], 1e-10);
            close(st.lower, KMB_LO[k], 1e-9);
        }
        assert_eq!(b.median, Some(KMB_MEDIAN));
        let t = r.test.unwrap();
        close(t.statistic, LR_STAT, 1e-9);
        close(t.p_value, LR_P, 1e-8);
        assert_eq!(t.df, Some(2.0));
        let oe: f64 = r
            .curves
            .iter()
            .map(|c| c.observed_expected.unwrap().0 - c.observed_expected.unwrap().1)
            .sum();
        assert!(oe.abs() < 1e-9, "observed minus expected sums to zero");
        let w = km(Some("grp"), LogRankWeight::Wilcoxon).test.unwrap();
        close(w.statistic, WILCOXON_STAT, 1e-9);
        close(w.p_value, WILCOXON_P, 1e-8);
        let tw = km(Some("grp"), LogRankWeight::TaroneWare).test.unwrap();
        close(tw.statistic, TW_STAT, 1e-9);
        close(tw.p_value, TW_P, 1e-8);

        // Two groups, with the third group's rows missing a group value (left out and counted).
        let mut d = data();
        let names: Vec<String> = d.names().to_vec();
        let mut cols: Vec<Column> = names.iter().map(|n| d.column(n).unwrap().clone()).collect();
        if let Column::Categorical(g) = &mut cols[2] {
            for v in g.iter_mut() {
                if v.as_deref() == Some("c") {
                    *v = None;
                }
            }
        }
        d = Dataset::new(names, cols, d.row_ids().to_vec()).unwrap();
        let spec = SurvivalSpec {
            time: "tw".into(),
            event: "ev".into(),
            event_level: None,
            group: Some("grp".into()),
            weight: LogRankWeight::LogRank,
            times: vec![],
        };
        let r2 = kaplan_meier(&d, &spec).unwrap();
        assert_eq!(r2.n_excluded, 40);
        close(r2.test.unwrap().statistic, LR2_STAT, 1e-9);
    }

    fn cox_spec(time: &str) -> CoxSpec {
        CoxSpec {
            time: time.into(),
            event: "ev".into(),
            event_level: None,
            predictors: vec!["age".into(), "lac".into(), "grp".into()],
            categorical: vec![],
            reference: BTreeMap::new(),
        }
    }

    #[test]
    fn cox_matches_lifelines_and_statsmodels() {
        let r = cox(&data(), &cox_spec("t")).unwrap();
        assert!(r.converged);
        assert_eq!(
            r.coefficients
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["age", "lac", "grp: b (vs a)", "grp: c (vs a)"]
        );
        for (k, c) in r.coefficients.iter().enumerate() {
            close(c.coefficient, COX_BETA[k], 1e-7);
            close(c.std_error, COX_SE[k], 1e-6);
            close(c.p_value, COX_P[k], 1e-5);
        }
        close(r.log_likelihood, COX_LL, 1e-10);
        close(r.null_log_likelihood, COX_LL0, 1e-10);
        close(r.tests[0].statistic, COX_LR, 1e-8);
        close(r.tests[1].statistic, COX_WALD, 1e-6);
        close(r.tests[2].statistic, COX_SCORE, 1e-8);
        close(r.concordance.unwrap(), COX_C, 1e-12);
        close(r.aic, COX_AIC, 1e-10);
        close(r.term_tests[2].statistic, COX_LR_GRP, 1e-7);
        for (k, ph) in r.ph_tests.iter().enumerate() {
            close(ph.statistic, COX_PH_STAT[k], 1e-5);
            close(ph.p_value, COX_PH_P[k], 1e-5);
        }
        assert_eq!(r.schoenfeld.len(), r.events);
    }

    #[test]
    fn cox_with_tied_times_uses_efron() {
        let r = cox(&data(), &cox_spec("tw")).unwrap();
        for (k, c) in r.coefficients.iter().enumerate() {
            close(c.coefficient, COXT_BETA[k], 1e-7);
            close(c.std_error, COXT_SE[k], 1e-6);
            close(c.p_value, COXT_P[k], 1e-5);
        }
        close(r.aic, COXT_AIC, 1e-10);
        close(r.log_likelihood, COXT_LL, 1e-10);
        close(r.null_log_likelihood, COXT_LL0, 1e-10);
        close(r.tests[0].statistic, COXT_LR, 1e-8);
        close(r.tests[1].statistic, COXT_WALD, 1e-6);
        close(r.tests[2].statistic, COXT_SCORE, 1e-8);
        close(r.concordance.unwrap(), COXT_C, 1e-12);
        close(r.term_tests[2].statistic, COXT_LR_GRP, 1e-7);
        assert!(r.notes.iter().any(|n| n.contains("Efron")));
    }

    #[test]
    fn plans_render_and_adjust() {
        use crate::analysis::{run_plan, AnalysisOutput, AnalysisPlan};
        use crate::tests::Adjustment;
        let km = SurvivalSpec {
            time: "tw".into(),
            event: "ev".into(),
            event_level: None,
            group: Some("grp".into()),
            weight: LogRankWeight::LogRank,
            times: vec![5.0],
        };
        let plan = AnalysisPlan {
            analyses: vec![km.clone().into(), km.into(), cox_spec("t").into()],
            adjustment: Adjustment::Bonferroni,
        };
        let (results, steps) = run_plan(&data(), &plan);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].title, "Survival (tw) by grp");
        let AnalysisOutput::Survival(s) = &results[0].output else {
            panic!()
        };
        let t = s.test.as_ref().unwrap();
        close(t.p_adjusted.unwrap(), (2.0 * LR_P).min(1.0), 1e-8);
        let AnalysisOutput::Cox(c) = &results[2].output else {
            panic!()
        };
        // GlassBox shows the Cox function itself, cut at its markers.
        let imp = &steps[2].implementation[0];
        assert_eq!(imp.function, "rustclinica_stats::survival::cox");
        assert!(imp.source.contains("pub fn cox(") && !imp.source.contains("pub fn kaplan_meier("));
        let md = crate::analysis::results_markdown(&results);
        assert!(md.contains("| a | 40 |") && md.contains("Hazard ratio (95% CI)"));
        let tex = render_cox(c, TableFormat::Latex);
        assert!(tex.contains("Reference") && tex.contains("Efron"));
        let csv = render_km(s, TableFormat::Csv);
        assert!(csv.contains("Survival at 5 (95% CI)"));
    }

    #[test]
    fn rejects_bad_inputs() {
        let d = data();
        let mut s = cox_spec("grp");
        assert!(cox(&d, &s).is_err());
        s.time = "t".into();
        s.event = "age".into();
        assert!(cox(&d, &s).is_err());
    }
}
