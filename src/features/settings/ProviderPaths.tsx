import type { ReactElement } from 'react';
import type { PathKind } from '../../ipc/generated';
import { Button } from '../../ui/primitives';
import styles from './Settings.module.css';

export interface ProviderPathsProps {
  readonly name: string;
  readonly kind: Exclude<PathKind, 'none'>;
  readonly paths: readonly string[];
  readonly error?: string | undefined;
  readonly onPick: () => void;
  readonly onRemove: (index: number) => void;
}

/**
 * Displays provider paths chosen through a native OS dialog opened by Rust.
 * No free-text path field exists: the page never supplies a path string.
 */
export function ProviderPaths({ name, kind, paths, error, onPick, onRemove }: ProviderPathsProps): ReactElement {
  const isFolders = kind === 'folders';
  return (
    <div className={styles['pathField']}>
      {paths.length === 0 ? (
        <p className={styles['note']}>
          {isFolders ? `No folders added for ${name}.` : 'Using default (~/.skills-mcp/cache.json).'}
        </p>
      ) : (
        <ul className={styles['list']} aria-label={`${isFolders ? 'Folders' : 'File'} for ${name}`}>
          {paths.map((path, index) => (
            <li key={`${path}-${index}`} className={styles['row']}>
              <span className={styles['pathText']}>{path}</span>
              <Button
                size="sm"
                variant="ghost"
                aria-label={isFolders ? `Remove ${path}` : `Use default file for ${name}`}
                onClick={() => onRemove(index)}
              >
                {isFolders ? 'Remove' : 'Use default'}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <Button size="sm" aria-label={isFolders ? `Add folder for ${name}` : `Choose file for ${name}`} onClick={onPick}>
        {isFolders ? 'Add folder…' : 'Choose file…'}
      </Button>
      {error ? (
        <p role="alert" className={styles['error']}>
          {error}
        </p>
      ) : null}
    </div>
  );
}
