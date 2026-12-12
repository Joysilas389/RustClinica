//! Dataset profiling for the Data Studio.

use crate::stats::{mean, present_sorted, quantile_sorted, sd};
use rustclinica_core::{Column, ColumnKind, Dataset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Profile of a single column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnProfile {
    pub name: String,
    pub kind: ColumnKind,
    pub n: usize,
    pub missing: usize,
    pub missing_pct: f64,
    pub unique: usize,
    pub mean: Option<f64>,
    pub sd: Option<f64>,
    pub min: Option<f64>,
    pub q1: Option<f64>,
    pub median: Option<f64>,
    pub q3: Option<f64>,
    pub max: Option<f64>,
    /// Most frequent categories (value, count), at most 10.
    pub top_values: Vec<(String, usize)>,
    /// Histogram for numeric columns: (bin start, bin end, count), 12 equal-width bins.
    pub histogram: Vec<(f64, f64, usize)>,
}

/// Profile of a whole dataset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetProfile {
    pub rows: usize,
    pub columns: usize,
    pub missing_cells: usize,
    pub column_profiles: Vec<ColumnProfile>,
    /// First rows for preview: original row id followed by cell values as text.
    pub preview: Vec<(usize, Vec<String>)>,
}

/// Compute a profile of every column.
pub fn profile_dataset(d: &Dataset) -> DatasetProfile {
    let column_profiles: Vec<ColumnProfile> = d
        .names()
        .iter()
        .zip(d.columns())
        .map(|(n, c)| profile_column(n, c))
        .collect();
    let preview = (0..d.n_rows().min(25))
        .map(|i| {
            (
                d.row_ids()[i],
                d.row(i).iter().map(|v| v.to_string()).collect(),
            )
        })
        .collect();
    DatasetProfile {
        rows: d.n_rows(),
        columns: d.n_cols(),
        missing_cells: column_profiles.iter().map(|p| p.missing).sum(),
        column_profiles,
        preview,
    }
}

fn profile_column(name: &str, c: &Column) -> ColumnProfile {
    let n = c.len();
    let missing = c.missing_count();
    let mut p = ColumnProfile {
        name: name.into(),
        kind: c.kind(),
        n,
        missing,
        missing_pct: if n == 0 {
            0.0
        } else {
            100.0 * missing as f64 / n as f64
        },
        unique: 0,
        mean: None,
        sd: None,
        min: None,
        q1: None,
        median: None,
        q3: None,
        max: None,
        top_values: vec![],
        histogram: vec![],
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    match c {
        Column::Numeric(v) => {
            let s = present_sorted(v);
            p.mean = mean(&s);
            p.sd = sd(&s);
            p.min = s.first().copied();
            p.max = s.last().copied();
            p.q1 = quantile_sorted(&s, 0.25);
            p.median = quantile_sorted(&s, 0.5);
            p.q3 = quantile_sorted(&s, 0.75);
            for x in &s {
                *counts.entry(x.to_string()).or_default() += 1;
            }
            if let (Some(lo), Some(hi)) = (p.min, p.max) {
                let bins = 12;
                let w = if hi > lo {
                    (hi - lo) / bins as f64
                } else {
                    1.0
                };
                let mut h = vec![0usize; bins];
                for x in &s {
                    let b = (((x - lo) / w) as usize).min(bins - 1);
                    h[b] += 1;
                }
                p.histogram = h
                    .into_iter()
                    .enumerate()
                    .map(|(i, k)| (lo + i as f64 * w, lo + (i + 1) as f64 * w, k))
                    .collect();
            }
        }
        Column::Categorical(v) => {
            for x in v.iter().flatten() {
                *counts.entry(x.clone()).or_default() += 1;
            }
        }
    }
    p.unique = counts.len();
    if c.kind() == ColumnKind::Categorical || p.unique <= 10 {
        let mut top: Vec<(String, usize)> = counts.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        top.truncate(10);
        p.top_values = top;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_csv, IngestOptions};

    #[test]
    fn profiles_columns() {
        let (d, _) =
            read_csv("hr,sex\n60,F\n80,M\n,F\n100,F\n", &IngestOptions::default()).unwrap();
        let p = profile_dataset(&d);
        let hr = &p.column_profiles[0];
        assert_eq!(hr.missing, 1);
        assert_eq!(hr.mean, Some(80.0));
        assert_eq!(hr.median, Some(80.0));
        assert_eq!(hr.histogram.iter().map(|b| b.2).sum::<usize>(), 3);
        let sex = &p.column_profiles[1];
        assert_eq!(sex.top_values[0], ("F".to_string(), 3));
    }
}
