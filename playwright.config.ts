import { defineConfig, devices } from '@playwright/test';

// Two servers: the dev server for the component gallery (DEV only), and the production build behind
// `vite preview` for the orbit specs, which run against mocked IPC (tests/e2e/support/mockIpc.ts).
// Tauri WebDriver (`pnpm e2e:app`) is added in M10.
const DEV_PORT = 1420;
const PREVIEW_PORT = 4173;
const CI = Boolean(process.env['CI']);
// Opt-in: the Linux webview is WebKitGTK, so PW_WEBKIT=1 also runs the layout, a11y and canvas specs in WebKit (ADR-0034).
const WEBKIT = process.env['PW_WEBKIT'] === '1';

export default defineConfig({
  testDir: 'tests/e2e',
  testIgnore: ['legacy/**'],
  fullyParallel: true,
  // The orbit specs read pixels from a WebGL canvas that is drawn in software on most machines. With the default
  // worker count (half of the cores) the pages starve each other and canvas screenshots and probes time out at
  // random (M10b-2: 3 of 3 full runs had 1 to 3 timeouts, different ones each time; 79 of 79 passed with 2 workers).
  workers: 2,
  forbidOnly: CI,
  use: { trace: 'on-first-retry' },
  projects: [
    {
      name: 'gallery',
      testMatch: ['**/gallery.spec.ts', '**/app-images.spec.ts'],
      use: { ...devices['Desktop Chrome'], baseURL: `http://localhost:${DEV_PORT}` },
    },
    {
      name: 'orbit',
      testMatch: ['**/orbit-*.spec.ts', '**/text-fit.spec.ts', '**/a11y.spec.ts'],
      use: { ...devices['Desktop Chrome'], baseURL: `http://localhost:${PREVIEW_PORT}` },
    },
    ...(WEBKIT
      ? [
          {
            name: 'webkit',
            testMatch: ['**/text-fit.spec.ts', '**/a11y.spec.ts', '**/orbit-smoke.spec.ts', '**/orbit-ui7b-calendar-tasks.spec.ts', '**/orbit-ui8a-tasks.spec.ts', '**/orbit-ui8b-consent.spec.ts'],
            use: { ...devices['Desktop Safari'], baseURL: `http://localhost:${PREVIEW_PORT}` },
          },
        ]
      : []),
  ],
  webServer: [
    { command: 'pnpm dev', url: `http://localhost:${DEV_PORT}`, reuseExistingServer: !CI },
    {
      command: `pnpm build && pnpm exec vite preview --port ${PREVIEW_PORT} --strictPort`,
      url: `http://localhost:${PREVIEW_PORT}`,
      reuseExistingServer: !CI,
      timeout: 120_000,
      // Builds the position lookup of the orbit in (src/features/orbit/orbitDebug.ts); a release build has none.
      env: { VITE_ORBIT_E2E: '1' },
    },
  ],
});
