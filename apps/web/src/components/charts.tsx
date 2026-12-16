import { useState, type ReactNode } from 'react';
import { fmt } from '../lib/format';
import type { CandidateResult, ClinicalImage, DriftLevel, EventKind, FeatureDrift, HistogramBin, ImageAnalysis, LandmarkStatus, NodeKind, NodeStatus, Risk, TimelineResult, TimelineTrack, WorkflowResult, WorkflowSpec } from '../lib/types';

// Hand-built responsive SVG charts (viewBox-based, so they never overflow their card).
// One series per chart in the reference blue; reference lines in neutral gray.
const SERIES = 'var(--viz-series-1)';
const REF = 'var(--viz-reference)';
const W = 360;
const H = 300;
const M = { l: 44, r: 14, t: 14, b: 40 };
const iw = W - M.l - M.r;
const ih = H - M.t - M.b;
const sx = (v: number) => M.l + v * iw;
const sy = (v: number) => M.t + (1 - v) * ih;
const ticks = [0, 0.25, 0.5, 0.75, 1];

function UnitAxes({ xLabel, yLabel }: { xLabel: string; yLabel: string }) {
  return (
    <g className="viz-axis">
      {ticks.map((t) => (
        <g key={t}>
          <line x1={sx(0)} x2={sx(1)} y1={sy(t)} y2={sy(t)} className="viz-grid" />
          <text x={M.l - 6} y={sy(t) + 4} textAnchor="end">{t}</text>
          <text x={sx(t)} y={H - M.b + 16} textAnchor="middle">{t}</text>
        </g>
      ))}
      <text x={M.l + iw / 2} y={H - 4} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
      <text transform={`translate(12 ${M.t + ih / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
    </g>
  );
}

function Tooltip({ x, y, children }: { x: number; y: number; children: ReactNode }) {
  const left = x > W * 0.6;
  return (
    <foreignObject x={left ? x - 150 : x + 10} y={Math.max(0, Math.min(y - 20, H - 70))} width={140} height={70} pointerEvents="none">
      <div className="viz-tooltip">{children}</div>
    </foreignObject>
  );
}

export function RocChart({ points, label }: { points: [number, number, number | null][]; label: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const d = points.map((p, i) => `${i ? 'L' : 'M'}${sx(p[0])},${sy(p[1])}`).join('');
  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const fx = (e.clientX - r.left) / r.width;
    let best = 0;
    points.forEach((p, i) => {
      if (Math.abs(p[0] - fx) < Math.abs(points[best][0] - fx)) best = i;
    });
    setHover(best);
  };
  const hp = hover !== null ? points[hover] : null;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="viz" role="img" aria-label={label}>
      <UnitAxes xLabel="1 − specificity (false-positive rate)" yLabel="Sensitivity (true-positive rate)" />
      <defs>
        <linearGradient id="roc-area" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="var(--viz-series-1)" stopOpacity={0.22} />
          <stop offset="100%" stopColor="var(--viz-series-1)" stopOpacity={0.02} />
        </linearGradient>
      </defs>
      {points.length > 1 && <path d={`${d}L${sx(points[points.length - 1][0])},${sy(0)}L${sx(points[0][0])},${sy(0)}Z`} fill="url(#roc-area)" stroke="none" />}
      <line x1={sx(0)} y1={sy(0)} x2={sx(1)} y2={sy(1)} stroke={REF} strokeDasharray="4 4" strokeWidth={1} />
      <path d={d} fill="none" stroke={SERIES} strokeWidth={2} strokeLinejoin="round" />
      {hp && (
        <g>
          <line x1={sx(hp[0])} x2={sx(hp[0])} y1={sy(0)} y2={sy(1)} className="viz-crosshair" />
          <circle cx={sx(hp[0])} cy={sy(hp[1])} r={5} fill={SERIES} stroke="var(--viz-surface)" strokeWidth={2} />
          <Tooltip x={sx(hp[0])} y={sy(hp[1])}>
            <div>Threshold <b>{hp[2] === null ? 'none' : fmt(hp[2])}</b></div>
            <div>Sensitivity {fmt(hp[1])}</div>
            <div>FPR {fmt(hp[0])}</div>
          </Tooltip>
        </g>
      )}
      <rect x={sx(0)} y={sy(1)} width={iw} height={ih} fill="transparent" onMouseMove={onMove} onMouseLeave={() => setHover(null)} />
    </svg>
  );
}

export function CalibrationChart({ bins, label }: { bins: [number, number, number][]; label: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const max = Math.min(1, Math.max(0.2, ...bins.map((b) => Math.max(b[0], b[1]))) * 1.1);
  const cx = (v: number) => sx(v / max);
  const cy = (v: number) => sy(v / max);
  const d = bins.map((b, i) => `${i ? 'L' : 'M'}${cx(b[0])},${cy(b[1])}`).join('');
  const tk = [0, 0.25, 0.5, 0.75, 1].map((t) => t * max);
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {tk.map((t) => (
          <g key={t}>
            <line x1={sx(0)} x2={sx(1)} y1={cy(t)} y2={cy(t)} className="viz-grid" />
            <text x={M.l - 6} y={cy(t) + 4} textAnchor="end">{t.toFixed(2)}</text>
            <text x={cx(t)} y={H - M.b + 16} textAnchor="middle">{t.toFixed(2)}</text>
          </g>
        ))}
        <text x={M.l + iw / 2} y={H - 4} textAnchor="middle" className="viz-axis-title">Mean predicted risk (decile)</text>
        <text transform={`translate(12 ${M.t + ih / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">Observed outcome rate</text>
      </g>
      <line x1={cx(0)} y1={cy(0)} x2={cx(max)} y2={cy(max)} stroke={REF} strokeDasharray="4 4" />
      <path d={d} fill="none" stroke={SERIES} strokeWidth={2} />
      {bins.map((b, i) => (
        <g key={i} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
          <circle cx={cx(b[0])} cy={cy(b[1])} r={12} fill="transparent" />
          <circle cx={cx(b[0])} cy={cy(b[1])} r={4.5} fill={SERIES} stroke="var(--viz-surface)" strokeWidth={2} />
        </g>
      ))}
      {hover !== null && (
        <Tooltip x={cx(bins[hover][0])} y={cy(bins[hover][1])}>
          <div>Decile {hover + 1} (n = {bins[hover][2]})</div>
          <div>Predicted {fmt(bins[hover][0])}</div>
          <div>Observed {fmt(bins[hover][1])}</div>
        </Tooltip>
      )}
    </svg>
  );
}

/** Horizontal bars, optionally with ± error whiskers. Values may be negative. */
export function HBarChart({ items, label, valueLabel }: { items: { name: string; value: number; err?: number }[]; label: string; valueLabel: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const rowH = 22;
  const left = 150;
  const width = 360;
  const right = 16;
  const height = items.length * rowH + 36;
  const lo = Math.min(0, ...items.map((i) => i.value - (i.err ?? 0)));
  const hi = Math.max(0, ...items.map((i) => i.value + (i.err ?? 0))) || 1;
  const x = (v: number) => left + ((v - lo) / (hi - lo)) * (width - left - right);
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <line x1={x(0)} x2={x(0)} y1={4} y2={height - 30} stroke="var(--viz-axis)" />
      {items.map((it, i) => {
        const y = 6 + i * rowH;
        const x0 = Math.min(x(0), x(it.value));
        const bw = Math.max(1, Math.abs(x(it.value) - x(0)));
        return (
          <g key={it.name} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
            <rect x={0} y={y - 2} width={width} height={rowH} fill={hover === i ? 'var(--viz-hover)' : 'transparent'} />
            <text x={left - 8} y={y + 12} textAnchor="end" className="viz-label">{it.name.length > 22 ? it.name.slice(0, 21) + '…' : it.name}</text>
            <rect x={x0} y={y + 2} width={bw} height={rowH - 8} rx={3} fill={SERIES} />
            {it.err !== undefined && it.err > 0 && (
              <line x1={x(it.value - it.err)} x2={x(it.value + it.err)} y1={y + rowH / 2 - 2} y2={y + rowH / 2 - 2} stroke="var(--viz-text)" strokeWidth={1.2} />
            )}
            <title>{`${it.name}: ${Number.isInteger(it.value) ? it.value : fmt(it.value, 4)}${it.err !== undefined ? ` ± ${fmt(it.err, 4)} (SD)` : ''}`}</title>
          </g>
        );
      })}
      <text x={x(lo)} y={height - 14} className="viz-axis" textAnchor="start">{Number.isInteger(lo) ? lo : fmt(lo, 3)}</text>
      <text x={x(hi)} y={height - 14} className="viz-axis" textAnchor="end">{Number.isInteger(hi) ? hi : fmt(hi, 3)}</text>
      <text x={(left + width) / 2} y={height - 2} className="viz-axis viz-axis-title" textAnchor="middle">{valueLabel}</text>
    </svg>
  );
}

export function Histogram({ bins, label }: { bins: [number, number, number][]; label: string }) {
  const w = 300;
  const h = 120;
  const max = Math.max(1, ...bins.map((b) => b[2]));
  const bw = (w - 4) / Math.max(1, bins.length);
  return (
    <svg viewBox={`0 0 ${w} ${h + 18}`} className="viz" role="img" aria-label={label}>
      {bins.map((b, i) => {
        const bh = (b[2] / max) * (h - 6);
        return (
          <g key={i}>
            <rect x={2 + i * bw + 1} y={h - bh} width={bw - 2} height={bh} rx={2} fill={SERIES} className="viz-bar" />
            <rect x={2 + i * bw} y={0} width={bw} height={h} fill="transparent">
              <title>{`${fmt(b[0], 2)} – ${fmt(b[1], 2)}: ${b[2]}`}</title>
            </rect>
          </g>
        );
      })}
      <line x1={0} x2={w} y1={h} y2={h} stroke="var(--viz-axis)" />
      {bins.length > 0 && (
        <>
          <text x={2} y={h + 14} className="viz-axis">{fmt(bins[0][0], 1)}</text>
          <text x={w - 2} y={h + 14} className="viz-axis" textAnchor="end">{fmt(bins[bins.length - 1][1], 1)}</text>
        </>
      )}
    </svg>
  );
}

export interface ForestRow {
  name: string;
  value: number | null;
  lower: number | null;
  upper: number | null;
  detail: string;
  /** Hollow marker for groups too small to compare. */
  muted?: boolean;
}

/** Point estimates with 95% intervals per group on a 0–1 scale, with a reference line. */
export function ForestPlot({ rows, reference, referenceLabel, label, metric }: { rows: ForestRow[]; reference: number | null; referenceLabel: string; label: string; metric: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const left = 92;
  const right = 14;
  const width = 360;
  const rowH = 30;
  const top = 10;
  const height = top + rows.length * rowH + 34;
  const x = (v: number) => left + Math.max(0, Math.min(1, v)) * (width - left - right);
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {ticks.map((t) => (
          <g key={t}>
            <line x1={x(t)} x2={x(t)} y1={top} y2={top + rows.length * rowH} className="viz-grid" />
            <text x={x(t)} y={top + rows.length * rowH + 14} textAnchor="middle">{t}</text>
          </g>
        ))}
        <text x={left + (width - left - right) / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">{metric} (95% interval)</text>
      </g>
      {reference !== null && (
        <g>
          <line x1={x(reference)} x2={x(reference)} y1={top - 4} y2={top + rows.length * rowH} stroke={REF} strokeDasharray="4 4" strokeWidth={1} />
          <title>{referenceLabel}</title>
        </g>
      )}
      {rows.map((r, i) => {
        const cy = top + i * rowH + rowH / 2;
        const name = r.name.length > 14 ? r.name.slice(0, 13) + '…' : r.name;
        return (
          <g key={r.name} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
            {hover === i && <rect x={0} y={cy - rowH / 2} width={width} height={rowH} fill="var(--viz-hover)" />}
            <text x={left - 8} y={cy + 4} textAnchor="end" className="viz-label">{name}</text>
            {r.value === null ? (
              <text x={left + 4} y={cy + 4} className="viz-axis">not estimable</text>
            ) : (
              <>
                {r.lower !== null && r.upper !== null && (
                  <line x1={x(r.lower)} x2={x(r.upper)} y1={cy} y2={cy} stroke={SERIES} strokeWidth={2} strokeLinecap="round" />
                )}
                <circle cx={x(r.value)} cy={cy} r={5} fill={r.muted ? 'var(--viz-surface)' : SERIES} stroke={r.muted ? SERIES : 'var(--viz-surface)'} strokeWidth={2} />
              </>
            )}
            <rect x={0} y={cy - rowH / 2} width={width} height={rowH} fill="transparent" />
          </g>
        );
      })}
      {hover !== null && rows[hover].value !== null && (
        <foreignObject x={Math.max(0, Math.min(x(rows[hover].value!) + 10, width - 164))} y={Math.max(0, top + hover * rowH - 50)} width={160} height={56} pointerEvents="none">
          <div className="viz-tooltip">
            <div><b>{rows[hover].name}</b></div>
            <div>{metric} {fmt(rows[hover].value)} [{fmt(rows[hover].lower)}, {fmt(rows[hover].upper)}]</div>
            <div>{rows[hover].detail}</div>
          </div>
        </foreignObject>
      )}
    </svg>
  );
}

export interface BoxRow {
  name: string;
  n: number;
  min: number | null;
  q1: number | null;
  median: number | null;
  q3: number | null;
  max: number | null;
  mean: number | null;
  sd: number | null;
}

/** Five-number summary per group (range whisker, IQR box, median tick, mean dot) on a shared axis. */
export function BoxSummaryChart({ rows, label, unit }: { rows: BoxRow[]; label: string; unit: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const vals = rows.flatMap((r) => [r.min, r.max]).filter((v): v is number => v !== null && Number.isFinite(v));
  if (vals.length === 0) return null;
  let lo = Math.min(...vals);
  let hi = Math.max(...vals);
  if (hi === lo) {
    lo -= 1;
    hi += 1;
  }
  const pad = (hi - lo) * 0.04;
  lo -= pad;
  hi += pad;
  const left = 92;
  const right = 14;
  const width = 360;
  const rowH = 34;
  const top = 10;
  const height = top + rows.length * rowH + 34;
  const x = (v: number) => left + ((v - lo) / (hi - lo)) * (width - left - right);
  const step = niceStep((hi - lo) / 4);
  const axis: number[] = [];
  for (let t = Math.ceil(lo / step) * step; t <= hi + 1e-9; t += step) axis.push(Number(t.toPrecision(12)));
  const dig = step >= 1 ? 0 : Math.min(4, Math.ceil(-Math.log10(step)));
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {axis.map((t) => (
          <g key={t}>
            <line x1={x(t)} x2={x(t)} y1={top} y2={top + rows.length * rowH} className="viz-grid" />
            <text x={x(t)} y={top + rows.length * rowH + 14} textAnchor="middle">{t.toFixed(dig)}</text>
          </g>
        ))}
        <text x={left + (width - left - right) / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">{unit}</text>
      </g>
      {rows.map((r, i) => {
        const cy = top + i * rowH + rowH / 2;
        const name = r.name.length > 14 ? r.name.slice(0, 13) + '…' : r.name;
        const ok = r.min !== null && r.max !== null && r.q1 !== null && r.q3 !== null && r.median !== null;
        return (
          <g key={r.name + i} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
            {hover === i && <rect x={0} y={cy - rowH / 2} width={width} height={rowH} fill="var(--viz-hover)" />}
            <text x={left - 8} y={cy + 4} textAnchor="end" className="viz-label">{name}</text>
            {ok && (
              <>
                <line x1={x(r.min!)} x2={x(r.max!)} y1={cy} y2={cy} stroke={SERIES} strokeWidth={1.5} strokeOpacity={0.55} />
                <rect x={x(r.q1!)} y={cy - 8} width={Math.max(2, x(r.q3!) - x(r.q1!))} height={16} rx={4} fill={SERIES} fillOpacity={0.18} stroke={SERIES} strokeWidth={1.5} />
                <line x1={x(r.median!)} x2={x(r.median!)} y1={cy - 8} y2={cy + 8} stroke={SERIES} strokeWidth={2.5} />
                {r.mean !== null && <circle cx={x(r.mean)} cy={cy} r={4} fill="var(--viz-surface)" stroke="var(--viz-text)" strokeWidth={1.5} />}
              </>
            )}
            <rect x={0} y={cy - rowH / 2} width={width} height={rowH} fill="transparent" />
          </g>
        );
      })}
      {hover !== null && (
        <foreignObject x={hover !== null && rows[hover].median !== null && x(rows[hover].median!) > width * 0.6 ? 8 : width - 178} y={Math.max(0, Math.min(top + hover * rowH - 30, height - 92))} width={170} height={90} pointerEvents="none">
          <div className="viz-tooltip">
            <div><b>{rows[hover].name}</b> · n = {rows[hover].n}</div>
            <div>Median {fmt(rows[hover].median, 2)} [IQR {fmt(rows[hover].q1, 2)}–{fmt(rows[hover].q3, 2)}]</div>
            <div>Mean {fmt(rows[hover].mean, 2)} (SD {fmt(rows[hover].sd, 2)})</div>
            <div>Range {fmt(rows[hover].min, 2)}–{fmt(rows[hover].max, 2)}</div>
          </div>
        </foreignObject>
      )}
    </svg>
  );
}

function niceStep(raw: number): number {
  if (!(raw > 0)) return 1;
  const p = Math.pow(10, Math.floor(Math.log10(raw)));
  const f = raw / p;
  return (f < 1.5 ? 1 : f < 3 ? 2 : f < 7 ? 5 : 10) * p;
}

/** Categorical slots in fixed order (reference palette); identity never depends on rank. */
export const CATEGORICAL = ['#257de0', '#f47230', '#00b894', '#f2a600', '#ee7fac', '#008a17', '#6a4ce2', '#ec4647'];

/** Standardised mean differences per variable (a "love plot"), with the 0.1 balance threshold. */
export function SmdPlot({ rows, label }: { rows: { name: string; smd: number }[]; label: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const left = 120;
  const right = 16;
  const width = 400;
  const rowH = 22;
  const top = 10;
  const height = top + rows.length * rowH + 36;
  const max = Math.max(0.5, ...rows.map((r) => r.smd)) * 1.05;
  const x = (v: number) => left + (v / max) * (width - left - right);
  const step = niceStep(max / 4);
  const axis: number[] = [];
  for (let t = 0; t <= max + 1e-9; t += step) axis.push(Number(t.toPrecision(10)));
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {axis.map((t) => (
          <g key={t}>
            <line x1={x(t)} x2={x(t)} y1={top} y2={top + rows.length * rowH} className="viz-grid" />
            <text x={x(t)} y={top + rows.length * rowH + 14} textAnchor="middle">{t.toFixed(step < 0.1 ? 2 : 1)}</text>
          </g>
        ))}
        <text x={left + (width - left - right) / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">Absolute standardised mean difference</text>
      </g>
      <line x1={x(0.1)} x2={x(0.1)} y1={top - 4} y2={top + rows.length * rowH} stroke={REF} strokeDasharray="4 4" strokeWidth={1}>
        <title>0.1: conventional threshold for a meaningful imbalance</title>
      </line>
      {rows.map((r, i) => {
        const cy = top + i * rowH + rowH / 2;
        const name = r.name.length > 18 ? r.name.slice(0, 17) + '…' : r.name;
        return (
          <g key={r.name} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
            {hover === i && <rect x={0} y={cy - rowH / 2} width={width} height={rowH} fill="var(--viz-hover)" />}
            <text x={left - 8} y={cy + 4} textAnchor="end" className="viz-label">{name}</text>
            <line x1={x(0)} x2={x(r.smd)} y1={cy} y2={cy} stroke={SERIES} strokeWidth={2} strokeOpacity={0.35} />
            <circle cx={x(r.smd)} cy={cy} r={4.5} fill={r.smd >= 0.1 ? SERIES : 'var(--viz-surface)'} stroke={SERIES} strokeWidth={2} />
            {hover === i && <text x={Math.min(x(r.smd) + 9, width - 40)} y={cy + 4} className="viz-label">{r.smd.toFixed(3)}</text>}
            <rect x={0} y={cy - rowH / 2} width={width} height={rowH} fill="transparent" />
          </g>
        );
      })}
    </svg>
  );
}

/** 100% stacked horizontal bars: the column variable's distribution within each row level. */
export function StackedProportions({ rows, levels, label, legendTitle }: { rows: { name: string; counts: number[] }[]; levels: string[]; label: string; legendTitle: string }) {
  const [hover, setHover] = useState<{ r: number; k: number } | null>(null);
  const left = 92;
  const right = 14;
  const width = 360;
  const rowH = 30;
  const legendH = 22;
  const top = legendH + 8;
  const height = top + rows.length * rowH + 34;
  const iw = width - left - right;
  const x = (v: number) => left + v * iw;
  let lx = left;
  const legend = levels.map((l, k) => {
    const item = { l, k, x: lx };
    lx += 22 + Math.min(l.length, 12) * 6.2;
    return item;
  });
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <text x={left - 8} y={14} textAnchor="end" className="viz-axis">{legendTitle}</text>
      {legend.map((it) => (
        <g key={it.l}>
          <rect x={it.x} y={5} width={10} height={10} rx={2} fill={CATEGORICAL[it.k % CATEGORICAL.length]} />
          <text x={it.x + 14} y={14} className="viz-label">{it.l.length > 12 ? it.l.slice(0, 11) + '…' : it.l}</text>
        </g>
      ))}
      <g className="viz-axis">
        {ticks.map((t) => (
          <g key={t}>
            <line x1={x(t)} x2={x(t)} y1={top} y2={top + rows.length * rowH} className="viz-grid" />
            <text x={x(t)} y={top + rows.length * rowH + 14} textAnchor="middle">{Math.round(t * 100)}%</text>
          </g>
        ))}
        <text x={left + iw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">Share of row</text>
      </g>
      {rows.map((r, i) => {
        const cy = top + i * rowH + rowH / 2;
        const total = r.counts.reduce((a, b) => a + b, 0) || 1;
        let acc = 0;
        const name = r.name.length > 14 ? r.name.slice(0, 13) + '…' : r.name;
        return (
          <g key={r.name}>
            <text x={left - 8} y={cy + 4} textAnchor="end" className="viz-label">{name}</text>
            {r.counts.map((c, k) => {
              const x0 = x(acc / total);
              acc += c;
              const w = Math.max(0, x(acc / total) - x0 - (k < r.counts.length - 1 ? 2 : 0));
              return (
                <rect key={k} x={x0} y={cy - 9} width={w} height={18} rx={k === 0 || k === r.counts.length - 1 ? 3 : 0} fill={CATEGORICAL[k % CATEGORICAL.length]} opacity={hover && (hover.r !== i || hover.k !== k) ? 0.55 : 1} onMouseEnter={() => setHover({ r: i, k })} onMouseLeave={() => setHover(null)} />
              );
            })}
          </g>
        );
      })}
      {hover && (
        <foreignObject x={width - 176} y={Math.max(0, Math.min(top + hover.r * rowH - 40, height - 62))} width={170} height={58} pointerEvents="none">
          <div className="viz-tooltip">
            <div><b>{rows[hover.r].name}</b> · {levels[hover.k]}</div>
            <div>{rows[hover.r].counts[hover.k]} of {rows[hover.r].counts.reduce((a, b) => a + b, 0)} ({((100 * rows[hover.r].counts[hover.k]) / (rows[hover.r].counts.reduce((a, b) => a + b, 0) || 1)).toFixed(1)}%)</div>
          </div>
        </foreignObject>
      )}
    </svg>
  );
}

function mix(a: string, b: string, t: number): string {
  const p = (h: string, i: number) => parseInt(h.slice(1 + 2 * i, 3 + 2 * i), 16);
  const c = [0, 1, 2].map((i) => Math.round(p(a, i) + (p(b, i) - p(a, i)) * t));
  return `rgb(${c.join(',')})`;
}

/** Diverging fill for a correlation in [-1, 1]: red (negative), gray (0), blue (positive). */
export function divergingFill(r: number): string {
  const t = Math.min(1, Math.abs(r));
  return r >= 0 ? mix('#efefef', '#1b64be', t) : mix('#efefef', '#c62f30', t);
}

/** Correlation matrix as a heatmap with the coefficient in each cell. */
export function CorrelationHeatmap({ variables, value, pValue, label, symbol }: { variables: string[]; value: (a: number, b: number) => number | null; pValue: (a: number, b: number) => number | null; label: string; symbol: string }) {
  const [hover, setHover] = useState<[number, number] | null>(null);
  const n = variables.length;
  const left = 96;
  const top = 12;
  const cell = Math.max(28, Math.min(56, 300 / Math.max(1, n)));
  const width = left + n * cell + 60;
  const legendY = top + n * cell + 64;
  const height = legendY + 30;
  const short = (s: string) => (s.length > 13 ? s.slice(0, 12) + '…' : s);
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      {variables.map((v, i) => (
        <g key={v}>
          <text x={left - 8} y={top + i * cell + cell / 2 + 4} textAnchor="end" className="viz-label">{short(v)}</text>
          <text transform={`translate(${left + i * cell + cell / 2} ${top + n * cell + 8}) rotate(40)`} className="viz-label">{short(v)}</text>
        </g>
      ))}
      {variables.map((_, i) =>
        variables.map((__, j) => {
          const diag = i === j;
          const r = diag ? 1 : value(i, j);
          const fill = diag ? '#f7f7f7' : r === null ? '#ffffff' : divergingFill(r);
          const dark = !diag && r !== null && Math.abs(r) > 0.55;
          return (
            <g key={`${i}-${j}`} onMouseEnter={() => setHover([i, j])} onMouseLeave={() => setHover(null)}>
              <rect x={left + j * cell + 1} y={top + i * cell + 1} width={cell - 2} height={cell - 2} rx={3} fill={fill} stroke={hover && hover[0] === i && hover[1] === j ? 'var(--viz-text)' : 'none'} strokeWidth={1.5} />
              <text x={left + j * cell + cell / 2} y={top + i * cell + cell / 2 + 4} textAnchor="middle" fontSize={cell < 36 ? 9 : 11} fill={dark ? '#ffffff' : diag ? '#9c9c9c' : 'var(--viz-text)'}>
                {r === null ? '—' : r.toFixed(2)}
              </text>
            </g>
          );
        }),
      )}
      <defs>
        <linearGradient id="corr-legend" x1="0" x2="1">
          <stop offset="0%" stopColor={divergingFill(-1)} />
          <stop offset="50%" stopColor={divergingFill(0)} />
          <stop offset="100%" stopColor={divergingFill(1)} />
        </linearGradient>
      </defs>
      <rect x={left} y={legendY} width={n * cell} height={8} rx={2} fill="url(#corr-legend)" />
      <g className="viz-axis">
        <text x={left} y={legendY + 22} textAnchor="start">−1</text>
        <text x={left + (n * cell) / 2} y={legendY + 22} textAnchor="middle">0 ({symbol})</text>
        <text x={left + n * cell} y={legendY + 22} textAnchor="end">1</text>
      </g>
      {hover && hover[0] !== hover[1] && (
        <foreignObject x={Math.max(0, Math.min(left + hover[1] * cell, width - 170))} y={Math.max(0, top + hover[0] * cell - 56)} width={168} height={54} pointerEvents="none">
          <div className="viz-tooltip">
            <div><b>{variables[hover[0]]} × {variables[hover[1]]}</b></div>
            <div>{symbol} = {fmt(value(hover[0], hover[1]), 3)} · p = {pValue(hover[0], hover[1]) === null ? '—' : formatPValue(pValue(hover[0], hover[1])!)}</div>
          </div>
        </foreignObject>
      )}
    </svg>
  );
}

export function formatPValue(p: number): string {
  if (p < 1e-300) return '< 1e-300';
  if (p < 0.001) return p.toExponential(1);
  return p.toFixed(3);
}

export interface CoefRow {
  name: string;
  value: number;
  lower: number;
  upper: number;
  p: number;
}

/** Coefficients with 95% intervals; ratios on a log axis around 1, linear coefficients around 0. */
export function CoefficientForest({ rows, ratio, label, metric }: { rows: CoefRow[]; ratio: boolean; label: string; metric: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const left = 150;
  const right = 16;
  const width = 420;
  const rowH = 26;
  const top = 10;
  const height = top + rows.length * rowH + 36;
  const t = (v: number) => (ratio ? Math.log(Math.max(v, 1e-12)) : v);
  const fin = rows.flatMap((r) => [t(r.lower), t(r.upper)]).filter(Number.isFinite);
  let lo = Math.min(t(ratio ? 1 : 0), ...fin);
  let hi = Math.max(t(ratio ? 1 : 0), ...fin);
  if (hi - lo < 1e-9) {
    lo -= 1;
    hi += 1;
  }
  const padv = (hi - lo) * 0.06;
  lo -= padv;
  hi += padv;
  const x = (v: number) => left + ((t(v) - lo) / (hi - lo)) * (width - left - right);
  let axis: number[];
  if (ratio) {
    const cands = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100, 200, 500];
    axis = cands.filter((c) => Math.log(c) >= lo && Math.log(c) <= hi);
    if (axis.length > 7) axis = axis.filter((_, i) => i % 2 === 0 || axis[i] === 1);
  } else {
    const step = niceStep((hi - lo) / 4);
    axis = [];
    for (let v = Math.ceil(lo / step) * step; v <= hi + 1e-12; v += step) axis.push(Number(v.toPrecision(10)));
  }
  const ref = ratio ? 1 : 0;
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {axis.map((v) => (
          <g key={v}>
            <line x1={x(v)} x2={x(v)} y1={top} y2={top + rows.length * rowH} className="viz-grid" />
            <text x={x(v)} y={top + rows.length * rowH + 14} textAnchor="middle">{ratio ? v : Math.abs(v) >= 1000 || (v !== 0 && Math.abs(v) < 0.01) ? v.toExponential(0) : v}</text>
          </g>
        ))}
        <text x={left + (width - left - right) / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">{metric} (95% CI){ratio ? ', log scale' : ''}</text>
      </g>
      <line x1={x(ref)} x2={x(ref)} y1={top - 4} y2={top + rows.length * rowH} stroke={REF} strokeWidth={1} strokeDasharray="4 4" />
      {rows.map((r, i) => {
        const cy = top + i * rowH + rowH / 2;
        const name = r.name.length > 24 ? r.name.slice(0, 23) + '…' : r.name;
        const sig = r.p < 0.05;
        return (
          <g key={r.name} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
            {hover === i && <rect x={0} y={cy - rowH / 2} width={width} height={rowH} fill="var(--viz-hover)" />}
            <text x={left - 8} y={cy + 4} textAnchor="end" className="viz-label">{name}</text>
            <line x1={x(r.lower)} x2={x(r.upper)} y1={cy} y2={cy} stroke={SERIES} strokeWidth={2} strokeLinecap="round" />
            <rect x={x(r.value) - 4.5} y={cy - 4.5} width={9} height={9} fill={sig ? SERIES : 'var(--viz-surface)'} stroke={SERIES} strokeWidth={2} />
            <rect x={0} y={cy - rowH / 2} width={width} height={rowH} fill="transparent" />
          </g>
        );
      })}
      {hover !== null && (
        <foreignObject x={Math.max(0, Math.min(x(rows[hover].value) + 10, width - 194))} y={Math.max(0, Math.min(top + hover * rowH - 44, height - 64))} width={190} height={60} pointerEvents="none">
          <div className="viz-tooltip">
            <div><b>{rows[hover].name}</b></div>
            <div>{metric} {fmt(rows[hover].value, 3)} [{fmt(rows[hover].lower, 3)}, {fmt(rows[hover].upper, 3)}]</div>
            <div>p = {formatPValue(rows[hover].p)}</div>
          </div>
        </foreignObject>
      )}
    </svg>
  );
}

function linearAxis(lo: number, hi: number): number[] {
  const step = niceStep((hi - lo) / 4);
  const out: number[] = [];
  for (let v = Math.ceil(lo / step) * step; v <= hi + 1e-12; v += step) out.push(Number(v.toPrecision(10)));
  return out;
}

const tick = (v: number) => (Math.abs(v) >= 1e4 || (v !== 0 && Math.abs(v) < 0.01) ? v.toExponential(0) : String(Number(v.toPrecision(4))));

/** Running mean of y over a window of a fifth of the points, ordered by x (a simple smoother for residual plots). */
function runningMean(points: [number, number][]): [number, number][] {
  const p = [...points].sort((a, b) => a[0] - b[0]);
  const h = Math.max(2, Math.round(p.length / 10));
  const out: [number, number][] = [];
  for (let i = 0; i < p.length; i += Math.max(1, Math.floor(p.length / 60))) {
    const lo = Math.max(0, i - h);
    const hi = Math.min(p.length, i + h + 1);
    let s = 0;
    for (let k = lo; k < hi; k++) s += p[k][1];
    out.push([p[i][0], s / (hi - lo)]);
  }
  return out;
}

/**
 * A scatter of points with a reference line (y = 0, y = x, or y = a value) and an optional
 * running-mean trend.
 */
export function ScatterChart({ points, xLabel, yLabel, label, reference, trend = false }: { points: [number, number][]; xLabel: string; yLabel: string; label: string; reference: 'zero' | 'identity' | number; trend?: boolean }) {
  const fin = points.filter((p) => Number.isFinite(p[0]) && Number.isFinite(p[1]));
  if (fin.length === 0) return null;
  const xs = fin.map((p) => p[0]);
  const ys = fin.map((p) => p[1]);
  let [x0, x1] = [Math.min(...xs), Math.max(...xs)];
  const level = reference === 'zero' ? 0 : typeof reference === 'number' ? reference : null;
  let [y0, y1] = [Math.min(...ys, level ?? Infinity), Math.max(...ys, level ?? -Infinity)];
  if (reference === 'identity') {
    y0 = x0 = Math.min(x0, y0);
    y1 = x1 = Math.max(x1, y1);
  }
  const px = (x1 - x0 || 1) * 0.05;
  const py = (y1 - y0 || 1) * 0.05;
  x0 -= px;
  x1 += px;
  y0 -= py;
  y1 += py;
  const X = (v: number) => M.l + ((v - x0) / (x1 - x0)) * iw;
  const Y = (v: number) => M.t + (1 - (v - y0) / (y1 - y0)) * ih;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {linearAxis(y0, y1).map((t) => (
          <g key={`y${t}`}>
            <line x1={M.l} x2={M.l + iw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={M.l - 6} y={Y(t) + 4} textAnchor="end">{tick(t)}</text>
          </g>
        ))}
        {linearAxis(x0, x1).map((t) => (
          <text key={`x${t}`} x={X(t)} y={H - M.b + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <text x={M.l + iw / 2} y={H - 4} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
        <text transform={`translate(12 ${M.t + ih / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
      </g>
      {level !== null ? (
        <line x1={M.l} x2={M.l + iw} y1={Y(level)} y2={Y(level)} stroke={REF} strokeDasharray="4 4" />
      ) : (
        <line x1={X(x0)} y1={Y(x0)} x2={X(x1)} y2={Y(x1)} stroke={REF} strokeDasharray="4 4" />
      )}
      {fin.map((p, i) => (
        <circle key={i} cx={X(p[0])} cy={Y(p[1])} r={2.4} fill={SERIES} fillOpacity={0.45} />
      ))}
      {trend && fin.length >= 10 && <polyline points={runningMean(fin).map((p) => `${X(p[0])},${Y(p[1])}`).join(' ')} fill="none" stroke="var(--viz-text)" strokeWidth={2} strokeLinejoin="round" />}
    </svg>
  );
}

export interface KmSeries {
  label: string;
  steps: { time: number; at_risk: number; events: number; censored: number; survival: number; lower: number | null; upper: number | null }[];
}

const stepAt = (s: KmSeries, t: number) => {
  let st: KmSeries['steps'][number] | null = null;
  for (const x of s.steps) {
    if (x.time <= t) st = x;
    else break;
  }
  return st;
};
const atRisk = (s: KmSeries, t: number) => s.steps.find((x) => x.time >= t)?.at_risk ?? 0;

/**
 * Kaplan–Meier curves: survival steps with 95% bands, censoring ticks, a crosshair readout and
 * the number at risk under the time axis (the layout journals expect).
 */
export function KaplanMeierChart({ curves, label, xLabel, showCi = true }: { curves: KmSeries[]; label: string; xLabel: string; showCi?: boolean }) {
  const [hoverT, setHoverT] = useState<number | null>(null);
  const width = 460;
  const left = 78;
  const right = 14;
  const multi = curves.length > 1;
  const top = multi ? 30 : 10;
  const ph = 190;
  const riskTop = top + ph + 46;
  const rowH = 15;
  const height = riskTop + 18 + curves.length * rowH + 4;
  const pw = width - left - right;
  const tMax = Math.max(1e-9, ...curves.flatMap((c) => c.steps.map((s) => s.time)));
  const axis = linearAxis(0, tMax).filter((v) => v >= 0 && v <= tMax * 1.0001);
  const X = (t: number) => left + (t / tMax) * pw;
  const Y = (s: number) => top + (1 - s) * ph;
  const color = (k: number) => (multi ? CATEGORICAL[k % CATEGORICAL.length] : SERIES);
  const path = (c: KmSeries, key: 'survival' | 'lower' | 'upper') => {
    let d = `M${X(0)},${Y(1)}`;
    let prev = 1;
    for (const st of c.steps) {
      const v = st[key] ?? prev;
      d += `H${X(st.time)}V${Y(v)}`;
      prev = v;
    }
    return { d, prev };
  };
  const band = (c: KmSeries) => {
    const up: string[] = [`${X(0)},${Y(1)}`];
    let prev = 1;
    for (const st of c.steps) {
      up.push(`${X(st.time)},${Y(prev)}`);
      prev = st.upper ?? prev;
      up.push(`${X(st.time)},${Y(prev)}`);
    }
    const lo: string[] = [];
    prev = 1;
    lo.push(`${X(0)},${Y(1)}`);
    for (const st of c.steps) {
      lo.push(`${X(st.time)},${Y(prev)}`);
      prev = st.lower ?? prev;
      lo.push(`${X(st.time)},${Y(prev)}`);
    }
    return [...up, ...lo.reverse()].join(' ');
  };
  const move = (e: React.MouseEvent<SVGRectElement>) => {
    const svg = e.currentTarget.ownerSVGElement;
    const m = svg?.getScreenCTM();
    if (!svg || !m) return;
    const pt = svg.createSVGPoint();
    pt.x = e.clientX;
    pt.y = e.clientY;
    const p = pt.matrixTransform(m.inverse());
    setHoverT(Math.max(0, Math.min(tMax, ((p.x - left) / pw) * tMax)));
  };
  let lx = left;
  const legend = curves.map((c, k) => {
    const item = { label: c.label.length > 14 ? c.label.slice(0, 13) + '…' : c.label, k, x: lx };
    lx += 26 + Math.min(c.label.length, 14) * 6.2;
    return item;
  });
  const pct = (v: number | null | undefined) => (v === null || v === undefined ? '—' : `${(100 * v).toFixed(1)}%`);
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      {multi &&
        legend.map((it) => (
          <g key={it.k}>
            <line x1={it.x} x2={it.x + 14} y1={12} y2={12} stroke={color(it.k)} strokeWidth={2.5} strokeLinecap="round" />
            <text x={it.x + 18} y={16} className="viz-label">{it.label}</text>
          </g>
        ))}
      <g className="viz-axis">
        {[0, 0.25, 0.5, 0.75, 1].map((t) => (
          <g key={t}>
            <line x1={left} x2={left + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={left - 6} y={Y(t) + 4} textAnchor="end">{Math.round(t * 100)}%</text>
          </g>
        ))}
        {axis.map((t) => (
          <text key={t} x={X(t)} y={top + ph + 15} textAnchor="middle">{tick(t)}</text>
        ))}
        <text x={left + pw / 2} y={top + ph + 32} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
        <text transform={`translate(14 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">Survival probability</text>
        <text x={4} y={riskTop + 8} className="viz-axis-title">Number at risk</text>
      </g>
      {showCi && curves.map((c, k) => <polygon key={`b${k}`} points={band(c)} fill={color(k)} fillOpacity={0.12} stroke="none" />)}
      {curves.map((c, k) => (
        <g key={`c${k}`}>
          <path d={path(c, 'survival').d} fill="none" stroke={color(k)} strokeWidth={2} strokeLinejoin="round" />
          {c.steps.filter((s) => s.censored > 0).map((s) => (
            <line key={s.time} x1={X(s.time)} x2={X(s.time)} y1={Y(s.survival) - 4} y2={Y(s.survival) + 4} stroke={color(k)} strokeWidth={1.2} />
          ))}
        </g>
      ))}
      {curves.map((c, k) => {
        const y = riskTop + 18 + k * rowH + 10;
        return (
          <g key={`r${k}`} className="viz-axis">
            {multi && <line x1={4} x2={14} y1={y - 4} y2={y - 4} stroke={color(k)} strokeWidth={2.5} strokeLinecap="round" />}
            <text x={multi ? 18 : 4} y={y} className="viz-label">{c.label.length > 10 ? c.label.slice(0, 9) + '…' : c.label}</text>
            {axis.map((t) => (
              <text key={t} x={X(t)} y={y} textAnchor="middle" className="viz-label">{atRisk(c, t)}</text>
            ))}
          </g>
        );
      })}
      {hoverT !== null && <line x1={X(hoverT)} x2={X(hoverT)} y1={top} y2={top + ph} stroke={REF} strokeDasharray="3 3" />}
      <rect x={left} y={top} width={pw} height={ph} fill="transparent" onMouseMove={move} onMouseLeave={() => setHoverT(null)} />
      {hoverT !== null && (
        <foreignObject x={X(hoverT) > left + pw * 0.6 ? X(hoverT) - 206 : X(hoverT) + 8} y={top + 4} width={198} height={22 + curves.length * 15} pointerEvents="none">
          <div className="viz-tooltip">
            <div><b>{xLabel} {tick(Number(hoverT.toPrecision(3)))}</b></div>
            {curves.map((c, k) => {
              const st = stepAt(c, hoverT);
              return <div key={k} className="text-truncate">{multi ? `${c.label}: ` : ''}{pct(st ? st.survival : 1)} ({pct(st ? st.lower : 1)}–{pct(st ? st.upper : 1)}), {atRisk(c, hoverT)} at risk</div>;
            })}
          </div>
        </foreignObject>
      )}
    </svg>
  );
}

export interface RocSeries {
  name: string;
  auc: number;
  points: [number, number, number][];
  /** The Youden-optimal point (1 − specificity, sensitivity), marked on the curve. */
  best?: [number, number];
}

/** One or more empirical ROC curves on the unit square, with the chance diagonal and a legend. */
export function RocCurves({ series, label }: { series: RocSeries[]; label: string }) {
  const [hover, setHover] = useState<{ k: number; i: number } | null>(null);
  const multi = series.length > 1;
  const top = multi ? 14 + 16 * Math.ceil(series.length / 2) : 0;
  const color = (k: number) => (multi ? CATEGORICAL[k % CATEGORICAL.length] : SERIES);
  const Yp = (v: number) => top + sy(v);
  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const fx = (e.clientX - r.left) / r.width;
    const fy = 1 - (e.clientY - r.top) / r.height;
    let best = { k: 0, i: 0, d: Infinity };
    series.forEach((s, k) =>
      s.points.forEach((p, i) => {
        const dd = (p[0] - fx) ** 2 + (p[1] - fy) ** 2;
        if (dd < best.d) best = { k, i, d: dd };
      }),
    );
    setHover({ k: best.k, i: best.i });
  };
  const hp = hover ? series[hover.k].points[hover.i] : null;
  return (
    <svg viewBox={`0 0 ${W} ${H + top}`} className="viz" role="img" aria-label={label}>
      {multi &&
        series.map((s, k) => {
          const x = M.l + (k % 2) * ((W - M.l) / 2);
          const y = 12 + 16 * Math.floor(k / 2);
          const name = s.name.length > 16 ? s.name.slice(0, 15) + '…' : s.name;
          return (
            <g key={s.name}>
              <line x1={x} x2={x + 14} y1={y - 4} y2={y - 4} stroke={color(k)} strokeWidth={2.5} strokeLinecap="round" />
              <text x={x + 18} y={y} className="viz-label">{name} ({s.auc.toFixed(3)})</text>
            </g>
          );
        })}
      <g transform={`translate(0 ${top})`}>
        <UnitAxes xLabel="1 − specificity" yLabel="Sensitivity" />
        <line x1={sx(0)} y1={sy(0)} x2={sx(1)} y2={sy(1)} stroke={REF} strokeDasharray="4 4" strokeWidth={1} />
      </g>
      {series.map((s, k) => (
        <g key={s.name}>
          <path d={s.points.map((p, i) => `${i ? 'L' : 'M'}${sx(p[0])},${Yp(p[1])}`).join('')} fill="none" stroke={color(k)} strokeWidth={2} strokeLinejoin="round" />
          {s.best && <circle cx={sx(s.best[0])} cy={Yp(s.best[1])} r={4} fill="var(--viz-surface)" stroke={color(k)} strokeWidth={2} />}
        </g>
      ))}
      {!multi && series[0] && <text x={sx(0.97)} y={Yp(0.06)} textAnchor="end" className="viz-label">AUC {series[0].auc.toFixed(3)}</text>}
      {hp && hover && (
        <g>
          <circle cx={sx(hp[0])} cy={Yp(hp[1])} r={5} fill={color(hover.k)} stroke="var(--viz-surface)" strokeWidth={2} />
          <foreignObject x={sx(hp[0]) > W * 0.6 ? sx(hp[0]) - 160 : sx(hp[0]) + 10} y={Math.max(0, Math.min(Yp(hp[1]) - 20, H + top - 74))} width={150} height={70} pointerEvents="none">
            <div className="viz-tooltip">
              <div><b>{series[hover.k].name}</b></div>
              <div>Threshold {Number.isFinite(hp[2]) ? fmt(hp[2]) : 'none'}</div>
              <div>Sens. {(100 * hp[1]).toFixed(1)}% · Spec. {(100 * (1 - hp[0])).toFixed(1)}%</div>
            </div>
          </foreignObject>
        </g>
      )}
      <rect x={sx(0)} y={Yp(1)} width={iw} height={ih} fill="transparent" onMouseMove={onMove} onMouseLeave={() => setHover(null)} />
    </svg>
  );
}

/**
 * Bland–Altman plot: differences against means, with the bias and 95% limits of agreement
 * as lines and their confidence intervals as shaded bands.
 */
export function BlandAltmanChart({ points, bias, lower, upper, xLabel, yLabel, label }: { points: [number, number][]; bias: [number, number, number]; lower: [number, number, number]; upper: [number, number, number]; xLabel: string; yLabel: string; label: string }) {
  const fin = points.filter((p) => Number.isFinite(p[0]) && Number.isFinite(p[1]));
  if (fin.length === 0) return null;
  const right = 64;
  const width = W + 30;
  const pw = width - M.l - right;
  const xs = fin.map((p) => p[0]);
  const ys = fin.map((p) => p[1]);
  let [x0, x1] = [Math.min(...xs), Math.max(...xs)];
  let [y0, y1] = [Math.min(...ys, lower[1]), Math.max(...ys, upper[2])];
  const px = (x1 - x0 || 1) * 0.05;
  const py = (y1 - y0 || 1) * 0.08;
  x0 -= px;
  x1 += px;
  y0 -= py;
  y1 += py;
  const X = (v: number) => M.l + ((v - x0) / (x1 - x0)) * pw;
  const Y = (v: number) => M.t + (1 - (v - y0) / (y1 - y0)) * ih;
  const band = (v: [number, number, number], key: string) => (
    <rect key={key} x={M.l} width={pw} y={Y(v[2])} height={Math.max(0.5, Y(v[1]) - Y(v[2]))} fill={SERIES} fillOpacity={0.1} />
  );
  const line = (v: [number, number, number], name: string, dash: boolean) => (
    <g key={name}>
      <line x1={M.l} x2={M.l + pw} y1={Y(v[0])} y2={Y(v[0])} stroke={dash ? 'var(--viz-text)' : SERIES} strokeWidth={1.5} strokeDasharray={dash ? '5 4' : undefined} />
      <text x={M.l + pw + 4} y={Y(v[0]) - 2} className="viz-label">{name}</text>
      <text x={M.l + pw + 4} y={Y(v[0]) + 10} className="viz-label">{tick(Number(v[0].toPrecision(3)))}</text>
    </g>
  );
  return (
    <svg viewBox={`0 0 ${width} ${H}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {linearAxis(y0, y1).map((t) => (
          <g key={`y${t}`}>
            <line x1={M.l} x2={M.l + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={M.l - 6} y={Y(t) + 4} textAnchor="end">{tick(t)}</text>
          </g>
        ))}
        {linearAxis(x0, x1).map((t) => (
          <text key={`x${t}`} x={X(t)} y={H - M.b + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <text x={M.l + pw / 2} y={H - 4} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
        <text transform={`translate(12 ${M.t + ih / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
      </g>
      {[band(lower, 'bl'), band(bias, 'bb'), band(upper, 'bu')]}
      {y0 < 0 && y1 > 0 && <line x1={M.l} x2={M.l + pw} y1={Y(0)} y2={Y(0)} stroke={REF} strokeWidth={1} />}
      {fin.map((p, i) => (
        <circle key={i} cx={X(p[0])} cy={Y(p[1])} r={2.4} fill={SERIES} fillOpacity={0.45} />
      ))}
      {[line(upper, '+1.96 SD', true), line(bias, 'Bias', false), line(lower, '−1.96 SD', true)]}
    </svg>
  );
}

/**
 * Power against total sample size: the curve, the target power as a dashed reference line and
 * the chosen sample size as a marked point, with a crosshair readout.
 */
export function PowerCurve({ points, target, chosen, label }: { points: [number, number][]; target: number | null; chosen: [number, number] | null; label: string }) {
  const [hover, setHover] = useState<number | null>(null);
  if (points.length < 2) return null;
  const x0 = points[0][0];
  const x1 = points[points.length - 1][0];
  const X = (v: number) => M.l + ((v - x0) / (x1 - x0 || 1)) * iw;
  const Y = (v: number) => sy(v);
  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const v = x0 + ((e.clientX - r.left) / r.width) * (x1 - x0);
    let best = 0;
    points.forEach((p, i) => {
      if (Math.abs(p[0] - v) < Math.abs(points[best][0] - v)) best = i;
    });
    setHover(best);
  };
  const hp = hover !== null ? points[hover] : null;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {ticks.map((t) => (
          <g key={`y${t}`}>
            <line x1={M.l} x2={M.l + iw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={M.l - 6} y={Y(t) + 4} textAnchor="end">{t}</text>
          </g>
        ))}
        {linearAxis(x0, x1).map((t) => (
          <text key={`x${t}`} x={X(t)} y={H - M.b + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <text x={M.l + iw / 2} y={H - 4} textAnchor="middle" className="viz-axis-title">Total sample size</text>
        <text transform={`translate(12 ${M.t + ih / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">Power</text>
      </g>
      {target !== null && (
        <g>
          <line x1={M.l} x2={M.l + iw} y1={Y(target)} y2={Y(target)} stroke={REF} strokeDasharray="4 4" />
          <text x={M.l + iw - 2} y={Y(target) + 14} textAnchor="end" className="viz-label">target {Math.round(100 * target)}%</text>
        </g>
      )}
      <path d={points.map((p, i) => `${i ? 'L' : 'M'}${X(p[0])},${Y(p[1])}`).join('')} fill="none" stroke={SERIES} strokeWidth={2} strokeLinejoin="round" />
      {chosen && chosen[0] >= x0 && chosen[0] <= x1 && (
        <g>
          <line x1={X(chosen[0])} x2={X(chosen[0])} y1={Y(0)} y2={Y(chosen[1])} stroke={REF} strokeDasharray="2 3" />
          <circle cx={X(chosen[0])} cy={Y(chosen[1])} r={5} fill="var(--viz-surface)" stroke={SERIES} strokeWidth={2.5} />
          <text x={X(chosen[0]) + 8} y={Y(chosen[1]) + 16} className="viz-label">n = {chosen[0]}</text>
        </g>
      )}
      {hp && (
        <g>
          <line x1={X(hp[0])} x2={X(hp[0])} y1={M.t} y2={M.t + ih} stroke="var(--viz-text)" strokeOpacity={0.25} />
          <circle cx={X(hp[0])} cy={Y(hp[1])} r={4} fill={SERIES} stroke="var(--viz-surface)" strokeWidth={2} />
          <Tooltip x={X(hp[0])} y={Y(hp[1])}>
            <div>n = {Math.round(hp[0])}</div>
            <div>Power {(100 * hp[1]).toFixed(1)}%</div>
          </Tooltip>
        </g>
      )}
      <rect x={M.l} y={M.t} width={iw} height={ih} fill="transparent" onMouseMove={onMove} onMouseLeave={() => setHover(null)} />
    </svg>
  );
}

// ---------------------------------------------------------------- signal processing

export interface TraceSeries {
  name: string;
  points: [number, number][];
  /** 'muted' draws the series in the neutral reference gray (e.g. a raw signal behind a filtered one). */
  tone?: 'series' | 'muted' | 'text';
  /** Draw only markers, no line (e.g. a tachogram). */
  dots?: boolean;
}

const traceColor = (t: TraceSeries['tone']) => (t === 'muted' ? REF : t === 'text' ? 'var(--viz-text)' : SERIES);

/** Ticks at powers of ten spanning [lo, hi] (both > 0), thinned to at most six. */
function logAxis(lo: number, hi: number): number[] {
  const out: number[] = [];
  for (let e = Math.floor(Math.log10(lo)); e <= Math.ceil(Math.log10(hi)); e++) {
    const v = 10 ** e;
    if (v >= lo * 0.999 && v <= hi * 1.001) out.push(v);
  }
  const step = Math.ceil(out.length / 6);
  return out.filter((_, i) => i % step === 0);
}

/**
 * Traces against time or frequency: one or more series on a shared linear x axis, a linear or
 * logarithmic y axis, optional point markers (R peaks), shaded x ranges (frequency bands),
 * vertical lines (cut-offs, change points) and horizontal segments (segment means), with a
 * crosshair readout of the first series.
 */
export function TraceChart({
  series,
  xLabel,
  yLabel,
  label,
  logY = false,
  markers = [],
  bands = [],
  vlines = [],
  segments = [],
  yBands = [],
  yRange,
  xMax,
  width = 600,
  height = 260,
  digits = 4,
}: {
  series: TraceSeries[];
  xLabel: string;
  yLabel: string;
  label: string;
  logY?: boolean;
  markers?: [number, number][];
  bands?: { name: string; from: number; to: number }[];
  vlines?: { x: number; label?: string }[];
  segments?: { x0: number; x1: number; y: number }[];
  /** Shaded y ranges with a label at the right (e.g. risk bands). */
  yBands?: { name: string; from: number; to: number }[];
  yRange?: [number, number];
  /** Show x only up to this value (e.g. the frequencies that hold the power). */
  xMax?: number;
  width?: number;
  height?: number;
  digits?: number;
}) {
  const [hover, setHover] = useState<number | null>(null);
  const keep = (p: [number, number]) => Number.isFinite(p[0]) && Number.isFinite(p[1]) && (!logY || p[1] > 0) && (xMax === undefined || p[0] <= xMax);
  const ss = series.map((s) => ({ ...s, points: s.points.filter(keep) })).filter((s) => s.points.length > 0);
  if (ss.length === 0) return null;
  const multi = ss.length > 1;
  const top = multi ? 26 : 10;
  const left = 54;
  const right = 14;
  const bottom = 40;
  const pw = width - left - right;
  const ph = height - top - bottom;
  const xs = ss.flatMap((s) => s.points.map((p) => p[0]));
  const ys = [...ss.flatMap((s) => s.points.map((p) => p[1])), ...markers.map((m) => m[1]), ...segments.map((s) => s.y)].filter((v) => !logY || v > 0);
  const x0 = Math.min(...xs);
  const x1 = Math.max(...xs);
  let y0: number;
  let y1: number;
  if (yRange) [y0, y1] = yRange;
  else if (logY) {
    y1 = Math.max(...ys) * 1.6;
    // Clip the floor at 1e-8 of the peak so numerical zeros do not flatten the plot.
    y0 = Math.max(Math.min(...ys), y1 * 1e-8);
  } else {
    [y0, y1] = [Math.min(...ys), Math.max(...ys)];
    const pad = (y1 - y0 || Math.abs(y1) || 1) * 0.06;
    y0 -= pad;
    y1 += pad;
  }
  const X = (v: number) => left + ((v - x0) / (x1 - x0 || 1)) * pw;
  const ly = (v: number) => (logY ? Math.log10(Math.max(v, y0)) : v);
  const Y = (v: number) => top + (1 - (ly(v) - ly(y0)) / (ly(y1) - ly(y0) || 1)) * ph;
  const clampY = (v: number) => Math.max(top, Math.min(top + ph, Y(v)));
  const yTicks = logY ? logAxis(y0, y1) : linearAxis(y0, y1);
  const first = ss[0].points;
  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const v = x0 + ((e.clientX - r.left) / r.width) * (x1 - x0);
    let lo = 0;
    let hi = first.length - 1;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (first[mid][0] < v) lo = mid;
      else hi = mid;
    }
    setHover(Math.abs(first[lo][0] - v) <= Math.abs(first[hi][0] - v) ? lo : hi);
  };
  const hp = hover !== null ? first[hover] : null;
  const fmtY = (v: number) => (logY ? v.toExponential(2) : Number(v.toPrecision(digits)).toString());
  const path = (pts: [number, number][]) => pts.map((p, i) => `${i ? 'L' : 'M'}${X(p[0]).toFixed(1)},${clampY(p[1]).toFixed(1)}`).join('');
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      {multi && (
        <g>
          {ss.map((s, k) => (
            <g key={s.name} transform={`translate(${left + k * 150} 6)`}>
              <line x1={0} x2={16} y1={6} y2={6} stroke={traceColor(s.tone)} strokeWidth={2} />
              <text x={21} y={10} className="viz-label">{s.name.length > 22 ? `${s.name.slice(0, 21)}…` : s.name}</text>
            </g>
          ))}
        </g>
      )}
      {yBands.map((b) => {
        const a = Math.max(y0, b.from);
        const z = Math.min(y1, b.to);
        if (z <= a) return null;
        return (
          <g key={`yb-${b.name}`}>
            <rect x={left} width={pw} y={Y(z)} height={Y(a) - Y(z)} fill="var(--viz-text)" fillOpacity={0.045} />
            <line x1={left} x2={left + pw} y1={Y(a)} y2={Y(a)} stroke={REF} strokeOpacity={0.5} strokeDasharray="3 3" />
            <text x={left + 4} y={Y(a) - 4} className="viz-label">{b.name}</text>
          </g>
        );
      })}
      {bands.map((b, bi) => {
        const a = Math.max(x0, b.from);
        const z = Math.min(x1, b.to);
        if (z <= a) return null;
        return (
          <g key={`${b.name}-${bi}`}>
            <rect x={X(a)} width={X(z) - X(a)} y={top} height={ph} fill="var(--viz-text)" fillOpacity={0.05} />
            <line x1={X(a)} x2={X(a)} y1={top} y2={top + ph} stroke={REF} strokeOpacity={0.6} />
            <text x={Math.max(X(a) + 3, (X(a) + X(z)) / 2 - b.name.length * 2.6)} y={top + 11} className="viz-label">{b.name}</text>
          </g>
        );
      })}
      <g className="viz-axis">
        {yTicks.map((t) => (
          <g key={`y${t}`}>
            <line x1={left} x2={left + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={left - 6} y={Y(t) + 4} textAnchor="end">{logY ? (t >= 1e4 || t < 0.01 ? t.toExponential(0) : String(t)) : tick(t)}</text>
          </g>
        ))}
        {linearAxis(x0, x1).map((t) => (
          <text key={`x${t}`} x={X(t)} y={height - bottom + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <line x1={left} x2={left + pw} y1={top + ph} y2={top + ph} stroke="var(--viz-axis)" />
        <text x={left + pw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
        <text transform={`translate(12 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
      </g>
      {(() => {
        // Label a line only when it clears the previous label.
        // Stagger a label one row up when it would collide with the previous one.
        let lastEnd = -Infinity;
        let lastRow = 0;
        return vlines.filter((v) => v.x >= x0 && v.x <= x1).map((v, i) => {
          const flip = X(v.x) > left + pw * 0.8;
          const w = 6 * (v.label?.length ?? 0) + 6;
          const start = flip ? X(v.x) - w : X(v.x);
          const row = start < lastEnd ? (lastRow === 0 ? 1 : 2) : 0;
          const show = !!v.label && row < 2;
          if (show) {
            lastEnd = start + w;
            lastRow = row;
          }
          return (
            <g key={`v${i}`}>
              <line x1={X(v.x)} x2={X(v.x)} y1={top} y2={top + ph} stroke="var(--viz-text)" strokeDasharray="4 3" strokeOpacity={0.7} />
              {show && <text x={X(v.x) + (flip ? -3 : 3)} y={top + ph - 4 - 13 * row} textAnchor={flip ? 'end' : 'start'} className="viz-label">{v.label}</text>}
            </g>
          );
        });
      })()}
      {[...ss].sort((a, b) => Number(b.tone === 'muted') - Number(a.tone === 'muted')).map((s) =>
        s.dots ? (
          <g key={s.name}>{s.points.map((p, i) => <circle key={i} cx={X(p[0])} cy={clampY(p[1])} r={2} fill={traceColor(s.tone)} fillOpacity={0.6} />)}</g>
        ) : (
          <path key={s.name} d={path(s.points)} fill="none" stroke={traceColor(s.tone)} strokeWidth={s.tone === 'muted' ? 1.2 : 1.5} strokeLinejoin="round" />
        ),
      )}
      {segments.map((g, i) => (
        <line key={`s${i}`} x1={X(g.x0)} x2={X(g.x1)} y1={clampY(g.y)} y2={clampY(g.y)} stroke="var(--viz-text)" strokeWidth={2.5} />
      ))}
      {markers.map((m, i) => (
        <circle key={`m${i}`} cx={X(m[0])} cy={clampY(m[1])} r={4} fill="var(--viz-surface)" stroke="var(--viz-text)" strokeWidth={1.8} />
      ))}
      {hp && (
        <g>
          <line x1={X(hp[0])} x2={X(hp[0])} y1={top} y2={top + ph} stroke="var(--viz-text)" strokeOpacity={0.25} />
          <circle cx={X(hp[0])} cy={clampY(hp[1])} r={4} fill={traceColor(ss[0].tone)} stroke="var(--viz-surface)" strokeWidth={2} />
          <foreignObject x={X(hp[0]) > left + pw * 0.6 ? X(hp[0]) - 160 : X(hp[0]) + 10} y={top + 4} width={150} height={60} pointerEvents="none">
            <div className="viz-tooltip">
              <div>{xLabel.split(' (')[0]} {Number(hp[0].toPrecision(5))}</div>
              <div>{ss[0].name}: {fmtY(hp[1])}</div>
            </div>
          </foreignObject>
        </g>
      )}
      <rect x={left} y={top} width={pw} height={ph} fill="transparent" onMouseMove={onMove} onMouseLeave={() => setHover(null)} />
    </svg>
  );
}

/** Sequential single-hue ramp (light to dark blue) for magnitudes in [0, 1]. */
export function sequentialFill(t: number): string {
  const v = Math.max(0, Math.min(1, t));
  return v < 0.5 ? mix('#f3f7fc', '#5c9ee8', v / 0.5) : mix('#5c9ee8', '#0b3a78', (v - 0.5) / 0.5);
}

/**
 * Spectrogram as a time–frequency heatmap (power in dB on a sequential ramp, clipped to the top
 * 60 dB), with a colour bar. Cells are merged so the figure stays light enough to export.
 */
export function SpectrogramChart({ times, frequencies, power, label, range = 60 }: { times: number[]; frequencies: number[]; power: number[][]; label: string; range?: number }) {
  const [hover, setHover] = useState<{ t: number; f: number } | null>(null);
  if (times.length === 0 || frequencies.length === 0) return null;
  const width = 600;
  const height = 280;
  const left = 54;
  const right = 70;
  const top = 10;
  const bottom = 40;
  const pw = width - left - right;
  const ph = height - top - bottom;
  const ti = Math.max(1, Math.ceil(times.length / 120));
  const fi = Math.max(1, Math.ceil(frequencies.length / 80));
  const cols: number[] = [];
  for (let i = 0; i < times.length; i += ti) cols.push(i);
  const rows: number[] = [];
  for (let j = 0; j < frequencies.length; j += fi) rows.push(j);
  const cell = (i: number, j: number) => {
    let s = -Infinity;
    for (let a = i; a < Math.min(i + ti, times.length); a++) for (let b = j; b < Math.min(j + fi, frequencies.length); b++) s = Math.max(s, power[a][b]);
    return s;
  };
  const grid = cols.map((i) => rows.map((j) => cell(i, j)));
  const max = Math.max(...grid.flat().filter(Number.isFinite));
  const min = max - range;
  const dt = times.length > 1 ? times[1] - times[0] : 1;
  const df = frequencies.length > 1 ? frequencies[1] - frequencies[0] : 1;
  const t0 = times[0] - dt / 2;
  const t1 = times[times.length - 1] + dt / 2;
  const f0 = Math.max(0, frequencies[0] - df / 2);
  const f1 = frequencies[frequencies.length - 1] + df / 2;
  const X = (t: number) => left + ((t - t0) / (t1 - t0 || 1)) * pw;
  const Y = (f: number) => top + (1 - (f - f0) / (f1 - f0 || 1)) * ph;
  const cw = (pw / times.length) * ti;
  const ch = (ph / frequencies.length) * fi;
  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const a = Math.min(times.length - 1, Math.max(0, Math.floor(((e.clientX - r.left) / r.width) * times.length)));
    const b = Math.min(frequencies.length - 1, Math.max(0, Math.floor((1 - (e.clientY - r.top) / r.height) * frequencies.length)));
    setHover({ t: a, f: b });
  };
  const barH = ph;
  const steps = 24;
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g shapeRendering="crispEdges">
        {cols.map((i, a) =>
          rows.map((j, b) => {
            const v = grid[a][b];
            return <rect key={`${i}-${j}`} x={X(times[i] - dt / 2)} y={Y(frequencies[Math.min(j + fi, frequencies.length) - 1] + df / 2)} width={cw + 0.4} height={ch + 0.4} fill={sequentialFill(Number.isFinite(v) ? (v - min) / range : 0)} />;
          }),
        )}
      </g>
      <g className="viz-axis">
        {linearAxis(f0, f1).map((t) => (
          <text key={`y${t}`} x={left - 6} y={Y(t) + 4} textAnchor="end">{tick(t)}</text>
        ))}
        {linearAxis(t0, t1).map((t) => (
          <text key={`x${t}`} x={X(t)} y={height - bottom + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <text x={left + pw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">Time (s)</text>
        <text transform={`translate(12 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">Frequency (Hz)</text>
      </g>
      <g transform={`translate(${left + pw + 14} ${top})`}>
        {Array.from({ length: steps }, (_, k) => (
          <rect key={k} x={0} y={(barH * k) / steps} width={12} height={barH / steps + 0.5} fill={sequentialFill(1 - k / (steps - 1))} shapeRendering="crispEdges" />
        ))}
        <text x={16} y={8} className="viz-label">{max.toFixed(0)}</text>
        <text x={16} y={barH} className="viz-label">{min.toFixed(0)}</text>
        <text transform={`translate(${44} ${barH / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">Power (dB)</text>
      </g>
      {hover && (
        <foreignObject x={X(times[hover.t]) > left + pw * 0.6 ? X(times[hover.t]) - 160 : X(times[hover.t]) + 10} y={top + 4} width={150} height={60} pointerEvents="none">
          <div className="viz-tooltip">
            <div>{times[hover.t].toFixed(2)} s · {frequencies[hover.f].toFixed(2)} Hz</div>
            <div>{power[hover.t][hover.f].toFixed(1)} dB</div>
          </div>
        </foreignObject>
      )}
      <rect x={left} y={top} width={pw} height={ph} fill="transparent" onMouseMove={onMove} onMouseLeave={() => setHover(null)} />
    </svg>
  );
}

/** Autocorrelation stems by lag with Bartlett's 95% band (shaded) around zero. */
export function AcfChart({ acf, band, label, lagSeconds }: { acf: number[]; band: number[]; label: string; lagSeconds?: number }) {
  const [hover, setHover] = useState<number | null>(null);
  if (acf.length < 2) return null;
  const width = 560;
  const height = 260;
  const left = 54;
  const right = 14;
  const top = 10;
  const bottom = 40;
  const pw = width - left - right;
  const ph = height - top - bottom;
  const L = acf.length - 1;
  const lo = Math.min(-0.2, ...acf, ...band.map((b) => -b));
  const hi = 1.05;
  const X = (k: number) => left + 6 + (k / L) * (pw - 12);
  const Y = (v: number) => top + (1 - (v - lo) / (hi - lo)) * ph;
  const upper = band.slice(1).map((b, i) => `${X(i + 1)},${Y(b)}`);
  const lower = band.slice(1).map((b, i) => `${X(i + 1)},${Y(-b)}`).reverse();
  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    setHover(Math.max(0, Math.min(L, Math.round(((e.clientX - r.left) / r.width) * L))));
  };
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {linearAxis(lo, hi).map((t) => (
          <g key={`y${t}`}>
            <line x1={left} x2={left + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={left - 6} y={Y(t) + 4} textAnchor="end">{tick(t)}</text>
          </g>
        ))}
        {linearAxis(0, L).filter((t) => Number.isInteger(t)).map((t) => (
          <text key={`x${t}`} x={X(t)} y={height - bottom + 16} textAnchor="middle">{t}</text>
        ))}
        <text x={left + pw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">Lag (samples{lagSeconds ? `; 1 = ${Number(lagSeconds.toPrecision(3))} s` : ''})</text>
        <text transform={`translate(12 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">Autocorrelation</text>
      </g>
      {upper.length > 0 && <polygon points={[...upper, ...lower].join(' ')} fill={SERIES} fillOpacity={0.12} />}
      <line x1={left} x2={left + pw} y1={Y(0)} y2={Y(0)} stroke={REF} />
      {acf.map((v, k) => (
        <g key={k}>
          <line x1={X(k)} x2={X(k)} y1={Y(0)} y2={Y(v)} stroke={SERIES} strokeWidth={2} />
          <circle cx={X(k)} cy={Y(v)} r={2.6} fill={SERIES} stroke="var(--viz-surface)" strokeWidth={1} />
        </g>
      ))}
      {hover !== null && (
        <foreignObject x={X(hover) > left + pw * 0.6 ? X(hover) - 150 : X(hover) + 10} y={top + 4} width={140} height={60} pointerEvents="none">
          <div className="viz-tooltip">
            <div>Lag {hover}{lagSeconds ? ` (${(hover * lagSeconds).toPrecision(3)} s)` : ''}</div>
            <div>r = {acf[hover].toFixed(3)}{hover > 0 ? ` (band ±${band[hover].toFixed(3)})` : ''}</div>
          </div>
        </foreignObject>
      )}
      <rect x={left} y={top} width={pw} height={ph} fill="transparent" onMouseMove={onMove} onMouseLeave={() => setHover(null)} />
    </svg>
  );
}

/**
 * Counts by integer score (index = score) as vertical bars, with shaded score ranges labelled
 * above (e.g. risk bands) and a per-bar hover readout.
 */
export function ScoreBars({ counts, bands = [], xLabel, yLabel, label }: { counts: number[]; bands?: { name: string; from: number; to: number }[]; xLabel: string; yLabel: string; label: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const width = 520;
  const height = 250;
  const left = 50;
  const right = 12;
  const top = 22;
  const bottom = 40;
  const pw = width - left - right;
  const ph = height - top - bottom;
  const n = counts.length;
  const max = Math.max(1, ...counts);
  const bw = pw / Math.max(1, n);
  const X = (k: number) => left + k * bw;
  const Y = (v: number) => top + (1 - v / max) * ph;
  const total = counts.reduce((a, b) => a + b, 0);
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      {bands.map((b, i) => {
        const x0 = X(b.from);
        const x1 = X(Math.min(n - 1, b.to) + 1);
        return (
          <g key={b.name}>
            <rect x={x0} width={x1 - x0} y={top} height={ph} fill="var(--viz-text)" fillOpacity={0.04 + 0.03 * i} />
            <line x1={x0} x2={x0} y1={top} y2={top + ph} stroke={REF} strokeOpacity={0.5} strokeDasharray="3 3" />
            <text x={(x0 + x1) / 2} y={top - 6} textAnchor="middle" className="viz-label">{b.name}</text>
          </g>
        );
      })}
      <g className="viz-axis">
        {linearAxis(0, max).filter((t) => Number.isInteger(t)).map((t) => (
          <g key={`y${t}`}>
            <line x1={left} x2={left + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={left - 6} y={Y(t) + 4} textAnchor="end">{t}</text>
          </g>
        ))}
        {counts.map((_, k) => (k % (n > 12 ? 2 : 1) === 0 ? <text key={`x${k}`} x={X(k) + bw / 2} y={height - bottom + 16} textAnchor="middle">{k}</text> : null))}
        <line x1={left} x2={left + pw} y1={top + ph} y2={top + ph} stroke="var(--viz-axis)" />
        <text x={left + pw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
        <text transform={`translate(12 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
      </g>
      {counts.map((v, k) => (
        <g key={k} onMouseEnter={() => setHover(k)} onMouseLeave={() => setHover(null)}>
          <rect x={X(k)} y={top} width={bw} height={ph} fill={hover === k ? 'var(--viz-hover)' : 'transparent'} />
          {v > 0 && <rect x={X(k) + 1.5} y={Y(v)} width={bw - 3} height={top + ph - Y(v)} rx={2} fill={SERIES} />}
        </g>
      ))}
      {hover !== null && (
        <foreignObject x={X(hover) > left + pw * 0.6 ? X(hover) - 150 : X(hover) + bw + 4} y={top + 4} width={140} height={50} pointerEvents="none">
          <div className="viz-tooltip">
            <div>{xLabel} {hover}</div>
            <div>{counts[hover]} ({total ? ((100 * counts[hover]) / total).toFixed(1) : 0}%)</div>
          </div>
        </foreignObject>
      )}
    </svg>
  );
}

export interface QualityLane {
  /** Lane label, e.g. the channel. */
  label: string;
  /** Group heading (e.g. the record); lanes of one group are drawn together. */
  group: string;
  cells: { from: number; to: number; ok: boolean; detail: string; key: string }[];
}

/**
 * A quality timeline: one lane per record and channel, one cell per window, green when the
 * window is acceptable and red with a hatch when it is not (so the state never rests on colour
 * alone). Cells are buttons: clicking one selects that window.
 */
export function QualityTimeline({ lanes, xMax, label, selected, onSelect }: { lanes: QualityLane[]; xMax: number; label: string; selected?: string | null; onSelect?: (key: string) => void }) {
  const [hover, setHover] = useState<{ lane: number; cell: number } | null>(null);
  const width = 640;
  const left = 132;
  const right = 12;
  const laneH = 14;
  const gap = 4;
  const groupGap = 12;
  const top = 26;
  const pw = width - left - right;
  const X = (t: number) => left + (t / Math.max(1e-9, xMax)) * pw;
  const ys: number[] = [];
  let y = top;
  lanes.forEach((l, i) => {
    if (i > 0 && lanes[i - 1].group !== l.group) y += groupGap;
    ys.push(y);
    y += laneH + gap;
  });
  const height = y + 30;
  const axis = linearAxis(0, xMax).filter((t) => t >= 0 && t <= xMax);
  const h = hover ? lanes[hover.lane].cells[hover.cell] : null;
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <defs>
        <pattern id="qt-hatch" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
          <line x1="0" y1="0" x2="0" y2="5" stroke="var(--viz-surface)" strokeWidth="1.6" strokeOpacity="0.7" />
        </pattern>
      </defs>
      <g className="viz-label">
        <rect x={left} y={6} width={10} height={10} rx={2} fill="var(--viz-good)" />
        <text x={left + 14} y={15}>acceptable</text>
        <rect x={left + 92} y={6} width={10} height={10} rx={2} fill="var(--viz-critical)" />
        <rect x={left + 92} y={6} width={10} height={10} rx={2} fill="url(#qt-hatch)" />
        <text x={left + 106} y={15}>not acceptable</text>
      </g>
      <g className="viz-axis">
        {axis.map((t) => (
          <g key={t}>
            <line x1={X(t)} x2={X(t)} y1={top - 2} y2={y - gap} className="viz-grid" />
            <text x={X(t)} y={y + 12} textAnchor="middle">{tick(t)}</text>
          </g>
        ))}
        <text x={left + pw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">Seconds from the start of the recording</text>
      </g>
      {lanes.map((l, i) => (
        <g key={`${l.group}-${l.label}`}>
          {(i === 0 || lanes[i - 1].group !== l.group) && (
            <text x={4} y={ys[i] + laneH - 3} className="viz-label" fontWeight={600}>{l.group}</text>
          )}
          <text x={left - 6} y={ys[i] + laneH - 3} textAnchor="end" className="viz-label">{l.label}</text>
          {l.cells.map((c, k) => {
            const x0 = X(c.from) + 0.5;
            const w = Math.max(1, X(c.to) - X(c.from) - 1);
            const sel = selected === c.key;
            return (
              <g key={c.key} style={{ cursor: onSelect ? 'pointer' : undefined }} onMouseEnter={() => setHover({ lane: i, cell: k })} onMouseLeave={() => setHover(null)} onClick={() => onSelect?.(c.key)}>
                <rect x={x0} y={ys[i]} width={w} height={laneH} rx={2} fill={c.ok ? 'var(--viz-good)' : 'var(--viz-critical)'} fillOpacity={hover && (hover.lane !== i || hover.cell !== k) ? 0.7 : 0.9} />
                {!c.ok && <rect x={x0} y={ys[i]} width={w} height={laneH} rx={2} fill="url(#qt-hatch)" />}
                {sel && <rect x={x0 - 1} y={ys[i] - 1} width={w + 2} height={laneH + 2} rx={3} fill="none" stroke="var(--viz-text)" strokeWidth={1.5} />}
              </g>
            );
          })}
        </g>
      ))}
      {hover && h && (
        <foreignObject x={X(h.from) > left + pw * 0.55 ? X(h.from) - 236 : X(h.to) + 6} y={Math.max(0, Math.min(ys[hover.lane] - 10, height - 90))} width={230} height={90} pointerEvents="none">
          <div className="viz-tooltip">
            <div className="fw-semibold">{lanes[hover.lane].group} · {lanes[hover.lane].label}, {tick(h.from)}–{tick(h.to)} s</div>
            <div>{h.detail}</div>
          </div>
        </foreignObject>
      )}
    </svg>
  );
}

export interface WindowSeries {
  name: string;
  points: { x: number; y: number; ok: boolean }[];
}

/**
 * One window feature over time, one line per record (categorical colours in a fixed order,
 * with a legend). Lines join acceptable windows; windows that failed the quality rules are
 * hollow markers, so they can be seen without being trusted.
 */
export function WindowFeatureChart({ series, xLabel, yLabel, label }: { series: WindowSeries[]; xLabel: string; yLabel: string; label: string }) {
  const [hover, setHover] = useState<{ s: number; i: number } | null>(null);
  const width = 600;
  const height = 270;
  const left = 58;
  const right = 14;
  const top = 34;
  const bottom = 40;
  const pw = width - left - right;
  const ph = height - top - bottom;
  const pts = series.flatMap((s) => s.points);
  if (!pts.length) return <p className="small text-body-secondary mb-0">No values to plot.</p>;
  const xMax = Math.max(1e-9, ...pts.map((p) => p.x));
  let y0 = Math.min(...pts.map((p) => p.y));
  let y1 = Math.max(...pts.map((p) => p.y));
  if (y1 - y0 < 1e-12) {
    y0 -= 1;
    y1 += 1;
  }
  const pad = 0.06 * (y1 - y0);
  y0 -= pad;
  y1 += pad;
  const X = (v: number) => left + (v / xMax) * pw;
  const Y = (v: number) => top + (1 - (v - y0) / (y1 - y0)) * ph;
  const color = (k: number) => CATEGORICAL[k % CATEGORICAL.length];
  let lx = left;
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g className="viz-label">
        {series.map((s, k) => {
          const x = lx;
          lx += 26 + s.name.length * 6.2;
          return (
            <g key={s.name}>
              <line x1={x} x2={x + 14} y1={12} y2={12} stroke={color(k)} strokeWidth={2} />
              <circle cx={x + 7} cy={12} r={3} fill={color(k)} />
              <text x={x + 18} y={16}>{s.name}</text>
            </g>
          );
        })}
        <circle cx={lx + 6} cy={12} r={3.5} fill="var(--viz-surface)" stroke="var(--viz-text)" strokeWidth={1.2} />
        <text x={lx + 14} y={16}>not acceptable</text>
      </g>
      <g className="viz-axis">
        {linearAxis(y0, y1).map((t) => (
          <g key={`y${t}`}>
            <line x1={left} x2={left + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={left - 6} y={Y(t) + 4} textAnchor="end">{tick(t)}</text>
          </g>
        ))}
        {linearAxis(0, xMax).filter((t) => t >= 0 && t <= xMax).map((t) => (
          <text key={`x${t}`} x={X(t)} y={height - bottom + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <line x1={left} x2={left + pw} y1={top + ph} y2={top + ph} stroke="var(--viz-axis)" />
        <text x={left + pw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
        <text transform={`translate(12 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
      </g>
      {series.map((s, k) => {
        const ok = s.points.filter((p) => p.ok);
        const d = ok.map((p, i) => `${i ? 'L' : 'M'}${X(p.x).toFixed(1)},${Y(p.y).toFixed(1)}`).join('');
        return (
          <g key={s.name}>
            {ok.length > 1 && <path d={d} fill="none" stroke={color(k)} strokeWidth={2} strokeLinejoin="round" />}
            {s.points.map((p, i) => (
              <circle key={i} cx={X(p.x)} cy={Y(p.y)} r={hover && hover.s === k && hover.i === i ? 5.5 : 4} fill={p.ok ? color(k) : 'var(--viz-surface)'} stroke={p.ok ? 'var(--viz-surface)' : color(k)} strokeWidth={p.ok ? 1.5 : 1.8} onMouseEnter={() => setHover({ s: k, i })} onMouseLeave={() => setHover(null)} />
            ))}
          </g>
        );
      })}
      {hover && (() => {
        const p = series[hover.s].points[hover.i];
        return (
          <foreignObject x={X(p.x) > left + pw * 0.6 ? X(p.x) - 156 : X(p.x) + 8} y={Math.max(0, Math.min(Y(p.y) - 24, height - 70))} width={150} height={64} pointerEvents="none">
            <div className="viz-tooltip">
              <div className="fw-semibold">{series[hover.s].name}, window at {tick(p.x)} s</div>
              <div>{yLabel}: {fmt(p.y, 4)}</div>
              <div>{p.ok ? 'acceptable' : 'not acceptable'}</div>
            </div>
          </foreignObject>
        );
      })()}
    </svg>
  );
}

export interface CaterpillarItem {
  name: string;
  value: number;
  se: number;
}

/**
 * Per-group random effects (BLUPs) ranked from lowest to highest with 95% intervals: a
 * caterpillar plot. One series in the reference blue; zero (the average group) in gray.
 * Hover shows the group.
 */
export function CaterpillarChart({ items, yLabel, label }: { items: CaterpillarItem[]; yLabel: string; label: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const width = 600;
  const height = 280;
  const left = 58;
  const right = 14;
  const top = 14;
  const bottom = 40;
  const pw = width - left - right;
  const ph = height - top - bottom;
  if (!items.length) return <p className="small text-body-secondary mb-0">No groups to plot.</p>;
  const sorted = [...items].sort((a, b) => a.value - b.value);
  let y0 = Math.min(0, ...sorted.map((d) => d.value - 1.96 * d.se));
  let y1 = Math.max(0, ...sorted.map((d) => d.value + 1.96 * d.se));
  if (y1 - y0 < 1e-12) {
    y0 -= 1;
    y1 += 1;
  }
  const pad = 0.05 * (y1 - y0);
  y0 -= pad;
  y1 += pad;
  const n = sorted.length;
  const X = (i: number) => left + ((i + 0.5) / n) * pw;
  const Y = (v: number) => top + (1 - (v - y0) / (y1 - y0)) * ph;
  const r = n > 120 ? 1.8 : n > 40 ? 2.6 : 3.5;
  const hit = Math.max(pw / n, 4);
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g className="viz-axis">
        {linearAxis(y0, y1).map((t) => (
          <g key={t}>
            <line x1={left} x2={left + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={left - 6} y={Y(t) + 4} textAnchor="end">{tick(t)}</text>
          </g>
        ))}
        <line x1={left} x2={left + pw} y1={Y(0)} y2={Y(0)} stroke={REF} strokeWidth={1.5} strokeDasharray="4 3" />
        <text x={left + pw / 2} y={height - 14} textAnchor="middle" className="viz-axis-title">Groups, ranked ({n})</text>
        <text transform={`translate(12 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
      </g>
      {sorted.map((d, i) => (
        <g key={d.name} opacity={hover !== null && hover !== i ? 0.45 : 1}>
          <line x1={X(i)} x2={X(i)} y1={Y(d.value - 1.96 * d.se)} y2={Y(d.value + 1.96 * d.se)} stroke={SERIES} strokeWidth={n > 120 ? 1 : 1.5} strokeLinecap="round" />
          <circle cx={X(i)} cy={Y(d.value)} r={hover === i ? r + 2 : r} fill={SERIES} stroke="var(--viz-surface)" strokeWidth={n > 120 ? 0.5 : 1} />
          <rect x={X(i) - hit / 2} y={top} width={hit} height={ph} fill="transparent" onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)} />
        </g>
      ))}
      {hover !== null && (() => {
        const d = sorted[hover];
        const x = X(hover);
        return (
          <foreignObject x={x > left + pw * 0.6 ? x - 166 : x + 8} y={Math.max(0, Math.min(Y(d.value) - 30, height - 74))} width={160} height={68} pointerEvents="none">
            <div className="viz-tooltip">
              <div className="fw-semibold">{d.name}</div>
              <div>{fmt(d.value, 4)} (95% {fmt(d.value - 1.96 * d.se, 4)} to {fmt(d.value + 1.96 * d.se, 4)})</div>
              <div>rank {hover + 1} of {n}</div>
            </div>
          </foreignObject>
        );
      })()}
    </svg>
  );
}

export interface GroupTrajectory {
  name: string;
  /** Observed values. */
  observed: [number, number][];
  /** Model fit (fixed plus the group's own effects), in x order. */
  fitted: [number, number][];
}

/**
 * Observed repeated measurements and each group's fitted line: a spaghetti plot. Every group is
 * drawn in the neutral gray; the hovered (or chosen) group is drawn in the series blue, so no
 * hue is spent on identity across many groups. Hover a line or point to pick a group.
 */
export function GroupTrajectoryChart({ groups, xLabel, yLabel, label }: { groups: GroupTrajectory[]; xLabel: string; yLabel: string; label: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const width = 600;
  const height = 300;
  const left = 58;
  const right = 14;
  const top = 30;
  const bottom = 40;
  const pw = width - left - right;
  const ph = height - top - bottom;
  const pts = groups.flatMap((g) => [...g.observed, ...g.fitted]);
  if (!pts.length) return <p className="small text-body-secondary mb-0">No values to plot.</p>;
  let x0 = Math.min(...pts.map((p) => p[0]));
  let x1 = Math.max(...pts.map((p) => p[0]));
  let y0 = Math.min(...pts.map((p) => p[1]));
  let y1 = Math.max(...pts.map((p) => p[1]));
  if (x1 - x0 < 1e-12) {
    x0 -= 1;
    x1 += 1;
  }
  if (y1 - y0 < 1e-12) {
    y0 -= 1;
    y1 += 1;
  }
  const pad = 0.06 * (y1 - y0);
  y0 -= pad;
  y1 += pad;
  const X = (v: number) => left + ((v - x0) / (x1 - x0)) * pw;
  const Y = (v: number) => top + (1 - (v - y0) / (y1 - y0)) * ph;
  const path = (p: [number, number][]) => p.map((q, i) => `${i ? 'L' : 'M'}${X(q[0]).toFixed(1)},${Y(q[1]).toFixed(1)}`).join('');
  const order = groups.map((_, i) => i).sort((a, b) => (a === hover ? 1 : b === hover ? -1 : 0));
  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      <g className="viz-label">
        <circle cx={left + 4} cy={12} r={3} fill="var(--viz-surface)" stroke="var(--viz-text)" strokeWidth={1.2} />
        <text x={left + 12} y={16}>observed</text>
        <line x1={left + 80} x2={left + 96} y1={12} y2={12} stroke="var(--viz-text)" strokeWidth={2} />
        <text x={left + 100} y={16}>fitted for the patient</text>
        <text x={left + pw} y={16} textAnchor="end">{hover !== null ? groups[hover].name : 'Hover a line to pick a patient'}</text>
      </g>
      <g className="viz-axis">
        {linearAxis(y0, y1).map((t) => (
          <g key={`y${t}`}>
            <line x1={left} x2={left + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={left - 6} y={Y(t) + 4} textAnchor="end">{tick(t)}</text>
          </g>
        ))}
        {linearAxis(x0, x1).filter((t) => t >= x0 && t <= x1).map((t) => (
          <text key={`x${t}`} x={X(t)} y={height - bottom + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <line x1={left} x2={left + pw} y1={top + ph} y2={top + ph} stroke="var(--viz-axis)" />
        <text x={left + pw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
        <text transform={`translate(12 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
      </g>
      {order.map((i) => {
        const g = groups[i];
        const on = hover === i;
        const c = on ? SERIES : REF;
        return (
          <g key={g.name} opacity={hover !== null && !on ? 0.5 : 1} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
            {g.fitted.length > 1 && <path d={path(g.fitted)} fill="none" stroke="transparent" strokeWidth={10} />}
            {g.fitted.length > 1 && <path d={path(g.fitted)} fill="none" stroke={c} strokeWidth={on ? 2.5 : 1.5} strokeLinejoin="round" />}
            {g.observed.map((p, k) => (
              <circle key={k} cx={X(p[0])} cy={Y(p[1])} r={on ? 3.5 : 2.5} fill="var(--viz-surface)" stroke={c} strokeWidth={1.2} />
            ))}
          </g>
        );
      })}
    </svg>
  );
}

const TIMELINE_RISK_FILL: Record<Risk, string> = {
  low: '#e6f5ec',
  low_medium: '#fef4d6',
  medium: '#fde3c2',
  high: '#fbd5d4',
};
const TIMELINE_RISK_STROKE: Record<Risk, string> = {
  low: '#2f9e5f',
  low_medium: '#d98a00',
  medium: '#e67300',
  high: '#d64541',
};
const TIMELINE_RISK_LABEL: Record<Risk, string> = {
  low: 'Low',
  low_medium: 'Low-Med',
  medium: 'Medium',
  high: 'High',
};
const EVENT_KIND_COLOR: Record<EventKind, string> = {
  event: '#d64541',
  intervention: '#257de0',
  state_change: '#6a4ce2',
};
const LANDMARK_STATUS_COLOR: Record<LandmarkStatus, string> = {
  at_risk_event: '#d64541',
  at_risk_event_free: '#2f9e5f',
  at_risk_censored: '#8796a8',
  event_before_landmark: '#d98a00',
  not_yet_observed: '#b0bac5',
  no_event_column: '#8796a8',
};

function nearestByTime<T extends { time_hours: number }>(items: T[], t: number): T | null {
  if (!items.length) return null;
  let best = items[0];
  let bestDist = Math.abs(best.time_hours - t);
  for (let i = 1; i < items.length; i++) {
    const d = Math.abs(items[i].time_hours - t);
    if (d < bestDist) {
      best = items[i];
      bestDist = d;
    }
  }
  return best;
}

/**
 * Stacked multi-lane clinical timeline for one patient sharing a single time x-axis:
 * NEWS2 risk strip, vital-sign small multiples, laboratory small multiples (each with its
 * own y-scale, shaded adult reference range, PELT change points and mean segments), and an
 * events/landmarks lane. Mouse hover drives a synchronized vertical crosshair across all lanes.
 */
export function PatientTimelineChart({
  result,
  window: timeWindow,
  visibleColumns,
  label,
}: {
  result: TimelineResult;
  window?: [number, number] | null;
  visibleColumns?: string[];
  label?: string;
}) {
  const [hoverHour, setHoverHour] = useState<number | null>(null);
  const [hoverY, setHoverY] = useState<number>(60);

  const rawMin = timeWindow ? timeWindow[0] : result.first_hours;
  const rawMax = timeWindow ? timeWindow[1] : result.last_hours;
  const tMin = Math.min(rawMin, rawMax);
  const tMax = Math.max(rawMin, rawMax) <= tMin ? tMin + 1 : Math.max(rawMin, rawMax);
  const span = tMax - tMin;

  const visibleSet = visibleColumns ? new Set(visibleColumns) : null;
  const allTracks = result.tracks.filter((tr) => (!visibleSet || visibleSet.has(tr.column)) && tr.points.length > 0);
  const vitalTracks = allTracks.filter((tr) => tr.role === 'vital');
  const labTracks = allTracks.filter((tr) => tr.role === 'lab');
  const orderedTracks: TimelineTrack[] = [...vitalTracks, ...labTracks];

  const ewsPoints = result.ews.filter((p) => p.time_hours >= tMin - 1e-9 && p.time_hours <= tMax + 1e-9);
  const hasEws = result.ews.length > 0;
  const visibleEvents = result.events.filter((e) => e.time_hours >= tMin - 1e-9 && e.time_hours <= tMax + 1e-9);
  const visibleLandmarks = result.landmarks.filter((lm) => lm.landmark_hours <= tMax && lm.landmark_hours + lm.horizon_hours >= tMin);
  const hasEventsLane = result.events.length > 0 || result.landmarks.length > 0;

  if (!hasEws && orderedTracks.length === 0 && !hasEventsLane) {
    return <p className="small text-body-secondary mb-0">No tracks, early-warning scores, or events to plot for this patient.</p>;
  }

  const width = 720;
  const left = 112;
  const right = 18;
  const top = 34;
  const bottom = 38;
  const pw = width - left - right;
  const laneGap = 12;
  const ewsH = 62;
  const trackH = 74;
  const eventsH = 56;

  // Compute vertical layout of every lane.
  let cursor = top;
  const ewsLane = hasEws ? { y: cursor, h: ewsH } : null;
  if (ewsLane) cursor += ewsH + laneGap;

  const trackLanes = orderedTracks.map((tr) => {
    const lane = { track: tr, y: cursor, h: trackH };
    cursor += trackH + laneGap;
    return lane;
  });

  const eventsLane = hasEventsLane ? { y: cursor, h: eventsH } : null;
  if (eventsLane) cursor += eventsH + laneGap;

  const plotBottom = cursor - laneGap;
  const height = plotBottom + bottom;

  const X = (h: number) => left + ((h - tMin) / span) * pw;
  const xTicks = linearAxis(tMin, tMax).filter((t) => t >= tMin - 1e-9 && t <= tMax + 1e-9);

  // Categorical palette assignments in fixed order, never cycled.
  const vitalColor = CATEGORICAL[0];
  const labColor = CATEGORICAL[2];
  const shiftColor = CATEGORICAL[6];

  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    if (r.width <= 0) return;
    const fx = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width));
    const fy = Math.max(0, Math.min(1, (e.clientY - r.top) / r.height));
    setHoverHour(tMin + fx * span);
    setHoverY(top + fy * (plotBottom - top));
  };

  const ewsMax = Math.max(10, (result.peak_news2 ?? 0) + 1);
  const nearestEws = hoverHour !== null && ewsPoints.length > 0 ? nearestByTime(ewsPoints, hoverHour) : null;
  const nearbyEvents = hoverHour !== null
    ? visibleEvents.filter((ev) => Math.abs(ev.time_hours - hoverHour) <= Math.max(span * 0.04, 0.5))
    : [];

  // Precompute lane scales so both rendering and hover overlay share exact coordinates.
  const laneModels = trackLanes.map(({ track, y, h }) => {
    const pts = track.points.filter((p) => p.time_hours >= tMin - 1e-9 && p.time_hours <= tMax + 1e-9);
    const ref = track.reference_range;
    const vals = pts.map((p) => p.value);
    if (ref) {
      vals.push(ref.low, ref.high);
    }
    let y0 = vals.length ? Math.min(...vals) : 0;
    let y1 = vals.length ? Math.max(...vals) : 1;
    if (y1 - y0 < 1e-9) {
      y0 -= 1;
      y1 += 1;
    }
    const pad = (y1 - y0) * 0.1;
    y0 -= pad;
    y1 += pad;
    const Y = (v: number) => y + 8 + (1 - (v - y0) / (y1 - y0)) * (h - 16);
    const nearest = hoverHour !== null && pts.length > 0 ? nearestByTime(pts, hoverHour) : null;
    const color = track.role === 'vital' ? vitalColor : labColor;
    return { track, y, h, pts, y0, y1, Y, nearest, color };
  });

  // Compute tooltip box height dynamically based on number of displayed rows.
  const tooltipLines = 1 + (nearestEws ? 1 : 0) + laneModels.filter((m) => m.nearest).length + Math.min(nearbyEvents.length, 3);
  const tooltipW = 204;
  const tooltipH = Math.min(plotBottom - top, 18 + tooltipLines * 14.5 + 10);

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      className="viz"
      role="img"
      aria-label={label ?? `Clinical timeline for patient ${result.patient_id}`}
    >
      {/* Top legend */}
      <g className="viz-label">
        <line x1={left} x2={left + 14} y1={13} y2={13} stroke={vitalColor} strokeWidth={2} />
        <text x={left + 18} y={17}>Vitals</text>

        <line x1={left + 64} x2={left + 78} y1={13} y2={13} stroke={labColor} strokeWidth={2} />
        <text x={left + 82} y={17}>Labs</text>

        <rect x={left + 122} y={8} width={12} height={10} rx={2} fill="#2f9e5f" fillOpacity={0.18} stroke="#2f9e5f" strokeOpacity={0.45} strokeWidth={0.8} />
        <text x={left + 138} y={17}>Ref. range</text>

        <circle cx={left + 206} cy={13} r={3.5} fill="var(--viz-surface)" stroke="#d64541" strokeWidth={1.8} />
        <text x={left + 214} y={17}>Out of range</text>

        <line x1={left + 292} x2={left + 306} y1={13} y2={13} stroke={shiftColor} strokeWidth={1.4} strokeDasharray="3 2" />
        <text x={left + 310} y={17}>PELT shift</text>

        <polygon points={`${left + 378},9 ${left + 382},13 ${left + 378},17 ${left + 374},13`} fill="#d64541" />
        <text x={left + 386} y={17}>Event</text>

        <rect x={left + 428} y={10} width={7} height={7} rx={1} fill="#257de0" />
        <text x={left + 439} y={17}>Intervention</text>
      </g>

      {/* Shared vertical time grid */}
      <g className="viz-axis">
        {xTicks.map((t) => (
          <line key={`xg-${t}`} x1={X(t)} x2={X(t)} y1={top} y2={plotBottom} className="viz-grid" />
        ))}
      </g>

      {/* Full-height event vertical guide lines spanning all lanes */}
      {visibleEvents.map((ev, i) => {
        const ex = X(ev.time_hours);
        const col = EVENT_KIND_COLOR[ev.kind];
        return (
          <line
            key={`evg-${i}`}
            x1={ex}
            x2={ex}
            y1={top}
            y2={plotBottom}
            stroke={col}
            strokeOpacity={ev.kind === 'event' ? 0.45 : 0.25}
            strokeWidth={ev.kind === 'event' ? 1.2 : 0.9}
            strokeDasharray={ev.kind === 'event' ? '4 2' : '2 3'}
          />
        );
      })}

      {/* Lane 1: NEWS2 Risk Band Strip */}
      {ewsLane && (() => {
        const { y, h } = ewsLane;
        const Y = (v: number) => y + 8 + (1 - v / ewsMax) * (h - 16);
        const scored = ewsPoints.filter((p) => p.news2 !== null && p.news2 !== undefined);
        const pathD = scored.map((p, i) => `${i ? 'L' : 'M'}${X(p.time_hours).toFixed(1)},${Y(p.news2!).toFixed(1)}`).join('');
        let lastLabelX = -1e9;
        return (
          <g>
            <rect x={left} y={y} width={pw} height={h} rx={4} fill="#fafbfd" stroke="var(--bs-border-color, #e2e7ef)" strokeWidth={0.8} />
            {/* Risk band cells */}
            {ewsPoints.map((p, i) => {
              const xStart = i === 0 ? left : X((ewsPoints[i - 1].time_hours + p.time_hours) / 2);
              const xEnd = i === ewsPoints.length - 1 ? left + pw : X((p.time_hours + ewsPoints[i + 1].time_hours) / 2);
              const cx0 = Math.max(left, Math.min(left + pw, xStart));
              const cx1 = Math.max(cx0, Math.min(left + pw, xEnd));
              const fill = p.risk ? TIMELINE_RISK_FILL[p.risk] : '#f1f3f6';
              return <rect key={`eb-${i}`} x={cx0} y={y + 1} width={Math.max(1, cx1 - cx0)} height={h - 2} fill={fill} fillOpacity={0.72} />;
            })}
            {/* Lane label & y-axis ticks */}
            <text x={left - 8} y={y + 24} textAnchor="end" className="viz-label" style={{ fontWeight: 600 }}>NEWS2</text>
            <text x={left - 8} y={y + 37} textAnchor="end" className="viz-axis">
              {result.peak_news2 !== null && result.peak_news2 !== undefined ? `peak ${result.peak_news2}` : 'risk strip'}
            </text>
            <text x={left - 8} y={y + 13} textAnchor="end" className="viz-axis">{ewsMax}</text>
            <text x={left - 8} y={y + h - 4} textAnchor="end" className="viz-axis">0</text>
            {/* NEWS2 score polyline + dots */}
            {scored.length > 1 && <path d={pathD} fill="none" stroke="#1f2d3d" strokeWidth={1.6} strokeLinejoin="round" />}
            {scored.map((p, i) => {
              const cx = X(p.time_hours);
              const cy = Y(p.news2!);
              const col = p.risk ? TIMELINE_RISK_STROKE[p.risk] : '#5b6b7c';
              const showScore = cx - lastLabelX >= 20;
              if (showScore) lastLabelX = cx;
              return (
                <g key={`ep-${i}`}>
                  {p.any_red_score && <circle cx={cx} cy={cy} r={5.5} fill="none" stroke="#d64541" strokeWidth={1.4} />}
                  <circle cx={cx} cy={cy} r={3} fill={col} stroke="var(--viz-surface)" strokeWidth={1} />
                  {showScore && (
                    <text x={cx} y={Math.max(y + 11, cy - 6)} textAnchor="middle" className="viz-axis" style={{ fill: '#191919', fontWeight: 600 }}>
                      {p.news2}
                    </text>
                  )}
                </g>
              );
            })}
            {/* Active hovered NEWS2 dot */}
            {nearestEws && nearestEws.news2 !== null && nearestEws.news2 !== undefined && (
              <circle cx={X(nearestEws.time_hours)} cy={Y(nearestEws.news2)} r={5.5} fill={nearestEws.risk ? TIMELINE_RISK_STROKE[nearestEws.risk] : '#1f2d3d'} stroke="var(--viz-surface)" strokeWidth={2} />
            )}
          </g>
        );
      })()}

      {/* Lanes 2 & 3: Vitals and Labs small multiples */}
      {laneModels.map(({ track, y, h, pts, y0, y1, Y, nearest, color }) => {
        const ref = track.reference_range;
        const pathD = pts.map((p, i) => `${i ? 'L' : 'M'}${X(p.time_hours).toFixed(1)},${Y(p.value).toFixed(1)}`).join('');
        const shortName = track.column.length > 14 ? `${track.column.slice(0, 13)}…` : track.column;
        const refTop = ref ? Math.max(y + 2, Math.min(y + h - 2, Y(ref.high))) : null;
        const refBot = ref ? Math.max(y + 2, Math.min(y + h - 2, Y(ref.low))) : null;
        return (
          <g key={track.column}>
            <rect x={left} y={y} width={pw} height={h} rx={4} fill="#ffffff" stroke="var(--bs-border-color, #e2e7ef)" strokeWidth={0.8} />
            {/* Shaded reference range band */}
            {ref && refTop !== null && refBot !== null && refBot > refTop && (
              <g>
                <rect x={left + 1} y={refTop} width={pw - 2} height={refBot - refTop} fill="#2f9e5f" fillOpacity={0.09} />
                <line x1={left} x2={left + pw} y1={refTop} y2={refTop} stroke="#2f9e5f" strokeOpacity={0.35} strokeDasharray="3 3" strokeWidth={0.8} />
                <line x1={left} x2={left + pw} y1={refBot} y2={refBot} stroke="#2f9e5f" strokeOpacity={0.35} strokeDasharray="3 3" strokeWidth={0.8} />
              </g>
            )}
            {/* Subtle horizontal mean segments */}
            {track.segments.map((seg, i) => {
              const sx0 = Math.max(left, X(Math.max(tMin, seg.start_hours)));
              const sx1 = Math.min(left + pw, X(Math.min(tMax, seg.end_hours)));
              if (sx1 <= sx0) return null;
              const sy = Y(seg.mean);
              return (
                <line key={`seg-${i}`} x1={sx0} x2={sx1} y1={sy} y2={sy} stroke={color} strokeOpacity={0.35} strokeWidth={1.4} strokeDasharray="4 2" />
              );
            })}
            {/* PELT change points */}
            {track.change_points_hours
              .filter((cp) => cp >= tMin && cp <= tMax)
              .map((cp, i) => {
                const cx = X(cp);
                return (
                  <g key={`cp-${i}`}>
                    <line x1={cx} x2={cx} y1={y + 1} y2={y + h - 1} stroke={shiftColor} strokeDasharray="3 2" strokeWidth={1.1} strokeOpacity={0.75} />
                    <polygon points={`${cx},${y + 2} ${cx + 3},${y + 6} ${cx},${y + 10} ${cx - 3},${y + 6}`} fill={shiftColor} />
                  </g>
                );
              })}
            {/* Lane title, unit & min/max ticks */}
            <text x={left - 8} y={y + 29} textAnchor="end" className="viz-label" style={{ fontWeight: 600 }}>{shortName}</text>
            <text x={left - 8} y={y + 42} textAnchor="end" className="viz-axis">
              {ref?.unit ? ref.unit : track.role === 'vital' ? 'vital' : 'lab'}
            </text>
            <text x={left - 8} y={y + 12} textAnchor="end" className="viz-axis">{tick(y1)}</text>
            <text x={left - 8} y={y + h - 4} textAnchor="end" className="viz-axis">{tick(y0)}</text>
            {/* Solid data line */}
            {pts.length > 1 && <path d={pathD} fill="none" stroke={color} strokeWidth={1.8} strokeLinejoin="round" />}
            {/* Data points with out-of-range highlight rings */}
            {pts.map((p, i) => {
              const cx = X(p.time_hours);
              const cy = Y(p.value);
              const isHigh = p.flag === 'high';
              const isLow = p.flag === 'low';
              return (
                <g key={`pt-${i}`}>
                  {(isHigh || isLow) && (
                    <circle cx={cx} cy={cy} r={5} fill="none" stroke={isHigh ? '#d64541' : '#d98a00'} strokeWidth={1.6} />
                  )}
                  <circle cx={cx} cy={cy} r={pts.length > 40 ? 2 : 2.8} fill={isHigh ? '#d64541' : isLow ? '#d98a00' : color} stroke="var(--viz-surface)" strokeWidth={0.8} />
                </g>
              );
            })}
            {/* Highlighted dot for synchronized crosshair */}
            {nearest && (
              <circle
                cx={X(nearest.time_hours)}
                cy={Y(nearest.value)}
                r={5.2}
                fill={nearest.flag === 'high' ? '#d64541' : nearest.flag === 'low' ? '#d98a00' : color}
                stroke="var(--viz-surface)"
                strokeWidth={2}
              />
            )}
          </g>
        );
      })}

      {/* Lane 4: Events & Landmarks */}
      {eventsLane && (() => {
        const { y, h } = eventsLane;
        const evY = y + 18;
        const lmY = y + 40;
        let lastEvLabelX = -1e9;
        return (
          <g>
            <rect x={left} y={y} width={pw} height={h} rx={4} fill="#fafbfd" stroke="var(--bs-border-color, #e2e7ef)" strokeWidth={0.8} />
            <text x={left - 8} y={y + 22} textAnchor="end" className="viz-label" style={{ fontWeight: 600 }}>Events</text>
            <text x={left - 8} y={y + 38} textAnchor="end" className="viz-axis">&amp; landmarks</text>

            {/* Landmark horizon spans */}
            {visibleLandmarks.map((lm, i) => {
              const x0 = Math.max(left, X(Math.max(tMin, lm.landmark_hours)));
              const x1 = Math.min(left + pw, X(Math.min(tMax, lm.landmark_hours + lm.horizon_hours)));
              const col = LANDMARK_STATUS_COLOR[lm.status];
              return (
                <g key={`lm-${i}`}>
                  <line x1={x0} x2={Math.max(x0 + 2, x1)} y1={lmY} y2={lmY} stroke={col} strokeWidth={4} strokeOpacity={0.3} strokeLinecap="round" />
                  <line x1={x0} x2={x0} y1={lmY - 6} y2={lmY + 6} stroke={col} strokeWidth={2} />
                  <text x={x0 + 3} y={lmY - 4} className="viz-axis" style={{ fill: col }}>L{tick(lm.landmark_hours)}h</text>
                </g>
              );
            })}

            {/* Event markers */}
            {visibleEvents.map((ev, i) => {
              const cx = X(ev.time_hours);
              const col = EVENT_KIND_COLOR[ev.kind];
              const showLabel = cx - lastEvLabelX >= 82;
              if (showLabel) lastEvLabelX = cx;
              const shortLbl = ev.label.length > 14 ? `${ev.label.slice(0, 13)}…` : ev.label;
              return (
                <g key={`ev-${i}`}>
                  {ev.kind === 'event' ? (
                    <polygon points={`${cx},${evY - 5} ${cx + 5},${evY} ${cx},${evY + 5} ${cx - 5},${evY}`} fill={col} stroke="var(--viz-surface)" strokeWidth={1} />
                  ) : ev.kind === 'intervention' ? (
                    <rect x={cx - 4} y={evY - 4} width={8} height={8} rx={1.5} fill={col} stroke="var(--viz-surface)" strokeWidth={1} />
                  ) : (
                    <circle cx={cx} cy={evY} r={4} fill={col} stroke="var(--viz-surface)" strokeWidth={1} />
                  )}
                  {showLabel && (
                    <text
                      x={cx > left + pw - 64 ? cx - 4 : cx}
                      y={evY - 7}
                      textAnchor={cx > left + pw - 64 ? 'end' : 'start'}
                      className="viz-axis"
                      style={{ fill: col }}
                    >
                      {shortLbl}
                    </text>
                  )}
                </g>
              );
            })}
          </g>
        );
      })()}

      {/* Shared bottom x-axis */}
      <g className="viz-axis">
        <line x1={left} x2={left + pw} y1={plotBottom} y2={plotBottom} stroke="var(--viz-axis)" />
        {xTicks.map((t) => (
          <g key={`xt-${t}`}>
            <line x1={X(t)} x2={X(t)} y1={plotBottom} y2={plotBottom + 4} stroke="var(--viz-axis)" />
            <text x={X(t)} y={plotBottom + 16} textAnchor="middle">{tick(t)} h</text>
          </g>
        ))}
        <text x={left + pw / 2} y={height - 4} textAnchor="middle" className="viz-axis-title">
          Time (hours)
        </text>
      </g>

      {/* Synchronized full-height crosshair and unified foreignObject tooltip */}
      {hoverHour !== null && (() => {
        const cx = X(hoverHour);
        const placeLeft = cx > left + pw * 0.58;
        const tx = placeLeft ? Math.max(left + 4, cx - tooltipW - 10) : Math.min(left + pw - tooltipW - 4, cx + 10);
        const ty = Math.max(top + 2, Math.min(hoverY - tooltipH / 2, plotBottom - tooltipH - 2));
        return (
          <g pointerEvents="none">
            <line x1={cx} x2={cx} y1={top} y2={plotBottom} className="viz-crosshair" />
            <foreignObject x={tx} y={ty} width={tooltipW} height={tooltipH} pointerEvents="none">
              <div className="viz-tooltip">
                <div className="fw-semibold">
                  t = {hoverHour.toFixed(1)} h
                  {nearestEws?.timestamp ? ` · ${nearestEws.timestamp}` : ''}
                </div>
                {nearestEws && (
                  <div>
                    NEWS2: <b>{nearestEws.news2 ?? '—'}</b>
                    {nearestEws.risk ? ` (${TIMELINE_RISK_LABEL[nearestEws.risk]})` : ''}
                    {nearestEws.qsofa !== null && nearestEws.qsofa !== undefined ? ` · qSOFA ${nearestEws.qsofa}` : ''}
                  </div>
                )}
                {laneModels.map((m) => {
                  if (!m.nearest) return null;
                  const flagTag = m.nearest.flag === 'high' ? ' HIGH' : m.nearest.flag === 'low' ? ' LOW' : '';
                  const flagColor = m.nearest.flag === 'high' ? '#d64541' : m.nearest.flag === 'low' ? '#d98a00' : undefined;
                  return (
                    <div key={m.track.column}>
                      <span>{m.track.column}: </span>
                      <b>{fmt(m.nearest.value, 3)}</b>
                      {m.track.reference_range?.unit ? ` ${m.track.reference_range.unit}` : ''}
                      {flagTag && <span style={{ color: flagColor, fontWeight: 700 }}>{flagTag}</span>}
                    </div>
                  );
                })}
                {nearbyEvents.slice(0, 3).map((ev, i) => (
                  <div key={`tev-${i}`} style={{ color: EVENT_KIND_COLOR[ev.kind], fontWeight: 600 }}>
                    ● {ev.label} ({ev.time_hours.toFixed(1)} h)
                  </div>
                ))}
              </div>
            </foreignObject>
          </g>
        );
      })()}

      {/* Transparent interaction overlay for smooth synchronized hover across all lanes */}
      <rect
        x={left}
        y={top}
        width={pw}
        height={Math.max(1, plotBottom - top)}
        fill="transparent"
        onMouseMove={onMove}
        onMouseLeave={() => setHoverHour(null)}
      />
    </svg>
  );
}

const AUTOML_FAMILY_ORDER = [
  'Logistic regression',
  'Elastic net',
  'Decision tree',
  'Random forest',
  'Gradient boosting',
  'Neural network',
] as const;

const AUTOML_FAMILY_COLORS: Record<string, string> = {
  'Logistic regression': CATEGORICAL[0],
  'Elastic net': CATEGORICAL[1],
  'Decision tree': CATEGORICAL[2],
  'Random forest': CATEGORICAL[3],
  'Gradient boosting': CATEGORICAL[4],
  'Neural network': CATEGORICAL[6],
};

function automlFamilyColor(family: string): string {
  return AUTOML_FAMILY_COLORS[family] ?? CATEGORICAL[5];
}

/**
 * Ranked Clinical AutoML leaderboard chart: candidates on the y-axis, horizontal CV AUROC ± SD
 * error bars, held-out test AUROC diamond markers, fixed CATEGORICAL family colours, legend, and
 * foreignObject hover tooltip.
 */
export function AutoMlLeaderboardChart({
  candidates,
  recommendedIndex = 0,
  label = 'Clinical AutoML candidate leaderboard',
}: {
  candidates: CandidateResult[];
  recommendedIndex?: number;
  label?: string;
}) {
  const [hover, setHover] = useState<number | null>(null);

  if (!candidates.length) {
    return <p className="small text-body-secondary mb-0">No candidates to plot.</p>;
  }

  const width = 680;
  const left = 196;
  const right = 92;
  const rowH = 30;

  // Present families in canonical order for a compact legend.
  const presentSet = new Set(candidates.map((c) => c.family));
  const families: string[] = [
    ...AUTOML_FAMILY_ORDER.filter((f) => presentSet.has(f)),
    ...Array.from(presentSet).filter((f) => !(AUTOML_FAMILY_ORDER as readonly string[]).includes(f)),
  ];

  // Lay out family legend items cleanly across 1 or 2 rows.
  const legendItems: { family: string; x: number; y: number }[] = [];
  let lx = left;
  let ly = 30;
  for (const fam of families) {
    const itemW = 16 + fam.length * 6.0 + 14;
    if (lx > left && lx + itemW > width - 12) {
      lx = left;
      ly += 16;
    }
    legendItems.push({ family: fam, x: lx, y: ly });
    lx += itemW;
  }

  const top = ly + 18;
  const bottom = 42;
  const pw = width - left - right;
  const ph = candidates.length * rowH;
  const height = top + ph + bottom;

  // Compute x-axis range spanning all CV ± SD bounds and test AUROC points.
  const vals: number[] = [];
  for (const c of candidates) {
    if (Number.isFinite(c.cv_auroc)) {
      const sd = Number.isFinite(c.cv_auroc_sd) ? c.cv_auroc_sd : 0;
      vals.push(Math.max(0, c.cv_auroc - sd), Math.min(1, c.cv_auroc + sd));
    }
    if (Number.isFinite(c.test_auroc)) {
      vals.push(Math.max(0, Math.min(1, c.test_auroc)));
    }
  }
  const rawMin = vals.length ? Math.min(...vals) : 0.5;
  const rawMax = vals.length ? Math.max(...vals) : 1.0;
  let xMin = Math.max(0, Math.floor((rawMin - 0.03) * 20) / 20);
  let xMax = Math.min(1, Math.ceil((rawMax + 0.02) * 20) / 20);
  if (xMax - xMin < 0.15) {
    const mid = (xMin + xMax) / 2;
    xMin = Math.max(0, Number((mid - 0.08).toFixed(2)));
    xMax = Math.min(1, Number((mid + 0.08).toFixed(2)));
    if (xMax - xMin < 0.1) {
      xMin = Math.max(0, xMax - 0.15);
    }
  }

  const X = (v: number) => left + ((Math.max(xMin, Math.min(xMax, v)) - xMin) / (xMax - xMin)) * pw;
  const Y = (i: number) => top + (i + 0.5) * rowH;
  const xTicks = linearAxis(xMin, xMax).filter((t) => t >= xMin - 1e-9 && t <= xMax + 1e-9);

  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      {/* Marker legend (row 1) */}
      <g className="viz-label">
        <line x1={left} x2={left + 16} y1={13} y2={13} stroke="var(--viz-text)" strokeWidth={2} />
        <circle cx={left + 8} cy={13} r={4} fill="var(--viz-text)" stroke="var(--viz-surface)" strokeWidth={1.2} />
        <text x={left + 22} y={17}>CV AUROC ± SD</text>

        <polygon
          points={`${left + 128},8.5 ${left + 132.5},13 ${left + 128},17.5 ${left + 123.5},13`}
          fill="var(--viz-surface)"
          stroke="var(--viz-text)"
          strokeWidth={1.6}
        />
        <text x={left + 138} y={17}>Held-out test AUROC</text>
      </g>

      {/* Family colour legend */}
      <g className="viz-label">
        {legendItems.map((it) => (
          <g key={it.family}>
            <rect x={it.x} y={it.y - 8} width={10} height={10} rx={2} fill={automlFamilyColor(it.family)} />
            <text x={it.x + 14} y={it.y}>{it.family}</text>
          </g>
        ))}
      </g>

      {/* Grid & x-axis */}
      <g className="viz-axis">
        {xTicks.map((t) => (
          <g key={`ax-${t}`}>
            <line x1={X(t)} x2={X(t)} y1={top - 4} y2={top + ph} className="viz-grid" />
            <text x={X(t)} y={top + ph + 16} textAnchor="middle">{t.toFixed(2)}</text>
          </g>
        ))}
        {xMin <= 0.5 && xMax >= 0.5 && (
          <line x1={X(0.5)} x2={X(0.5)} y1={top - 4} y2={top + ph} stroke={REF} strokeWidth={1.2} strokeDasharray="4 3" />
        )}
        <line x1={left} x2={left + pw} y1={top + ph} y2={top + ph} stroke="var(--viz-axis)" />
        <text x={left + pw / 2} y={height - 6} textAnchor="middle" className="viz-axis-title">
          AUROC (cross-validated mean ± SD and held-out test)
        </text>
      </g>

      {/* Ranked candidate rows */}
      {candidates.map((c, i) => {
        const cy = Y(i);
        const col = automlFamilyColor(c.family);
        const isTop = i === recommendedIndex;
        const lo = Math.max(0, c.cv_auroc - c.cv_auroc_sd);
        const hi = Math.min(1, c.cv_auroc + c.cv_auroc_sd);
        const xLo = X(lo);
        const xHi = X(hi);
        const xCv = X(c.cv_auroc);
        const xTest = X(c.test_auroc);
        const shortName = c.name.length > 26 ? `${c.name.slice(0, 25)}…` : c.name;
        const dimmed = hover !== null && hover !== i;
        return (
          <g
            key={`${c.rank}-${c.name}`}
            opacity={dimmed ? 0.45 : 1}
            onMouseEnter={() => setHover(i)}
            onMouseLeave={() => setHover(null)}
          >
            {/* Subtle row highlight for top-ranked candidate or hovered row */}
            {(isTop || hover === i) && (
              <rect
                x={4}
                y={cy - rowH / 2 + 2}
                width={width - 8}
                height={rowH - 4}
                rx={4}
                fill={isTop ? col : 'var(--viz-text)'}
                fillOpacity={hover === i ? 0.08 : 0.06}
              />
            )}
            {/* Candidate rank & name */}
            <text
              x={left - 8}
              y={cy + 4}
              textAnchor="end"
              className="viz-label"
              fontWeight={isTop ? 700 : 400}
            >
              #{c.rank} {shortName}
            </text>

            {/* Horizontal CV AUROC ± SD error bar with caps */}
            <line x1={xLo} x2={xHi} y1={cy} y2={cy} stroke={col} strokeWidth={2.2} strokeLinecap="round" />
            <line x1={xLo} x2={xLo} y1={cy - 4.5} y2={cy + 4.5} stroke={col} strokeWidth={1.6} />
            <line x1={xHi} x2={xHi} y1={cy - 4.5} y2={cy + 4.5} stroke={col} strokeWidth={1.6} />

            {/* CV AUROC circle marker */}
            <circle
              cx={xCv}
              cy={cy}
              r={hover === i ? 5.5 : 4.5}
              fill={col}
              stroke="var(--viz-surface)"
              strokeWidth={1.5}
            />

            {/* Held-out test AUROC diamond marker */}
            {Number.isFinite(c.test_auroc) && (
              <polygon
                points={`${xTest},${cy - 5} ${xTest + 5},${cy} ${xTest},${cy + 5} ${xTest - 5},${cy}`}
                fill="var(--viz-surface)"
                stroke={col}
                strokeWidth={1.8}
              />
            )}

            {/* Right-side numeric summary */}
            <text x={left + pw + 8} y={cy + 4} className="viz-axis" fontWeight={isTop ? 600 : 400}>
              {fmt(c.cv_auroc, 3)} ± {fmt(c.cv_auroc_sd, 3)}
            </text>

            {/* Full-row transparent hit target */}
            <rect x={4} y={cy - rowH / 2} width={width - 8} height={rowH} fill="transparent" />
          </g>
        );
      })}

      {/* Hover tooltip */}
      {hover !== null && (() => {
        const c = candidates[hover];
        const cy = Y(hover);
        const anchorX = X(c.cv_auroc);
        const tipW = 216;
        const tipH = 114;
        const placeLeft = anchorX > left + pw * 0.52;
        const tx = placeLeft ? Math.max(left + 4, anchorX - tipW - 12) : Math.min(width - tipW - 6, anchorX + 12);
        const ty = Math.max(top, Math.min(cy - tipH / 2, top + ph - tipH));
        return (
          <foreignObject x={tx} y={ty} width={tipW} height={tipH} pointerEvents="none">
            <div className="viz-tooltip">
              <div className="fw-semibold">#{c.rank} {c.name}</div>
              <div>CV AUROC: <b>{fmt(c.cv_auroc, 3)} ± {fmt(c.cv_auroc_sd, 3)}</b></div>
              <div>Test AUROC: <b>{fmt(c.test_auroc, 3)}</b></div>
              <div>Brier: <b>{fmt(c.cv_brier, 3)}</b> · ECE: <b>{fmt(c.cv_ece, 3)}</b></div>
              <div>Cal slope: <b>{fmt(c.cv_cal_slope, 2)}</b> · Gap: <b>{c.fairness_max_auroc_gap !== null && c.fairness_max_auroc_gap !== undefined ? fmt(c.fairness_max_auroc_gap, 3) : '—'}</b></div>
              <div>Objective score: <b>{fmt(c.objective_score, 3)}</b></div>
            </div>
          </foreignObject>
        );
      })()}
    </svg>
  );
}

/**
 * Clinical Imaging viewer (ADR 0020): renders a 2D single-channel grayscale clinical image
 * as crisp SVG pixel cells with an optional dashed ROI overlay and interactive pixel inspection.
 */
export function ClinicalImageView({ image, analysis }: { image: ClinicalImage; analysis: ImageAnalysis }) {
  const [hover, setHover] = useState<{ x: number; y: number } | null>(null);

  const imgW = Math.max(1, image.width);
  const imgH = Math.max(1, image.height);
  const padL = 24;
  const padR = 24;
  const padT = 22;
  const padB = 42;
  const canvasMax = 288;
  const scale = Math.min(canvasMax / imgW, canvasMax / imgH);
  const drawW = imgW * scale;
  const drawH = imgH * scale;
  const width = Math.round(padL + drawW + padR);
  const height = Math.round(padT + drawH + padB);

  let minV = Infinity;
  let maxV = -Infinity;
  for (let i = 0; i < image.pixels.length; i++) {
    const v = image.pixels[i];
    if (v < minV) minV = v;
    if (v > maxV) maxV = v;
  }
  if (!Number.isFinite(minV) || !Number.isFinite(maxV)) {
    minV = 0;
    maxV = 1;
  }
  const unitScale = minV >= -1e-6 && maxV <= 1 + 1e-6;
  const lo = unitScale ? 0 : minV;
  const hi = unitScale ? 1 : maxV;
  const range = hi - lo;

  const grayFill = (v: number) => {
    const t = range > 1e-12 ? Math.max(0, Math.min(1, (v - lo) / range)) : 0.5;
    const g = Math.round(t * 255);
    return `rgb(${g},${g},${g})`;
  };

  const roi = image.roi ?? analysis.roi ?? null;
  const roiColor = analysis.qc.status === 'fail' ? '#f59e0b' : '#06b6d4';

  const isInsideRoi = (x: number, y: number) =>
    roi !== null && x >= roi.x && x < roi.x + roi.width && y >= roi.y && y < roi.y + roi.height;

  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const px = Math.floor(((e.clientX - rect.left) / rect.width) * imgW);
    const py = Math.floor(((e.clientY - rect.top) / rect.height) * imgH);
    setHover({
      x: Math.max(0, Math.min(imgW - 1, px)),
      y: Math.max(0, Math.min(imgH - 1, py)),
    });
  };

  const hoverVal = hover ? image.pixels[hover.y * imgW + hover.x] : null;
  const hoverInRoi = hover ? isInsideRoi(hover.x, hover.y) : false;

  const barY = padT + drawH + 14;
  const barH = 8;

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      className="viz"
      role="img"
      aria-label={`Clinical image ${image.id} (${image.modality}, ${imgW} by ${imgH} pixels)`}
    >
      {/* Top metadata header */}
      <text x={padL} y={14} className="viz-label" fontWeight={600}>
        {image.id} · {image.modality}
        {image.label ? ` (${image.label})` : ''}
      </text>
      <text x={padL + drawW} y={14} textAnchor="end" className="viz-axis">
        {imgW}×{imgH} · {fmt(image.pixel_spacing_mm[0], 2)}×{fmt(image.pixel_spacing_mm[1], 2)} mm
      </text>

      {/* Dark backing frame */}
      <rect x={padL - 1} y={padT - 1} width={drawW + 2} height={drawH + 2} fill="#000000" stroke="var(--viz-axis)" strokeWidth={1} />

      {/* Crisp grayscale pixel cells */}
      <g shapeRendering="crispEdges">
        {image.pixels.map((val, idx) => {
          const x = idx % imgW;
          const y = Math.floor(idx / imgW);
          return (
            <rect
              key={idx}
              x={padL + x * scale}
              y={padT + y * scale}
              width={scale + 0.15}
              height={scale + 0.15}
              fill={grayFill(val)}
            />
          );
        })}
      </g>

      {/* Optional ROI box overlay */}
      {roi && (
        <g pointerEvents="none">
          <rect
            x={padL + roi.x * scale}
            y={padT + roi.y * scale}
            width={roi.width * scale}
            height={roi.height * scale}
            fill="none"
            stroke="#000000"
            strokeOpacity={0.55}
            strokeWidth={3}
          />
          <rect
            x={padL + roi.x * scale}
            y={padT + roi.y * scale}
            width={roi.width * scale}
            height={roi.height * scale}
            fill="none"
            stroke={roiColor}
            strokeWidth={1.8}
            strokeDasharray="5 3"
          />
          <text
            x={padL + roi.x * scale + 3}
            y={Math.max(padT + 10, padT + roi.y * scale - 4)}
            fill={roiColor}
            fontSize={10}
            fontWeight={700}
          >
            ROI
          </text>
        </g>
      )}

      {/* Hovered pixel highlight */}
      {hover && (
        <rect
          x={padL + hover.x * scale}
          y={padT + hover.y * scale}
          width={scale}
          height={scale}
          fill="none"
          stroke="#f59e0b"
          strokeWidth={1.5}
          pointerEvents="none"
        />
      )}

      {/* Grayscale intensity legend */}
      <defs>
        <linearGradient id={`img-gray-${image.id.replace(/[^a-zA-Z0-9_-]/g, '_')}`} x1="0" x2="1">
          <stop offset="0%" stopColor="#000000" />
          <stop offset="100%" stopColor="#ffffff" />
        </linearGradient>
      </defs>
      <rect
        x={padL}
        y={barY}
        width={drawW}
        height={barH}
        rx={2}
        fill={`url(#img-gray-${image.id.replace(/[^a-zA-Z0-9_-]/g, '_')})`}
        stroke="var(--viz-axis)"
        strokeWidth={0.6}
      />
      <g className="viz-axis">
        <text x={padL} y={barY + barH + 12} textAnchor="start">{fmt(lo, 2)}</text>
        <text x={padL + drawW / 2} y={barY + barH + 12} textAnchor="middle">Intensity</text>
        <text x={padL + drawW} y={barY + barH + 12} textAnchor="end">{fmt(hi, 2)}</text>
      </g>

      {/* Transparent interactive overlay */}
      <rect
        x={padL}
        y={padT}
        width={drawW}
        height={drawH}
        fill="transparent"
        style={{ cursor: 'crosshair' }}
        onMouseMove={onMove}
        onMouseLeave={() => setHover(null)}
      />

      {/* Hover pixel tooltip */}
      {hover && hoverVal !== null && (() => {
        const px = padL + (hover.x + 0.5) * scale;
        const py = padT + (hover.y + 0.5) * scale;
        const tipW = 152;
        const tipH = 66;
        const placeLeft = px > padL + drawW * 0.52;
        const tx = placeLeft ? Math.max(4, px - tipW - 10) : Math.min(width - tipW - 4, px + 10);
        const ty = Math.max(padT, Math.min(py - tipH / 2, padT + drawH - tipH));
        return (
          <foreignObject x={tx} y={ty} width={tipW} height={tipH} pointerEvents="none">
            <div className="viz-tooltip">
              <div>Pixel <b>({hover.x}, {hover.y})</b></div>
              <div>Intensity: <b>{fmt(hoverVal, 4)}</b></div>
              <div>{roi ? (hoverInRoi ? 'Inside ROI' : 'Outside ROI') : 'Full image'}</div>
            </div>
          </foreignObject>
        );
      })()}
    </svg>
  );
}

/**
 * First-order intensity histogram chart (ADR 0020): renders equal-width intensity bins
 * with vertical mean and median markers and an interactive bin hover tooltip.
 */
export function IntensityHistogramChart({
  bins,
  mean,
  median,
}: {
  bins: HistogramBin[];
  mean: number;
  median: number;
}) {
  const [hover, setHover] = useState<number | null>(null);
  if (bins.length === 0) return null;

  const width = 380;
  const height = 276;
  const left = 46;
  const right = 16;
  const top = 30;
  const bottom = 42;
  const pw = width - left - right;
  const ph = height - top - bottom;

  const minX = bins[0].low;
  const maxX = bins[bins.length - 1].high;
  const spanX = maxX - minX > 1e-12 ? maxX - minX : 1;
  const maxCount = Math.max(1, ...bins.map((b) => b.count));

  const X = (v: number) => left + (Math.max(0, Math.min(1, (v - minX) / spanX))) * pw;
  const Y = (c: number) => top + (1 - c / maxCount) * ph;

  const yTicks = linearAxis(0, maxCount).filter((t) => t >= 0 && t <= maxCount * 1.0001);
  const xTicks = linearAxis(minX, maxX).filter((t) => t >= minX - 1e-9 && t <= maxX + 1e-9);
  const meanX = X(mean);
  const medianX = X(median);
  const bw = pw / bins.length;

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      className="viz"
      role="img"
      aria-label="ROI intensity histogram with mean and median markers"
    >
      {/* Legend */}
      <g className="viz-label">
        <line x1={left} x2={left + 16} y1={13} y2={13} stroke="#f47230" strokeWidth={2} />
        <text x={left + 20} y={17}>Mean ({fmt(mean, 3)})</text>
        <line x1={left + 128} x2={left + 144} y1={13} y2={13} stroke="#00b894" strokeWidth={2} strokeDasharray="4 3" />
        <text x={left + 148} y={17}>Median ({fmt(median, 3)})</text>
      </g>

      {/* Grid & axes */}
      <g className="viz-axis">
        {yTicks.map((t) => (
          <g key={`y-${t}`}>
            <line x1={left} x2={left + pw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={left - 6} y={Y(t) + 4} textAnchor="end">{Math.round(t)}</text>
          </g>
        ))}
        {xTicks.map((t) => (
          <text key={`x-${t}`} x={X(t)} y={top + ph + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <line x1={left} x2={left + pw} y1={top + ph} y2={top + ph} stroke="var(--viz-axis)" />
        <line x1={left} x2={left} y1={top} y2={top + ph} stroke="var(--viz-axis)" />
        <text x={left + pw / 2} y={height - 6} textAnchor="middle" className="viz-axis-title">
          Intensity
        </text>
        <text transform={`translate(13 ${top + ph / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">
          Pixels
        </text>
      </g>

      {/* Histogram bars */}
      {bins.map((b, i) => {
        const bx = left + i * bw;
        const barH = (b.count / maxCount) * ph;
        const active = hover === i;
        return (
          <g
            key={i}
            onMouseEnter={() => setHover(i)}
            onMouseLeave={() => setHover(null)}
          >
            <rect
              x={bx + 1}
              y={top + ph - barH}
              width={Math.max(1, bw - 2)}
              height={barH}
              rx={2}
              fill={SERIES}
              fillOpacity={active ? 0.95 : 0.72}
              stroke={active ? 'var(--viz-text)' : 'none'}
              strokeWidth={active ? 1 : 0}
            />
            <rect x={bx} y={top} width={bw} height={ph} fill="transparent" />
          </g>
        );
      })}

      {/* Mean & median vertical reference lines */}
      <line x1={meanX} x2={meanX} y1={top} y2={top + ph} stroke="#f47230" strokeWidth={2} pointerEvents="none" />
      <line x1={medianX} x2={medianX} y1={top} y2={top + ph} stroke="#00b894" strokeWidth={2} strokeDasharray="4 3" pointerEvents="none" />

      {/* Hover bin tooltip */}
      {hover !== null && (() => {
        const b = bins[hover];
        const bx = left + (hover + 0.5) * bw;
        const by = Y(b.count);
        const tipW = 164;
        const tipH = 66;
        const placeLeft = bx > left + pw * 0.55;
        const tx = placeLeft ? Math.max(left + 4, bx - tipW - 10) : Math.min(width - tipW - 4, bx + 10);
        const ty = Math.max(top, Math.min(by - 20, top + ph - tipH));
        return (
          <foreignObject x={tx} y={ty} width={tipW} height={tipH} pointerEvents="none">
            <div className="viz-tooltip">
              <div><b>Bin {hover + 1}</b> [{fmt(b.low, 3)}, {fmt(b.high, 3)}]</div>
              <div>Pixels: <b>{b.count}</b></div>
              <div>Share: <b>{(b.proportion * 100).toFixed(1)}%</b></div>
            </div>
          </foreignObject>
        );
      })()}
    </svg>
  );
}

// ---- Visual Workflow Studio DAG chart (ADR 0021) ----

const WORKFLOW_KIND_COLOR: Record<NodeKind, string> = {
  data_source: CATEGORICAL[0],
  data_quality: CATEGORICAL[2],
  table_one: CATEGORICAL[4],
  landmarks: CATEGORICAL[3],
  train_evaluate: CATEGORICAL[6],
  auto_ml: CATEGORICAL[1],
  fairness_audit: CATEGORICAL[5],
  omics_import: CATEGORICAL[7],
  omics_qc: CATEGORICAL[2],
  omics_normalise: CATEGORICAL[4],
  omics_association: CATEGORICAL[3],
  omics_risk_score: CATEGORICAL[6],
};

const WORKFLOW_KIND_LABEL: Record<NodeKind, string> = {
  data_source: 'Data source',
  data_quality: 'Data quality',
  table_one: 'Table 1',
  landmarks: 'Landmarks',
  train_evaluate: 'Train & evaluate',
  auto_ml: 'Clinical AutoML',
  fairness_audit: 'Fairness audit',
  omics_import: 'Omics import',
  omics_qc: 'Omics QC',
  omics_normalise: 'Omics normalisation',
  omics_association: 'Protein association',
  omics_risk_score: 'Protein risk score',
};

const WORKFLOW_STATUS_STYLE: Record<NodeStatus | 'idle', { label: string; fg: string; bg: string }> = {
  succeeded: { label: 'Succeeded', fg: '#198754', bg: 'rgba(25, 135, 84, 0.14)' },
  warning: { label: 'Warning', fg: '#b45309', bg: 'rgba(245, 158, 11, 0.18)' },
  failed: { label: 'Failed', fg: '#dc3545', bg: 'rgba(220, 53, 69, 0.14)' },
  skipped: { label: 'Skipped', fg: '#6c757d', bg: 'rgba(108, 117, 125, 0.14)' },
  idle: { label: 'Idle', fg: '#6c757d', bg: 'rgba(108, 117, 125, 0.14)' },
};

function truncText(s: string, max: number): string {
  return s.length > max ? `${s.slice(0, max - 1)}…` : s;
}

/**
 * Interactive SVG DAG for Visual Workflow Studio (ADR 0021): directional cubic Bezier
 * edges with arrowheads, kind-coded rounded node cards, execution status pills,
 * selection highlight ring, and hover tooltips via foreignObject.
 */
export function WorkflowDagChart({
  spec,
  result,
  selectedId,
  onSelect,
}: {
  spec: WorkflowSpec;
  result?: WorkflowResult | null;
  selectedId?: string | null;
  onSelect?: (id: string) => void;
}) {
  const [hoverId, setHoverId] = useState<string | null>(null);

  const width = 920;
  const height = 340;
  const cardW = 164;
  const cardH = 74;

  const nodeMap = new Map(spec.nodes.map((n) => [n.id, n]));
  const resultMap = new Map((result?.nodes ?? []).map((r) => [r.id, r]));
  const orderIndex = new Map((result?.execution_order ?? []).map((id, idx) => [id, idx + 1]));

  const hoverNode = hoverId ? nodeMap.get(hoverId) ?? null : null;
  const hoverRes = hoverId ? resultMap.get(hoverId) ?? null : null;

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      className="viz"
      role="img"
      aria-label={`Visual workflow DAG: ${spec.name}`}
    >
      <defs>
        <marker
          id="wf-arrow"
          viewBox="0 0 10 10"
          refX="8.5"
          refY="5"
          markerWidth="7"
          markerHeight="7"
          orient="auto-start-reverse"
        >
          <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="var(--viz-reference)" />
        </marker>
        <marker
          id="wf-arrow-active"
          viewBox="0 0 10 10"
          refX="8.5"
          refY="5"
          markerWidth="7"
          markerHeight="7"
          orient="auto-start-reverse"
        >
          <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="var(--viz-series-1)" />
        </marker>
        <pattern id="wf-dots" width="24" height="24" patternUnits="userSpaceOnUse">
          <circle cx="2" cy="2" r="1" fill="var(--viz-grid)" fillOpacity={0.75} />
        </pattern>
      </defs>

      {/* Subtle canvas background */}
      <rect x={1} y={1} width={width - 2} height={height - 2} rx={10} fill="url(#wf-dots)" stroke="var(--viz-grid)" strokeWidth={1} />

      {/* Legend strip at top */}
      <g className="viz-label" fontSize={10}>
        <text x={16} y={20} fill="var(--viz-reference)" fontWeight={600}>
          {spec.name} · {spec.nodes.length} stages · {spec.edges.length} edges
        </text>
      </g>

      {/* Directional cubic Bezier edges */}
      {spec.edges.map((edge, idx) => {
        const src = nodeMap.get(edge.from);
        const dst = nodeMap.get(edge.to);
        if (!src || !dst) return null;
        const forward = dst.x >= src.x;
        const x1 = forward ? src.x + cardW : src.x;
        const y1 = src.y + cardH / 2;
        const x2 = forward ? dst.x - 4 : dst.x + cardW + 4;
        const y2 = dst.y + cardH / 2;
        const dx = Math.max(32, Math.abs(x2 - x1) * 0.48);
        const c1x = forward ? x1 + dx : x1 - dx;
        const c2x = forward ? x2 - dx : x2 + dx;
        const pathD = `M ${x1} ${y1} C ${c1x} ${y1}, ${c2x} ${y2}, ${x2} ${y2}`;
        const active =
          selectedId === edge.from ||
          selectedId === edge.to ||
          hoverId === edge.from ||
          hoverId === edge.to;

        return (
          <path
            key={`${edge.from}->${edge.to}-${idx}`}
            d={pathD}
            fill="none"
            stroke={active ? 'var(--viz-series-1)' : 'var(--viz-reference)'}
            strokeWidth={active ? 2.2 : 1.6}
            strokeOpacity={active ? 0.95 : 0.72}
            markerEnd={active ? 'url(#wf-arrow-active)' : 'url(#wf-arrow)'}
          />
        );
      })}

      {/* Node cards */}
      {spec.nodes.map((node) => {
        const accent = WORKFLOW_KIND_COLOR[node.kind] ?? CATEGORICAL[0];
        const kindLabel = WORKFLOW_KIND_LABEL[node.kind] ?? node.kind;
        const nodeRes = resultMap.get(node.id);
        const statusKey: NodeStatus | 'idle' = nodeRes ? nodeRes.status : 'idle';
        const st = WORKFLOW_STATUS_STYLE[statusKey];
        const stepNum = orderIndex.get(node.id);
        const isSelected = selectedId === node.id;
        const isHover = hoverId === node.id;

        return (
          <g
            key={node.id}
            style={{ cursor: onSelect ? 'pointer' : undefined }}
            onClick={() => onSelect?.(node.id)}
            onMouseEnter={() => setHoverId(node.id)}
            onMouseLeave={() => setHoverId(null)}
          >
            {/* Selection highlight ring */}
            {isSelected && (
              <rect
                x={node.x - 3.5}
                y={node.y - 3.5}
                width={cardW + 7}
                height={cardH + 7}
                rx={11}
                fill="none"
                stroke={accent}
                strokeWidth={2.5}
                strokeOpacity={0.5}
              />
            )}

            {/* Main rounded card */}
            <rect
              x={node.x}
              y={node.y}
              width={cardW}
              height={cardH}
              rx={8}
              fill="var(--viz-surface)"
              stroke={isSelected || isHover ? accent : 'var(--viz-grid)'}
              strokeWidth={isSelected ? 2 : 1.25}
            />

            {/* Left kind accent bar with rounded left corners */}
            <path
              d={`M ${node.x + 6} ${node.y} L ${node.x + 8} ${node.y} Q ${node.x} ${node.y} ${node.x} ${node.y + 8} L ${node.x} ${node.y + cardH - 8} Q ${node.x} ${node.y + cardH} ${node.x + 8} ${node.y + cardH} L ${node.x + 6} ${node.y + cardH} Z`}
              fill={accent}
            />
            <rect x={node.x} y={node.y} width={6} height={cardH} rx={3} fill={accent} />

            {/* Execution order badge (top-right) */}
            {stepNum !== undefined && (
              <g>
                <rect
                  x={node.x + cardW - 26}
                  y={node.y + 7}
                  width={20}
                  height={15}
                  rx={4}
                  fill="var(--viz-hover)"
                />
                <text
                  x={node.x + cardW - 16}
                  y={node.y + 18}
                  textAnchor="middle"
                  fontSize={9}
                  fontWeight={600}
                  fill="var(--viz-reference)"
                >
                  #{stepNum}
                </text>
              </g>
            )}

            {/* Node label */}
            <text
              x={node.x + 14}
              y={node.y + 23}
              fontSize={11.5}
              fontWeight={600}
              fill="var(--viz-text)"
            >
              {truncText(node.label, stepNum !== undefined ? 17 : 20)}
            </text>

            {/* Kind subtitle */}
            <text
              x={node.x + 14}
              y={node.y + 39}
              fontSize={9.8}
              fill="var(--viz-reference)"
            >
              {kindLabel}
            </text>

            {/* Status pill */}
            <g transform={`translate(${node.x + 14}, ${node.y + 49})`}>
              <rect x={0} y={0} width={76} height={17} rx={8.5} fill={st.bg} />
              <circle cx={9} cy={8.5} r={3.2} fill={st.fg} />
              <text x={16.5} y={11.8} fontSize={9.4} fontWeight={600} fill={st.fg}>
                {st.label}
              </text>
            </g>

            {/* Compact metric count hint on bottom-right when executed */}
            {nodeRes && nodeRes.metrics.length > 0 && (
              <text
                x={node.x + cardW - 8}
                y={node.y + 61}
                textAnchor="end"
                fontSize={8.8}
                fill="var(--viz-reference)"
              >
                {nodeRes.metrics.length} metric{nodeRes.metrics.length === 1 ? '' : 's'}
              </text>
            )}
          </g>
        );
      })}

      {/* Edge labels rendered above node borders so short gaps never clip text */}
      {spec.edges.map((edge, idx) => {
        if (!edge.label) return null;
        const src = nodeMap.get(edge.from);
        const dst = nodeMap.get(edge.to);
        if (!src || !dst) return null;
        const forward = dst.x >= src.x;
        const x1 = forward ? src.x + cardW : src.x;
        const y1 = src.y + cardH / 2;
        const x2 = forward ? dst.x - 4 : dst.x + cardW + 4;
        const y2 = dst.y + cardH / 2;
        const mx = (x1 + x2) / 2;
        const horizontal = Math.abs(y2 - y1) < 16;
        const my = horizontal ? y1 - 15 : (y1 + y2) / 2 - 10;
        const lbl = truncText(edge.label, 22);
        const pillW = Math.max(46, lbl.length * 5.6 + 12);
        return (
          <g key={`lbl-${edge.from}->${edge.to}-${idx}`} pointerEvents="none">
            <rect
              x={mx - pillW / 2}
              y={my - 9}
              width={pillW}
              height={15}
              rx={4}
              fill="var(--viz-surface)"
              fillOpacity={0.94}
              stroke="var(--viz-grid)"
              strokeWidth={0.75}
            />
            <text
              x={mx}
              y={my + 1.5}
              textAnchor="middle"
              fontSize={9.2}
              fill="var(--viz-reference)"
            >
              {lbl}
            </text>
          </g>
        );
      })}

      {/* Hover tooltip via foreignObject */}
      {hoverNode && (() => {
        const tipW = 236;
        const tipH = hoverRes ? 116 : 74;
        const placeLeft = hoverNode.x + cardW + tipW + 14 > width;
        const tx = placeLeft
          ? Math.max(8, hoverNode.x - tipW - 10)
          : Math.min(width - tipW - 8, hoverNode.x + cardW + 10);
        const ty = Math.max(8, Math.min(hoverNode.y - 6, height - tipH - 8));
        const topMetrics = hoverRes ? hoverRes.metrics.slice(0, 3) : [];
        return (
          <foreignObject x={tx} y={ty} width={tipW} height={tipH} pointerEvents="none">
            <div className="viz-tooltip">
              <div className="fw-semibold">{hoverNode.label}</div>
              <div style={{ opacity: 0.8 }}>
                {WORKFLOW_KIND_LABEL[hoverNode.kind]} · {hoverRes ? WORKFLOW_STATUS_STYLE[hoverRes.status].label : 'Idle'}
              </div>
              {hoverRes ? (
                <>
                  <div style={{ marginTop: 3 }}>{truncText(hoverRes.summary, 92)}</div>
                  {topMetrics.length > 0 && (
                    <div style={{ marginTop: 3, fontSize: '0.7rem' }}>
                      {topMetrics.map((m) => (
                        <div key={m.key}>
                          <span>{m.key}:</span> <b>{m.value}</b>
                        </div>
                      ))}
                    </div>
                  )}
                </>
              ) : (
                <div style={{ marginTop: 3 }}>Click &ldquo;Run workflow&rdquo; to execute this stage.</div>
              )}
            </div>
          </foreignObject>
        );
      })()}
    </svg>
  );
}

const DRIFT_LEVEL_STYLE: Record<DriftLevel, { fill: string; label: string }> = {
  stable: { fill: '#2f9e5f', label: 'Stable' },
  moderate: { fill: '#d98a00', label: 'Moderate' },
  significant: { fill: '#d64541', label: 'Significant' },
};

/**
 * Sentinel Monitoring covariate shift chart (ADR 0022): horizontal Population Stability Index
 * (PSI) bars sorted by PSI descending, colored by DriftLevel (stable green, moderate amber,
 * significant red), with dashed vertical threshold reference lines at psiWarn and psiAlert,
 * and interactive foreignObject tooltips showing PSI, KS, SMD, and reference vs deployment
 * mean ± SD.
 */
export function SentinelDriftChart({
  features,
  psiWarn,
  psiAlert,
  label = 'Sentinel feature covariate shift (PSI)',
}: {
  features: FeatureDrift[];
  psiWarn: number;
  psiAlert: number;
  label?: string;
}) {
  const [hover, setHover] = useState<number | null>(null);

  if (!features.length) {
    return <p className="small text-body-secondary mb-0">No numeric features available for covariate drift plotting.</p>;
  }

  const sorted = [...features].sort((a, b) => b.psi - a.psi);
  const width = 680;
  const left = 156;
  const right = 82;
  const top = 46;
  const bottom = 42;
  const rowH = 28;
  const barH = 16;
  const pw = width - left - right;
  const ph = sorted.length * rowH;
  const height = top + ph + bottom;

  const maxPsi = Math.max(0.3, psiAlert * 1.18, ...sorted.map((f) => (Number.isFinite(f.psi) ? f.psi * 1.12 : 0)));
  const xTicks = linearAxis(0, maxPsi).filter((t) => t >= 0 && t <= maxPsi + 1e-9);
  const X = (v: number) => left + (Math.max(0, Math.min(maxPsi, v)) / maxPsi) * pw;
  const Y = (i: number) => top + (i + 0.5) * rowH;

  const warnX = X(psiWarn);
  const alertX = X(psiAlert);

  return (
    <svg viewBox={`0 0 ${width} ${height}`} className="viz" role="img" aria-label={label}>
      {/* Top legend */}
      <g className="viz-label">
        <rect x={left} y={7} width={10} height={10} rx={2} fill={DRIFT_LEVEL_STYLE.stable.fill} />
        <text x={left + 14} y={16}>Stable (&lt;{psiWarn.toFixed(2)})</text>

        <rect x={left + 112} y={7} width={10} height={10} rx={2} fill={DRIFT_LEVEL_STYLE.moderate.fill} />
        <text x={left + 126} y={16}>Moderate ({psiWarn.toFixed(2)}–{psiAlert.toFixed(2)})</text>

        <rect x={left + 266} y={7} width={10} height={10} rx={2} fill={DRIFT_LEVEL_STYLE.significant.fill} />
        <text x={left + 280} y={16}>Significant (≥{psiAlert.toFixed(2)})</text>
      </g>

      {/* Grid & x-axis */}
      <g className="viz-axis">
        {xTicks.map((t) => (
          <g key={`psi-tick-${t}`}>
            <line x1={X(t)} x2={X(t)} y1={top - 4} y2={top + ph} className="viz-grid" />
            <text x={X(t)} y={top + ph + 16} textAnchor="middle">{t.toFixed(2)}</text>
          </g>
        ))}
        <line x1={left} x2={left + pw} y1={top + ph} y2={top + ph} stroke="var(--viz-axis)" />
        <line x1={left} x2={left} y1={top - 4} y2={top + ph} stroke="var(--viz-axis)" />
        <text x={left + pw / 2} y={height - 6} textAnchor="middle" className="viz-axis-title">
          Population Stability Index (PSI, 10 reference quantile bins)
        </text>
      </g>

      {/* Dashed vertical threshold reference lines */}
      <g pointerEvents="none">
        <line x1={warnX} x2={warnX} y1={top - 6} y2={top + ph} stroke="#d98a00" strokeWidth={1.35} strokeDasharray="4 3" />
        <text x={warnX} y={top - 10} textAnchor="middle" fontSize={9.5} fontWeight={600} fill="#d98a00">
          Warn {psiWarn.toFixed(2)}
        </text>

        <line x1={alertX} x2={alertX} y1={top - 6} y2={top + ph} stroke="#d64541" strokeWidth={1.35} strokeDasharray="4 3" />
        <text x={alertX} y={top - 10} textAnchor="middle" fontSize={9.5} fontWeight={600} fill="#d64541">
          Alert {psiAlert.toFixed(2)}
        </text>
      </g>

      {/* Horizontal PSI bars */}
      {sorted.map((f, i) => {
        const cy = Y(i);
        const barW = Math.max(2, X(f.psi) - left);
        const st = DRIFT_LEVEL_STYLE[f.level];
        const shortCol = f.column.length > 20 ? `${f.column.slice(0, 19)}…` : f.column;
        const dimmed = hover !== null && hover !== i;
        return (
          <g
            key={f.column}
            opacity={dimmed ? 0.45 : 1}
            onMouseEnter={() => setHover(i)}
            onMouseLeave={() => setHover(null)}
          >
            {hover === i && (
              <rect
                x={4}
                y={cy - rowH / 2 + 1}
                width={width - 8}
                height={rowH - 2}
                rx={4}
                fill={st.fill}
                fillOpacity={0.08}
              />
            )}
            <text x={left - 8} y={cy + 4} textAnchor="end" className="viz-label" fontWeight={f.level === 'significant' ? 700 : 500}>
              {shortCol}
            </text>
            <rect
              x={left}
              y={cy - barH / 2}
              width={barW}
              height={barH}
              rx={3}
              fill={st.fill}
              fillOpacity={0.88}
            />
            <text x={left + barW + 6} y={cy + 4} className="viz-axis" fontWeight={f.level !== 'stable' ? 600 : 400}>
              {fmt(f.psi, 3)}
            </text>
            <rect x={4} y={cy - rowH / 2} width={width - 8} height={rowH} fill="transparent" />
          </g>
        );
      })}

      {/* Hover tooltip via foreignObject */}
      {hover !== null && (() => {
        const f = sorted[hover];
        const st = DRIFT_LEVEL_STYLE[f.level];
        const cy = Y(hover);
        const tipW = 224;
        const tipH = 104;
        const anchorX = X(f.psi);
        const placeLeft = anchorX > left + pw * 0.5;
        const tx = placeLeft ? Math.max(left + 4, anchorX - tipW - 10) : Math.min(width - tipW - 6, anchorX + 10);
        const ty = Math.max(top, Math.min(cy - tipH / 2, top + ph - tipH));
        return (
          <foreignObject x={tx} y={ty} width={tipW} height={tipH} pointerEvents="none">
            <div className="viz-tooltip">
              <div className="fw-semibold">
                {f.column} · <span style={{ color: st.fill }}>{st.label}</span>
              </div>
              <div>
                PSI: <b>{fmt(f.psi, 3)}</b> · KS: <b>{fmt(f.ks_stat, 3)}</b> · SMD: <b>{f.smd >= 0 ? '+' : ''}{fmt(f.smd, 3)}</b>
              </div>
              <div>
                Ref: <b>{fmt(f.ref_mean, 2)} ± {fmt(f.ref_sd, 2)}</b>
              </div>
              <div>
                Dep: <b>{fmt(f.dep_mean, 2)} ± {fmt(f.dep_sd, 2)}</b>
              </div>
            </div>
          </foreignObject>
        );
      })()}
    </svg>
  );
}



export interface GroupedPoint {
  x: number;
  y: number;
  /** Index into `groups`. */
  group: number;
  /** Shown in the tooltip, and next to the point when `labelled`. */
  label: string;
  labelled?: boolean;
}

/**
 * A scatter with a few named groups (colour plus marker shape, so identity is never colour
 * alone), optional horizontal and vertical reference lines, direct labels for a handful of
 * points and a hover tooltip. Used for volcano plots and PCA score plots.
 */
export function GroupedScatter({ points, groups, xLabel, yLabel, label, hlines = [], vlines = [], yFromZero = false }: { points: GroupedPoint[]; groups: string[]; xLabel: string; yLabel: string; label: string; hlines?: { y: number; name: string }[]; vlines?: number[]; yFromZero?: boolean }) {
  const [hover, setHover] = useState<number | null>(null);
  const fin = points.filter((p) => Number.isFinite(p.x) && Number.isFinite(p.y));
  if (fin.length === 0) return null;
  const top = 14 + 16 * Math.ceil(groups.length / 2);
  const xs = fin.map((p) => p.x);
  const ys = fin.map((p) => p.y);
  let [x0, x1] = [Math.min(...xs, ...vlines), Math.max(...xs, ...vlines)];
  let [y0, y1] = [yFromZero ? 0 : Math.min(...ys), Math.max(...ys, ...hlines.map((h) => h.y))];
  const px = (x1 - x0 || 1) * 0.05;
  const py = (y1 - y0 || 1) * 0.05;
  x0 -= px;
  x1 += px;
  if (!yFromZero) y0 -= py;
  y1 += py;
  const X = (v: number) => M.l + ((v - x0) / (x1 - x0)) * iw;
  const Y = (v: number) => top + M.t + (1 - (v - y0) / (y1 - y0)) * ih;
  const color = (g: number) => CATEGORICAL[g % CATEGORICAL.length];
  const mark = (p: GroupedPoint, r: number, extra: Record<string, unknown> = {}) =>
    p.group === 0 ? (
      <circle cx={X(p.x)} cy={Y(p.y)} r={r} fill={color(0)} fillOpacity={0.5} {...extra} />
    ) : (
      <rect x={X(p.x) - r} y={Y(p.y) - r} width={2 * r} height={2 * r} fill={color(p.group)} stroke="var(--viz-surface)" strokeWidth={1} {...extra} />
    );
  const order = fin.map((_, i) => i).sort((a, b) => fin[a].group - fin[b].group);
  const onMove = (e: React.MouseEvent<SVGRectElement>) => {
    const svg = e.currentTarget.ownerSVGElement!.getBoundingClientRect();
    const mx = ((e.clientX - svg.left) / svg.width) * W;
    const my = ((e.clientY - svg.top) / svg.height) * (H + top);
    let best = -1;
    let d = 144;
    fin.forEach((p, i) => {
      const dd = (X(p.x) - mx) ** 2 + (Y(p.y) - my) ** 2;
      if (dd < d) {
        d = dd;
        best = i;
      }
    });
    setHover(best < 0 ? null : best);
  };
  const hp = hover === null ? null : fin[hover];
  return (
    <svg viewBox={`0 0 ${W} ${H + top}`} className="viz" role="img" aria-label={label}>
      {groups.map((g, k) => {
        const x = M.l + (k % 2) * ((W - M.l) / 2);
        const y = 12 + 16 * Math.floor(k / 2);
        return (
          <g key={g}>
            {k === 0 ? <circle cx={x + 5} cy={y - 4} r={4} fill={color(0)} fillOpacity={0.5} /> : <rect x={x + 1} y={y - 8} width={8} height={8} fill={color(k)} />}
            <text x={x + 14} y={y} className="viz-label">{g}</text>
          </g>
        );
      })}
      <g className="viz-axis">
        {linearAxis(y0, y1).map((t) => (
          <g key={`y${t}`}>
            <line x1={M.l} x2={M.l + iw} y1={Y(t)} y2={Y(t)} className="viz-grid" />
            <text x={M.l - 6} y={Y(t) + 4} textAnchor="end">{tick(t)}</text>
          </g>
        ))}
        {linearAxis(x0, x1).map((t) => (
          <text key={`x${t}`} x={X(t)} y={top + H - M.b + 16} textAnchor="middle">{tick(t)}</text>
        ))}
        <text x={M.l + iw / 2} y={top + H - 4} textAnchor="middle" className="viz-axis-title">{xLabel}</text>
        <text transform={`translate(12 ${top + M.t + ih / 2}) rotate(-90)`} textAnchor="middle" className="viz-axis-title">{yLabel}</text>
      </g>
      {vlines.map((v) => <line key={`v${v}`} x1={X(v)} x2={X(v)} y1={Y(y0)} y2={Y(y1)} stroke={REF} strokeDasharray="4 4" />)}
      {hlines.map((h) => (
        <g key={h.name}>
          <line x1={M.l} x2={M.l + iw} y1={Y(h.y)} y2={Y(h.y)} stroke={REF} strokeDasharray="4 4" />
          <text x={M.l + 4} y={Y(h.y) - 4} className="viz-label">{h.name}</text>
        </g>
      ))}
      {order.map((i) => <g key={i}>{mark(fin[i], fin[i].group === 0 ? 2.4 : 3.5)}</g>)}
      {fin.filter((p) => p.labelled).map((p) => (
        <text key={`l${p.label}`} x={X(p.x) + (X(p.x) > W * 0.7 ? -6 : 6)} y={Y(p.y) - 5} textAnchor={X(p.x) > W * 0.7 ? 'end' : 'start'} className="viz-label">{p.label}</text>
      ))}
      {hp && (
        <g>
          {mark(hp, 5, { fillOpacity: 1 })}
          <foreignObject x={X(hp.x) > W * 0.6 ? X(hp.x) - 160 : X(hp.x) + 10} y={Math.max(0, Math.min(Y(hp.y) - 20, H + top - 74))} width={150} height={70} pointerEvents="none">
            <div className="viz-tooltip">
              <div><b>{hp.label}</b></div>
              <div>{xLabel}: {fmt(hp.x)}</div>
              <div>{yLabel}: {fmt(hp.y)}</div>
            </div>
          </foreignObject>
        </g>
      )}
      <rect x={M.l} y={top + M.t} width={iw} height={ih} fill="transparent" onMouseMove={onMove} onMouseLeave={() => setHover(null)} />
    </svg>
  );
}
