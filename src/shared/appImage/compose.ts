// Builds the one picture an app gets, on every surface (UI-8a, ADR-0038): its icon on a backing disc chosen from the
// icon's own luminance, or a generated planet when the icon cannot be shown. Canvas only: no Pixi, no IPC, no React.
import { backingColor, classifyRgba } from './classify';
import type { IconVerdict } from './classify';
import { PLANET_PX, drawPlanet, planetSpec } from './planetArt';

/** Which picture an app gets. Mirrors the `appImages` setting. */
export type AppImageChoice = 'auto' | 'icons' | 'planets';

/** Side of the picture in px. The icon is classified at this size too. */
export const APP_IMAGE_PX = PLANET_PX;
/** Share of the disc that the icon fills. */
const ICON_FILL = 0.68;
const SAMPLE_PX = 48;

export interface AppImageResult {
  readonly canvas: HTMLCanvasElement;
  /** `icon` when the app's icon is shown, `planet` when a generated planet is. */
  readonly kind: 'icon' | 'planet';
  readonly verdict: IconVerdict | null;
}

let sampleContext: CanvasRenderingContext2D | null = null;

function newCanvas(size: number, readFrequently = false): { canvas: HTMLCanvasElement; context: CanvasRenderingContext2D } {
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const context = readFrequently ? canvas.getContext('2d', { willReadFrequently: true }) : canvas.getContext('2d');
  if (context === null) throw new Error('2D canvas is not available');
  return { canvas, context };
}

function getSampleContext(): CanvasRenderingContext2D {
  if (sampleContext === null) sampleContext = newCanvas(SAMPLE_PX, true).context;
  sampleContext.clearRect(0, 0, SAMPLE_PX, SAMPLE_PX);
  return sampleContext;
}

/** Releases the shared classifier scratch canvas (tests only). */
export function resetClassifyScratchCanvas(): void {
  if (sampleContext !== null) {
    sampleContext.canvas.width = 0;
    sampleContext.canvas.height = 0;
    sampleContext = null;
  }
}

/** The generated planet of an app id. */
export function planetImage(id: string): AppImageResult {
  const { canvas, context } = newCanvas(APP_IMAGE_PX);
  drawPlanet(context, APP_IMAGE_PX, planetSpec(id));
  return { canvas, kind: 'planet', verdict: null };
}

/** Classifies an icon from a small copy of it, so the cost does not depend on the icon's size. */
export function classifyBitmap(bitmap: ImageBitmap): IconVerdict {
  const context = getSampleContext();
  context.drawImage(bitmap, 0, 0, SAMPLE_PX, SAMPLE_PX);
  return classifyRgba(context.getImageData(0, 0, SAMPLE_PX, SAMPLE_PX).data);
}

function iconImage(bitmap: ImageBitmap, verdict: IconVerdict): AppImageResult {
  const { canvas, context } = newCanvas(APP_IMAGE_PX);
  const size = APP_IMAGE_PX;
  context.fillStyle = backingColor(verdict.backing);
  context.beginPath();
  context.arc(size / 2, size / 2, size / 2 - 2, 0, Math.PI * 2);
  context.fill();
  const edge = size * ICON_FILL;
  context.imageSmoothingQuality = 'high';
  context.drawImage(bitmap, (size - edge) / 2, (size - edge) / 2, edge, edge);
  return { canvas, kind: 'icon', verdict };
}

/** Decodes PNG bytes, or null when they are empty or not a picture. */
export async function decodeIcon(bytes: Uint8Array<ArrayBuffer> | null): Promise<ImageBitmap | null> {
  if (bytes === null || bytes.byteLength === 0) return null;
  try {
    return await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
  } catch {
    return null;
  }
}

/**
 * The picture for an app. `planets` never reads the icon. `icons` shows the icon whenever there is one, even a
 * poor one, still on its backing. `auto` falls back to a planet when the icon is a speck or one flat tile.
 */
export async function composeAppImage(
  id: string,
  bytes: Uint8Array<ArrayBuffer> | null,
  choice: AppImageChoice,
): Promise<AppImageResult> {
  if (choice === 'planets') return planetImage(id);
  const bitmap = await decodeIcon(bytes);
  if (bitmap === null) return planetImage(id);
  try {
    const verdict = classifyBitmap(bitmap);
    if (choice === 'auto' && !verdict.usable) return planetImage(id);
    return iconImage(bitmap, verdict);
  } finally {
    bitmap.close();
  }
}
