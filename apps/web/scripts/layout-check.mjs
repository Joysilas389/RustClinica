// Responsive layout check: drives the built site through the full workflow in a
// headless Chromium at several viewport widths, failing on horizontal overflow,
// console errors or engine errors. Usage:
//   npm run build && npx vite preview --port 4173 &  node scripts/layout-check.mjs [baseUrl] [screenshotDir]
// Set CHROME_PATH to a Chrome/Chromium binary if Playwright's bundled browser is not installed.
import { chromium } from 'playwright-core';
import fs from 'node:fs';

const base = process.argv[2] ?? 'http://localhost:4173/';
const shots = process.argv[3];
const executablePath = process.env.CHROME_PATH || undefined;
const widths = [360, 390, 768, 1024, 1280, 1920];
const routes = ['', 'app', 'app/data', 'app/quality', 'app/experiment', 'app/automl', 'app/results', 'app/explain', 'app/fairness', 'app/validation', 'app/workflow', 'app/sentinel', 'app/statistics', 'app/power', 'app/early-warning', 'app/waveforms', 'app/landmarks', 'app/timeline', 'app/imaging', 'app/glassbox', 'app/experiments', 'app/roadmap'];

const browser = await chromium.launch({ executablePath, args: ['--no-sandbox'] });
let failures = 0;
if (shots) fs.mkdirSync(shots, { recursive: true });

for (const width of widths) {
  const page = await browser.newPage({ viewport: { width, height: 900 } });
  const errors = [];
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${base}#/app/data`);
  await page.locator('.engine-badge.ready').waitFor({ timeout: 20000 });
  await page.getByRole('button', { name: /Synthetic sample/ }).click();
  await page.getByText('Columns', { exact: true }).first().waitFor();
  await page.goto(`${base}#/app/experiment`);
  await page.getByRole('button', { name: /Run experiment/ }).click();
  await page.waitForURL(/#\/app\/results/, { timeout: 30000 });
  await page.goto(`${base}#/app/validation`);
  await page.getByRole('button', { name: /Synthetic second hospital/ }).click();
  await page.getByText('Validation AUROC').waitFor({ timeout: 30000 });
  // Statistical Studio: the suggested Table 1 plus one analysis of each output kind.
  await page.goto(`${base}#/app/statistics`);
  for (const t of ['compare_groups', 'association', 'correlation', 'normality', 'regression']) {
    await page.locator('#st-add').selectOption(t);
    await page.getByRole('button', { name: /Add to plan/ }).click();
  }
  await page.locator('#st-adj').selectOption('holm');
  await page.getByRole('button', { name: /Run analyses/ }).click();
  await page.getByText('Covariate balance').first().waitFor({ timeout: 30000 });
  await page.getByText('Calibration by risk decile').first().waitFor({ timeout: 30000 });
  for (const r of routes) {
    await page.goto(`${base}#/${r}`);
    await page.waitForTimeout(r === '' ? 700 : 250);
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px /${r.padEnd(16)} scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-${r.replace(/\//g, '_') || 'landing'}.png`, fullPage: r === '' });
  }
  // Clinical AutoML: run quick search on the synthetic clinical dataset and check leaderboard layout.
  await page.goto(`${base}#/app/automl`);
  await page.waitForTimeout(200);
  if ((await page.getByRole('button', { name: /Load synthetic clinical dataset/ }).count()) > 0) {
    await page.getByRole('button', { name: /Load synthetic clinical dataset/ }).click();
  }
  await page.getByRole('button', { name: /Run AutoML search/ }).first().click();
  await page.getByText('Advisory Governance Notice').first().waitFor({ timeout: 60000 });
  await page.getByText(/Candidate leaderboard/).first().waitFor({ timeout: 60000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px automl search      scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-automl.png`, fullPage: true });
  }
  // Visual Workflow Studio: run the default clinical prediction DAG and inspect stage execution summary.
  await page.goto(`${base}#/app/workflow`);
  await page.waitForTimeout(200);
  if ((await page.getByRole('button', { name: /Run workflow/ }).count()) === 0) {
    await page.getByRole('button', { name: /Load clinical sample/ }).first().click();
  }
  await page.getByRole('button', { name: /Run workflow/ }).first().click();
  await page.getByText(/stages executed/).first().waitFor({ timeout: 60000 });
  await page.locator('svg.viz').first().waitFor({ timeout: 10000 });
  await page.getByRole('tab', { name: /Stage summary/ }).click();
  await page.getByText(/Stage execution summary/).first().waitFor({ timeout: 10000 });
  await page.getByRole('tab', { name: /DAG & execution/ }).click();
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px workflow studio    scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-workflow.png`, fullPage: true });
  }
  // Sentinel & Registry: run Sentinel demo (Dev vs External cohort), verify drift chart, governance notice & overflow.
  await page.goto(`${base}#/app/sentinel`);
  await page.waitForTimeout(200);
  await page.getByRole('button', { name: /Run Sentinel demo/ }).first().click();
  await page.getByText('Advisory Governance Notice').first().waitFor({ timeout: 60000 });
  await page.locator('svg.viz').first().waitFor({ timeout: 10000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px sentinel monitor   scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-sentinel.png`, fullPage: true });
  }
  if (width === 1280) {
    // Publication export: a vector SVG and a 300 dpi PNG that records its resolution.
    await page.goto(`${base}#/app/statistics`);
    await page.getByText('Covariate balance').first().waitFor({ timeout: 10000 });
    const fig = page.locator('figure.figure-panel').first();
    await fig.locator('summary').click();
    const [svgDl] = await Promise.all([page.waitForEvent('download'), fig.getByRole('button', { name: /SVG/ }).click()]);
    const svgText = fs.readFileSync(await svgDl.path(), 'utf8');
    const svgOk = svgText.includes('<svg') && svgText.includes('width="89mm"') && !svgText.includes('foreignObject') && !svgText.includes('var(--');
    console.log(`${svgOk ? 'ok  ' : 'FAIL'} ${width}px figure exports as standalone SVG`);
    if (!svgOk) failures++;
    const [pngDl] = await Promise.all([page.waitForEvent('download'), fig.getByRole('button', { name: /300 dpi/ }).click()]);
    const png = fs.readFileSync(await pngDl.path());
    const w = png.readUInt32BE(16);
    const phys = png.indexOf(Buffer.from('pHYs'));
    const ppm = phys > 0 ? png.readUInt32BE(phys + 4) : 0;
    const pngOk = png.subarray(1, 4).toString() === 'PNG' && w === Math.round((89 / 25.4) * 300) && ppm === Math.round(300 / 0.0254);
    console.log(`${pngOk ? 'ok  ' : 'FAIL'} ${width}px figure exports as PNG, ${w} px wide, ${(ppm * 0.0254).toFixed(0)} dpi`);
    if (!pngOk) failures++;
    // Records from the synthetic sample are kept in IndexedDB and reopen after a reload.
    await page.goto(`${base}#/app/experiments`);
    await page.reload();
    await page.locator('.engine-badge.ready').waitFor({ timeout: 20000 });
    const restored = await page.getByText('Current experiment').waitFor({ timeout: 10000 }).then(() => true, () => false);
    console.log(`${restored ? 'ok  ' : 'FAIL'} ${width}px latest experiment reopens after reload`);
    if (!restored) failures++;
  }
  if (width < 992) {
    await page.goto(`${base}#/app`);
    await page.getByRole('button', { name: 'Open navigation' }).click();
    await page.getByRole('dialog').getByRole('link', { name: 'GlassBox' }).click();
    await page.waitForURL(/glassbox/);
    const open = await page.locator('.offcanvas.show').count();
    console.log(`${open ? 'FAIL' : 'ok  '} ${width}px offcanvas navigation closes after selection`);
    if (open) failures++;
  }
  // Survival analysis on the synthetic follow-up cohort: Kaplan–Meier by group and a Cox model.
  await page.goto(`${base}#/app/statistics`);
  await page.waitForTimeout(300);
  if ((await page.locator('#st-add').count()) === 0) {
    // After a reload no cohort is loaded: start from the empty state's link.
    await page.getByRole('button', { name: /synthetic follow-up cohort/ }).click();
  } else {
    await page.locator('#st-add').selectOption('kaplan_meier');
    await page.getByRole('button', { name: /Load the synthetic follow-up cohort/ }).click();
  }
  await page.getByText('Survival (time_days) overall').first().waitFor({ timeout: 20000 });
  await page.locator('#st-add').selectOption('kaplan_meier');
  await page.locator('#new-g').selectOption('follow_up');
  await page.locator('#new-at').fill('365, 730');
  await page.locator('#new-at').blur();
  await page.getByRole('button', { name: /Add to plan/ }).click();
  await page.locator('#st-add').selectOption('cox');
  await page.getByRole('button', { name: /Add to plan/ }).click();
  await page.getByRole('button', { name: /Run analyses/ }).click();
  await page.getByText('Number at risk').first().waitFor({ timeout: 30000 });
  await page.getByText('Scaled Schoenfeld residuals').first().waitFor({ timeout: 30000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px survival analyses  scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-survival.png`, fullPage: true });
  }
  // Diagnostic accuracy and agreement on the synthetic diagnostic study.
  await page.goto(`${base}#/app/statistics`);
  await page.locator('#st-add').selectOption('roc');
  await page.getByRole('button', { name: /Load the synthetic diagnostic study/ }).click();
  await page.getByText(/synthetic_diagnostic_study/).last().waitFor({ state: 'attached', timeout: 20000 });
  for (const t of ['diagnostic', 'roc', 'kappa', 'bland_altman', 'icc']) {
    await page.locator('#st-add').selectOption(t);
    if (t === 'roc') await page.getByRole('button', { name: 'crp', exact: true }).click();
    if (t === 'kappa') await page.locator('#new-w').selectOption('quadratic');
    await page.getByRole('button', { name: /Add to plan/ }).click();
  }
  await page.getByRole('button', { name: /Run analyses/ }).click();
  await page.getByText('DeLong comparisons').first().waitFor({ timeout: 30000 });
  await page.getByText('Intraclass correlation coefficients').first().waitFor({ timeout: 30000 });
  {
    const notComputed = await page.getByText('Not computed', { exact: true }).count();
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0 && notComputed === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px diagnostic analyses scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}${notComputed ? ' NOT COMPUTED' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-diagnostic.png`, fullPage: true });
  }
  // Statistical signal processing on the synthetic ECG recording (the suggested plan holds the
  // ECG analysis and a spectrum of the respiration trace).
  await page.goto(`${base}#/app/statistics`);
  await page.locator('#st-add').selectOption('filter');
  await page.getByRole('button', { name: /Load the synthetic ECG recording/ }).click();
  await page.getByText(/synthetic_ecg_recording/).last().waitFor({ state: 'attached', timeout: 20000 });
  for (const t of ['filter', 'spectrogram', 'autocorrelation']) {
    await page.locator('#st-add').selectOption(t);
    if (t === 'autocorrelation') await page.locator('#new-s').selectOption('respiration');
    await page.getByRole('button', { name: /Add to plan/ }).click();
  }
  await page.getByRole('button', { name: /Run analyses/ }).click();
  await page.getByText(/with detected R peaks/).first().waitFor({ timeout: 60000 });
  await page.getByText('Magnitude response').first().waitFor({ timeout: 30000 });
  {
    const notComputed = await page.getByText('Not computed', { exact: true }).count();
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0 && notComputed === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px signal analyses    scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}${notComputed ? ' NOT COMPUTED' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-signal.png`, fullPage: true });
  }
  // Early warning: NEWS2 and qSOFA trajectories on the synthetic ward chart.
  await page.goto(`${base}#/app/early-warning`);
  await page.getByRole('button', { name: 'synthetic ward chart', exact: true }).click();
  await page.getByText('Patients by highest risk band').first().waitFor({ timeout: 30000 });
  await page.getByRole('button', { name: 'W006', exact: true }).click();
  await page.locator('#ews-patient-title').filter({ hasText: 'W006' }).waitFor({ timeout: 10000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px early warning      scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-early-warning.png`, fullPage: true });
  }
  // Signal quality and waveform features on the synthetic monitor recordings.
  await page.goto(`${base}#/app/waveforms`);
  await page.getByRole('button', { name: 'synthetic monitor recordings', exact: true }).click();
  await page.getByText('Quality of every window').first().waitFor({ timeout: 60000 });
  await page.getByText(/Features over time/).first().waitFor({ timeout: 10000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px signal quality     scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-waveforms.png`, fullPage: true });
  }
  // Proteomics: QC, volcano and the three-model comparison on the synthetic cohort.
  await page.goto(`${base}#/app/omics`);
  await page.getByText('Combined AUROC').first().waitFor({ timeout: 120000 });
  await page.getByText('Principal components of every sample').first().waitFor({ timeout: 120000 });
  for (const [tab, marker, name] of [['Associations', 'Top proteins', 'omics volcano    '], ['Risk scores', 'Differences in AUROC', 'omics risk scores'], ['Quality control', 'Excluded samples', 'omics QC         ']]) {
    await page.getByRole('button', { name: tab, exact: true }).click();
    await page.getByText(marker).first().waitFor({ timeout: 10000 });
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px ${name}  scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-${name.trim().replace(/ /g, '-')}.png`, fullPage: true });
  }
  // Landmark dataset and mixed model on the synthetic inpatient courses, then the landmark
  // dataset through the model pipeline with patient-grouped splitting.
  await page.goto(`${base}#/app/landmarks`);
  await page.getByRole('button', { name: 'synthetic inpatient courses', exact: true }).first().click();
  await page.getByText('Outcome of the patients at risk').first().waitFor({ timeout: 60000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const audit = await page.getByText('Passed', { exact: true }).count();
    const ok = sw <= cw && engineError === 0 && audit > 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px landmark dataset   scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}${audit ? '' : ' AUDIT NOT PASSED'}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-landmarks.png`, fullPage: true });
  }
  await page.getByRole('tab', { name: /Mixed model/ }).click();
  await page.getByText(/Fixed effects on/).first().waitFor({ timeout: 60000 });
  await page.getByText('Observed and fitted courses').first().waitFor({ timeout: 10000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px mixed model        scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-mixed.png`, fullPage: true });
  }
  await page.getByRole('tab', { name: /Landmark dataset/ }).click();
  await page.getByRole('button', { name: /Model this dataset/ }).click();
  await page.locator('#grp').waitFor({ timeout: 30000 });
  {
    const grouped = await page.locator('#grp').inputValue();
    const engineError = await page.locator('.alert-danger').count();
    const ok = grouped === 'patient_id' && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px landmark → model  group column=${grouped || 'none'}${engineError ? ' ENGINE ERROR' : ''}`);
  }
  // Patient Timeline: inpatient course sample (labs, vitals, events, landmarks) and ward sample (NEWS2 strip).
  await page.goto(`${base}#/app/timeline`);
  await page.getByRole('button', { name: /Load inpatient/ }).first().click();
  await page.getByText('Selected patient', { exact: true }).waitFor({ timeout: 30000 });
  await page.locator('svg.viz').first().waitFor({ timeout: 30000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px timeline inpatient scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-timeline-inpatient.png`, fullPage: true });
  }
  await page.getByRole('button', { name: /Load ward/ }).first().click();
  await page.getByText('Peak NEWS2', { exact: true }).waitFor({ timeout: 30000 });
  await page.locator('svg.viz text', { hasText: 'NEWS2' }).first().waitFor({ timeout: 10000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px timeline ward      scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-timeline-ward.png`, fullPage: true });
  }
  // Clinical Imaging: load synthetic imaging cohort (24 phantoms), inspect viewer/QC and check overflow.
  await page.goto(`${base}#/app/imaging`);
  await page.waitForTimeout(200);
  await page.getByRole('button', { name: /Load synthetic imaging cohort/ }).first().click();
  await page.getByText('Cohort QC pass rate', { exact: true }).waitFor({ timeout: 30000 });
  await page.getByText('Quality control metrics', { exact: true }).waitFor({ timeout: 10000 });
  await page.locator('svg.viz').first().waitFor({ timeout: 10000 });
  {
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px clinical imaging   scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-imaging.png`, fullPage: true });
  }
  // Sample size and power: every design, each solve mode, and the example protocol plan.
  await page.goto(`${base}#/app/power`);
  await page.getByTestId('power-statement').waitFor({ timeout: 20000 });
  {
    const designs = await page.locator('#pw-design option').evaluateAll((os) => os.map((o) => o.value));
    let bad = [];
    for (const d of designs) {
      await page.locator('#pw-design').selectOption(d);
      for (const mode of d === 'diagnostic_precision' ? ['Sample size'] : ['Sample size', 'Power', 'Detectable effect']) {
        await page.getByRole('button', { name: mode, exact: true }).click();
        await page.getByTestId('power-statement').waitFor({ timeout: 5000 }).catch(() => bad.push(`${d}/${mode}`));
        if (await page.getByText('Not computed.').count()) bad.push(`${d}/${mode}`);
      }
    }
    await page.locator('#pw-design').selectOption('survival');
    await page.getByRole('button', { name: 'Sample size', exact: true }).click();
    await page.getByRole('button', { name: /Load an example plan/ }).click();
    await page.getByText(/GlassBox: each calculation/).waitFor({ timeout: 10000 });
    const notComputed = await page.getByText('Not computed', { exact: true }).count();
    const { sw, cw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
    const engineError = await page.locator('.alert-danger').count();
    const ok = sw <= cw && engineError === 0 && notComputed === 0 && bad.length === 0;
    if (!ok) failures++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${String(width).padStart(4)}px power planner      scrollWidth=${sw} clientWidth=${cw}${engineError ? ' ENGINE ERROR' : ''}${bad.length ? ' FAILED: ' + bad.join(', ') : ''}`);
    if (shots && (width === 390 || width === 1280)) await page.screenshot({ path: `${shots}/${width}-power.png`, fullPage: true });
  }
  if (errors.length) {
    failures++;
    console.log(`FAIL ${width}px console errors:\n  ${errors.join('\n  ')}`);
  }
  await page.close();
}
await browser.close();
console.log(failures ? `\n${failures} layout check(s) failed` : '\nAll layout checks passed');
process.exit(failures ? 1 : 0);
