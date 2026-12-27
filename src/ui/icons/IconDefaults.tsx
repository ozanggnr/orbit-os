import { LucideProvider } from 'lucide-react';
import type { ReactElement, ReactNode } from 'react';
import { ICON_STROKE } from '../tokens/scale';

export interface IconDefaultsProps {
  readonly children: ReactNode;
}

/** Applies the one token stroke width to every icon below it. An icon can still pass `strokeWidth` itself. */
export function IconDefaults({ children }: IconDefaultsProps): ReactElement {
  return <LucideProvider strokeWidth={ICON_STROKE}>{children}</LucideProvider>;
}
