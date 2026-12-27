// Pool of reusable display objects keyed by planet id. Pure: the Pixi types live in the callbacks.
// A stable planet set creates nothing after the first frame; views of planets that left are hidden and reused.

export interface ViewPoolOptions<V> {
  readonly create: () => V;
  /** A view is taken for a key it was not showing: reset its content. */
  readonly bind: (view: V, key: string) => void;
  readonly hide: (view: V) => void;
  readonly destroy?: (view: V) => void;
}

export class ViewPool<V> {
  private readonly active = new Map<string, V>();
  private readonly seen = new Set<string>();
  private readonly free: V[] = [];
  private readonly all: V[] = [];

  constructor(private readonly options: ViewPoolOptions<V>) {}

  get activeCount(): number {
    return this.active.size;
  }

  beginFrame(): void {
    this.seen.clear();
  }

  acquire(key: string): V {
    this.seen.add(key);
    const existing = this.active.get(key);
    if (existing !== undefined) return existing;
    const view = this.free.pop() ?? this.make();
    this.active.set(key, view);
    this.options.bind(view, key);
    return view;
  }

  /** Hides and frees every view that was not acquired since beginFrame. */
  endFrame(): void {
    for (const [key, view] of this.active) {
      if (this.seen.has(key)) continue;
      this.active.delete(key);
      this.options.hide(view);
      this.free.push(view);
    }
  }

  destroy(): void {
    for (const view of this.all) this.options.destroy?.(view);
    this.active.clear();
    this.seen.clear();
    this.free.length = 0;
    this.all.length = 0;
  }

  private make(): V {
    const view = this.options.create();
    this.all.push(view);
    return view;
  }
}
