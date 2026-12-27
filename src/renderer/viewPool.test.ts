import { describe, expect, it } from 'vitest';
import { ViewPool } from './viewPool';

interface FakeView {
  readonly serial: number;
  visible: boolean;
  boundTo: string | null;
}

function makePool(): { pool: ViewPool<FakeView>; created: { count: number } } {
  const created = { count: 0 };
  const pool = new ViewPool<FakeView>({
    create: () => {
      created.count += 1;
      return { serial: created.count, visible: true, boundTo: null };
    },
    bind: (view, key) => {
      view.boundTo = key;
      view.visible = true;
    },
    hide: (view) => {
      view.visible = false;
      view.boundTo = null;
    },
  });
  return { pool, created };
}

function frame(pool: ViewPool<FakeView>, keys: readonly string[]): FakeView[] {
  pool.beginFrame();
  const views = keys.map((key) => pool.acquire(key));
  pool.endFrame();
  return views;
}

describe('ViewPool', () => {
  it('creates one view per key and binds it', () => {
    const { pool, created } = makePool();
    const views = frame(pool, ['a', 'b', 'c']);
    expect(created.count).toBe(3);
    expect(views.map((view) => view.boundTo)).toEqual(['a', 'b', 'c']);
    expect(pool.activeCount).toBe(3);
  });

  it('gives the same view back for the same key and creates nothing when the set is stable', () => {
    const { pool, created } = makePool();
    const first = frame(pool, ['a', 'b']);
    const second = frame(pool, ['a', 'b']);
    expect(second[0]).toBe(first[0]);
    expect(second[1]).toBe(first[1]);
    expect(created.count).toBe(2);
  });

  it('hides views whose key is gone and reuses them for new keys', () => {
    const { pool, created } = makePool();
    const [a] = frame(pool, ['a', 'b']);
    frame(pool, ['b']);
    expect(a?.visible).toBe(false);
    expect(pool.activeCount).toBe(1);
    const [c] = frame(pool, ['b', 'c']).slice(1);
    expect(c).toBe(a);
    expect(c?.boundTo).toBe('c');
    expect(c?.visible).toBe(true);
    expect(created.count).toBe(2);
  });

  it('binds only when a view is taken for a key, not on every frame', () => {
    const binds: string[] = [];
    const pool = new ViewPool<{ id: number }>({
      create: () => ({ id: 0 }),
      bind: (_view, key) => binds.push(key),
      hide: () => undefined,
    });
    for (let index = 0; index < 5; index += 1) {
      pool.beginFrame();
      pool.acquire('a');
      pool.endFrame();
    }
    expect(binds).toEqual(['a']);
  });

  it('handles an empty frame and growth to many keys', () => {
    const { pool, created } = makePool();
    frame(pool, []);
    expect(pool.activeCount).toBe(0);
    const keys = Array.from({ length: 200 }, (_, index) => `k${index}`);
    frame(pool, keys);
    expect(created.count).toBe(200);
    frame(pool, keys.slice(0, 50));
    expect(pool.activeCount).toBe(50);
    frame(pool, keys);
    expect(created.count).toBe(200);
  });

  it('destroys every view it ever made', () => {
    const destroyed: number[] = [];
    let serial = 0;
    const pool = new ViewPool<{ id: number }>({
      create: () => ({ id: (serial += 1) }),
      bind: () => undefined,
      hide: () => undefined,
      destroy: (view) => destroyed.push(view.id),
    });
    pool.beginFrame();
    pool.acquire('a');
    pool.acquire('b');
    pool.endFrame();
    pool.beginFrame();
    pool.acquire('a');
    pool.endFrame();
    pool.destroy();
    expect(destroyed.sort()).toEqual([1, 2]);
    expect(pool.activeCount).toBe(0);
  });
});
