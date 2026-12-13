// Publication export for the hand-built SVG charts: a self-contained SVG (vector, styles inlined)
// or a PNG rasterised at 300 or 600 dpi with the resolution written into the file, so word
// processors and journal systems place it at its true physical size.

/** Journal figure widths (mm): single column, one and a half columns, full page width. */
export const FIGURE_WIDTHS = [
  { id: 'single', label: 'Single column (89 mm)', mm: 89 },
  { id: 'one_half', label: '1.5 column (140 mm)', mm: 140 },
  { id: 'double', label: 'Double column (183 mm)', mm: 183 },
] as const;
export type FigureWidth = (typeof FIGURE_WIDTHS)[number]['id'];

const STYLE_PROPS = [
  'fill',
  'fill-opacity',
  'stroke',
  'stroke-width',
  'stroke-opacity',
  'stroke-dasharray',
  'stroke-linecap',
  'opacity',
  'font-size',
  'font-weight',
  'font-style',
  'text-anchor',
  'dominant-baseline',
  'letter-spacing',
  'stop-color',
  'stop-opacity',
] as const;
const FONT = 'Arial, Helvetica, sans-serif';

/** A standalone SVG string for a chart, sized to `widthMm` with every style inlined. */
export function svgForExport(svg: SVGSVGElement, widthMm: number): { text: string; aspect: number } {
  const vb = svg.viewBox.baseVal;
  const vw = vb && vb.width ? vb.width : svg.clientWidth;
  const vh = vb && vb.height ? vb.height : svg.clientHeight;
  const clone = svg.cloneNode(true) as SVGSVGElement;
  // Copy computed styles (CSS classes and custom properties resolve to concrete values).
  const src = svg.querySelectorAll('*');
  const dst = clone.querySelectorAll('*');
  src.forEach((el, i) => {
    const cs = getComputedStyle(el);
    const out = dst[i] as SVGElement;
    const decl: string[] = [];
    for (const p of STYLE_PROPS) {
      const v = cs.getPropertyValue(p);
      if (v && v !== 'normal' && v !== 'auto') decl.push(`${p}:${v}`);
    }
    if (el instanceof SVGTextElement || el.tagName === 'text') decl.push(`font-family:${FONT}`);
    out.setAttribute('style', decl.join(';'));
    out.removeAttribute('class');
    // Attributes that reference CSS custom properties are now redundant with the inlined
    // style and are not understood by vector editors (Illustrator, Inkscape), so drop them.
    for (const a of Array.from(out.attributes)) if (a.value.includes('var(')) out.removeAttribute(a.name);
  });
  // Interactive overlays (tooltips) do not belong in a figure.
  clone.querySelectorAll('foreignObject').forEach((n) => n.remove());
  clone.removeAttribute('class');
  clone.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
  clone.setAttribute('width', `${widthMm}mm`);
  clone.setAttribute('height', `${((widthMm * vh) / vw).toFixed(2)}mm`);
  clone.setAttribute('viewBox', `0 0 ${vw} ${vh}`);
  clone.setAttribute('font-family', FONT);
  const bg = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
  bg.setAttribute('x', '0');
  bg.setAttribute('y', '0');
  bg.setAttribute('width', String(vw));
  bg.setAttribute('height', String(vh));
  bg.setAttribute('fill', '#ffffff');
  clone.insertBefore(bg, clone.firstChild);
  const text = `<?xml version="1.0" encoding="UTF-8"?>\n${new XMLSerializer().serializeToString(clone)}`;
  return { text, aspect: vh / vw };
}

// ---- PNG with a pHYs (physical resolution) chunk ----

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (const b of bytes) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

/** Insert (or replace) the pHYs chunk so the PNG carries its dpi. */
export function withDpi(png: Uint8Array, dpi: number): Uint8Array {
  const ppm = Math.round(dpi / 0.0254);
  const chunk = new Uint8Array(4 + 4 + 9 + 4);
  const dv = new DataView(chunk.buffer);
  dv.setUint32(0, 9);
  chunk.set([0x70, 0x48, 0x59, 0x73], 4); // "pHYs"
  dv.setUint32(8, ppm);
  dv.setUint32(12, ppm);
  chunk[16] = 1; // unit: metre
  dv.setUint32(17, crc32(chunk.subarray(4, 17)));
  // Walk chunks: keep everything except an existing pHYs; insert ours after IHDR.
  const parts: Uint8Array[] = [png.subarray(0, 8)];
  let off = 8;
  const pv = new DataView(png.buffer, png.byteOffset, png.byteLength);
  while (off < png.length) {
    const len = pv.getUint32(off);
    const type = String.fromCharCode(...png.subarray(off + 4, off + 8));
    const end = off + 12 + len;
    if (type !== 'pHYs') parts.push(png.subarray(off, end));
    if (type === 'IHDR') parts.push(chunk);
    off = end;
  }
  const out = new Uint8Array(parts.reduce((a, p) => a + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

/** Rasterise an exported SVG to PNG at `dpi` for a figure `widthMm` wide. */
export async function pngForExport(svg: SVGSVGElement, widthMm: number, dpi: number): Promise<Blob> {
  const { text, aspect } = svgForExport(svg, widthMm);
  const px = Math.round((widthMm / 25.4) * dpi);
  const py = Math.round(px * aspect);
  const url = URL.createObjectURL(new Blob([text], { type: 'image/svg+xml' }));
  try {
    const img = new Image();
    img.decoding = 'sync';
    await new Promise<void>((res, rej) => {
      img.onload = () => res();
      img.onerror = () => rej(new Error('The figure could not be rendered to an image.'));
      img.src = url;
    });
    const canvas = document.createElement('canvas');
    canvas.width = px;
    canvas.height = py;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Canvas is not available in this browser.');
    ctx.fillStyle = '#ffffff';
    ctx.fillRect(0, 0, px, py);
    ctx.drawImage(img, 0, 0, px, py);
    const blob = await new Promise<Blob>((res, rej) => canvas.toBlob((b) => (b ? res(b) : rej(new Error('PNG encoding failed.'))), 'image/png'));
    const bytes = withDpi(new Uint8Array(await blob.arrayBuffer()), dpi);
    return new Blob([bytes as BlobPart], { type: 'image/png' });
  } finally {
    URL.revokeObjectURL(url);
  }
}

export function downloadBlob(filename: string, blob: Blob) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
