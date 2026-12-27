// Non-color tokens: space (8pt grid), radius, elevation, z-layers, type scale.

/** 8pt grid. 4 is the single half-step, for hairlines and icon padding only. */
export const SPACE = {
  0: 0,
  hair: 4,
  1: 8,
  2: 16,
  3: 24,
  4: 32,
  5: 40,
  6: 48,
  8: 64,
  10: 80,
} as const;
export type SpaceToken = keyof typeof SPACE;

/** Control heights; 44 is the minimum hit area for planets and touch-sized targets (the project plan §1.6). */
export const SIZE = {
  controlSm: 32,
  controlMd: 40,
  hit: 44,
  iconBadge: 12,
  icon: 16,
  iconMd: 20,
  iconLg: 24,
  switchTrack: 40,
  switchThumb: 16,
  /** Height of the bottom fade over scrolling lists; the list pads and scroll-pads by the same amount. */
  listFade: 24,
  /** Bottom clearance for bottom-edge orbit controls when Desktop mode auto-hides the Windows taskbar (ADR-0039). */
  taskbarRevealInset: 48,
  popoverMin: 192,
  dialogMax: 480,
  panelMax: 720,
} as const;

export const RADIUS = { sm: 4, md: 8, lg: 12, xl: 16, full: 9999 } as const;

export interface ElevationTokens {
  /** Flat edge: 1px border only, for cards on a surface step (no top highlight). */
  readonly edge: string;
  readonly e1: string;
  readonly e2: string;
  readonly e3: string;
  /** Hairline recipe: 1px edge plus a top inner highlight. Layered on every raised surface. */
  readonly hairline: string;
}

/**
 * e1: cards on a surface step. e2: floating chrome (island, dock, palette, menus). e3: dialogs.
 * Shadows are tinted to the canvas hue (blue-black in dark, warm ink in light), never neutral grey.
 */
export const ELEVATION: Readonly<Record<'dark' | 'light', ElevationTokens>> = {
  dark: {
    edge: 'inset 0 0 0 1px var(--color-border)',
    e1: '0 1px 2px rgba(3, 5, 16, 0.45)',
    e2: '0 12px 32px rgba(3, 5, 16, 0.55), 0 2px 6px rgba(3, 5, 16, 0.4)',
    e3: '0 24px 64px rgba(3, 5, 16, 0.65), 0 4px 12px rgba(3, 5, 16, 0.45)',
    hairline: 'inset 0 0 0 1px var(--color-border), inset 0 1px 0 var(--color-highlight)',
  },
  light: {
    edge: 'inset 0 0 0 1px var(--color-border)',
    e1: '0 1px 2px rgba(52, 40, 20, 0.1)',
    e2: '0 12px 32px rgba(52, 40, 20, 0.16), 0 2px 6px rgba(52, 40, 20, 0.1)',
    e3: '0 24px 64px rgba(52, 40, 20, 0.24), 0 4px 12px rgba(52, 40, 20, 0.12)',
    hairline: 'inset 0 0 0 1px var(--color-border), inset 0 1px 0 var(--color-highlight)',
  },
};

export const Z = { base: 0, panel: 100, menu: 200, dialog: 300, toast: 400, tooltip: 500 } as const;

export const FOCUS_RING = { width: 2, offset: 2 } as const;

export interface TypeStep {
  /** px */
  readonly size: number;
  /** px */
  readonly lineHeight: number;
  /** em */
  readonly tracking: number;
}

/** Type scale; 11px floor. Small sizes open up slightly, large sizes tighten. Caps tracking is for ring names only. */
export const TYPE = {
  caption: { size: 11, lineHeight: 16, tracking: 0.04 },
  footnote: { size: 12, lineHeight: 16, tracking: 0.01 },
  small: { size: 13, lineHeight: 20, tracking: 0 },
  body: { size: 15, lineHeight: 24, tracking: -0.01 },
  headline: { size: 18, lineHeight: 28, tracking: -0.014 },
  title3: { size: 24, lineHeight: 32, tracking: -0.02 },
  title2: { size: 30, lineHeight: 36, tracking: -0.022 },
  title1: { size: 40, lineHeight: 44, tracking: -0.026 },
} as const satisfies Record<string, TypeStep>;
export type TypeToken = keyof typeof TYPE;
export const TYPE_FLOOR_PX = 11;

/** One stroke width for every icon (lucide `strokeWidth`). Sizes come from `SIZE.iconBadge/icon/iconMd/iconLg`. */
export const ICON_STROKE = 1.5;

export const WEIGHT = { light: 300, regular: 400, medium: 500, semibold: 600 } as const;

export const FONT_FAMILY = {
  sans: '"Inter Variable", system-ui, sans-serif',
  mono: '"JetBrains Mono Variable", ui-monospace, monospace',
} as const;

/** Clocks and counters: fixed-width digits so they do not jitter. */
export const NUMERIC_TABULAR = 'tabular-nums';
