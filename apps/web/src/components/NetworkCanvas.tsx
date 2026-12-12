import { useEffect, useRef } from 'react';

/**
 * Hero animation: the RustClinica pipeline as a living computational graph.
 * Clinical data streams (left) flow through quality, feature, model and
 * evaluation stages into GlassBox (right). Particles are data moving between
 * stages; the trace along the bottom is a physiological waveform.
 *
 * Respects prefers-reduced-motion (renders one static frame), pauses when
 * off-screen or the tab is hidden, and scales for high-DPI screens.
 */
const STAGES = ['Data', 'Quality', 'Features', 'Model', 'Evaluate', 'GlassBox'];

interface Node {
  x: number;
  y: number;
  layer: number;
  label?: string;
}

export default function NetworkCanvas() {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    let w = 0;
    let h = 0;
    let nodes: Node[] = [];
    let edges: [number, number][] = [];
    let particles: { e: number; t: number; speed: number }[] = [];
    let raf = 0;
    let visible = true;
    let seed = 7;
    const rand = () => {
      seed = (seed * 16807) % 2147483647;
      return (seed - 1) / 2147483646;
    };

    const layout = () => {
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      w = canvas.clientWidth;
      h = canvas.clientHeight;
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      seed = 7;
      nodes = [];
      edges = [];
      const layers = STAGES.length;
      const compact = w < 576;
      const perLayer = compact ? [3, 2, 3, 2, 2, 1] : [5, 3, 4, 3, 3, 1];
      const padX = compact ? 28 : 60;
      const top = 40;
      const bottom = h - 70;
      for (let l = 0; l < layers; l++) {
        const x = padX + (l * (w - 2 * padX)) / (layers - 1);
        const k = perLayer[l];
        for (let i = 0; i < k; i++) {
          const y = top + ((i + 1) * (bottom - top)) / (k + 1) + (rand() - 0.5) * 14;
          nodes.push({ x, y, layer: l, label: i === Math.floor((k - 1) / 2) ? STAGES[l] : undefined });
        }
      }
      for (let a = 0; a < nodes.length; a++) {
        for (let b = 0; b < nodes.length; b++) {
          if (nodes[b].layer === nodes[a].layer + 1 && (rand() < 0.55 || nodes[b].layer === layers - 1)) edges.push([a, b]);
        }
      }
      particles = Array.from({ length: compact ? 26 : 60 }, () => ({
        e: Math.floor(rand() * edges.length),
        t: rand(),
        speed: 0.0025 + rand() * 0.004,
      }));
    };

    const draw = (time: number) => {
      ctx.clearRect(0, 0, w, h);
      // edges
      ctx.lineWidth = 1;
      for (const [a, b] of edges) {
        const A = nodes[a];
        const B = nodes[b];
        ctx.strokeStyle = 'rgba(120, 190, 230, 0.16)';
        ctx.beginPath();
        ctx.moveTo(A.x, A.y);
        const mx = (A.x + B.x) / 2;
        ctx.bezierCurveTo(mx, A.y, mx, B.y, B.x, B.y);
        ctx.stroke();
      }
      // particles
      for (const p of particles) {
        const [a, b] = edges[p.e];
        const A = nodes[a];
        const B = nodes[b];
        const t = p.t;
        const mx = (A.x + B.x) / 2;
        const u = 1 - t;
        const x = u * u * u * A.x + 3 * u * u * t * mx + 3 * u * t * t * mx + t * t * t * B.x;
        const y = u * u * u * A.y + 3 * u * u * t * A.y + 3 * u * t * t * B.y + t * t * t * B.y;
        ctx.fillStyle = B.layer === STAGES.length - 1 ? 'rgba(244, 114, 48, 0.9)' : 'rgba(63, 208, 201, 0.9)';
        ctx.beginPath();
        ctx.arc(x, y, 2.2, 0, Math.PI * 2);
        ctx.fill();
        if (!reduce) {
          p.t += p.speed;
          if (p.t >= 1) {
            const next = edges.map((e, i) => [e, i] as const).filter(([e]) => e[0] === b);
            if (next.length) {
              p.e = next[Math.floor(Math.random() * next.length)][1];
            } else {
              const starts = edges.map((e, i) => [e, i] as const).filter(([e]) => nodes[e[0]].layer === 0);
              p.e = starts[Math.floor(Math.random() * starts.length)][1];
            }
            p.t = 0;
          }
        }
      }
      // nodes
      for (const n of nodes) {
        const pulse = reduce ? 0 : Math.sin(time / 700 + n.x * 0.02 + n.y * 0.03) * 1.2;
        const last = n.layer === STAGES.length - 1;
        ctx.fillStyle = last ? '#f47230' : '#0e2a44';
        ctx.strokeStyle = last ? 'rgba(244,114,48,0.9)' : 'rgba(63, 208, 201, 0.85)';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.arc(n.x, n.y, (last ? 9 : 5.5) + pulse * 0.5, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
        if (n.label) {
          ctx.fillStyle = 'rgba(226, 238, 248, 0.85)';
          ctx.font = '600 12px system-ui, -apple-system, Segoe UI, sans-serif';
          ctx.textAlign = 'center';
          ctx.fillText(n.label, n.x, n.y - 16);
        }
      }
      // waveform
      const baseY = h - 32;
      ctx.strokeStyle = 'rgba(63, 208, 201, 0.55)';
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      const shift = reduce ? 0 : time / 12;
      for (let x = 0; x <= w; x += 2) {
        const ph = ((x + shift) % 180) / 180;
        let y = Math.sin((x + shift) / 30) * 1.5;
        if (ph > 0.42 && ph < 0.46) y -= 6;
        else if (ph > 0.46 && ph < 0.5) y += 18 * Math.sin(((ph - 0.46) / 0.04) * Math.PI) * -1;
        else if (ph > 0.5 && ph < 0.54) y += 7;
        else if (ph > 0.65 && ph < 0.78) y -= 5 * Math.sin(((ph - 0.65) / 0.13) * Math.PI);
        if (x === 0) ctx.moveTo(x, baseY + y);
        else ctx.lineTo(x, baseY + y);
      }
      ctx.stroke();
    };

    const loop = (time: number) => {
      draw(time);
      if (!reduce && visible && !document.hidden) raf = requestAnimationFrame(loop);
    };
    const restart = () => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(loop);
    };

    layout();
    restart();
    const ro = new ResizeObserver(() => {
      layout();
      restart();
    });
    ro.observe(canvas);
    const io = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      if (visible) restart();
    });
    io.observe(canvas);
    const onVis = () => !document.hidden && restart();
    document.addEventListener('visibilitychange', onVis);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      io.disconnect();
      document.removeEventListener('visibilitychange', onVis);
    };
  }, []);

  return (
    <canvas
      ref={ref}
      className="hero-canvas"
      role="img"
      aria-label="Animated diagram: clinical data flowing through quality, features, model and evaluation stages into GlassBox"
    />
  );
}
