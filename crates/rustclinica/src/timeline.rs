//! Single-patient clinical timeline: vital-sign and laboratory tracks with adult reference
//! ranges and PELT change points, early-warning score trajectory, clinical events and state
//! changes, and landmark risk-window context.

use crate::Study;
use rustclinica_core::{Error, Result};
use rustclinica_engine::timeline::{
    analyze_timeline_source, suggest_timeline_source, timeline_report_markdown, TimelineReport,
};
use rustclinica_longitudinal::timeline::{
    render_events, render_patients, render_tracks, EventMarker, EwsPoint, LandmarkContext,
    PatientSummary, TimelineTrack,
};
use rustclinica_longitudinal::{TimelineResult, TimelineSpec};
use rustclinica_stats::table_one::TableFormat;

/// The result of [`Study::timeline`] or [`Study::timeline_with`]: a single-patient clinical
/// timeline with tracks, early-warning scores, events, landmark windows, and cohort roster.
#[derive(Debug, Clone)]
pub struct Timeline {
    report: TimelineReport,
}

impl Timeline {
    /// The full, reproducible report (with its GlassBox trace).
    pub fn report(&self) -> &TimelineReport {
        &self.report
    }

    /// The specification used to build the timeline.
    pub fn spec(&self) -> &TimelineSpec {
        &self.report.spec
    }

    /// The structured timeline result.
    pub fn result(&self) -> &TimelineResult {
        &self.report.result
    }

    /// The selected patient identifier.
    pub fn patient_id(&self) -> &str {
        &self.report.result.patient_id
    }

    /// Summary roster of all patients in the cohort.
    pub fn patients(&self) -> &[PatientSummary] {
        &self.report.result.patients
    }

    /// Vital-sign and laboratory tracks for the selected patient.
    pub fn tracks(&self) -> &[TimelineTrack] {
        &self.report.result.tracks
    }

    /// NEWS2 and qSOFA trajectory points for the selected patient.
    pub fn ews(&self) -> &[EwsPoint] {
        &self.report.result.ews
    }

    /// Chronological event, intervention, and state-change markers.
    pub fn events(&self) -> &[EventMarker] {
        &self.report.result.events
    }

    /// Landmark risk-window evaluations for the selected patient.
    pub fn landmarks(&self) -> &[LandmarkContext] {
        &self.report.result.landmarks
    }

    /// The report as Markdown, with its provenance header.
    pub fn markdown(&self) -> String {
        timeline_report_markdown(&self.report)
    }

    /// The clinical tracks summary table in a publication format.
    pub fn tracks_table(&self, format: TableFormat) -> String {
        render_tracks(&self.report.result, format)
    }

    /// The chronological events and state changes table in a publication format.
    pub fn events_table(&self, format: TableFormat) -> String {
        render_events(&self.report.result, format)
    }

    /// The cohort patient roster table in a publication format.
    pub fn patients_table(&self, format: TableFormat) -> String {
        render_patients(&self.report.result, format)
    }
}

impl Study {
    /// The timeline specification detected from the column names (`None` without patient and
    /// time columns).
    pub fn timeline_spec(&self) -> Result<Option<TimelineSpec>> {
        suggest_timeline_source(self.source())
    }

    /// Build a single-patient clinical timeline using auto-detected columns. When `patient_id`
    /// is `None`, the highest-acuity patient is selected deterministically.
    pub fn timeline(&self, patient_id: Option<&str>) -> Result<Timeline> {
        let report = match patient_id {
            Some(id) => {
                let mut spec = suggest_timeline_source(self.source())?.ok_or_else(|| {
                    Error::Config(
                        "no patient and time columns found; name them in the specification".into(),
                    )
                })?;
                spec.patient_id = Some(id.to_string());
                analyze_timeline_source(self.source(), Some(&spec))?
            }
            None => analyze_timeline_source(self.source(), None)?,
        };
        Ok(Timeline { report })
    }

    /// Build a single-patient clinical timeline with an explicit specification.
    pub fn timeline_with(&self, spec: &TimelineSpec) -> Result<Timeline> {
        analyze_timeline_source(self.source(), Some(spec)).map(|report| Timeline { report })
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;

    #[test]
    fn inpatient_and_ward_timelines() {
        let inpatient = Study::from_csv(&crate::inpatient_sample_dataset()).unwrap();
        let spec = inpatient.timeline_spec().unwrap().unwrap();
        assert!(!spec.vitals.is_empty());
        assert!(!spec.labs.is_empty());

        let tl = inpatient.timeline(None).unwrap();
        assert!(!tl.tracks().is_empty());
        assert!(!tl.landmarks().is_empty());
        assert_eq!(tl.patients().len(), 300);
        assert!(tl.tracks_table(TableFormat::Markdown).contains("Track"));
        assert!(tl.events_table(TableFormat::Markdown).contains("Event"));
        assert!(tl.patients_table(TableFormat::Markdown).contains("Patient"));
        assert!(tl.markdown().contains("# Patient timeline report"));

        let second_id = tl.patients()[1].patient_id.clone();
        let tl2 = inpatient.timeline(Some(&second_id)).unwrap();
        assert_eq!(tl2.patient_id(), second_id);

        let ward = Study::from_csv(&crate::ward_sample_dataset()).unwrap();
        let wtl = ward.timeline(None).unwrap();
        assert!(!wtl.ews().is_empty());
        assert!(wtl.result().peak_news2.is_some());
        assert_eq!(wtl.patients().len(), 40);
    }
}
