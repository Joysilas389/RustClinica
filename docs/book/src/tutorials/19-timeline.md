# 19. Patient timeline

**Goal:** review a single patient's clinical course on one time axis — vital signs and laboratory
tracks with adult reference ranges and PELT change points, early-warning scores (NEWS2 and qSOFA),
clinical events and state changes, and landmark risk windows — backed by a deterministic GlassBox
trace.

**Program:** `crates/rustclinica/examples/19_timeline.rs`. Run it with
`cargo run -p rustclinica --example 19_timeline`.

This tutorial uses two synthetic datasets built into RustClinica:

* **`inpatient`** (`rustclinica sample inpatient > inpatient.csv`): 300 simulated adults observed
  every 4–8 hours for up to five days from admission, with vitals (`heart_rate`, `resp_rate`,
  `sbp`), labs (`lactate`, `creatinine`) and a deterioration indicator (`deteriorated`).
* **`ward`** (`rustclinica sample ward > ward.csv`): 40 simulated ward patients with full NEWS2
  observation sets, supplemental oxygen interventions and consciousness (`acvpu`) recordings.

You can also open **Patient Timeline** in the web app and choose **synthetic inpatient courses** or
**synthetic ward observations**. Every row is synthetic; no row is a real person.

## Why a single-patient timeline

Cohort summaries and prediction models tell you how a population behaves, but clinical review and
error analysis happen one patient at a time. When a model flags a patient or a ward audit shows a
late escalation, you want to see *what actually happened*: which vital signs drifted first, when
lactate or creatinine crossed reference limits, where a sustained mean shift began, when NEWS2
escalated or oxygen was started, and which landmark prediction windows included the patient.

The timeline workspace is a **descriptive clinical review** tool. It shows what was charted and
where statistical shifts occurred; it does not alert, diagnose, recommend treatment, or replace
clinical judgement.

## Detecting the timeline specification

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/19_timeline.rs:inpatient_detect}}
```

```text
patient: patient_id, time: hours
vitals: ["heart_rate", "resp_rate", "sbp"]
labs: ["lactate", "creatinine"]
events: ["deteriorated"]
landmarks (h): [6.0, 12.0, 24.0, 48.0]
```

`timeline_spec` inspects the dataset and classifies columns by name:

* `patient` and `time` identify the patient and observation clock (numeric times in `time_unit`,
  or ISO 8601 date-times expressed as hours since each patient's first observation);
* `vitals` and `labs` separate bedside physiological tracks from laboratory measurements;
* `events` and `states` collect binary indicators, interventions (such as supplemental oxygen) and
  categorical clinical states (such as ACVPU or ward);
* `ews` is populated automatically whenever NEWS2/qSOFA vital-sign columns are present;
* `landmark_times_hours` and `landmark_horizon_hours` (default 24 hours) configure the landmark
  risk windows overlaid on the timeline.

## Vital-sign and laboratory tracks

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/19_timeline.rs:inpatient_tracks}}
```

```text
Selected patient A0188 (18 observations, 0.2–89.7 h)
  heart_rate       (vital) n=17 last= 130.0  ref=60.0–100.0 bpm     out_of_range=4  change_points=[83.5]
  resp_rate        (vital) n=18 last=  27.0  ref=12.0–20.0 /min     out_of_range=5  change_points=[81.1]
  sbp              (vital) n=18 last=  83.0  ref=90.0–140.0 mmHg    out_of_range=2  change_points=[33.2, 81.1]
  lactate          (lab  ) n=10 last=   4.0  ref=0.5–2.0 mmol/L     out_of_range=5  change_points=[81.1]
  creatinine       (lab  ) n=18 last=   2.2  ref=0.6–1.3 mg/dL      out_of_range=18  change_points=[83.5]
```

When `patient_id` is `None`, RustClinica deterministically selects the highest-acuity patient in
the cohort (prioritising event presence, peak NEWS2, out-of-range count, and lexical ID) so that
the first view opens on an informative course. Pass `Some("A0001")` — or `--patient A0001` on the
CLI — to inspect any patient.

For each vital-sign and laboratory track, the engine computes:

* **Adult reference ranges and out-of-range flags:** each point is classified as `Normal`, `Low`,
  `High`, or `Unknown` against built-in general adult reference ranges (for example, heart rate
  60–100 bpm, respiratory rate 12–20 /min, SBP 90–140 mmHg, lactate 0.5–2.0 mmol/L, creatinine
  0.6–1.3 mg/dL). These are general adult ranges and do not account for pregnancy, paediatrics, or
  individualised clinical targets.
* **PELT change-point detection:** tracks with at least `2 * min_segment` observations (default
  `min_segment = 4`) are segmented with PELT (mean-shift cost and a BIC-style penalty) to locate
  level shifts (`change_points_hours`) and summarise each piecewise segment's mean, SD and
  least-squares slope per hour. Here, respiratory rate, systolic BP and lactate all shift at
  81.1 hours, followed by heart rate and creatinine at 83.5 hours — several hours before
  deterioration is recorded at 89.7 hours.

## Events and landmark risk windows

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/19_timeline.rs:inpatient_context}}
```

```text
Events (1):
   89.7 h  [event       ] deteriorated: deteriorated

Landmark windows (4):
  L= 6.0 h (+24 h): at_risk=true  status=at risk (event-free)
  L=12.0 h (+24 h): at_risk=true  status=at risk (event-free)
  L=24.0 h (+24 h): at_risk=true  status=at risk (event-free)
  L=48.0 h (+24 h): at_risk=true  status=at risk (event-free)
```

Event markers fall into three categories (`EventKind`):

* `Event`: clinical outcome or deterioration indicators;
* `Intervention`: treatments or escalations such as supplemental oxygen;
* `StateChange`: transitions in categorical clinical states such as consciousness (ACVPU) or SpO2
  scale.

Each configured landmark `(L, L + H]` is evaluated for the selected patient (`LandmarkStatus`):
whether the patient was at risk and had the event within the horizon (`AtRiskEvent`), remained
event-free (`AtRiskEventFree`), was censored before the horizon (`AtRiskCensored`), had the event
before the landmark (`EventBeforeLandmark`), or was not observed at the landmark
(`NotYetObserved`). For patient `A0188`, deterioration happens at 89.7 hours, so all four default
windows (6, 12, 24 and 48 hours + 24 hours) are at risk and event-free; a landmark at 72 hours
would capture the event within its 24-hour horizon.

## Early-warning trajectory and cohort roster

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/19_timeline.rs:ward_ews}}
```

```text
Ward patient W016: peak NEWS2 = Some(17), peak risk = Some(High), EWS points = 31
    0.0 h: NEWS2=Some(1) (Some(Low))  qSOFA=Some(0)  red=false
   11.3 h: NEWS2=Some(2) (Some(Low))  qSOFA=Some(0)  red=false
   16.5 h: NEWS2=Some(0) (Some(Low))  qSOFA=Some(0)  red=false
   22.2 h: NEWS2=Some(0) (Some(Low))  qSOFA=Some(0)  red=false
   27.2 h: NEWS2=Some(1) (Some(Low))  qSOFA=Some(0)  red=false
Oxygen/intervention markers: 3
Cohort roster: 40 patients (first 3):
  W001     obs=6  span=54.7 h  peak_news2=Some(0)  events=0  oor=0
  W002     obs=27 span=76.3 h  peak_news2=Some(9)  events=8  oor=41
  W003     obs=10 span=52.4 h  peak_news2=Some(1)  events=0  oor=11
```

On the ward chart, `timeline` also computes the NEWS2 (RCP 2017) and qSOFA (Sepsis-3) trajectory
strip at every observation — including the risk band, measured component count, and whether any
individual parameter scored 3 (`any_red_score`) — alongside oxygen intervention markers and a full
cohort roster (`patients()`) summarising observation count, stay span, peak NEWS2, event count and
out-of-range count for every patient in the file.

## GlassBox provenance and reproducibility

```rust,ignore
{{#include ../../../../crates/rustclinica/examples/19_timeline.rs:provenance}}
```

```text
GlassBox trace (4 steps): ["ingest", "timeline_roster", "timeline_tracks", "timeline_context"]
report_id:      1e1b592c2d9e
results_sha256: 1bf4bf449806
```

Every timeline run records four GlassBox steps (`ingest`, `timeline_roster`, `timeline_tracks`,
`timeline_context`) with embedded Rust source, parameters, counts, warnings and limitations. Both
`report_id` (derived from dataset, specification and engine version) and `results_sha256`
(derived from the complete result excluding step timings) are identical across repeated runs in
Rust, the CLI, the REST API and the browser.

## Reproduce from the command line

```sh
rustclinica sample inpatient > inpatient.csv
rustclinica timeline-spec inpatient.csv > timeline.json   # inspect or edit tracks, events, landmarks
rustclinica timeline inpatient.csv timeline.json > timeline_report.json
rustclinica timeline-report inpatient.csv --patient A0188 > patient_A0188.md
rustclinica timeline-report inpatient.csv --patient A0188 --format latex > tracks.tex
```

In the web app, open **Patient Timeline** to switch between patients from the cohort roster,
inspect stacked vital/lab tracks with shaded reference bands and PELT change-point markers, view
the NEWS2/qSOFA trajectory strip, event markers and landmark windows, export publication tables
(Markdown, HTML, LaTeX, CSV) or Markdown reports, and inspect the GlassBox trace.
