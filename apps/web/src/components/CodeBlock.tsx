import { Fragment } from 'react';

// Minimal Rust syntax highlighting without injecting HTML.
const TOKEN = /(\/\/[^\n]*)|("(?:\\.|[^"\\])*")|\b(fn|let|mut|pub|if|else|match|for|in|while|loop|return|struct|enum|impl|use|mod|const|as|move|where|Some|None|Ok|Err|self|Self|true|false|break|continue|crate)\b|\b(\d+(?:\.\d+)?(?:e-?\d+)?(?:_?f64|usize|u64)?)\b|\b(f64|usize|u64|u128|bool|String|Vec|Option|Result|str)\b/g;

export default function CodeBlock({ code, label }: { code: string; label?: string }) {
  const parts: { text: string; cls?: string }[] = [];
  let last = 0;
  for (const m of code.matchAll(TOKEN)) {
    if (m.index! > last) parts.push({ text: code.slice(last, m.index) });
    const cls = m[1] ? 'tok-comment' : m[2] ? 'tok-string' : m[3] ? 'tok-keyword' : m[4] ? 'tok-number' : 'tok-type';
    parts.push({ text: m[0], cls });
    last = m.index! + m[0].length;
  }
  parts.push({ text: code.slice(last) });
  return (
    <pre className="code-block" aria-label={label ?? 'Rust source code'} tabIndex={0}>
      <code>
        {parts.map((p, i) => (p.cls ? <span key={i} className={p.cls}>{p.text}</span> : <Fragment key={i}>{p.text}</Fragment>))}
      </code>
    </pre>
  );
}
