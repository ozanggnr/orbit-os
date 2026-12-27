import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const SCRIPT_PATH = join(process.cwd(), 'Install-OrbitOS.cmd');
const SCRIPT = readFileSync(SCRIPT_PATH, 'utf8');

/** Mirrors the checksum-line matcher embedded in Install-OrbitOS.cmd. */
function parseExpectedSha256(sumsText: string, fileName: string): string | null {
  const re = /^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$/;
  for (const line of sumsText.split(/\r?\n/)) {
    const match = re.exec(line);
    if (match && match[2] === fileName) return match[1]!.toLowerCase();
  }
  return null;
}

/** Mirrors the asset-selection predicates in Install-OrbitOS.cmd. */
function selectReleaseAssets(assets: ReadonlyArray<{ readonly name: string }>) {
  const installer = assets.find((a) => a.name.endsWith('-setup.exe')) ?? null;
  const checksum = assets.find((a) => a.name === 'SHA256SUMS.txt' || a.name === 'SHA256SUMS') ?? null;
  return { installer, checksum };
}

describe('Install-OrbitOS.cmd safety and parsing invariants', () => {
  it('stays compact (<80 lines), pins TLS 1.2+ and the repository releases/latest endpoint', () => {
    const lines = SCRIPT.trimEnd().split(/\r?\n/);
    expect(lines.length).toBeLessThanOrEqual(80);
    expect(SCRIPT).toContain('SecurityProtocolType]::Tls12');
    expect(SCRIPT).toContain("https://api.github.com/repos/' + $repo + '/releases/latest");
    expect(SCRIPT).toContain("$repo = 'ozanggnr/orbit-os'");
  });

  it('forbids remote script eval, silent installs, elevation, and registry writes', () => {
    expect(SCRIPT).not.toMatch(/\b(Invoke-Expression|iex)\b/i);
    expect(SCRIPT).not.toMatch(/\bRunAs\b/i);
    expect(SCRIPT).not.toMatch(/\b(Set-ItemProperty|New-ItemProperty|reg\s+add)\b/i);
    expect(SCRIPT).not.toMatch(/\/S\b/);
    expect(SCRIPT).toContain('Install Orbit OS now? (Y/N)');
    expect(SCRIPT).toContain('SHA-256 mismatch! Refusing to run installer.');
  });

  it('selects the Windows setup asset and SHA256SUMS(.txt) checksum file', () => {
    const picked = selectReleaseAssets([
      { name: 'Orbit-OS_0.1.0_amd64.AppImage' },
      { name: 'Orbit-OS_0.1.0_x64-setup.exe' },
      { name: 'SHA256SUMS.txt' },
      { name: 'latest.json' },
    ]);
    expect(picked.installer?.name).toBe('Orbit-OS_0.1.0_x64-setup.exe');
    expect(picked.checksum?.name).toBe('SHA256SUMS.txt');

    const fallback = selectReleaseAssets([
      { name: 'Orbit-OS_0.1.0_x64-setup.exe' },
      { name: 'SHA256SUMS' },
    ]);
    expect(fallback.checksum?.name).toBe('SHA256SUMS');
  });

  it('parses SHA-256 lines for exact filename match and rejects mismatches', () => {
    const hash = 'a'.repeat(64);
    const other = 'b'.repeat(64);
    const content = `${other}  other.exe\n${hash.toUpperCase()}  Orbit-OS_0.1.0_x64-setup.exe\n`;
    expect(parseExpectedSha256(content, 'Orbit-OS_0.1.0_x64-setup.exe')).toBe(hash);
    expect(parseExpectedSha256(`  ${hash} *Orbit-OS_0.1.0_x64-setup.exe\r\n`, 'Orbit-OS_0.1.0_x64-setup.exe')).toBe(hash);
    expect(parseExpectedSha256(content, 'missing-setup.exe')).toBeNull();
    expect(parseExpectedSha256('not-a-hash  Orbit-OS_0.1.0_x64-setup.exe', 'Orbit-OS_0.1.0_x64-setup.exe')).toBeNull();
  });
});
