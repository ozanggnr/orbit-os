import { describe, expect, it } from 'vitest';
// @ts-expect-error plain .mjs script without types
import { emptyBinaries } from '../../scripts/check-rust-tests.mjs';

const LIB = '     Running unittests src\\lib.rs (target\\debug\\deps\\orbit_os_lib-1.exe)\n';
const MAIN = '     Running unittests src\\main.rs (target\\debug\\deps\\orbit_os-1.exe)\n';
const DOCS = '   Doc-tests orbit_os_lib\n';
const INTEGRATION = '     Running tests\\windows_desktop.rs (target\\debug\\deps\\w-1.exe)\n';
const running = (...counts: number[]): string =>
  counts.map((n) => `\nrunning ${n} test${n === 1 ? '' : 's'}\n\ntest result: ok.\n`).join('');

describe('emptyBinaries (stderr headers matched to stdout counts by position)', () => {
  it('accepts an empty main binary and empty doc tests', () => {
    expect(emptyBinaries(running(275, 0, 0), LIB + MAIN + DOCS)).toEqual([]);
  });

  it('flags an integration test file that ran zero tests', () => {
    expect(emptyBinaries(running(275, 0, 0, 0), LIB + MAIN + INTEGRATION + DOCS)).toEqual([
      'tests\\windows_desktop.rs',
    ]);
  });

  it('flags an empty unit test binary', () => {
    expect(emptyBinaries(running(0), LIB)).toEqual(['unittests src\\lib.rs']);
  });

  it('counts a file with only ignored tests as having tests (cargo says "running N tests")', () => {
    expect(emptyBinaries(running(275, 0, 3, 0), LIB + MAIN + INTEGRATION + DOCS)).toEqual([]);
  });

  it('uses the singular form for one test', () => {
    expect(emptyBinaries(running(1), LIB)).toEqual([]);
  });
});
