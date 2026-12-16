// Workspace navigation, shared by the shell (sidebar, breadcrumbs) and page headers.
export interface NavItem {
  to: string;
  icon: string;
  label: string;
  end?: boolean;
  /** One-line description shown in the command palette and on the dashboard. */
  hint: string;
}

export const NAV: { group: string; items: NavItem[] }[] = [
  { group: 'Overview', items: [{ to: '/app', icon: 'bi-grid-1x2', label: 'Mission Control', end: true, hint: 'Pipeline status, key metrics and next steps' }] },
  {
    group: 'Workflow',
    items: [
      { to: '/app/data', icon: 'bi-database', label: 'Data Studio', hint: 'Import, profile and explore a cohort' },
      { to: '/app/quality', icon: 'bi-shield-check', label: 'Data Quality', hint: 'Plausibility, duplicates, missingness, outliers' },
      { to: '/app/statistics', icon: 'bi-calculator', label: 'Statistical Studio', hint: 'Table 1, hypothesis tests, correlations, publication export' },
      { to: '/app/power', icon: 'bi-bullseye', label: 'Sample Size & Power', hint: 'Sample size, power and detectable effect for a protocol' },
      { to: '/app/experiment', icon: 'bi-sliders', label: 'Experiment Design', hint: 'Outcome, features, cleaning, split, model' },
      { to: '/app/automl', icon: 'bi-stars', label: 'Clinical AutoML', hint: 'Governed model search' },
      { to: '/app/results', icon: 'bi-graph-up', label: 'Model Evaluation', hint: 'Discrimination, calibration, comparison' },
      { to: '/app/explain', icon: 'bi-lightbulb', label: 'Explainability', hint: 'Importance and per-patient explanations' },
      { to: '/app/fairness', icon: 'bi-people', label: 'Subgroup Fairness', hint: 'Performance by patient group' },
      { to: '/app/validation', icon: 'bi-hospital', label: 'External Validation', hint: 'The frozen model on a new cohort' },
      { to: '/app/workflow', icon: 'bi-diagram-3', label: 'Workflow Studio', hint: 'Visual clinical DAG' },
      { to: '/app/sentinel', icon: 'bi-shield-check', label: 'Sentinel & Registry', hint: 'Drift, bias & governance' },
    ],
  },
  {
    group: 'Longitudinal',
    items: [
      { to: '/app/early-warning', icon: 'bi-activity', label: 'Early Warning', hint: 'NEWS2, qSOFA, patient trajectories and a monitoring audit' },
      { to: '/app/waveforms', icon: 'bi-soundwave', label: 'Signal Quality', hint: 'Window-by-window signal quality and waveform features for models' },
      { to: '/app/landmarks', icon: 'bi-signpost-2', label: 'Landmarks & Mixed Models', hint: 'Leakage-safe landmark datasets and mixed models of repeated measures' },
      { to: '/app/timeline', icon: 'bi-person-lines-fill', label: 'Patient Timeline', hint: 'Single-patient course' },
      { to: '/app/imaging', icon: 'bi-image', label: 'Clinical Imaging', hint: 'QC & radiomics' },
    ],
  },
  {
    group: 'Omics',
    items: [{ to: '/app/omics', icon: 'bi-diagram-2', label: 'Proteomics & Omics', hint: 'Olink/SomaScan QC, protein associations and risk scores with nested CV' }],
  },
  {
    group: 'Transparency',
    items: [
      { to: '/app/glassbox', icon: 'bi-eye', label: 'GlassBox', hint: 'Every step, its parameters and the Rust that ran' },
      { to: '/app/experiments', icon: 'bi-journal-check', label: 'Experiments', hint: 'History, integrity checks, reproduction' },
    ],
  },
  { group: 'Project', items: [{ to: '/app/roadmap', icon: 'bi-signpost-split', label: 'Roadmap', hint: 'What exists and what comes next' }] },
];

export function findNav(pathname: string): { group: string; item: NavItem } | null {
  const p = pathname.replace(/\/$/, '') || '/app';
  for (const g of NAV) for (const item of g.items) if (item.to === p) return { group: g.group, item };
  return null;
}
