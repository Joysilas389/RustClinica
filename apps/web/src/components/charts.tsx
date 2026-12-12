import { useState, type ReactNode } from 'react';
import { fmt } from '../lib/format';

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
            <title>{`${it.name}: ${fmt(it.value, 4)}${it.err !== undefined ? ` ± ${fmt(it.err, 4)} (SD)` : ''}`}</title>
          </g>
        );
      })}
      <text x={x(lo)} y={height - 14} className="viz-axis" textAnchor="start">{fmt(lo, 3)}</text>
      <text x={x(hi)} y={height - 14} className="viz-axis" textAnchor="end">{fmt(hi, 3)}</text>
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
