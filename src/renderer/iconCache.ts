// Pure cache logic for icon textures: keys, in-flight dedupe, LRU eviction, failure memory.
// The texture type is generic so this file needs neither Pixi nor a DOM.

/** The shape of the wire IconRef that the cache keys on. Kept structural so renderer/ never imports ipc/. */
export interface IconKeySource {
  readonly kind: string;
  readonly id: string;
}

export function iconKey(ref: IconKeySource): string {
  return `${ref.kind}:${ref.id}`;
}

export interface IconCacheOptions<V> {
  /** Most values kept. Older, unused ones are evicted and disposed. */
  readonly capacity: number;
  readonly load: (key: string) => Promise<V>;
  readonly dispose?: (value: V) => void;
  /** Called once per successful load, so the renderer can redraw. */
  readonly onLoaded?: (key: string) => void;
}

export class IconCache<V> {
  /** Insertion order is recency order: the first entry is the least recently used. */
  private readonly values = new Map<string, V>();
  private readonly pending = new Set<string>();
  private readonly failed = new Set<string>();
  private destroyed = false;

  constructor(private readonly options: IconCacheOptions<V>) {}

  get size(): number {
    return this.values.size;
  }

  /** The loaded value, or undefined. A hit counts as use. */
  get(key: string): V | undefined {
    const value = this.values.get(key);
    if (value === undefined) return undefined;
    this.values.delete(key);
    this.values.set(key, value);
    return value;
  }

  hasFailed(key: string): boolean {
    return this.failed.has(key);
  }

  /** Starts a load unless the key is loaded, loading, or failed before. */
  request(key: string): void {
    if (this.destroyed || this.values.has(key) || this.pending.has(key) || this.failed.has(key)) return;
    this.pending.add(key);
    this.options.load(key).then(
      (value) => this.finish(key, value),
      () => this.fail(key),
    );
  }

  /** Drops every loaded value, so the next `get` loads again. Loads still running land as ordinary entries. */
  clear(): void {
    for (const value of this.values.values()) this.options.dispose?.(value);
    this.values.clear();
    this.failed.clear();
  }

  destroy(): void {
    this.destroyed = true;
    for (const value of this.values.values()) this.options.dispose?.(value);
    this.values.clear();
    this.pending.clear();
  }

  private finish(key: string, value: V): void {
    this.pending.delete(key);
    if (this.destroyed) {
      this.options.dispose?.(value);
      return;
    }
    this.values.set(key, value);
    this.evict();
    this.options.onLoaded?.(key);
  }

  private fail(key: string): void {
    this.pending.delete(key);
    this.failed.add(key);
  }

  private evict(): void {
    while (this.values.size > this.options.capacity) {
      const oldest = this.values.keys().next();
      if (oldest.done === true) return;
      const value = this.values.get(oldest.value);
      this.values.delete(oldest.value);
      if (value !== undefined) this.options.dispose?.(value);
    }
  }
}
