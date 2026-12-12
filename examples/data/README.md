# Sample data

## `synthetic_deterioration.csv`

**Entirely synthetic.** No row describes a real person. Identifiers (`SYN-00001`…) are sequential labels.
The file is generated deterministically by `rustclinica_engine::sample::generate()` (seed 2026) and CI
checks that the committed file still matches the generator:

```sh
cargo run -p rustclinica-cli -- sample > examples/data/synthetic_deterioration.csv
```

### Columns

| Column | Type | Description |
|---|---|---|
| `patient_id` | text | Synthetic identifier (`SYN-D…` for injected duplicates) |
| `age` | years | 18–88 |
| `sex` | F/M | |
| `admission_type` | emergency / elective / transfer | |
| `diabetes` | yes/no | |
| `heart_rate` | beats/min | |
| `systolic_bp` | mmHg | |
| `resp_rate` | breaths/min | |
| `temperature` | °C | |
| `spo2` | % | |
| `wbc` | 10⁹/L | |
| `lactate` | mmol/L | |
| `creatinine` | mg/dL | |
| `outcome` | 0/1 | Simulated in-hospital deterioration |

### Generating model

A latent severity `s ~ N(0,1)` (+0.6 for emergency admissions) drives the vital signs and laboratory
values with noise. The outcome is Bernoulli with

```
logit P(outcome = 1) = −2.6 + 0.030(age − 55) + 0.020(HR − 85) − 0.018(SBP − 125) + 0.10(RR − 18)
                       + 0.55(lactate − 1.5) + 0.35(creatinine − 1.0) − 0.06(SpO₂ − 96)
                       + 0.35·diabetes + 0.45·emergency − 0.10·female
```

Because the predictors are correlated through the latent severity, a fitted model's coefficients and
importances need not mirror these values one-for-one.

### Deliberate data-quality problems

| Problem | Details |
|---|---|
| Missing values (MCAR) | lactate ≈17%, creatinine ≈6% (`NA`), temperature ≈3% |
| Implausible values | heart_rate 999 (row 15), age −1 (row 204), temperature 98.6 (°F entered in a °C field, row 378), spo2 150 (row 513), systolic_bp 0 (row 641), age 212 (row 906) |
| Missing outcome | rows 89, 432, 778, 1011 |
| Duplicate records | 8 rows (`SYN-D0001`–`SYN-D0008`) repeat earlier records under a new identifier |

Row numbers are 1-based data rows (header excluded), the same numbering GlassBox uses.
