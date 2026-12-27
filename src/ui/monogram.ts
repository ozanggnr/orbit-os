// Deterministic 1-2 character monogram fallback for apps without an extracted icon (UI-5 P1-9, P1-16).
// Pure TS: zero DOM/React/Pixi imports. Uses the five existing orbit tint tones so every surface stays cohesive.
import { ORBIT_TINTS } from './tokens/colors';
import type { OrbitTint } from './tokens/colors';

export interface AppMonogram {
  readonly letters: string;
  readonly tone: OrbitTint;
}

const WORD_PART = /[A-Za-z0-9]+/g;

function hashString(input: string): number {
  let hash = 2166136261;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

/**
 * Produces a short, deterministic uppercase monogram and orbit-tint tone from an app label.
 * Multi-word names take the first character of the first two words ("VS Code" -> "VC");
 * single words take up to two characters ("Terminal" -> "TE").
 */
export function appMonogram(label: string): AppMonogram {
  const trimmed = label.trim();
  const words = trimmed.match(WORD_PART) ?? [];
  let letters = '?';
  if (words.length >= 2) {
    letters = `${words[0]![0] ?? ''}${words[1]![0] ?? ''}`.toUpperCase();
  } else if (words.length === 1) {
    letters = words[0]!.slice(0, 2).toUpperCase();
  } else if (trimmed.length > 0) {
    letters = trimmed.slice(0, 1).toUpperCase();
  }
  const toneIndex = hashString(trimmed.toLowerCase()) % ORBIT_TINTS.length;
  return { letters, tone: ORBIT_TINTS[toneIndex] ?? 'favorites' };
}
