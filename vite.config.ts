import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
import { orbitTokens } from './src/ui/tokens/vite-plugin';

// Port must match build.devUrl in src-tauri/tauri.conf.json.
const DEV_PORT = 1420;

export default defineConfig({
  plugins: [react(), orbitTokens()],
  clearScreen: false,
  server: {
    port: DEV_PORT,
    strictPort: true,
    host: 'localhost',
    watch: {
      ignored: ['**/src-tauri/**', '**/legacy/**'],
    },
  },
  // Only expose Tauri's own build variables; never TAURI_SIGNING_* secrets.
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    target: 'es2022',
    outDir: 'dist',
    emptyOutDir: true,
  },
});
