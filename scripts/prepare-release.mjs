// Release pipeline helper (M11, ADR-0033). Runs on the Windows runner after `tauri build`.
//   node scripts/prepare-release.mjs --self-test
//   node scripts/prepare-release.mjs --check-version <tag>      version agreement, before anything is built
//   node scripts/prepare-release.mjs --scan-binary <file>...     fails if a binary holds a Google client id or secret
//   node scripts/prepare-release.mjs --assemble <tag> <out-dir>  installer copy, SHA256SUMS, latest.json, notes
// It never publishes anything and never reads a private key.
import console from 'node:console';
import process from 'node:process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  cargoVersion,
  changelogSection,
  googleCredentialShapes,
  installerAssetName,
  latestJson,
  linuxAssetNames,
  selfTest,
  versionFromTag,
  versionMismatches,
  withLinuxPlatform,
} from './lib/release.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const read = (...parts) => readFileSync(join(ROOT, ...parts), 'utf8');

function versionsInRepo() {
  return {
    'package.json': JSON.parse(read('package.json')).version,
    'src-tauri/tauri.conf.json': JSON.parse(read('src-tauri', 'tauri.conf.json')).version,
    'src-tauri/Cargo.toml': cargoVersion(read('src-tauri', 'Cargo.toml')),
  };
}

function checkVersion(tag) {
  const version = versionFromTag(tag);
  const problems = versionMismatches(version, versionsInRepo());
  if (changelogSection(read('CHANGELOG.md'), version) === null) {
    problems.push(`CHANGELOG.md has no "## [${version}]" section`);
  }
  if (problems.length > 0) {
    console.error(problems.map((problem) => `- ${problem}`).join('\n'));
    process.exit(1);
  }
  console.log(`version ${version} agrees everywhere`);
}

/** Fails when a release binary holds something shaped like a Google client id or secret (ADR-0036). */
function scanBinaries(paths) {
  const problems = [];
  for (const path of paths) {
    for (const what of googleCredentialShapes(readFileSync(path))) problems.push(`${path} contains ${what}`);
  }
  if (problems.length > 0) {
    console.error(problems.map((problem) => `- ${problem}`).join('\n'));
    process.exit(1);
  }
  console.log(`no Google client id or secret in ${paths.length} file(s)`);
}

function findInstaller(version) {
  const directory = join(ROOT, 'src-tauri', 'target', 'release', 'bundle', 'nsis');
  const name = readdirSync(directory).find((file) => file.endsWith(`_${version}_x64-setup.exe`));
  if (name === undefined) throw new Error(`no installer for ${version} in ${directory}`);
  return join(directory, name);
}

function assemble(tag, outDirectory) {
  const version = versionFromTag(tag);
  const installer = findInstaller(version);
  const signature = readFileSync(`${installer}.sig`, 'utf8');
  mkdirSync(outDirectory, { recursive: true });
  const assetName = installerAssetName(version);
  const asset = join(outDirectory, assetName);
  copyFileSync(installer, asset);
  const hash = createHash('sha256').update(readFileSync(asset)).digest('hex');
  writeFileSync(join(outDirectory, 'SHA256SUMS'), `${hash}  ${assetName}\n`);
  const notes = changelogSection(read('CHANGELOG.md'), version) ?? '';
  const manifest = latestJson({ version, notes, signature, publishedAt: new Date().toISOString() });
  writeFileSync(join(outDirectory, 'latest.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  writeFileSync(join(outDirectory, 'RELEASE_NOTES.md'), `${notes}\n`);
  console.log(`assembled ${assetName} (${hash.slice(0, 12)}...), SHA256SUMS, latest.json`);
}

/**
 * Linux job, after the Windows job made the draft: copies the AppImage and the .deb, writes SHA256SUMS-linux and
 * a latest.json that is the draft's own file plus the Linux platform. Arguments: tag, output folder, the draft's
 * current latest.json.
 */
function assembleLinux(tag, outDirectory, currentManifestPath) {
  const version = versionFromTag(tag);
  const directory = join(ROOT, 'src-tauri', 'target', 'release', 'bundle');
  const names = linuxAssetNames(version);
  const appImageSource = join(directory, 'appimage', `Orbit OS_${version}_amd64.AppImage`);
  const debSource = join(directory, 'deb', `Orbit OS_${version}_amd64.deb`);
  mkdirSync(outDirectory, { recursive: true });
  const lines = [];
  for (const [source, name] of [[appImageSource, names.appImage], [debSource, names.deb]]) {
    const target = join(outDirectory, name);
    copyFileSync(source, target);
    lines.push(`${createHash('sha256').update(readFileSync(target)).digest('hex')}  ${name}`);
  }
  writeFileSync(join(outDirectory, 'SHA256SUMS-linux'), `${lines.join('\n')}\n`);
  const signature = readFileSync(`${appImageSource}.sig`, 'utf8');
  const merged = withLinuxPlatform(JSON.parse(readFileSync(currentManifestPath, 'utf8')), { version, signature });
  writeFileSync(join(outDirectory, 'latest.json'), `${JSON.stringify(merged, null, 2)}\n`);
  console.log(`assembled ${names.appImage}, ${names.deb}, SHA256SUMS-linux, latest.json with linux-x86_64`);
}

const [, , mode, ...rest] = process.argv;
if (mode === '--self-test') {
  selfTest();
  console.log('prepare-release self-test passed');
} else if (mode === '--check-version' && rest.length === 1) {
  checkVersion(rest[0]);
} else if (mode === '--scan-binary' && rest.length >= 1) {
  scanBinaries(rest);
} else if (mode === '--assemble' && rest.length === 2) {
  assemble(rest[0], rest[1]);
} else if (mode === '--assemble-linux' && rest.length === 3) {
  assembleLinux(rest[0], rest[1], rest[2]);
} else {
  console.error(
    'usage: prepare-release.mjs --self-test | --check-version <tag> | --scan-binary <file>... | --assemble <tag> <out-dir> | --assemble-linux <tag> <out-dir> <latest.json>',
  );
  process.exit(2);
}
