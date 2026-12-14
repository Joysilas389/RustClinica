//! A clinical prediction study: one dataset, one outcome, one analysis plan.

use crate::experiment::{Comparison, Experiment};
use rustclinica_bias::SubgroupSpec;
use rustclinica_core::{Dataset, Error, Result};
use rustclinica_engine::{
    default_config, inspect_source, run_pipeline_source, verify_reproduction_source, DataSource,
    ExperimentRecord, Inspection, PipelineConfig, ReproductionReport, TuningConfig,
};
use rustclinica_ml::ModelConfig;
use rustclinica_quality::{ImplausibleAction, PlausibilityRule};
use std::path::Path;

#[derive(Clone)]
enum Data {
    Csv(String),
    Parquet(Vec<u8>),
}

/// A patient subgroup column for the fairness screen.
pub struct Subgroup;

impl Subgroup {
    /// A categorical column (for example sex or ethnicity): one group per level.
    pub fn category(column: &str) -> SubgroupSpec {
        SubgroupSpec {
            column: column.into(),
            cut_points: vec![],
        }
    }

    /// A numeric column split into bands at `cut_points` (for example age at
    /// `[40.0, 65.0, 80.0]` gives `<40`, `40 to <65`, `65 to <80` and `≥80`).
    pub fn bands(column: &str, cut_points: impl Into<Vec<f64>>) -> SubgroupSpec {
        SubgroupSpec {
            column: column.into(),
            cut_points: cut_points.into(),
        }
    }
}

/// A study: the original data (never modified) plus the analysis plan
/// ([`PipelineConfig`]). Builder methods refine the plan; [`Study::run`]
/// executes it.
///
/// When created, the plan is RustClinica's suggestion for the dataset: the
/// outcome is guessed from common names (`outcome`, `death`, `mortality`, …),
/// identifier-like columns are excluded, default physiological plausibility
/// rules are matched to vital-sign and laboratory columns, and sex, ethnicity
/// and age are proposed as fairness subgroups. **Always confirm the outcome
/// and features** with [`Study::outcome`] and [`Study::features`].
#[derive(Clone)]
pub struct Study {
    data: Data,
    dataset: Dataset,
    config: PipelineConfig,
}

impl Study {
    /// Load CSV text (header row required). Empty cells and `NA`, `N/A`,
    /// `NaN`, `NULL`, `?` and `.` are missing values.
    pub fn from_csv(csv: &str) -> Result<Study> {
        Self::new(Data::Csv(csv.to_string()))
    }

    /// Load the bytes of an Apache Parquet file.
    pub fn from_parquet(bytes: Vec<u8>) -> Result<Study> {
        Self::new(Data::Parquet(bytes))
    }

    /// Load a `.csv` or `.parquet` file (chosen by extension).
    pub fn from_path(path: impl AsRef<Path>) -> Result<Study> {
        let path = path.as_ref();
        let io = |e: std::io::Error| Error::Ingestion(format!("{}: {e}", path.display()));
        let is_parquet = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("parquet"));
        if is_parquet {
            Self::from_parquet(std::fs::read(path).map_err(io)?)
        } else {
            Self::from_csv(&std::fs::read_to_string(path).map_err(io)?)
        }
    }

    fn new(data: Data) -> Result<Study> {
        let (dataset, _) = Self::source_of(&data).load()?;
        let config = default_config(&dataset);
        Ok(Study {
            data,
            dataset,
            config,
        })
    }

    fn source_of(data: &Data) -> DataSource<'_> {
        match data {
            Data::Csv(s) => DataSource::Csv(s),
            Data::Parquet(b) => DataSource::Parquet(b),
        }
    }

    pub(crate) fn source(&self) -> DataSource<'_> {
        Self::source_of(&self.data)
    }

    fn require_column(&self, name: &str) -> Result<()> {
        self.dataset.index_of(name).map(|_| ())
    }

    /// The original dataset (Layer 1), exactly as loaded.
    pub fn dataset(&self) -> &Dataset {
        &self.dataset
    }

    /// The current analysis plan.
    pub fn config(&self) -> &PipelineConfig {
        &self.config
    }

    /// Replace the analysis plan (for example one loaded from JSON).
    pub fn with_config(mut self, config: PipelineConfig) -> Study {
        self.config = config;
        self
    }

    /// Set the binary outcome column and the value that means "event".
    /// Features are reset to every other non-identifier column.
    pub fn outcome(mut self, column: &str, positive_value: &str) -> Result<Study> {
        self.require_column(column)?;
        self.config.target = column.into();
        self.config.positive_label = positive_value.into();
        self.config.subgroups.retain(|s| s.column != column);
        self.reset_features();
        Ok(self)
    }

    fn reset_features(&mut self) {
        self.config.features = self
            .dataset
            .names()
            .iter()
            .filter(|n| **n != self.config.target && !self.config.id_columns.contains(n))
            .cloned()
            .collect();
    }

    /// Mark record-identifier columns: never features, ignored when looking
    /// for duplicate rows.
    pub fn id_columns<I, S>(mut self, columns: I) -> Result<Study>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for c in columns {
            let c = c.as_ref();
            self.require_column(c)?;
            if !self.config.id_columns.iter().any(|x| x == c) {
                self.config.id_columns.push(c.into());
            }
            self.config.features.retain(|f| f != c);
        }
        Ok(self)
    }

    /// Use exactly these predictor columns.
    pub fn features<I, S>(mut self, columns: I) -> Result<Study>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut f = Vec::new();
        for c in columns {
            self.require_column(c.as_ref())?;
            f.push(c.as_ref().to_string());
        }
        self.config.features = f;
        Ok(self)
    }

    /// Remove predictors (for example variables only known after the
    /// prediction time, which would leak the outcome).
    pub fn drop_features<I, S>(mut self, columns: I) -> Study
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for c in columns {
            self.config.features.retain(|f| f != c.as_ref());
        }
        self
    }

    /// Add or replace a physiological plausibility rule for a column.
    pub fn plausibility_rule(
        mut self,
        column: &str,
        min: f64,
        max: f64,
        unit: &str,
        rationale: &str,
    ) -> Result<Study> {
        self.require_column(column)?;
        self.config
            .plausibility_rules
            .retain(|r| r.column != column);
        self.config.plausibility_rules.push(PlausibilityRule {
            column: column.into(),
            min,
            max,
            unit: unit.into(),
            rationale: rationale.into(),
        });
        Ok(self)
    }

    /// What to do with implausible values (default: set them missing, so they
    /// are imputed and the change is recorded).
    pub fn on_implausible(mut self, action: ImplausibleAction) -> Study {
        self.config.implausible_action = action;
        self
    }

    /// Fraction of patients held out for testing (default 0.25).
    pub fn test_fraction(mut self, f: f64) -> Study {
        self.config.test_fraction = f;
        self
    }

    /// Seed for the split, cross-validation and permutations (default 20260101).
    pub fn seed(mut self, seed: u64) -> Study {
        self.config.seed = seed;
        self
    }

    /// Keep every row of a patient (or other cluster) in the same partition and fold. Use it
    /// when a patient contributes several rows. The column is marked as an identifier.
    pub fn group_by(self, column: &str) -> Result<Study> {
        let mut s = self.id_columns([column])?;
        s.config.group_column = Some(column.into());
        Ok(s)
    }

    /// Stratified k-fold cross-validation on the training patients (0 = off).
    pub fn cv_folds(mut self, k: usize) -> Study {
        self.config.cv_folds = k;
        self
    }

    /// Probability threshold for sensitivity, specificity and PPV (default 0.5).
    pub fn threshold(mut self, t: f64) -> Study {
        self.config.threshold = t;
        self
    }

    /// Subgroups for the fairness screen (replaces the suggestion).
    pub fn subgroups(mut self, specs: impl IntoIterator<Item = SubgroupSpec>) -> Study {
        self.config.subgroups = specs.into_iter().collect();
        self
    }

    /// Choose the penalty of a ridge, LASSO or elastic-net model by
    /// cross-validation on the training partition (needs `cv_folds` ≥ 2). The
    /// candidate with the lowest mean held-out log loss is used; the model's own
    /// penalty is ignored. See [`Model::penalty_grid`](crate::Model::penalty_grid).
    pub fn tune_penalty(mut self, candidates: impl Into<Vec<f64>>) -> Study {
        self.config.tuning = Some(TuningConfig {
            penalties: candidates.into(),
        });
        self
    }

    /// Stop tuning; use the model's own penalty.
    pub fn no_tuning(mut self) -> Study {
        self.config.tuning = None;
        self
    }

    /// Profile, data-quality report and the suggested plan, without training.
    pub fn inspect(&self) -> Result<Inspection> {
        inspect_source(self.source())
    }

    /// Run the full pipeline with `model` and return the experiment.
    pub fn run(&self, model: ModelConfig) -> Result<Experiment> {
        let mut cfg = self.config.clone();
        cfg.model = model;
        run_pipeline_source(self.source(), &cfg).map(Experiment::new)
    }

    /// Run several models on the same cleaning, split, preprocessing and seed.
    pub fn compare(&self, models: impl IntoIterator<Item = ModelConfig>) -> Result<Comparison> {
        let experiments = models
            .into_iter()
            .map(|m| {
                // Penalty tuning applies only to the penalised logistic models.
                let penalised = matches!(
                    m,
                    ModelConfig::LogisticRegression { .. } | ModelConfig::ElasticNetLogistic { .. }
                );
                if penalised || self.config.tuning.is_none() {
                    self.run(m)
                } else {
                    self.clone().no_tuning().run(m)
                }
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Comparison::new(experiments))
    }

    /// Re-run a recorded experiment on this study's data and compare hashes.
    pub fn reproduce(&self, record: &ExperimentRecord) -> Result<ReproductionReport> {
        verify_reproduction_source(self.source(), record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Model;

    #[test]
    fn compare_with_tuning_tunes_only_penalised_models() {
        let study = Study::from_csv(&crate::sample_dataset())
            .unwrap()
            .outcome("outcome", "1")
            .unwrap()
            .id_columns(["patient_id"])
            .unwrap()
            .tune_penalty(vec![0.1, 1.0, 10.0]);
        let c = study
            .compare([Model::lasso(1.0), Model::decision_tree()])
            .unwrap();
        assert!(c.experiments()[0].tuning().is_some());
        assert!(c.experiments()[1].tuning().is_none());
    }
}
