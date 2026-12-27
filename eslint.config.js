  import js from '@eslint/js';
  import reactHooks from 'eslint-plugin-react-hooks';
  import tseslint from 'typescript-eslint';

  // AGENTS.md: engine/ is pure TS. No DOM-bound React, Pixi, Tauri, Zustand, or ipc/ imports.
  const ENGINE_IPC_MESSAGE =
    'engine/ must not import ipc/. Map wire types in src/ipc/mapping.ts instead (AGENTS.md, PLAN.md §1.2a).';
  const ENGINE_PURITY_MESSAGE =
    'engine/ is pure TS: no Tauri, Pixi, Zustand, or React imports (AGENTS.md).';

  export default tseslint.config(
    {
      ignores: ['legacy/**', 'dist/**', 'node_modules/**', 'src-tauri/**', 'coverage/**', 'playwright-report/**'],
    },
    js.configs.recommended,
    tseslint.configs.recommended,
    {
      files: ['src/**/*.{ts,tsx}'],
      plugins: {
        'react-hooks': reactHooks,
      },
      rules: {
        ...reactHooks.configs.recommended.rules,
        'no-console': 'error',
        '@typescript-eslint/no-explicit-any': 'error',
      },
    },
     {
    files: ['src/engine/**/*.{ts,tsx}'],
    rules: {
      'no-restricted-imports': [
        'error',
        {
          patterns: [
            {
              group: ['**/ipc', '**/ipc/**', '../ipc', '../ipc/**', '../../ipc', '../../ipc/**'],
              message: ENGINE_IPC_MESSAGE,
            },
            {
              group: [
                '**/state/**',
                '**/renderer/**',
                '**/ui/**',
                '**/features/**',
                '**/app/**',
                '**/modes/**',
              ],
              message: 'engine/ must not import app layers (AGENTS.md).',
            },
            {
              group: [
                '@tauri-apps/*',
                'pixi.js',
                'pixi.js/*',
                'zustand',
                'zustand/*',
                'react',
                'react/*',
                'react-dom',
                'react-dom/*',
                'framer-motion',
                'framer-motion/*',
              ],
              message: ENGINE_PURITY_MESSAGE,
            },
          ],
        },
      ],
      'no-restricted-syntax': [
        'error',
        { selector: 'ImportExpression', message: 'No dynamic import() in engine/.' },
      ],
      'no-restricted-globals': [
        'error',
        'window',
        'document',
        'localStorage',
        'requestAnimationFrame',
      ],
    },
  }
);