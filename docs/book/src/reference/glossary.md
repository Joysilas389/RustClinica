# Glossary

**AUROC (C statistic).** Area under the ROC curve: the probability that a randomly chosen patient
with the outcome gets a higher predicted risk than one without. 0.5 is chance, 1.0 is perfect
discrimination. Says nothing about calibration.

**Confidence interval.** RustClinica reports 95% intervals: Hanley–McNeil for AUROC and Wilson
score intervals for sensitivity, specificity, PPV, NPV and accuracy.

**Brier score.** Mean squared difference between predicted risk and the observed outcome (0 or 1).
Lower is better; it reflects both discrimination and calibration.

**Calibration.** Agreement between predicted risks and observed event rates, estimated by logistic
recalibration on logit(p). The **calibration slope** (ideal 1) below 1 suggests overfitting (predictions too extreme); the **calibration
intercept** (ideal 0) reflects overall over- or under-prediction.

**Cross-validation (k-fold).** Splitting the training set into k folds stratified by outcome,
training on k − 1 and evaluating on the remaining fold, k times. Used to compare and tune models
without touching the test set.

**Data layers.** Raw, cleaned, and model-ready (preprocessed) versions of the data, each with its
own lineage in the GlassBox record.

**Case mix.** The characteristics of the patients in a cohort (age, severity, comorbidity, how often
tests are done). Differences in case mix are the main reason performance changes between settings.

**Events per variable (EPV).** Number of outcome events divided by the number of candidate
predictor parameters; a rough guide to overfitting risk. See Riley et al. (2019) for formal sample
size calculations.

**Experiment id.** SHA-256 of the dataset, the configuration and the engine version. Same inputs,
same id.

**External validation.** Testing a developed model, unchanged, on patients from another setting or
period. Distinct from internal validation (a held-out test set or cross-validation from the same
data).

**Fairness screen.** Test-set performance per subgroup with intervals, flagging gaps of 0.10 or more
in AUROC, sensitivity, specificity, PPV or NPV. Groups under 30 patients, or proportions with fewer
than 5 patients in the denominator, are not compared. A flag is a prompt to investigate, not proof
of bias.

**GlassBox.** RustClinica's execution record: for each step, the method, parameters, inputs,
outputs, warnings, limitations and the exact Rust source that ran.

**Leakage.** Information from the test set (or from the future) influencing model development, for
example computing imputation medians on all data. RustClinica fits every transformation on
training rows only.

**Missing indicator.** A 0/1 feature recording that a value was missing before imputation, since
missingness itself can carry clinical information.

**Observed/expected (O/E) ratio.** Number of observed events divided by the sum of predicted risks.
Above 1 the model under-predicts, below 1 it over-predicts.

**Out-of-bag (OOB) AUROC.** For a random forest, AUROC computed for each training patient using only
the trees that did not see that patient in their bootstrap sample.

**Permutation importance.** The drop in test AUROC when one feature's values are shuffled. Measures
how much the model relies on a feature, not whether it causes the outcome.

**Plausibility rule.** A minimum and maximum for a clinical variable, with unit and written
rationale. Values outside it are set missing, excluded or kept, as configured.

**PPV / NPV.** Positive and negative predictive value at the chosen threshold: the share of
patients flagged (or not flagged) whose outcome was positive (or negative). Depend on prevalence.

**Recalibration.** Updating a model's risk level (intercept) and spread (slope) for a new setting with
`logit(p_new) = a + b·logit(p)`. RustClinica suggests it during external validation but never
applies it.

**Results hash.** SHA-256 of all deterministic results of an experiment. Reproduction succeeds when
a re-run produces the same results hash.

**Sensitivity / specificity.** Share of patients with (without) the outcome correctly classified at
the chosen threshold.

**Stratified split.** A train/test split that keeps the outcome rate the same in both parts.

**TRIPOD+AI.** The reporting guideline for clinical prediction models that use regression or
machine learning (Collins et al., 2024).
