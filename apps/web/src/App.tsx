import { HashRouter, Navigate, Route, Routes } from 'react-router-dom';
import { StoreProvider } from './lib/store';
import Landing from './pages/Landing';
import AppShell from './app/AppShell';
import Dashboard from './app/workspaces/Dashboard';
import DataStudio from './app/workspaces/DataStudio';
import Quality from './app/workspaces/Quality';
import Experiment from './app/workspaces/Experiment';
import AutoMl from './app/workspaces/AutoMl';
import Results from './app/workspaces/Results';
import Explain from './app/workspaces/Explain';
import Fairness from './app/workspaces/Fairness';
import Validation from './app/workspaces/Validation';
import Statistics from './app/workspaces/Statistics';
import Power from './app/workspaces/Power';
import EarlyWarning from './app/workspaces/EarlyWarning';
import Waveforms from './app/workspaces/Waveforms';
import Landmarks from './app/workspaces/Landmarks';
import Timeline from './app/workspaces/Timeline';
import Imaging from './app/workspaces/Imaging';
import Omics from './app/workspaces/Omics';
import Workflow from './app/workspaces/Workflow';
import Sentinel from './app/workspaces/Sentinel';
import GlassBox from './app/workspaces/GlassBox';
import Experiments from './app/workspaces/Experiments';
import Roadmap from './app/workspaces/Roadmap';

// Hash routing keeps deep links working on static hosting such as GitHub Pages.
export default function App() {
  return (
    <StoreProvider>
      <HashRouter>
        <Routes>
          <Route path="/" element={<Landing />} />
          <Route path="/app" element={<AppShell />}>
            <Route index element={<Dashboard />} />
            <Route path="data" element={<DataStudio />} />
            <Route path="quality" element={<Quality />} />
            <Route path="experiment" element={<Experiment />} />
            <Route path="automl" element={<AutoMl />} />
            <Route path="results" element={<Results />} />
            <Route path="explain" element={<Explain />} />
            <Route path="fairness" element={<Fairness />} />
            <Route path="validation" element={<Validation />} />
            <Route path="workflow" element={<Workflow />} />
            <Route path="sentinel" element={<Sentinel />} />
            <Route path="statistics" element={<Statistics />} />
            <Route path="power" element={<Power />} />
            <Route path="early-warning" element={<EarlyWarning />} />
            <Route path="waveforms" element={<Waveforms />} />
            <Route path="landmarks" element={<Landmarks />} />
            <Route path="timeline" element={<Timeline />} />
            <Route path="imaging" element={<Imaging />} />
            <Route path="omics" element={<Omics />} />
            <Route path="glassbox" element={<GlassBox />} />
            <Route path="experiments" element={<Experiments />} />
            <Route path="roadmap" element={<Roadmap />} />
          </Route>
          <Route path="*" element={<Navigate to="/" replace />} />
        </Routes>
      </HashRouter>
    </StoreProvider>
  );
}
