// Build the native addon and copy it to native/rata.<key>.node, where
// lib/native.js finds it.
//
//     node scripts/build.mjs [--release] [--locked] [--target RUST_TARGET]
//
// Without --target it builds for this machine. musl targets are built
// with -C target-feature=-crt-static, without which Rust makes no shared
// library for them.

import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { TARGETS, platformKey } from '../lib/platform.js';

const HERE = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const release = args.includes('--release');
const t = args.indexOf('--target');
const target = t >= 0 ? args[t + 1] : null;

const key = target ? Object.keys(TARGETS).find((k) => TARGETS[k] === target) : platformKey();
if (!key) {
  console.error(`build: no platform key for target ${target} (known: ${Object.values(TARGETS).join(', ')})`);
  process.exit(2);
}
const triple = target ?? TARGETS[key];
const cargo = [
  'build', '--lib', ...(release ? ['--release'] : []), ...(args.includes('--locked') ? ['--locked'] : []),
  ...(target ? ['--target', target] : []),
];
const env = { ...process.env };
if (triple?.endsWith('-musl')) env.RUSTFLAGS = `${env.RUSTFLAGS ?? ''} -C target-feature=-crt-static`.trim();
console.log(`build: cargo ${cargo.join(' ')}`);
const r = spawnSync('cargo', cargo, { cwd: HERE, env, stdio: 'inherit', shell: process.platform === 'win32' });
if (r.status !== 0) process.exit(r.status ?? 1);

const profile = release ? 'release' : 'debug';
const out = join(HERE, 'target', ...(target ? [target] : []), profile);
const lib = process.platform === 'win32' || triple?.includes('windows')
  ? 'rata_dev_js.dll'
  : triple?.includes('apple') || (!target && process.platform === 'darwin')
    ? 'librata_dev_js.dylib'
    : 'librata_dev_js.so';
mkdirSync(join(HERE, 'native'), { recursive: true });
const dest = join(HERE, 'native', `rata.${key}.node`);
copyFileSync(join(out, lib), dest);
console.log(`build: ${dest}`);
