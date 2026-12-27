// @vitest-environment jsdom
import { cleanup, fireEvent, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppImage } from './AppImage';
import { APP_IMAGE_URL_SCHEME, appImageUrl, planetFallbackUrl, resetAppImageUrlCache } from './appImageUrl';

vi.mock('./useAppImageChoice', () => ({
  useAppImageChoice: () => 'auto' as const,
}));

describe('AppImage and appImageUrl', () => {
  beforeEach(() => {
    resetAppImageUrlCache();
  });

  afterEach(() => {
    cleanup();
  });

  it('produces a data: URL (never blob:) so strict img-src CSP permits every surface', async () => {
    const url = await appImageUrl('app', 'apps:code', 'auto', async () => null);
    expect(url).not.toBeNull();
    expect(url?.startsWith(APP_IMAGE_URL_SCHEME)).toBe(true);
    expect(url?.startsWith('blob:')).toBe(false);
  });

  it('renders a data: URL even when loadBytes rejects', async () => {
    const { container } = render(
      <AppImage
        source="app"
        id="apps:broken"
        loadBytes={() => Promise.reject(new Error('not found'))}
        size={24}
        placeholder={<span data-testid="placeholder" />}
      />,
    );
    await waitFor(() => {
      const img = container.querySelector('img[data-app-image]');
      expect(img).not.toBeNull();
      expect(img?.getAttribute('src')?.startsWith('data:image/')).toBe(true);
    });
  });

  it('swaps to a deterministic generated planet picture on img onError and never loops', async () => {
    const { container } = render(
      <AppImage
        source="app"
        id="apps:fallback-test"
        loadBytes={async () => null}
        size={24}
      />,
    );
    await waitFor(() => {
      expect(container.querySelector('img[data-app-image]')).not.toBeNull();
    });
    const img = container.querySelector('img[data-app-image]') as HTMLImageElement;
    expect(img.getAttribute('data-app-image-fallback')).toBeNull();

    fireEvent.error(img);

    await waitFor(() => {
      expect(img.getAttribute('data-app-image-fallback')).toBe('true');
      expect(img.getAttribute('src')).toBe(planetFallbackUrl('apps:fallback-test'));
      expect(img.getAttribute('src')?.startsWith('data:image/')).toBe(true);
    });

    // Firing error a second time stays on the fallback and does not throw or clear src.
    fireEvent.error(img);
    expect(img.getAttribute('src')).toBe(planetFallbackUrl('apps:fallback-test'));
  });
});
