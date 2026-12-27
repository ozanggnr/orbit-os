// Fails when a path named in docs/CODEMAP.md does not exist.
// Only backtick spans that look like repo paths are checked: they contain a "/"
// or end in a known file extension, and have no spaces.
import process from 'node:process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const mapPath = join(root, 'docs', 'CODEMAP.md');
const MAX_LINES = 150;
const EXTENSION = /\.(ts|tsx|rs|mjs|ps1|json|md|yml|css|sql|toml)$/;

/** @param {string} text */
export function pathsIn(text) {
  const found = new Set();
  for (const match of text.matchAll(/`([^`\s]+)`/g)) {
    const token = match[1];
    if (token.includes('/') || EXTENSION.test(token)) {
      found.add(token.replace(/\/$/, ''));
    }
  }
  return [...found];
}

function main() {
  const text = readFileSync(mapPath, 'utf8');
  const problems = [];
  const lines = text.split('\n').length - (text.endsWith('\n') ? 1 : 0);
  if (lines > MAX_LINES) {
    problems.push(`docs/CODEMAP.md has ${lines} lines, limit is ${MAX_LINES}`);
  }
  for (const path of pathsIn(text)) {
    if (!existsSync(join(root, path))) {
      problems.push(`missing path: ${path}`);
    }
  }
  if (problems.length > 0) {
    process.stderr.write(`check-codemap failed:\n${problems.map((p) => `  ${p}`).join('\n')}\n`);
    process.exit(1);
  }
  process.stdout.write(`check-codemap ok (${pathsIn(text).length} paths, ${lines} lines)\n`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main();
}
