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
const routes = ['', 'app', 'app/data', 'app/quality', 'app/experiment', 'app/results', 'app/explain', 'app/fairness', 'app/validation', 'app/glassbox', 'app/experiments', 'app/roadmap'];

const browser = await chromium.launch({ executablePath, args: ['--no-sandbox'] });
let failures = 0;
if (shots) fs.mkdirSync(shots, { recursive: true });

for (const width of widths) {
  const page = await browser.newPage({ viewport: { width, height: 900 } });
  const errors = [];
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${base}#/app/data`);
  await page.locator('.badge.text-bg-success', { hasText: 'ready' }).waitFor({ timeout: 20000 });
  await page.getByRole('button', { name: /Synthetic sample/ }).click();
  await page.getByText('Columns', { exact: true }).first().waitFor();
  await page.goto(`${base}#/app/experiment`);
  await page.getByRole('button', { name: /Run experiment/ }).click();
  await page.waitForURL(/#\/app\/results/, { timeout: 30000 });
  await page.goto(`${base}#/app/validation`);
  await page.getByRole('button', { name: /Synthetic second hospital/ }).click();
  await page.getByText('Validation AUROC').waitFor({ timeout: 30000 });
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
  if (width === 1280) {
    // Records from the synthetic sample are kept in IndexedDB and reopen after a reload.
    await page.goto(`${base}#/app/experiments`);
    await page.reload();
    await page.locator('.badge.text-bg-success', { hasText: 'ready' }).waitFor({ timeout: 20000 });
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
  if (errors.length) {
    failures++;
    console.log(`FAIL ${width}px console errors:\n  ${errors.join('\n  ')}`);
  }
  await page.close();
}
await browser.close();
console.log(failures ? `\n${failures} layout check(s) failed` : '\nAll layout checks passed');
process.exit(failures ? 1 : 0);
