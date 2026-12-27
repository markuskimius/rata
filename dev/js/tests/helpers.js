// Helpers shared by the tests: rata's binaries, scratch folders, and free
// ports.

import { chmodSync, existsSync, lstatSync, readdirSync, rmSync } from 'node:fs';
import net from 'node:net';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const REPO = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..');
const EXE = process.platform === 'win32' ? '.exe' : '';

/** The path of one of rata's programs (rata, rmp, rata-cron,
 * rata-monitor, or the testsvc example): $RATA_BIN, $RMP_BIN,
 * $RATA_CRON_BIN, ..., or target/debug's (cargo build --bin rata --bin rmp
 * --bin rata-cron --bin rata-monitor --example testsvc); null if there is
 * none. */
export function binary(name) {
  const env = process.env[`${name.toUpperCase().replaceAll('-', '_')}_BIN`];
  if (env) return env;
  const p = join(REPO, 'target', 'debug', ...(name === 'testsvc' ? ['examples'] : []), name + EXE);
  return existsSync(p) ? p : null;
}

/** Remove a scratch directory, including the read-only files rata install
 * writes. Links are removed, never followed. */
export function removeTree(path) {
  const writable = (p) => {
    const st = lstatSync(p);
    if (st.isSymbolicLink()) return;
    chmodSync(p, st.mode | 0o200);
    if (st.isDirectory()) for (const e of readdirSync(p)) writable(join(p, e));
  };
  if (!existsSync(path)) return;
  writable(path);
  rmSync(path, { recursive: true, force: true, maxRetries: 5 });
}

/** n free ports in a row. */
export async function freePorts(n) {
  const tryBind = (port) => new Promise((resolve) => {
    const s = net.createServer();
    s.once('error', () => resolve(null));
    s.listen({ host: '127.0.0.1', port, exclusive: true }, () => resolve(s));
  });
  for (;;) {
    const first = await tryBind(0);
    const base = first.address().port;
    const held = [first];
    let ok = base + n <= 65535;
    for (let p = base + 1; ok && p < base + n; p++) {
      const s = await tryBind(p);
      if (s) held.push(s);
      else ok = false;
    }
    await Promise.all(held.map((s) => new Promise((r) => s.close(r))));
    if (ok) return Array.from({ length: n }, (_, i) => base + i);
  }
}
