# Evaluation and uncertainty

All metrics are computed on held-out test patients and reported with uncertainty.

| Metric | Meaning | Interval |
|---|---|---|
| **AUROC** (c-statistic) | Probability that a random patient with the outcome gets a higher risk than one without. 0.5 is chance. | Hanley–McNeil 95% CI |
| **Sensitivity, specificity, PPV, NPV, accuracy** | Classification at the chosen threshold. | Wilson score 95% interval |
| **Brier score** | Mean squared error of predicted risks (lower is better). It depends on prevalence. | – |
| **Calibration slope** | From logistic recalibration. 1 is ideal; below 1 means predictions are too extreme (typical of overfitting). | – |
| **Calibration intercept, calibration-in-the-large** | Systematic over- or under-prediction. | – |
| **Calibration table** | Observed versus predicted risk by decile. | – |

## Reading results responsibly

* **Discrimination is not calibration.** A model can rank patients well yet give wrong absolute
  risks. Check both.
* **Thresholds are clinical decisions.** Sensitivity and specificity change with the threshold.
  Choose it from the clinical cost of missed events versus false alarms, not to maximise a metric.
* **Intervals matter.** With 44 events in the test set, an AUROC of 0.79 has a 95% CI of roughly
  0.71–0.88. Two models whose intervals overlap widely are not shown to differ.
* **Internal validation is optimistic.** A single split from one source is not external validation.
  Performance must be confirmed in new data from the intended setting before clinical use.
