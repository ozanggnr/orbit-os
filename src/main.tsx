import '@fontsource-variable/inter/wght.css';
import '@fontsource-variable/jetbrains-mono/wght.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import 'virtual:orbit-tokens.css';
import { installContextMenuGuard } from './ui/contextMenuGuard';
import { IconDefaults } from './ui/icons/IconDefaults';
import './ui/styles/global.css';

function surfaceParam(): string | null {
  return new URLSearchParams(window.location.search).get('surface');
}

// `pnpm dev` in a plain browser has no Tauri: answer the commands with sample data. `import.meta.env.DEV` is a
// build-time constant, so a release bundle drops this branch together with the mock code.
if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
  const { installDevMock } = await import('./dev/devMock');
  installDevMock();
}

const rootElement = document.getElementById('root');
if (!rootElement) {
  throw new Error('Missing #root element in index.html');
}

// Every window kind (main, island, dock) starts here: none of them shows the webview's own context menu.
installContextMenuGuard(document, import.meta.env.DEV);

const root = createRoot(rootElement);
const surface = surfaceParam();

if (surface === 'island' || surface === 'dock') {
  document.documentElement.dataset['surface'] = surface;
  document.documentElement.dataset['theme'] = window.matchMedia('(prefers-color-scheme: dark)').matches
    ? 'dark'
    : 'light';
  if (surface === 'island') {
    void import('./features/island').then(({ IslandApp }) => {
      root.render(
        <StrictMode>
          <IconDefaults>
            <IslandApp />
          </IconDefaults>
        </StrictMode>,
      );
    });
  } else {
    void import('./features/dock').then(({ DockApp }) => {
      root.render(
        <StrictMode>
          <IconDefaults>
            <DockApp />
          </IconDefaults>
        </StrictMode>,
      );
    });
  }
} else {
  void import('./app/App').then(({ App }) => {
    root.render(
      <StrictMode>
        <IconDefaults>
          <App />
        </IconDefaults>
      </StrictMode>,
    );
  });
}
