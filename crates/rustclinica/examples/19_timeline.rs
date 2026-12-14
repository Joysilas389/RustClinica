//! Tutorial 19: single-patient clinical timeline — vital-sign and laboratory tracks with adult
//! reference ranges and PELT change points, early-warning scores, clinical events and landmark
//! risk-window context.
//! Run with: cargo run -p rustclinica --example 19_timeline

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ANCHOR: inpatient_detect
    // 300 inpatients observed every 4–8 hours for up to five days; auto-detect the timeline spec.
    let inpatient = Study::from_csv(&rustclinica::inpatient_sample_dataset())?;
    let spec = inpatient
        .timeline_spec()?
        .expect("patient and time columns");
    println!("patient: {}, time: {}", spec.patient, spec.time);
    println!("vitals: {:?}", spec.vitals);
    println!("labs: {:?}", spec.labs);
    println!("events: {:?}", spec.events);
    println!("landmarks (h): {:?}", spec.landmark_times_hours);
    // ANCHOR_END: inpatient_detect

    // ANCHOR: inpatient_tracks
    // Build the timeline for the highest-acuity deteriorating patient (selected automatically).
    let tl = inpatient.timeline(None)?;
    println!(
        "\nSelected patient {} ({} observations, {:.1}–{:.1} h)",
        tl.patient_id(),
        tl.result().observations,
        tl.result().first_hours,
        tl.result().last_hours
    );
    for track in tl.tracks() {
        let role = match track.role {
            TrackRole::Vital => "vital",
            TrackRole::Lab => "lab",
        };
        let range = track.reference_range.as_ref().map_or("—".to_string(), |r| {
            format!("{:.1}–{:.1} {}", r.low, r.high, r.unit)
        });
        let flagged = track
            .points
            .iter()
            .filter(|p| matches!(p.flag, RangeFlag::Low | RangeFlag::High))
            .count();
        println!(
            "  {:<16} ({:<5}) n={:<2} last={:>6.1}  ref={:<18} out_of_range={}  change_points={:?}",
            track.column,
            role,
            track.points.len(),
            track.last.unwrap_or(f64::NAN),
            range,
            flagged,
            track.change_points_hours
        );
    }
    // ANCHOR_END: inpatient_tracks

    // ANCHOR: inpatient_context
    // Inspect clinical events and landmark risk windows for the selected patient.
    println!("\nEvents ({}):", tl.events().len());
    for ev in tl.events() {
        let kind = match ev.kind {
            EventKind::Event => "event",
            EventKind::Intervention => "intervention",
            EventKind::StateChange => "state_change",
        };
        println!(
            "  {:>5.1} h  [{:<12}] {}: {}",
            ev.time_hours, kind, ev.column, ev.label
        );
    }
    println!("\nLandmark windows ({}):", tl.landmarks().len());
    for lm in tl.landmarks() {
        let status = match lm.status {
            LandmarkStatus::AtRiskEvent => "at risk (event in horizon)",
            LandmarkStatus::AtRiskEventFree => "at risk (event-free)",
            LandmarkStatus::AtRiskCensored => "at risk (censored)",
            LandmarkStatus::EventBeforeLandmark => "event before landmark",
            LandmarkStatus::NotYetObserved => "not yet observed",
            LandmarkStatus::NoEventColumn => "no event column",
        };
        println!(
            "  L={:>4.1} h (+{:.0} h): at_risk={:<5} status={}",
            lm.landmark_hours, lm.horizon_hours, lm.at_risk, status
        );
    }
    // ANCHOR_END: inpatient_context

    // ANCHOR: ward_ews
    // Ward observation chart: inspect NEWS2/qSOFA trajectory, oxygen interventions, and roster.
    let ward = Study::from_csv(&rustclinica::ward_sample_dataset())?;
    let wtl = ward.timeline(None)?;
    println!(
        "\nWard patient {}: peak NEWS2 = {:?}, peak risk = {:?}, EWS points = {}",
        wtl.patient_id(),
        wtl.result().peak_news2,
        wtl.result().peak_risk,
        wtl.ews().len()
    );
    for pt in wtl.ews().iter().take(5) {
        println!(
            "  {:>5.1} h: NEWS2={:?} ({:?})  qSOFA={:?}  red={}",
            pt.time_hours, pt.news2, pt.risk, pt.qsofa, pt.any_red_score
        );
    }
    let o2_events: Vec<_> = wtl
        .events()
        .iter()
        .filter(|e| e.kind == EventKind::Intervention)
        .collect();
    println!("Oxygen/intervention markers: {}", o2_events.len());
    println!(
        "Cohort roster: {} patients (first 3):",
        wtl.patients().len()
    );
    for p in wtl.patients().iter().take(3) {
        println!(
            "  {:<8} obs={:<2} span={:>4.1} h  peak_news2={:?}  events={}  oor={}",
            p.patient_id,
            p.observations,
            p.span_hours,
            p.peak_news2,
            p.event_count,
            p.out_of_range_count
        );
    }
    // ANCHOR_END: ward_ews

    // ANCHOR: provenance
    // Verify GlassBox trace steps and deterministic results hash across repeated runs.
    let tl_repeat = inpatient.timeline_with(tl.spec())?;
    assert_eq!(tl.report().report_id, tl_repeat.report().report_id);
    assert_eq!(
        tl.report().results_sha256,
        tl_repeat.report().results_sha256
    );
    println!(
        "\nGlassBox trace ({} steps): {:?}",
        tl.report().trace.steps.len(),
        tl.report()
            .trace
            .steps
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>()
    );
    println!("report_id:      {}", &tl.report().report_id[..12]);
    println!("results_sha256: {}", &tl.report().results_sha256[..12]);
    // ANCHOR_END: provenance
    Ok(())
}
