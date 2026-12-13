# 16. Early-warning scores and trajectories

**Goal:** score NEWS2 and qSOFA at every set of observations on a ward chart, follow each
patient's vital signs over time, and audit whether observations were repeated as often as the
score called for.

**Program:** `crates/rustclinica/examples/16_early_warning.rs`. Run it with
`cargo run -p rustclinica --example 16_early_warning`.

The data is a synthetic ward chart of 40 adult patients, one row per set of observations, with
the columns `patient_id`, `charted_at` (date and time), `resp_rate`, `spo2`, `on_oxygen`,
`spo2_scale`, `systolic_bp`, `heart_rate`, `acvpu` and `temperature`. Some patients stay well,
some deteriorate, some recover, and a few have hypercapnic respiratory failure and are scored on
SpO2 scale 2. About 2.5% of values are blank, as on a real chart. Get the file with
`rustclinica sample ward > ward.csv`, or open the Early Warning
workspace in the web app and choose **synthetic ward chart**.

> NEWS2 and qSOFA support the judgement of trained staff; they do not replace it. NEWS2 is
> validated for adults and not in pregnancy. Use synthetic data, or clinical data only with the
> legal, ethical and institutional authorisation it needs.

## One score by hand

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/16_early_warning.rs:score}}
```

```text
NEWS2 10 (high risk, red score: false); monitor continuously
```

`news2` follows the Royal College of Physicians' NEWS2 (2017). Each of the seven parameters
scores 0 to 3 (supplemental oxygen scores 2). The total sets the clinical risk: 0–4 low, 5–6
medium, 7 or more high. A score of 3 in any single parameter (a *red score*) raises low risk to
"low–medium" and calls for an urgent ward-based review. The result also gives the RCP's minimum
monitoring frequency: 12-hourly at 0, every 4–6 hours at 1–4 (`low_hours`, 6 by default),
hourly at 5–6 or a red score, and continuous at 7 or more.

Consciousness accepts ACVPU letters or words, or a GCS total (15 is alert; 3–14 counts as new
confusion, which may not be true for a patient whose GCS is chronically below 15). On SpO2 scale
2, saturations of 88–92% score 0, and saturations of 93% or more score only when the patient is
on oxygen. Use scale 2 only for patients with confirmed hypercapnic respiratory failure, as
decided by a clinician.

When a parameter is missing the score is incomplete. Its total covers the parameters that were
measured, and it gets a risk band only when no value of the missing parameters could change the
band. Otherwise the band is unknown.

`qsofa` (Seymour 2016) counts a respiratory rate of 22 or more, systolic BP of 100 or less and
altered mentation; 2 or more is positive. It is a prompt to consider sepsis, not a diagnosis.

## A ward chart

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/16_early_warning.rs:chart}}
```

```text
patient: patient_id, time: charted_at, SpO2 scale: Some("spo2_scale")
40 patients, 631 observation sets, 86% complete
reached medium risk 17, high risk 14, positive qSOFA 12
next observations on time: 281 of 341
```

`early_warning_spec` finds the columns by name; check each one, or build an `EwsSpec` yourself.
Times can be date-times (`2026-03-01 08:00`, ISO 8601 with or without a time zone) or numbers in
minutes, hours or days. Values outside plausible ranges (for example a respiratory rate above 80
or an SpO2 below 40%) are treated as missing and listed in the GlassBox step's exclusions, so a
typing error cannot raise or lower a score silently.

The monitoring audit asks, for every set of observations except each patient's last, whether
the next set came within the interval its score called for. Sets at high risk call for
continuous monitoring and are counted separately, because a charted interval cannot show
whether continuous monitoring happened. Sets with an unknown band are not audited.

## One patient's course

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/16_early_warning.rs:patient}}
```

```text
W006: medium at 31.6 h, high at 34.6 h, max NEWS2 16
  respiratory rate   15.0 →   25.0  (+0.42/h over the last 24 h)
  systolic BP       129.0 →   60.0  (-1.55/h over the last 24 h)
  pulse              84.0 →  127.0  (+1.37/h over the last 24 h)
  temperature        36.6 →   38.6  (+0.07/h over the last 24 h)
  NEWS2               0.0 →   12.0  (+0.59/h over the last 24 h)
```

Times are hours from the patient's first observation. Each trend is an ordinary least-squares
slope per hour over the whole stay and over the trend window (24 hours by default) ending at
the last observation. A slope describes the chart; it is not a forecast and has no confidence
interval.

In the web app the patient view draws NEWS2 over time with the medium and high bands shaded,
open circles where a single parameter scored 3, gray dots for incomplete sets, and dashed lines
at the first medium and high scores. Small multiples show each vital sign with the values that
score 2 or more shaded. Every figure exports as SVG or PNG at 300 or 600 dpi.

## Tables and reports

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/16_early_warning.rs:export}}
```

```text
Patient,Observations,Hours,Max NEWS2,Highest band,Hours to medium,Hours to high,Late,NEWS2 trend /24 h
# Early-warning report
```

`cohort_table` and `patient_table` render in Markdown, HTML, LaTeX or CSV. The same analysis
runs from the command line and the REST API:

```sh
rustclinica sample ward > ward.csv
rustclinica ews-spec ward.csv > ews.json
rustclinica ews ward.csv ews.json > ews_report.json
rustclinica ews-report ward.csv ews.json > ews_report.md
rustclinica ews-report ward.csv ews.json --format csv > patients.csv
```

The report carries a `report_id` derived from the data, the spec and the engine version, and a
`results_sha256` that excludes timings, so two runs on the same chart can be compared exactly.

## References

* Royal College of Physicians. *National Early Warning Score (NEWS) 2: Standardising the
  assessment of acute-illness severity in the NHS.* London: RCP, 2017.
* Seymour CW, et al. Assessment of clinical criteria for sepsis. *JAMA* 2016;315(8):762–774.
