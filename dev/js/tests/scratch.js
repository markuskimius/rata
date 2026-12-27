// Scratch rata installs for the tests: work/cfg written directly, as rata's
// own tests do (no rata init, so no RATA_MONITOR or RATA_CRON that could
// match a real one), running the testsvc example as services and jobs.

import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, delimiter, dirname, join } from 'node:path';
import { binary, removeTree } from './helpers.js';

/** Why the install tests can't run, or false. */
export function needs() {
  for (const name of ['rata', 'rata-cron', 'rata-monitor', 'testsvc']) {
    if (!binary(name)) return `needs ${name} (cargo build --bin rata --bin rata-cron --bin rata-monitor --example testsvc)`;
  }
  return false;
}

/** A TOML array of the arguments, each in single quotes. */
export function tomlArgs(args) {
  return `[${args.map((a) => `'${a}'`).join(', ')}]`;
}

/** PATH with rata-cron's folder first, where the library finds the runner
 * for jobs. */
export function pathWithCron() {
  return dirname(binary('rata-cron')) + delimiter + (process.env.PATH ?? '');
}

let made = 0;

/** A scratch install. `close` stops the services named in `started` (by
 * name only: never a bare `rata stop`) and removes it. */
export class Scratch {
  constructor(name) {
    made += 1;
    this.tag = `${name}-${process.pid}-${made}-${Date.now()}`;
    this.root = mkdtempSync(join(tmpdir(), `rata-dev-js-${name}-`));
    mkdirSync(join(this.root, 'work', 'cfg'), { recursive: true });
    this.started = [];
  }

  write(file, text) {
    writeFileSync(join(this.root, 'work', 'cfg', file), text);
  }

  /** A TOML array that runs testsvc, tagged for this install and `svc`. */
  svc(svc, ...extra) {
    return tomlArgs([binary('testsvc'), '--tag', `${this.tag}-${svc}`, ...extra]);
  }

  /** rata-monitor copied into $RATA/bin, so its command line is this
   * install's own. */
  monitorCopy() {
    const src = binary('rata-monitor');
    mkdirSync(join(this.root, 'bin'), { recursive: true });
    const exe = join(this.root, 'bin', basename(src));
    copyFileSync(src, exe);
    return exe;
  }

  logs() {
    let out = '';
    for (const d of ['work/log', 'work/log/cron']) {
      let names = [];
      try {
        names = readdirSync(join(this.root, d)).sort();
      } catch {
        continue;
      }
      for (const n of names) {
        const p = join(this.root, d, n);
        if (statSync(p).isFile()) out += `== ${p}\n${readFileSync(p, 'utf8')}`;
      }
    }
    return out;
  }

  close() {
    if (this.started.length) {
      spawnSync(binary('rata'), ['stop', ...this.started], { env: { ...process.env, RATA: this.root }, timeout: 120000 });
    }
    removeTree(this.root);
  }
}
