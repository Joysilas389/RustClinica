import { useEffect, useState } from 'react';
import { Link, NavLink, Outlet, useLocation } from 'react-router-dom';
import { useStore } from '../lib/store';
import { siteConfig } from '../config';
import logo from '../components/logo.svg';
import { NAV, findNav } from './nav';
import { engine } from '../lib/engine';
import { shortHash } from '../lib/format';

function EngineCard() {
  const { engineState, record } = useStore();
  return (
    <div className="engine-card">
      <div className="d-flex align-items-center gap-2">
        <span className={`status-dot ${engineState}`} aria-hidden="true" />
        <span className="fw-semibold">Rust engine</span>
        <span className="ms-auto engine-version">{engineState === 'ready' ? `v${engine.version()}` : engineState}</span>
      </div>
      <div className="engine-meta">WebAssembly · deterministic · on-device</div>
      {record && (
        <div className="engine-meta mt-1">
          experiment <code>{shortHash(record.experiment_id)}</code>
        </div>
      )}
    </div>
  );
}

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
  const { engineState, engineMessage, dataset, record, error, clearError } = useStore();
  const [open, setOpen] = useState(false);
  const loc = useLocation();
  const here = findNav(loc.pathname);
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

      <div className="app-body">
        <aside className="app-sidebar d-none d-lg-flex">
          <Link to="/" className="sidebar-brand">
            <img src={logo} width={30} height={30} alt="" />
            <span>
              RustClinica
              <small>Clinical Intelligence</small>
            </span>
          </Link>
          <div className="sidebar-scroll">
            <SideNav />
          </div>
          <EngineCard />
        </aside>

        <div className={`offcanvas offcanvas-start d-lg-none ${open ? 'show' : ''}`} tabIndex={-1} id="appOffcanvas" aria-labelledby="appOffcanvasLabel" style={{ visibility: open ? 'visible' : 'hidden' }} aria-modal={open} role="dialog">
          <div className="offcanvas-header">
            <h2 className="offcanvas-title h5" id="appOffcanvasLabel">Workspaces</h2>
            <button type="button" className="btn-close" aria-label="Close" onClick={() => setOpen(false)} />
          </div>
          <div className="offcanvas-body d-flex flex-column gap-3">
            <SideNav onNavigate={() => setOpen(false)} />
            <EngineCard />
          </div>
        </div>
        {open && <div className="offcanvas-backdrop fade show d-lg-none" onClick={() => setOpen(false)} />}

        <div className="app-main">
        <header className="app-topbar">
          <button className="btn btn-icon d-lg-none" type="button" aria-label="Open navigation" aria-controls="appOffcanvas" aria-expanded={open} onClick={() => setOpen(true)}>
            <i className="bi bi-list" aria-hidden="true" />
          </button>
          <Link to="/" className="topbar-brand d-lg-none">
            <img src={logo} width={26} height={26} alt="" />
            <span>RustClinica</span>
          </Link>
          <nav aria-label="Breadcrumb" className="topbar-crumbs d-none d-lg-flex">
            <span className="crumb-group">{here?.group ?? 'Workspace'}</span>
            <i className="bi bi-chevron-right" aria-hidden="true" />
            <span className="crumb-page">{here?.item.label ?? ''}</span>
          </nav>
          <div className="topbar-context ms-auto">
            {dataset && (
              <span className="context-chip d-none d-md-inline-flex" title={dataset.name}>
                <i className="bi bi-table" aria-hidden="true" />
                <span className="text-truncate">{dataset.name}</span>
              </span>
            )}
            {record && (
              <span className="context-chip d-none d-xl-inline-flex" title={`Experiment ${record.experiment_id}`}>
                <i className="bi bi-fingerprint" aria-hidden="true" />
                <code>{shortHash(record.experiment_id)}</code>
              </span>
            )}
            <span className={`engine-badge ${engineState}`} title="Rust engine compiled to WebAssembly">
              <span className={`status-dot ${engineState}`} aria-hidden="true" />
              <span className="d-none d-sm-inline">Engine </span>
              {engineState === 'ready' ? 'ready' : engineState === 'failed' ? 'failed' : 'loading'}
            </span>
            {siteConfig.docsUrl && (
              <a className="btn btn-icon d-none d-sm-inline-flex" href={siteConfig.docsUrl} aria-label="Documentation" title="Documentation and tutorials">
                <i className="bi bi-book" aria-hidden="true" />
              </a>
            )}
            {siteConfig.repoUrl && (
              <a className="btn btn-icon" href={siteConfig.repoUrl} aria-label="GitHub repository">
                <i className="bi bi-github" aria-hidden="true" />
              </a>
            )}
          </div>
        </header>
          <main className="app-content" id="main">
            {engineState === 'failed' && (
              <div className="alert alert-danger" role="alert">
                The WebAssembly engine failed to load: {engineMessage}.{' '}
                {engineMessage?.includes('older than the published site') ? (
                  <button type="button" className="btn btn-sm btn-danger ms-1" onClick={() => location.reload()}>Reload</button>
                ) : (
                  'Your browser may not support WebAssembly.'
                )}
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
          </main>
          <footer className="app-footer">
            Research software preview. Not a medical device and not validated for clinical decision-making.
          </footer>
        </div>
      </div>
    </div>
  );
}
