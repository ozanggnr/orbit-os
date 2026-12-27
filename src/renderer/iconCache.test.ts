import { describe, expect, it, vi } from 'vitest';
import { glyphExportName } from './glyphs';
import { IconCache, iconKey } from './iconCache';

interface Deferred<T> {
  readonly promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve: (value: T) => void = () => undefined;
  let reject: (reason: unknown) => void = () => undefined;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeCache(capacity = 3): {
  cache: IconCache<string>;
  load: ReturnType<typeof vi.fn<(key: string) => Promise<string>>>;
  loaded: string[];
  disposed: string[];
} {
  const loaded: string[] = [];
  const disposed: string[] = [];
  const load = vi.fn<(key: string) => Promise<string>>(async (key) => `texture:${key}`);
  const cache = new IconCache<string>({
    capacity,
    load,
    dispose: (value) => disposed.push(value),
    onLoaded: (key) => loaded.push(key),
  });
  return { cache, load, loaded, disposed };
}

describe('iconKey', () => {
  it('joins kind and id so different kinds never collide', () => {
    expect(iconKey({ kind: 'glyph', id: 'orbit' })).toBe('glyph:orbit');
    expect(iconKey({ kind: 'image', id: 'orbit' })).toBe('image:orbit');
    expect(iconKey({ kind: 'app', id: 'orbit' })).not.toBe(iconKey({ kind: 'glyph', id: 'orbit' }));
  });
});

describe('IconCache', () => {
  it('returns undefined until the load finishes, then the loaded value, and notifies once', async () => {
    const { cache, loaded } = makeCache();
    expect(cache.get('a')).toBeUndefined();
    cache.request('a');
    expect(cache.get('a')).toBeUndefined();
    await Promise.resolve();
    await Promise.resolve();
    expect(cache.get('a')).toBe('texture:a');
    expect(loaded).toEqual(['a']);
  });

  it('loads a key once however often it is requested, also while the load is pending', async () => {
    const { cache, load } = makeCache();
    cache.request('a');
    cache.request('a');
    cache.request('a');
    await Promise.resolve();
    await Promise.resolve();
    cache.request('a');
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('evicts the least recently used value beyond capacity and disposes it', async () => {
    const { cache, disposed } = makeCache(2);
    for (const key of ['a', 'b']) cache.request(key);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(cache.get('a')).toBe('texture:a'); // a is now more recent than b
    cache.request('c');
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(disposed).toEqual(['texture:b']);
    expect(cache.get('b')).toBeUndefined();
    expect(cache.get('a')).toBe('texture:a');
    expect(cache.get('c')).toBe('texture:c');
    expect(cache.size).toBe(2);
  });

  it('remembers a failed load and does not retry it', async () => {
    const load = vi.fn(async () => {
      throw new Error('broken');
    });
    const cache = new IconCache<string>({ capacity: 2, load });
    cache.request('bad');
    await new Promise((resolve) => setTimeout(resolve, 0));
    cache.request('bad');
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(load).toHaveBeenCalledTimes(1);
    expect(cache.get('bad')).toBeUndefined();
    expect(cache.hasFailed('bad')).toBe(true);
    expect(cache.hasFailed('other')).toBe(false);
  });

  it('ignores a result that arrives after destroy and disposes it', async () => {
    const pending = deferred<string>();
    const disposed: string[] = [];
    const onLoaded = vi.fn();
    const cache = new IconCache<string>({
      capacity: 2,
      load: () => pending.promise,
      dispose: (value) => disposed.push(value),
      onLoaded,
    });
    cache.request('a');
    cache.destroy();
    pending.resolve('late');
    await Promise.resolve();
    await Promise.resolve();
    expect(disposed).toEqual(['late']);
    expect(onLoaded).not.toHaveBeenCalled();
    expect(cache.get('a')).toBeUndefined();
  });

  it('disposes everything it holds on destroy', async () => {
    const { cache, disposed } = makeCache();
    cache.request('a');
    cache.request('b');
    await new Promise((resolve) => setTimeout(resolve, 0));
    cache.destroy();
    expect([...disposed].sort()).toEqual(['texture:a', 'texture:b']);
    expect(cache.size).toBe(0);
  });

  it('keeps a pending load from being evicted before it lands', async () => {
    const { cache } = makeCache(1);
    cache.request('a');
    cache.request('b');
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(cache.size).toBe(1);
  });
});

describe('glyphExportName', () => {
  it('turns kebab and plain ids into the icon export names', () => {
    expect(glyphExportName('orbit')).toBe('Orbit');
    expect(glyphExportName('arrow-left')).toBe('ArrowLeft');
    expect(glyphExportName('ShieldAlert')).toBe('ShieldAlert');
    expect(glyphExportName('')).toBe('');
  });
});
