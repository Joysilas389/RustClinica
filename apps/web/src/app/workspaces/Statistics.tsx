import { useMemo, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { useStore } from '../../lib/store';
import { engine } from '../../lib/engine';
import { EmptyState, PageHeader, Stat } from '../../components/ui';
import Figure from '../../components/Figure';
import TraceView from '../../components/TraceView';
import { AcfChart, BlandAltmanChart, BoxSummaryChart, CalibrationChart, CoefficientForest, CorrelationHeatmap, KaplanMeierChart, RocCurves, ScatterChart, SmdPlot, SpectrogramChart, StackedProportions, TraceChart, formatPValue } from '../../components/charts';
import { download, shortHash } from '../../lib/format';
import type {
  Adjustment,
  AnalysisResult,
  AnalysisSpec,
  AnalysisType,
  AssociationMethod,
  AutocorrelationResult,
  ChangeCost,
  ChangePointResult,
  Detrend,
  EcgResult,
  FilterKind,
  FilterResult,
  Hrv,
  SpectrogramResult,
  SpectrumResult,
  ColumnProfile,
  CorrelationMethod,
  BlandAltmanResult,
  CoxResult,
  DiagnosticResult,
  Direction,
  IccResult,
  KappaResult,
  KappaWeights,
  RocResult,
  LogRankWeight,
  SurvivalResult,
  Estimate,
  Family,
  RegressionResult,
  GroupMethod,
  PairedMethod,
  StatisticsConfig,
  StatisticsReport,
  TableOne,
  TestResult,
} from '../../lib/types';

// Statistical Studio: build an analysis plan, run it in the Rust engine, read and export the
// results. Every number on this page comes from crates/rustclinica-stats via WebAssembly.

const ADJUSTMENTS: [Adjustment, string][] = [
  ['none', 'None'],
  ['holm', 'Holm (family-wise error)'],
  ['bonferroni', 'Bonferroni (family-wise error)'],
  ['hochberg', 'Hochberg (family-wise error)'],
  ['benjamini_hochberg', 'Benjamini–Hochberg (false discovery rate)'],
  ['benjamini_yekutieli', 'Benjamini–Yekutieli (FDR, any dependence)'],
];

const TYPES: { type: AnalysisType; label: string; icon: string; hint: string }[] = [
  { type: 'table_one', label: 'Table 1 (baseline characteristics)', icon: 'bi-table', hint: 'Summary of every variable by group, with tests and standardised mean differences.' },
  { type: 'compare_groups', label: 'Compare a measurement between groups', icon: 'bi-bar-chart-steps', hint: 't-test, Mann–Whitney, ANOVA, Welch ANOVA or Kruskal–Wallis.' },
  { type: 'paired', label: 'Paired measurements', icon: 'bi-arrow-left-right', hint: 'Paired t-test or Wilcoxon signed-rank test (before and after, two methods).' },
  { type: 'one_sample', label: 'One measurement against a reference value', icon: 'bi-bullseye', hint: 'One-sample t-test or Wilcoxon signed-rank test.' },
  { type: 'association', label: 'Association of two categorical variables', icon: 'bi-grid-3x3', hint: 'Chi-square or Fisher exact test, with risk difference, risk ratio and odds ratio for 2×2 tables.' },
  { type: 'mcnemar', label: 'Paired binary outcomes', icon: 'bi-toggles', hint: "McNemar's test (exact for few discordant pairs)." },
  { type: 'correlation', label: 'Correlation matrix', icon: 'bi-diagram-3', hint: 'Pearson, Spearman or Kendall, with p-values and intervals.' },
  { type: 'normality', label: 'Normality check', icon: 'bi-bell', hint: 'Shapiro–Wilk for each variable, overall or within groups.' },
  { type: 'equal_variances', label: 'Equal variances', icon: 'bi-distribute-vertical', hint: "Levene's test (Brown–Forsythe, median-centred)." },
  { type: 'proportion', label: 'Proportion against a reference', icon: 'bi-percent', hint: 'Exact binomial test with Clopper–Pearson and Wilson intervals.' },
  { type: 'goodness_of_fit', label: 'Distribution against expected proportions', icon: 'bi-pie-chart', hint: 'Chi-square goodness-of-fit test.' },
  { type: 'regression', label: 'Regression model', icon: 'bi-graph-up-arrow', hint: 'Linear (continuous outcome), logistic (odds ratios) or Poisson (rate ratios) regression, with term tests and diagnostics.' },
  { type: 'kaplan_meier', label: 'Survival curves (Kaplan–Meier)', icon: 'bi-graph-down', hint: 'Kaplan–Meier curves with 95% bands, median survival, survival at chosen times and the number at risk; log-rank, Gehan–Breslow or Tarone–Ware test between groups.' },
  { type: 'diagnostic', label: 'Diagnostic accuracy (2×2)', icon: 'bi-clipboard2-pulse', hint: 'Sensitivity, specificity, predictive values, likelihood ratios and diagnostic odds ratio of an index test against a reference standard, with exact intervals.' },
  { type: 'roc', label: 'ROC curves and AUC', icon: 'bi-bezier2', hint: 'ROC curves of numeric markers against a reference standard: AUC with DeLong intervals, the Youden threshold, and DeLong tests between markers measured on the same patients.' },
  { type: 'kappa', label: "Agreement of two raters (Cohen's kappa)", icon: 'bi-people', hint: 'Unweighted, linear or quadratic weighted kappa with its interval, and the agreement table.' },
  { type: 'bland_altman', label: 'Agreement of two methods (Bland–Altman)', icon: 'bi-arrows-collapse', hint: 'Bias and 95% limits of agreement with their intervals, proportional bias and the Bland–Altman plot.' },
  { type: 'icc', label: 'Reliability across raters (ICC)', icon: 'bi-grid-1x2', hint: 'The six Shrout–Fleiss intraclass correlations with F-tests and intervals; one column per rater.' },
  { type: 'cox', label: 'Cox proportional-hazards model', icon: 'bi-heart-pulse', hint: "Hazard ratios (Efron ties), likelihood-ratio, Wald and score tests, Harrell's C and a proportional-hazards check on Schoenfeld residuals." },
  { type: 'filter', label: 'Filter a signal (Butterworth)', icon: 'bi-funnel', hint: 'Low-pass, high-pass, band-pass or band-stop (e.g. 50/60 Hz mains) Butterworth filter, zero-phase by default, with its frequency response and the signal before and after.' },
  { type: 'spectrum', label: 'Power spectrum of a signal', icon: 'bi-soundwave', hint: "Welch or periodogram power spectral density, the dominant frequency and power in named frequency bands (e.g. EEG delta to beta)." },
  { type: 'spectrogram', label: 'Spectrogram (time–frequency)', icon: 'bi-grid-3x2-gap', hint: 'Short-time Fourier power over time, for rhythms that change during a recording.' },
  { type: 'ecg', label: 'ECG: R peaks and heart rate variability', icon: 'bi-activity', hint: 'Pan–Tompkins style R-peak detection, then time- and frequency-domain HRV (Task Force 1996) and changes in heart rate over the recording.' },
  { type: 'hrv', label: 'Heart rate variability from RR intervals', icon: 'bi-heart', hint: 'SDNN, RMSSD, pNN50 and LF/HF power from a column of RR intervals in milliseconds, after artefact screening.' },
  { type: 'autocorrelation', label: 'Autocorrelation of a series', icon: 'bi-reception-4', hint: "Autocorrelation function with Bartlett's 95% bands and the Ljung–Box test for serial dependence." },
  { type: 'change_points', label: 'Change points in a series', icon: 'bi-signpost-split', hint: 'PELT segmentation for shifts in the mean (or mean and variance), with segment means and standard deviations.' },
];
const SIGNAL_TYPES: AnalysisType[] = ['filter', 'spectrum', 'spectrogram', 'ecg', 'hrv', 'autocorrelation', 'change_points'];
const FILTER_KINDS: [FilterKind, string][] = [
  ['lowpass', 'Low-pass (keep below a cut-off)'],
  ['highpass', 'High-pass (keep above a cut-off, e.g. baseline wander)'],
  ['bandpass', 'Band-pass (keep a band)'],
  ['bandstop', 'Band-stop / notch (remove a band, e.g. mains)'],
];
const DETRENDS: [Detrend, string][] = [
  ['constant', 'Remove the mean of each segment'],
  ['linear', 'Remove a linear trend from each segment'],
  ['none', 'No detrending'],
];
const COSTS: [ChangeCost, string][] = [
  ['mean', 'Shifts in the mean'],
  ['mean_variance', 'Shifts in the mean or variance'],
];
const BAND_PRESETS: { name: string; bands: { name: string; low: number; high: number }[] }[] = [
  { name: 'EEG (delta–beta)', bands: [{ name: 'delta', low: 0.5, high: 4 }, { name: 'theta', low: 4, high: 8 }, { name: 'alpha', low: 8, high: 13 }, { name: 'beta', low: 13, high: 30 }] },
  { name: 'Respiration (0.1–0.5 Hz)', bands: [{ name: 'breathing', low: 0.1, high: 0.5 }] },
  { name: 'ECG (QRS 5–15 Hz)', bands: [{ name: 'low', low: 0.5, high: 5 }, { name: 'QRS', low: 5, high: 15 }, { name: 'high', low: 15, high: 40 }] },
  { name: 'None', bands: [] },
];
const DIRECTIONS: [Direction, string][] = [
  ['higher', 'Higher values point to disease'],
  ['lower', 'Lower values point to disease'],
];
const KAPPA_WEIGHTS: [KappaWeights, string][] = [
  ['none', 'Unweighted (categories not ordered)'],
  ['linear', 'Linear weights (ordered categories)'],
  ['quadratic', 'Quadratic weights (ordered; like an ICC)'],
];
const DIAGNOSTIC_TYPES: AnalysisType[] = ['diagnostic', 'roc', 'kappa', 'bland_altman', 'icc'];
const WEIGHTS: [LogRankWeight, string][] = [
  ['log_rank', 'Log-rank (proportional hazards)'],
  ['wilcoxon', 'Gehan–Breslow (early differences)'],
  ['tarone_ware', 'Tarone–Ware (intermediate)'],
];
const FAMILIES: [Family, string][] = [
  ['linear', 'Linear (continuous outcome)'],
  ['logistic', 'Logistic (binary outcome, odds ratios)'],
  ['poisson', 'Poisson (counts, rate ratios)'],
];
const typeInfo = (t: AnalysisType) => TYPES.find((x) => x.type === t)!;

const GROUP_METHODS: [GroupMethod, string][] = [
  ['auto', 'Automatic (by normality and group size)'],
  ['welch_t', 'Welch t-test (2 groups)'],
  ['student_t', "Student's t-test (2 groups, equal variances)"],
  ['mann_whitney', 'Mann–Whitney U (2 groups)'],
  ['welch_anova', 'Welch ANOVA (2+ groups)'],
  ['anova', 'One-way ANOVA (2+ groups, equal variances)'],
  ['kruskal_wallis', 'Kruskal–Wallis (2+ groups)'],
];
const PAIRED_METHODS: [PairedMethod, string][] = [
  ['paired_t', 't-test'],
  ['wilcoxon', 'Wilcoxon signed-rank'],
];
const ASSOC_METHODS: [AssociationMethod, string][] = [
  ['auto', 'Automatic (Fisher when expected counts are small)'],
  ['chi_square', 'Chi-square'],
  ['fisher', 'Fisher exact (2×2)'],
];
const CORR_METHODS: [CorrelationMethod, string][] = [
  ['pearson', 'Pearson (linear)'],
  ['spearman', 'Spearman (rank, monotonic)'],
  ['kendall', 'Kendall tau-b (rank, robust to ties)'],
];

function describe(s: AnalysisSpec): string {
  switch (s.type) {
    case 'table_one':
      return s.group ? `Table 1 by ${s.group}` : 'Table 1 (whole cohort)';
    case 'compare_groups':
      return `${s.variable} by ${s.group}`;
    case 'paired':
      return `${s.first} vs ${s.second} (paired)`;
    case 'one_sample':
      return `${s.variable} vs ${s.mu}`;
    case 'association':
      return `${s.row} × ${s.column}`;
    case 'mcnemar':
      return `${s.first} vs ${s.second} (paired binary)`;
    case 'correlation':
      return `${s.method} correlation of ${s.variables.join(', ')}`;
    case 'normality':
      return `Normality of ${s.variables.join(', ')}${s.group ? ` by ${s.group}` : ''}`;
    case 'equal_variances':
      return `Variance of ${s.variable} by ${s.group}`;
    case 'proportion':
      return `P(${s.variable} = ${s.level}) vs ${s.p0}`;
    case 'goodness_of_fit':
      return `Distribution of ${s.variable}`;
    case 'regression':
      return `${s.family[0].toUpperCase()}${s.family.slice(1)} regression of ${s.outcome} on ${s.predictors.join(', ') || '…'}`;
    case 'kaplan_meier':
      return `Survival (${s.time}) ${s.group ? `by ${s.group}` : 'overall'}`;
    case 'cox':
      return `Cox model of ${s.event} on ${s.predictors.join(', ') || '…'}`;
    case 'diagnostic':
      return `Accuracy of ${s.test}${s.threshold !== null && s.threshold !== undefined ? ` ${s.direction === 'lower' ? '≤' : '≥'} ${s.threshold}` : ''} against ${s.reference}`;
    case 'roc':
      return `ROC of ${s.markers.join(', ') || '…'} for ${s.reference}`;
    case 'kappa':
      return `Kappa: ${s.a} vs ${s.b}${s.weights !== 'none' ? ` (${s.weights})` : ''}`;
    case 'bland_altman':
      return `Bland–Altman: ${s.a} vs ${s.b}`;
    case 'icc':
      return `ICC across ${s.raters.join(', ') || '…'}`;
    case 'filter':
      return `${FILTER_KINDS.find((k) => k[0] === s.kind)?.[1].split(' (')[0]} filter of ${s.signal} (${[s.low, s.high].filter((v) => v !== null && v !== undefined).join('–')} Hz)`;
    case 'spectrum':
      return `Power spectrum of ${s.signal} (${s.fs} Hz)`;
    case 'spectrogram':
      return `Spectrogram of ${s.signal}`;
    case 'ecg':
      return `R peaks and HRV from ${s.signal}`;
    case 'hrv':
      return `HRV from ${s.rr}`;
    case 'autocorrelation':
      return `Autocorrelation of ${s.signal} (lags 1–${s.max_lag})`;
    case 'change_points':
      return `Change points in ${s.signal}`;
  }
}

const num = (v: number | null | undefined, d = 3) => {
  if (v === null || v === undefined || Number.isNaN(v)) return '—';
  if (v !== 0 && (Math.abs(v) < 0.001 || Math.abs(v) >= 1e6)) return v.toExponential(2);
  return Number(v.toFixed(d)).toString();
};
const estText = (e: Estimate | null | undefined) =>
  !e ? '—' : e.ci ? `${num(e.value)} (${num(e.ci[0])} to ${num(e.ci[1])})` : num(e.value);
const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '').slice(0, 60) || 'figure';

// ---------------------------------------------------------------- plan builder

function MultiToggle({ options, value, onChange, label }: { options: string[]; value: string[]; onChange: (v: string[]) => void; label: string }) {
  return (
    <div className="d-flex flex-wrap gap-1" role="group" aria-label={label}>
      {options.map((o) => {
        const on = value.includes(o);
        return (
          <button key={o} type="button" className={`btn chip-toggle ${on ? 'btn-primary' : 'btn-outline-secondary'}`} aria-pressed={on} onClick={() => onChange(on ? value.filter((v) => v !== o) : [...value, o])}>
            {o}
          </button>
        );
      })}
    </div>
  );
}

function Select<T extends string>({ id, label, value, options, onChange }: { id: string; label: string; value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <div className="mb-2">
      <label className="form-label small mb-1" htmlFor={id}>{label}</label>
      <select id={id} className="form-select form-select-sm" value={value} onChange={(e) => onChange(e.target.value as T)}>
        {options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
      </select>
    </div>
  );
}

interface Columns {
  all: ColumnProfile[];
  numeric: string[];
  groupable: string[];
  binary: string[];
  levels: (c: string) => string[];
  /** The likely follow-up time and event columns, for survival analyses. */
  time: string;
  event: string;
  /** Sampling rate for signal analyses (from the plan, else 250 Hz). */
  fs: number;
  /** The likely signal column. */
  signal: string;
}

function useColumns(profiles: ColumnProfile[], fs: number): Columns {
  return useMemo(() => {
    const numeric = profiles.filter((c) => c.kind === 'numeric' && c.unique > 2).map((c) => c.name);
    const groupable = profiles.filter((c) => c.unique >= 2 && c.unique <= 12).map((c) => c.name);
    const binary = profiles.filter((c) => c.unique === 2).map((c) => c.name);
    const levels = (name: string) => profiles.find((c) => c.name === name)?.top_values.map((t) => t[0]) ?? [];
    const time = numeric.find((n) => /time|day|month|year|follow|durat|surv|los/i.test(n)) ?? numeric[0] ?? '';
    const event = binary.find((n) => /died|death|dead|event|status|mortal|outcome|relapse/i.test(n)) ?? binary[0] ?? '';
    const signal = numeric.find((n) => /ecg|eeg|ppg|signal|resp|pressure|flow|abp|spo2|mv$/i.test(n) && !/^time/i.test(n)) ?? numeric.find((n) => !/^(time|t)(_s|_ms)?$/i.test(n)) ?? numeric[0] ?? '';
    return { all: profiles, numeric, groupable, binary, levels, time, event, fs, signal };
  }, [profiles, fs]);
}

function defaultSpec(t: AnalysisType, c: Columns, target: string | null): AnalysisSpec {
  const n0 = c.numeric[0] ?? '';
  const n1 = c.numeric[1] ?? n0;
  const g = target && c.groupable.includes(target) ? target : c.groupable[0] ?? '';
  const otherCat = c.groupable.find((x) => x !== g) ?? g;
  switch (t) {
    case 'table_one':
      return { type: 'table_one', group: g || null, variables: [], exclude: [], nonnormal: [], normal: [], tests: true, smd: true };
    case 'compare_groups':
      return { type: 'compare_groups', variable: n0, group: g, method: 'auto' };
    case 'paired':
      return { type: 'paired', first: n0, second: n1, method: 'paired_t' };
    case 'one_sample':
      return { type: 'one_sample', variable: n0, mu: 0, method: 'paired_t' };
    case 'association':
      return { type: 'association', row: otherCat, column: g, method: 'auto' };
    case 'mcnemar':
      return { type: 'mcnemar', first: c.binary[0] ?? '', second: c.binary[1] ?? c.binary[0] ?? '' };
    case 'correlation':
      return { type: 'correlation', variables: c.numeric.slice(0, 4), method: 'spearman' };
    case 'normality':
      return { type: 'normality', variables: c.numeric.slice(0, 3), group: null };
    case 'equal_variances':
      return { type: 'equal_variances', variable: n0, group: g };
    case 'proportion': {
      const lv = c.levels(g);
      return { type: 'proportion', variable: g, level: lv[lv.length - 1] ?? '1', p0: 0.5 };
    }
    case 'goodness_of_fit': {
      const lv = c.levels(otherCat);
      return { type: 'goodness_of_fit', variable: otherCat, proportions: Object.fromEntries(lv.map((l) => [l, Number((1 / Math.max(1, lv.length)).toFixed(4))])) };
    }
    case 'regression': {
      const out = target && c.binary.includes(target) ? target : c.binary[0] ?? '';
      const lv = c.levels(out);
      return { type: 'regression', family: 'logistic', outcome: out, positive_level: lv[lv.length - 1] ?? '1', predictors: c.all.filter((x) => x.name !== out && c.numeric.includes(x.name)).slice(0, 3).map((x) => x.name), categorical: [], reference: {} };
    }
    case 'kaplan_meier': {
      const lv = c.levels(c.event);
      const grp = c.groupable.find((x) => x !== c.event && c.levels(x).length <= 6) ?? null;
      return { type: 'kaplan_meier', time: c.time, event: c.event, event_level: lv.includes('1') ? '1' : lv[lv.length - 1] ?? null, group: grp, weight: 'log_rank', times: [] };
    }
    case 'diagnostic': {
      const ref = c.binary.find((n) => /sepsis|disease|diagnos|reference|outcome|infect|positive/i.test(n)) ?? (target && c.binary.includes(target) ? target : c.binary[0] ?? '');
      const test = c.binary.find((n) => n !== ref) ?? c.numeric[0] ?? '';
      const numericTest = !c.binary.includes(test);
      const med = c.all.find((x) => x.name === test)?.median ?? null;
      return { type: 'diagnostic', test, reference: ref, threshold: numericTest ? med : null, direction: 'higher', prevalence: null };
    }
    case 'roc': {
      const ref = c.binary.find((n) => /sepsis|disease|diagnos|reference|outcome|infect/i.test(n)) ?? (target && c.binary.includes(target) ? target : c.binary[0] ?? '');
      const cands = c.numeric.filter((n) => n !== ref);
      const likely = cands.filter((n) => !/^(age|id|.*_id|year|time.*|.*days?)$/i.test(n));
      return { type: 'roc', reference: ref, markers: (likely.length ? likely : cands).slice(0, 2), directions: [] };
    }
    case 'kappa': {
      const ord = c.groupable.filter((n) => !c.binary.includes(n));
      const a = ord.find((n) => /triage|rater|grade|score|a$/i.test(n)) ?? ord[0] ?? c.groupable[0] ?? '';
      const b = ord.find((n) => n !== a && n.replace(/[_ ]?(a|1)$/i, '') === a.replace(/[_ ]?(a|1)$/i, '')) ?? ord.find((n) => n !== a) ?? a;
      return { type: 'kappa', a, b, weights: 'none', levels: [] };
    }
    case 'bland_altman': {
      // Two columns measuring the same thing, e.g. lactate_lab and lactate_poc.
      const stem = (n: string) => n.split(/[_ ]/)[0].toLowerCase();
      const a = c.numeric.find((n) => c.numeric.some((x) => x !== n && stem(x) === stem(n))) ?? c.numeric[0] ?? '';
      const pair = c.numeric.find((n) => n !== a && stem(n) === stem(a));
      return { type: 'bland_altman', a, b: pair ?? c.numeric[1] ?? a, relative: false };
    }
    case 'icc': {
      const groups = new Map<string, string[]>();
      for (const n of c.numeric) {
        const key = n.replace(/[_ ]?\d+$/, '');
        groups.set(key, [...(groups.get(key) ?? []), n]);
      }
      const best = [...groups.values()].filter((g) => g.length >= 2).sort((x, y) => y.length - x.length)[0];
      return { type: 'icc', raters: best ?? c.numeric.slice(0, 3) };
    }
    case 'cox': {
      const lv = c.levels(c.event);
      const preds = c.all.filter((x) => x.name !== c.time && x.name !== c.event && x.unique > 1 && (c.numeric.includes(x.name) || x.unique <= 12)).slice(0, 3).map((x) => x.name);
      return { type: 'cox', time: c.time, event: c.event, event_level: lv.includes('1') ? '1' : lv[lv.length - 1] ?? null, predictors: preds, categorical: [], reference: {} };
    }
    case 'filter': {
      const ecg = /ecg/i.test(c.signal);
      const mains = Math.min(50, c.fs / 2 - 1);
      return ecg && c.fs > 110 ? { type: 'filter', signal: c.signal, fs: c.fs, kind: 'bandstop', low: mains - 2, high: mains + 2, order: 4, zero_phase: true } : { type: 'filter', signal: c.signal, fs: c.fs, kind: 'lowpass', low: null, high: Number(Math.min(40, c.fs / 4).toPrecision(3)), order: 4, zero_phase: true };
    }
    case 'spectrum':
      return { type: 'spectrum', signal: c.signal, fs: c.fs, method: 'welch', segment_seconds: 4, overlap: 0.5, detrend: 'constant', bands: /resp/i.test(c.signal) ? BAND_PRESETS[1].bands : /eeg/i.test(c.signal) ? BAND_PRESETS[0].bands : /ecg/i.test(c.signal) ? BAND_PRESETS[2].bands : [] };
    case 'spectrogram':
      return { type: 'spectrogram', signal: c.signal, fs: c.fs, segment_seconds: 2, overlap: 0.5, max_frequency: Math.min(40, c.fs / 2) };
    case 'ecg':
      return { type: 'ecg', signal: c.numeric.find((n) => /ecg/i.test(n)) ?? c.signal, fs: c.fs, rate_changes: true };
    case 'hrv':
      return { type: 'hrv', rr: c.numeric.find((n) => /(^|_)(rr|nn)(_|$)|interval/i.test(n)) ?? c.numeric[0] ?? '' };
    case 'autocorrelation':
      return { type: 'autocorrelation', signal: c.signal, max_lag: 40, fs: null };
    case 'change_points':
      return { type: 'change_points', signal: c.signal, fs: null, cost: 'mean', penalty: null, min_size: 5 };
  }
}

function SpecForm({ spec, set, c, idp }: { spec: AnalysisSpec; set: (s: AnalysisSpec) => void; c: Columns; idp: string }) {
  const col = (opts: string[]): [string, string][] => opts.map((o) => [o, o]);
  const allNames = c.all.map((x) => x.name);
  switch (spec.type) {
    case 'table_one':
      return (
        <>
          <Select id={`${idp}-g`} label="Group by" value={spec.group ?? ''} options={[['', 'No grouping (whole cohort)'], ...col(c.groupable)]} onChange={(v) => set({ ...spec, group: v || null })} />
          <div className="form-check form-switch small">
            <input className="form-check-input" type="checkbox" id={`${idp}-t`} checked={spec.tests} onChange={(e) => set({ ...spec, tests: e.target.checked })} />
            <label className="form-check-label" htmlFor={`${idp}-t`}>Descriptive p-values</label>
          </div>
          <div className="form-check form-switch small mb-2">
            <input className="form-check-input" type="checkbox" id={`${idp}-s`} checked={spec.smd} onChange={(e) => set({ ...spec, smd: e.target.checked })} />
            <label className="form-check-label" htmlFor={`${idp}-s`}>Standardised mean differences</label>
          </div>
          <div className="small mb-1">Leave out</div>
          <MultiToggle label="Variables to leave out" options={allNames.filter((n) => n !== spec.group)} value={spec.exclude} onChange={(v) => set({ ...spec, exclude: v })} />
          <div className="small mb-1 mt-2">Always median [IQR] (skewed)</div>
          <MultiToggle label="Variables summarised as median and IQR" options={c.numeric.filter((n) => !spec.exclude.includes(n))} value={spec.nonnormal} onChange={(v) => set({ ...spec, nonnormal: v, normal: spec.normal.filter((x) => !v.includes(x)) })} />
          <div className="small mb-1 mt-2">Always mean (SD)</div>
          <MultiToggle label="Variables summarised as mean and SD" options={c.numeric.filter((n) => !spec.exclude.includes(n))} value={spec.normal} onChange={(v) => set({ ...spec, normal: v, nonnormal: spec.nonnormal.filter((x) => !v.includes(x)) })} />
          <p className="small text-body-secondary mt-2 mb-0">Other numeric variables use mean (SD) unless their skewness exceeds 1.</p>
        </>
      );
    case 'compare_groups':
      return (
        <>
          <Select id={`${idp}-v`} label="Measurement" value={spec.variable} options={col(c.numeric)} onChange={(v) => set({ ...spec, variable: v })} />
          <Select id={`${idp}-g`} label="Groups" value={spec.group} options={col(c.groupable)} onChange={(v) => set({ ...spec, group: v })} />
          <Select id={`${idp}-m`} label="Test" value={spec.method} options={GROUP_METHODS} onChange={(v) => set({ ...spec, method: v })} />
        </>
      );
    case 'paired':
      return (
        <>
          <Select id={`${idp}-a`} label="First measurement" value={spec.first} options={col(c.numeric)} onChange={(v) => set({ ...spec, first: v })} />
          <Select id={`${idp}-b`} label="Second measurement" value={spec.second} options={col(c.numeric)} onChange={(v) => set({ ...spec, second: v })} />
          <Select id={`${idp}-m`} label="Test" value={spec.method} options={PAIRED_METHODS} onChange={(v) => set({ ...spec, method: v })} />
        </>
      );
    case 'one_sample':
      return (
        <>
          <Select id={`${idp}-v`} label="Measurement" value={spec.variable} options={col(c.numeric)} onChange={(v) => set({ ...spec, variable: v })} />
          <div className="mb-2">
            <label className="form-label small mb-1" htmlFor={`${idp}-mu`}>Reference value</label>
            <input id={`${idp}-mu`} type="number" step="any" className="form-control form-control-sm" value={spec.mu} onChange={(e) => set({ ...spec, mu: Number(e.target.value) })} />
          </div>
          <Select id={`${idp}-m`} label="Test" value={spec.method} options={PAIRED_METHODS} onChange={(v) => set({ ...spec, method: v })} />
        </>
      );
    case 'association':
      return (
        <>
          <Select id={`${idp}-r`} label="Exposure (rows)" value={spec.row} options={col(c.groupable)} onChange={(v) => set({ ...spec, row: v })} />
          <Select id={`${idp}-c`} label="Outcome (columns)" value={spec.column} options={col(c.groupable)} onChange={(v) => set({ ...spec, column: v })} />
          <Select id={`${idp}-m`} label="Test" value={spec.method} options={ASSOC_METHODS} onChange={(v) => set({ ...spec, method: v })} />
        </>
      );
    case 'mcnemar':
      return (
        <>
          <Select id={`${idp}-a`} label="First binary result" value={spec.first} options={col(c.binary)} onChange={(v) => set({ ...spec, first: v })} />
          <Select id={`${idp}-b`} label="Second binary result (same two values)" value={spec.second} options={col(c.binary)} onChange={(v) => set({ ...spec, second: v })} />
        </>
      );
    case 'correlation':
      return (
        <>
          <Select id={`${idp}-m`} label="Coefficient" value={spec.method} options={CORR_METHODS} onChange={(v) => set({ ...spec, method: v })} />
          <div className="small mb-1">Variables (two or more)</div>
          <MultiToggle label="Variables to correlate" options={c.numeric} value={spec.variables} onChange={(v) => set({ ...spec, variables: v })} />
        </>
      );
    case 'normality':
      return (
        <>
          <Select id={`${idp}-g`} label="Within groups of" value={spec.group ?? ''} options={[['', 'No grouping'], ...col(c.groupable)]} onChange={(v) => set({ ...spec, group: v || null })} />
          <div className="small mb-1">Variables</div>
          <MultiToggle label="Variables to check" options={c.numeric} value={spec.variables} onChange={(v) => set({ ...spec, variables: v })} />
        </>
      );
    case 'equal_variances':
      return (
        <>
          <Select id={`${idp}-v`} label="Measurement" value={spec.variable} options={col(c.numeric)} onChange={(v) => set({ ...spec, variable: v })} />
          <Select id={`${idp}-g`} label="Groups" value={spec.group} options={col(c.groupable)} onChange={(v) => set({ ...spec, group: v })} />
        </>
      );
    case 'proportion': {
      const lv = c.levels(spec.variable);
      return (
        <>
          <Select id={`${idp}-v`} label="Variable" value={spec.variable} options={col(c.groupable)} onChange={(v) => set({ ...spec, variable: v, level: c.levels(v).slice(-1)[0] ?? spec.level })} />
          <Select id={`${idp}-l`} label="Level counted as success" value={spec.level} options={col(lv.length ? lv : [spec.level])} onChange={(v) => set({ ...spec, level: v })} />
          <div className="mb-2">
            <label className="form-label small mb-1" htmlFor={`${idp}-p0`}>Reference proportion</label>
            <input id={`${idp}-p0`} type="number" min={0} max={1} step={0.01} className="form-control form-control-sm" value={spec.p0} onChange={(e) => set({ ...spec, p0: Number(e.target.value) })} />
          </div>
        </>
      );
    }
    case 'regression': {
      const outcomes = spec.family === 'logistic' ? c.binary : c.numeric;
      const lv = c.levels(spec.outcome);
      const candidates = c.all.map((x) => x.name).filter((n) => n !== spec.outcome && n !== spec.exposure);
      const cats = spec.predictors.filter((p) => !c.numeric.includes(p) || (spec.categorical ?? []).includes(p));
      const setFamily = (f: Family) => {
        const o = f === 'logistic' ? (c.binary.includes(spec.outcome) ? spec.outcome : c.binary[0] ?? '') : c.numeric.includes(spec.outcome) ? spec.outcome : c.numeric[0] ?? '';
        const l = c.levels(o);
        set({ ...spec, family: f, outcome: o, positive_level: f === 'logistic' ? l[l.length - 1] ?? null : null, exposure: f === 'poisson' ? spec.exposure ?? null : null, predictors: spec.predictors.filter((p) => p !== o) });
      };
      return (
        <>
          <Select id={`${idp}-f`} label="Model" value={spec.family} options={FAMILIES} onChange={setFamily} />
          <Select id={`${idp}-o`} label="Outcome" value={spec.outcome} options={col(outcomes.length ? outcomes : [spec.outcome])} onChange={(v) => { const l = c.levels(v); set({ ...spec, outcome: v, positive_level: spec.family === 'logistic' ? l[l.length - 1] ?? null : null, predictors: spec.predictors.filter((p) => p !== v) }); }} />
          {spec.family === 'logistic' && <Select id={`${idp}-e`} label="Event (outcome value)" value={spec.positive_level ?? ''} options={col(lv.length ? lv : [spec.positive_level ?? ''])} onChange={(v) => set({ ...spec, positive_level: v })} />}
          {spec.family === 'poisson' && <Select id={`${idp}-x`} label="Exposure (person-time, optional)" value={spec.exposure ?? ''} options={[['', 'None'], ...col(c.numeric.filter((n) => n !== spec.outcome))]} onChange={(v) => set({ ...spec, exposure: v || null, predictors: spec.predictors.filter((p) => p !== v) })} />}
          <div className="small mb-1">Predictors</div>
          <MultiToggle label="Predictors" options={candidates} value={spec.predictors} onChange={(v) => set({ ...spec, predictors: v })} />
          {spec.predictors.some((p) => c.numeric.includes(p)) && (
            <>
              <div className="small mb-1 mt-2">Treat as categories</div>
              <MultiToggle label="Numeric predictors treated as categories" options={spec.predictors.filter((p) => c.numeric.includes(p))} value={spec.categorical ?? []} onChange={(v) => set({ ...spec, categorical: v })} />
            </>
          )}
          {cats.map((p) => {
            const levels = c.levels(p);
            if (levels.length < 2) return null;
            return <Select key={p} id={`${idp}-ref-${p}`} label={`Reference level of ${p}`} value={spec.reference?.[p] ?? levels[0]} options={col(levels)} onChange={(v) => set({ ...spec, reference: { ...(spec.reference ?? {}), [p]: v } })} />;
          })}
        </>
      );
    }
    case 'kaplan_meier':
    case 'cox': {
      const lv = c.levels(spec.event);
      const setEvent = (v: string) => {
        const l = c.levels(v);
        const base = { ...spec, event: v, event_level: l.includes('1') ? '1' : l[l.length - 1] ?? null };
        set(base.type === 'cox' ? { ...base, predictors: base.predictors.filter((p) => p !== v) } : { ...base, group: base.group === v ? null : base.group });
      };
      const common = (
        <>
          <Select id={`${idp}-t`} label="Follow-up time" value={spec.time} options={col(c.numeric.length ? c.numeric : [spec.time])} onChange={(v) => set(spec.type === 'cox' ? { ...spec, time: v, predictors: spec.predictors.filter((p) => p !== v) } : { ...spec, time: v })} />
          <Select id={`${idp}-ev`} label="Event indicator" value={spec.event} options={col(c.binary.length ? c.binary : [spec.event])} onChange={setEvent} />
          <Select id={`${idp}-el`} label="Value meaning the event happened" value={spec.event_level ?? ''} options={col(lv.length ? lv : [spec.event_level ?? ''])} onChange={(v) => set({ ...spec, event_level: v })} />
        </>
      );
      if (spec.type === 'kaplan_meier') {
        const times = (spec.times ?? []).join(', ');
        return (
          <>
            {common}
            <Select id={`${idp}-g`} label="Compare groups" value={spec.group ?? ''} options={[['', 'No grouping (one curve)'], ...col(c.groupable.filter((g) => g !== spec.event))]} onChange={(v) => set({ ...spec, group: v || null })} />
            {spec.group && <Select id={`${idp}-w`} label="Test" value={spec.weight} options={WEIGHTS} onChange={(v) => set({ ...spec, weight: v })} />}
            <div className="mb-2">
              <label className="form-label small mb-1" htmlFor={`${idp}-at`}>Report survival at times (comma-separated)</label>
              <input id={`${idp}-at`} className="form-control form-control-sm" placeholder="e.g. 365, 730" defaultValue={times} onBlur={(e) => set({ ...spec, times: e.target.value.split(/[,;\s]+/).map(Number).filter((v) => Number.isFinite(v) && v > 0) })} />
            </div>
          </>
        );
      }
      const candidates = c.all.map((x) => x.name).filter((n) => n !== spec.time && n !== spec.event);
      const cats = spec.predictors.filter((p) => !c.numeric.includes(p) || (spec.categorical ?? []).includes(p));
      return (
        <>
          {common}
          <div className="small mb-1">Predictors</div>
          <MultiToggle label="Predictors" options={candidates} value={spec.predictors} onChange={(v) => set({ ...spec, predictors: v })} />
          {spec.predictors.some((p) => c.numeric.includes(p)) && (
            <>
              <div className="small mb-1 mt-2">Treat as categories</div>
              <MultiToggle label="Numeric predictors treated as categories" options={spec.predictors.filter((p) => c.numeric.includes(p))} value={spec.categorical ?? []} onChange={(v) => set({ ...spec, categorical: v })} />
            </>
          )}
          {cats.map((p) => {
            const levels = c.levels(p);
            if (levels.length < 2) return null;
            return <Select key={p} id={`${idp}-ref-${p}`} label={`Reference level of ${p}`} value={spec.reference?.[p] ?? levels[0]} options={col(levels)} onChange={(v) => set({ ...spec, reference: { ...(spec.reference ?? {}), [p]: v } })} />;
          })}
        </>
      );
    }
    case 'diagnostic': {
      const numericTest = c.numeric.includes(spec.test) && !c.binary.includes(spec.test);
      const tl = c.levels(spec.test);
      const rl = c.levels(spec.reference);
      const tests = c.all.map((x) => x.name).filter((n) => n !== spec.reference && (c.binary.includes(n) || c.numeric.includes(n)));
      return (
        <>
          <Select id={`${idp}-r`} label="Reference standard" value={spec.reference} options={col(c.binary.length ? c.binary : [spec.reference])} onChange={(v) => set({ ...spec, reference: v, reference_positive: null })} />
          <Select id={`${idp}-rp`} label="Value meaning diseased" value={spec.reference_positive ?? rl[rl.length - 1] ?? ''} options={col(rl.length ? rl : [''])} onChange={(v) => set({ ...spec, reference_positive: v })} />
          <Select id={`${idp}-t`} label="Index test" value={spec.test} options={col(tests.length ? tests : [spec.test])} onChange={(v) => { const num = c.numeric.includes(v) && !c.binary.includes(v); set({ ...spec, test: v, test_positive: null, threshold: num ? c.all.find((x) => x.name === v)?.median ?? 0 : null }); }} />
          {numericTest ? (
            <>
              <div className="mb-2">
                <label className="form-label small mb-1" htmlFor={`${idp}-th`}>Positive threshold (pre-specified)</label>
                <input id={`${idp}-th`} type="number" step="any" className="form-control form-control-sm" value={spec.threshold ?? ''} onChange={(e) => set({ ...spec, threshold: e.target.value === '' ? null : Number(e.target.value) })} />
              </div>
              <Select id={`${idp}-d`} label="Positive when" value={spec.direction ?? 'higher'} options={[['higher', 'At or above the threshold'], ['lower', 'At or below the threshold']]} onChange={(v) => set({ ...spec, direction: v })} />
            </>
          ) : (
            <Select id={`${idp}-tp`} label="Value meaning test positive" value={spec.test_positive ?? tl[tl.length - 1] ?? ''} options={col(tl.length ? tl : [''])} onChange={(v) => set({ ...spec, test_positive: v })} />
          )}
          <div className="mb-2">
            <label className="form-label small mb-1" htmlFor={`${idp}-pv`}>Also report PPV and NPV at prevalence (optional, 0–1)</label>
            <input id={`${idp}-pv`} type="number" min={0} max={1} step={0.01} className="form-control form-control-sm" placeholder="e.g. 0.1" value={spec.prevalence ?? ''} onChange={(e) => set({ ...spec, prevalence: e.target.value === '' ? null : Number(e.target.value) })} />
          </div>
        </>
      );
    }
    case 'roc': {
      const rl = c.levels(spec.reference);
      const markers = c.numeric.filter((n) => n !== spec.reference);
      return (
        <>
          <Select id={`${idp}-r`} label="Reference standard" value={spec.reference} options={col(c.binary.length ? c.binary : [spec.reference])} onChange={(v) => set({ ...spec, reference: v, reference_positive: null, markers: spec.markers.filter((m) => m !== v) })} />
          <Select id={`${idp}-rp`} label="Value meaning diseased" value={spec.reference_positive ?? rl[rl.length - 1] ?? ''} options={col(rl.length ? rl : [''])} onChange={(v) => set({ ...spec, reference_positive: v })} />
          <div className="small mb-1">Markers (one curve each; two or more are compared)</div>
          <MultiToggle label="Markers" options={markers} value={spec.markers} onChange={(v) => set({ ...spec, markers: v, directions: v.map((m) => spec.directions?.[spec.markers.indexOf(m)] ?? 'higher') })} />
          {spec.markers.map((m, k) => (
            <Select key={m} id={`${idp}-dir-${m}`} label={`Direction of ${m}`} value={spec.directions?.[k] ?? 'higher'} options={DIRECTIONS} onChange={(v) => set({ ...spec, directions: spec.markers.map((_, j) => (j === k ? v : spec.directions?.[j] ?? 'higher')) })} />
          ))}
        </>
      );
    }
    case 'kappa':
      return (
        <>
          <Select id={`${idp}-a`} label="Rater A" value={spec.a} options={col(c.groupable)} onChange={(v) => set({ ...spec, a: v })} />
          <Select id={`${idp}-b`} label="Rater B" value={spec.b} options={col(c.groupable)} onChange={(v) => set({ ...spec, b: v })} />
          <Select id={`${idp}-w`} label="Weights" value={spec.weights} options={KAPPA_WEIGHTS} onChange={(v) => set({ ...spec, weights: v })} />
        </>
      );
    case 'bland_altman':
      return (
        <>
          <Select id={`${idp}-a`} label="New method (A)" value={spec.a} options={col(c.numeric)} onChange={(v) => set({ ...spec, a: v })} />
          <Select id={`${idp}-b`} label="Comparison method (B)" value={spec.b} options={col(c.numeric)} onChange={(v) => set({ ...spec, b: v })} />
          <div className="form-check form-switch small mb-2">
            <input className="form-check-input" type="checkbox" id={`${idp}-rel`} checked={spec.relative} onChange={(e) => set({ ...spec, relative: e.target.checked })} />
            <label className="form-check-label" htmlFor={`${idp}-rel`}>Differences as % of the mean</label>
          </div>
        </>
      );
    case 'icc':
      return (
        <>
          <div className="small mb-1">Rater columns (one row per subject)</div>
          <MultiToggle label="Rater columns" options={c.numeric} value={spec.raters} onChange={(v) => set({ ...spec, raters: v })} />
        </>
      );
    case 'filter':
    case 'spectrum':
    case 'spectrogram':
    case 'ecg':
    case 'autocorrelation':
    case 'change_points':
    case 'hrv':
      return <SignalForm spec={spec} set={set} c={c} idp={idp} />;
    case 'goodness_of_fit': {
      const lv = Object.keys(spec.proportions);
      const total = lv.reduce((a, k) => a + (spec.proportions[k] || 0), 0);
      return (
        <>
          <Select id={`${idp}-v`} label="Variable" value={spec.variable} options={col(c.groupable)} onChange={(v) => { const l = c.levels(v); set({ ...spec, variable: v, proportions: Object.fromEntries(l.map((x) => [x, Number((1 / Math.max(1, l.length)).toFixed(4))])) }); }} />
          <div className="small mb-1">Expected proportions</div>
          {lv.map((l) => (
            <div className="input-group input-group-sm mb-1" key={l}>
              <span className="input-group-text text-truncate" style={{ maxWidth: '55%' }}>{l}</span>
              <input type="number" min={0} max={1} step={0.01} aria-label={`Expected proportion of ${l}`} className="form-control" value={spec.proportions[l]} onChange={(e) => set({ ...spec, proportions: { ...spec.proportions, [l]: Number(e.target.value) } })} />
            </div>
          ))}
          <p className={`small mb-0 ${Math.abs(total - 1) > 1e-6 ? 'text-danger' : 'text-body-secondary'}`}>Sum {total.toFixed(3)}{Math.abs(total - 1) > 1e-6 ? ' (should be 1)' : ''}</p>
        </>
      );
    }
  }
}

function NumInput({ id, label, value, onChange, step = 'any', min, max, placeholder, hint }: { id: string; label: string; value: number | null | undefined; onChange: (v: number | null) => void; step?: string | number; min?: number; max?: number; placeholder?: string; hint?: string }) {
  return (
    <div className="mb-2">
      <label className="form-label small mb-1" htmlFor={id}>{label}</label>
      <input id={id} type="number" step={step} min={min} max={max} placeholder={placeholder} className="form-control form-control-sm" value={value ?? ''} onChange={(e) => onChange(e.target.value === '' ? null : Number(e.target.value))} />
      {hint && <div className="form-text small">{hint}</div>}
    </div>
  );
}

type SignalSpec = Extract<AnalysisSpec, { type: 'filter' | 'spectrum' | 'spectrogram' | 'ecg' | 'hrv' | 'autocorrelation' | 'change_points' }>;

function SignalForm({ spec, set, c, idp }: { spec: SignalSpec; set: (s: AnalysisSpec) => void; c: Columns; idp: string }) {
  const col = (opts: string[]): [string, string][] => opts.map((o) => [o, o]);
  const signals = c.numeric.length ? c.numeric : [''];
  const fsInput = (s: SignalSpec & { fs: number }) => (
    <NumInput id={`${idp}-fs`} label="Sampling rate (Hz)" value={s.fs} min={0} onChange={(v) => set({ ...s, fs: v ?? 0 } as AnalysisSpec)} hint="Samples per second, from the recording's documentation or its time column." />
  );
  switch (spec.type) {
    case 'filter': {
      const needLow = spec.kind !== 'lowpass';
      const needHigh = spec.kind !== 'highpass';
      return (
        <>
          <Select id={`${idp}-s`} label="Signal" value={spec.signal} options={col(signals)} onChange={(v) => set({ ...spec, signal: v })} />
          {fsInput(spec)}
          <Select id={`${idp}-k`} label="Filter" value={spec.kind} options={FILTER_KINDS} onChange={(v) => set({ ...spec, kind: v, low: v === 'lowpass' ? null : spec.low ?? 0.5, high: v === 'highpass' ? null : spec.high ?? Math.min(40, spec.fs / 4) })} />
          <div className="row g-2">
            {needLow && <div className="col"><NumInput id={`${idp}-lo`} label={spec.kind === 'highpass' ? 'Cut-off (Hz)' : 'Lower edge (Hz)'} value={spec.low} min={0} onChange={(v) => set({ ...spec, low: v })} /></div>}
            {needHigh && <div className="col"><NumInput id={`${idp}-hi`} label={spec.kind === 'lowpass' ? 'Cut-off (Hz)' : 'Upper edge (Hz)'} value={spec.high} min={0} onChange={(v) => set({ ...spec, high: v })} /></div>}
          </div>
          <Select id={`${idp}-o`} label="Order" value={String(spec.order)} options={[['2', '2'], ['4', '4 (default)'], ['6', '6'], ['8', '8']]} onChange={(v) => set({ ...spec, order: Number(v) })} />
          <div className="form-check form-switch small mb-2">
            <input className="form-check-input" type="checkbox" id={`${idp}-zp`} checked={spec.zero_phase} onChange={(e) => set({ ...spec, zero_phase: e.target.checked })} />
            <label className="form-check-label" htmlFor={`${idp}-zp`}>Zero phase (forward and backward; no delay)</label>
          </div>
        </>
      );
    }
    case 'spectrum': {
      const preset = BAND_PRESETS.find((p) => JSON.stringify(p.bands) === JSON.stringify(spec.bands))?.name ?? 'Custom';
      return (
        <>
          <Select id={`${idp}-s`} label="Signal" value={spec.signal} options={col(signals)} onChange={(v) => set({ ...spec, signal: v })} />
          {fsInput(spec)}
          <Select id={`${idp}-m`} label="Method" value={spec.method} options={[['welch', 'Welch (averaged segments; lower variance)'], ['periodogram', 'Periodogram (whole record; finest resolution)']]} onChange={(v) => set({ ...spec, method: v })} />
          {spec.method === 'welch' && (
            <div className="row g-2">
              <div className="col"><NumInput id={`${idp}-seg`} label="Segment (s)" value={spec.segment_seconds} min={0} onChange={(v) => set({ ...spec, segment_seconds: v ?? 4 })} /></div>
              <div className="col"><NumInput id={`${idp}-ov`} label="Overlap (0–0.9)" value={spec.overlap} min={0} max={0.9} step={0.05} onChange={(v) => set({ ...spec, overlap: v ?? 0.5 })} /></div>
            </div>
          )}
          <Select id={`${idp}-dt`} label="Detrending" value={spec.detrend} options={DETRENDS} onChange={(v) => set({ ...spec, detrend: v })} />
          <Select id={`${idp}-bp`} label="Frequency bands" value={preset} options={[...BAND_PRESETS.map((p) => [p.name, p.name] as [string, string]), ...(preset === 'Custom' ? [['Custom', 'Custom (from the plan file)'] as [string, string]] : [])]} onChange={(v) => set({ ...spec, bands: BAND_PRESETS.find((p) => p.name === v)?.bands ?? spec.bands })} />
          {spec.bands.length > 0 && <p className="small text-body-secondary mb-2">{spec.bands.map((b) => `${b.name} ${b.low}–${b.high} Hz`).join(' · ')}</p>}
        </>
      );
    }
    case 'spectrogram':
      return (
        <>
          <Select id={`${idp}-s`} label="Signal" value={spec.signal} options={col(signals)} onChange={(v) => set({ ...spec, signal: v })} />
          {fsInput(spec)}
          <div className="row g-2">
            <div className="col"><NumInput id={`${idp}-seg`} label="Window (s)" value={spec.segment_seconds} min={0} onChange={(v) => set({ ...spec, segment_seconds: v ?? 2 })} /></div>
            <div className="col"><NumInput id={`${idp}-ov`} label="Overlap (0–0.9)" value={spec.overlap} min={0} max={0.9} step={0.05} onChange={(v) => set({ ...spec, overlap: v ?? 0.5 })} /></div>
          </div>
          <NumInput id={`${idp}-mf`} label="Highest frequency shown (Hz)" value={spec.max_frequency} min={0} placeholder="Nyquist" onChange={(v) => set({ ...spec, max_frequency: v })} />
        </>
      );
    case 'ecg':
      return (
        <>
          <Select id={`${idp}-s`} label="ECG lead" value={spec.signal} options={col(signals)} onChange={(v) => set({ ...spec, signal: v })} />
          {fsInput(spec)}
          <div className="form-check form-switch small mb-2">
            <input className="form-check-input" type="checkbox" id={`${idp}-rc`} checked={spec.rate_changes} onChange={(e) => set({ ...spec, rate_changes: e.target.checked })} />
            <label className="form-check-label" htmlFor={`${idp}-rc`}>Find changes in heart rate (PELT on the tachogram)</label>
          </div>
        </>
      );
    case 'hrv':
      return <Select id={`${idp}-rr`} label="RR intervals (ms), one beat per row" value={spec.rr} options={col(signals)} onChange={(v) => set({ ...spec, rr: v })} />;
    case 'autocorrelation':
      return (
        <>
          <Select id={`${idp}-s`} label="Series" value={spec.signal} options={col(signals)} onChange={(v) => set({ ...spec, signal: v })} />
          <NumInput id={`${idp}-ml`} label="Largest lag (samples)" value={spec.max_lag} min={1} step={1} onChange={(v) => set({ ...spec, max_lag: Math.max(1, Math.round(v ?? 40)) })} />
          <NumInput id={`${idp}-fs`} label="Sampling rate (Hz, optional)" value={spec.fs} min={0} placeholder="lags in samples" onChange={(v) => set({ ...spec, fs: v })} />
        </>
      );
    case 'change_points':
      return (
        <>
          <Select id={`${idp}-s`} label="Series" value={spec.signal} options={col(signals)} onChange={(v) => set({ ...spec, signal: v })} />
          <Select id={`${idp}-c`} label="Detect" value={spec.cost} options={COSTS} onChange={(v) => set({ ...spec, cost: v })} />
          <div className="row g-2">
            <div className="col"><NumInput id={`${idp}-pen`} label="Penalty (optional)" value={spec.penalty} min={0} placeholder="BIC-type" onChange={(v) => set({ ...spec, penalty: v })} /></div>
            <div className="col"><NumInput id={`${idp}-mn`} label="Shortest segment" value={spec.min_size} min={2} step={1} onChange={(v) => set({ ...spec, min_size: Math.max(2, Math.round(v ?? 5)) })} /></div>
          </div>
          <NumInput id={`${idp}-fs`} label="Sampling rate (Hz, optional)" value={spec.fs} min={0} placeholder="positions in samples" onChange={(v) => set({ ...spec, fs: v })} />
          <p className="small text-body-secondary mb-2">Up to 20,000 samples. For a raw waveform, segment a derived series instead (heart rate, RR intervals, a trend); the ECG analysis already finds changes in heart rate.</p>
        </>
      );
  }
}

function PlanBuilder({ cfg, setCfg, c, target, suggestedCleaning }: { cfg: StatisticsConfig; setCfg: (c: StatisticsConfig) => void; c: Columns; target: string | null; suggestedCleaning: StatisticsConfig['cleaning'] }) {
  const { loadSurvivalSample, loadDiagnosticSample, loadSignalSample, dataset } = useStore();
  const [adding, setAdding] = useState<AnalysisType>('compare_groups');
  const [draft, setDraft] = useState<AnalysisSpec>(() => defaultSpec('compare_groups', c, target));
  const [editing, setEditing] = useState<number | null>(null);
  const update = (i: number, s: AnalysisSpec) => setCfg({ ...cfg, analyses: cfg.analyses.map((a, k) => (k === i ? s : a)) });
  const move = (i: number, d: -1 | 1) => {
    const a = [...cfg.analyses];
    const j = i + d;
    if (j < 0 || j >= a.length) return;
    [a[i], a[j]] = [a[j], a[i]];
    setCfg({ ...cfg, analyses: a });
    setEditing(null);
  };
  return (
    <div className="card">
      <div className="card-header"><h2 className="h6 mb-0"><i className="bi bi-list-check me-2" aria-hidden="true" />Analysis plan</h2></div>
      <div className="card-body">
        <div className="form-check form-switch small mb-2">
          <input className="form-check-input" type="checkbox" id="st-clean" checked={!!cfg.cleaning} disabled={!suggestedCleaning} onChange={(e) => setCfg({ ...cfg, cleaning: e.target.checked ? suggestedCleaning : undefined })} />
          <label className="form-check-label" htmlFor="st-clean">Clean first: drop duplicates, set implausible values missing</label>
        </div>
        <Select id="st-adj" label="Multiple-comparison adjustment" value={cfg.adjustment} options={ADJUSTMENTS} onChange={(v) => setCfg({ ...cfg, adjustment: v })} />
        <ol className="list-unstyled d-grid gap-2 mt-3 mb-3">
          {cfg.analyses.map((a, i) => (
            <li key={i} className="plan-item">
              <div className="d-flex align-items-start gap-2">
                <i className={`bi ${typeInfo(a.type).icon} mt-1 text-primary`} aria-hidden="true" />
                <div className="flex-grow-1 min-w-0">
                  <div className="small fw-semibold text-break">{i + 1}. {describe(a)}</div>
                  <div className="small text-body-secondary">{typeInfo(a.type).label}</div>
                </div>
                <div className="btn-group btn-group-sm flex-shrink-0">
                  <button type="button" className="btn btn-light border" onClick={() => move(i, -1)} disabled={i === 0} aria-label={`Move analysis ${i + 1} up`}><i className="bi bi-arrow-up" /></button>
                  <button type="button" className="btn btn-light border" onClick={() => setEditing(editing === i ? null : i)} aria-label={`Edit analysis ${i + 1}`} aria-expanded={editing === i}><i className="bi bi-pencil" /></button>
                  <button type="button" className="btn btn-light border" onClick={() => { setCfg({ ...cfg, analyses: cfg.analyses.filter((_, k) => k !== i) }); setEditing(null); }} aria-label={`Remove analysis ${i + 1}`}><i className="bi bi-trash" /></button>
                </div>
              </div>
              {editing === i && <div className="mt-2 pt-2 border-top"><SpecForm spec={a} set={(s) => update(i, s)} c={c} idp={`ed${i}`} /></div>}
            </li>
          ))}
          {cfg.analyses.length === 0 && <li className="small text-body-secondary">No analyses yet. Add one below.</li>}
        </ol>
        <div className="border rounded-3 p-2 bg-body-tertiary">
          <Select id="st-add" label="Add an analysis" value={adding} options={TYPES.map((t) => [t.type, t.label] as [AnalysisType, string])} onChange={(t) => { setAdding(t); setDraft(defaultSpec(t, c, target)); }} />
          <p className="small text-body-secondary">{typeInfo(adding).hint}</p>
          {DIAGNOSTIC_TYPES.includes(adding) && !dataset?.name.startsWith('synthetic_diagnostic_study') && (
            <p className="small">
              <button type="button" className="btn btn-link btn-sm p-0 align-baseline" onClick={loadDiagnosticSample}>Load the synthetic diagnostic study</button> to try it: a reference standard, a rapid test, markers, two lactate methods and repeated ratings.
            </p>
          )}
          {SIGNAL_TYPES.includes(adding) && !dataset?.name.startsWith('synthetic_ecg_recording') && (
            <p className="small">
              <button type="button" className="btn btn-link btn-sm p-0 align-baseline" onClick={loadSignalSample}>Load the synthetic ECG recording</button> to try it: two minutes of ECG and respiration at 250 Hz, with a change in heart rate.
            </p>
          )}
          {(adding === 'kaplan_meier' || adding === 'cox') && !dataset?.name.startsWith('synthetic_follow_up') && (
            <p className="small">
              Needs a follow-up time and an event column.{' '}
              <button type="button" className="btn btn-link btn-sm p-0 align-baseline" onClick={loadSurvivalSample}>Load the synthetic follow-up cohort</button> to try it.
            </p>
          )}
          <SpecForm spec={draft} set={setDraft} c={c} idp="new" />
          <button type="button" className="btn btn-sm btn-outline-primary w-100 mt-2" onClick={() => { setCfg({ ...cfg, analyses: [...cfg.analyses, draft] }); setDraft(defaultSpec(adding, c, target)); }}>
            <i className="bi bi-plus-lg me-1" aria-hidden="true" />Add to plan
          </button>
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- results

function PCell({ t }: { t: TestResult | null }) {
  if (!t) return <td />;
  return <td title={t.test}>{t.p_value < 0.001 ? '<0.001' : t.p_value.toFixed(3)}</td>;
}

function TableOneView({ t, report, index }: { t: TableOne; report: StatisticsReport; index: number }) {
  const hasTest = t.rows.some((r) => r.test);
  const hasSmd = t.rows.some((r) => r.smd !== null);
  const label = (r: TableOne['rows'][number]) => `${r.variable}, ${r.summary === 'mean_sd' ? 'mean (SD)' : r.summary === 'median_iqr' ? 'median [IQR]' : 'n (%)'}`;
  const smdRows = t.rows.filter((r) => r.smd !== null).map((r) => ({ name: r.variable, smd: r.smd! })).sort((a, b) => b.smd - a.smd);
  return (
    <>
      <TableExports report={report} index={index} name="table1" />
      <div className="table-responsive">
        <table className="table table-sm small table-one mb-2">
          <thead>
            <tr>
              <th scope="col">Characteristic</th>
              <th scope="col">Overall<br /><span className="fw-normal text-body-secondary">n = {t.n}</span></th>
              {t.groups.map((g) => <th scope="col" key={g.label}>{t.group} = {g.label}<br /><span className="fw-normal text-body-secondary">n = {g.n}</span></th>)}
              {hasTest && <th scope="col">p</th>}
              {hasSmd && <th scope="col">SMD</th>}
              <th scope="col">Missing</th>
            </tr>
          </thead>
          <tbody>
            {t.rows.map((r) => [
              <tr key={r.variable} className="var-row" title={r.reason}>
                <td className="fw-semibold">{label(r)}</td>
                <td>{r.overall.text}</td>
                {t.groups.map((g, k) => <td key={g.label}>{r.by_group[k]?.text}</td>)}
                {hasTest && <PCell t={r.test} />}
                {hasSmd && <td>{r.smd === null ? '' : r.smd.toFixed(3)}</td>}
                <td>{r.missing > 0 ? r.missing : ''}</td>
              </tr>,
              ...r.levels.map((l) => (
                <tr key={`${r.variable}:${l.level}`} className="level-row">
                  <td>{l.level}</td>
                  <td>{l.overall.text}</td>
                  {t.groups.map((g, k) => <td key={g.label}>{l.by_group[k]?.text}</td>)}
                  {hasTest && <td />}
                  {hasSmd && <td />}
                  <td />
                </tr>
              )),
            ])}
          </tbody>
        </table>
      </div>
      {t.notes.map((n) => <p className="small text-body-secondary mb-1" key={n}>{n}</p>)}
      {hasTest && <p className="small text-body-secondary mb-2">Hover a p-value to see its test. Tests are chosen per variable: Welch t / Welch ANOVA for mean (SD) rows, Mann–Whitney / Kruskal–Wallis for median [IQR] rows, chi-square or Fisher for categories.</p>}
      {smdRows.length > 0 && (
        <div className="mt-3" style={{ maxWidth: 640 }}>
          <Figure title="Covariate balance (standardised mean differences)" filename={`smd_${slug(t.group ?? 'cohort')}`} caption={<>Filled points are at or above 0.1, a common threshold for meaningful imbalance. With more than two groups, the largest pairwise SMD is shown.</>}>
            <SmdPlot rows={smdRows} label={`Standardised mean differences by ${t.group}`} />
          </Figure>
        </div>
      )}
    </>
  );
}

function Headline({ t }: { t: TestResult }) {
  const items: [string, ReactNode][] = [
    [t.statistic_name, <>{num(t.statistic)}{t.df !== null && <span className="fw-normal text-body-secondary"> · df {num(t.df, 2)}{t.df2 !== null ? `, ${num(t.df2, 2)}` : ''}</span>}</>],
    ['p-value', formatPValue(t.p_value)],
  ];
  if (t.p_adjusted !== undefined) items.push(['Adjusted p', formatPValue(t.p_adjusted)]);
  if (t.estimate) items.push([t.estimate.name, estText(t.estimate)]);
  if (t.effect_size) items.push([t.effect_size.name, estText(t.effect_size)]);
  items.push(['n', t.n.join(' / ')]);
  return (
    <div className="result-headline mb-2">
      {items.map(([k, v]) => (
        <div key={k}>
          <div className="k text-truncate" title={k}>{k}</div>
          <div className="v">{v}</div>
        </div>
      ))}
    </div>
  );
}

function TestView({ r }: { r: AnalysisResult & { output: { kind: 'test' } } }) {
  const o = r.output;
  const t = o.test;
  const showBoxes = o.groups && o.groups.length > 0 && (r.spec.type === 'compare_groups' || r.spec.type === 'paired' || r.spec.type === 'one_sample' || r.spec.type === 'equal_variances');
  return (
    <>
      <div className="small mb-1"><span className="fw-semibold">{t.test}</span> <span className="text-body-secondary">· H₀: {t.null_hypothesis}</span></div>
      <Headline t={t} />
      {t.notes.length > 0 && <ul className="small text-body-secondary mb-2 ps-3">{t.notes.map((n) => <li key={n}>{n}</li>)}</ul>}
      <div className="row g-3">
        {o.groups && o.groups.length > 0 && (
          <div className="col-12">
            <div className="table-responsive">
              <table className="table table-sm small mb-0 stat-figure">
                <thead><tr><th scope="col">Group</th><th scope="col">n</th><th scope="col">Mean (SD)</th><th scope="col">Median [IQR]</th><th scope="col">Range</th></tr></thead>
                <tbody>
                  {o.groups.map((g) => (
                    <tr key={g.label}><td className="text-break">{g.label}</td><td>{g.n}</td><td className="text-nowrap">{num(g.mean)} ({num(g.sd)})</td><td className="text-nowrap">{num(g.median)} [{num(g.q1)}, {num(g.q3)}]</td><td className="text-nowrap">{num(g.min)} to {num(g.max)}</td></tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
        {showBoxes && (
          <div className="col-12" style={{ maxWidth: 640 }}>
            <Figure title={r.title} filename={slug(r.title)} caption="Box: interquartile range; thick line: median; open circle: mean; whisker: range.">
              <BoxSummaryChart rows={o.groups!.map((g) => ({ ...g, name: g.label }))} label={`Distribution summary: ${r.title}`} unit={'variable' in r.spec ? r.spec.variable : r.spec.type === 'paired' ? `${r.spec.first}, ${r.spec.second}` : 'value'} />
            </Figure>
          </div>
        )}
        {o.table && (
          <>
            <div className="col-12" style={{ maxWidth: 640 }}>
              <div className="table-responsive">
                <table className="table table-sm small mb-0 stat-figure">
                  <thead><tr><th scope="col">{o.table.row_variable} \ {o.table.column_variable}</th>{o.table.column_levels.map((l) => <th scope="col" key={l}>{l}</th>)}<th scope="col">Total</th></tr></thead>
                  <tbody>
                    {o.table.row_levels.map((l, i) => {
                      const tot = o.table!.counts[i].reduce((a, b) => a + b, 0);
                      return <tr key={l}><th scope="row" className="fw-normal">{l}</th>{o.table!.counts[i].map((v, k) => <td key={k}>{v} <span className="text-body-secondary">({tot ? ((100 * v) / tot).toFixed(1) : '0.0'}%)</span></td>)}<td>{tot}</td></tr>;
                    })}
                  </tbody>
                </table>
              </div>
              {o.measures && o.measures.length > 0 && (
                <dl className="row small mt-2 mb-0">
                  {o.measures.map((m) => [<dt className="col-6 fw-normal text-body-secondary" key={m.name + 'k'}>{m.name}</dt>, <dd className="col-6 mb-1 fw-semibold" key={m.name + 'v'}>{estText(m)}</dd>])}
                </dl>
              )}
            </div>
            <div className="col-12" style={{ maxWidth: 640 }}>
              <Figure title={r.title} filename={slug(r.title)} caption={`Distribution of ${o.table.column_variable} within each level of ${o.table.row_variable}.`}>
                <StackedProportions rows={o.table.row_levels.map((l, i) => ({ name: l, counts: o.table!.counts[i] }))} levels={o.table.column_levels} legendTitle={o.table.column_variable} label={`${o.table.column_variable} by ${o.table.row_variable}`} />
              </Figure>
            </div>
          </>
        )}
      </div>
      {o.checks && o.checks.length > 0 && (
        <div className="mt-3">
          <div className="small fw-semibold mb-1">Assumption checks and alternatives <span className="fw-normal text-body-secondary">(for context; not adjusted)</span></div>
          <ul className="small mb-0 ps-3">
            {o.checks.map((c) => <li key={c.test}>{c.test}: {c.statistic_name} = {num(c.statistic)}, p = {formatPValue(c.p_value)}</li>)}
          </ul>
        </div>
      )}
    </>
  );
}

function CorrelationView({ r }: { r: AnalysisResult & { output: { kind: 'correlation' } } }) {
  const o = r.output;
  const idx = new Map(o.variables.map((v, i) => [v, i]));
  const m = new Map<string, TestResult>();
  for (const p of o.pairs) {
    const a = idx.get(p.a)!;
    const b = idx.get(p.b)!;
    m.set(`${a},${b}`, p.result);
    m.set(`${b},${a}`, p.result);
  }
  const symbol = o.method === 'pearson' ? 'r' : o.method === 'spearman' ? 'ρ' : 'τ';
  return (
    <div className="row g-3">
      <div className="col-12" style={{ maxWidth: 640 }}>
        <Figure title={r.title} filename={slug(r.title)} caption={`${o.method[0].toUpperCase()}${o.method.slice(1)} coefficients; blue is positive, red negative.`}>
          <CorrelationHeatmap variables={o.variables} symbol={symbol} label={r.title} value={(a, b) => m.get(`${a},${b}`)?.estimate?.value ?? null} pValue={(a, b) => { const t = m.get(`${a},${b}`); return t ? t.p_adjusted ?? t.p_value : null; }} />
        </Figure>
      </div>
      <div className="col-12" style={{ maxWidth: 640 }}>
        <div className="table-responsive">
          <table className="table table-sm small mb-0 stat-figure">
            <thead><tr><th scope="col">Pair</th><th scope="col">{symbol} (95% CI)</th><th scope="col">p</th><th scope="col">Adj. p</th><th scope="col">n</th></tr></thead>
            <tbody>
              {o.pairs.map((p) => (
                <tr key={`${p.a}-${p.b}`}><td className="text-break">{p.a} × {p.b}</td><td className="text-nowrap">{estText(p.result.estimate)}</td><td>{formatPValue(p.result.p_value)}</td><td>{p.result.p_adjusted === undefined ? '—' : formatPValue(p.result.p_adjusted)}</td><td>{p.result.n[0]}</td></tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}

function TestsView({ r }: { r: AnalysisResult & { output: { kind: 'tests' } } }) {
  return (
    <div className="table-responsive">
      <table className="table table-sm small mb-0 stat-figure">
        <thead><tr><th scope="col">Variable</th><th scope="col">Test</th><th scope="col">Statistic</th><th scope="col">p</th><th scope="col">Adj. p</th><th scope="col">n</th></tr></thead>
        <tbody>
          {r.output.tests.map(([name, t]) => (
            <tr key={name}><td className="text-break">{name}</td><td>{t.test}</td><td>{t.statistic_name} = {num(t.statistic, 4)}</td><td>{formatPValue(t.p_value)}</td><td>{t.p_adjusted === undefined ? '—' : formatPValue(t.p_adjusted)}</td><td>{t.n.join(' / ')}</td></tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function TableExports({ report, index, name }: { report: StatisticsReport; index: number; name: string }) {
  const [copied, setCopied] = useState(false);
  const exp = (format: 'markdown' | 'html' | 'latex' | 'csv', ext: string, type: string) => download(`${name}.${ext}`, engine.tableExport(report, index, format), type);
  const copyHtml = async () => {
    const html = engine.tableExport(report, index, 'html');
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'text/html': new Blob([html], { type: 'text/html' }), 'text/plain': new Blob([engine.tableExport(report, index, 'csv')], { type: 'text/plain' }) })]);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      download(`${name}.html`, html, 'text/html');
    }
  };
  return (
    <div className="d-flex flex-wrap gap-1 mb-2">
      <button type="button" className="btn btn-sm btn-outline-primary" onClick={copyHtml}><i className="bi bi-clipboard me-1" aria-hidden="true" />{copied ? 'Copied' : 'Copy for Word'}</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('html', 'html', 'text/html')}>HTML</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('latex', 'tex', 'application/x-tex')}>LaTeX</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('csv', 'csv', 'text/csv')}>CSV</button>
      <button type="button" className="btn btn-sm btn-light border" onClick={() => exp('markdown', 'md', 'text/markdown')}>Markdown</button>
    </div>
  );
}

function RegressionView({ m, title, report, index }: { m: RegressionResult; title: string; report: StatisticsReport; index: number }) {
  const ratio = m.family !== 'linear';
  const metric = m.family === 'logistic' ? 'Odds ratio' : m.family === 'poisson' ? 'Rate ratio' : 'Coefficient';
  const f = m.fit;
  const head: [string, ReactNode][] = [
    ['n', <>{m.n}{m.n_excluded > 0 && <span className="fw-normal text-body-secondary"> · {m.n_excluded} excluded</span>}</>],
  ];
  if (m.events !== undefined) head.push([m.family === 'logistic' ? `Events (${m.outcome} = ${m.positive_level})` : 'Total count', m.events]);
  head.push([`Model ${f.overall.statistic_name}`, <>{num(f.overall.statistic)} <span className="fw-normal text-body-secondary">· df {f.overall.df}</span></>]);
  head.push(['Model p', formatPValue(f.overall.p_value)]);
  if (f.r_squared !== undefined) head.push(['R² (adjusted)', `${num(f.r_squared)} (${num(f.adj_r_squared)})`]);
  if (f.pseudo_r_squared !== undefined) head.push(['McFadden R²', num(f.pseudo_r_squared)]);
  if (f.c_statistic !== undefined) head.push(['c-statistic', num(f.c_statistic)]);
  if (f.brier !== undefined) head.push(['Brier score', num(f.brier, 4)]);
  if (f.dispersion !== undefined) head.push(['Dispersion', num(f.dispersion)]);
  head.push(['AIC / BIC', `${f.aic.toFixed(1)} / ${f.bic.toFixed(1)}`]);
  const rows = m.coefficients.slice(1).map((c) => ({
    name: c.name,
    value: c.ratio ? c.ratio.value : c.estimate,
    lower: c.ratio?.ci ? c.ratio.ci[0] : c.ci[0],
    upper: c.ratio?.ci ? c.ratio.ci[1] : c.ci[1],
    p: c.p_value,
  }));
  return (
    <>
      <div className="result-headline mb-3">
        {head.map(([k, v]) => (
          <div key={k}>
            <div className="k text-truncate" title={k}>{k}</div>
            <div className="v">{v}</div>
          </div>
        ))}
      </div>
      <TableExports report={report} index={index} name={`${m.family}_regression_${slug(m.outcome)}`} />
      <div className="table-responsive mb-3">
        <table className="table table-sm small mb-0 stat-figure">
          <thead>
            <tr>
              <th scope="col">Term</th>
              <th scope="col">Estimate (95% CI)</th>
              <th scope="col">SE</th>
              <th scope="col">{m.family === 'linear' ? 't' : 'z'}</th>
              <th scope="col">p</th>
              {ratio && <th scope="col">{metric} (95% CI)</th>}
            </tr>
          </thead>
          <tbody>
            {m.coefficients.map((c) => (
              <tr key={c.name}>
                <td className="text-break">{c.name}</td>
                <td className="text-nowrap">{num(c.estimate)} ({num(c.ci[0])} to {num(c.ci[1])})</td>
                <td>{num(c.std_error)}</td>
                <td>{c.statistic.toFixed(2)}</td>
                <td>{formatPValue(c.p_value)}</td>
                {ratio && <td className="text-nowrap fw-semibold">{estText(c.ratio)}</td>}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="row g-3">
        <div className="col-12" style={{ maxWidth: 640 }}>
          <Figure title={`${metric}s: ${title}`} filename={`forest_${slug(title)}`} caption={`Filled squares: p < 0.05. Dashed line: no effect (${ratio ? '1' : '0'}).`}>
            <CoefficientForest rows={rows} ratio={ratio} metric={metric} label={`${metric}s with 95% confidence intervals`} />
          </Figure>
        </div>
        <div className="col-12">
          <div className="small fw-semibold mb-1">Tests of each predictor</div>
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure">
              <thead><tr><th scope="col">Predictor</th><th scope="col">df</th><th scope="col">Statistic</th><th scope="col">p</th></tr></thead>
              <tbody>{m.term_tests.map((t) => <tr key={t.term}><td>{t.term}</td><td>{t.df}</td><td>{t.statistic_name} = {num(t.statistic)}</td><td>{formatPValue(t.p_value)}</td></tr>)}</tbody>
            </table>
          </div>
          <p className="small text-body-secondary mt-1 mb-0">{m.family === 'linear' ? 'Partial F-test: the predictor added last, given all others.' : 'Likelihood-ratio test: the model with and without the predictor, given all others.'}</p>
        </div>
        <div className="col-lg-6" style={{ maxWidth: 520 }}>
          <Figure title="Residuals against fitted values" filename={`residuals_${slug(title)}`} caption={m.family === 'linear' ? 'Raw residuals. A funnel suggests unequal variance; a curve suggests a missed non-linearity.' : 'Pearson residuals against fitted values.'}>
            <ScatterChart points={m.residuals} reference="zero" xLabel={m.family === 'logistic' ? 'Fitted probability' : 'Fitted value'} yLabel="Residual" label="Residuals against fitted values" />
          </Figure>
        </div>
        {m.qq && m.qq.length > 0 && (
          <div className="col-lg-6" style={{ maxWidth: 520 }}>
            <Figure title="Normal Q–Q plot of residuals" filename={`qq_${slug(title)}`} caption="Standardised residuals against normal quantiles. Points near the line suggest normal residuals.">
              <ScatterChart points={m.qq} reference="identity" xLabel="Normal quantile" yLabel="Standardised residual" label="Normal quantile-quantile plot" />
            </Figure>
          </div>
        )}
        {m.calibration && m.calibration.length > 0 && (
          <div className="col-lg-6" style={{ maxWidth: 520 }}>
            <Figure title="Calibration by risk decile" filename={`calibration_${slug(title)}`} caption="Observed event rate against mean predicted risk in ten equal-sized groups (the Hosmer–Lemeshow groups).">
              <CalibrationChart bins={m.calibration.map((g) => [g.mean_predicted, g.observed / g.n, g.n])} label="Calibration by risk decile" />
            </Figure>
          </div>
        )}
        <div className="col-12">
          <div className="small fw-semibold mb-1">Diagnostics</div>
          <ul className="small mb-2 ps-3">
            {m.diagnostics.map((d) => <li key={d.test}>{d.test}: {d.statistic_name} = {num(d.statistic)}{d.df !== null ? `, df ${num(d.df)}` : ''}, p = {formatPValue(d.p_value)}{d.notes[0] ? <span className="text-body-secondary"> · {d.notes[0]}</span> : null}</li>)}
            {m.vif.length > 0 && <li>Variance inflation factors: {m.vif.map(([n, v]) => <span key={n} className={v > 5 ? 'fw-semibold text-danger' : ''}>{n} {v.toFixed(2)}; </span>)}</li>}
            <li>Cook's distance: maximum {num(m.influence.max_cooks_distance)}{m.influence.top_rows[0] ? ` (source row ${m.influence.top_rows[0][0]})` : ''}; {m.influence.n_influential} row(s) above 4/n. Maximum leverage {num(m.influence.max_leverage)}.</li>
            {!f.converged && <li className="text-danger">The fit did not converge in {f.iterations} iterations.</li>}
          </ul>
          {m.influence.top_rows.length > 0 && m.influence.max_cooks_distance > 1 && (
            <div className="alert alert-light border small py-2 mb-0">
              Most influential source rows: {m.influence.top_rows.slice(0, 5).map(([r, d]) => `row ${r} (D = ${num(d)})`).join(', ')}. Check them in Data Quality before interpreting the model.
            </div>
          )}
        </div>
      </div>
    </>
  );
}

const timeText = (v: number | null) => (v === null ? 'NR' : num(v));
const pctText = (v: number | null) => (v === null ? '—' : `${(100 * v).toFixed(1)}%`);

function HeadlineGrid({ items }: { items: [string, ReactNode][] }) {
  return (
    <div className="result-headline mb-3">
      {items.map(([k, v]) => (
        <div key={k}>
          <div className="k text-truncate" title={k}>{k}</div>
          <div className="v">{v}</div>
        </div>
      ))}
    </div>
  );
}

function SurvivalView({ m, title, report, index }: { m: SurvivalResult; title: string; report: StatisticsReport; index: number }) {
  const [bands, setBands] = useState(true);
  const t = m.test;
  const at = m.curves[0]?.at_times.map((a) => a.time) ?? [];
  const head: [string, ReactNode][] = [
    ['n', <>{m.n}{m.n_excluded > 0 && <span className="fw-normal text-body-secondary"> · {m.n_excluded} excluded</span>}</>],
    [`Events (${m.event} = ${m.event_level})`, m.curves.reduce((a, c) => a + c.events, 0)],
  ];
  if (t) {
    head.push([t.test.replace(' (generalised Wilcoxon)', ''), <>{t.statistic_name} {num(t.statistic)} <span className="fw-normal text-body-secondary">· df {t.df}</span></>]);
    head.push(['p-value', formatPValue(t.p_value)]);
    if (t.p_adjusted !== undefined) head.push(['Adjusted p', formatPValue(t.p_adjusted)]);
  } else if (m.curves[0]) {
    head.push(['Median survival (95% CI)', `${timeText(m.curves[0].median)} (${timeText(m.curves[0].median_ci[0])} to ${timeText(m.curves[0].median_ci[1])})`]);
  }
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`survival_${slug(m.group ?? m.time)}`} />
      <div className="table-responsive mb-3">
        <table className="table table-sm small mb-0 stat-figure">
          <thead>
            <tr>
              <th scope="col">{m.group ?? 'Cohort'}</th>
              <th scope="col">n</th>
              <th scope="col">Events</th>
              <th scope="col">Median (95% CI)</th>
              {at.map((x) => <th scope="col" key={x}>S({num(x)}) (95% CI)</th>)}
              {t && <th scope="col">Observed / expected</th>}
            </tr>
          </thead>
          <tbody>
            {m.curves.map((c) => (
              <tr key={c.label}>
                <td className="text-break">{c.label}</td>
                <td>{c.n}</td>
                <td>{c.events}</td>
                <td className="text-nowrap">{c.median === null ? 'Not reached' : `${num(c.median)} (${timeText(c.median_ci[0])} to ${timeText(c.median_ci[1])})`}</td>
                {c.at_times.map((a) => <td key={a.time} className="text-nowrap">{a.survival === null ? '—' : `${pctText(a.survival)} (${pctText(a.lower)} to ${pctText(a.upper)})`}</td>)}
                {t && <td>{c.observed_expected ? `${c.observed_expected[0]} / ${num(c.observed_expected[1], 2)}` : '—'}</td>}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="form-check form-switch small mb-2">
        <input className="form-check-input" type="checkbox" id={`km-bands-${index}`} checked={bands} onChange={(e) => setBands(e.target.checked)} />
        <label className="form-check-label" htmlFor={`km-bands-${index}`}>Show 95% confidence bands</label>
      </div>
      <div style={{ maxWidth: 640 }}>
        <Figure title={title} filename={`kaplan_meier_${slug(title)}`} caption={<>Kaplan–Meier estimates{bands ? ' with 95% bands (log(−log) Greenwood)' : ''}; ticks mark censored observations. {t ? `${t.test}: p = ${formatPValue(t.p_value)}.` : ''}</>}>
          <KaplanMeierChart curves={m.curves} showCi={bands} xLabel={m.time} label={`Kaplan–Meier curves: ${title}`} />
        </Figure>
      </div>
      {t && <p className="small text-body-secondary mt-2 mb-0">{t.notes[0]} Median survival is the first time the curve reaches 50%; NR means it was not reached during follow-up.</p>}
    </>
  );
}

function CoxView({ m, title, report, index }: { m: CoxResult; title: string; report: StatisticsReport; index: number }) {
  const [which, setWhich] = useState(0);
  const lr = m.tests[0];
  const head: [string, ReactNode][] = [
    ['n', <>{m.n}{m.n_excluded > 0 && <span className="fw-normal text-body-secondary"> · {m.n_excluded} excluded</span>}</>],
    [`Events (${m.event} = ${m.event_level})`, m.events],
    ['Likelihood ratio', <>χ² {num(lr.statistic)} <span className="fw-normal text-body-secondary">· df {lr.df}</span></>],
    ['Model p', formatPValue(lr.p_value)],
  ];
  if (m.concordance !== null) head.push(["Harrell's C", num(m.concordance)]);
  head.push(['AIC', m.aic.toFixed(1)]);
  const rows = m.coefficients.map((c) => ({ name: c.name, value: c.hazard_ratio, lower: c.ci[0], upper: c.ci[1], p: c.p_value }));
  const j = Math.min(which, m.coefficients.length - 1);
  const resid = m.schoenfeld.map(([t, r]) => [t, r[j]] as [number, number]);
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`cox_${slug(m.event)}`} />
      <div className="table-responsive mb-3">
        <table className="table table-sm small mb-0 stat-figure">
          <thead><tr><th scope="col">Term</th><th scope="col">Hazard ratio (95% CI)</th><th scope="col">Coefficient</th><th scope="col">SE</th><th scope="col">z</th><th scope="col">p</th></tr></thead>
          <tbody>
            {m.coefficients.map((c) => (
              <tr key={c.name}>
                <td className="text-break">{c.name}</td>
                <td className="text-nowrap fw-semibold">{num(c.hazard_ratio)} ({num(c.ci[0])} to {num(c.ci[1])})</td>
                <td>{num(c.coefficient)}</td>
                <td>{num(c.std_error)}</td>
                <td>{c.z.toFixed(2)}</td>
                <td>{formatPValue(c.p_value)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="row g-3">
        <div className="col-12" style={{ maxWidth: 640 }}>
          <Figure title={`Hazard ratios: ${title}`} filename={`forest_${slug(title)}`} caption="Filled squares: p < 0.05. Dashed line: no effect (hazard ratio 1). Log scale.">
            <CoefficientForest rows={rows} ratio metric="Hazard ratio" label="Hazard ratios with 95% confidence intervals" />
          </Figure>
        </div>
        <div className="col-12">
          <div className="small fw-semibold mb-1">Tests</div>
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure">
              <thead><tr><th scope="col">Test</th><th scope="col">df</th><th scope="col">χ²</th><th scope="col">p</th></tr></thead>
              <tbody>
                {[...m.term_tests, ...m.tests].map((t) => <tr key={t.test}><td>{t.test}</td><td>{t.df}</td><td>{num(t.statistic)}</td><td>{formatPValue(t.p_value)}</td></tr>)}
              </tbody>
            </table>
          </div>
          <p className="small text-body-secondary mt-1 mb-0">Per-predictor tests compare the model with and without the predictor. The score test equals the log-rank test for a single binary predictor.</p>
        </div>
        <div className="col-lg-6">
          <div className="small fw-semibold mb-1">Proportional-hazards check <span className="fw-normal text-body-secondary">(Grambsch–Therneau, rank of time)</span></div>
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure">
              <thead><tr><th scope="col">Predictor</th><th scope="col">χ²</th><th scope="col">p</th></tr></thead>
              <tbody>
                {m.ph_tests.map((t, k) => (
                  <tr key={t.name} className={k === j ? 'table-active' : ''}>
                    <td><button type="button" className="btn btn-link btn-sm p-0 text-start text-break" onClick={() => setWhich(k)} aria-pressed={k === j}>{t.name}</button></td>
                    <td>{num(t.statistic)}</td>
                    <td className={t.p_value < 0.05 ? 'fw-semibold text-danger' : ''}>{formatPValue(t.p_value)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <p className="small text-body-secondary mt-1 mb-0">Each test has 1 df. A small p suggests the hazard ratio changes over time. Choose a predictor to plot its residuals.</p>
        </div>
        {resid.length > 0 && (
          <div className="col-lg-6" style={{ maxWidth: 520 }}>
            <Figure title={`Scaled Schoenfeld residuals: ${m.coefficients[j].name}`} filename={`schoenfeld_${slug(m.coefficients[j].name)}`} caption="β(t) estimates at each event time, with a running mean. A flat trend around the dashed line (the fitted log hazard ratio) supports proportional hazards.">
              <ScatterChart points={resid} reference={m.coefficients[j].coefficient} trend xLabel={m.time} yLabel={`β(t) for ${m.coefficients[j].name}`.slice(0, 40)} label={`Scaled Schoenfeld residuals for ${m.coefficients[j].name}`} />
            </Figure>
          </div>
        )}
      </div>
    </>
  );
}

const pctCi = (e: Estimate) => (e.ci ? `${(100 * e.value).toFixed(1)}% (${(100 * e.ci[0]).toFixed(1)} to ${(100 * e.ci[1]).toFixed(1)})` : `${(100 * e.value).toFixed(1)}%`);
const isRatio = (e: Estimate) => /ratio|Youden/.test(e.name);

function DiagnosticView({ m, report, index }: { m: DiagnosticResult; report: StatisticsReport; index: number }) {
  const get = (name: string) => m.measures.find((x) => x.name === name);
  const head: [string, ReactNode][] = [
    ['Index test', <span className="text-break">{m.rule}</span>],
    ['n', <>{m.n}{m.n_excluded > 0 && <span className="fw-normal text-body-secondary"> · {m.n_excluded} excluded</span>}</>],
  ];
  for (const k of ['Sensitivity', 'Specificity']) {
    const e = get(k);
    if (e) head.push([k, pctCi(e)]);
  }
  for (const k of ['Positive likelihood ratio', 'Negative likelihood ratio']) {
    const e = get(k);
    if (e) head.push([k.replace('likelihood ratio', 'LR'), estText(e)]);
  }
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`accuracy_${slug(m.test)}`} />
      <div className="row g-3">
        <div className="col-md-5">
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure text-center">
              <thead><tr><th scope="col" className="text-start">{m.test}</th><th scope="col">{m.reference} +</th><th scope="col">{m.reference} −</th><th scope="col">Total</th></tr></thead>
              <tbody>
                <tr><th scope="row" className="text-start fw-normal">Test +</th><td className="fw-semibold">{m.true_positive}</td><td>{m.false_positive}</td><td>{m.true_positive + m.false_positive}</td></tr>
                <tr><th scope="row" className="text-start fw-normal">Test −</th><td>{m.false_negative}</td><td className="fw-semibold">{m.true_negative}</td><td>{m.false_negative + m.true_negative}</td></tr>
                <tr><th scope="row" className="text-start fw-normal">Total</th><td>{m.true_positive + m.false_negative}</td><td>{m.false_positive + m.true_negative}</td><td>{m.n}</td></tr>
              </tbody>
            </table>
          </div>
          <p className="small text-body-secondary mt-1 mb-0">Positive reference: {m.reference} = {m.reference_positive}.</p>
        </div>
        <div className="col-md-7">
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure">
              <thead><tr><th scope="col">Measure</th><th scope="col">Estimate (95% CI)</th></tr></thead>
              <tbody>
                {[...m.measures, ...(m.at_prevalence ?? [])].map((e) => (
                  <tr key={e.name}><td>{e.name}</td><td className="text-nowrap">{isRatio(e) ? estText(e) : pctCi(e)}</td></tr>
                ))}
              </tbody>
            </table>
          </div>
          <p className="small text-body-secondary mt-1 mb-0">Clopper–Pearson (exact) intervals for proportions; log-method intervals for ratios.</p>
        </div>
      </div>
    </>
  );
}

function RocView({ m, title, report, index }: { m: RocResult; title: string; report: StatisticsReport; index: number }) {
  const series = m.markers.map((k) => ({
    name: k.name,
    auc: k.auc,
    points: k.points.map((p) => [p[0], p[1], p[2] ?? Infinity] as [number, number, number]),
    best: [1 - k.youden_specificity, k.youden_sensitivity] as [number, number],
  }));
  const head: [string, ReactNode][] = [
    ['Diseased / non-diseased', `${m.n_positive} / ${m.n_negative}`],
    ...m.markers.slice(0, 3).map((k) => [`AUC ${k.name}`, `${k.auc.toFixed(3)} (${k.ci[0].toFixed(3)} to ${k.ci[1].toFixed(3)})`] as [string, ReactNode]),
  ];
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`roc_${slug(m.reference)}`} />
      <div className="table-responsive mb-3">
        <table className="table table-sm small mb-0 stat-figure">
          <thead><tr><th scope="col">Marker</th><th scope="col">AUC (95% CI)</th><th scope="col">SE</th><th scope="col">Youden threshold</th><th scope="col">Sensitivity</th><th scope="col">Specificity</th></tr></thead>
          <tbody>
            {m.markers.map((k) => (
              <tr key={k.name}>
                <td className="text-break">{k.name}{k.direction === 'lower' && <span className="text-body-secondary"> (lower = disease)</span>}</td>
                <td className="text-nowrap fw-semibold">{k.auc.toFixed(3)} ({k.ci[0].toFixed(3)} to {k.ci[1].toFixed(3)})</td>
                <td>{k.se.toFixed(4)}</td>
                <td className="text-nowrap">{k.direction === 'lower' ? '≤' : '≥'} {num(k.youden_threshold, 4)}</td>
                <td>{(100 * k.youden_sensitivity).toFixed(1)}%</td>
                <td>{(100 * k.youden_specificity).toFixed(1)}%</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="row g-3">
        <div className="col-12" style={{ maxWidth: 520 }}>
          <Figure title={title} filename={`roc_${slug(title)}`} caption="Empirical ROC curves; the open circle marks each marker's Youden threshold. Dashed diagonal: no discrimination.">
            <RocCurves series={series} label={`ROC curves: ${title}`} />
          </Figure>
        </div>
        {m.comparisons.length > 0 && (
          <div className="col-12" style={{ maxWidth: 720 }}>
            <div className="small fw-semibold mb-1">DeLong comparisons <span className="fw-normal text-body-secondary">(paired, same patients)</span></div>
            <div className="table-responsive">
              <table className="table table-sm small mb-0 stat-figure">
                <thead><tr><th scope="col">Markers</th><th scope="col">ΔAUC (95% CI)</th><th scope="col">p</th><th scope="col">Adj. p</th></tr></thead>
                <tbody>
                  {m.comparisons.map((c) => (
                    <tr key={`${c.a}-${c.b}`}><td className="text-break">{c.a} vs {c.b}</td><td className="text-nowrap">{estText(c.difference)}</td><td>{formatPValue(c.test.p_value)}</td><td>{c.test.p_adjusted === undefined ? '—' : formatPValue(c.test.p_adjusted)}</td></tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </div>
    </>
  );
}

function KappaView({ m, report, index }: { m: KappaResult; report: StatisticsReport; index: number }) {
  const max = Math.max(1, ...m.table.flat());
  const head: [string, ReactNode][] = [
    [m.kappa.name, estText(m.kappa)],
    [m.weights === 'none' ? 'Observed agreement' : 'Weighted agreement', `${(100 * m.observed).toFixed(1)}%`],
    ['Chance agreement', `${(100 * m.expected).toFixed(1)}%`],
    ['n', m.n],
  ];
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`kappa_${slug(m.a)}_${slug(m.b)}`} />
      <div className="table-responsive" style={{ maxWidth: 640 }}>
        <table className="table table-sm small mb-0 stat-figure text-center">
          <thead><tr><th scope="col" className="text-start">{m.a} \ {m.b}</th>{m.levels.map((l) => <th scope="col" key={l}>{l}</th>)}<th scope="col">Total</th></tr></thead>
          <tbody>
            {m.levels.map((l, i) => (
              <tr key={l}>
                <th scope="row" className="text-start fw-normal">{l}</th>
                {m.table[i].map((v, j) => (
                  <td key={j} style={{ background: `rgba(37, 125, 224, ${(0.45 * v) / max})` }} className={i === j ? 'fw-semibold' : ''}>{v}</td>
                ))}
                <td>{m.table[i].reduce((a, b) => a + b, 0)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="small text-body-secondary mt-1 mb-0">Diagonal cells are exact agreement; shading is proportional to the count. Test of κ = 0: z = {num(m.test.statistic)}, p = {formatPValue(m.test.p_value)}.</p>
    </>
  );
}

function BlandAltmanView({ m, title, report, index }: { m: BlandAltmanResult; title: string; report: StatisticsReport; index: number }) {
  const tri = (e: Estimate): [number, number, number] => [e.value, e.ci?.[0] ?? e.value, e.ci?.[1] ?? e.value];
  const unit = m.relative ? '%' : '';
  const pb = m.proportional_bias;
  const head: [string, ReactNode][] = [
    ['Bias (95% CI)', `${num(m.bias.value)}${unit} (${num(m.bias.ci?.[0])} to ${num(m.bias.ci?.[1])})`],
    ['Limits of agreement', `${num(m.lower.value)}${unit} to ${num(m.upper.value)}${unit}`],
    ['SD of differences', num(m.sd)],
    ['Proportional bias p', formatPValue(pb.p_value)],
    ['n', m.n],
  ];
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`bland_altman_${slug(m.a)}`} />
      <div className="row g-3">
        <div className="col-12" style={{ maxWidth: 600 }}>
          <Figure title={title} filename={`bland_altman_${slug(title)}`} caption={`Differences (${m.a} − ${m.b}${m.relative ? ', % of the mean' : ''}) against the mean of the two methods. Lines: bias and 95% limits of agreement; bands: their 95% confidence intervals.`}>
            <BlandAltmanChart points={m.points} bias={tri(m.bias)} lower={tri(m.lower)} upper={tri(m.upper)} xLabel={`Mean of ${m.a} and ${m.b}`} yLabel={`${m.a} − ${m.b}${m.relative ? ' (%)' : ''}`.slice(0, 44)} label={`Bland–Altman plot: ${title}`} />
          </Figure>
        </div>
        <div className="col-12" style={{ maxWidth: 600 }}>
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure">
              <thead><tr><th scope="col">Quantity</th><th scope="col">Estimate (95% CI)</th></tr></thead>
              <tbody>{[m.bias, m.lower, m.upper].map((e) => <tr key={e.name}><td>{e.name}</td><td className="text-nowrap">{estText(e)}</td></tr>)}</tbody>
            </table>
          </div>
          <ul className="small mt-2 mb-0 ps-3">
            <li>Slope of the difference on the mean: {estText(pb.estimate)}, p = {formatPValue(pb.p_value)}</li>
            {m.normality && <li>Shapiro–Wilk of the differences: W = {num(m.normality.statistic, 4)}, p = {formatPValue(m.normality.p_value)}</li>}
          </ul>
        </div>
      </div>
    </>
  );
}

function IccView({ m, report, index }: { m: IccResult; report: StatisticsReport; index: number }) {
  const rows = m.rows.map((r) => ({ name: r.kind, value: r.value, lower: r.ci[0], upper: r.ci[1], p: r.p_value }));
  return (
    <>
      <HeadlineGrid items={[['Subjects × raters', `${m.n} × ${m.k}`], ['ICC2 (absolute)', `${m.rows[1].value.toFixed(3)} (${m.rows[1].ci[0].toFixed(3)} to ${m.rows[1].ci[1].toFixed(3)})`], ['ICC3 (consistency)', `${m.rows[2].value.toFixed(3)} (${m.rows[2].ci[0].toFixed(3)} to ${m.rows[2].ci[1].toFixed(3)})`]]} />
      <TableExports report={report} index={index} name="icc" />
      <div className="table-responsive mb-3">
        <table className="table table-sm small mb-0 stat-figure">
          <thead><tr><th scope="col">Form</th><th scope="col">Model</th><th scope="col">ICC (95% CI)</th><th scope="col">F (df)</th><th scope="col">p</th></tr></thead>
          <tbody>
            {m.rows.map((r) => (
              <tr key={r.kind}><td className="fw-semibold">{r.kind}</td><td>{r.description}</td><td className="text-nowrap">{r.value.toFixed(3)} ({r.ci[0].toFixed(3)} to {r.ci[1].toFixed(3)})</td><td className="text-nowrap">{num(r.f)} ({num(r.df1)}, {num(r.df2)})</td><td>{formatPValue(r.p_value)}</td></tr>
            ))}
          </tbody>
        </table>
      </div>
      <div style={{ maxWidth: 560 }}>
        <Figure title="Intraclass correlation coefficients" filename="icc" caption="Each ICC with its 95% interval. Single-rater forms (ICC1–3) describe one rating; the k forms describe the mean of all raters.">
          <CoefficientForest rows={rows} ratio={false} metric="ICC" label="Intraclass correlation coefficients" />
        </Figure>
      </div>
    </>
  );
}

// ---------------------------------------------------------------- signal processing views

const hz = (v: number) => `${Number(v.toPrecision(4))} Hz`;
const sci = (v: number) => (v !== 0 && (Math.abs(v) >= 1e5 || Math.abs(v) < 1e-3) ? v.toExponential(3) : Number(v.toPrecision(4)).toString());

function FilterView({ m, title, report, index }: { m: FilterResult; title: string; report: StatisticsReport; index: number }) {
  const cut = m.cutoffs.map((v) => hz(v)).join(' – ');
  const gainAt = (f: number) => {
    const r = m.response;
    let best = r[0];
    for (const p of r) if (Math.abs(p[0] - f) < Math.abs(best[0] - f)) best = p;
    return best?.[1] ?? NaN;
  };
  const centre = m.filter_kind === 'bandstop' ? (m.cutoffs[0] + m.cutoffs[1]) / 2 : null;
  const head: [string, ReactNode][] = [
    ['Filter', `${FILTER_KINDS.find((k) => k[0] === m.filter_kind)?.[1].split(' (')[0]}, order ${m.order}`],
    ['Cut-off', cut],
    ['Phase', m.zero_phase ? 'Zero (forward–backward)' : 'Causal (one pass)'],
    ['RMS before → after', `${sci(m.rms_raw)} → ${sci(m.rms_filtered)}`],
  ];
  if (centre !== null) {
    const db = 20 * Math.log10(Math.max(gainAt(centre), 1e-300));
    head.push([`Attenuation at ${Number(centre.toPrecision(4))} Hz`, db < -120 ? 'below −120 dB' : `${db.toFixed(0)} dB`]);
  }
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`filter_${slug(m.signal)}`} />
      <div className="d-grid gap-3">
        <Figure title={`${m.signal}: before and after filtering`} filename={`filter_${slug(title)}`} caption={`First ${m.preview.length ? Math.round(m.preview[m.preview.length - 1][0] - m.preview[0][0]) : 0} s of ${m.n.toLocaleString()} samples at ${m.fs} Hz. Gray: raw; blue: filtered.`}>
          <TraceChart series={[{ name: 'Filtered', points: m.preview.map((p) => [p[0], p[2]]) }, { name: 'Raw', points: m.preview.map((p) => [p[0], p[1]]), tone: 'muted' }]} xLabel="Time (s)" yLabel={m.signal.slice(0, 40)} label={`Filtered and raw ${m.signal}`} />
        </Figure>
        <div style={{ maxWidth: 620 }}>
          <Figure title="Magnitude response" filename={`filter_response_${slug(m.signal)}`} caption={`Gain of the ${m.zero_phase ? 'forward–backward (squared) ' : ''}filter against frequency up to the Nyquist frequency (${m.fs / 2} Hz). Dashed lines: cut-offs.`}>
            <TraceChart series={[{ name: 'Gain', points: m.response }]} xLabel="Frequency (Hz)" yLabel="Gain" label={`Magnitude response of the ${m.filter_kind} filter`} yRange={[0, 1.05]} vlines={m.cutoffs.map((c) => ({ x: c, label: `${Number(c.toPrecision(4))} Hz` }))} />
          </Figure>
        </div>
      </div>
    </>
  );
}

function SpectrumView({ m, title, report, index }: { m: SpectrumResult; title: string; report: StatisticsReport; index: number }) {
  const pts: [number, number][] = m.psd.frequencies.map((f, i) => [f, m.psd.power[i]]);
  // Show the frequencies that hold the power: past the bands, or past 99.5% of the total.
  const xMax = (() => {
    const nyq = m.fs / 2;
    if (m.bands.length) return Math.min(nyq, 1.25 * Math.max(...m.bands.map((b) => b.high)));
    const total = m.psd.power.reduce((a, b) => a + b, 0);
    let cum = 0;
    for (const [f, p] of pts) {
      cum += p;
      if (cum >= 0.995 * total) return Math.min(nyq, Math.max(1.5 * f, 4 * m.peak_hz, 10 * m.resolution_hz));
    }
    return nyq;
  })();
  const head: [string, ReactNode][] = [
    ['Dominant frequency', `${hz(m.peak_hz)}${m.peak_hz > 0 ? ` (${(60 * m.peak_hz).toFixed(1)}/min)` : ''}`],
    ['Total power', sci(m.total_power)],
    ['Resolution', hz(m.resolution_hz)],
    [m.method === 'welch' ? 'Segments averaged' : 'Samples', m.method === 'welch' ? m.segments : m.n.toLocaleString()],
  ];
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`spectrum_${slug(m.signal)}`} />
      <div className="d-flex flex-wrap gap-1 mb-2">
        <button type="button" className="btn btn-sm btn-light border" onClick={() => download(`psd_${slug(m.signal)}.csv`, ['frequency_hz,psd', ...pts.map((p) => `${p[0]},${p[1]}`)].join('\n'), 'text/csv')}><i className="bi bi-filetype-csv me-1" aria-hidden="true" />PSD (CSV)</button>
      </div>
      {m.bands.length > 0 && (
        <div className="table-responsive mb-3" style={{ maxWidth: 620 }}>
          <table className="table table-sm small mb-0 stat-figure">
            <thead><tr><th scope="col">Band</th><th scope="col">Range</th><th scope="col">Power</th><th scope="col">Relative</th></tr></thead>
            <tbody>
              {m.bands.map((b) => <tr key={b.name}><td className="fw-semibold">{b.name}</td><td className="text-nowrap">{b.low}–{b.high} Hz</td><td>{sci(b.power)}</td><td>{(100 * b.relative).toFixed(1)}%</td></tr>)}
            </tbody>
          </table>
        </div>
      )}
      <Figure title={title} filename={`psd_${slug(title)}`} caption={`${m.method === 'welch' ? `Welch estimate (Hann window, ${m.segment} samples per segment, ${m.segments} segments)` : 'Periodogram (Hann window)'}; one-sided power spectral density on a logarithmic scale${xMax < m.fs / 2 ? `, shown to ${hz(xMax)} (Nyquist ${hz(m.fs / 2)}; the full spectrum is in the PSD CSV)` : ''}.${m.bands.length ? ' Shaded: frequency bands.' : ''}`}>
        <TraceChart series={[{ name: 'PSD', points: pts.filter((p) => p[0] > 0) }]} xLabel="Frequency (Hz)" yLabel="Power spectral density (units²/Hz)" label={`Power spectrum of ${m.signal}`} logY xMax={xMax} bands={m.bands.map((b) => ({ name: b.name, from: b.low, to: b.high }))} vlines={[{ x: m.peak_hz, label: hz(m.peak_hz) }]} />
      </Figure>
    </>
  );
}

function SpectrogramView({ m, title }: { m: SpectrogramResult; title: string }) {
  const csv = () => {
    const head = ['time_s', ...m.frequencies.map((f) => `${f}Hz`)].join(',');
    const rows = m.times.map((t, i) => [t, ...m.power_db[i]].join(','));
    download(`spectrogram_${slug(m.signal)}.csv`, [head, ...rows].join('\n'), 'text/csv');
  };
  return (
    <>
      <HeadlineGrid items={[['Windows', m.times.length], ['Frequencies', `${m.frequencies.length} (to ${hz(m.frequencies[m.frequencies.length - 1] ?? 0)})`], ['Window length', `${m.segment} samples (${(m.segment / m.fs).toFixed(2)} s)`]]} />
      <div className="d-flex flex-wrap gap-1 mb-2">
        <button type="button" className="btn btn-sm btn-light border" onClick={csv}><i className="bi bi-filetype-csv me-1" aria-hidden="true" />Power matrix (CSV, dB)</button>
      </div>
      <Figure title={title} filename={`spectrogram_${slug(title)}`} caption="Short-time Fourier power (Hann window) in decibels; darker is more power. The colour scale spans the top 60 dB.">
        <SpectrogramChart times={m.times} frequencies={m.frequencies} power={m.power_db} label={`Spectrogram of ${m.signal}`} />
      </Figure>
    </>
  );
}

function HrvTables({ h }: { h: Hrv }) {
  const f = h.frequency;
  return (
    <div className="row g-3 mb-3">
      <div className="col-md-6">
        <div className="table-responsive">
          <table className="table table-sm small mb-0 stat-figure">
            <thead><tr><th scope="col">Time domain</th><th scope="col">Value</th></tr></thead>
            <tbody>
              <tr><td>Mean NN</td><td>{h.mean_nn_ms.toFixed(1)} ms</td></tr>
              <tr><td>SDNN</td><td>{h.sdnn_ms.toFixed(1)} ms</td></tr>
              <tr><td>RMSSD</td><td>{h.rmssd_ms.toFixed(1)} ms</td></tr>
              <tr><td>SDSD</td><td>{h.sdsd_ms.toFixed(1)} ms</td></tr>
              <tr><td>NN50 / pNN50</td><td>{h.nn50} / {h.pnn50.toFixed(1)}%</td></tr>
              <tr><td>Mean heart rate (SD)</td><td>{h.mean_hr_bpm.toFixed(1)} ({h.sd_hr_bpm.toFixed(1)}) bpm</td></tr>
            </tbody>
          </table>
        </div>
      </div>
      <div className="col-md-6">
        {f ? (
          <div className="table-responsive">
            <table className="table table-sm small mb-0 stat-figure">
              <thead><tr><th scope="col">Frequency domain</th><th scope="col">Value</th></tr></thead>
              <tbody>
                <tr><td>VLF (0.0033–0.04 Hz)</td><td>{f.vlf_ms2.toFixed(1)} ms²</td></tr>
                <tr><td>LF (0.04–0.15 Hz)</td><td>{f.lf_ms2.toFixed(1)} ms² ({f.lf_nu.toFixed(1)} n.u.)</td></tr>
                <tr><td>HF (0.15–0.4 Hz)</td><td>{f.hf_ms2.toFixed(1)} ms² ({f.hf_nu.toFixed(1)} n.u.)</td></tr>
                <tr><td>LF/HF</td><td>{f.lf_hf.toFixed(2)}</td></tr>
                <tr><td>Total power</td><td>{f.total_ms2.toFixed(1)} ms²</td></tr>
                <tr><td>LF / HF peak</td><td>{f.lf_peak_hz.toFixed(3)} / {f.hf_peak_hz.toFixed(3)} Hz</td></tr>
              </tbody>
            </table>
          </div>
        ) : (
          <p className="small text-body-secondary mb-0">Frequency-domain measures need at least 60 s of usable beats (5 minutes is the Task Force standard for short-term HRV).</p>
        )}
      </div>
    </div>
  );
}

function HrvFigures({ h, name, segments = [] }: { h: Hrv; name: string; segments?: { start_s: number; end_s: number; mean_hr_bpm: number }[] }) {
  const f = h.frequency;
  return (
    <div className="d-grid gap-3">
      <Figure title={`Heart rate over time: ${name}`} filename={`tachogram_${slug(name)}`} caption={`Instantaneous heart rate from ${h.nn_intervals} normal-to-normal intervals${h.excluded ? ` (${h.excluded} excluded as artefacts)` : ''}.${segments.length > 1 ? ' Dark lines: mean rate within segments found by PELT.' : ''}`}>
        <TraceChart series={[{ name: 'Heart rate', points: h.tachogram.map(([t, rr]) => [t, 60000 / rr]) }]} xLabel="Time (s)" yLabel="Heart rate (bpm)" label={`Heart rate tachogram of ${name}`} segments={segments.map((g) => ({ x0: g.start_s, x1: g.end_s, y: g.mean_hr_bpm }))} digits={3} />
      </Figure>
      {f && (
        <div style={{ maxWidth: 620 }}>
          <Figure title={`HRV power spectrum: ${name}`} filename={`hrv_psd_${slug(name)}`} caption="Welch spectrum of the NN tachogram resampled at 4 Hz. Shaded: VLF, LF and HF bands.">
            <TraceChart series={[{ name: 'PSD', points: f.psd.frequencies.map((x, i) => [x, f.psd.power[i]] as [number, number]).filter((p) => p[0] > 0) }]} xLabel="Frequency (Hz)" yLabel="PSD (ms²/Hz)" label={`HRV spectrum of ${name}`} logY bands={[{ name: 'VLF', from: 0.0033, to: 0.04 }, { name: 'LF', from: 0.04, to: 0.15 }, { name: 'HF', from: 0.15, to: 0.4 }]} />
          </Figure>
        </div>
      )}
    </div>
  );
}

function EcgView({ m, title, report, index }: { m: EcgResult; title: string; report: StatisticsReport; index: number }) {
  const h = m.hrv;
  const head: [string, ReactNode][] = [
    ['R peaks', `${m.peaks.length} in ${(m.n / m.fs).toFixed(0)} s`],
    ['Mean heart rate', `${h.mean_hr_bpm.toFixed(1)} bpm`],
    ['SDNN · RMSSD', `${h.sdnn_ms.toFixed(1)} · ${h.rmssd_ms.toFixed(1)} ms`],
  ];
  if (h.frequency) head.push(['LF/HF', h.frequency.lf_hf.toFixed(2)]);
  if (m.rate_segments.length > 1) head.push(['Rate segments', m.rate_segments.map((g) => g.mean_hr_bpm.toFixed(0)).join(' → ') + ' bpm']);
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`ecg_${slug(m.signal)}`} />
      <div className="mb-3">
        <Figure title={`${m.signal} with detected R peaks`} filename={`ecg_${slug(title)}`} caption={`First 10 s of the recording at ${m.fs} Hz; circles mark detected R peaks. Automatic detection must be reviewed before clinical use.`}>
          <TraceChart series={[{ name: m.signal, points: m.preview }]} markers={m.preview_peaks} xLabel="Time (s)" yLabel={m.signal.slice(0, 40)} label={`ECG trace of ${m.signal} with R peaks`} />
        </Figure>
      </div>
      <HrvTables h={h} />
      {m.rate_segments.length > 1 && (
        <div className="table-responsive mb-3" style={{ maxWidth: 520 }}>
          <table className="table table-sm small mb-0 stat-figure">
            <thead><tr><th scope="col">Segment</th><th scope="col">From (s)</th><th scope="col">To (s)</th><th scope="col">Mean heart rate</th></tr></thead>
            <tbody>{m.rate_segments.map((g, i) => <tr key={i}><td>{i + 1}</td><td>{g.start_s.toFixed(1)}</td><td>{g.end_s.toFixed(1)}</td><td>{g.mean_hr_bpm.toFixed(1)} bpm</td></tr>)}</tbody>
          </table>
        </div>
      )}
      <HrvFigures h={h} name={m.signal} segments={m.rate_segments} />
    </>
  );
}

function HrvView({ h, title, report, index }: { h: Hrv; title: string; report: StatisticsReport; index: number }) {
  const head: [string, ReactNode][] = [
    ['NN intervals', `${h.nn_intervals}${h.excluded ? ` (${h.excluded} excluded)` : ''}`],
    ['Duration', `${h.duration_s.toFixed(0)} s`],
    ['SDNN · RMSSD', `${h.sdnn_ms.toFixed(1)} · ${h.rmssd_ms.toFixed(1)} ms`],
  ];
  if (h.frequency) head.push(['LF/HF', h.frequency.lf_hf.toFixed(2)]);
  const name = title.replace(/^Heart rate variability from /, '');
  return (
    <>
      <HeadlineGrid items={head} />
      <TableExports report={report} index={index} name={`hrv_${slug(name)}`} />
      <HrvTables h={h} />
      <HrvFigures h={h} name={name} />
    </>
  );
}

function AcfView({ m, title, report, index }: { m: AutocorrelationResult; title: string; report: StatisticsReport; index: number }) {
  const outside = m.acf.slice(1).filter((v, i) => Math.abs(v) > m.band[i + 1]).length;
  const lb = m.ljung_box;
  return (
    <>
      <HeadlineGrid items={[['Lag 1', m.acf[1]?.toFixed(3) ?? '—'], ['Lags outside the band', `${outside} of ${m.acf.length - 1}`], ['Ljung–Box Q', `${num(lb.statistic)} (df ${lb.df ?? '—'})`], ['p', <>{formatPValue(lb.p_value)}{lb.p_adjusted !== undefined && <span className="fw-normal text-body-secondary"> · adj. {formatPValue(lb.p_adjusted)}</span>}</>], ['n', m.n.toLocaleString()]]} />
      <TableExports report={report} index={index} name={`acf_${slug(m.signal)}`} />
      <div style={{ maxWidth: 640 }}>
        <Figure title={title} filename={`acf_${slug(title)}`} caption="Sample autocorrelation by lag. Shaded: Bartlett's 95% band under the hypothesis that the remaining autocorrelations are zero.">
          <AcfChart acf={m.acf} band={m.band} label={`Autocorrelation of ${m.signal}`} lagSeconds={m.fs ? 1 / m.fs : undefined} />
        </Figure>
      </div>
    </>
  );
}

function ChangePointView({ m, title, report, index }: { m: ChangePointResult; title: string; report: StatisticsReport; index: number }) {
  const pos = (i: number) => (m.fs ? i / m.fs : i);
  const unit = m.fs ? 's' : 'sample';
  return (
    <>
      <HeadlineGrid items={[['Change points', m.change_points.length], ['Segments', m.segments.length], ['Penalty', sci(m.penalty)], ['Cost', m.cost === 'mean' ? 'Mean' : 'Mean and variance']]} />
      <TableExports report={report} index={index} name={`change_points_${slug(m.signal)}`} />
      <div className="table-responsive mb-3" style={{ maxWidth: 640 }}>
        <table className="table table-sm small mb-0 stat-figure">
          <thead><tr><th scope="col">Segment</th><th scope="col">From ({unit})</th><th scope="col">To ({unit})</th><th scope="col">n</th><th scope="col">Mean</th><th scope="col">SD</th></tr></thead>
          <tbody>{m.segments.map((g, i) => <tr key={i}><td>{i + 1}</td><td>{Number(pos(g.start).toPrecision(6))}</td><td>{Number(pos(g.end).toPrecision(6))}</td><td>{g.end - g.start}</td><td>{sci(g.mean)}</td><td>{sci(g.sd)}</td></tr>)}</tbody>
        </table>
      </div>
      <Figure title={title} filename={`change_points_${slug(title)}`} caption="Dark lines: segment means; dashed lines: change points (PELT, exact for the penalised cost).">
        <TraceChart series={[{ name: m.signal, points: m.preview, tone: 'muted' }]} xLabel={m.fs ? 'Time (s)' : 'Sample'} yLabel={m.signal.slice(0, 40)} label={`Change points in ${m.signal}`} segments={m.segments.map((g) => ({ x0: pos(g.start), x1: pos(g.end), y: g.mean }))} vlines={m.change_points.map((c) => ({ x: pos(c) }))} />
      </Figure>
    </>
  );
}

function ResultCard({ r, report, index }: { r: AnalysisResult; report: StatisticsReport; index: number }) {
  const o = r.output;
  return (
    <section className="card" aria-labelledby={`res-${index}`}>
      <div className="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center">
        <h2 className="h6 mb-0" id={`res-${index}`}><i className={`bi ${typeInfo(r.spec.type).icon} me-2 text-primary`} aria-hidden="true" />{r.title}</h2>
        <span className="badge text-bg-light border">{typeInfo(r.spec.type).label}</span>
      </div>
      <div className="card-body">
        {r.warnings && r.warnings.length > 0 && (
          <div className="alert alert-warning small py-2">
            <ul className="mb-0 ps-3">{r.warnings.map((w) => <li key={w}>{w}</li>)}</ul>
          </div>
        )}
        {o.kind === 'table_one' && <TableOneView t={o} report={report} index={index} />}
        {o.kind === 'test' && <TestView r={r as AnalysisResult & { output: { kind: 'test' } }} />}
        {o.kind === 'correlation' && <CorrelationView r={r as AnalysisResult & { output: { kind: 'correlation' } }} />}
        {o.kind === 'tests' && <TestsView r={r as AnalysisResult & { output: { kind: 'tests' } }} />}
        {o.kind === 'regression' && <RegressionView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'survival' && <SurvivalView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'cox' && <CoxView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'diagnostic' && <DiagnosticView m={o} report={report} index={index} />}
        {o.kind === 'roc' && <RocView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'kappa' && <KappaView m={o} report={report} index={index} />}
        {o.kind === 'bland_altman' && <BlandAltmanView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'icc' && <IccView m={o} report={report} index={index} />}
        {o.kind === 'filter' && <FilterView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'spectrum' && <SpectrumView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'spectrogram' && <SpectrogramView m={o} title={r.title} />}
        {o.kind === 'ecg' && <EcgView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'hrv' && <HrvView h={o} title={r.title} report={report} index={index} />}
        {o.kind === 'autocorrelation' && <AcfView m={o} title={r.title} report={report} index={index} />}
        {o.kind === 'change_points' && <ChangePointView m={o} title={r.title} report={report} index={index} />}
      </div>
    </section>
  );
}

// ---------------------------------------------------------------- page

export default function Statistics() {
  const { dataset, inspection, statsConfig, setStatsConfig, statsReport, statsReportPlan, runStatistics, busy, error, engineState, loadSurvivalSample, loadDiagnosticSample, loadSignalSample } = useStore();
  const [view, setView] = useState<'results' | 'trace'>('results');
  const suggested = useRef<StatisticsConfig['cleaning']>(undefined);
  if (statsConfig?.cleaning && !suggested.current) suggested.current = statsConfig.cleaning;
  const planFs = (statsConfig?.analyses.find((a) => 'fs' in a && typeof a.fs === 'number' && a.fs > 0) as { fs?: number } | undefined)?.fs ?? 250;
  const c = useColumns(inspection?.profile.column_profiles ?? [], planFs);
  if (!dataset || !inspection || !statsConfig) {
    return (
      <>
        <PageHeader icon="bi-calculator" title="Statistical Studio" />
        <EmptyState icon="bi-calculator" title="Load a cohort to analyse" to="/app/data" cta="Open Data Studio">
          Build Table 1, compare groups, test associations and correlations, and export publication-ready tables and figures. Every
          number is computed by the Rust engine and checked against SciPy, statsmodels and lifelines.
        </EmptyState>
        <p className="text-center small">
          Or start from the <button type="button" className="btn btn-link btn-sm p-0 align-baseline" disabled={engineState !== 'ready'} onClick={loadSurvivalSample}>synthetic follow-up cohort</button> for survival analysis, or the{' '}
          <button type="button" className="btn btn-link btn-sm p-0 align-baseline" disabled={engineState !== 'ready'} onClick={loadDiagnosticSample}>synthetic diagnostic study</button> for accuracy and agreement, or the{' '}
          <button type="button" className="btn btn-link btn-sm p-0 align-baseline" disabled={engineState !== 'ready'} onClick={loadSignalSample}>synthetic ECG recording</button> for signal processing.
        </p>
      </>
    );
  }
  const target = inspection.suggested_config.target ?? null;
  const notComputed = statsReport ? statsReport.trace.steps.flatMap((s) => s.warnings.filter((w) => w.startsWith('Not computed')).map((w) => `${s.title}: ${w.replace('Not computed: ', '')}`)) : [];
  const nTests = statsReport ? statsReport.results.reduce((a, r) => a + (r.output.kind === 'test' ? 1 : r.output.kind === 'correlation' ? r.output.pairs.length : r.output.kind === 'tests' ? r.output.tests.length : r.output.kind === 'survival' && r.output.test ? 1 : r.output.kind === 'roc' ? r.output.comparisons.length : 0), 0) : 0;
  const nModels = statsReport ? statsReport.results.filter((r) => r.output.kind === 'regression' || r.output.kind === 'cox').length : 0;
  const adjLabel = statsReport?.config.adjustment === 'none' ? 'no adjustment' : `${ADJUSTMENTS.find((x) => x[0] === statsReport?.config.adjustment)?.[1].split(' (')[0]} adjustment`;
  const stale = statsReport && statsReportPlan !== JSON.stringify(statsConfig);
  return (
    <>
      <PageHeader
        icon="bi-calculator"
        title="Statistical Studio"
        subtitle={<>Tests, regression, survival, diagnostic accuracy, agreement and signal processing on <span className="fw-semibold">{dataset.name}</span>, computed in Rust</>}
        actions={
          <>
            <button type="button" className="btn btn-primary" onClick={() => { void runStatistics(); setView('results'); }} disabled={busy || engineState !== 'ready' || statsConfig.analyses.length === 0}>
              {busy ? <span className="spinner-border spinner-border-sm me-2" aria-hidden="true" /> : <i className="bi bi-play-fill me-1" aria-hidden="true" />}Run analyses
            </button>
            <button type="button" className="btn btn-outline-secondary" onClick={() => download('statistics_plan.json', JSON.stringify(statsConfig, null, 2))} title="Run the same plan with: rustclinica stats data.csv statistics_plan.json">
              <i className="bi bi-filetype-json me-1" aria-hidden="true" />Plan
            </button>
          </>
        }
      />
      {error && <div className="alert alert-danger small">{error}</div>}
      <div className="row g-3">
        <div className="col-xl-4">
          <PlanBuilder cfg={statsConfig} setCfg={setStatsConfig} c={c} target={target} suggestedCleaning={suggested.current} />
          <p className="small text-body-secondary mt-2">
            The downloaded plan runs unchanged from the command line (<code>rustclinica stats data.csv statistics_plan.json</code>), the REST API
            (<code>POST /api/v1/statistics</code>) and Rust.
          </p>
        </div>
        <div className="col-xl-8 min-w-0">
          {!statsReport ? (
            <EmptyState icon="bi-play-circle" title="Run the plan to see results">
              The suggested plan starts with Table 1 by the likely outcome. Add analyses on the left, choose an adjustment for multiple
              comparisons, then run.
            </EmptyState>
          ) : (
            <>
              {stale && <div className="alert alert-info small py-2"><i className="bi bi-info-circle me-1" aria-hidden="true" />The plan has changed since these results were computed. Run again to update them.</div>}
              <div className="row g-3 mb-3">
                <div className="col-6 col-lg-3"><Stat label="Rows analysed" value={statsReport.rows_analysed.toLocaleString()} hint={statsReport.config.cleaning ? 'after cleaning' : 'no cleaning'} icon="bi-people" /></div>
                <div className="col-6 col-lg-3"><Stat label="Analyses" value={statsReport.results.length} hint={notComputed.length ? `${notComputed.length} not computed` : 'all computed'} icon="bi-list-check" /></div>
                <div className="col-6 col-lg-3"><Stat label={nModels ? 'Tests · models' : 'Tests'} value={nModels ? `${nTests} · ${nModels}` : nTests} hint={adjLabel} icon="bi-sliders" /></div>
                <div className="col-6 col-lg-3"><Stat label="Report" value={<code className="fs-6">{shortHash(statsReport.report_id)}</code>} hint={<>results {shortHash(statsReport.results_sha256)}</>} icon="bi-fingerprint" /></div>
              </div>
              <div className="d-flex flex-wrap gap-2 justify-content-between align-items-center mb-3">
                <div className="btn-group" role="group" aria-label="Show">
                  <button type="button" className={`btn btn-sm ${view === 'results' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setView('results')} aria-pressed={view === 'results'}><i className="bi bi-clipboard-data me-1" aria-hidden="true" />Results</button>
                  <button type="button" className={`btn btn-sm ${view === 'trace' ? 'btn-primary' : 'btn-outline-primary'}`} onClick={() => setView('trace')} aria-pressed={view === 'trace'}><i className="bi bi-eye me-1" aria-hidden="true" />GlassBox trace</button>
                </div>
                <div className="d-flex flex-wrap gap-2">
                  <button type="button" className="btn btn-sm btn-outline-secondary" onClick={() => download(`statistics_${shortHash(statsReport.report_id)}.md`, engine.statisticsMarkdown(statsReport), 'text/markdown')}><i className="bi bi-markdown me-1" aria-hidden="true" />Report (Markdown)</button>
                  <button type="button" className="btn btn-sm btn-outline-secondary" onClick={() => download(`statistics_${shortHash(statsReport.report_id)}.json`, engine.reportJson(statsReport))}><i className="bi bi-filetype-json me-1" aria-hidden="true" />Report (JSON)</button>
                </div>
              </div>
              {notComputed.length > 0 && (
                <div className="alert alert-warning small">
                  <strong>Not computed</strong>
                  <ul className="mb-0 ps-3">{notComputed.map((w) => <li key={w}>{w}</li>)}</ul>
                </div>
              )}
              {view === 'results' ? (
                <div className="d-grid gap-3">
                  {statsReport.results.map((r, i) => <ResultCard key={`${statsReport.report_id}-${i}`} r={r} report={statsReport} index={i} />)}
                </div>
              ) : (
                <>
                  <p className="small text-body-secondary">Every analysis is one step, with its parameters and the Rust source that computed it. Also in <Link to="/app/glassbox">GlassBox</Link>.</p>
                  <TraceView key={statsReport.report_id} steps={statsReport.trace.steps} />
                </>
              )}
            </>
          )}
        </div>
      </div>
    </>
  );
}
