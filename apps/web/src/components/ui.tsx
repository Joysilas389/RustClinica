import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import type { Proportion, Severity } from '../lib/types';
import { fmt } from '../lib/format';

export function PageHeader({ icon, title, subtitle, actions }: { icon: string; title: string; subtitle?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="d-flex flex-column flex-md-row align-items-md-end justify-content-between gap-3 mb-4">
      <div className="min-w-0">
        <h1 className="h3 mb-1 d-flex align-items-center gap-2">
          <i className={`bi ${icon} text-primary`} aria-hidden="true" />
          {title}
        </h1>
        {subtitle && <p className="text-body-secondary mb-0">{subtitle}</p>}
      </div>
      {actions && <div className="d-flex flex-wrap gap-2 flex-shrink-0">{actions}</div>}
    </div>
  );
}

export function EmptyState({ icon, title, children, to, cta }: { icon: string; title: string; children?: ReactNode; to?: string; cta?: string }) {
  return (
    <div className="card border-dashed text-center py-5 px-3">
      <i className={`bi ${icon} display-6 text-body-tertiary`} aria-hidden="true" />
      <h2 className="h5 mt-3">{title}</h2>
      {children && <p className="text-body-secondary mx-auto mb-3" style={{ maxWidth: 520 }}>{children}</p>}
      {to && cta && (
        <div>
          <Link className="btn btn-primary" to={to}>{cta}</Link>
        </div>
      )}
    </div>
  );
}

export function Stat({ label, value, hint, icon }: { label: string; value: ReactNode; hint?: ReactNode; icon?: string }) {
  return (
    <div className="card h-100 stat-card">
      <div className="card-body">
        <div className="small text-body-secondary d-flex align-items-center gap-1">
          {icon && <i className={`bi ${icon}`} aria-hidden="true" />}
          {label}
        </div>
        <div className="fs-4 fw-semibold mt-1 text-break">{value}</div>
        {hint && <div className="small text-body-secondary mt-1">{hint}</div>}
      </div>
    </div>
  );
}

export function PropCell({ p }: { p: Proportion }) {
  return (
    <>
      <span className="fw-semibold">{fmt(p.value)}</span>{' '}
      <span className="text-body-secondary small text-nowrap">
        ({fmt(p.lower)}–{fmt(p.upper)}) · {p.numerator}/{p.denominator}
      </span>
    </>
  );
}

const SEV: Record<Severity, { cls: string; icon: string; label: string }> = {
  error: { cls: 'text-bg-danger', icon: 'bi-x-octagon', label: 'Error' },
  warning: { cls: 'text-bg-warning', icon: 'bi-exclamation-triangle', label: 'Warning' },
  info: { cls: 'text-bg-info', icon: 'bi-info-circle', label: 'Info' },
};

export function SeverityBadge({ s }: { s: Severity }) {
  const v = SEV[s];
  return (
    <span className={`badge ${v.cls} d-inline-flex align-items-center gap-1`}>
      <i className={`bi ${v.icon}`} aria-hidden="true" />
      {v.label}
    </span>
  );
}

export function Json({ value }: { value: unknown }) {
  return <pre className="code-block small mb-0" tabIndex={0}>{JSON.stringify(value, null, 2)}</pre>;
}
