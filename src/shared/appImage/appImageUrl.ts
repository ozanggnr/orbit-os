// Data URLs of composed app pictures for the DOM surfaces (dock, pill, pickers). One cache and one in-flight map,
// keyed by source, choice and app, so a picture is composed once however many surfaces show it.
// Uses `data:image/png;base64,...` rather than `blob:` so every window's strict CSP (`img-src 'self' data:`) permits
// the image without loosening CSP (FIX-1, ADR-0038 addendum).
import { composeAppImage, planetImage } from './compose';
import type { AppImageChoice } from './compose';
import { planetSpec } from './planetArt';

/** URL scheme produced by this module; checked against `tauri.conf.json` `img-src` in unit tests. */
export const APP_IMAGE_URL_SCHEME = 'data:' as const;

/** The PNG bytes of an app icon, or null when there are none. Given by the caller: this module does not use IPC. */
export type AppIconBytes = (id: string) => Promise<Uint8Array<ArrayBuffer> | null>;

const MAX_URLS = 256;
const urls = new Map<string, string>();
const fallbackUrls = new Map<string, string>();
const pending = new Map<string, Promise<string | null>>();

function remember(cache: Map<string, string>, key: string, url: string): void {
  cache.set(key, url);
  while (cache.size > MAX_URLS) {
    const oldest = cache.keys().next();
    if (oldest.done === true) return;
    cache.delete(oldest.value);
  }
}

function canvasDataUrl(canvas: HTMLCanvasElement): string | null {
  try {
    const url = canvas.toDataURL('image/png');
    return url.startsWith('data:image/') ? url : null;
  } catch {
    return null;
  } finally {
    canvas.width = 0;
    canvas.height = 0;
  }
}

/** Deterministic SVG planet fallback when 2D canvas encoding is unavailable (for example jsdom). */
function svgPlanetDataUrl(id: string): string {
  const spec = planetSpec(id);
  const base = `hsl(${Math.round(spec.hue)} ${Math.round(spec.saturation)}% ${Math.round(spec.lightness)}%)`;
  const light = `hsl(${Math.round(spec.accentHue)} ${Math.round(spec.saturation)}% ${Math.min(90, Math.round(spec.lightness) + 22)}%)`;
  const rim = `hsl(${Math.round(spec.hue)} ${Math.round(spec.saturation)}% ${Math.min(95, Math.round(spec.lightness) + 32)}%)`;
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">` +
    `<circle cx="32" cy="32" r="26" fill="${base}"/>` +
    `<circle cx="24" cy="24" r="14" fill="${light}" opacity="0.45"/>` +
    `<circle cx="32" cy="32" r="26" fill="none" stroke="${rim}" stroke-width="2" opacity="0.7"/>` +
    `</svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** Synchronous generated-planet `data:` URL for an app id. Used as the defensive `onError` fallback in `AppImage`. */
export function planetFallbackUrl(id: string): string {
  const known = fallbackUrls.get(id);
  if (known !== undefined) return known;
  let url: string | null;
  try {
    url = canvasDataUrl(planetImage(id).canvas);
  } catch {
    url = null;
  }
  const finalUrl = url ?? svgPlanetDataUrl(id);
  remember(fallbackUrls, id, finalUrl);
  return finalUrl;
}

export function cachedAppImageUrl(source: string, id: string, choice: AppImageChoice): string | null {
  return urls.get(`${source}|${choice}|${id}`) ?? null;
}

/** The URL of the picture for an app, composing it on first use. Resolves to null when nothing could be made. */
export function appImageUrl(
  source: string,
  id: string,
  choice: AppImageChoice,
  loadBytes: AppIconBytes,
): Promise<string | null> {
  const key = `${source}|${choice}|${id}`;
  const known = urls.get(key);
  if (known !== undefined) return Promise.resolve(known);
  const running = pending.get(key);
  if (running !== undefined) return running;
  const job = (async () => {
    const bytes = choice === 'planets' ? null : await loadBytes(id).catch(() => null);
    let url: string | null;
    try {
      const result = await composeAppImage(id, bytes, choice);
      url = canvasDataUrl(result.canvas);
    } catch {
      url = null;
    }
    const finalUrl = url ?? planetFallbackUrl(id);
    remember(urls, key, finalUrl);
    return finalUrl;
  })().finally(() => {
    pending.delete(key);
  });
  pending.set(key, job);
  return job;
}

/** Clears in-memory URL caches (tests only). */
export function resetAppImageUrlCache(): void {
  urls.clear();
  fallbackUrls.clear();
  pending.clear();
}
