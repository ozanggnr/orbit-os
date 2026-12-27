// Small view state. No router: the shell shows one view at a time (the project plan §1.6).
import { create } from 'zustand';

export type View = 'orbit' | 'settings' | 'palette';

export interface UiState {
  readonly view: View;
  /** Optional orbit id filter when the palette was opened from an orbit's "+N" overflow planet. */
  readonly paletteOrbitFilter: string | null;
  /** Optional Settings section id requested by an external surface (e.g. Island Agenda -> Accounts). */
  readonly settingsSection: string | null;
  /**
   * Fallback for this session when the stored `onboardingCompleted` setting cannot be read or written
   * (for example in a browser without Tauri). The stored setting is the source of truth.
   */
  readonly onboardingComplete: boolean;
  /** The orbit, or the panel that replaces it without WebGL, is on screen. */
  readonly hasDrawnOrbit: boolean;
  readonly reportOrbitFrame: () => void;
  /** The orbit came back after another view (palette, Settings); it should take keyboard focus again. */
  readonly focusOrbitOnReturn: boolean;
  readonly clearOrbitReturn: () => void;
  readonly navigate: (view: View) => void;
  readonly openSettings: (section?: string | null) => void;
  readonly clearSettingsSection: () => void;
  readonly openPalette: (orbitFilter?: string | null) => void;
  readonly completeOnboarding: () => void;
}

export const useUiStore = create<UiState>()((set) => ({
  view: 'orbit',
  paletteOrbitFilter: null,
  settingsSection: null,
  onboardingComplete: false,
  hasDrawnOrbit: false,
  reportOrbitFrame: () => set({ hasDrawnOrbit: true }),
  focusOrbitOnReturn: false,
  clearOrbitReturn: () => set({ focusOrbitOnReturn: false }),
  navigate: (view) =>
    set((state) => ({
      view,
      paletteOrbitFilter: null,
      settingsSection: null,
      focusOrbitOnReturn: view === 'orbit' && state.view !== 'orbit',
    })),
  openSettings: (section = null) => set({ view: 'settings', paletteOrbitFilter: null, settingsSection: section }),
  clearSettingsSection: () => set({ settingsSection: null }),
  openPalette: (orbitFilter = null) => set({ view: 'palette', paletteOrbitFilter: orbitFilter }),
  completeOnboarding: () => set({ onboardingComplete: true }),
}));
