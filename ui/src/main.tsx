import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { createLauncher, LauncherContext } from './app/launcher.ts';
import { Shell } from './app/Shell.tsx';
import './index.css';
import { connect } from './pont.ts';

const launcher = createLauncher(await connect());
void launcher.start();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <LauncherContext value={launcher}>
      <Shell />
    </LauncherContext>
  </StrictMode>,
);
