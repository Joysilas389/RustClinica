//! The omics data model and its importers.
//!
//! An [`OmicsDataset`] is a samples × features matrix of `f64` values with explicit missing
//! values, per-value below-LOD and QC-warning flags, and metadata for samples (plate, participant,
//! timepoint) and features (UniProt, assay, panel, LOD by plate). Three importers build it:
//! Olink long exports, SomaScan tidy (wide) exports and generic wide matrices. [`link_clinical`]
//! joins it to a clinical table by sample or participant ID.

use rustclinica_core::{Column, Dataset};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub(crate) type Res<T> = std::result::Result<T, String>;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("data.rs");
const FILE: &str = "crates/rustclinica-omics/src/data.rs";

/// The scale of the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    /// Already log2 (Olink NPX, log-transformed intensities).
    Log2,
    /// Raw, positive values (SomaScan RFU, raw intensities): log2-transform before analysis.
    Raw,
}

/// The assay platform the data came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Olink,
    SomaScan,
    Generic,
}

/// One sample (a row of the matrix).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleMeta {
    pub sample_id: String,
    /// The participant the sample came from (equal to the sample ID unless given). Kept apart so
    /// that several samples per participant (trimesters) fit without a schema change.
    pub participant_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timepoint: Option<String>,
}

/// One feature (a column of the matrix): a protein assay, aptamer or other analyte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureMeta {
    /// Platform identifier (OlinkID, SeqId or column name).
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uniprot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assay: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    /// Limit of detection by plate (the key `""` when the export gives one LOD for all plates).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lod_by_plate: BTreeMap<String, f64>,
}

impl FeatureMeta {
    /// A short display name: the assay name, else the identifier.
    pub fn label(&self) -> &str {
        self.assay.as_deref().unwrap_or(&self.id)
    }
}

/// A samples × features omics matrix with metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OmicsDataset {
    pub platform: Platform,
    pub scale: Scale,
    pub samples: Vec<SampleMeta>,
    pub features: Vec<FeatureMeta>,
    /// Row-major values: `values[i * n_features + j]` is sample i, feature j. `None` = missing.
    pub values: Vec<Option<f64>>,
    /// The value was below its limit of detection (same layout as `values`).
    pub below_lod: Vec<bool>,
    /// The platform flagged the value (Olink `QC_Warning` other than PASS; same layout).
    pub qc_warning: Vec<bool>,
}

impl OmicsDataset {
    pub fn n_samples(&self) -> usize {
        self.samples.len()
    }
    pub fn n_features(&self) -> usize {
        self.features.len()
    }
    /// The value of sample `i`, feature `j`.
    pub fn get(&self, i: usize, j: usize) -> Option<f64> {
        self.values[i * self.features.len() + j]
    }
    /// One feature's values over all samples.
    pub fn column(&self, j: usize) -> Vec<Option<f64>> {
        (0..self.samples.len()).map(|i| self.get(i, j)).collect()
    }
    /// Check the internal shape.
    pub fn validate(&self) -> Res<()> {
        let n = self.samples.len() * self.features.len();
        if self.values.len() != n || self.below_lod.len() != n || self.qc_warning.len() != n {
            return Err(format!(
                "the matrix holds {} values for {} samples × {} features",
                self.values.len(),
                self.samples.len(),
                self.features.len()
            ));
        }
        let mut seen = HashMap::new();
        for s in &self.samples {
            if seen.insert(s.sample_id.as_str(), ()).is_some() {
                return Err(format!("sample ID {} appears more than once", s.sample_id));
            }
        }
        let mut seen = HashMap::new();
        for f in &self.features {
            if seen.insert(f.id.as_str(), ()).is_some() {
                return Err(format!("feature ID {} appears more than once", f.id));
            }
        }
        if let Some(v) = self.values.iter().flatten().find(|v| !v.is_finite()) {
            return Err(format!("a value is not finite ({v})"));
        }
        if self.scale == Scale::Raw {
            if let Some(v) = self.values.iter().flatten().find(|v| **v <= 0.0) {
                return Err(format!(
                    "raw-scale values must be positive to log-transform; found {v}"
                ));
            }
        }
        Ok(())
    }
    /// Keep the given samples and features, in the given order.
    pub fn subset(&self, samples: &[usize], features: &[usize]) -> OmicsDataset {
        let p = self.features.len();
        let mut values = Vec::with_capacity(samples.len() * features.len());
        let mut below = Vec::with_capacity(values.capacity());
        let mut warn = Vec::with_capacity(values.capacity());
        for &i in samples {
            for &j in features {
                values.push(self.values[i * p + j]);
                below.push(self.below_lod[i * p + j]);
                warn.push(self.qc_warning[i * p + j]);
            }
        }
        OmicsDataset {
            platform: self.platform,
            scale: self.scale,
            samples: samples.iter().map(|&i| self.samples[i].clone()).collect(),
            features: features.iter().map(|&j| self.features[j].clone()).collect(),
            values,
            below_lod: below,
            qc_warning: warn,
        }
    }
    /// The matrix as a wide CSV: `sample_id, participant_id, plate, <feature ids>`.
    pub fn to_wide_csv(&self) -> String {
        let mut out = String::from("sample_id,participant_id,plate");
        for f in &self.features {
            out.push(',');
            out.push_str(&esc(&f.id));
        }
        out.push('\n');
        for (i, s) in self.samples.iter().enumerate() {
            out.push_str(&esc(&s.sample_id));
            out.push(',');
            out.push_str(&esc(&s.participant_id));
            out.push(',');
            out.push_str(&esc(s.plate.as_deref().unwrap_or("")));
            for j in 0..self.features.len() {
                out.push(',');
                if let Some(v) = self.get(i, j) {
                    out.push_str(&format!("{v}"));
                }
            }
            out.push('\n');
        }
        out
    }
}

pub(crate) fn esc(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Text of a cell, numbers without a trailing `.0`.
pub(crate) fn text(c: &Column, i: usize) -> Option<String> {
    match c {
        Column::Numeric(v) => v[i].map(|x| {
            if x.fract() == 0.0 && x.abs() < 1e15 {
                format!("{}", x as i64)
            } else {
                format!("{x}")
            }
        }),
        Column::Categorical(v) => v[i].clone(),
    }
}

/// A numeric cell; a non-numeric text cell is an error naming the row and column.
fn number(c: &Column, i: usize, row: usize, name: &str) -> Res<Option<f64>> {
    match c {
        Column::Numeric(v) => Ok(v[i]),
        Column::Categorical(v) => match v[i].as_deref() {
            None => Ok(None),
            Some(s) => s
                .trim()
                .parse::<f64>()
                .map(Some)
                .map_err(|_| format!("row {row} of column {name} is not a number: {s:?}")),
        },
    }
}

fn col<'a>(d: &'a Dataset, name: &str) -> Res<&'a Column> {
    d.column(name).map_err(|e| e.to_string())
}

fn opt_col<'a>(d: &'a Dataset, name: &Option<String>) -> Res<Option<&'a Column>> {
    name.as_deref().map(|n| col(d, n)).transpose()
}

/// Column names of an Olink long export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OlinkColumns {
    pub sample_id: String,
    pub olink_id: String,
    pub npx: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uniprot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assay: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qc_warning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lod: Option<String>,
    /// A participant column, when samples and participants differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub participant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timepoint: Option<String>,
    /// Drop Olink control samples (sample IDs starting with `CONTROL`, any case).
    #[serde(default = "yes")]
    pub drop_controls: bool,
}

fn yes() -> bool {
    true
}

impl Default for OlinkColumns {
    /// The column names of a standard Olink export.
    fn default() -> Self {
        OlinkColumns {
            sample_id: "SampleID".into(),
            olink_id: "OlinkID".into(),
            npx: "NPX".into(),
            uniprot: Some("UniProt".into()),
            assay: Some("Assay".into()),
            panel: Some("Panel".into()),
            plate: Some("PlateID".into()),
            qc_warning: Some("QC_Warning".into()),
            lod: Some("LOD".into()),
            participant: None,
            timepoint: None,
            drop_controls: true,
        }
    }
}

impl OlinkColumns {
    /// The standard names, keeping only the optional columns present in `d`.
    pub fn detect(d: &Dataset) -> OlinkColumns {
        let has = |n: &Option<String>| n.clone().filter(|n| d.index_of(n).is_ok());
        let s = OlinkColumns::default();
        OlinkColumns {
            uniprot: has(&s.uniprot),
            assay: has(&s.assay),
            panel: has(&s.panel),
            plate: has(&s.plate),
            qc_warning: has(&s.qc_warning),
            lod: has(&s.lod),
            ..s
        }
    }
}

/// Collects samples, features and cells in order of first appearance.
struct Builder {
    samples: Vec<SampleMeta>,
    sample_index: HashMap<String, usize>,
    features: Vec<FeatureMeta>,
    feature_index: HashMap<String, usize>,
    cells: HashMap<(usize, usize), (Option<f64>, bool, bool)>,
}

impl Builder {
    fn new() -> Self {
        Builder {
            samples: vec![],
            sample_index: HashMap::new(),
            features: vec![],
            feature_index: HashMap::new(),
            cells: HashMap::new(),
        }
    }
    fn finish(self, platform: Platform, scale: Scale) -> OmicsDataset {
        let (n, p) = (self.samples.len(), self.features.len());
        let mut values = vec![None; n * p];
        let mut below = vec![false; n * p];
        let mut warn = vec![false; n * p];
        for ((i, j), (v, b, w)) in self.cells {
            values[i * p + j] = v;
            below[i * p + j] = b;
            warn[i * p + j] = w;
        }
        OmicsDataset {
            platform,
            scale,
            samples: self.samples,
            features: self.features,
            values,
            below_lod: below,
            qc_warning: warn,
        }
    }
}

// @glassbox:begin import_olink_long
/// Read an Olink long export: one row per sample and assay with its NPX (log2). A value is below
/// LOD when NPX < LOD; the LOD is kept by plate. A sample with a `QC_Warning` other than `PASS`
/// has its values flagged. Duplicate sample–assay pairs and conflicting plates are errors.
pub fn import_olink_long(d: &Dataset, cols: &OlinkColumns) -> Res<(OmicsDataset, StepRecord)> {
    let mut step = StepBuilder::begin("omics_import", "omics", "Import an Olink long export")
        .purpose("Turn one row per sample and assay into a samples × proteins matrix of NPX values, keeping LOD, plate and QC flags.")
        .method("Samples and assays are taken in order of first appearance. NPX is already log2. A value is below LOD when NPX < LOD (LOD kept by plate); a QC_Warning other than PASS flags the value. Missing NPX stays missing.")
        .implementation(Implementation::new("rustclinica_omics::data::import_olink_long", FILE, SOURCE))
        .parameters(serde_json::to_value(cols).unwrap_or_default())
        .input(d.n_rows(), d.n_cols(), "rows of the Olink long export")
        .limitation("NPX is a relative log2 unit: values are comparable within a protein, not across proteins, and only across batches after bridging or plate normalisation.");
    let sc = col(d, &cols.sample_id)?;
    let oc = col(d, &cols.olink_id)?;
    let nc = col(d, &cols.npx)?;
    let (uc, ac, pc) = (
        opt_col(d, &cols.uniprot)?,
        opt_col(d, &cols.assay)?,
        opt_col(d, &cols.panel)?,
    );
    let (plc, qc, lc) = (
        opt_col(d, &cols.plate)?,
        opt_col(d, &cols.qc_warning)?,
        opt_col(d, &cols.lod)?,
    );
    let (partc, tc) = (opt_col(d, &cols.participant)?, opt_col(d, &cols.timepoint)?);
    let mut b = Builder::new();
    let mut controls = 0usize;
    for r in 0..d.n_rows() {
        let row = d.row_ids()[r];
        let sid =
            text(sc, r).ok_or_else(|| format!("row {} has no {}", row + 1, cols.sample_id))?;
        if cols.drop_controls && sid.to_ascii_uppercase().starts_with("CONTROL") {
            controls += 1;
            continue;
        }
        let fid = text(oc, r).ok_or_else(|| format!("row {} has no {}", row + 1, cols.olink_id))?;
        let npx = number(nc, r, row, &cols.npx)?;
        let plate = plc.and_then(|c| text(c, r));
        let i = match b.sample_index.get(&sid) {
            Some(&i) => {
                if plate.is_some() && b.samples[i].plate.is_some() && b.samples[i].plate != plate {
                    return Err(format!(
                        "sample {sid} is on more than one plate ({} and {})",
                        b.samples[i].plate.clone().unwrap_or_default(),
                        plate.unwrap_or_default()
                    ));
                }
                i
            }
            None => {
                b.sample_index.insert(sid.clone(), b.samples.len());
                b.samples.push(SampleMeta {
                    participant_id: partc
                        .and_then(|c| text(c, r))
                        .unwrap_or_else(|| sid.clone()),
                    sample_id: sid.clone(),
                    plate: plate.clone(),
                    timepoint: tc.and_then(|c| text(c, r)),
                });
                b.samples.len() - 1
            }
        };
        let j = match b.feature_index.get(&fid) {
            Some(&j) => j,
            None => {
                b.feature_index.insert(fid.clone(), b.features.len());
                b.features.push(FeatureMeta {
                    id: fid.clone(),
                    uniprot: uc.and_then(|c| text(c, r)),
                    assay: ac.and_then(|c| text(c, r)),
                    panel: pc.and_then(|c| text(c, r)),
                    lod_by_plate: BTreeMap::new(),
                });
                b.features.len() - 1
            }
        };
        let lod = match lc {
            Some(c) => number(c, r, row, cols.lod.as_deref().unwrap_or("LOD"))?,
            None => None,
        };
        if let Some(l) = lod {
            b.features[j]
                .lod_by_plate
                .insert(plate.clone().unwrap_or_default(), l);
        }
        let warn = qc
            .and_then(|c| text(c, r))
            .is_some_and(|w| !w.trim().eq_ignore_ascii_case("pass"));
        let below = matches!((npx, lod), (Some(v), Some(l)) if v < l);
        if b.cells.insert((i, j), (npx, below, warn)).is_some() {
            return Err(format!(
                "sample {sid} has more than one row for assay {fid}"
            ));
        }
    }
    if b.samples.is_empty() || b.features.is_empty() {
        return Err("the export has no samples or no assays".into());
    }
    let (n, p) = (b.samples.len(), b.features.len());
    let absent = n * p - b.cells.len();
    let ds = b.finish(Platform::Olink, Scale::Log2);
    ds.validate()?;
    if controls > 0 {
        step.warn(format!(
            "{controls} row(s) of control samples (IDs starting CONTROL) were dropped."
        ));
    }
    if absent > 0 {
        step.warn(format!(
            "{absent} sample–assay pair(s) had no row in the export and are missing."
        ));
    }
    let missing = ds.values.iter().filter(|v| v.is_none()).count();
    step.artifacts(serde_json::json!({
        "samples": n, "features": p, "missing_values": missing,
        "below_lod": ds.below_lod.iter().filter(|b| **b).count(),
        "qc_warning_values": ds.qc_warning.iter().filter(|b| **b).count(),
        "control_rows_dropped": controls,
    }));
    step.output(n, p, &format!("{n} samples × {p} assays (NPX, log2)"));
    Ok((ds, step.finish()))
}
// @glassbox:end import_olink_long

/// How to read a wide matrix: one row per sample, one column per feature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WideColumns {
    pub sample_id: String,
    /// Feature columns. Empty means every numeric column except the named metadata columns.
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub participant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timepoint: Option<String>,
    /// Further metadata columns that are not features.
    #[serde(default)]
    pub metadata: Vec<String>,
    pub scale: Scale,
}

/// A SomaScan SeqId column name such as `10000-28` or `seq.10000.28`.
pub fn is_seq_id(name: &str) -> bool {
    let s = name
        .strip_prefix("seq.")
        .map(|s| s.replacen('.', "-", 1))
        .unwrap_or_else(|| name.to_string());
    let mut parts = s.split('-');
    let ok =
        |p: Option<&str>| p.is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

fn import_wide_inner(
    d: &Dataset,
    cols: &WideColumns,
    platform: Platform,
    step: &mut StepBuilder,
) -> Res<OmicsDataset> {
    let sc = col(d, &cols.sample_id)?;
    let (plc, partc, tc) = (
        opt_col(d, &cols.plate)?,
        opt_col(d, &cols.participant)?,
        opt_col(d, &cols.timepoint)?,
    );
    let meta: Vec<&str> = [
        Some(&cols.sample_id),
        cols.plate.as_ref(),
        cols.participant.as_ref(),
        cols.timepoint.as_ref(),
    ]
    .into_iter()
    .flatten()
    .map(|s| s.as_str())
    .chain(cols.metadata.iter().map(|s| s.as_str()))
    .collect();
    let feats: Vec<String> = if cols.features.is_empty() {
        d.names()
            .iter()
            .zip(d.columns())
            .filter(|(n, c)| {
                !meta.contains(&n.as_str())
                    && (platform != Platform::SomaScan || is_seq_id(n))
                    && (platform == Platform::SomaScan || matches!(c, Column::Numeric(_)))
            })
            .map(|(n, _)| n.clone())
            .collect()
    } else {
        cols.features.clone()
    };
    if feats.is_empty() {
        return Err("no feature columns found: name them in the specification".into());
    }
    let fcols = feats.iter().map(|f| col(d, f)).collect::<Res<Vec<_>>>()?;
    let mut b = Builder::new();
    for (j, f) in feats.iter().enumerate() {
        b.feature_index.insert(f.clone(), j);
        b.features.push(FeatureMeta {
            id: f.clone(),
            uniprot: None,
            assay: None,
            panel: None,
            lod_by_plate: BTreeMap::new(),
        });
    }
    for r in 0..d.n_rows() {
        let row = d.row_ids()[r];
        let sid =
            text(sc, r).ok_or_else(|| format!("row {} has no {}", row + 1, cols.sample_id))?;
        if b.sample_index
            .insert(sid.clone(), b.samples.len())
            .is_some()
        {
            return Err(format!("sample ID {sid} appears on more than one row"));
        }
        let i = b.samples.len();
        b.samples.push(SampleMeta {
            participant_id: partc
                .and_then(|c| text(c, r))
                .unwrap_or_else(|| sid.clone()),
            sample_id: sid,
            plate: plc.and_then(|c| text(c, r)),
            timepoint: tc.and_then(|c| text(c, r)),
        });
        for (j, (f, c)) in feats.iter().zip(&fcols).enumerate() {
            let v = number(c, r, row, f)?;
            b.cells.insert((i, j), (v, false, false));
        }
    }
    let ds = b.finish(platform, cols.scale);
    ds.validate()?;
    let skipped: Vec<&String> = d
        .names()
        .iter()
        .filter(|n| !meta.contains(&n.as_str()) && !feats.contains(n))
        .collect();
    if !skipped.is_empty() {
        step.warn(format!(
            "{} column(s) were neither metadata nor features and were ignored: {}",
            skipped.len(),
            skipped
                .iter()
                .take(8)
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(ds)
}

// @glassbox:begin import_wide
/// Read a wide matrix (one row per sample, one numeric column per feature) on a declared scale.
pub fn import_wide(d: &Dataset, cols: &WideColumns) -> Res<(OmicsDataset, StepRecord)> {
    let mut step = StepBuilder::begin("omics_import", "omics", "Import a wide omics matrix")
        .purpose("Read a samples × features matrix and record the scale the user declared.")
        .method("One row per sample; the named feature columns (or every numeric column that is not metadata) become features. A non-numeric value is an error naming its row and column. Missing cells stay missing.")
        .implementation(Implementation::new("rustclinica_omics::data::import_wide", FILE, SOURCE))
        .parameters(serde_json::to_value(cols).unwrap_or_default())
        .input(d.n_rows(), d.n_cols(), "rows of the wide matrix")
        .limitation("The scale is as declared: raw values are log2-transformed before analysis; values declared log2 are used as they are.");
    let ds = import_wide_inner(d, cols, Platform::Generic, &mut step)?;
    step.output(
        ds.n_samples(),
        ds.n_features(),
        &format!(
            "{} samples × {} features ({:?})",
            ds.n_samples(),
            ds.n_features(),
            ds.scale
        ),
    );
    Ok((ds, step.finish()))
}
// @glassbox:end import_wide

// @glassbox:begin import_somascan_tidy
/// Read a tidy SomaScan export: one row per sample, one column per SeqId (`10000-28` or
/// `seq.10000.28`) holding RFU, plus metadata columns. RFU are raw and are log2-transformed
/// before analysis.
pub fn import_somascan_tidy(d: &Dataset, cols: &WideColumns) -> Res<(OmicsDataset, StepRecord)> {
    let mut step = StepBuilder::begin("omics_import", "omics", "Import a SomaScan tidy export")
        .purpose("Read SomaScan relative fluorescence units (RFU) as a samples × aptamers matrix.")
        .method("Columns named like a SeqId (digits-digits, or seq.digits.digits) are features unless listed; other columns are metadata. RFU are raw-scale and must be positive.")
        .implementation(Implementation::new("rustclinica_omics::data::import_somascan_tidy", FILE, SOURCE))
        .parameters(serde_json::to_value(cols).unwrap_or_default())
        .input(d.n_rows(), d.n_cols(), "rows of the SomaScan export")
        .limitation("The ADAT format and SomaScan's own normalisation (ANML) are not read or applied here; use RFU already normalised by the provider.");
    let cols = WideColumns {
        scale: Scale::Raw,
        ..cols.clone()
    };
    let ds = import_wide_inner(d, &cols, Platform::SomaScan, &mut step)?;
    step.output(
        ds.n_samples(),
        ds.n_features(),
        &format!(
            "{} samples × {} aptamers (RFU, raw)",
            ds.n_samples(),
            ds.n_features()
        ),
    );
    Ok((ds, step.finish()))
}
// @glassbox:end import_somascan_tidy

/// Which omics identifier matches the clinical ID column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkBy {
    #[default]
    Sample,
    Participant,
}

/// An omics dataset aligned row by row with a clinical table.
#[derive(Debug, Clone, PartialEq)]
pub struct Linked {
    /// The omics samples that have a clinical row, in omics order.
    pub omics: OmicsDataset,
    /// The clinical rows of those samples, in the same order.
    pub clinical: Dataset,
    pub id_column: String,
    /// Omics samples without a clinical row (dropped when not strict).
    pub unmatched_omics: Vec<String>,
    /// Clinical IDs without omics data (not an error).
    pub unmatched_clinical: Vec<String>,
}

// @glassbox:begin link_clinical
/// Align an omics dataset with a clinical table by sample or participant ID. Duplicate clinical
/// IDs are an error (with [`LinkBy::Participant`], several samples may share a participant's
/// row). Omics samples without a clinical row are an error when `strict`, otherwise dropped and
/// listed. Clinical rows without omics data are listed only.
pub fn link_clinical(
    omics: &OmicsDataset,
    clinical: &Dataset,
    id_column: &str,
    by: LinkBy,
    strict: bool,
) -> Res<(Linked, StepRecord)> {
    let mut step = StepBuilder::begin("omics_link", "omics", "Link omics samples to clinical data")
        .purpose("Pair every omics sample with its participant's clinical record, and say which do not pair.")
        .method("IDs are compared as text after trimming. The clinical table must have one row per ID. Omics samples keep their order; clinical rows are reordered to match.")
        .implementation(Implementation::new("rustclinica_omics::data::link_clinical", FILE, SOURCE))
        .parameters(serde_json::json!({ "id_column": id_column, "by": by, "strict": strict }))
        .input(omics.n_samples(), clinical.n_cols(), "omics samples and clinical rows");
    let ic = col(clinical, id_column)?;
    let mut index: HashMap<String, usize> = HashMap::new();
    for r in 0..clinical.n_rows() {
        let Some(id) = text(ic, r).map(|s| s.trim().to_string()) else {
            return Err(format!(
                "clinical row {} has no {id_column}",
                clinical.row_ids()[r] + 1
            ));
        };
        if index.insert(id.clone(), r).is_some() {
            return Err(format!(
                "clinical ID {id} appears on more than one row of {id_column}"
            ));
        }
    }
    let key = |s: &SampleMeta| match by {
        LinkBy::Sample => s.sample_id.trim().to_string(),
        LinkBy::Participant => s.participant_id.trim().to_string(),
    };
    let (mut keep, mut rows, mut unmatched) = (vec![], vec![], vec![]);
    for (i, s) in omics.samples.iter().enumerate() {
        match index.get(&key(s)) {
            Some(&r) => {
                keep.push(i);
                rows.push(r);
            }
            None => unmatched.push(s.sample_id.clone()),
        }
    }
    if !unmatched.is_empty() && strict {
        return Err(format!(
            "{} omics sample(s) have no row in the clinical table (by {id_column}): {}{}",
            unmatched.len(),
            unmatched
                .iter()
                .take(10)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
            if unmatched.len() > 10 { ", …" } else { "" }
        ));
    }
    if keep.is_empty() {
        return Err(format!("no omics sample matches a clinical {id_column}"));
    }
    let used: std::collections::HashSet<usize> = rows.iter().copied().collect();
    let unmatched_clinical: Vec<String> = (0..clinical.n_rows())
        .filter(|r| !used.contains(r))
        .filter_map(|r| text(ic, r))
        .collect();
    if !unmatched.is_empty() {
        step.warn(format!(
            "{} omics sample(s) without clinical data were dropped.",
            unmatched.len()
        ));
    }
    if !unmatched_clinical.is_empty() {
        step.warn(format!(
            "{} clinical row(s) have no omics data and are not used.",
            unmatched_clinical.len()
        ));
    }
    let all: Vec<usize> = (0..omics.n_features()).collect();
    let linked = Linked {
        omics: omics.subset(&keep, &all),
        clinical: clinical.take_rows(&rows),
        id_column: id_column.to_string(),
        unmatched_omics: unmatched,
        unmatched_clinical,
    };
    step.output(
        keep.len(),
        clinical.n_cols(),
        &format!("{} linked samples", keep.len()),
    );
    Ok((linked, step.finish()))
}
// @glassbox:end link_clinical

#[cfg(test)]
mod tests {
    use super::*;
    use rustclinica_data::ingest::read_csv;

    fn csv(s: &str) -> Dataset {
        read_csv(s, &Default::default()).unwrap().0
    }

    #[test]
    fn olink_long_import() {
        let d = csv(
            "SampleID,OlinkID,UniProt,Assay,Panel,PlateID,QC_Warning,LOD,NPX\n\
S1,OID1,P1,A1,Inf,PL1,PASS,1.0,3.5\n\
S1,OID2,P2,A2,Inf,PL1,PASS,2.0,1.5\n\
S2,OID1,P1,A1,Inf,PL2,WARN,1.2,0.9\n\
S2,OID2,P2,A2,Inf,PL2,WARN,2.1,NA\n\
CONTROL_1,OID1,P1,A1,Inf,PL1,PASS,1.0,4\n",
        );
        let (ds, step) = import_olink_long(&d, &OlinkColumns::detect(&d)).unwrap();
        assert_eq!((ds.n_samples(), ds.n_features()), (2, 2));
        assert_eq!(ds.get(0, 0), Some(3.5));
        assert_eq!(ds.get(1, 1), None);
        assert!(ds.below_lod[1] && ds.below_lod[2] && !ds.below_lod[0]);
        assert!(ds.qc_warning[2] && ds.qc_warning[3] && !ds.qc_warning[0]);
        assert_eq!(ds.features[0].lod_by_plate["PL2"], 1.2);
        assert_eq!(ds.samples[1].plate.as_deref(), Some("PL2"));
        assert!(step.warnings.iter().any(|w| w.contains("control")));
        let dup = csv("SampleID,OlinkID,NPX\nS1,OID1,1\nS1,OID1,2\n");
        assert!(import_olink_long(&dup, &OlinkColumns::detect(&dup))
            .unwrap_err()
            .contains("more than one row"));
        let bad = csv("SampleID,OlinkID,NPX\nS1,OID1,1\nS2,OID1,high\n");
        let e = import_olink_long(&bad, &OlinkColumns::detect(&bad)).unwrap_err();
        assert!(e.contains("row 2 of column NPX"), "{e}");
    }

    #[test]
    fn somascan_and_wide_import() {
        assert!(
            is_seq_id("10000-28")
                && is_seq_id("seq.10000.28")
                && !is_seq_id("Age")
                && !is_seq_id("10000")
        );
        let d =
            csv("SampleId,PlateId,Age,10000-28,seq.2000.1\nA,P1,30,1200.5,800\nB,P1,31,900,950\n");
        let cols = WideColumns {
            sample_id: "SampleId".into(),
            features: vec![],
            plate: Some("PlateId".into()),
            participant: None,
            timepoint: None,
            metadata: vec![],
            scale: Scale::Raw,
        };
        let (ds, step) = import_somascan_tidy(&d, &cols).unwrap();
        assert_eq!(ds.n_features(), 2);
        assert_eq!(ds.scale, Scale::Raw);
        assert!(step.warnings.iter().any(|w| w.contains("Age")));
        let neg = csv("SampleId,10000-28\nA,-1\n");
        let e = import_somascan_tidy(
            &neg,
            &WideColumns {
                plate: None,
                ..cols.clone()
            },
        )
        .unwrap_err();
        assert!(e.contains("positive"), "{e}");
        let w = csv("id,g1,g2\nA,1.5,2\nB,2.5,\n");
        let wc = WideColumns {
            sample_id: "id".into(),
            scale: Scale::Log2,
            ..cols
        };
        let (ds, _) = import_wide(
            &w,
            &WideColumns {
                plate: None,
                ..wc.clone()
            },
        )
        .unwrap();
        assert_eq!(ds.get(1, 1), None);
        let dup = csv("id,g1\nA,1\nA,2\n");
        assert!(import_wide(&dup, &WideColumns { plate: None, ..wc })
            .unwrap_err()
            .contains("more than one row"));
    }

    #[test]
    fn linking_reports_mismatches() {
        let o = csv("id,g1\nA,1\nB,2\nC,3\n");
        let wc = WideColumns {
            sample_id: "id".into(),
            features: vec![],
            plate: None,
            participant: None,
            timepoint: None,
            metadata: vec![],
            scale: Scale::Log2,
        };
        let (ds, _) = import_wide(&o, &wc).unwrap();
        let clin = csv("pid,age\nC,30\nA,40\nZ,50\n");
        let err = link_clinical(&ds, &clin, "pid", LinkBy::Sample, true).unwrap_err();
        assert!(
            err.contains("1 omics sample(s)") && err.contains('B'),
            "{err}"
        );
        let (l, step) = link_clinical(&ds, &clin, "pid", LinkBy::Sample, false).unwrap();
        assert_eq!(
            l.omics
                .samples
                .iter()
                .map(|s| s.sample_id.as_str())
                .collect::<Vec<_>>(),
            ["A", "C"]
        );
        assert_eq!(
            l.clinical.column("age").unwrap().as_numeric().unwrap(),
            &[Some(40.0), Some(30.0)]
        );
        assert_eq!(l.unmatched_clinical, vec!["Z"]);
        assert_eq!(step.warnings.len(), 2);
        let dupc = csv("pid,age\nA,1\nA,2\n");
        assert!(link_clinical(&ds, &dupc, "pid", LinkBy::Sample, false)
            .unwrap_err()
            .contains("more than one row"));
    }
}
