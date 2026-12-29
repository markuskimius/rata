// Loads the native addon (Rust, napi-rs) for this platform from
// native/rata.<key>.node, or the file RATA_DEV_NATIVE names, and turns its
// errors into RataError and RmpError.

import { existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { RataError, RmpError } from './messages.js';
import { TARGETS, platformKey } from './platform.js';

/** The addon in `file`, whatever its name ends with (a build's own
 * librata_dev_js.so, .dylib, or rata_dev_js.dll works too). */
function open(file) {
  const m = { exports: {} };
  process.dlopen(m, file);
  return m.exports;
}

function load() {
  const own = process.env.RATA_DEV_NATIVE;
  if (own) return open(own);
  const key = platformKey();
  const file = fileURLToPath(new URL(`../native/rata.${key}.node`, import.meta.url));
  if (!existsSync(file)) {
    const known = Object.keys(TARGETS).join(', ');
    const why = key in TARGETS
      ? `the package has no ${file} (in a checkout of rata, build it with npm run build in dev/js)`
      : `there is no binary for ${key} (the package has ${known}); build one from source with Rust: npm run build in dev/js of the rata repository`;
    throw new Error(`rata-dev: cannot load its native library: ${why}`);
  }
  return open(file);
}

/** The addon's functions and classes. */
export const native = load();

const MARK = '\u0001rata-error:';

/** A native error as a RataError (or RmpError); anything else as it is. */
export function fromNative(e) {
  if (!(e instanceof Error) || typeof e.message !== 'string' || !e.message.startsWith(MARK)) return e;
  let f;
  try {
    f = JSON.parse(e.message.slice(MARK.length));
  } catch {
    return e;
  }
  const Cls = f.rmp ? RmpError : RataError;
  return new Cls(f.code, f.message, { source: f.source ?? null, line: f.line ?? null, column: f.column ?? null, warning: f.warning === true });
}

/** Call `f`, throwing its native errors as RataError. */
export function call(f) {
  try {
    return f();
  } catch (e) {
    throw fromNative(e);
  }
}

/** Await `p`, rejecting with its native errors as RataError. */
export async function wait(p) {
  try {
    return await p;
  } catch (e) {
    throw fromNative(e);
  }
}
