import { describe, expect, it, vi } from 'vitest';
import { forcedColorsActive, forcedPalette, resolveFromDocument, watchForcedColors } from './forcedColors';
import type { SystemColorKeyword } from './forcedColors';
import { isLightPalette, parseColor } from './palette';

const BLACK_ON_WHITE: Record<SystemColorKeyword, string> = {
  Canvas: 'rgb(255, 255, 255)',
  CanvasText: 'rgb(0, 0, 0)',
  ButtonFace: 'rgb(240, 240, 240)',
  ButtonText: 'rgb(0, 0, 0)',
  Highlight: 'rgb(0, 0, 255)',
  HighlightText: 'rgb(255, 255, 255)',
  GrayText: 'rgb(109, 109, 109)',
};
const WHITE_ON_BLACK: Record<SystemColorKeyword, string> = {
  Canvas: 'rgb(0, 0, 0)',
  CanvasText: 'rgb(255, 255, 255)',
  ButtonFace: 'rgb(0, 0, 0)',
  ButtonText: 'rgb(255, 255, 255)',
  Highlight: 'rgb(26, 235, 255)',
  HighlightText: 'rgb(0, 0, 0)',
  GrayText: 'rgb(63, 242, 63)',
};

describe('forcedPalette', () => {
  it('draws on the system Canvas color and asks for a flat background', () => {
    const palette = forcedPalette((keyword) => BLACK_ON_WHITE[keyword]);
    expect(palette.flat).toBe(true);
    expect(palette.canvas).toEqual(parseColor('rgb(255, 255, 255)'));
    expect(palette.surface).toEqual(palette.canvas);
    expect(palette.hubGlow).toEqual(palette.canvas);
  });

  it('draws rings, names and icons in the system text colors, never in an orbit hue', () => {
    const palette = forcedPalette((keyword) => WHITE_ON_BLACK[keyword]);
    const text = parseColor('rgb(255, 255, 255)');
    for (const color of [palette.ring, palette.orbitFavorites, palette.orbitFrequentText, palette.orbitNowText, palette.planetIcon]) {
      expect(color).toEqual(text);
    }
    expect(palette.focus).toEqual(parseColor('rgb(26, 235, 255)'));
    expect(palette.urgent).toEqual(palette.focus);
  });

  it('keeps every drawn text color different from the canvas, in both polarities', () => {
    for (const theme of [BLACK_ON_WHITE, WHITE_ON_BLACK]) {
      const palette = forcedPalette((keyword) => theme[keyword]);
      for (const text of [palette.orbitFavoritesText, palette.orbitDayText, palette.textMuted, palette.planetIcon]) {
        expect(text.color).not.toBe(palette.canvas.color);
      }
    }
    expect(isLightPalette(forcedPalette((keyword) => BLACK_ON_WHITE[keyword]))).toBe(true);
    expect(isLightPalette(forcedPalette((keyword) => WHITE_ON_BLACK[keyword]))).toBe(false);
  });

  it('refuses a color it cannot read instead of drawing a wrong one', () => {
    expect(() => forcedPalette(() => 'color(display-p3 1 0 0)')).toThrow(/Unsupported color/);
  });
});

describe('forced colors detection', () => {
  const fakeWindow = (matches: boolean): Pick<Window, 'matchMedia'> => ({
    matchMedia: vi.fn(() => ({ matches, addEventListener: vi.fn(), removeEventListener: vi.fn() }) as unknown as MediaQueryList),
  });

  it('reads the forced-colors media query', () => {
    expect(forcedColorsActive(fakeWindow(true))).toBe(true);
    expect(forcedColorsActive(fakeWindow(false))).toBe(false);
  });

  it('listens to every query that can change the system colors and stops listening on cleanup', () => {
    const add = vi.fn();
    const remove = vi.fn();
    const win: Pick<Window, 'matchMedia'> = {
      matchMedia: () => ({ matches: false, addEventListener: add, removeEventListener: remove }) as unknown as MediaQueryList,
    };
    const onChange = vi.fn();
    const stop = watchForcedColors(win, onChange);
    expect(add).toHaveBeenCalledTimes(3);
    stop();
    expect(remove).toHaveBeenCalledTimes(3);
    expect(remove.mock.calls.map((call) => call[1])).toEqual(add.mock.calls.map((call) => call[1]));
  });

  it('resolves keywords through a probe element and removes it again', () => {
    const appended: { style: { color: string }; remove: () => void }[] = [];
    const fakeDocument = {
      createElement: () => {
        const probe = { style: { color: '' }, remove: vi.fn() };
        appended.push(probe);
        return probe;
      },
      body: { appendChild: vi.fn() },
      defaultView: { getComputedStyle: (probe: { style: { color: string } }) => ({ color: `resolved(${probe.style.color})` }) },
    } as unknown as Document;
    expect(resolveFromDocument(fakeDocument)('CanvasText')).toBe('resolved(CanvasText)');
    expect(appended).toHaveLength(1);
    expect(appended[0]?.remove).toHaveBeenCalledTimes(1);
  });
});
