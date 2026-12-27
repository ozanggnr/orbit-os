// Dev-only orbit benchmark page (`#perf`). Drives the real controller and renderer with 24 app planets
// plus Day ring arcs, simulating pointer movement and click ripples with galaxy effects on vs off.
import { useEffect, useRef } from 'react';
import type { ReactElement } from 'react';
import { OrbitController } from '../features/orbit/OrbitController';
import { estimateGalaxyTextureBytes } from '../renderer/galaxy';
import { OrbitRenderer } from '../renderer/OrbitRenderer';
import { paletteFor } from '../renderer/palette';
import { DARK_COLORS } from '../ui/tokens';
import { DEMO_SMALL_COUNT, demoCountFromSearch, demoOrbitApps } from './demoPlanets';

export interface PerfPassResult {
  readonly requestedPlanets: number;
  readonly drawnPlanets: number;
  readonly frames: number;
  readonly effects: boolean;
  readonly backgroundTextureMB: number;
  readonly frameMs: { readonly p50: number; readonly p95: number; readonly max: number };
  readonly engineMs: { readonly p50: number; readonly p95: number; readonly max: number };
  readonly renderMs: { readonly p50: number; readonly p95: number; readonly max: number };
  readonly viewport: { readonly width: number; readonly height: number };
}

const WARMUP_FRAMES = 60;
const POINTER_RADIUS_PX = 240;
const POINTER_STEP_RAD = 0.06;
const RIPPLE_EVERY_FRAMES = 90;

function percentile(sorted: readonly number[], fraction: number): number {
  if (sorted.length === 0) return 0;
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * fraction))] ?? 0;
}

function summarize(values: readonly number[]): { p50: number; p95: number; max: number } {
  const sorted = [...values].sort((a, b) => a - b);
  return { p50: percentile(sorted, 0.5), p95: percentile(sorted, 0.95), max: sorted[sorted.length - 1] ?? 0 };
}

function nextFrame(): Promise<number> {
  return new Promise((resolve) => requestAnimationFrame(resolve));
}

export function PerfPage(): ReactElement {
  const hostRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (host === null) return undefined;
    const count = demoCountFromSearch(window.location.search) ?? DEMO_SMALL_COUNT;
    const { planets, display } = demoOrbitApps(count);
    const width = host.clientWidth;
    const height = host.clientHeight;
    const controller = new OrbitController({
      planets,
      viewport: { width, height, devicePixelRatio: 1, monitorId: 'primary' },
    });
    let renderer: OrbitRenderer | null = null;
    let cancelled = false;
    const target = window as unknown as Record<string, unknown>;

    void OrbitRenderer.create({
      host,
      width,
      height,
      devicePixelRatio: 1,
      palette: paletteFor(DARK_COLORS),
      onStatus: () => undefined,
      onIconLoaded: () => controller.requestRedraw(),
    }).then((created) => {
      if (cancelled) {
        created.destroy();
        return;
      }
      renderer = created;
      created.setIcons(new Map([...display].map(([id, entry]) => [id, entry.icon] as const)));

      const runPass = async (frames: number, effects: boolean): Promise<PerfPassResult> => {
        created.setGalaxyEffectsEnabled(effects);
        const frameTimes: number[] = [];
        const engineTimes: number[] = [];
        const renderTimes: number[] = [];
        let drawn = 0;
        let last = await nextFrame();
        for (let index = 0; index < frames + WARMUP_FRAMES; index += 1) {
          const angle = index * POINTER_STEP_RAD;
          const px = width / 2 + Math.cos(angle) * POINTER_RADIUS_PX;
          const py = height / 2 + Math.sin(angle) * POINTER_RADIUS_PX;
          controller.pointerMove(px, py);
          if (effects) {
            created.setParallax((px / Math.max(1, width)) * 2 - 1, (py / Math.max(1, height)) * 2 - 1, false, px, py);
            if (index % RIPPLE_EVERY_FRAMES === 0) created.pointerClick(px, py, false);
          }
          const start = performance.now();
          const scene = controller.tick();
          const afterEngine = performance.now();
          if (scene !== null) {
            created.draw(scene);
            drawn = scene.planets.length;
          }
          const afterRender = performance.now();
          const now = await nextFrame();
          if (index >= WARMUP_FRAMES) {
            frameTimes.push(now - last);
            engineTimes.push(afterEngine - start);
            renderTimes.push(afterRender - afterEngine);
          }
          last = now;
        }
        return {
          requestedPlanets: count,
          drawnPlanets: drawn,
          frames,
          effects,
          backgroundTextureMB: Number((estimateGalaxyTextureBytes() / (1024 * 1024)).toFixed(2)),
          frameMs: summarize(frameTimes),
          engineMs: summarize(engineTimes),
          renderMs: summarize(renderTimes),
          viewport: { width, height },
        };
      };

      target['__orbitPerf'] = {
        ready: true,
        run: (frames: number, options?: { readonly effects?: boolean }): Promise<PerfPassResult> =>
          runPass(frames, options?.effects ?? true),
      };
    });

    return () => {
      cancelled = true;
      delete target['__orbitPerf'];
      renderer?.destroy();
    };
  }, []);

  return <div ref={hostRef} style={{ position: 'fixed', inset: 0 }} data-testid="perf-host" />;
}
