//! Signal quality indices and windowed waveform features from a study of recordings.

use crate::Study;
use rustclinica_core::Result;
use rustclinica_engine::waveform::{
    analyze_waveform_source, suggest_waveform_source, waveform_report_markdown, WaveformReport,
};
use rustclinica_longitudinal::waveform::{
    feature_table_csv, render_features, render_quality, render_records, ChannelInfo,
    ChannelSummary, RecordSummary, WindowRow,
};
use rustclinica_longitudinal::WaveformSpec;
use rustclinica_stats::table_one::TableFormat;

/// The result of [`Study::waveforms`]: every window of every channel scored for quality, with
/// its features, ready to become a modelling table.
#[derive(Debug, Clone)]
pub struct Waveforms {
    report: WaveformReport,
}

impl Waveforms {
    /// The full, reproducible report (with its GlassBox trace).
    pub fn report(&self) -> &WaveformReport {
        &self.report
    }
    /// The layout and thresholds used.
    pub fn spec(&self) -> &WaveformSpec {
        &self.report.spec
    }
    /// The sampling rate used, Hz.
    pub fn fs(&self) -> f64 {
        self.report.result.fs
    }
    /// Each channel and the names of its features.
    pub fn channels(&self) -> &[ChannelInfo] {
        &self.report.result.channels
    }
    /// Each recording: duration, windows and windows where every channel is acceptable.
    pub fn records(&self) -> &[RecordSummary] {
        &self.report.result.records
    }
    /// Acceptable windows per channel and the most common reasons for rejection.
    pub fn quality(&self) -> &[ChannelSummary] {
        &self.report.result.summary
    }
    /// Every window, in record and time order.
    pub fn windows(&self) -> &[WindowRow] {
        &self.report.result.windows
    }
    /// One feature of one channel in one window (`None` when it could not be computed or the
    /// names are unknown).
    pub fn feature(&self, window: &WindowRow, channel: &str, feature: &str) -> Option<f64> {
        let j = self.channels().iter().position(|c| c.column == channel)?;
        let k = self.channels()[j]
            .features
            .iter()
            .position(|f| f == feature)?;
        window.channels.get(j)?.values.get(k).copied().flatten()
    }
    /// The feature table as CSV, one row per window, with quality flags and indices.
    pub fn feature_csv(&self) -> String {
        feature_table_csv(&self.report.result)
    }
    /// The report as Markdown, with its provenance.
    pub fn markdown(&self) -> String {
        waveform_report_markdown(&self.report)
    }
    /// Quality by channel as a publication table.
    pub fn quality_table(&self, format: TableFormat) -> String {
        render_quality(&self.report.result, format)
    }
    /// One row per recording as a publication table.
    pub fn record_table(&self, format: TableFormat) -> String {
        render_records(&self.report.result, format)
    }
    /// Medians and IQRs of each feature over acceptable windows.
    pub fn feature_summary_table(&self, format: TableFormat) -> String {
        render_features(&self.report.result, format)
    }
}

impl Study {
    /// The layout a waveform analysis would use, found from the column names: a time column,
    /// an optional record column and every other numeric column as a channel (`None` without a
    /// channel or a sampling rate).
    pub fn waveform_spec(&self) -> Result<Option<WaveformSpec>> {
        suggest_waveform_source(self.source())
    }

    /// Signal quality and window features with the layout found by name. Each row of the study
    /// is one sample of one recording.
    pub fn waveforms(&self) -> Result<Waveforms> {
        analyze_waveform_source(self.source(), None).map(|report| Waveforms { report })
    }

    /// The same with an explicit layout, window length and thresholds.
    pub fn waveforms_with(&self, spec: &WaveformSpec) -> Result<Waveforms> {
        analyze_waveform_source(self.source(), Some(spec)).map(|report| Waveforms { report })
    }
}
