import { useEffect, useState } from 'react';
import { Link, NavLink, Outlet, useLocation } from 'react-router-dom';
import { useStore } from '../lib/store';
import { siteConfig } from '../config';
import logo from '../components/logo.svg';

const NAV: { group: string; items: { to: string; icon: string; label: string; end?: boolean }[] }[] = [
  { group: 'Overview', items: [{ to: '/app', icon: 'bi-speedometer2', label: 'Dashboard', end: true }] },
  {
    group: 'Workflow',
    items: [
      { to: '/app/data', icon: 'bi-database', label: 'Data Studio' },
      { to: '/app/quality', icon: 'bi-shield-check', label: 'Data Quality' },
      { to: '/app/experiment', icon: 'bi-sliders', label: 'Experiment Design' },
      { to: '/app/results', icon: 'bi-graph-up', label: 'Model Evaluation' },
      { to: '/app/explain', icon: 'bi-lightbulb', label: 'Explainability' },
      { to: '/app/fairness', icon: 'bi-people', label: 'Subgroup Fairness' },
      { to: '/app/validation', icon: 'bi-hospital', label: 'External Validation' },
    ],
  },
  {
    group: 'Transparency',
    items: [
      { to: '/app/glassbox', icon: 'bi-eye', label: 'GlassBox' },
      { to: '/app/experiments', icon: 'bi-journal-check', label: 'Experiments' },
    ],
  },
  { group: 'Project', items: [{ to: '/app/roadmap', icon: 'bi-signpost-split', label: 'Roadmap' }] },
];

function SideNav({ onNavigate }: { onNavigate?: () => void }) {
  return (
    <nav aria-label="Workspaces" className="sidenav">
      {NAV.map((g) => (
        <div key={g.group} className="mb-3">
          <div className="sidenav-group">{g.group}</div>
          <ul className="nav flex-column">
            {g.items.map((i) => (
              <li className="nav-item" key={i.to}>
                <NavLink to={i.to} end={i.end} className="nav-link sidenav-link" onClick={onNavigate}>
                  <i className={`bi ${i.icon}`} aria-hidden="true" />
                  <span>{i.label}</span>
                </NavLink>
              </li>
            ))}
            {g.group === 'Project' && siteConfig.docsUrl && (
              <li className="nav-item">
                <a href={siteConfig.docsUrl} className="nav-link sidenav-link">
                  <i className="bi bi-book" aria-hidden="true" />
                  <span>Documentation</span>
                </a>
              </li>
            )}
          </ul>
        </div>
      ))}
    </nav>
  );
}

export default function AppShell() {
  const { engineState, engineMessage, dataset, error, clearError } = useStore();
  const [open, setOpen] = useState(false);
  const loc = useLocation();
  useEffect(() => {
    setOpen(false);
    window.scrollTo(0, 0);
  }, [loc.pathname]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false);
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return (
    <div className="app-layout">
      <header className="navbar app-topbar border-bottom bg-body sticky-top">
        <div className="container-fluid flex-nowrap gap-2">
          <button className="btn btn-outline-secondary d-lg-none" type="button" aria-label="Open navigation" aria-controls="appOffcanvas" aria-expanded={open} onClick={() => setOpen(true)}>
            <i className="bi bi-list" aria-hidden="true" />
          </button>
          <Link to="/" className="navbar-brand d-flex align-items-center gap-2 fw-semibold me-auto">
            <img src={logo} width={28} height={28} alt="" />
            <span>RustClinica</span>
          </Link>
          {dataset && (
            <span className="badge text-bg-light border text-truncate d-none d-md-inline-block dataset-pill" title={dataset.name}>
              <i className="bi bi-table me-1" aria-hidden="true" />
              {dataset.name}
            </span>
          )}
          <span
            className={`badge ${engineState === 'ready' ? 'text-bg-success' : engineState === 'failed' ? 'text-bg-danger' : 'text-bg-secondary'} flex-shrink-0`}
            title="Rust engine compiled to WebAssembly"
          >
            <i className={`bi ${engineState === 'ready' ? 'bi-cpu' : engineState === 'failed' ? 'bi-x-circle' : 'bi-hourglass-split'} me-1`} aria-hidden="true" />
            <span className="d-none d-sm-inline">Engine </span>
            {engineState === 'ready' ? 'ready' : engineState === 'failed' ? 'failed' : 'loading'}
          </span>
          {siteConfig.docsUrl && (
            <a className="btn btn-sm btn-outline-secondary flex-shrink-0 d-none d-sm-inline-block" href={siteConfig.docsUrl} aria-label="Documentation" title="Documentation and tutorials">
              <i className="bi bi-book" aria-hidden="true" />
            </a>
          )}
          {siteConfig.repoUrl && (
            <a className="btn btn-sm btn-outline-secondary flex-shrink-0" href={siteConfig.repoUrl} aria-label="GitHub repository">
              <i className="bi bi-github" aria-hidden="true" />
            </a>
          )}
        </div>
      </header>

      <div className="app-body">
        <aside className="app-sidebar d-none d-lg-block border-end bg-body-tertiary">
          <SideNav />
        </aside>

        <div className={`offcanvas offcanvas-start d-lg-none ${open ? 'show' : ''}`} tabIndex={-1} id="appOffcanvas" aria-labelledby="appOffcanvasLabel" style={{ visibility: open ? 'visible' : 'hidden' }} aria-modal={open} role="dialog">
          <div className="offcanvas-header border-bottom">
            <h2 className="offcanvas-title h5" id="appOffcanvasLabel">Workspaces</h2>
            <button type="button" className="btn-close" aria-label="Close" onClick={() => setOpen(false)} />
          </div>
          <div className="offcanvas-body">
            <SideNav onNavigate={() => setOpen(false)} />
          </div>
        </div>
        {open && <div className="offcanvas-backdrop fade show d-lg-none" onClick={() => setOpen(false)} />}

        <main className="app-main" id="main">
          <div className="app-content">
            {engineState === 'failed' && (
              <div className="alert alert-danger" role="alert">
                The WebAssembly engine failed to load: {engineMessage}. Your browser may not support WebAssembly.
              </div>
            )}
            {error && (
              <div className="alert alert-danger d-flex align-items-start gap-2" role="alert">
                <i className="bi bi-exclamation-octagon mt-1" aria-hidden="true" />
                <div className="flex-grow-1 text-break"><strong>Engine error.</strong> {error}</div>
                <button className="btn-close" aria-label="Dismiss" onClick={clearError} />
              </div>
            )}
            <Outlet />
          </div>
          <footer className="app-footer small text-body-secondary">
            Research software preview. Not a medical device and not validated for clinical decision-making.
          </footer>
        </main>
      </div>
    </div>
  );
}
