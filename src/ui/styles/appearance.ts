// Theme and motion settings -> data-theme / data-motion on the root element.
import { useEffect, useSyncExternalStore } from 'react';
import type { Motion, Theme } from '../../ipc/generated';

export type ResolvedTheme = 'dark' | 'light';
export type ResolvedMotion = 'full' | 'reduced';

const DARK_QUERY = '(prefers-color-scheme: dark)';
const REDUCED_QUERY = '(prefers-reduced-motion: reduce)';

export function resolveTheme(setting: Theme, systemPrefersDark: boolean): ResolvedTheme {
  if (setting === 'system') return systemPrefersDark ? 'dark' : 'light';
  return setting;
}

export function resolveMotion(setting: Motion, systemPrefersReduced: boolean): ResolvedMotion {
  if (setting === 'system') return systemPrefersReduced ? 'reduced' : 'full';
  return setting;
}

export function applyAppearance(root: HTMLElement, theme: ResolvedTheme, motion: ResolvedMotion): void {
  root.dataset['theme'] = theme;
  root.dataset['motion'] = motion;
}

function subscribeToQuery(query: string): (notify: () => void) => () => void {
  return (notify) => {
    const media = window.matchMedia(query);
    media.addEventListener('change', notify);
    return () => media.removeEventListener('change', notify);
  };
}

// Stable subscribe functions: a new function each render would resubscribe on every render.
const subscribeDark = subscribeToQuery(DARK_QUERY);
const subscribeReduced = subscribeToQuery(REDUCED_QUERY);

function useMediaQuery(query: string, subscribe: (notify: () => void) => () => void): boolean {
  return useSyncExternalStore(
    subscribe,
    () => window.matchMedia(query).matches,
    () => false,
  );
}

/** Applies the settings to the document root and follows OS changes while a setting is `system`. */
export function useAppearance(theme: Theme, motion: Motion): void {
  const prefersDark = useMediaQuery(DARK_QUERY, subscribeDark);
  const prefersReduced = useMediaQuery(REDUCED_QUERY, subscribeReduced);
  useEffect(() => {
    applyAppearance(document.documentElement, resolveTheme(theme, prefersDark), resolveMotion(motion, prefersReduced));
  }, [theme, motion, prefersDark, prefersReduced]);
}

function subscribeToRoot(notify: () => void): () => void {
  const observer = new MutationObserver(notify);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-motion', 'data-theme'] });
  return () => observer.disconnect();
}

/** True when the effective motion setting is reduced: no looping animation, crossfades only. */
export function useReducedMotion(): boolean {
  return useSyncExternalStore(
    subscribeToRoot,
    () => document.documentElement.dataset['motion'] === 'reduced',
    () => false,
  );
}

/** The theme in effect (data-theme on the root), for code that cannot use CSS variables such as the canvas. */
export function useResolvedTheme(): ResolvedTheme {
  return useSyncExternalStore(
    subscribeToRoot,
    () => (document.documentElement.dataset['theme'] === 'light' ? 'light' : 'dark'),
    () => 'dark',
  );
}
