// The one component that shows an app's picture in the DOM (UI-8a, ADR-0038). The orbit draws the same picture in
// Pixi through `composeAppImage`; every other surface renders this. No tint, filter or blend: the picture carries its
// own backing disc, so contrast does not depend on the theme.
import { useEffect, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import { appImageUrl, cachedAppImageUrl, planetFallbackUrl } from './appImageUrl';
import type { AppIconBytes } from './appImageUrl';
import { useAppImageChoice } from './useAppImageChoice';

const LAZY_MARGIN = '64px';

export interface AppImageProps {
  /** Names the icon source for the cache, such as `app` or `active`. */
  readonly source: string;
  /** The stable id or icon key of the app. */
  readonly id: string;
  readonly loadBytes: AppIconBytes;
  readonly size: number;
  readonly className?: string | undefined;
  /** Shown until the picture is ready. */
  readonly placeholder?: ReactElement | null;
  /** Load only once the picture is near the viewport, for long lists. */
  readonly lazy?: boolean;
}

/** True once the node is near the viewport. Always true without IntersectionObserver or when not lazy. */
function useNearViewport(lazy: boolean): { readonly ref: React.RefObject<HTMLSpanElement | null>; readonly near: boolean } {
  const ref = useRef<HTMLSpanElement>(null);
  const [near, setNear] = useState(!lazy);
  useEffect(() => {
    if (near) return undefined;
    const node = ref.current;
    if (node === null || typeof IntersectionObserver === 'undefined') {
      setNear(true);
      return undefined;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setNear(true);
          observer.disconnect();
        }
      },
      { rootMargin: LAZY_MARGIN },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [near]);
  return { ref, near };
}

export function AppImage({
  source,
  id,
  loadBytes,
  size,
  className,
  placeholder = null,
  lazy = false,
}: AppImageProps): ReactElement {
  const choice = useAppImageChoice();
  const { ref, near } = useNearViewport(lazy);
  const key = `${source}|${choice}|${id}`;
  const [loaded, setLoaded] = useState<{ readonly key: string; readonly url: string } | null>(null);
  const [failedKey, setFailedKey] = useState<string | null>(null);
  const known = cachedAppImageUrl(source, id, choice);
  const resolvedUrl = known ?? (loaded !== null && loaded.key === key ? loaded.url : null);
  const isFallback = failedKey === key;
  const src = isFallback ? planetFallbackUrl(id) : resolvedUrl;

  useEffect(() => {
    if (!near || cachedAppImageUrl(source, id, choice) !== null) return undefined;
    let active = true;
    void appImageUrl(source, id, choice, loadBytes).then((made) => {
      if (active && made !== null) setLoaded({ key, url: made });
    });
    return () => {
      active = false;
    };
  }, [source, id, choice, loadBytes, near, key]);

  return (
    <span ref={ref} className={lazy ? 'app-image-host' : undefined} style={{ display: 'inline-flex' }}>
      {src === null ? (
        placeholder
      ) : (
        <img
          src={src}
          alt=""
          width={size}
          height={size}
          className={className}
          aria-hidden="true"
          data-app-image=""
          data-app-image-fallback={isFallback ? 'true' : undefined}
          onError={() => {
            if (!isFallback) setFailedKey(key);
          }}
        />
      )}
    </span>
  );
}
