// Mocked Tauri IPC for browser tests of the production build. The backend itself lives in src/dev/mockBackend.ts
// (shared with `pnpm dev`); this file installs it into a Playwright page and reads the recorded calls.
import type { Page } from '@playwright/test';
import { installMockBackend } from '../../../src/dev/mockBackend';
import type { MockCall, MockOptions } from '../../../src/dev/mockBackend';

export { FIXTURE_PLANETS } from '../../../src/dev/mockBackend';
export type { MockCall, MockOptions, MockPlanet } from '../../../src/dev/mockBackend';

export async function installMockIpc(page: Page, options: MockOptions): Promise<void> {
  await page.addInitScript(installMockBackend, options);
}

export async function mockCalls(page: Page): Promise<MockCall[]> {
  return page.evaluate(() => (window as unknown as { __ORBIT_MOCK_CALLS__: MockCall[] }).__ORBIT_MOCK_CALLS__.slice());
}
