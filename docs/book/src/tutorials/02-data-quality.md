# 2. Data quality and cleaning

**Goal:** find data problems before modelling, decide how to handle them, and keep a verifiable
record of every change.

**Program:** `crates/rustclinica/examples/02_data_quality.rs`.

## Inspect without training

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/02_data_quality.rs:inspect}}
```

```text
1208 rows, 14 columns, quality score 30/100
[Info] age: 1 far-out values beyond Tukey fences (k = 3)
[Warning] lactate: 203 missing values (16.8%)
[Error] age: 2 values outside plausible range [0, 120] years
[Error] heart_rate: 1 values outside plausible range [20, 300] beats/min
[Error] temperature: 1 values outside plausible range [25, 45] °C
[Warning] (dataset): 8 rows duplicate an earlier row
...
```

Issues have a severity, a column, the affected source rows and an exact count.
- **Errors** are plausibility violations: values that cannot be physiological, such as a temperature
  of 98.6 entered in Fahrenheit in a Celsius column.
- **Warnings** flag substantial missingness and duplicates.
- **Info** flags statistical outliers, which may be real (for example a very high lactate in a
  septic patient). They are reported but never changed automatically.

## Plausibility rules

RustClinica matches default rules to common clinical column names (age, heart rate, blood pressure,
respiratory rate, temperature, SpO₂, white cell count, creatinine and others). Add your own or
override them:

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/02_data_quality.rs:rules}}
```

`ImplausibleAction` decides what happens to violations:

* `SetMissing` (default): the value becomes missing and is then imputed.
* `ExcludeRow`: the whole admission is excluded.
* `Keep`: report only.

## Every change is recorded

```rust,noplayground
{{#include ../../../../crates/rustclinica/examples/02_data_quality.rs:changes}}
```

```text
row 204: age -1 -> <missing> (age outside plausible range [0, 120] years)
row 15: heart_rate 999 -> <missing> (heart_rate outside plausible range [20, 300] beats/min)
row 378: temperature 98.6 -> <missing> (temperature outside plausible range [25, 45] °C)
row 1201 excluded: exact duplicate of source row 34
...
```

Report these counts in your study's participant flow, in the TRIPOD+AI item on data preparation.
