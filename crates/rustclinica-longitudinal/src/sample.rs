//! A synthetic ward observation chart: repeated vital signs for adult inpatients, some of whom
//! deteriorate. Entirely simulated; no real patient is represented.

use rustclinica_core::rng::Rng;

#[derive(Clone, Copy, PartialEq)]
enum Course {
    Stable,
    /// Develops sepsis-like deterioration from the given hour.
    Deteriorates(f64),
    /// Chronic hypercapnic lung disease on SpO2 scale 2.
    Copd,
    /// Admitted unwell, improves.
    Recovers,
}

fn clock(hours: f64) -> String {
    // Hours from 2026-03-02 00:00 (a Monday) to a date and time.
    let mins = (hours * 60.0).round() as i64;
    let (day, min) = (mins.div_euclid(1440), mins.rem_euclid(1440));
    let month_days = [31, 30, 31, 30];
    let (mut m, mut d) = (3, 2 + day);
    for len in month_days {
        if d <= len {
            break;
        }
        d -= len;
        m += 1;
    }
    format!("2026-{m:02}-{d:02} {:02}:{:02}", min / 60, min % 60)
}

/// The chart as CSV: `patient_id, charted_at, resp_rate, spo2, on_oxygen, spo2_scale,
/// systolic_bp, heart_rate, acvpu, temperature`. Deterministic for a seed.
pub fn ward_observations_csv(patients: usize, seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let mut out = String::from("patient_id,charted_at,resp_rate,spo2,on_oxygen,spo2_scale,systolic_bp,heart_rate,acvpu,temperature\n");
    for p in 0..patients {
        let u = rng.next_f64();
        let course = if u < 0.58 {
            Course::Stable
        } else if u < 0.8 {
            Course::Deteriorates(18.0 + 30.0 * rng.next_f64())
        } else if u < 0.9 {
            Course::Copd
        } else {
            Course::Recovers
        };
        let admit = 24.0 * rng.next_f64() * 3.0 + 6.0;
        let stay = 48.0 + 36.0 * rng.next_f64();
        // Each patient's own baseline.
        let base_rr = 15.0 + 2.0 * rng.normal();
        let base_hr = 76.0 + 9.0 * rng.normal();
        let base_sbp = 128.0 + 14.0 * rng.normal();
        let base_t = 36.8 + 0.25 * rng.normal();
        let mut t = 0.0;
        while t <= stay {
            // How unwell the patient is now, 0 to 1.
            let sev: f64 = match course {
                Course::Stable | Course::Copd => 0.0,
                Course::Deteriorates(onset) => ((t - onset) / 16.0).clamp(0.0, 1.0),
                Course::Recovers => (1.0 - t / 36.0).clamp(0.0, 1.0) * 0.75,
            };
            let copd = course == Course::Copd;
            let rr = base_rr + 11.0 * sev + if copd { 4.0 } else { 0.0 } + 1.5 * rng.normal();
            let mut spo2 = if copd { 89.5 } else { 97.0 } - 6.0 * sev + 1.0 * rng.normal();
            let on_o2 = if copd {
                rng.next_f64() < 0.3
            } else {
                spo2 < 93.5
            };
            if on_o2 && !copd {
                spo2 += 3.0;
            }
            let sbp = base_sbp - 38.0 * sev + 7.0 * rng.normal();
            let hr = base_hr + 38.0 * sev + 5.0 * rng.normal();
            let temp = base_t + 2.0 * sev + 0.2 * rng.normal();
            let acvpu = if sev > 0.8 && rng.next_f64() < 0.6 {
                if rng.next_f64() < 0.75 {
                    "C"
                } else {
                    "V"
                }
            } else {
                "A"
            };
            let blank = |rng: &mut Rng, s: String| {
                if rng.next_f64() < 0.025 {
                    String::new()
                } else {
                    s
                }
            };
            let row = [
                format!("W{:03}", p + 1),
                clock(admit + t),
                blank(&mut rng, format!("{:.0}", rr.max(6.0))),
                blank(&mut rng, format!("{:.0}", spo2.clamp(70.0, 100.0))),
                blank(&mut rng, (if on_o2 { "yes" } else { "no" }).to_string()),
                (if copd { "2" } else { "1" }).to_string(),
                blank(&mut rng, format!("{:.0}", sbp.max(60.0))),
                blank(&mut rng, format!("{:.0}", hr.max(35.0))),
                acvpu.to_string(),
                blank(&mut rng, format!("{:.1}", temp)),
            ];
            out.push_str(&row.join(","));
            out.push('\n');
            // Observations come more often as the patient worsens, not always on time.
            let due: f64 = if sev > 0.45 {
                1.0
            } else if sev > 0.15 {
                3.0
            } else {
                6.0
            };
            let lateness = if rng.next_f64() < 0.2 {
                1.0 + 2.5 * rng.next_f64()
            } else {
                1.0 - 0.25 * rng.next_f64()
            };
            t += (due * lateness).max(0.5);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_is_deterministic_and_dated() {
        let a = ward_observations_csv(10, 7);
        assert_eq!(a, ward_observations_csv(10, 7));
        assert!(a.lines().count() > 100);
        assert!(a.lines().nth(1).unwrap().starts_with("W001,2026-03-"));
        assert_eq!(clock(24.0 * 30.0 + 1.5), "2026-04-01 01:30");
    }
}
