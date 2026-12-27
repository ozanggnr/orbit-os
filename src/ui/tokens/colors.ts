// Semantic color tokens (M8b-2 art direction). Components never see raw hexes, only these names.
// Dark: blue-tinged void black. Light: warm archival paper. Three domain hues + violet brand accent.

export const PALETTE = {
  void: '#06070f',
  paper: '#f5f2eb',
  violet300: '#a78bfa',
  violet400: '#8b5cf6',
  violet600: '#6d28d9',
  violet700: '#5b21b6',
  cyan400: '#22d3ee',
  cyan300: '#67e8f9',
  cyan700: '#0e7490',
  amber400: '#f59e0b',
  amber300: '#fcd34d',
  amber700: '#92400e',
  indigo400: '#818cf8',
  indigo300: '#a5b4fc',
  indigo700: '#4338ca',
  slate400: '#94a3b8',
  slate300: '#cbd5e1',
  slate600: '#475569',
  slate700: '#334155',
  teal400: '#2dd4bf',
  teal300: '#5eead4',
  teal700: '#0f766e',
  teal800: '#115e59',
  teal900: '#134e4a',
  white: '#ffffff',
} as const;

/** Orbit tints: one hue per orbit, shared by ring, planets, palette rows and island sections. */
export const ORBIT_TINTS = ['favorites', 'frequent', 'day', 'now', 'projects'] as const;
export type OrbitTint = (typeof ORBIT_TINTS)[number];
type OrbitKey = `orbit${Capitalize<OrbitTint>}`;
type OrbitColorTokens = { readonly [K in OrbitKey | `${OrbitKey}Text` | `${OrbitKey}Subtle`]: string };

export interface ColorTokens extends OrbitColorTokens {
  /** Surface ladder, lowest to highest: canvas, surface, raised, overlay. Each step is at least 1.02:1 apart. */
  readonly canvas: string;
  readonly surface: string;
  readonly raised: string;
  readonly overlay: string;
  /** Neutral selected-row fill and its 2px edge marker (selection is not the brand accent). */
  readonly select: string;
  readonly selectEdge: string;
  readonly scrim: string;
  readonly text: string;
  readonly textSecondary: string;
  readonly textMuted: string;
  readonly textDisabled: string;
  readonly textOnAccent: string;
  readonly border: string;
  readonly borderStrong: string;
  readonly highlight: string;
  readonly accent: string;
  readonly accentHover: string;
  readonly accentPressed: string;
  readonly accentText: string;
  readonly accentSubtle: string;
  /** Engineering domain (repos, sessions, builds, skills): cool cyan. */
  readonly domainEng: string;
  readonly domainEngText: string;
  readonly domainEngSubtle: string;
  /** Time & business domain (meetings, tasks, Day ring): warm amber. */
  readonly domainTime: string;
  readonly domainTimeText: string;
  readonly domainTimeSubtle: string;
  /** Local apps & tools domain: slate-indigo. */
  readonly domainTool: string;
  readonly domainToolText: string;
  readonly domainToolSubtle: string;
  readonly success: string;
  readonly successSubtle: string;
  readonly warning: string;
  readonly warningSubtle: string;
  readonly danger: string;
  readonly dangerSubtle: string;
  readonly info: string;
  readonly infoSubtle: string;
  readonly hover: string;
  readonly pressed: string;
  readonly focus: string;
  readonly materialFill: string;
  readonly materialBorder: string;
  readonly glow: string;
}

export const DARK_COLORS: ColorTokens = {
  canvas: PALETTE.void,
  surface: '#0b0e1b',
  raised: '#11152a',
  overlay: '#181d36',
  select: 'rgba(220, 232, 255, 0.09)',
  selectEdge: 'rgba(236, 241, 255, 0.72)',
  scrim: 'rgba(3, 4, 10, 0.72)',
  text: '#f5f7fc',
  textSecondary: '#b8bfd6',
  textMuted: '#8e96b2',
  textDisabled: '#666e8a',
  textOnAccent: PALETTE.white,
  border: 'rgba(210, 224, 255, 0.11)',
  borderStrong: 'rgba(210, 224, 255, 0.42)',
  highlight: 'rgba(255, 255, 255, 0.08)',
  accent: PALETTE.violet600,
  accentHover: '#7c3aed',
  accentPressed: PALETTE.violet700,
  accentText: PALETTE.violet300,
  accentSubtle: 'rgba(139, 92, 246, 0.16)',
  domainEng: PALETTE.cyan400,
  domainEngText: PALETTE.cyan300,
  domainEngSubtle: 'rgba(34, 211, 238, 0.13)',
  domainTime: PALETTE.amber400,
  domainTimeText: PALETTE.amber300,
  domainTimeSubtle: 'rgba(245, 158, 11, 0.14)',
  domainTool: PALETTE.indigo400,
  domainToolText: PALETTE.indigo300,
  domainToolSubtle: 'rgba(129, 140, 248, 0.14)',
  success: '#34d399',
  successSubtle: 'rgba(52, 211, 153, 0.14)',
  warning: '#fb923c',
  warningSubtle: 'rgba(251, 146, 60, 0.14)',
  danger: '#fb7185',
  dangerSubtle: 'rgba(251, 113, 133, 0.14)',
  info: '#60a5fa',
  infoSubtle: 'rgba(96, 165, 250, 0.13)',
  hover: 'rgba(220, 232, 255, 0.06)',
  pressed: 'rgba(220, 232, 255, 0.11)',
  focus: '#c4b5fd',
  materialFill: 'rgba(11, 14, 27, 0.84)',
  materialBorder: 'rgba(210, 224, 255, 0.12)',
  glow: 'rgba(139, 92, 246, 0.42)',
  orbitFavorites: PALETTE.indigo400,
  orbitFavoritesText: PALETTE.indigo300,
  orbitFavoritesSubtle: 'rgba(129, 140, 248, 0.14)',
  orbitFrequent: PALETTE.slate400,
  orbitFrequentText: PALETTE.slate300,
  orbitFrequentSubtle: 'rgba(148, 163, 184, 0.14)',
  orbitDay: PALETTE.amber400,
  orbitDayText: PALETTE.amber300,
  orbitDaySubtle: 'rgba(245, 158, 11, 0.14)',
  orbitNow: PALETTE.cyan400,
  orbitNowText: PALETTE.cyan300,
  orbitNowSubtle: 'rgba(34, 211, 238, 0.13)',
  orbitProjects: PALETTE.teal400,
  orbitProjectsText: PALETTE.teal300,
  orbitProjectsSubtle: 'rgba(45, 212, 191, 0.13)',
};

export const LIGHT_COLORS: ColorTokens = {
  canvas: PALETTE.paper,
  surface: '#f9f7f1',
  raised: '#fdfcf8',
  overlay: '#ffffff',
  select: 'rgba(28, 25, 23, 0.07)',
  selectEdge: 'rgba(28, 25, 23, 0.7)',
  scrim: 'rgba(22, 22, 31, 0.42)',
  text: '#16161f',
  textSecondary: '#43465c',
  textMuted: '#585c74',
  textDisabled: '#8b8ea3',
  textOnAccent: PALETTE.white,
  border: 'rgba(28, 25, 23, 0.13)',
  borderStrong: 'rgba(28, 25, 23, 0.56)',
  highlight: 'rgba(255, 255, 255, 0.8)',
  accent: PALETTE.violet600,
  accentHover: PALETTE.violet700,
  accentPressed: '#4c1d95',
  accentText: PALETTE.violet600,
  accentSubtle: 'rgba(109, 40, 217, 0.1)',
  domainEng: PALETTE.cyan700,
  domainEngText: '#155e75',
  domainEngSubtle: 'rgba(14, 116, 144, 0.1)',
  domainTime: '#b45309',
  domainTimeText: PALETTE.amber700,
  domainTimeSubtle: 'rgba(180, 83, 9, 0.11)',
  domainTool: PALETTE.indigo700,
  domainToolText: PALETTE.indigo700,
  domainToolSubtle: 'rgba(67, 56, 202, 0.1)',
  success: '#065f46',
  successSubtle: 'rgba(4, 120, 87, 0.1)',
  warning: '#9a3412',
  warningSubtle: 'rgba(154, 52, 18, 0.11)',
  danger: '#be123c',
  dangerSubtle: 'rgba(190, 18, 60, 0.09)',
  info: '#1d4ed8',
  infoSubtle: 'rgba(29, 78, 216, 0.1)',
  hover: 'rgba(28, 25, 23, 0.05)',
  pressed: 'rgba(28, 25, 23, 0.1)',
  focus: '#5b21b6',
  materialFill: 'rgba(249, 247, 241, 0.88)',
  materialBorder: 'rgba(28, 25, 23, 0.13)',
  glow: 'rgba(109, 40, 217, 0.24)',
  orbitFavorites: PALETTE.indigo700,
  orbitFavoritesText: PALETTE.indigo700,
  orbitFavoritesSubtle: 'rgba(67, 56, 202, 0.1)',
  orbitFrequent: PALETTE.slate700,
  orbitFrequentText: PALETTE.slate700,
  orbitFrequentSubtle: 'rgba(71, 85, 105, 0.1)',
  orbitDay: PALETTE.amber700,
  orbitDayText: PALETTE.amber700,
  orbitDaySubtle: 'rgba(180, 83, 9, 0.11)',
  orbitNow: '#155e75',
  orbitNowText: '#155e75',
  orbitNowSubtle: 'rgba(14, 116, 144, 0.1)',
  orbitProjects: PALETTE.teal800,
  orbitProjectsText: PALETTE.teal900,
  orbitProjectsSubtle: 'rgba(15, 118, 110, 0.1)',
};

export type Theme = 'dark' | 'light';
export const THEMES: Readonly<Record<Theme, ColorTokens>> = { dark: DARK_COLORS, light: LIGHT_COLORS };

type ColorKey = keyof ColorTokens;
interface Pair {
  readonly fg: ColorKey;
  readonly bg: ColorKey;
  /** Large text (18px+ or 14px bold+) needs 3:1 instead of 4.5:1. */
  readonly large?: boolean;
}

const TEXT_ROLES: readonly ColorKey[] = [
  'text',
  'textSecondary',
  'textMuted',
  'accentText',
  'domainEngText',
  'domainTimeText',
  'domainToolText',
  'success',
  'warning',
  'danger',
  'info',
  'orbitFavoritesText',
  'orbitFrequentText',
  'orbitDayText',
  'orbitNowText',
  'orbitProjectsText',
];
const TEXT_SURFACES: readonly ColorKey[] = ['canvas', 'surface', 'raised', 'overlay'];

/** Every text/surface pair the UI uses. The contrast test walks this list for both themes. */
export const CONTRAST_PAIRS: readonly Pair[] = [
  ...TEXT_ROLES.flatMap((fg) => TEXT_SURFACES.map((bg) => ({ fg, bg }))),
  { fg: 'textOnAccent', bg: 'accent' },
  { fg: 'textOnAccent', bg: 'accentHover' },
  { fg: 'textOnAccent', bg: 'accentPressed' },
  { fg: 'text', bg: 'materialFill' },
  { fg: 'textSecondary', bg: 'materialFill' },
  { fg: 'domainEngText', bg: 'domainEngSubtle' },
  { fg: 'domainTimeText', bg: 'domainTimeSubtle' },
  { fg: 'domainToolText', bg: 'domainToolSubtle' },
  { fg: 'success', bg: 'successSubtle' },
  { fg: 'warning', bg: 'warningSubtle' },
  { fg: 'danger', bg: 'dangerSubtle' },
  { fg: 'info', bg: 'infoSubtle' },
  { fg: 'accentText', bg: 'accentSubtle' },
  { fg: 'orbitFavoritesText', bg: 'orbitFavoritesSubtle' },
  { fg: 'orbitFrequentText', bg: 'orbitFrequentSubtle' },
  { fg: 'orbitDayText', bg: 'orbitDaySubtle' },
  { fg: 'orbitNowText', bg: 'orbitNowSubtle' },
  { fg: 'orbitProjectsText', bg: 'orbitProjectsSubtle' },
  { fg: 'text', bg: 'select' },
  { fg: 'selectEdge', bg: 'surface', large: true },
  { fg: 'text', bg: 'hover' },
  { fg: 'text', bg: 'pressed' },
  // Non-text UI (focus ring, control borders, orbit tints) needs 3:1 (WCAG 1.4.11); modelled as large.
  { fg: 'focus', bg: 'canvas', large: true },
  { fg: 'focus', bg: 'surface', large: true },
  { fg: 'borderStrong', bg: 'surface', large: true },
  { fg: 'orbitFavorites', bg: 'canvas', large: true },
  { fg: 'orbitFrequent', bg: 'canvas', large: true },
  { fg: 'orbitDay', bg: 'canvas', large: true },
  { fg: 'orbitNow', bg: 'canvas', large: true },
  { fg: 'orbitProjects', bg: 'canvas', large: true },
];
