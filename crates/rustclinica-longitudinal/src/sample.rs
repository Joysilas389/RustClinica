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

/// A synthetic inpatient course for landmarking and mixed models: `patients` adults observed
/// every 4–8 hours (every 2–3 hours once they start to worsen) from admission for up to five
/// days. Columns: `patient_id, hours, age, sex, heart_rate, resp_rate, sbp, lactate,
/// creatinine, deteriorated`; `hours` counts from admission. About a fifth of patients
/// deteriorate: their vital signs and lactate drift over the 18 hours before the event, the
/// event row carries `deteriorated = 1`, and observation stops there. Everyone else is
/// observed until discharge. Lactate is measured on about a third of rounds (most rounds once
/// a patient is unwell). Creatinine follows each patient's own level and slope, rising with age.
/// Deterministic for a seed; entirely simulated.
pub fn inpatient_course_csv(patients: usize, seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let mut out = String::from(
        "patient_id,hours,age,sex,heart_rate,resp_rate,sbp,lactate,creatinine,deteriorated\n",
    );
    for p in 0..patients {
        let age = (64.0 + 16.0 * rng.normal()).clamp(18.0, 97.0).round();
        let sex = if rng.next_f64() < 0.48 { "F" } else { "M" };
        let frailty = rng.normal();
        let logit = -0.8 + 0.035 * (age - 64.0) + 0.55 * frailty;
        let deteriorates = rng.next_f64() < 1.0 / (1.0 + (-logit).exp());
        let event_at = 10.0 + 80.0 * rng.next_f64();
        let discharge = 36.0 + 84.0 * rng.next_f64();
        let event = (deteriorates && event_at < discharge).then_some(event_at);
        let end = event.unwrap_or(discharge);
        let base_hr = 80.0 + 8.0 * rng.normal() + 3.0 * frailty;
        let base_rr = 16.0 + 1.6 * rng.normal();
        let base_sbp = 130.0 + 15.0 * rng.normal() - 0.15 * (age - 64.0);
        let base_lac = 1.1 + 0.25 * frailty.abs();
        let cr0 = 0.95 + 0.006 * (age - 64.0) + 0.22 * rng.normal();
        let cr_slope = -0.001 + 0.002 * rng.normal();
        let mut t = 0.3 * rng.next_f64();
        loop {
            let last = t >= end;
            let t_now = if last { end } else { t };
            let sev = event.map_or(0.0, |e| ((t_now - (e - 18.0)) / 18.0).clamp(0.0, 1.0));
            let hr = base_hr + 32.0 * sev + 5.0 * rng.normal();
            let rr = base_rr + 9.0 * sev + 1.5 * rng.normal();
            let sbp = base_sbp - 32.0 * sev + 8.0 * rng.normal();
            let lactate = (base_lac + 2.6 * sev + 0.3 * rng.normal()).max(0.4);
            let cr = (cr0 + cr_slope * t_now + 0.45 * sev + 0.08 * rng.normal()).max(0.3);
            let measure_lactate = rng.next_f64() < if sev > 0.3 { 0.9 } else { 0.33 };
            let blank = |rng: &mut Rng, s: String| {
                if rng.next_f64() < 0.02 {
                    String::new()
                } else {
                    s
                }
            };
            let row = [
                format!("A{:04}", p + 1),
                format!("{t_now:.1}"),
                format!("{age:.0}"),
                sex.to_string(),
                blank(&mut rng, format!("{:.0}", hr.max(35.0))),
                blank(&mut rng, format!("{:.0}", rr.max(6.0))),
                blank(&mut rng, format!("{:.0}", sbp.max(60.0))),
                if measure_lactate {
                    format!("{lactate:.1}")
                } else {
                    String::new()
                },
                blank(&mut rng, format!("{cr:.2}")),
                (if last && event.is_some() { "1" } else { "0" }).to_string(),
            ];
            out.push_str(&row.join(","));
            out.push('\n');
            if last {
                break;
            }
            t += if sev > 0.15 {
                2.0 + rng.next_f64()
            } else {
                4.0 + 4.0 * rng.next_f64()
            };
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

    #[test]
    fn inpatient_course_stops_at_the_event() {
        let a = inpatient_course_csv(300, 2034);
        assert_eq!(a, inpatient_course_csv(300, 2034));
        let mut events = 0;
        let mut last: Option<(&str, &str)> = None;
        for line in a.lines().skip(1) {
            let f: Vec<&str> = line.split(',').collect();
            assert_eq!(f.len(), 10);
            if let Some((pid, ev)) = last {
                // Nothing is recorded for a patient after the event row.
                assert!(!(pid == f[0] && ev == "1"), "{line}");
            }
            if f[9] == "1" {
                events += 1;
            }
            last = Some((f[0], f[9]));
        }
        assert!((45..=90).contains(&events), "{events}");
    }
}

/// Synthetic bedside-monitor recordings for the waveform tutorial: `records` recordings of
/// `seconds` each at `fs` Hz with a single-lead ECG (mV, high-pass filtered at 0.5 Hz as a
/// monitor exports it), a photoplethysmogram and a respiration trace. Columns: `record_id,
/// time_s, ecg_mv, ppg, respiration`; time restarts at 0 in each recording.
///
/// The first recording is clean. The others carry the artefacts that quality indices exist to
/// catch: a lead-off flat line and PPG motion artefact (R02), muscle noise, baseline movement
/// and a saturated respiration channel (R03), a detached PPG probe and a gap in the ECG (R04).
/// Deterministic for a seed; entirely simulated.
pub fn monitor_recordings_csv(records: usize, seconds: f64, fs: f64, seed: u64) -> String {
    use rustclinica_stats::signal::{butterworth, sosfiltfilt, synthetic_ecg, FilterKind};
    use std::f64::consts::PI;
    let mut rng = Rng::new(seed);
    let mut out = String::from("record_id,time_s,ecg_mv,ppg,respiration\n");
    let hp = butterworth(2, FilterKind::Highpass, &[0.5], fs).expect("valid filter");
    let gauss = |t: f64, mu: f64, sd: f64| (-0.5 * ((t - mu) / sd).powi(2)).exp();
    for r in 0..records {
        let hr = [(72.0, 72.0), (88.0, 94.0), (64.0, 70.0), (104.0, 110.0)][r % 4];
        let resp_hz = [0.22, 0.28, 0.25, 0.33][r % 4];
        let s = synthetic_ecg(fs, seconds, hr, resp_hz, seed + 17 * r as u64 + 1);
        let n = s.ecg.len();
        let mut ecg: Vec<Option<f64>> = sosfiltfilt(&hp, &s.ecg)
            .expect("long enough")
            .into_iter()
            .map(Some)
            .collect();
        let beats: Vec<f64> = s.r_peaks.iter().map(|&i| i as f64 / fs).collect();
        let mut ppg = vec![0.0; n];
        let mut b0 = 0;
        for (i, v) in ppg.iter_mut().enumerate() {
            let t = i as f64 / fs;
            while b0 + 1 < beats.len() && beats[b0 + 1] + 1.0 < t {
                b0 += 1;
            }
            let mut y = 0.0;
            for &b in beats.iter().skip(b0.saturating_sub(1)).take(4) {
                y += gauss(t, b + 0.22, 0.08) + 0.4 * gauss(t, b + 0.48, 0.1);
            }
            *v = y + 0.12 * s.respiration[i] + 0.01 * rng.normal();
        }
        let mut resp = s.respiration.clone();
        let at = |a: f64, b: f64| ((a * fs) as usize).min(n)..((b * fs) as usize).min(n);
        match r % 4 {
            1 => {
                for v in &mut ecg[at(20.0, 27.0)] {
                    *v = Some(0.0);
                }
                let mut walk = 0.0;
                for i in at(40.0, 52.0) {
                    let t = i as f64 / fs;
                    walk += 0.04 * rng.normal();
                    ppg[i] += 1.5 * (2.0 * PI * 0.15 * t).sin() + walk;
                    if rng.next_f64() < 0.01 {
                        ppg[i] += 3.0 * rng.normal();
                    }
                }
            }
            2 => {
                for v in &mut ecg[at(10.0, 18.0)] {
                    *v = v.map(|x| x + 0.4 * rng.normal());
                }
                for i in at(34.0, 46.0) {
                    let t = i as f64 / fs;
                    ecg[i] = ecg[i].map(|x| x + 0.9 * (2.0 * PI * 0.35 * t).sin());
                }
                for v in &mut resp[at(30.0, seconds)] {
                    *v = v.clamp(-0.6, 0.6);
                }
            }
            3 => {
                for v in &mut ppg[at(0.0, 12.0)] {
                    *v = 0.0;
                }
                for v in &mut ecg[at(50.0, 51.5)] {
                    *v = None;
                }
            }
            _ => {}
        }
        for i in 0..n {
            out.push_str(&format!(
                "R{:02},{:.3},{},{:.4},{:.4}\n",
                r + 1,
                i as f64 / fs,
                ecg[i].map_or(String::new(), |x| format!("{x:.4}")),
                ppg[i],
                resp[i]
            ));
        }
    }
    out
}

#[cfg(test)]
mod monitor_tests {
    use super::*;

    #[test]
    fn monitor_sample_is_deterministic() {
        let a = monitor_recordings_csv(4, 20.0, 125.0, 3);
        assert_eq!(a, monitor_recordings_csv(4, 20.0, 125.0, 3));
        assert_eq!(a.lines().count(), 1 + 4 * 2500);
        assert!(a.lines().nth(1).unwrap().starts_with("R01,0.000,"));
    }
}
