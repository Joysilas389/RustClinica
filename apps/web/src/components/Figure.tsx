import { useRef, useState, type ReactNode } from 'react';
import { FIGURE_WIDTHS, downloadBlob, pngForExport, svgForExport, type FigureWidth } from '../lib/figure';

/** A chart with a caption and publication export (vector SVG, or PNG at 300 / 600 dpi). */
export default function Figure({ title, caption, filename, children }: { title: string; caption?: ReactNode; filename: string; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState<FigureWidth>('single');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mm = FIGURE_WIDTHS.find((w) => w.id === width)!.mm;
  const svg = () => box.current?.querySelector('svg') ?? null;
  const exportSvg = () => {
    const s = svg();
    if (!s) return;
    downloadBlob(`${filename}.svg`, new Blob([svgForExport(s, mm).text], { type: 'image/svg+xml' }));
  };
  const exportPng = async (dpi: number) => {
    const s = svg();
    if (!s) return;
    setBusy(true);
    setError(null);
    try {
      downloadBlob(`${filename}_${dpi}dpi.png`, await pngForExport(s, mm, dpi));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <figure className="figure-panel mb-0">
      <div className="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-2">
        <figcaption className="small fw-semibold mb-0">{title}</figcaption>
        <details className="figure-export">
          <summary className="btn btn-sm btn-outline-secondary">
            <i className="bi bi-download me-1" aria-hidden="true" />Export
          </summary>
          <div className="figure-export-menu card p-2">
            <label className="form-label small mb-1" htmlFor={`${filename}-w`}>Width</label>
            <select id={`${filename}-w`} className="form-select form-select-sm mb-2" value={width} onChange={(e) => setWidth(e.target.value as FigureWidth)}>
              {FIGURE_WIDTHS.map((w) => <option key={w.id} value={w.id}>{w.label}</option>)}
            </select>
            <div className="d-grid gap-1">
              <button type="button" className="btn btn-sm btn-light border text-start" onClick={exportSvg}>
                <i className="bi bi-vector-pen me-1" aria-hidden="true" />SVG (vector)
              </button>
              <button type="button" className="btn btn-sm btn-light border text-start" disabled={busy} onClick={() => exportPng(300)}>
                <i className="bi bi-image me-1" aria-hidden="true" />PNG, 300 dpi
              </button>
              <button type="button" className="btn btn-sm btn-light border text-start" disabled={busy} onClick={() => exportPng(600)}>
                <i className="bi bi-image me-1" aria-hidden="true" />PNG, 600 dpi
              </button>
            </div>
            {error && <div className="text-danger small mt-2">{error}</div>}
          </div>
        </details>
      </div>
      <div ref={box}>{children}</div>
      {caption && <p className="small text-body-secondary mt-2 mb-0">{caption}</p>}
    </figure>
  );
}
