import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { createLauncher, LauncherContext } from './app/launcher.ts';
import { playOpening } from './app/opening.ts';
import { Shell } from './app/Shell.tsx';
import './index.css';
import { connect } from './pont.ts';

const launcher = createLauncher(await connect());
launcher.start();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <LauncherContext value={launcher}>
      <Shell />
    </LauncherContext>
  </StrictMode>,
);

// Le logo est déjà à l'écran (index.html) : dès que la barre existe, il la rejoint.
void playOpening();
