//! Early-warning scores for one set of observations: NEWS2 and qSOFA.
//!
//! NEWS2 follows the Royal College of Physicians' *National Early Warning Score (NEWS) 2*
//! (2017): seven parameters, each scored 0–3, an aggregate of 0–20, and a clinical risk band.
//! qSOFA follows Seymour et al., JAMA 2016 (Sepsis-3). Both are decision aids for trained staff;
//! they do not replace clinical judgement, and the NEWS2 chart itself is the RCP's.

use serde::{Deserialize, Serialize};

/// Level of consciousness on the ACVPU scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Acvpu {
    Alert,
    /// New confusion (or new disorientation or agitation).
    Confusion,
    Voice,
    Pain,
    Unresponsive,
}

impl Acvpu {
    /// Parse ACVPU letters or words, or a Glasgow Coma Scale total (15 = alert; 3–14 = not
    /// alert, recorded as new confusion because the GCS cannot say which ACVPU level applies).
    pub fn parse(s: &str) -> Option<Acvpu> {
        let t = s.trim().to_ascii_lowercase();
        if let Ok(g) = t.parse::<f64>() {
            return if (15.0..=15.0).contains(&g) {
                Some(Acvpu::Alert)
            } else if (3.0..15.0).contains(&g) {
                Some(Acvpu::Confusion)
            } else {
                None
            };
        }
        Some(match t.as_str() {
            "a" | "alert" => Acvpu::Alert,
            "c" | "confusion" | "confused" | "new confusion" | "new_confusion" => Acvpu::Confusion,
            "v" | "voice" => Acvpu::Voice,
            "p" | "pain" => Acvpu::Pain,
            "u" | "unresponsive" => Acvpu::Unresponsive,
            _ => return None,
        })
    }
    pub fn is_alert(self) -> bool {
        self == Acvpu::Alert
    }
}

/// One set of vital signs. Any field may be missing.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vitals {
    /// Breaths per minute.
    pub respiratory_rate: Option<f64>,
    /// Oxygen saturation, %.
    pub spo2: Option<f64>,
    /// Breathing supplemental oxygen (any device or flow).
    pub on_oxygen: Option<bool>,
    /// Systolic blood pressure, mmHg.
    pub systolic_bp: Option<f64>,
    /// Pulse, beats per minute.
    pub pulse: Option<f64>,
    pub consciousness: Option<Acvpu>,
    /// Temperature, °C.
    pub temperature: Option<f64>,
}

/// Which NEWS2 oxygen saturation scale applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spo2Scale {
    /// The default scale.
    #[default]
    Scale1,
    /// For a prescribed target of 88–92% (e.g. hypercapnic respiratory failure), only when a
    /// qualified clinician has decided so and recorded it.
    Scale2,
}

/// NEWS2 clinical risk band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Aggregate 0–4 with no single parameter scoring 3.
    Low,
    /// A score of 3 in any single parameter with an aggregate of 0–4: urgent ward-based response.
    LowMedium,
    /// Aggregate 5–6: key threshold for urgent response.
    Medium,
    /// Aggregate 7 or more: emergency response.
    High,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Risk::Low => "low",
            Risk::LowMedium => "low-medium (red score)",
            Risk::Medium => "medium",
            Risk::High => "high",
        }
    }
}

/// Points per NEWS2 parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct News2Parts {
    pub respiratory_rate: Option<u8>,
    pub spo2: Option<u8>,
    pub air_or_oxygen: Option<u8>,
    pub systolic_bp: Option<u8>,
    pub pulse: Option<u8>,
    pub consciousness: Option<u8>,
    pub temperature: Option<u8>,
}

impl News2Parts {
    fn all(&self) -> [(&'static str, Option<u8>); 7] {
        [
            ("respiratory rate", self.respiratory_rate),
            ("SpO2", self.spo2),
            ("air or oxygen", self.air_or_oxygen),
            ("systolic BP", self.systolic_bp),
            ("pulse", self.pulse),
            ("consciousness", self.consciousness),
            ("temperature", self.temperature),
        ]
    }
}

/// A NEWS2 score.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct News2 {
    pub parts: News2Parts,
    /// Sum of the parameters that were recorded.
    pub total: u8,
    /// Every parameter was recorded.
    pub complete: bool,
    pub missing: Vec<String>,
    /// Some parameter scored 3.
    pub red_score: bool,
    /// The risk band; `None` when the score is incomplete and the missing parameters could
    /// change the band.
    pub risk: Option<Risk>,
    pub scale: Spo2Scale,
}

impl News2 {
    /// The RCP's minimum monitoring frequency, as the most hours until the next observations
    /// are due: 12 h for an aggregate of 0, `low_hours` for 1–4 (the RCP says 4–6 hourly; the
    /// choice is local), 1 h for a red score or 5–6. `None` for high risk (monitor
    /// continuously) or an unknown band.
    pub fn max_interval_hours(&self, low_hours: f64) -> Option<f64> {
        match self.risk? {
            Risk::Low if self.total == 0 => Some(12.0),
            Risk::Low => Some(low_hours),
            Risk::LowMedium | Risk::Medium => Some(1.0),
            Risk::High => None,
        }
    }
}

// @glassbox:begin news2
/// Score one set of observations with NEWS2 (RCP 2017).
pub fn news2(v: &Vitals, scale: Spo2Scale) -> News2 {
    let rr = v.respiratory_rate.map(|x| match x {
        x if x <= 8.0 => 3,
        x if x <= 11.0 => 1,
        x if x <= 20.0 => 0,
        x if x <= 24.0 => 2,
        _ => 3,
    });
    // Scale 2 scores high saturations only when the patient is on oxygen; on air, 93% or more
    // scores 0. Without the oxygen field, scale 2 cannot score saturations above 92%.
    let spo2 = v.spo2.and_then(|s| match scale {
        Spo2Scale::Scale1 => Some(match s {
            s if s <= 91.0 => 3,
            s if s <= 93.0 => 2,
            s if s <= 95.0 => 1,
            _ => 0,
        }),
        Spo2Scale::Scale2 => match s {
            s if s <= 83.0 => Some(3),
            s if s <= 85.0 => Some(2),
            s if s <= 87.0 => Some(1),
            s if s <= 92.0 => Some(0),
            s => match v.on_oxygen {
                Some(false) => Some(0),
                Some(true) if s <= 94.0 => Some(1),
                Some(true) if s <= 96.0 => Some(2),
                Some(true) => Some(3),
                None => None,
            },
        },
    });
    let o2 = v.on_oxygen.map(|o| if o { 2 } else { 0 });
    let sbp = v.systolic_bp.map(|x| match x {
        x if x <= 90.0 => 3,
        x if x <= 100.0 => 2,
        x if x <= 110.0 => 1,
        x if x <= 219.0 => 0,
        _ => 3,
    });
    let pulse = v.pulse.map(|x| match x {
        x if x <= 40.0 => 3,
        x if x <= 50.0 => 1,
        x if x <= 90.0 => 0,
        x if x <= 110.0 => 1,
        x if x <= 130.0 => 2,
        _ => 3,
    });
    let cons = v.consciousness.map(|c| if c.is_alert() { 0 } else { 3 });
    let temp = v.temperature.map(|x| match x {
        x if x <= 35.0 => 3,
        x if x <= 36.0 => 1,
        x if x <= 38.0 => 0,
        x if x <= 39.0 => 1,
        _ => 2,
    });
    let parts = News2Parts {
        respiratory_rate: rr,
        spo2,
        air_or_oxygen: o2,
        systolic_bp: sbp,
        pulse,
        consciousness: cons,
        temperature: temp,
    };
    let all = parts.all();
    let total: u8 = all.iter().filter_map(|p| p.1).sum();
    let missing: Vec<String> = all
        .iter()
        .filter(|p| p.1.is_none())
        .map(|p| p.0.to_string())
        .collect();
    let red_score = all.iter().any(|p| p.1 == Some(3));
    let band = |t: u8, red: bool| match t {
        t if t >= 7 => Risk::High,
        t if t >= 5 => Risk::Medium,
        _ if red => Risk::LowMedium,
        _ => Risk::Low,
    };
    let complete = missing.is_empty();
    // An incomplete score still gives a band when no missing value could change it: the missing
    // parameters could add at most 3 each.
    let risk = if complete {
        Some(band(total, red_score))
    } else {
        let worst = band(total + 3 * missing.len() as u8, true);
        let best = band(total, red_score);
        (worst == best).then_some(best)
    };
    News2 {
        parts,
        total,
        complete,
        missing,
        red_score,
        risk,
        scale,
    }
}
// @glassbox:end news2

/// A qSOFA score (Sepsis-3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Qsofa {
    /// Points from the criteria that were recorded (0–3).
    pub score: u8,
    pub complete: bool,
    /// Two or more criteria met.
    pub positive: Option<bool>,
}

// @glassbox:begin qsofa
/// qSOFA: respiratory rate ≥ 22/min, systolic BP ≤ 100 mmHg, altered mentation (not alert).
pub fn qsofa(v: &Vitals) -> Qsofa {
    let c = [
        v.respiratory_rate.map(|x| x >= 22.0),
        v.systolic_bp.map(|x| x <= 100.0),
        v.consciousness.map(|c| !c.is_alert()),
    ];
    let score = c.iter().filter(|x| **x == Some(true)).count() as u8;
    let unknown = c.iter().filter(|x| x.is_none()).count() as u8;
    let complete = unknown == 0;
    let positive = if score >= 2 {
        Some(true)
    } else if score + unknown < 2 {
        Some(false)
    } else {
        None
    };
    Qsofa {
        score,
        complete,
        positive,
    }
}
// @glassbox:end qsofa

#[cfg(test)]
mod tests {
    use super::*;

    fn normal() -> Vitals {
        Vitals {
            respiratory_rate: Some(16.0),
            spo2: Some(97.0),
            on_oxygen: Some(false),
            systolic_bp: Some(125.0),
            pulse: Some(72.0),
            consciousness: Some(Acvpu::Alert),
            temperature: Some(36.8),
        }
    }

    /// Every band edge of the RCP NEWS2 chart, one parameter at a time.
    #[test]
    fn news2_band_edges() {
        let one = |f: &dyn Fn(&mut Vitals), scale: Spo2Scale| {
            let mut v = normal();
            f(&mut v);
            news2(&v, scale).total
        };
        let s1 = Spo2Scale::Scale1;
        for (rr, pts) in [
            (8.0, 3),
            (9.0, 1),
            (11.0, 1),
            (12.0, 0),
            (20.0, 0),
            (21.0, 2),
            (24.0, 2),
            (25.0, 3),
        ] {
            assert_eq!(one(&|v| v.respiratory_rate = Some(rr), s1), pts, "RR {rr}");
        }
        for (s, pts) in [
            (91.0, 3),
            (92.0, 2),
            (93.0, 2),
            (94.0, 1),
            (95.0, 1),
            (96.0, 0),
        ] {
            assert_eq!(one(&|v| v.spo2 = Some(s), s1), pts, "SpO2 {s}");
        }
        for (s, o2, pts) in [
            (83.0, false, 3),
            (84.0, false, 2),
            (85.0, false, 2),
            (86.0, false, 1),
            (87.0, false, 1),
            (88.0, false, 0),
            (92.0, false, 0),
            (97.0, false, 0),
            (93.0, true, 1 + 2),
            (94.0, true, 1 + 2),
            (95.0, true, 2 + 2),
            (96.0, true, 2 + 2),
            (97.0, true, 3 + 2),
        ] {
            assert_eq!(
                one(
                    &|v| {
                        v.spo2 = Some(s);
                        v.on_oxygen = Some(o2)
                    },
                    Spo2Scale::Scale2
                ),
                pts,
                "scale 2 SpO2 {s} oxygen {o2}"
            );
        }
        assert_eq!(one(&|v| v.on_oxygen = Some(true), s1), 2);
        for (x, pts) in [
            (90.0, 3),
            (91.0, 2),
            (100.0, 2),
            (101.0, 1),
            (110.0, 1),
            (111.0, 0),
            (219.0, 0),
            (220.0, 3),
        ] {
            assert_eq!(one(&|v| v.systolic_bp = Some(x), s1), pts, "SBP {x}");
        }
        for (x, pts) in [
            (40.0, 3),
            (41.0, 1),
            (50.0, 1),
            (51.0, 0),
            (90.0, 0),
            (91.0, 1),
            (110.0, 1),
            (111.0, 2),
            (130.0, 2),
            (131.0, 3),
        ] {
            assert_eq!(one(&|v| v.pulse = Some(x), s1), pts, "pulse {x}");
        }
        for (c, pts) in [
            (Acvpu::Alert, 0),
            (Acvpu::Confusion, 3),
            (Acvpu::Voice, 3),
            (Acvpu::Pain, 3),
            (Acvpu::Unresponsive, 3),
        ] {
            assert_eq!(one(&|v| v.consciousness = Some(c), s1), pts, "{c:?}");
        }
        for (x, pts) in [
            (35.0, 3),
            (35.1, 1),
            (36.0, 1),
            (36.1, 0),
            (38.0, 0),
            (38.1, 1),
            (39.0, 1),
            (39.1, 2),
        ] {
            assert_eq!(
                one(&|v| v.temperature = Some(x), s1),
                pts,
                "temperature {x}"
            );
        }
    }

    #[test]
    fn news2_bands_and_missing_values() {
        let n = news2(&normal(), Spo2Scale::Scale1);
        assert_eq!(
            (n.total, n.risk, n.max_interval_hours(6.0)),
            (0, Some(Risk::Low), Some(12.0))
        );
        // A worked example: RR 24 (2), SpO2 93 (2), oxygen (2), SBP 105 (1), pulse 115 (2),
        // alert (0), 38.5 °C (1) = 10, high risk.
        let v = Vitals {
            respiratory_rate: Some(24.0),
            spo2: Some(93.0),
            on_oxygen: Some(true),
            systolic_bp: Some(105.0),
            pulse: Some(115.0),
            consciousness: Some(Acvpu::Alert),
            temperature: Some(38.5),
        };
        let n = news2(&v, Spo2Scale::Scale1);
        assert_eq!((n.total, n.risk), (10, Some(Risk::High)));
        assert_eq!(n.max_interval_hours(6.0), None);
        // A single red score with a low total.
        let mut v = normal();
        v.consciousness = Some(Acvpu::Voice);
        let n = news2(&v, Spo2Scale::Scale1);
        assert_eq!(
            (n.total, n.red_score, n.risk),
            (3, true, Some(Risk::LowMedium))
        );
        assert_eq!(n.max_interval_hours(6.0), Some(1.0));
        // Missing temperature with a total of 7 is still high; with a total of 0 it is unknown.
        let mut v = Vitals {
            temperature: None,
            ..v
        };
        v.respiratory_rate = Some(25.0);
        v.pulse = Some(131.0);
        let n = news2(&v, Spo2Scale::Scale1);
        assert!(!n.complete);
        assert_eq!(n.missing, vec!["temperature".to_string()]);
        assert_eq!(n.risk, Some(Risk::High));
        let n = news2(
            &Vitals {
                temperature: None,
                ..normal()
            },
            Spo2Scale::Scale1,
        );
        assert_eq!(n.risk, None);
    }

    #[test]
    fn qsofa_and_parsing() {
        let mut v = normal();
        assert_eq!(qsofa(&v).positive, Some(false));
        v.respiratory_rate = Some(22.0);
        v.systolic_bp = Some(100.0);
        assert_eq!((qsofa(&v).score, qsofa(&v).positive), (2, Some(true)));
        v.consciousness = None;
        v.systolic_bp = Some(120.0);
        assert_eq!(qsofa(&v).positive, None);
        assert_eq!(Acvpu::parse("V"), Some(Acvpu::Voice));
        assert_eq!(Acvpu::parse("15"), Some(Acvpu::Alert));
        assert_eq!(Acvpu::parse("13"), Some(Acvpu::Confusion));
        assert_eq!(Acvpu::parse("maybe"), None);
    }
}
