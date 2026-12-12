//! Columnar dataset contract.
//!
//! A [`Dataset`] is an ordered set of named, typed columns plus a `row_ids` vector.
//! `row_ids[i]` is the 1-based row number of row `i` in the *original* imported file,
//! so lineage back to source data (Layer 1) survives every filter and transformation.
//!
//! Datasets are values: operations return new datasets and never mutate their inputs.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};

/// The logical type of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnKind {
    Numeric,
    Categorical,
}

/// A column of values. `None` is an explicit missing value; it is never conflated
/// with zero or an empty string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "values", rename_all = "snake_case")]
pub enum Column {
    Numeric(Vec<Option<f64>>),
    Categorical(Vec<Option<String>>),
}

/// A single cell value, used for lineage records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Text(String),
    Missing,
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Number(x) => write!(f, "{x}"),
            Value::Text(s) => write!(f, "{s}"),
            Value::Missing => write!(f, "<missing>"),
        }
    }
}

impl Column {
    pub fn len(&self) -> usize {
        match self {
            Column::Numeric(v) => v.len(),
            Column::Categorical(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn kind(&self) -> ColumnKind {
        match self {
            Column::Numeric(_) => ColumnKind::Numeric,
            Column::Categorical(_) => ColumnKind::Categorical,
        }
    }
    pub fn value(&self, i: usize) -> Value {
        match self {
            Column::Numeric(v) => v[i].map(Value::Number).unwrap_or(Value::Missing),
            Column::Categorical(v) => v[i].clone().map(Value::Text).unwrap_or(Value::Missing),
        }
    }
    pub fn is_missing(&self, i: usize) -> bool {
        match self {
            Column::Numeric(v) => v[i].is_none(),
            Column::Categorical(v) => v[i].is_none(),
        }
    }
    pub fn missing_count(&self) -> usize {
        (0..self.len()).filter(|&i| self.is_missing(i)).count()
    }
    /// Select rows by index, in the given order.
    pub fn take(&self, idx: &[usize]) -> Column {
        match self {
            Column::Numeric(v) => Column::Numeric(idx.iter().map(|&i| v[i]).collect()),
            Column::Categorical(v) => {
                Column::Categorical(idx.iter().map(|&i| v[i].clone()).collect())
            }
        }
    }
    pub fn as_numeric(&self) -> Option<&[Option<f64>]> {
        match self {
            Column::Numeric(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_categorical(&self) -> Option<&[Option<String>]> {
        match self {
            Column::Categorical(v) => Some(v),
            _ => None,
        }
    }
}

/// An immutable, columnar table with source-row lineage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dataset {
    names: Vec<String>,
    columns: Vec<Column>,
    row_ids: Vec<usize>,
}

impl Dataset {
    /// Build a dataset. All columns must have the same length and names must be unique.
    pub fn new(names: Vec<String>, columns: Vec<Column>, row_ids: Vec<usize>) -> Result<Self> {
        if names.len() != columns.len() {
            return Err(Error::Ingestion("column name/column count mismatch".into()));
        }
        for (n, c) in names.iter().zip(&columns) {
            if c.len() != row_ids.len() {
                return Err(Error::Ingestion(format!(
                    "column '{n}' has {} rows, expected {}",
                    c.len(),
                    row_ids.len()
                )));
            }
        }
        let mut seen = std::collections::HashSet::new();
        for n in &names {
            if !seen.insert(n) {
                return Err(Error::Ingestion(format!("duplicate column name '{n}'")));
            }
        }
        Ok(Self {
            names,
            columns,
            row_ids,
        })
    }

    pub fn n_rows(&self) -> usize {
        self.row_ids.len()
    }
    pub fn n_cols(&self) -> usize {
        self.names.len()
    }
    pub fn names(&self) -> &[String] {
        &self.names
    }
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }
    pub fn row_ids(&self) -> &[usize] {
        &self.row_ids
    }
    pub fn index_of(&self, name: &str) -> Result<usize> {
        self.names
            .iter()
            .position(|n| n == name)
            .ok_or_else(|| Error::UnknownColumn(name.to_string()))
    }
    pub fn column(&self, name: &str) -> Result<&Column> {
        Ok(&self.columns[self.index_of(name)?])
    }
    /// Return a new dataset containing only the given row indices (positions, not row ids).
    pub fn take_rows(&self, idx: &[usize]) -> Dataset {
        Dataset {
            names: self.names.clone(),
            columns: self.columns.iter().map(|c| c.take(idx)).collect(),
            row_ids: idx.iter().map(|&i| self.row_ids[i]).collect(),
        }
    }
    /// Return a new dataset with one column replaced.
    pub fn with_column(&self, name: &str, col: Column) -> Result<Dataset> {
        if col.len() != self.n_rows() {
            return Err(Error::Config(format!(
                "replacement column '{name}' has wrong length"
            )));
        }
        let mut out = self.clone();
        match self.names.iter().position(|n| n == name) {
            Some(i) => out.columns[i] = col,
            None => {
                out.names.push(name.to_string());
                out.columns.push(col);
            }
        }
        Ok(out)
    }
    /// Return a new dataset without the named column.
    pub fn without_column(&self, name: &str) -> Result<Dataset> {
        let i = self.index_of(name)?;
        let mut out = self.clone();
        out.names.remove(i);
        out.columns.remove(i);
        Ok(out)
    }
    /// The row as a vector of values (used by duplicate detection and previews).
    pub fn row(&self, i: usize) -> Vec<Value> {
        self.columns.iter().map(|c| c.value(i)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds() -> Dataset {
        Dataset::new(
            vec!["a".into(), "b".into()],
            vec![
                Column::Numeric(vec![Some(1.0), None, Some(3.0)]),
                Column::Categorical(vec![Some("x".into()), Some("y".into()), None]),
            ],
            vec![1, 2, 3],
        )
        .unwrap()
    }

    #[test]
    fn take_rows_preserves_lineage() {
        let d = ds().take_rows(&[2, 0]);
        assert_eq!(d.row_ids(), &[3, 1]);
        assert_eq!(d.column("a").unwrap().value(0), Value::Number(3.0));
    }

    #[test]
    fn rejects_ragged_columns() {
        let r = Dataset::new(
            vec!["a".into()],
            vec![Column::Numeric(vec![Some(1.0)])],
            vec![1, 2],
        );
        assert!(r.is_err());
    }

    #[test]
    fn rejects_duplicate_names() {
        let r = Dataset::new(
            vec!["a".into(), "a".into()],
            vec![Column::Numeric(vec![]), Column::Numeric(vec![])],
            vec![],
        );
        assert!(r.is_err());
    }

    #[test]
    fn missing_is_counted() {
        assert_eq!(ds().column("a").unwrap().missing_count(), 1);
    }
}
