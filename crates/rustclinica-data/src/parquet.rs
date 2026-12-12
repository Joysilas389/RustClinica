//! Apache Parquet ingestion (and a small writer used for conversion and tests).
//!
//! Flat Parquet schemas are supported: every top-level primitive column becomes a
//! [`Column`]. Integer, floating-point and decimal columns become numeric; strings,
//! booleans, dates and timestamps become categorical (their text form). Nulls are
//! explicit missing values. Nested columns (groups, lists, maps) are rejected with a
//! clear error. Supported compression codecs: uncompressed, Snappy, GZIP, LZ4 and
//! Brotli. Zstandard is not supported in any build yet: its C library does not compile
//! for the WebAssembly target, and native and browser builds must read the same files.

use bytes::Bytes;
use parquet::basic::{ConvertedType, Repetition, Type as PhysicalType};
use parquet::data_type::{ByteArray, ByteArrayType, DoubleType};
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::file::writer::SerializedFileWriter;
use parquet::record::Field;
use parquet::schema::types::Type;
use rustclinica_core::{Column, Dataset, Error, Result};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use std::sync::Arc;

const SOURCE: &str = include_str!("parquet.rs");

/// A cell as read from Parquet, before column typing.
enum Cell {
    Missing,
    Number(f64),
    Text(String),
}

// @glassbox:begin field_to_cell
fn field_to_cell(f: &Field) -> std::result::Result<Cell, String> {
    Ok(match f {
        Field::Null => Cell::Missing,
        Field::Byte(v) => Cell::Number(*v as f64),
        Field::Short(v) => Cell::Number(*v as f64),
        Field::Int(v) => Cell::Number(*v as f64),
        Field::Long(v) => Cell::Number(*v as f64),
        Field::UByte(v) => Cell::Number(*v as f64),
        Field::UShort(v) => Cell::Number(*v as f64),
        Field::UInt(v) => Cell::Number(*v as f64),
        Field::ULong(v) => Cell::Number(*v as f64),
        Field::Float16(v) => Cell::Number(f64::from(*v)),
        Field::Float(v) => Cell::Number(*v as f64),
        Field::Double(v) => Cell::Number(*v),
        Field::Decimal(_) => match f.to_string().parse::<f64>() {
            Ok(x) => Cell::Number(x),
            Err(_) => Cell::Text(f.to_string()),
        },
        Field::Str(s) => Cell::Text(s.clone()),
        Field::Bool(b) => Cell::Text(b.to_string()),
        Field::Date(_)
        | Field::TimeMillis(_)
        | Field::TimeMicros(_)
        | Field::TimestampMillis(_)
        | Field::TimestampMicros(_) => Cell::Text(f.to_string()),
        Field::Bytes(b) => match std::str::from_utf8(b.data()) {
            Ok(s) => Cell::Text(s.to_string()),
            Err(_) => return Err("binary (non-UTF-8) values are not supported".into()),
        },
        Field::Group(_) | Field::ListInternal(_) | Field::MapInternal(_) => {
            return Err("nested columns (groups, lists, maps) are not supported".into())
        }
    })
}
// @glassbox:end field_to_cell

/// Parse Parquet bytes into a [`Dataset`] (Layer 1) plus its GlassBox record.
/// Row ids are 1-based row positions in the file.
pub fn read_parquet(bytes: &[u8]) -> Result<(Dataset, StepRecord)> {
    let mut step = StepBuilder::begin("ingest", "ingestion", "Import Parquet dataset")
        .purpose("Load the original observations exactly as stored, recording how each column was typed.")
        .method("Rows are read with the Apache Parquet record reader. Integer, floating-point and decimal values become numeric; strings, booleans, dates and timestamps become categorical text. Parquet nulls become explicit missing values. A column is numeric only if every non-null value is numeric and finite.")
        .implementation(Implementation::new("rustclinica_data::parquet::field_to_cell", "crates/rustclinica-data/src/parquet.rs", SOURCE))
        .parameters(serde_json::json!({ "format": "parquet", "supported_codecs": ["uncompressed", "snappy", "gzip", "lz4", "brotli"] }))
        .input(0, 0, &format!("{} bytes of Parquet", bytes.len()));
    let reader = SerializedFileReader::new(Bytes::copy_from_slice(bytes))
        .map_err(|e| Error::Ingestion(format!("not a readable Parquet file: {e}")))?;
    let schema = reader.metadata().file_metadata().schema_descr_ptr();
    let names: Vec<String> = schema
        .root_schema()
        .get_fields()
        .iter()
        .map(|f| f.name().to_string())
        .collect();
    if names.is_empty() {
        return Err(Error::Ingestion("Parquet file has no columns".into()));
    }
    let mut cells: Vec<Vec<Cell>> = (0..names.len()).map(|_| Vec::new()).collect();
    let rows = reader
        .get_row_iter(None)
        .map_err(|e| Error::Ingestion(e.to_string()))?;
    let mut n = 0usize;
    for row in rows {
        let row = row.map_err(|e| Error::Ingestion(format!("row {}: {e}", n + 1)))?;
        for (j, (name, field)) in row.get_column_iter().enumerate() {
            let cell = field_to_cell(field)
                .map_err(|e| Error::Ingestion(format!("column '{name}': {e}")))?;
            cells[j].push(cell);
        }
        n += 1;
    }
    if n == 0 {
        return Err(Error::Ingestion("dataset has no data rows".into()));
    }
    let columns: Vec<Column> = cells
        .into_iter()
        .map(|col| {
            if col.iter().all(|c| {
                matches!(c, Cell::Missing) || matches!(c, Cell::Number(x) if x.is_finite())
            }) {
                Column::Numeric(
                    col.into_iter()
                        .map(|c| {
                            if let Cell::Number(x) = c {
                                Some(x)
                            } else {
                                None
                            }
                        })
                        .collect(),
                )
            } else {
                Column::Categorical(
                    col.into_iter()
                        .map(|c| match c {
                            Cell::Missing => None,
                            Cell::Number(x) => Some(x.to_string()),
                            Cell::Text(s) => Some(s),
                        })
                        .collect(),
                )
            }
        })
        .collect();
    let missing: usize = columns.iter().map(|c| c.missing_count()).sum();
    if missing > 0 {
        step.warn(format!(
            "{missing} cells were null and are recorded as missing."
        ));
    }
    let types: serde_json::Map<String, serde_json::Value> = names
        .iter()
        .zip(&columns)
        .map(|(h, c)| {
            (
                h.clone(),
                serde_json::to_value(c.kind()).unwrap_or_default(),
            )
        })
        .collect();
    step.artifacts(serde_json::json!({ "inferred_types": types, "missing_cells": missing, "row_groups": reader.metadata().num_row_groups() }));
    let ds = Dataset::new(names, columns, (1..=n).collect())?;
    step.output(ds.n_rows(), ds.n_cols(), "Original dataset (Layer 1)");
    Ok((ds, step.finish()))
}

/// Write a dataset as a single-row-group Parquet file: numeric columns as optional
/// DOUBLE, categorical columns as optional UTF-8 strings. Used by `rustclinica to-parquet`.
pub fn write_parquet(d: &Dataset) -> Result<Vec<u8>> {
    let err =
        |e: parquet::errors::ParquetError| Error::Ingestion(format!("Parquet write failed: {e}"));
    let fields: Vec<Arc<Type>> = d
        .names()
        .iter()
        .zip(d.columns())
        .map(|(name, col)| {
            let b = match col {
                Column::Numeric(_) => Type::primitive_type_builder(name, PhysicalType::DOUBLE),
                Column::Categorical(_) => {
                    Type::primitive_type_builder(name, PhysicalType::BYTE_ARRAY)
                        .with_converted_type(ConvertedType::UTF8)
                }
            };
            b.with_repetition(Repetition::OPTIONAL)
                .build()
                .map(Arc::new)
        })
        .collect::<std::result::Result<_, _>>()
        .map_err(err)?;
    let schema = Arc::new(
        Type::group_type_builder("rustclinica")
            .with_fields(fields)
            .build()
            .map_err(err)?,
    );
    let mut buf = Vec::new();
    {
        let mut writer =
            SerializedFileWriter::new(&mut buf, schema, Default::default()).map_err(err)?;
        let mut rg = writer.next_row_group().map_err(err)?;
        let mut j = 0;
        while let Some(mut cw) = rg.next_column().map_err(err)? {
            let col = &d.columns()[j];
            let defs: Vec<i16> = (0..col.len())
                .map(|i| if col.is_missing(i) { 0 } else { 1 })
                .collect();
            match col {
                Column::Numeric(v) => {
                    let vals: Vec<f64> = v.iter().flatten().copied().collect();
                    cw.typed::<DoubleType>()
                        .write_batch(&vals, Some(&defs), None)
                        .map_err(err)?;
                }
                Column::Categorical(v) => {
                    let vals: Vec<ByteArray> = v
                        .iter()
                        .flatten()
                        .map(|s| ByteArray::from(s.as_str()))
                        .collect();
                    cw.typed::<ByteArrayType>()
                        .write_batch(&vals, Some(&defs), None)
                        .map_err(err)?;
                }
            }
            cw.close().map_err(err)?;
            j += 1;
        }
        rg.close().map_err(err)?;
        writer.close().map_err(err)?;
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_csv, IngestOptions};

    #[test]
    fn round_trip_preserves_values_and_missingness() {
        let (d, _) = read_csv(
            "age,sex,lactate\n50,F,1.2\n61,,NA\n,M,3.5\n",
            &IngestOptions::default(),
        )
        .unwrap();
        let bytes = write_parquet(&d).unwrap();
        assert_eq!(&bytes[..4], b"PAR1");
        let (back, step) = read_parquet(&bytes).unwrap();
        assert_eq!(back, d);
        assert!(step.implementation[0].source.contains("fn field_to_cell"));
    }

    #[test]
    fn garbage_is_a_clear_error() {
        let e = read_parquet(b"not parquet at all").unwrap_err();
        assert!(e.to_string().contains("Parquet"), "{e}");
    }
}
