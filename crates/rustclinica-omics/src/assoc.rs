//! Protein-by-protein association testing.
//!
//! For each protein, one regression: the clinical variable of interest on the protein
//! ([`Direction::OutcomeOnProtein`], logistic or linear), or the protein on the variable
//! ([`Direction::ProteinOnExposure`], linear), adjusted for the chosen covariates and, by
//! default, plate. P-values are corrected across proteins by Benjamini–Hochberg (false discovery
//! rate) and Bonferroni. Proteins run one after another in input order, so the result is the
//! same on every platform.

use crate::data::{Linked, Res};
use rustclinica_core::math::log10;
use rustclinica_core::{Column, Dataset};
use rustclinica_glassbox::{Implementation, StepBuilder, StepRecord};
use rustclinica_stats::regression::{fit_matrix, Family};
use rustclinica_stats::tests::{adjust_p, Adjustment};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Source of this file, for GlassBox.
pub const SOURCE: &str = include_str!("assoc.rs");
const FILE: &str = "crates/rustclinica-omics/src/assoc.rs";

/// Which way round each model is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// `variable ~ protein + covariates` (variable is an outcome such as GDM).
    #[default]
    OutcomeOnProtein,
    /// `protein ~ variable + covariates` (variable is an exposure such as BMI); always linear.
    ProteinOnExposure,
}

/// What to test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssocSpec {
    /// The clinical column of interest: the outcome, or the exposure in the reverse direction.
    pub variable: String,
    #[serde(default)]
    pub covariates: Vec<String>,
    /// Numeric covariates to treat as categories (text columns always are).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categorical: Vec<String>,
    #[serde(default)]
    pub direction: Direction,
    /// Model family for `OutcomeOnProtein` (logistic for a binary outcome).
    #[serde(default)]
    pub family: Family,
    /// Logistic with a text outcome: the level counted as the event (default the last level).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positive_level: Option<String>,
    /// Scale each protein to SD 1 over the rows used, so estimates are per SD.
    #[serde(default = "yes")]
    pub standardise: bool,
    /// Add plate as a categorical covariate (when there is more than one plate).
    #[serde(default = "yes")]
    pub plate_covariate: bool,
    /// False discovery rate for calling a protein significant.
    #[serde(default = "fdr")]
    pub fdr: f64,
}

fn yes() -> bool {
    true
}
fn fdr() -> f64 {
    0.05
}

impl AssocSpec {
    /// Outcome on protein with the given family, standardised, adjusted for plate.
    pub fn new(variable: &str, family: Family, covariates: &[&str]) -> Self {
        AssocSpec {
            variable: variable.into(),
            covariates: covariates.iter().map(|s| s.to_string()).collect(),
            categorical: vec![],
            direction: Direction::OutcomeOnProtein,
            family,
            positive_level: None,
            standardise: true,
            plate_covariate: true,
            fdr: 0.05,
        }
    }
}

/// The result for one protein.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProteinAssoc {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assay: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    /// Rows used (complete cases for this protein).
    pub n: usize,
    /// Events among them (logistic).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<usize>,
    /// Coefficient of interest: log odds ratio or beta, per SD of the protein when standardised
    /// (outcome on protein), or in protein SDs per unit of the exposure (reverse).
    pub estimate: f64,
    pub std_error: f64,
    pub ci: (f64, f64),
    pub p_value: f64,
    /// Benjamini–Hochberg adjusted p-value.
    pub q_value: f64,
    pub p_bonferroni: f64,
    /// Odds ratio and its interval (logistic).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub odds_ratio: Option<(f64, f64, f64)>,
    pub significant: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// A protein whose model could not be fitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FailedProtein {
    pub id: String,
    pub reason: String,
}

/// A point of the volcano plot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VolcanoPoint {
    pub id: String,
    pub label: String,
    pub estimate: f64,
    pub neg_log10_p: f64,
    pub significant: bool,
}

/// A point of the Manhattan plot (proteins ordered by panel, then input order).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManhattanPoint {
    pub id: String,
    pub panel: String,
    pub position: usize,
    pub neg_log10_p: f64,
    pub significant: bool,
}

/// The result of [`associate`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssocResult {
    pub spec: AssocSpec,
    pub family: Family,
    /// The term names of each model, in order (`(Intercept)`, the term of interest, covariates).
    pub terms: Vec<String>,
    pub proteins: Vec<ProteinAssoc>,
    pub failed: Vec<FailedProtein>,
    pub n_tested: usize,
    pub n_significant_fdr: usize,
    pub n_significant_bonferroni: usize,
    /// Genomic inflation factor: median Wald χ² / 0.4549. About 1 when most proteins are null.
    pub inflation: f64,
    /// −log10 of the Bonferroni threshold (for the Manhattan plot).
    pub bonferroni_line: f64,
    pub volcano: Vec<VolcanoPoint>,
    pub manhattan: Vec<ManhattanPoint>,
}

/// A clinical column as numbers, or as dummy columns against its first level.
enum Covariate {
    Numeric(String, Vec<Option<f64>>),
    Factor(String, Vec<Option<String>>, Vec<String>),
}

fn covariate(d: &Dataset, name: &str, as_factor: bool) -> Res<Covariate> {
    let c = d.column(name).map_err(|e| e.to_string())?;
    let texts: Vec<Option<String>> = match c {
        Column::Numeric(v) if !as_factor => return Ok(Covariate::Numeric(name.into(), v.clone())),
        _ => (0..d.n_rows()).map(|i| crate::data::text(c, i)).collect(),
    };
    let mut levels: Vec<String> = texts.iter().flatten().cloned().collect();
    levels.sort();
    levels.dedup();
    Ok(Covariate::Factor(name.into(), texts, levels))
}

/// The outcome as 0/1 for logistic regression.
fn binary(d: &Dataset, name: &str, positive: &Option<String>) -> Res<Vec<Option<f64>>> {
    let c = d.column(name).map_err(|e| e.to_string())?;
    if let Column::Numeric(v) = c {
        if positive.is_none() {
            if let Some(x) = v.iter().flatten().find(|x| **x != 0.0 && **x != 1.0) {
                return Err(format!(
                    "{name} must be coded 0/1 for logistic regression (found {x}); or set positive_level"
                ));
            }
            return Ok(v.clone());
        }
    }
    let texts: Vec<Option<String>> = (0..d.n_rows()).map(|i| crate::data::text(c, i)).collect();
    let mut levels: Vec<String> = texts.iter().flatten().cloned().collect();
    levels.sort();
    levels.dedup();
    if levels.len() != 2 {
        return Err(format!(
            "{name} has {} levels; logistic regression needs exactly 2",
            levels.len()
        ));
    }
    let pos = positive.clone().unwrap_or_else(|| levels[1].clone());
    if !levels.contains(&pos) {
        return Err(format!("{name} has no level {pos:?}"));
    }
    Ok(texts
        .into_iter()
        .map(|t| t.map(|t| if t == pos { 1.0 } else { 0.0 }))
        .collect())
}

fn neg_log10(p: f64) -> f64 {
    -log10(p.max(1e-300))
}

// @glassbox:begin associate
/// Test every protein of `linked.omics` against `spec.variable` in `linked.clinical` (rows
/// aligned, as [`link_clinical`](crate::data::link_clinical) returns them).
pub fn associate(linked: &Linked, spec: &AssocSpec) -> Res<(AssocResult, StepRecord)> {
    let (o, d) = (&linked.omics, &linked.clinical);
    let n = o.n_samples();
    if d.n_rows() != n {
        return Err("the clinical table and the omics samples are not aligned".into());
    }
    let family = match spec.direction {
        Direction::OutcomeOnProtein => spec.family,
        Direction::ProteinOnExposure => Family::Linear,
    };
    if family == Family::Poisson {
        return Err("protein association supports logistic and linear models".into());
    }
    if spec.covariates.contains(&spec.variable) {
        return Err("the variable of interest cannot also be a covariate".into());
    }
    let mut step = StepBuilder::begin("omics_association", "omics", "Protein-by-protein association testing")
        .purpose("Estimate how each protein relates to the clinical variable, adjusted for covariates, and control false discoveries across proteins.")
        .method("One regression per protein on complete cases: logistic (Wald z) or linear (t) for outcome ~ protein + covariates, or linear protein ~ exposure + covariates. Proteins are scaled to SD 1 over the rows used when standardise is on. Plate enters as dummy variables. P-values are adjusted by Benjamini–Hochberg and Bonferroni across the proteins fitted.")
        .implementation(Implementation::new("rustclinica_omics::assoc::associate", FILE, SOURCE))
        .implementation(Implementation::new("rustclinica_stats::regression::fit_matrix", "crates/rustclinica-stats/src/regression.rs", rustclinica_stats::regression::SOURCE))
        .parameters(serde_json::to_value(spec).unwrap_or_default())
        .input(n, o.n_features(), "samples × proteins with the clinical table")
        .limitation("Associations are not causal: proteins can reflect the outcome process, confounders not adjusted for, or reverse causation.")
        .limitation("Benjamini–Hochberg controls the false discovery rate under independence or positive dependence among tests; strongly correlated proteins make the effective number of tests smaller than the number of proteins.");

    // The variable of interest.
    let var: Vec<Option<f64>> = if family == Family::Logistic {
        binary(d, &spec.variable, &spec.positive_level)?
    } else {
        d.column(&spec.variable)
            .map_err(|e| e.to_string())?
            .as_numeric()
            .ok_or_else(|| format!("{} must be numeric", spec.variable))?
            .to_vec()
    };
    // Covariate columns.
    let mut covs = vec![];
    for c in &spec.covariates {
        covs.push(covariate(d, c, spec.categorical.contains(c))?);
    }
    let plates: Vec<Option<String>> = o.samples.iter().map(|s| s.plate.clone()).collect();
    let mut plate_levels: Vec<String> = plates.iter().flatten().cloned().collect();
    plate_levels.sort();
    plate_levels.dedup();
    if spec.plate_covariate && plate_levels.len() > 1 {
        covs.push(Covariate::Factor("plate".into(), plates, plate_levels));
    }
    // Covariate block per row (None when a covariate is missing) and term names.
    let mut terms = vec![
        "(Intercept)".to_string(),
        match spec.direction {
            Direction::OutcomeOnProtein => "protein".to_string(),
            Direction::ProteinOnExposure => spec.variable.clone(),
        },
    ];
    for c in &covs {
        match c {
            Covariate::Numeric(name, _) => terms.push(name.clone()),
            Covariate::Factor(name, _, levels) => {
                for l in levels.iter().skip(1) {
                    terms.push(format!("{name}: {l} (vs {})", levels[0]));
                }
            }
        }
    }
    let rows: Vec<Option<Vec<f64>>> = (0..n)
        .map(|i| {
            let mut v = vec![];
            for c in &covs {
                match c {
                    Covariate::Numeric(_, x) => v.push(x[i]?),
                    Covariate::Factor(_, x, levels) => {
                        let t = x[i].as_ref()?;
                        for l in levels.iter().skip(1) {
                            v.push(if t == l { 1.0 } else { 0.0 });
                        }
                    }
                }
            }
            var[i]?;
            Some(v)
        })
        .collect();
    let p = terms.len();

    let mut fitted: Vec<ProteinAssoc> = vec![];
    let mut failed = vec![];
    let mut separation = 0usize;
    for (j, f) in o.features.iter().enumerate() {
        let used: Vec<usize> = (0..n)
            .filter(|&i| rows[i].is_some() && o.get(i, j).is_some())
            .collect();
        let fail = |reason: String| FailedProtein {
            id: f.id.clone(),
            reason,
        };
        if used.len() <= p + 1 {
            failed.push(fail(format!(
                "{} complete rows for {p} coefficients",
                used.len()
            )));
            continue;
        }
        let mut prot: Vec<f64> = used.iter().map(|&i| o.get(i, j).unwrap_or(0.0)).collect();
        let m = prot.iter().sum::<f64>() / prot.len() as f64;
        let sd =
            (prot.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (prot.len() - 1) as f64).sqrt();
        if sd.is_nan() || sd <= 1e-12 {
            failed.push(fail("the protein does not vary over the rows used".into()));
            continue;
        }
        if spec.standardise {
            for v in &mut prot {
                *v = (*v - m) / sd;
            }
        }
        let mut x = Vec::with_capacity(used.len() * p);
        let mut y = Vec::with_capacity(used.len());
        for (r, &i) in used.iter().enumerate() {
            x.push(1.0);
            let v = var[i].unwrap_or(0.0);
            match spec.direction {
                Direction::OutcomeOnProtein => {
                    x.push(prot[r]);
                    y.push(v);
                }
                Direction::ProteinOnExposure => {
                    x.push(v);
                    y.push(prot[r]);
                }
            }
            x.extend(rows[i].as_deref().unwrap_or(&[]));
        }
        let events = (family == Family::Logistic).then(|| y.iter().filter(|v| **v == 1.0).count());
        if let Some(e) = events {
            if e == 0 || e == y.len() {
                failed.push(fail(
                    "the outcome has only one value over the rows used".into(),
                ));
                continue;
            }
        }
        match fit_matrix(&x, p, &y, family) {
            Err(e) => failed.push(fail(e)),
            Ok(fit) => {
                let mut notes = vec![];
                if fit.separation {
                    separation += 1;
                    notes.push("fitted probabilities numerically 0 or 1: possible separation; the estimate is unreliable".into());
                }
                if !fit.converged {
                    notes.push("the model did not converge".into());
                }
                let ci = fit.ci(1, family, 0.95);
                fitted.push(ProteinAssoc {
                    id: f.id.clone(),
                    assay: f.assay.clone(),
                    panel: f.panel.clone(),
                    n: used.len(),
                    events,
                    estimate: fit.beta[1],
                    std_error: fit.std_error[1],
                    ci,
                    p_value: fit.p_value(1, family),
                    q_value: f64::NAN,
                    p_bonferroni: f64::NAN,
                    odds_ratio: (family == Family::Logistic).then(|| {
                        use rustclinica_core::math::exp;
                        (exp(fit.beta[1]), exp(ci.0), exp(ci.1))
                    }),
                    significant: false,
                    notes,
                });
            }
        }
    }
    let ps: Vec<f64> = fitted.iter().map(|a| a.p_value).collect();
    let q = adjust_p(&ps, Adjustment::BenjaminiHochberg);
    let b = adjust_p(&ps, Adjustment::Bonferroni);
    for (k, a) in fitted.iter_mut().enumerate() {
        a.q_value = q[k];
        a.p_bonferroni = b[k];
        a.significant = q[k] < spec.fdr;
    }
    let mut chi2: Vec<f64> = fitted
        .iter()
        .map(|a| (a.estimate / a.std_error).powi(2))
        .filter(|v| v.is_finite())
        .collect();
    chi2.sort_by(|a, b| a.total_cmp(b));
    let inflation = if chi2.is_empty() {
        f64::NAN
    } else {
        crate::linalg::quantile_sorted(&chi2, 0.5) / 0.454_936_423_119_572_8
    };
    let label = |a: &ProteinAssoc| a.assay.clone().unwrap_or_else(|| a.id.clone());
    let volcano = fitted
        .iter()
        .map(|a| VolcanoPoint {
            id: a.id.clone(),
            label: label(a),
            estimate: a.estimate,
            neg_log10_p: neg_log10(a.p_value),
            significant: a.significant,
        })
        .collect();
    let mut by_panel: BTreeMap<String, Vec<&ProteinAssoc>> = BTreeMap::new();
    for a in &fitted {
        by_panel
            .entry(a.panel.clone().unwrap_or_default())
            .or_default()
            .push(a);
    }
    let manhattan = by_panel
        .iter()
        .flat_map(|(panel, v)| v.iter().map(move |a| (panel.clone(), *a)))
        .enumerate()
        .map(|(k, (panel, a))| ManhattanPoint {
            id: a.id.clone(),
            panel,
            position: k,
            neg_log10_p: neg_log10(a.p_value),
            significant: a.significant,
        })
        .collect();
    let n_sig = fitted.iter().filter(|a| a.significant).count();
    let n_bonf = fitted.iter().filter(|a| a.p_bonferroni < 0.05).count();
    if !failed.is_empty() {
        step.warn(format!(
            "{} protein(s) could not be tested; see failed",
            failed.len()
        ));
    }
    if separation > 0 {
        step.warn(format!(
            "{separation} protein model(s) show possible separation; read their estimates with caution"
        ));
    }
    let top: Vec<serde_json::Value> = {
        let mut idx: Vec<usize> = (0..fitted.len()).collect();
        idx.sort_by(|&a, &b| {
            fitted[a]
                .p_value
                .total_cmp(&fitted[b].p_value)
                .then(a.cmp(&b))
        });
        idx.iter()
            .take(10)
            .map(|&k| serde_json::json!({"id": fitted[k].id, "estimate": fitted[k].estimate, "p": fitted[k].p_value, "q": fitted[k].q_value}))
            .collect()
    };
    step.artifacts(serde_json::json!({
        "family": family,
        "terms": terms,
        "proteins_tested": fitted.len(),
        "proteins_failed": failed.len(),
        "significant_fdr": n_sig,
        "significant_bonferroni": n_bonf,
        "genomic_inflation": inflation,
        "top": top,
    }));
    step.output(
        fitted.len(),
        6,
        "one row per protein: estimate, SE, CI, p, q, Bonferroni p",
    );
    let m = fitted.len().max(1) as f64;
    Ok((
        AssocResult {
            spec: spec.clone(),
            family,
            terms,
            n_tested: fitted.len(),
            n_significant_fdr: n_sig,
            n_significant_bonferroni: n_bonf,
            inflation,
            bonferroni_line: neg_log10(0.05 / m),
            proteins: fitted,
            failed,
            volcano,
            manhattan,
        },
        step.finish(),
    ))
}
// @glassbox:end associate

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{link_clinical, LinkBy};
    use crate::sample::{synthetic_cohort, SyntheticSpec};

    fn linked(null: bool, seed: u64) -> (Linked, crate::sample::Truth) {
        let c = synthetic_cohort(&SyntheticSpec {
            participants: 600,
            proteins: 200,
            null,
            seed,
            bad_per_kind: 0,
            ..Default::default()
        });
        let (l, _) =
            link_clinical(&c.omics, &c.clinical, "sample_id", LinkBy::Sample, true).unwrap();
        (l, c.truth)
    }

    #[test]
    fn recovers_planted_proteins_at_fdr_5_percent() {
        let (l, truth) = linked(false, 11);
        let spec = AssocSpec::new("gdm", Family::Logistic, &["age", "bmi", "parity"]);
        let (r, step) = associate(&l, &spec).unwrap();
        assert_eq!(r.n_tested, 200);
        assert!(r.failed.is_empty());
        let sig: Vec<&str> = r
            .proteins
            .iter()
            .filter(|a| a.significant)
            .map(|a| a.id.as_str())
            .collect();
        let planted: Vec<&str> = truth.signal.iter().map(|s| s.id.as_str()).collect();
        let found = planted.iter().filter(|id| sig.contains(id)).count();
        assert!(
            found >= planted.len() / 2,
            "found {found} of {} planted",
            planted.len()
        );
        let false_hits = sig.iter().filter(|id| !planted.contains(id)).count();
        assert!(false_hits <= 2, "{false_hits} false discoveries");
        // Signs agree with the truth for the ones found.
        for s in &truth.signal {
            let a = r.proteins.iter().find(|a| a.id == s.id).unwrap();
            if a.significant {
                assert_eq!(a.estimate.signum(), s.log_or_per_sd.signum(), "{}", s.id);
            }
        }
        assert_eq!(r.terms[1], "protein");
        assert!(r.terms.iter().any(|t| t.starts_with("plate:")));
        assert_eq!(step.id, "omics_association");
        assert_eq!(r.volcano.len(), 200);
        assert_eq!(r.manhattan.len(), 200);
    }

    #[test]
    fn null_data_gives_uniform_p_values() {
        let (l, _) = linked(true, 12);
        let spec = AssocSpec::new("glucose_1h", Family::Linear, &["age", "bmi"]);
        let (r, _) = associate(&l, &spec).unwrap();
        assert!(
            r.n_significant_fdr <= 1,
            "{} false discoveries",
            r.n_significant_fdr
        );
        // Kolmogorov–Smirnov distance from uniform is small.
        let mut p: Vec<f64> = r.proteins.iter().map(|a| a.p_value).collect();
        p.sort_by(|a, b| a.total_cmp(b));
        let m = p.len() as f64;
        let ks = p
            .iter()
            .enumerate()
            .map(|(k, v)| {
                ((k as f64 + 1.0) / m - v)
                    .abs()
                    .max((v - k as f64 / m).abs())
            })
            .fold(0.0, f64::max);
        assert!(ks < 1.36 / m.sqrt(), "KS {ks}");
        assert!((r.inflation - 1.0).abs() < 0.3, "λ {}", r.inflation);
    }

    #[test]
    fn reverse_direction_and_errors() {
        let (l, truth) = linked(false, 13);
        let mut spec = AssocSpec::new("bmi", Family::Linear, &["age"]);
        spec.direction = Direction::ProteinOnExposure;
        let (r, _) = associate(&l, &spec).unwrap();
        // BMI-related planted proteins rise with BMI.
        for s in truth.signal.iter().filter(|s| s.bmi_related) {
            let a = r.proteins.iter().find(|a| a.id == s.id).unwrap();
            assert!(a.estimate > 0.0 && a.p_value < 1e-6, "{} {:?}", s.id, a);
        }
        let bad = AssocSpec::new("glucose_1h", Family::Logistic, &[]);
        assert!(associate(&l, &bad).unwrap_err().contains("0/1"));
        let bad = AssocSpec::new("gdm", Family::Logistic, &["gdm"]);
        assert!(associate(&l, &bad).is_err());
    }

    #[test]
    fn separation_is_flagged() {
        let (mut l, _) = linked(false, 14);
        let gdm = l
            .clinical
            .column("gdm")
            .unwrap()
            .as_numeric()
            .unwrap()
            .to_vec();
        let p = l.omics.n_features();
        for (i, g) in gdm.iter().enumerate() {
            l.omics.values[i * p] = Some(g.unwrap() * 10.0 + 0.001 * i as f64);
        }
        let (r, step) = associate(&l, &AssocSpec::new("gdm", Family::Logistic, &[])).unwrap();
        assert!(r.proteins[0].notes.iter().any(|n| n.contains("separation")));
        assert!(step.warnings.iter().any(|w| w.contains("separation")));
    }
}
