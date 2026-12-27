// Which of the package's native binaries this Node can load: the platform
// keys, and the Rust targets they are built for (scripts/build.mjs).

import { readFileSync } from 'node:fs';

/** The platform keys of the binaries the package ships, each with its Rust
 * target: native/rata.<key>.node. */
export const TARGETS = {
  'linux-x64-gnu': 'x86_64-unknown-linux-gnu',
  'linux-arm64-gnu': 'aarch64-unknown-linux-gnu',
  'linux-x64-musl': 'x86_64-unknown-linux-musl',
  'linux-arm64-musl': 'aarch64-unknown-linux-musl',
  'darwin-x64': 'x86_64-apple-darwin',
  'darwin-arm64': 'aarch64-apple-darwin',
  'win32-x64-msvc': 'x86_64-pc-windows-msvc',
  'win32-arm64-msvc': 'aarch64-pc-windows-msvc',
};

/** Whether this Linux uses musl (Alpine) rather than glibc. */
export function isMusl() {
  if (process.platform !== 'linux') return false;
  try {
    const report = process.report?.getReport?.();
    if (report && typeof report === 'object') {
      if (report.header?.glibcVersionRuntime) return false;
      if ((report.sharedObjects ?? []).some((f) => /ld-musl-|libc\.musl-/.test(f))) return true;
    }
  } catch {
    // No report: look at ldd instead.
  }
  try {
    return readFileSync('/usr/bin/ldd', 'utf8').includes('musl');
  } catch {
    return false;
  }
}

/** This Node's platform key, such as "linux-x64-gnu" or "darwin-arm64". */
export function platformKey() {
  const { platform, arch } = process;
  if (platform === 'linux') return `linux-${arch}-${isMusl() ? 'musl' : 'gnu'}`;
  if (platform === 'win32') return `win32-${arch}-msvc`;
  return `${platform}-${arch}`;
}
