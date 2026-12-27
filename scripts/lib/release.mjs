// Pure helpers of the release pipeline (M11, ADR-0033): version agreement, the changelog section of a version,
// the installer name and the updater manifest. No file or network access here, so `--self-test` can cover it.

import { Buffer } from 'node:buffer';

const SEMVER = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;
export const REPOSITORY = 'ozanggnr/orbit-os';
export const TARGET = 'windows-x86_64';

/** `v1.2.3` -> `1.2.3`; throws on anything that is not a version tag. */
export function versionFromTag(tag) {
  const match = /^v(.+)$/.exec(tag);
  if (!match || !SEMVER.test(match[1])) throw new Error(`"${tag}" is not a version tag such as v1.2.3`);
  return match[1];
}

/** Every place that carries the version must say the same thing. Returns the list of disagreements. */
export function versionMismatches(expected, found) {
  return Object.entries(found)
    .filter(([, value]) => value !== expected)
    .map(([place, value]) => `${place} says ${value}, the tag says ${expected}`);
}

/** The Cargo.toml `[package]` version, without a TOML parser. */
export function cargoVersion(toml) {
  const section = /\[package\][\s\S]*?(?=\n\[|$)/.exec(toml)?.[0] ?? '';
  return /^version\s*=\s*"([^"]+)"/m.exec(section)?.[1] ?? null;
}

/** The body of `## [version]` in a Keep a Changelog file, or null when there is none. */
export function changelogSection(changelog, version) {
  const lines = changelog.replaceAll('\r\n', '\n').split('\n');
  const start = lines.findIndex((line) => line.startsWith(`## [${version}]`));
  if (start === -1) return null;
  const end = lines.findIndex((line, index) => index > start && line.startsWith('## '));
  return lines
    .slice(start + 1, end === -1 ? undefined : end)
    .join('\n')
    .trim();
}

/** The file name used for the uploaded installer. No spaces, so the download URL is the same everywhere. */
export function installerAssetName(version) {
  return `Orbit-OS_${version}_x64-setup.exe`;
}

export function downloadUrl(version) {
  return `https://github.com/${REPOSITORY}/releases/download/v${version}/${installerAssetName(version)}`;
}

/** The Tauri updater manifest. `signature` is the content of the `.sig` file made by the updater key. */
export function latestJson({ version, notes, signature, publishedAt }) {
  if (signature.trim() === '') throw new Error('the installer has no signature');
  return {
    version,
    notes,
    pub_date: publishedAt,
    platforms: { [TARGET]: { signature: signature.trim(), url: downloadUrl(version) } },
  };
}

const LINUX_TARGET = 'linux-x86_64';

export function linuxAssetNames(version) {
  return { appImage: `Orbit-OS_${version}_amd64.AppImage`, deb: `Orbit-OS_${version}_amd64.deb` };
}

/** Adds the AppImage (the only Linux build that updates itself) to an existing updater manifest. */
export function withLinuxPlatform(manifest, { version, signature }) {
  if (signature.trim() === '') throw new Error('the AppImage has no signature');
  const url = `https://github.com/${REPOSITORY}/releases/download/v${version}/${linuxAssetNames(version).appImage}`;
  return {
    ...manifest,
    platforms: { ...manifest.platforms, [LINUX_TARGET]: { signature: signature.trim(), url } },
  };
}

// A release build must not carry a Google OAuth client (ADR-0036): users bring their own. These shapes are
// what a client id and a client secret look like; the plain suffix `.apps.googleusercontent.com` alone is fine
// (the app validates against it).
const GOOGLE_CLIENT_ID_SHAPE = /\d{6,}-[a-z0-9]{8,}\.apps\.googleusercontent\.com/;
const GOOGLE_CLIENT_SECRET_SHAPE = /GOCSPX-[A-Za-z0-9_-]{10,}/;

/** Names (never the matched text) of the Google credential shapes found in a binary. */
export function googleCredentialShapes(bytes) {
  const text = Buffer.from(bytes).toString('latin1');
  const found = [];
  if (GOOGLE_CLIENT_ID_SHAPE.test(text)) found.push('a Google client id');
  if (GOOGLE_CLIENT_SECRET_SHAPE.test(text)) found.push('a Google client secret');
  return found;
}

export function selfTest() {
  const assert = (condition, message) => {
    if (!condition) throw new Error(`self-test failed: ${message}`);
  };
  assert(versionFromTag('v1.2.3') === '1.2.3', 'tag to version');
  assert(versionFromTag('v1.2.3-rc.1') === '1.2.3-rc.1', 'pre-release tag');
  for (const bad of ['1.2.3', 'v1.2', 'vlatest', 'v1.2.3 ']) {
    let threw = false;
    try {
      versionFromTag(bad);
    } catch {
      threw = true;
    }
    assert(threw, `refuses ${bad}`);
  }
  assert(versionMismatches('1.0.0', { a: '1.0.0', b: '1.0.1' }).length === 1, 'finds one mismatch');
  assert(versionMismatches('1.0.0', { a: '1.0.0' }).length === 0, 'accepts agreement');
  assert(cargoVersion('[package]\nname = "x"\nversion = "0.3.1"\n\n[dependencies]\nversion = "9"') === '0.3.1', 'cargo version');
  const log = '# Changelog\n\n## [Unreleased]\n\n## [0.2.0] - 2026-01-02\n\n### Added\n\n- A\n\n## [0.1.0] - 2026-01-01\n\n- B\n';
  assert(changelogSection(log, '0.2.0') === '### Added\n\n- A', 'middle section');
  assert(changelogSection(log, '0.1.0') === '- B', 'last section');
  assert(changelogSection(log, '9.9.9') === null, 'missing section');
  const manifest = latestJson({ version: '0.2.0', notes: 'n', signature: ' sig\n', publishedAt: '2026-01-02T00:00:00Z' });
  assert(manifest.platforms[TARGET].signature === 'sig', 'signature trimmed');
  assert(manifest.platforms[TARGET].url.startsWith('https://github.com/ozanggnr/orbit-os/releases/download/v0.2.0/'), 'url');
  const both = withLinuxPlatform(manifest, { version: '0.2.0', signature: ' lsig\n' });
  assert(both.platforms[TARGET] !== undefined && both.platforms[LINUX_TARGET].signature === 'lsig', 'keeps windows, adds linux');
  assert(both.platforms[LINUX_TARGET].url.endsWith('/v0.2.0/Orbit-OS_0.2.0_amd64.AppImage'), 'linux url');
  assert(manifest.platforms[LINUX_TARGET] === undefined, 'does not change its input');
  let threw = false;
  try {
    latestJson({ version: '0.2.0', notes: '', signature: '  ', publishedAt: 'x' });
  } catch {
    threw = true;
  }
  assert(threw, 'refuses an empty signature');
  const fakeId = ['1234567890', 'abcdefghij1234', '.apps.googleusercontent.com'].join('-').replace('-.', '.');
  const fakeSecret = ['GOCSPX', 'fake-secret-value-1234'].join('-');
  assert(googleCredentialShapes(Buffer.from(`xx${fakeId}yy`)).length === 1, 'finds a client id');
  assert(googleCredentialShapes(Buffer.from(`xx${fakeSecret}yy`)).length === 1, 'finds a client secret');
  assert(googleCredentialShapes(Buffer.from(`${fakeId} ${fakeSecret}`)).length === 2, 'finds both');
  assert(googleCredentialShapes(Buffer.from('ends in .apps.googleusercontent.com and GOCSPX-')).length === 0, 'plain suffix and prefix are fine');
}
