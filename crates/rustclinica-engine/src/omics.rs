//! Proteomics and omics analysis (ADR 0023): engine entry point.
//!
//! [`run_omics`] takes an omics export (Olink long, SomaScan tidy or a wide matrix) and a
//! clinical table, both as CSV, and runs import → clinical linking → quality control →
//! normalisation → (optionally) protein association testing → (optionally) protein risk scores
//! by nested cross-validation, all in `rustclinica-omics`. The result is a reproducible
//! [`OmicsReport`] with the GlassBox trace, a deterministic `report_id` and `results_sha256`.

use rustclinica_core::hash::sha256_hex;
use rustclinica_core::{Error, Result, ENGINE_VERSION};
use rustclinica_data::ingest::read_csv;
use rustclinica_glassbox::Trace;
use rustclinica_omics::assoc::{associate, AssocResult, AssocSpec};
use rustclinica_omics::data::{
    import_olink_long, import_somascan_tidy, import_wide, link_clinical, LinkBy, Linked,
    OlinkColumns, Platform, Scale, WideColumns,
};
use rustclinica_omics::normalise::{normalise, plate_diagnostics, NormaliseSpec, PlateDiagnostics};
use rustclinica_omics::qc::{run_qc, QcResult, QcSpec};
use rustclinica_omics::risk::{risk_scores, RiskResult, RiskSpec};
use rustclinica_omics::sample::{synthetic_cohort, SyntheticSpec};
use rustclinica_stats::regression::Family;
use serde::{Deserialize, Serialize};

/// Version of the [`OmicsReport`] JSON schema.
pub const OMICS_SCHEMA_VERSION: u32 = 1;

/// The layout of the omics CSV.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OmicsFormat {
    /// One row per sample and assay (Olink export).
    #[default]
    OlinkLong,
    /// One row per sample, one column per SeqId, raw RFU (SomaScan tidy export).
    SomascanTidy,
    /// One row per sample, one numeric column per feature (log2 unless `wide.scale` says raw).
    Wide,
}

/// Which analyses to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OmicsStage {
    /// Import, link, QC and normalisation only.
    Qc,
    /// Also association testing.
    Association,
    /// Also risk scores (without association testing).
    Risk,
    /// Everything configured in the spec.
    All,
}

fn sample_id() -> String {
    "sample_id".into()
}

/// The whole omics analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OmicsSpec {
    #[serde(default)]
    pub format: OmicsFormat,
    /// Olink column names (detected from the standard names when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub olink: Option<OlinkColumns>,
    /// Wide or SomaScan layout (sample ID from `id_column`, plate from a `plate` column when
    /// present, every other numeric column a feature, when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wide: Option<WideColumns>,
    /// Clinical column holding the sample (or participant) ID.
    #[serde(default = "sample_id")]
    pub id_column: String,
    #[serde(default)]
    pub link_by: LinkBy,
    /// Stop when an omics sample has no clinical row (otherwise drop it with a warning).
    #[serde(default)]
    pub strict_link: bool,
    #[serde(default)]
    pub qc: QcSpec,
    /// Normalisation for association testing (fitted on all samples) and, refitted in every
    /// training fold, for risk scores.
    #[serde(default)]
    pub normalise: NormaliseSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub association: Option<AssocSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<RiskSpec>,
}

impl Default for OmicsSpec {
    fn default() -> Self {
        OmicsSpec {
            format: OmicsFormat::OlinkLong,
            olink: None,
            wide: None,
            id_column: sample_id(),
            link_by: LinkBy::Sample,
            strict_link: false,
            qc: QcSpec::default(),
            normalise: NormaliseSpec::default(),
            association: None,
            risk: None,
        }
    }
}

impl OmicsSpec {
    /// The analysis of the bundled synthetic cohort: GDM by logistic regression adjusted for
    /// age, BMI and parity (and plate), and clinical, proteins and combined risk models.
    pub fn sample() -> Self {
        OmicsSpec {
            association: Some(AssocSpec::new(
                "gdm",
                Family::Logistic,
                &["age", "bmi", "parity"],
            )),
            risk: Some(RiskSpec::new("gdm", &["age", "bmi", "parity"])),
            ..Default::default()
        }
    }
    /// This spec restricted to a stage.
    pub fn for_stage(&self, stage: OmicsStage) -> Self {
        let mut s = self.clone();
        match stage {
            OmicsStage::Qc => {
                s.association = None;
                s.risk = None;
            }
            OmicsStage::Association => s.risk = None,
            OmicsStage::Risk => s.association = None,
            OmicsStage::All => {}
        }
        s
    }
}

/// Complete, reproducible omics report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OmicsReport {
    pub schema_version: u32,
    pub engine_version: String,
    /// SHA-256 of the kind, both inputs, the spec and the engine version.
    pub report_id: String,
    pub omics_sha256: String,
    pub clinical_sha256: String,
    pub spec: OmicsSpec,
    pub platform: Platform,
    pub scale: Scale,
    pub samples_imported: usize,
    pub proteins_imported: usize,
    pub samples_linked: usize,
    pub unmatched_omics: Vec<String>,
    pub unmatched_clinical: Vec<String>,
    /// Plate effects before normalisation (QC-passed data) and after.
    pub plates_before: PlateDiagnostics,
    pub plates_after: PlateDiagnostics,
    pub qc: QcResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub association: Option<AssocResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<RiskResult>,
    pub trace: Trace,
    pub results_sha256: String,
}

/// The bundled synthetic cohort as `(Olink long CSV, clinical CSV)`.
pub fn omics_sample_dataset(participants: usize, proteins: usize, null: bool) -> (String, String) {
    let c = synthetic_cohort(&SyntheticSpec {
        participants,
        proteins,
        null,
        ..Default::default()
    });
    (c.olink_long_csv(), c.clinical_csv())
}

fn wide_columns(spec: &OmicsSpec, d: &rustclinica_core::Dataset, scale: Scale) -> WideColumns {
    spec.wide.clone().unwrap_or_else(|| WideColumns {
        sample_id: spec.id_column.clone(),
        features: vec![],
        plate: ["plate", "PlateID", "PlateId"]
            .iter()
            .find(|n| d.index_of(n).is_ok())
            .map(|s| s.to_string()),
        participant: None,
        timepoint: None,
        metadata: vec![],
        scale,
    })
}

// @glassbox:begin run_omics
/// Run the omics analysis on an omics CSV and a clinical CSV.
pub fn run_omics(omics_csv: &str, clinical_csv: &str, spec: &OmicsSpec) -> Result<OmicsReport> {
    let omics_sha256 = sha256_hex(omics_csv.as_bytes());
    let clinical_sha256 = sha256_hex(clinical_csv.as_bytes());
    let mut trace = Trace::default();
    let (od, s) = read_csv(omics_csv, &Default::default())?;
    trace.push(s);
    let (cd, s) = read_csv(clinical_csv, &Default::default())?;
    trace.push(s);
    let (omics, s) = match spec.format {
        OmicsFormat::OlinkLong => {
            let cols = spec
                .olink
                .clone()
                .unwrap_or_else(|| OlinkColumns::detect(&od));
            import_olink_long(&od, &cols)
        }
        OmicsFormat::SomascanTidy => {
            import_somascan_tidy(&od, &wide_columns(spec, &od, Scale::Raw))
        }
        OmicsFormat::Wide => import_wide(&od, &wide_columns(spec, &od, Scale::Log2)),
    }
    .map_err(Error::Config)?;
    trace.push(s);
    let (samples_imported, proteins_imported) = (omics.n_samples(), omics.n_features());
    let (linked, s) = link_clinical(&omics, &cd, &spec.id_column, spec.link_by, spec.strict_link)
        .map_err(Error::Config)?;
    trace.push(s);
    let (qc, s) = run_qc(&linked.omics, &spec.qc).map_err(Error::Config)?;
    trace.push(s);
    let kept = Linked {
        omics: qc.apply(&linked.omics),
        clinical: linked.clinical.take_rows(&qc.kept_samples),
        ..linked.clone()
    };
    if kept.omics.n_samples() == 0 || kept.omics.n_features() == 0 {
        return Err(Error::InsufficientData(
            "quality control left no samples or no proteins".into(),
        ));
    }
    let plates_before = plate_diagnostics(&kept.omics);
    let (normalised, _, s) = normalise(&kept.omics, &spec.normalise).map_err(Error::Config)?;
    trace.push(s);
    let plates_after = plate_diagnostics(&normalised);
    let association = match &spec.association {
        Some(a) => {
            let l = Linked {
                omics: normalised.clone(),
                ..kept.clone()
            };
            let (r, s) = associate(&l, a).map_err(Error::Config)?;
            trace.push(s);
            Some(r)
        }
        None => None,
    };
    let risk = match &spec.risk {
        Some(r) => {
            // The risk models refit the normalisation inside every training fold.
            let rs = RiskSpec {
                normalise: spec.normalise.clone(),
                ..r.clone()
            };
            let (res, s) = risk_scores(&kept, &rs).map_err(Error::Config)?;
            trace.push(s);
            Some(res)
        }
        None => None,
    };
    let spec_json = serde_json::to_string(spec).unwrap_or_default();
    let mut r = OmicsReport {
        schema_version: OMICS_SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        report_id: sha256_hex(
            format!("omics\n{omics_sha256}\n{clinical_sha256}\n{spec_json}\n{ENGINE_VERSION}")
                .as_bytes(),
        ),
        omics_sha256,
        clinical_sha256,
        spec: spec.clone(),
        platform: omics.platform,
        scale: omics.scale,
        samples_imported,
        proteins_imported,
        samples_linked: linked.omics.n_samples(),
        unmatched_omics: linked.unmatched_omics.clone(),
        unmatched_clinical: linked.unmatched_clinical.clone(),
        plates_before,
        plates_after,
        qc,
        association,
        risk,
        trace,
        results_sha256: String::new(),
    };
    r.results_sha256 = omics_hash(&r);
    Ok(r)
}
// @glassbox:end run_omics

/// Deterministic SHA-256 of an [`OmicsReport`] (timings excluded).
pub fn omics_hash(r: &OmicsReport) -> String {
    let mut c = r.clone();
    c.trace = c.trace.without_timings();
    c.results_sha256 = String::new();
    sha256_hex(serde_json::to_string(&c).unwrap_or_default().as_bytes())
}

fn f3(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.3}")
    } else {
        "–".into()
    }
}

fn pval(p: f64) -> String {
    if p < 1e-4 {
        format!("{p:.1e}")
    } else {
        format!("{p:.4}")
    }
}

/// The report as Markdown.
pub fn omics_report_markdown(r: &OmicsReport) -> String {
    let mut o = String::new();
    o.push_str("# Omics report\n\n");
    o.push_str(&format!(
        "- Report: `{}`\n- Omics SHA-256: `{}`\n- Clinical SHA-256: `{}`\n- Results SHA-256: `{}`\n- Engine: RustClinica {}\n\n",
        r.report_id, r.omics_sha256, r.clinical_sha256, r.results_sha256, r.engine_version
    ));
    o.push_str("Research software, not a medical device. Protein associations and risk scores are research findings that need independent validation.\n\n");
    o.push_str("## Data\n\n");
    o.push_str(&format!(
        "{} samples × {} proteins imported ({:?}, {:?} scale); {} linked to the clinical table ({} omics and {} clinical IDs unmatched).\n\n",
        r.samples_imported,
        r.proteins_imported,
        r.platform,
        r.scale,
        r.samples_linked,
        r.unmatched_omics.len(),
        r.unmatched_clinical.len()
    ));
    o.push_str("## Quality control\n\n");
    o.push_str(&format!(
        "Kept {} of {} samples and {} of {} proteins.\n\n",
        r.qc.kept_samples.len(),
        r.qc.samples.len(),
        r.qc.kept_proteins.len(),
        r.qc.proteins.len()
    ));
    if !r.qc.summary.is_empty() {
        o.push_str("| Exclusion | Count |\n|---|---:|\n");
        for (k, v) in &r.qc.summary {
            o.push_str(&format!("| {} | {v} |\n", k.replace('_', " ")));
        }
        o.push('\n');
    }
    let excluded: Vec<_> = r.qc.samples.iter().filter(|s| s.excluded).collect();
    if !excluded.is_empty() {
        o.push_str("| Excluded sample | Reasons |\n|---|---|\n");
        for s in excluded.iter().take(50) {
            o.push_str(&format!("| {} | {} |\n", s.sample_id, s.reasons.join("; ")));
        }
        o.push('\n');
    }
    o.push_str("## Plate effects\n\n");
    o.push_str(&format!(
        "Median share of protein variance explained by plate: {} before normalisation, {} after; proteins above 10%: {} before, {} after.\n\n",
        f3(r.plates_before.median_r_squared),
        f3(r.plates_after.median_r_squared),
        r.plates_before.proteins_over_10_percent,
        r.plates_after.proteins_over_10_percent
    ));
    if let Some(a) = &r.association {
        o.push_str("## Protein association\n\n");
        o.push_str(&format!(
            "{} proteins tested against {} ({:?}); {} significant at FDR {}, {} after Bonferroni; genomic inflation λ = {}.\n\n",
            a.n_tested,
            a.spec.variable,
            a.family,
            a.n_significant_fdr,
            a.spec.fdr,
            a.n_significant_bonferroni,
            f3(a.inflation)
        ));
        let mut idx: Vec<usize> = (0..a.proteins.len()).collect();
        idx.sort_by(|&x, &y| a.proteins[x].p_value.total_cmp(&a.proteins[y].p_value));
        o.push_str(
            "| Protein | n | Estimate (per SD) | 95% CI | p | q |\n|---|---:|---:|---|---:|---:|\n",
        );
        for &k in idx.iter().take(20) {
            let p = &a.proteins[k];
            o.push_str(&format!(
                "| {} | {} | {} | {} to {} | {} | {} |\n",
                p.assay.as_deref().unwrap_or(&p.id),
                p.n,
                f3(p.estimate),
                f3(p.ci.0),
                f3(p.ci.1),
                pval(p.p_value),
                pval(p.q_value)
            ));
        }
        o.push('\n');
    }
    if let Some(k) = &r.risk {
        o.push_str("## Protein risk scores\n\n");
        o.push_str(&format!(
            "{} samples ({} events), {} outer × {} inner folds, nested cross-validation.\n\n",
            k.n, k.events, k.spec.outer_folds, k.spec.inner_folds
        ));
        o.push_str("| Model | AUROC (95% CI) | Brier | Calibration slope |\n|---|---|---:|---:|\n");
        for p in &k.performance {
            o.push_str(&format!(
                "| {} | {} ({} to {}) | {} | {} |\n",
                p.kind.name(),
                f3(p.auroc),
                f3(p.auroc_ci.0),
                f3(p.auroc_ci.1),
                f3(p.brier),
                p.calibration_slope.map(f3).unwrap_or_else(|| "–".into())
            ));
        }
        o.push_str("\n| Comparison | ΔAUROC | DeLong 95% CI | DeLong p | Bootstrap 95% CI |\n|---|---:|---|---:|---|\n");
        for c in &k.comparisons {
            o.push_str(&format!(
                "| {} − {} | {} | {} to {} | {} | {} to {} |\n",
                c.a.name(),
                c.b.name(),
                f3(c.difference),
                f3(c.delong_ci.0),
                f3(c.delong_ci.1),
                pval(c.delong_p),
                f3(c.bootstrap_ci.0),
                f3(c.bootstrap_ci.1)
            ));
        }
        o.push_str("\n| Protein | Selected (proteins model) | Selected (combined model) | Final coefficient |\n|---|---:|---:|---:|\n");
        for s in k.selection.iter().take(15) {
            o.push_str(&format!(
                "| {} | {:.0}% | {:.0}% | {} |\n",
                s.label,
                100.0 * s.frequency_proteins,
                100.0 * s.frequency_combined,
                f3(s.final_coefficient)
            ));
        }
        o.push('\n');
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_omics_report_is_reproducible() {
        let (omics, clinical) = omics_sample_dataset(160, 40, false);
        let mut spec = OmicsSpec::sample();
        if let Some(r) = spec.risk.as_mut() {
            r.outer_folds = 3;
            r.inner_folds = 3;
            r.bootstrap = 100;
            r.n_lambda = 10;
        }
        let a = run_omics(&omics, &clinical, &spec).unwrap();
        let b = run_omics(&omics, &clinical, &spec).unwrap();
        assert_eq!(a.results_sha256, b.results_sha256);
        assert_eq!(a.report_id, b.report_id);
        assert_eq!(a.samples_imported, 160);
        assert_eq!(a.proteins_imported, 40);
        assert!(a.association.is_some() && a.risk.is_some());
        let ids: Vec<&str> = a.trace.steps.iter().map(|s| s.id.as_str()).collect();
        for want in [
            "omics_import",
            "omics_link",
            "omics_qc",
            "omics_normalise",
            "omics_association",
            "omics_risk",
        ] {
            assert!(ids.contains(&want), "{want} missing from {ids:?}");
        }
        let md = omics_report_markdown(&a);
        assert!(md.starts_with("# Omics report") && md.contains("Protein risk scores"));
        // Stages.
        let q = run_omics(&omics, &clinical, &spec.for_stage(OmicsStage::Qc)).unwrap();
        assert!(q.association.is_none() && q.risk.is_none());
        // The same data as a wide matrix.
        let c = synthetic_cohort(&SyntheticSpec {
            participants: 60,
            proteins: 10,
            ..Default::default()
        });
        let wide = c.omics.to_wide_csv();
        let w = run_omics(
            &wide,
            &c.clinical_csv(),
            &OmicsSpec {
                format: OmicsFormat::Wide,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(w.proteins_imported, 10);
        assert_eq!(w.platform, Platform::Generic);
    }

    /// The same run in WebAssembly must give the same results hash: `apps/web/scripts/
    /// omics-hash-check.mjs` runs this file's case through the WASM build in CI.
    #[test]
    fn results_hash_matches_the_recorded_cross_platform_value() {
        let case: serde_json::Value = serde_json::from_str(include_str!(
            "../../../validation/omics/wasm_native_hash.json"
        ))
        .unwrap();
        let n = case["participants"].as_u64().unwrap() as usize;
        let p = case["proteins"].as_u64().unwrap() as usize;
        let (omics, clinical) = omics_sample_dataset(n, p, false);
        let spec: OmicsSpec = serde_json::from_value(case["spec"].clone()).unwrap();
        let rep = run_omics(&omics, &clinical, &spec).unwrap();
        assert_eq!(
            rep.results_sha256,
            case["results_sha256"].as_str().unwrap(),
            "native results hash changed; if intended, update validation/omics/wasm_native_hash.json"
        );
    }
}
