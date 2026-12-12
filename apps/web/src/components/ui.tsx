import type { CSSProperties, ReactNode } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { findNav } from '../app/nav';
import type { Proportion, Severity } from '../lib/types';
import { fmt } from '../lib/format';

export function PageHeader({ icon, title, subtitle, actions }: { icon: string; title: string; subtitle?: ReactNode; actions?: ReactNode }) {
  const { pathname } = useLocation();
  const nav = findNav(pathname);
  return (
    <div className="page-header d-flex flex-column flex-md-row align-items-md-end justify-content-between gap-3">
      <div className="min-w-0 d-flex gap-3 align-items-start">
        <span className="page-icon d-none d-sm-inline-flex" aria-hidden="true">
          <i className={`bi ${icon}`} />
        </span>
        <div className="min-w-0">
          {nav && <div className="page-eyebrow">{nav.group}</div>}
          <h1 className="page-title mb-1">{title}</h1>
          {subtitle && <p className="page-subtitle mb-0">{subtitle}</p>}
        </div>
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

export function Stat({ label, value, hint, icon, accent }: { label: string; value: ReactNode; hint?: ReactNode; icon?: string; accent?: string }) {
  return (
    <div className="card h-100 stat-card" style={accent ? ({ '--stat-accent': accent } as CSSProperties) : undefined}>
      <div className="card-body">
        <div className="d-flex align-items-start justify-content-between gap-2">
          <div className="stat-label">{label}</div>
          {icon && (
            <span className="stat-icon" aria-hidden="true">
              <i className={`bi ${icon}`} />
            </span>
          )}
        </div>
        <div className="stat-value mt-1 text-break">{value}</div>
        {hint && <div className="stat-hint mt-1">{hint}</div>}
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
