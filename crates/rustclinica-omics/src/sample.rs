//! A synthetic Olink-like pregnancy cohort for tutorials and tests.
//!
//! Each participant gives one early-pregnancy plasma sample (10–16 weeks), measured on one of
//! several plates. The cohort has clinical risk factors, a binary outcome (gestational diabetes,
//! GDM) and a continuous one (1-hour OGTT glucose). A small set of proteins is planted to relate
//! to the outcome; the rest are noise. The measurement adds the problems real data has: a plate
//! effect, values below the limit of detection, missing values and a few bad samples. The truth
//! is recorded in [`Truth`] so tests can check what an analysis recovers.
//!
//! Entirely simulated: no real participant, protein identifier or assay is represented. The
//! identifiers (`OID2xxxx`, `SYN-Pxxxxx`, `PROTxxxx`, `Panel A`…) are made up.

use crate::data::{esc, FeatureMeta, OmicsDataset, Platform, SampleMeta, Scale};
use rustclinica_core::math::exp;
use rustclinica_core::rng::Rng;
use rustclinica_core::{Column, Dataset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Size and shape of the synthetic cohort.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyntheticSpec {
    pub participants: usize,
    pub proteins: usize,
    pub plates: usize,
    /// Proteins planted to relate to the outcomes (0 in the null variant).
    pub signal_proteins: usize,
    /// Target share of participants with the binary outcome.
    pub prevalence: f64,
    /// Share of values set missing at random.
    pub missing_rate: f64,
    /// Bad samples: this many each with a QC warning, a +2 NPX shift and extra noise.
    pub bad_per_kind: usize,
    /// No protein relates to either outcome (for null-distribution checks).
    pub null: bool,
    pub seed: u64,
}

impl Default for SyntheticSpec {
    /// 600 participants × 1,500 proteins on 3 plates, 12 planted proteins, 12% prevalence.
    fn default() -> Self {
        SyntheticSpec {
            participants: 600,
            proteins: 1500,
            plates: 3,
            signal_proteins: 12,
            prevalence: 0.12,
            missing_rate: 0.01,
            bad_per_kind: 2,
            null: false,
            seed: 20_260_216,
        }
    }
}

/// A protein planted to relate to the outcomes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlantedProtein {
    pub id: String,
    pub assay: String,
    /// Conditional log odds ratio of GDM per SD of the true protein level.
    pub log_or_per_sd: f64,
    /// Change in 1-hour glucose (mmol/L) per SD of the true protein level.
    pub glucose_per_sd: f64,
    /// The protein also rises with BMI (a confounded signal).
    pub bmi_related: bool,
}

/// A sample deliberately damaged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BadSample {
    pub sample_id: String,
    /// `qc_warning`, `shifted` (+2 NPX on every protein) or `noisy` (extra noise).
    pub kind: String,
}

/// What the generator planted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Truth {
    pub signal: Vec<PlantedProtein>,
    pub bad_samples: Vec<BadSample>,
    /// Proteins with a high LOD (40–70% of values below it).
    pub low_detection: Vec<String>,
    /// The common NPX offset of each plate.
    pub plate_offsets: BTreeMap<String, f64>,
    /// The intercept on the logit scale chosen to reach the target prevalence.
    pub intercept: f64,
}

/// The generated cohort.
#[derive(Debug, Clone)]
pub struct SyntheticCohort {
    pub spec: SyntheticSpec,
    pub omics: OmicsDataset,
    /// `sample_id, participant_id, age, bmi, parity, ga_weeks, gdm, glucose_1h`.
    pub clinical: Dataset,
    pub truth: Truth,
}

fn uniform(rng: &mut Rng, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * rng.next_f64()
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + exp(-x))
}

/// Generate the cohort. Deterministic for a spec (seed included).
pub fn synthetic_cohort(spec: &SyntheticSpec) -> SyntheticCohort {
    let mut rng = Rng::new(spec.seed);
    let (n, p) = (spec.participants, spec.proteins);
    let plates = spec.plates.max(1);

    // Clinical risk factors.
    let mut age = Vec::with_capacity(n);
    let mut bmi = Vec::with_capacity(n);
    let mut parity = Vec::with_capacity(n);
    let mut ga = Vec::with_capacity(n);
    for _ in 0..n {
        age.push((31.0 + 5.0 * rng.normal()).clamp(18.0, 45.0));
        bmi.push((26.0 * exp(0.17 * rng.normal())).clamp(16.0, 55.0));
        let u = rng.next_f64();
        parity.push(if u < 0.42 {
            0.0
        } else if u < 0.75 {
            1.0
        } else if u < 0.9 {
            2.0
        } else if u < 0.97 {
            3.0
        } else {
            4.0
        });
        ga.push(uniform(&mut rng, 10.0, 16.0));
    }
    let bmi_mean = bmi.iter().sum::<f64>() / n.max(1) as f64;
    let bmi_sd = (bmi.iter().map(|b| (b - bmi_mean).powi(2)).sum::<f64>() / (n.max(2) - 1) as f64)
        .sqrt()
        .max(1e-9);

    // Plates: balanced and shuffled.
    let mut plate_of: Vec<usize> = (0..n).map(|i| i % plates).collect();
    rng.shuffle(&mut plate_of);
    let base_offsets = [0.0, 0.4, -0.3, 0.25, -0.15, 0.1];
    let plate_offset: Vec<f64> = (0..plates)
        .map(|k| base_offsets.get(k).copied().unwrap_or(0.2 * rng.normal()))
        .collect();
    let plate_name = |k: usize| format!("Plate{}", k + 1);

    // Proteins: location, spread, per-plate deviation, detection.
    let mut mu = Vec::with_capacity(p);
    let mut sd = Vec::with_capacity(p);
    let mut plate_dev = Vec::with_capacity(p);
    for _ in 0..p {
        mu.push(uniform(&mut rng, 2.0, 9.0));
        sd.push(uniform(&mut rng, 0.5, 1.5));
        plate_dev.push((0..plates).map(|_| 0.3 * rng.normal()).collect::<Vec<_>>());
    }
    let mut order: Vec<usize> = (0..p).collect();
    rng.shuffle(&mut order);
    let n_low = p / 10;
    let n_signal = if spec.null {
        0
    } else {
        spec.signal_proteins.min(p - n_low)
    };
    let low: Vec<usize> = order[..n_low].to_vec();
    let mut signal: Vec<usize> = order[n_low..n_low + n_signal].to_vec();
    signal.sort_unstable();
    let mut low_sorted = low.clone();
    low_sorted.sort_unstable();
    let mut is_low = vec![false; p];
    for &j in &low {
        is_low[j] = true;
    }
    // Where the LOD sits, in SDs from the protein's plate mean.
    let lod_z: Vec<f64> = (0..p)
        .map(|j| {
            if is_low[j] {
                uniform(&mut rng, -0.25, 0.5)
            } else {
                -2.05
            }
        })
        .collect();

    let mut planted = Vec::with_capacity(n_signal);
    for (k, &j) in signal.iter().enumerate() {
        let sign = if k % 3 == 2 { -1.0 } else { 1.0 };
        let effect = sign * uniform(&mut rng, 0.4, 0.7);
        planted.push(PlantedProtein {
            id: format!("OID{}", 20_001 + j),
            assay: format!("PROT{:04}", j + 1),
            log_or_per_sd: effect,
            glucose_per_sd: effect * 0.5,
            bmi_related: k % 4 == 0,
        });
    }

    // True protein levels (standardised), some planted ones related to BMI.
    let mut z = vec![0.0; n * p];
    for i in 0..n {
        let bz = (bmi[i] - bmi_mean) / bmi_sd;
        for j in 0..p {
            z[i * p + j] = rng.normal();
        }
        for (k, &j) in signal.iter().enumerate() {
            if planted[k].bmi_related {
                z[i * p + j] = 0.45 * bz + (1.0f64 - 0.45 * 0.45).sqrt() * z[i * p + j];
            }
        }
    }

    // Outcomes.
    let mut lp = vec![0.0; n];
    for i in 0..n {
        let mut v = 0.06 * (age[i] - 31.0)
            + 0.08 * (bmi[i] - 26.0)
            + 0.15 * if parity[i] > 0.0 { 1.0 } else { 0.0 };
        for (k, &j) in signal.iter().enumerate() {
            v += planted[k].log_or_per_sd * z[i * p + j];
        }
        lp[i] = v;
    }
    // Bisection for the intercept that gives the target expected prevalence.
    let target = spec.prevalence.clamp(0.01, 0.99);
    let (mut lo, mut hi) = (-20.0, 20.0);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        let prev = lp.iter().map(|x| sigmoid(mid + x)).sum::<f64>() / n.max(1) as f64;
        if prev < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let intercept = 0.5 * (lo + hi);
    let mut gdm = Vec::with_capacity(n);
    let mut glucose = Vec::with_capacity(n);
    for i in 0..n {
        gdm.push(if rng.next_f64() < sigmoid(intercept + lp[i]) {
            1.0
        } else {
            0.0
        });
        let mut g = 7.4 + 0.03 * (age[i] - 31.0) + 0.06 * (bmi[i] - 26.0) + 1.2 * rng.normal();
        for (k, &j) in signal.iter().enumerate() {
            g += planted[k].glucose_per_sd * z[i * p + j];
        }
        glucose.push((g * 100.0).round() / 100.0);
    }

    // Measurement: NPX = mean + SD × level + plate offset + assay noise.
    let mut values = vec![None; n * p];
    let mut below = vec![false; n * p];
    let mut warn = vec![false; n * p];
    let mut features = Vec::with_capacity(p);
    for j in 0..p {
        let mut lod = BTreeMap::new();
        for (k, dev) in plate_dev[j].iter().enumerate() {
            let centre = mu[j] + plate_offset[k] + dev;
            lod.insert(
                plate_name(k),
                ((centre + lod_z[j] * sd[j]) * 1000.0).round() / 1000.0,
            );
        }
        features.push(FeatureMeta {
            id: format!("OID{}", 20_001 + j),
            uniprot: Some(format!("SYN-P{:05}", j + 1)),
            assay: Some(format!("PROT{:04}", j + 1)),
            panel: Some(format!(
                "Panel {}",
                (b'A' + (j * 4 / p.max(1)) as u8) as char
            )),
            lod_by_plate: lod,
        });
    }

    // Bad samples: distinct participants.
    let mut who: Vec<usize> = (0..n).collect();
    rng.shuffle(&mut who);
    let n_bad = (3 * spec.bad_per_kind).min(n);
    let mut bad_kind = vec![None; n];
    let kinds = ["qc_warning", "shifted", "noisy"];
    for (r, &i) in who[..n_bad].iter().enumerate() {
        bad_kind[i] = Some(kinds[r / spec.bad_per_kind.max(1)]);
    }
    let mut bad_samples: Vec<BadSample> = (0..n)
        .filter_map(|i| {
            bad_kind[i].map(|k| BadSample {
                sample_id: format!("S{:04}", i + 1),
                kind: k.to_string(),
            })
        })
        .collect();
    bad_samples.sort_by(|a, b| a.sample_id.cmp(&b.sample_id));

    for i in 0..n {
        let k = plate_of[i];
        for j in 0..p {
            let mut v = mu[j]
                + sd[j] * z[i * p + j]
                + plate_offset[k]
                + plate_dev[j][k]
                + 0.15 * rng.normal();
            match bad_kind[i] {
                Some("shifted") => v += 2.0,
                Some("noisy") => v += 1.5 * sd[j] * rng.normal(),
                _ => {}
            }
            let v = (v * 1000.0).round() / 1000.0;
            let idx = i * p + j;
            warn[idx] = bad_kind[i] == Some("qc_warning");
            if rng.next_f64() < spec.missing_rate {
                continue;
            }
            values[idx] = Some(v);
            below[idx] = v < features[j].lod_by_plate[&plate_name(k)];
        }
    }

    let samples: Vec<SampleMeta> = (0..n)
        .map(|i| SampleMeta {
            sample_id: format!("S{:04}", i + 1),
            participant_id: format!("P{:04}", i + 1),
            plate: Some(plate_name(plate_of[i])),
            timepoint: Some("early".into()),
        })
        .collect();
    let omics = OmicsDataset {
        platform: Platform::Olink,
        scale: Scale::Log2,
        samples,
        features,
        values,
        below_lod: below,
        qc_warning: warn,
    };

    let round = |v: &[f64], d: f64| -> Column {
        Column::Numeric(v.iter().map(|x| Some((x * d).round() / d)).collect())
    };
    let clinical = Dataset::new(
        [
            "sample_id",
            "participant_id",
            "age",
            "bmi",
            "parity",
            "ga_weeks",
            "gdm",
            "glucose_1h",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
        vec![
            Column::Categorical((0..n).map(|i| Some(format!("S{:04}", i + 1))).collect()),
            Column::Categorical((0..n).map(|i| Some(format!("P{:04}", i + 1))).collect()),
            round(&age, 1.0),
            round(&bmi, 10.0),
            round(&parity, 1.0),
            round(&ga, 10.0),
            round(&gdm, 1.0),
            round(&glucose, 100.0),
        ],
        (0..n).collect(),
    )
    .expect("columns have equal length");

    SyntheticCohort {
        spec: spec.clone(),
        omics,
        clinical,
        truth: Truth {
            signal: planted,
            bad_samples,
            low_detection: low_sorted
                .iter()
                .map(|j| format!("OID{}", 20_001 + j))
                .collect(),
            plate_offsets: (0..plates)
                .map(|k| (plate_name(k), plate_offset[k]))
                .collect(),
            intercept,
        },
    }
}

impl SyntheticCohort {
    /// The proteins as an Olink-style long CSV: `SampleID, OlinkID, UniProt, Assay, Panel,
    /// PlateID, QC_Warning, LOD, NPX`, one row per sample and assay (missing NPX left empty).
    pub fn olink_long_csv(&self) -> String {
        let o = &self.omics;
        let mut out =
            String::from("SampleID,OlinkID,UniProt,Assay,Panel,PlateID,QC_Warning,LOD,NPX\n");
        for (i, s) in o.samples.iter().enumerate() {
            let plate = s.plate.as_deref().unwrap_or("");
            for (j, f) in o.features.iter().enumerate() {
                let idx = i * o.n_features() + j;
                let npx = o.values[idx].map(|v| format!("{v}")).unwrap_or_default();
                let lod = f
                    .lod_by_plate
                    .get(plate)
                    .map(|v| format!("{v}"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "{},{},{},{},{},{},{},{},{}\n",
                    esc(&s.sample_id),
                    esc(&f.id),
                    esc(f.uniprot.as_deref().unwrap_or("")),
                    esc(f.assay.as_deref().unwrap_or("")),
                    esc(f.panel.as_deref().unwrap_or("")),
                    esc(plate),
                    if o.qc_warning[idx] { "WARN" } else { "PASS" },
                    lod,
                    npx
                ));
            }
        }
        out
    }

    /// The clinical table as CSV.
    pub fn clinical_csv(&self) -> String {
        let d = &self.clinical;
        let mut out = d.names().join(",");
        out.push('\n');
        for i in 0..d.n_rows() {
            let row: Vec<String> = d
                .columns()
                .iter()
                .map(|c| crate::data::text(c, i).map(|t| esc(&t)).unwrap_or_default())
                .collect();
            out.push_str(&row.join(","));
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{import_olink_long, link_clinical, LinkBy, OlinkColumns};
    use rustclinica_data::ingest::read_csv;

    fn small(null: bool) -> SyntheticCohort {
        synthetic_cohort(&SyntheticSpec {
            participants: 200,
            proteins: 60,
            signal_proteins: 6,
            null,
            ..Default::default()
        })
    }

    #[test]
    fn deterministic_and_well_formed() {
        let a = small(false);
        let b = small(false);
        assert_eq!(a.omics, b.omics);
        assert_eq!(a.truth, b.truth);
        a.omics.validate().unwrap();
        assert_eq!(a.omics.n_samples(), 200);
        assert_eq!(a.omics.n_features(), 60);
        assert_eq!(a.truth.signal.len(), 6);
        assert_eq!(a.truth.bad_samples.len(), 6);
        assert_eq!(a.truth.low_detection.len(), 6);
        // A different seed gives different values.
        let c = synthetic_cohort(&SyntheticSpec {
            seed: 7,
            ..a.spec.clone()
        });
        assert_ne!(a.omics.values, c.omics.values);
    }

    #[test]
    fn rates_match_the_spec() {
        let c = synthetic_cohort(&SyntheticSpec {
            participants: 1000,
            proteins: 50,
            ..Default::default()
        });
        let o = &c.omics;
        let total = o.values.len() as f64;
        let missing = o.values.iter().filter(|v| v.is_none()).count() as f64 / total;
        assert!((0.005..0.015).contains(&missing), "missing {missing}");
        let gdm = c.clinical.column("gdm").unwrap().as_numeric().unwrap();
        let prev = gdm.iter().flatten().sum::<f64>() / 1000.0;
        assert!((0.09..0.15).contains(&prev), "prevalence {prev}");
        // Low-detection proteins have far more values below LOD than the rest.
        let share = |id: &str| {
            let j = o.features.iter().position(|f| f.id == id).unwrap();
            (0..o.n_samples())
                .filter(|&i| o.below_lod[i * o.n_features() + j])
                .count() as f64
                / o.n_samples() as f64
        };
        for id in &c.truth.low_detection {
            assert!(share(id) > 0.2, "{id} {}", share(id));
        }
        let normal: Vec<f64> = o
            .features
            .iter()
            .filter(|f| !c.truth.low_detection.contains(&f.id))
            .map(|f| share(&f.id))
            .collect();
        let mean = normal.iter().sum::<f64>() / normal.len() as f64;
        assert!(mean < 0.06, "mean below-LOD share {mean}");
        // QC-warning samples are flagged on every value.
        for b in c
            .truth
            .bad_samples
            .iter()
            .filter(|b| b.kind == "qc_warning")
        {
            let i = o
                .samples
                .iter()
                .position(|s| s.sample_id == b.sample_id)
                .unwrap();
            assert!((0..o.n_features()).all(|j| o.qc_warning[i * o.n_features() + j]));
        }
    }

    #[test]
    fn default_cohort_has_the_documented_shape() {
        let c = synthetic_cohort(&SyntheticSpec::default());
        assert_eq!((c.omics.n_samples(), c.omics.n_features()), (600, 1500));
        assert_eq!(c.truth.signal.len(), 12);
        assert_eq!(c.truth.low_detection.len(), 150);
        assert_eq!(c.truth.plate_offsets.len(), 3);
    }

    #[test]
    fn null_variant_has_no_signal() {
        let c = small(true);
        assert!(c.truth.signal.is_empty());
    }

    #[test]
    fn long_csv_round_trips_through_the_importer() {
        let c = small(false);
        let (d, _) = read_csv(&c.olink_long_csv(), &Default::default()).unwrap();
        let (o, step) = import_olink_long(&d, &OlinkColumns::detect(&d)).unwrap();
        assert_eq!(o.samples.len(), c.omics.samples.len());
        assert_eq!(o.features, c.omics.features);
        assert_eq!(o.values, c.omics.values);
        assert_eq!(o.qc_warning, c.omics.qc_warning);
        // Missing values carry no below-LOD flag either way.
        assert_eq!(o.below_lod, c.omics.below_lod);
        assert_eq!(step.id, "omics_import");
        let (clin, _) = read_csv(&c.clinical_csv(), &Default::default()).unwrap();
        let (linked, _) = link_clinical(&o, &clin, "sample_id", LinkBy::Sample, true).unwrap();
        assert_eq!(linked.clinical.n_rows(), 200);
    }
}
