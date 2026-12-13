//! Table 1: baseline characteristics, overall and by group.
//!
//! Continuous variables are shown as mean (SD) or median \[IQR\]; categorical
//! variables as n (%), with every level. The summary for each continuous
//! variable is chosen by an explicit rule (absolute skewness above 1 means
//! median \[IQR\]) unless the analyst forces one, and the reason is recorded.
//! Group comparisons use Welch's t-test / Welch's ANOVA or Mann–Whitney /
//! Kruskal–Wallis to match the summary, and chi-square or Fisher's exact test
//! for categories. Standardised mean differences are reported because, unlike
//! p-values, they do not depend on sample size.

use crate::tests::{
    chi_square_independence, fisher_exact, kruskal_wallis, mann_whitney, two_sample_t, welch_anova,
    TestResult,
};
use rustclinica_core::rng::Rng;
use rustclinica_core::{Column, Dataset};
use rustclinica_data::stats::quantile_sorted;
use serde::{Deserialize, Serialize};

/// What to put in Table 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableOneSpec {
    /// Column defining the groups (for example the outcome); `None` gives the overall column only.
    pub group: Option<String>,
    /// Variables to describe, in order. Empty means every column except the group and `exclude`.
    #[serde(default)]
    pub variables: Vec<String>,
    /// Columns never described (identifiers).
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Continuous variables to show as median \[IQR\] whatever their shape.
    #[serde(default)]
    pub nonnormal: Vec<String>,
    /// Continuous variables to show as mean (SD) whatever their shape.
    #[serde(default)]
    pub normal: Vec<String>,
    /// Compute p-values (descriptive only; Table 1 p-values are not a test of anything planned).
    #[serde(default = "yes")]
    pub tests: bool,
    /// Compute standardised mean differences.
    #[serde(default = "yes")]
    pub smd: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryKind {
    MeanSd,
    MedianIqr,
    Categorical,
}

/// One cell of the table.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    /// Non-missing values in this column of the table.
    pub n: usize,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q1: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LevelRow {
    pub level: String,
    pub overall: Cell,
    pub by_group: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariableRow {
    pub variable: String,
    pub summary: SummaryKind,
    /// Why this summary was used.
    pub reason: String,
    pub missing: usize,
    pub missing_by_group: Vec<usize>,
    /// Continuous variables: the summary cells. Categorical: empty text, n only.
    pub overall: Cell,
    pub by_group: Vec<Cell>,
    /// Categorical variables: one row per level.
    pub levels: Vec<LevelRow>,
    pub test: Option<TestResult>,
    /// Standardised mean difference (largest pairwise for more than two groups).
    pub smd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupInfo {
    pub label: String,
    pub n: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableOne {
    pub group: Option<String>,
    pub n: usize,
    pub groups: Vec<GroupInfo>,
    pub rows: Vec<VariableRow>,
    pub notes: Vec<String>,
}

fn numeric_label(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// Values of a column as labels (for grouping and categories); `None` when missing.
pub fn labels(c: &Column) -> Vec<Option<String>> {
    match c {
        Column::Numeric(v) => v.iter().map(|x| x.map(numeric_label)).collect(),
        Column::Categorical(v) => v.clone(),
    }
}

/// Distinct labels in a natural order (numeric order when they are all numbers).
pub fn ordered_levels(values: &[Option<String>]) -> Vec<String> {
    let mut lv: Vec<String> = values.iter().flatten().cloned().collect();
    lv.sort();
    lv.dedup();
    if lv.iter().all(|l| l.parse::<f64>().is_ok()) {
        lv.sort_by(|a, b| {
            a.parse::<f64>()
                .unwrap_or(0.0)
                .total_cmp(&b.parse::<f64>().unwrap_or(0.0))
        });
    }
    lv
}

fn decimals(v: f64) -> usize {
    let a = v.abs();
    if a >= 100.0 {
        0
    } else if a >= 10.0 {
        1
    } else if a >= 1.0 {
        2
    } else {
        3
    }
}

fn fmt(v: f64, d: usize) -> String {
    format!("{v:.d$}")
}

fn skewness(x: &[f64]) -> f64 {
    let n = x.len() as f64;
    let m = x.iter().sum::<f64>() / n;
    let m2 = x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / n;
    let m3 = x.iter().map(|v| (v - m).powi(3)).sum::<f64>() / n;
    if m2 == 0.0 {
        0.0
    } else {
        m3 / m2.powf(1.5)
    }
}

fn continuous_cell(x: &[f64], kind: SummaryKind, d: usize) -> Cell {
    if x.is_empty() {
        return Cell {
            text: "–".into(),
            ..Default::default()
        };
    }
    let n = x.len() as f64;
    let mean = x.iter().sum::<f64>() / n;
    let sd = if x.len() > 1 {
        (x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt()
    } else {
        0.0
    };
    let mut s = x.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let (q1, med, q3) = (
        quantile_sorted(&s, 0.25).unwrap_or(mean),
        quantile_sorted(&s, 0.5).unwrap_or(mean),
        quantile_sorted(&s, 0.75).unwrap_or(mean),
    );
    let text = match kind {
        SummaryKind::MedianIqr => format!("{} [{}, {}]", fmt(med, d), fmt(q1, d), fmt(q3, d)),
        _ => format!("{} ({})", fmt(mean, d), fmt(sd, d)),
    };
    Cell {
        n: x.len(),
        text,
        mean: Some(mean),
        sd: Some(sd),
        median: Some(med),
        q1: Some(q1),
        q3: Some(q3),
        ..Default::default()
    }
}

fn count_cell(count: usize, n: usize) -> Cell {
    let pct = if n == 0 {
        0.0
    } else {
        100.0 * count as f64 / n as f64
    };
    Cell {
        n,
        text: format!("{count} ({pct:.1}%)"),
        count: Some(count),
        percent: Some(pct),
        ..Default::default()
    }
}

fn smd_continuous(a: &[f64], b: &[f64]) -> Option<f64> {
    if a.len() < 2 || b.len() < 2 {
        return None;
    }
    let m = |x: &[f64]| x.iter().sum::<f64>() / x.len() as f64;
    let v = |x: &[f64]| {
        let mm = m(x);
        x.iter().map(|y| (y - mm).powi(2)).sum::<f64>() / (x.len() as f64 - 1.0)
    };
    let pooled = ((v(a) + v(b)) / 2.0).sqrt();
    if pooled == 0.0 {
        return None;
    }
    Some((m(a) - m(b)).abs() / pooled)
}

// @glassbox:begin smd_categorical
/// Yang & Dalton (2012) standardised difference for a categorical variable:
/// sqrt((p1 − p2)ᵀ S⁻¹ (p1 − p2)) over levels 2..k, S the average of the two
/// multinomial covariance matrices. Levels absent from both groups are dropped.
fn smd_categorical(p1: &[f64], p2: &[f64]) -> Option<f64> {
    let keep: Vec<usize> = (1..p1.len())
        .filter(|&i| p1[i] > 0.0 || p2[i] > 0.0)
        .collect();
    let k = keep.len();
    if k == 0 {
        return Some(0.0);
    }
    let mut s = vec![0.0; k * k];
    for (a, &i) in keep.iter().enumerate() {
        for (b, &j) in keep.iter().enumerate() {
            let cov = |p: &[f64]| {
                if i == j {
                    p[i] * (1.0 - p[i])
                } else {
                    -p[i] * p[j]
                }
            };
            s[a * k + b] = (cov(p1) + cov(p2)) / 2.0;
        }
    }
    let d: Vec<f64> = keep.iter().map(|&i| p1[i] - p2[i]).collect();
    let x = rustclinica_core::linalg::cholesky_solve(&s, &d, k).ok()?;
    let q: f64 = d.iter().zip(&x).map(|(a, b)| a * b).sum();
    Some(q.max(0.0).sqrt())
}
// @glassbox:end smd_categorical

fn max_pairwise<T>(groups: &[T], f: impl Fn(&T, &T) -> Option<f64>) -> Option<f64> {
    let mut best: Option<f64> = None;
    for i in 0..groups.len() {
        for j in i + 1..groups.len() {
            if let Some(v) = f(&groups[i], &groups[j]) {
                best = Some(best.map_or(v, |b: f64| b.max(v)));
            }
        }
    }
    best
}

/// Chi-square with a Monte Carlo p-value (2,000 permutations of the group labels
/// against the variable, fixed seed), used when expected counts are small in a
/// table larger than 2×2. Same as R's `chisq.test(simulate.p.value = TRUE)` in
/// method, not in random numbers.
fn chi_square_monte_carlo(var: &[usize], grp: &[usize], r: usize, c: usize) -> f64 {
    let stat = |g: &[usize]| {
        let mut t = vec![vec![0.0; c]; r];
        for (&v, &gg) in var.iter().zip(g) {
            t[v][gg] += 1.0;
        }
        chi_square_independence(&t, false)
            .map(|x| x.statistic)
            .unwrap_or(0.0)
    };
    let obs = stat(grp);
    let mut rng = Rng::new(0x0007_AB1E_0001);
    let mut g = grp.to_vec();
    let b = 2000;
    let mut ge = 0;
    for _ in 0..b {
        rng.shuffle(&mut g);
        if stat(&g) >= obs - 1e-12 {
            ge += 1;
        }
    }
    (1 + ge) as f64 / (b + 1) as f64
}

// @glassbox:begin table_one
/// Build Table 1 from a dataset.
pub fn table_one(d: &Dataset, spec: &TableOneSpec) -> Result<TableOne, String> {
    let mut notes = Vec::new();
    let all_rows = d.n_rows();
    let (group_of, groups): (Vec<Option<usize>>, Vec<String>) = match &spec.group {
        Some(g) => {
            let col = d.column(g).map_err(|e| e.to_string())?;
            let lab = labels(col);
            let levels = ordered_levels(&lab);
            if levels.len() < 2 {
                return Err(format!("group column '{g}' has fewer than 2 values"));
            }
            if levels.len() > 12 {
                return Err(format!(
                    "group column '{g}' has {} values; Table 1 supports at most 12 groups",
                    levels.len()
                ));
            }
            let idx = lab
                .iter()
                .map(|l| l.as_ref().and_then(|l| levels.iter().position(|v| v == l)))
                .collect();
            (idx, levels)
        }
        None => (vec![Some(0); all_rows], vec![]),
    };
    let rows_in: Vec<usize> = (0..all_rows).filter(|&i| group_of[i].is_some()).collect();
    let dropped = all_rows - rows_in.len();
    if dropped > 0 {
        notes.push(format!(
            "{dropped} row(s) with a missing group value are not included."
        ));
    }
    let k = groups.len().max(1);
    let gi: Vec<usize> = rows_in.iter().map(|&i| group_of[i].unwrap_or(0)).collect();
    let group_n: Vec<usize> = (0..k)
        .map(|g| gi.iter().filter(|&&x| x == g).count())
        .collect();
    let grouped = spec.group.is_some();

    let variables: Vec<String> = if spec.variables.is_empty() {
        d.names()
            .iter()
            .filter(|n| Some(*n) != spec.group.as_ref() && !spec.exclude.contains(n))
            .cloned()
            .collect()
    } else {
        spec.variables.clone()
    };
    let mut rows = Vec::new();
    for name in &variables {
        if Some(name) == spec.group.as_ref() {
            continue;
        }
        let col = d.column(name).map_err(|e| e.to_string())?;
        let numeric: Option<Vec<Option<f64>>> = match col {
            Column::Numeric(v) => {
                let mut distinct: Vec<f64> = v.iter().flatten().copied().collect();
                distinct.sort_by(|a, b| a.total_cmp(b));
                distinct.dedup();
                (distinct.len() > 2).then(|| rows_in.iter().map(|&i| v[i]).collect())
            }
            Column::Categorical(_) => None,
        };
        let missing_by_group: Vec<usize> = (0..k)
            .map(|g| {
                rows_in
                    .iter()
                    .zip(&gi)
                    .filter(|(&i, &gg)| gg == g && col.is_missing(i))
                    .count()
            })
            .collect();
        let missing = missing_by_group.iter().sum();
        if let Some(vals) = numeric {
            let per: Vec<Vec<f64>> = (0..k)
                .map(|g| {
                    vals.iter()
                        .zip(&gi)
                        .filter(|(_, &gg)| gg == g)
                        .filter_map(|(v, _)| *v)
                        .collect()
                })
                .collect();
            let all: Vec<f64> = per.iter().flatten().copied().collect();
            let skew = if all.len() > 2 { skewness(&all) } else { 0.0 };
            let (kind, reason) = if spec.nonnormal.contains(name) {
                (SummaryKind::MedianIqr, "median [IQR] requested".to_string())
            } else if spec.normal.contains(name) {
                (SummaryKind::MeanSd, "mean (SD) requested".to_string())
            } else if skew.abs() > 1.0 {
                (
                    SummaryKind::MedianIqr,
                    format!("skewness {skew:.2} (|skewness| > 1): median [IQR]"),
                )
            } else {
                (
                    SummaryKind::MeanSd,
                    format!("skewness {skew:.2} (|skewness| ≤ 1): mean (SD)"),
                )
            };
            let mut sorted = all.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let d = decimals(quantile_sorted(&sorted, 0.5).unwrap_or(0.0));
            let test = if grouped && spec.tests && per.iter().all(|g| g.len() >= 2) {
                match (kind, k) {
                    (SummaryKind::MedianIqr, 2) => mann_whitney(&per[0], &per[1]).ok(),
                    (SummaryKind::MedianIqr, _) => kruskal_wallis(&per).ok(),
                    (_, 2) => two_sample_t(&per[0], &per[1], false).ok(),
                    _ => welch_anova(&per).ok(),
                }
            } else {
                None
            };
            rows.push(VariableRow {
                variable: name.clone(),
                summary: kind,
                reason,
                missing,
                missing_by_group,
                overall: continuous_cell(&all, kind, d),
                by_group: if grouped {
                    per.iter().map(|g| continuous_cell(g, kind, d)).collect()
                } else {
                    vec![]
                },
                levels: vec![],
                test,
                smd: if grouped && spec.smd {
                    max_pairwise(&per, |a, b| smd_continuous(a, b))
                } else {
                    None
                },
            });
        } else {
            let lab = labels(col);
            let vals: Vec<Option<String>> = rows_in.iter().map(|&i| lab[i].clone()).collect();
            let levels = ordered_levels(&vals);
            if levels.len() > 50 {
                notes.push(format!(
                    "'{name}' has {} distinct values and was left out (identifier or free text?).",
                    levels.len()
                ));
                continue;
            }
            let lvl: Vec<Option<usize>> = vals
                .iter()
                .map(|v| v.as_ref().and_then(|v| levels.iter().position(|l| l == v)))
                .collect();
            let counts: Vec<Vec<usize>> = (0..levels.len())
                .map(|l| {
                    (0..k)
                        .map(|g| {
                            lvl.iter()
                                .zip(&gi)
                                .filter(|(v, &gg)| **v == Some(l) && gg == g)
                                .count()
                        })
                        .collect()
                })
                .collect();
            let present_g: Vec<usize> = (0..k).map(|g| group_n[g] - missing_by_group[g]).collect();
            let present: usize = present_g.iter().sum();
            let level_rows = levels
                .iter()
                .enumerate()
                .map(|(l, name)| LevelRow {
                    level: name.clone(),
                    overall: count_cell(counts[l].iter().sum(), present),
                    by_group: if grouped {
                        (0..k)
                            .map(|g| count_cell(counts[l][g], present_g[g]))
                            .collect()
                    } else {
                        vec![]
                    },
                })
                .collect();
            let test = if grouped && spec.tests && levels.len() >= 2 {
                let table: Vec<Vec<f64>> = counts
                    .iter()
                    .map(|r| r.iter().map(|&c| c as f64).collect())
                    .collect();
                // Drop all-zero rows/columns cannot happen for levels; groups may be empty for this variable.
                let chi = chi_square_independence(&table, true).ok();
                match chi {
                    Some(c)
                        if levels.len() == 2
                            && k == 2
                            && c.notes.iter().any(|n| n.contains("below 5")) =>
                    {
                        fisher_exact(
                            counts[0][0] as u64,
                            counts[0][1] as u64,
                            counts[1][0] as u64,
                            counts[1][1] as u64,
                        )
                        .ok()
                        .map(|mut f| {
                            f.notes.insert(
                                0,
                                "Fisher's exact test used because an expected count is below 5."
                                    .into(),
                            );
                            f
                        })
                    }
                    Some(mut c) if c.notes.iter().any(|n| n.contains("below 5")) => {
                        let v: Vec<usize> = lvl.iter().map(|x| x.unwrap_or(usize::MAX)).collect();
                        let pairs: Vec<(usize, usize)> = v
                            .iter()
                            .zip(&gi)
                            .filter(|(v, _)| **v != usize::MAX)
                            .map(|(v, g)| (*v, *g))
                            .collect();
                        let (vv, gg): (Vec<usize>, Vec<usize>) = pairs.into_iter().unzip();
                        c.p_value = chi_square_monte_carlo(&vv, &gg, levels.len(), k);
                        c.test = "Chi-square test with Monte Carlo p-value".into();
                        c.notes.push("p-value from 2,000 permutations of the group labels (fixed seed), because expected counts are small.".into());
                        Some(c)
                    }
                    other => other,
                }
            } else {
                None
            };
            let smd = if grouped && spec.smd {
                let props: Vec<Vec<f64>> = (0..k)
                    .map(|g| {
                        (0..levels.len())
                            .map(|l| {
                                if present_g[g] == 0 {
                                    0.0
                                } else {
                                    counts[l][g] as f64 / present_g[g] as f64
                                }
                            })
                            .collect()
                    })
                    .collect();
                max_pairwise(&props, |a, b| smd_categorical(a, b))
            } else {
                None
            };
            rows.push(VariableRow {
                variable: name.clone(),
                summary: SummaryKind::Categorical,
                reason: if matches!(col, Column::Numeric(_)) {
                    "numeric with two values: shown as categories, n (%)".into()
                } else {
                    "categorical: n (%) of non-missing values".into()
                },
                missing,
                missing_by_group,
                overall: Cell {
                    n: present,
                    ..Default::default()
                },
                by_group: if grouped {
                    present_g
                        .iter()
                        .map(|&n| Cell {
                            n,
                            ..Default::default()
                        })
                        .collect()
                } else {
                    vec![]
                },
                levels: level_rows,
                test,
                smd,
            });
        }
    }
    if grouped && spec.tests {
        notes.push("p-values are descriptive. In a randomised trial, baseline differences are due to chance by design and should not be tested (CONSORT).".into());
    }
    if grouped && k > 2 && spec.smd {
        notes.push("With more than two groups, the SMD shown is the largest pairwise SMD.".into());
    }
    Ok(TableOne {
        group: spec.group.clone(),
        n: rows_in.len(),
        groups: groups
            .iter()
            .zip(&group_n)
            .map(|(l, n)| GroupInfo {
                label: l.clone(),
                n: *n,
            })
            .collect(),
        rows,
        notes,
    })
}
// @glassbox:end table_one

/// Format a p-value for a table: "<0.001" or three decimals.
pub fn format_p(p: f64) -> String {
    if p < 0.001 {
        "<0.001".into()
    } else {
        format!("{p:.3}")
    }
}

/// Output formats for Table 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableFormat {
    Markdown,
    /// A standalone HTML table (pastes into Word and Google Docs with its layout).
    Html,
    /// A LaTeX `tabular` using booktabs rules.
    Latex,
    /// Comma-separated values, one row per variable or level.
    Csv,
}

/// Table 1 as a header and rows of plain-text cells; `indent` marks level rows.
fn grid(t: &TableOne) -> (Vec<String>, Vec<(bool, Vec<String>)>) {
    let grouped = !t.groups.is_empty();
    let has_test = t.rows.iter().any(|r| r.test.is_some());
    let has_smd = t.rows.iter().any(|r| r.smd.is_some());
    let mut head = vec![
        "Characteristic".to_string(),
        format!("Overall (n = {})", t.n),
    ];
    for g in &t.groups {
        head.push(format!(
            "{} = {} (n = {})",
            t.group.clone().unwrap_or_default(),
            g.label,
            g.n
        ));
    }
    if has_test {
        head.push("p".into());
    }
    if has_smd {
        head.push("SMD".into());
    }
    head.push("Missing".into());
    let mut rows = Vec::new();
    for r in &t.rows {
        let label = match r.summary {
            SummaryKind::MeanSd => format!("{}, mean (SD)", r.variable),
            SummaryKind::MedianIqr => format!("{}, median [IQR]", r.variable),
            SummaryKind::Categorical => format!("{}, n (%)", r.variable),
        };
        let mut cells = vec![label, r.overall.text.clone()];
        if grouped {
            cells.extend(r.by_group.iter().map(|c| c.text.clone()));
        }
        if has_test {
            cells.push(
                r.test
                    .as_ref()
                    .map(|x| format_p(x.p_value))
                    .unwrap_or_default(),
            );
        }
        if has_smd {
            cells.push(r.smd.map(|v| format!("{v:.3}")).unwrap_or_default());
        }
        cells.push(if r.missing > 0 {
            r.missing.to_string()
        } else {
            String::new()
        });
        rows.push((false, cells));
        for l in &r.levels {
            let mut cells = vec![l.level.clone(), l.overall.text.clone()];
            if grouped {
                cells.extend(l.by_group.iter().map(|c| c.text.clone()));
            }
            cells.extend(
                std::iter::repeat(String::new()).take(has_test as usize + has_smd as usize + 1),
            );
            rows.push((true, cells));
        }
    }
    (head, rows)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn latex_escape(s: &str) -> String {
    let mut o = String::new();
    for ch in s.chars() {
        match ch {
            '\\' => o.push_str("\\textbackslash{}"),
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
                o.push('\\');
                o.push(ch);
            }
            '~' => o.push_str("\\textasciitilde{}"),
            '^' => o.push_str("\\textasciicircum{}"),
            '<' => o.push_str("\\textless{}"),
            '>' => o.push_str("\\textgreater{}"),
            '–' => o.push_str("--"),
            '−' => o.push_str("$-$"),
            _ => o.push(ch),
        }
    }
    o
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Render Table 1 in any [`TableFormat`].
pub fn render(t: &TableOne, format: TableFormat) -> String {
    let (head, rows) = grid(t);
    render_grid(&head, &rows, &t.notes, "Baseline characteristics", format)
}

/// Render any table (header, rows with an indent flag, notes) in a [`TableFormat`].
pub fn render_grid(
    head: &[String],
    rows: &[(bool, Vec<String>)],
    notes: &[String],
    caption: &str,
    format: TableFormat,
) -> String {
    let mut out = String::new();
    match format {
        TableFormat::Markdown => {
            out.push_str(&format!(
                "| {} |\n|{}|\n",
                head.join(" | "),
                vec!["---"; head.len()].join("|")
            ));
            for (indent, cells) in rows {
                let mut c = cells.clone();
                if *indent {
                    c[0] = format!("&nbsp;&nbsp;{}", c[0]);
                }
                out.push_str(&format!("| {} |\n", c.join(" | ")));
            }
            for n in notes {
                out.push_str(&format!("\n{n}\n"));
            }
        }
        TableFormat::Html => {
            out.push_str("<table style=\"border-collapse:collapse;font-family:Arial,Helvetica,sans-serif;font-size:10pt\">\n<thead><tr>");
            for (i, h) in head.iter().enumerate() {
                let align = if i == 0 { "left" } else { "center" };
                out.push_str(&format!("<th style=\"border-top:1.5px solid #000;border-bottom:1px solid #000;padding:3px 8px;text-align:{align}\">{}</th>", html_escape(h)));
            }
            out.push_str("</tr></thead>\n<tbody>\n");
            let last = rows.len().saturating_sub(1);
            for (k, (indent, cells)) in rows.iter().enumerate() {
                out.push_str("<tr>");
                for (i, c) in cells.iter().enumerate() {
                    let bottom = if k == last {
                        "border-bottom:1.5px solid #000;"
                    } else {
                        ""
                    };
                    let pad = if i == 0 && *indent {
                        "padding:2px 8px 2px 22px;"
                    } else {
                        "padding:2px 8px;"
                    };
                    let align = if i == 0 { "left" } else { "center" };
                    out.push_str(&format!(
                        "<td style=\"{bottom}{pad}text-align:{align}\">{}</td>",
                        html_escape(c)
                    ));
                }
                out.push_str("</tr>\n");
            }
            out.push_str("</tbody>\n</table>\n");
            for n in notes {
                out.push_str(&format!("<p style=\"font-family:Arial,Helvetica,sans-serif;font-size:9pt;margin:4px 0\">{}</p>\n", html_escape(n)));
            }
        }
        TableFormat::Latex => {
            out.push_str("% Requires \\usepackage{booktabs}\n\\begin{table}[ht]\n\\centering\n");
            out.push_str(&format!("\\caption{{{}}}\n", latex_escape(caption)));
            out.push_str(&format!(
                "\\begin{{tabular}}{{l{}}}\n\\toprule\n",
                "c".repeat(head.len() - 1)
            ));
            let h: Vec<String> = head.iter().map(|x| latex_escape(x)).collect();
            out.push_str(&format!("{} \\\\\n\\midrule\n", h.join(" & ")));
            for (indent, cells) in rows {
                let mut c: Vec<String> = cells.iter().map(|x| latex_escape(x)).collect();
                if *indent {
                    c[0] = format!("\\quad {}", c[0]);
                }
                out.push_str(&format!("{} \\\\\n", c.join(" & ")));
            }
            out.push_str("\\bottomrule\n\\end{tabular}\n");
            if !notes.is_empty() {
                let n: Vec<String> = notes.iter().map(|x| latex_escape(x)).collect();
                out.push_str(&format!("\\par\\smallskip\\footnotesize {}\n", n.join(" ")));
            }
            out.push_str("\\end{table}\n");
        }
        TableFormat::Csv => {
            let h: Vec<String> = head.iter().map(|x| csv_field(x)).collect();
            out.push_str(&format!("{}\n", h.join(",")));
            for (indent, cells) in rows {
                let mut c = cells.clone();
                if *indent {
                    c[0] = format!("  {}", c[0]);
                }
                let c: Vec<String> = c.iter().map(|x| csv_field(x)).collect();
                out.push_str(&format!("{}\n", c.join(",")));
            }
        }
    }
    out
}

/// Render Table 1 as a Markdown table (for reports and the command line).
pub fn to_markdown(t: &TableOne) -> String {
    render(t, TableFormat::Markdown)
}

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("table_one.rs");

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Dataset {
        let n = 40;
        let g: Vec<Option<f64>> = (0..n).map(|i| Some((i % 2) as f64)).collect();
        let age: Vec<Option<f64>> = (0..n)
            .map(|i| {
                if i == 3 {
                    None
                } else {
                    Some(50.0 + (i as f64) * 0.7 + (i % 2) as f64 * 5.0)
                }
            })
            .collect();
        let lactate: Vec<Option<f64>> = (0..n)
            .map(|i| {
                Some(if i % 7 == 0 {
                    9.0 + i as f64
                } else {
                    1.0 + (i % 5) as f64 * 0.2
                })
            })
            .collect();
        let sex: Vec<Option<String>> = (0..n)
            .map(|i| Some(if i % 3 == 0 { "F" } else { "M" }.to_string()))
            .collect();
        Dataset::new(
            vec![
                "outcome".into(),
                "age".into(),
                "lactate".into(),
                "sex".into(),
            ],
            vec![
                Column::Numeric(g),
                Column::Numeric(age),
                Column::Numeric(lactate),
                Column::Categorical(sex),
            ],
            (0..n).collect(),
        )
        .unwrap()
    }

    #[test]
    fn grouped_table() {
        let t = table_one(
            &data(),
            &TableOneSpec {
                group: Some("outcome".into()),
                variables: vec![],
                exclude: vec![],
                nonnormal: vec![],
                normal: vec![],
                tests: true,
                smd: true,
            },
        )
        .unwrap();
        assert_eq!(t.n, 40);
        assert_eq!(t.groups.len(), 2);
        assert_eq!(t.groups[0].label, "0");
        let age = &t.rows[0];
        assert_eq!(age.summary, SummaryKind::MeanSd);
        assert_eq!(age.missing, 1);
        assert!(age.test.as_ref().unwrap().test.contains("Welch"));
        let lac = &t.rows[1];
        assert_eq!(lac.summary, SummaryKind::MedianIqr, "{}", lac.reason);
        assert!(lac.test.as_ref().unwrap().test.contains("Mann"));
        let sex = &t.rows[2];
        assert_eq!(sex.summary, SummaryKind::Categorical);
        assert_eq!(sex.levels.len(), 2);
        assert_eq!(sex.levels[0].overall.count, Some(14));
        assert!(sex.smd.is_some());
    }

    #[test]
    fn publication_formats() {
        let spec = TableOneSpec {
            group: Some("outcome".into()),
            variables: vec![],
            exclude: vec![],
            nonnormal: vec![],
            normal: vec![],
            tests: true,
            smd: true,
        };
        let t = table_one(&data(), &spec).unwrap();
        let md = render(&t, TableFormat::Markdown);
        assert!(md.starts_with("| Characteristic | Overall (n = 40) |"));
        assert!(md.contains("| &nbsp;&nbsp;F |"));
        let tex = render(&t, TableFormat::Latex);
        assert!(tex.contains("\\toprule") && tex.contains("\\bottomrule"));
        assert!(tex.contains("sex, n (\\%)"), "percent signs are escaped");
        assert!(tex.contains("\\quad F"));
        let csv = render(&t, TableFormat::Csv);
        let first = csv.lines().nth(1).unwrap();
        assert!(
            first.starts_with("\"age, mean (SD)\","),
            "fields with commas are quoted: {first}"
        );
        assert_eq!(csv.lines().count(), 1 + t.rows.len() + 2);
        let html = render(&t, TableFormat::Html);
        assert!(html.starts_with("<table") && html.contains("padding:2px 8px 2px 22px"));
        assert_eq!(html.matches("<tr>").count(), 1 + t.rows.len() + 2);
    }

    #[test]
    fn categorical_smd_matches_binary_formula() {
        // For two levels, Yang–Dalton reduces to (p1 − p2) / sqrt((p1q1 + p2q2)/2).
        let (a, b) = (0.3, 0.5);
        let want = (a - b) / ((a * (1.0 - a) + b * (1.0 - b)) / 2.0_f64).sqrt();
        let got = smd_categorical(&[1.0 - a, a], &[1.0 - b, b]).unwrap();
        assert!((got - want.abs()).abs() < 1e-12);
    }
}
