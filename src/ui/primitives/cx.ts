/** Joins class names, skipping falsy entries. */
export function cx(...names: ReadonlyArray<string | false | null | undefined>): string {
  return names.filter(Boolean).join(' ');
}

/** Forces a visual state for the dev gallery (`data-demo-state`). Never set in product code. */
export type DemoState = 'hover' | 'pressed' | 'focus';
