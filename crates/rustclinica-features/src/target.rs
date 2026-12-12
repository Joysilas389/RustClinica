//! Outcome extraction.

use rustclinica_core::{Column, Dataset, Error, Result};

/// Convert the target column to 0/1. A cell is positive when its text equals
/// `positive_label`, or, for numeric columns, when it equals the label parsed as a number.
/// Missing targets are an error: they must be excluded during cleaning.
pub fn binary_target(d: &Dataset, target: &str, positive_label: &str) -> Result<Vec<f64>> {
    let col = d.column(target)?;
    let num_label: Option<f64> = positive_label.trim().parse().ok();
    let mut y = Vec::with_capacity(d.n_rows());
    for i in 0..d.n_rows() {
        let pos = match col {
            Column::Numeric(v) => match v[i] {
                Some(x) => num_label.map(|l| x == l).unwrap_or(false),
                None => {
                    return Err(Error::InsufficientData(format!(
                        "target missing in source row {}",
                        d.row_ids()[i]
                    )))
                }
            },
            Column::Categorical(v) => match &v[i] {
                Some(s) => s == positive_label,
                None => {
                    return Err(Error::InsufficientData(format!(
                        "target missing in source row {}",
                        d.row_ids()[i]
                    )))
                }
            },
        };
        y.push(if pos { 1.0 } else { 0.0 });
    }
    let n_pos = y.iter().filter(|&&v| v == 1.0).count();
    if n_pos == 0 || n_pos == y.len() {
        return Err(Error::InsufficientData(format!(
            "target '{target}' has only one class for positive label '{positive_label}'"
        )));
    }
    Ok(y)
}
