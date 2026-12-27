// Vite plugin: serves the compiled tokens as the virtual stylesheet `virtual:orbit-tokens.css`.
import type { Plugin } from 'vite';
import { compileTokensCss } from './css';

const VIRTUAL_ID = 'virtual:orbit-tokens.css';
const RESOLVED_ID = `\0${VIRTUAL_ID}`;

export function orbitTokens(): Plugin {
  return {
    name: 'orbit-tokens',
    resolveId: (id) => (id === VIRTUAL_ID ? RESOLVED_ID : null),
    load: (id) => (id === RESOLVED_ID ? compileTokensCss() : null),
  };
}
