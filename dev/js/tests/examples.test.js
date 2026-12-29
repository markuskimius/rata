// The examples in dev/examples/js, which the JavaScript chapters of the
// book show (docs/develop/js): their own tests, the quick starts (the
// guide's and the README's), CommonJS, the browser client, then the PRICES
// service run by rata in a scratch install, with the clients and the first
// program (monitor_status.mjs) run against it as programs, and the programs
// of the chapters on the install and its services, the monitor and jobs,
// the node in a cluster (without one), and REX, against a scratch install
// of their own. Some need rata's
// binaries: set RATA_BIN, RMP_BIN, and so on, or build them (cargo build
// --bin rata --bin rmp --bin rata-cron --bin rata-monitor --example testsvc).

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, before, describe, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { Client } from '../lib/index.js';
import { REPO, binary, freePorts, removeTree } from './helpers.js';
import { Scratch, needs, pathWithCron, tomlArgs } from './scratch.js';

const EXAMPLES = join(REPO, 'dev', 'examples', 'js');
const LIB = join(REPO, 'dev', 'js');

/** Make `import ... from 'rata-dev'` in `dir` find this checkout's library,
 * as `npm install rata-dev` there would: a link at node_modules/rata-dev
 * (a junction on Windows, which needs no privilege). */
function linkLibrary(dir) {
  const link = join(dir, 'node_modules', 'rata-dev');
  try {
    lstatSync(link);
    return; // already there (npm install, or an earlier run)
  } catch {
    // not yet
  }
  mkdirSync(dirname(link), { recursive: true });
  symlinkSync(LIB, link, 'junction');
}

linkLibrary(EXAMPLES);

// The example's own tests, run here too.
await import(pathToFileURL(join(EXAMPLES, 'test_prices.mjs')).href);
const { makeServer } = await import(pathToFileURL(join(EXAMPLES, 'prices_server.mjs')).href);

function node(args, options = {}) {
  return spawnSync(process.execPath, args, { encoding: 'utf8', timeout: 60000, ...options });
}

describe('quick start', () => {
  test('the guide', async () => {
    const [port] = await freePorts(1);
    const r = node(['quickstart.mjs', String(port)], { cwd: EXAMPLES });
    assert.deepEqual([r.status, r.stdout], [0, 'ok hello, world\n'], r.stderr);
  });

  test('from CommonJS', async () => {
    const [port] = await freePorts(1);
    const r = node(['commonjs.cjs', String(port)], { cwd: EXAMPLES });
    // require() of ES modules: on by default from Node 22.12 (and 20.19).
    const required = process.features.require_module ? 'require: true' : 'require: not on this Node';
    assert.deepEqual([r.status, r.stdout], [0, `hello, world\n${required}\n`], r.stderr);
  });

  test('the README', async () => {
    // The package's README (npm shows it) has its own copy of the quick start.
    // Run from the package's folder, where `rata-dev` names the package itself.
    const readme = readFileSync(join(LIB, 'README.md'), 'utf8');
    const [port] = await freePorts(1);
    const code = readme.split(/```js\r?\n/, 2)[1].split('```', 1)[0].replaceAll('7771', String(port));
    const r = node(['--input-type=module', '-e', code], { cwd: LIB });
    assert.deepEqual([r.status, r.stdout], [0, 'ok hello, world\n'], r.stderr);
  });
});

describe('browser client', { skip: typeof WebSocket === 'undefined' && 'needs WebSocket (Node 22)' }, () => {
  test('latestPrice', async () => {
    const { latestPrice } = await import(pathToFileURL(join(EXAMPLES, 'browser_client.mjs')).href);
    const server = await makeServer({ service: 'PRICES', listen: ['127.0.0.1:0'] }).start();
    try {
      const options = { host: '127.0.0.1', port: server.port(), tls: false };
      assert.equal(await latestPrice('AAPL', options), 187.5);
      assert.equal(await latestPrice('XYZ', options), null);
    } finally {
      await server.stop();
    }
  });
});

describe('under rata', { skip: !(binary('rata') && binary('rmp')) && 'needs the rata and rmp binaries' }, () => {
  // PRICES as a rata service, as "Running under rata" describes.
  let tmp, root, env, port;

  const rata = (...args) => {
    const r = spawnSync(binary('rata'), args, { env, encoding: 'utf8', timeout: 60000 });
    assert.equal(r.status, 0, `rata ${args.join(' ')}: exit ${r.status}\n${r.stdout}${r.stderr}`);
    return r.stdout;
  };

  before(async () => {
    tmp = mkdtempSync(join(tmpdir(), 'rmp-js-examples-'));
    root = join(tmp, 'rata');
    env = { ...process.env, RATA: root };
    [port] = await freePorts(1);
    rata('init', root);
    mkdirSync(join(root, 'bin'), { recursive: true });
    copyFileSync(join(EXAMPLES, 'prices_server.mjs'), join(root, 'bin', 'prices_server.mjs'));
    linkLibrary(root); // stands for `npm install --prefix "$RATA" rata-dev`
    rata('secret', join(root, 'core', 'private', 'prices.secret'));
    // The service.toml entry from docs/develop/js/rmp.md, with this Node and a free port.
    const cfg = join(root, 'core', 'cfg', 'service.toml');
    const start = `[${JSON.stringify(process.execPath)}, "\${RATA}/bin/prices_server.mjs"]`;
    writeFileSync(cfg, `${readFileSync(cfg, 'utf8')}\n[[service]]\nname   = "PRICES"\nstart  = ${start}\nport   = ${port}\nsecret = "prices.secret"\n`);
    rata('install');
    try {
      rata('start', 'PRICES');
    } catch (e) {
      e.message += `\nlog:\n${logs()}`;
      throw e;
    }
    const deadline = Date.now() + 15000;
    for (;;) {
      const r = spawnSync(binary('rmp'), ['test', 'PRICES', 'ping'], { env, encoding: 'utf8' });
      if (r.status === 0) break;
      if (Date.now() > deadline) assert.fail(`PRICES never answered: ${r.stdout}${r.stderr}\nlog:\n${logs()}`);
      await sleep(200);
    }
  });

  after(() => {
    try {
      if (root) rata('stop', 'PRICES'); // only PRICES: never a bare `rata stop`
    } finally {
      if (tmp) removeTree(tmp);
    }
  });

  const logs = () => {
    const dir = join(root, 'work', 'log');
    return readdirSync(dir).filter((f) => f.startsWith('PRICES_')).map((f) => readFileSync(join(dir, f), 'utf8')).join('');
  };

  const runClient = (...args) => {
    const r = node(['prices_client.mjs', ...args], { cwd: EXAMPLES, env });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    return r.stdout;
  };

  test('the client', () => {
    // First: it reads AAPL before the next test changes it.
    const out = runClient();
    assert.match(out, /^PRICES isn't in a cluster\nAAPL: 187\.5$/m); // first, after connecting
    assert.match(out, /^AAPL: 187\.5$/m);
    assert.match(out, /^XYZ: error: no price for XYZ \(unknown_symbol\)$/m);
    assert.match(out, /^AAPL: warn: AAPL moves 33%, from 187\.5 to 250 \(big_move\)$/m);
    assert.doesNotMatch(out, /set to/); // not confirmed
    assert.equal(out.split('AAPL 187.5, MSFT 410.25, NVDA 129\n').length, 3); // Promise.all, then send and recv
    assert.match(out, /^report: \{"count":3,"average":242\.25\}$/m);
    assert.match(out, /^status: ok 3 prices, changed \d+s ago \{"symbols":3,"age_secs":\d+\}$/m);
  });

  test('confirmed, then direct', () => {
    assert.match(runClient('--yes'), /^AAPL: set to 250$/m);
    const out = runClient('--direct', String(port), '--yes');
    assert.match(out, /^AAPL: 250$/m); // set by the run before
    assert.match(out, /^AAPL: set to 250$/m); // no move, so no warning
    assert.doesNotMatch(out, /big_move/);
  });

  test('the first program: monitor_status.mjs', () => {
    // Getting started's first program, asking PRICES (rather than the
    // monitor, which this install doesn't run) for its status by name.
    let r = node(['monitor_status.mjs', 'PRICES'], { cwd: EXAMPLES, env });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /^PRICES: ok {2}3 prices, changed \d+s ago\n$/);
    // A name the install doesn't have: exit 1, and why.
    r = node(['monitor_status.mjs', 'NO_SUCH'], { cwd: EXAMPLES, env });
    assert.equal(r.status, 1, r.stdout + r.stderr);
    assert.equal(r.stderr, 'NO_SUCH: unknown service "NO_SUCH" (RMP services: RATA_MONITOR, RATA_CRON, PRICES) (invalid_argument)\n');
  });

  test('rmp test and rata status', () => {
    const r = spawnSync(binary('rmp'), ['test', 'PRICES', 'price', '"NVDA"'], { env, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /"price": 129\b/);
    const out = rata('status', '-v', 'PRICES');
    assert.match(out, /PRICES/);
    assert.match(out, / {4}status {5}OK +3 prices, changed/);
  });

  test('a wrong secret is refused', async () => {
    const options = { host: 'localhost', port, tls: 'default', ownCaDir: join(root, 'work', 'public'), secret: `rmp1_${'A'.repeat(43)}` };
    await assert.rejects(async () => {
      const c = await Client.connect(options);
      try {
        await c.request('ping');
      } finally {
        c.close();
      }
    }, { code: 'auth_invalid' });
  });
});

describe('the library chapters', { skip: needs() }, () => {
  // services.mjs, jobs.mjs, node.mjs, and rex.mjs, against a scratch
  // install with WEB, IDLE (only started by name), RATA_MONITOR (a copy of
  // rata-monitor in $RATA/bin, sampling every 5 seconds), a remote service
  // FAR, and jobs OK, FAIL (exit 3), and SLOW; no cluster.
  let sc, env;

  before(() => {
    sc = new Scratch('library');
    const monitor = sc.monitorCopy();
    sc.write(
      'service.toml',
      `[[service]]\nname = "RATA_MONITOR"\ndescription = "rata Monitor"\nstart = ${tomlArgs([monitor])}\nexplicit_stop = true\n\n`
        + `[[service]]\nname = "WEB"\ndescription = "Web server"\nstart = ${sc.svc('WEB')}\n\n`
        + `[[service]]\nname = "IDLE"\nstart = ${sc.svc('IDLE')}\nexplicit_start = true\n\n`
        + '[[service]]\nname = "FAR"\nhost = "far.example.com"\nport = 7767\n',
    );
    sc.write('monitor.toml', 'interval = 5\nsystem = false\n');
    sc.write(
      'cron.toml',
      `[[job]]\nname = "OK"\ncommand = ${sc.svc('OK', '--exit-now', '0')}\n\n`
        + `[[job]]\nname = "FAIL"\ncommand = ${sc.svc('FAIL', '--exit-now', '3')}\n\n`
        + `[[job]]\nname = "SLOW"\ncommand = ${sc.svc('SLOW', '--exit-after', '60')}\nstop_timeout = "3s"\n`,
    );
    sc.started = ['WEB', 'IDLE', 'RATA_MONITOR'];
    env = { ...process.env, PATH: pathWithCron(), RATA: sc.root, RATA_LOCK_TIMEOUT: '10' };
  });

  after(() => sc?.close());

  const run = (args, code = 0) => {
    const r = node(args, { cwd: EXAMPLES, env, timeout: 120000 });
    assert.equal(r.status, code, `${args.join(' ')}: ${r.stdout}${r.stderr}\nlogs:\n${sc.logs()}`);
    return r;
  };
  const squeeze = (s) => s.split(/\s+/).filter(Boolean).join(' '); // ignoring how wide the columns are

  test('services.mjs and jobs.mjs', async () => {
    // The install and its services.
    let out = squeeze(run(['services.mjs']).stdout);
    for (const want of [
      `install ${sc.root} `,
      'RATA_MONITOR rata Monitor ',
      'WEB Web server IDLE [started only by name]',
      'FAR [remote, far.example.com:7767]',
      'RATA_MONITOR stopped WEB stopped IDLE stopped',
    ]) assert.ok(out.includes(want), `${want}\n${out}`);
    assert.match(run(['services.mjs', 'start', 'web']).stdout, /^start WEB: started, pid /);
    run(['services.mjs', 'start', 'RATA_MONITOR']);
    assert.match(squeeze(run(['services.mjs']).stdout), /WEB running pid \d+, up \d+s/);
    assert.match(run(['services.mjs', 'stop', 'NOPE'], 1).stderr, /^NOPE: unknown service "NOPE" .*\(unknown_service\)\n$/);
    out = run(['services.mjs', 'restart', 'WEB']).stdout;
    assert.match(out, /^stop WEB: stopped, pid \d+\nstart WEB: started, pid \d+\n$/);

    // The monitor and jobs: wait for the monitor's first sample.
    const deadline = Date.now() + 40000;
    for (;;) {
      out = run(['jobs.mjs']).stdout;
      if (out.startsWith('system: ok')) break;
      assert.ok(Date.now() < deadline, `the monitor reported no ok: ${out}\n${sc.logs()}`);
      await sleep(500);
    }
    assert.match(out, / ok\nsampled: \d{4}-\d\d-\d\d .* \(\d+s ago\)\njobs: ok {2}3 jobs, none running\n$/);
    assert.equal(run(['jobs.mjs', 'run', 'ok']).stdout, 'ok exited 0\n');
    assert.equal(run(['jobs.mjs', 'run', 'FAIL'], 3).stdout, 'FAIL exited 3\n');
    assert.match(run(['jobs.mjs']).stdout, /jobs: error {2}job FAIL failed \(exit 3\)/);
    assert.equal(run(['jobs.mjs', 'stop', 'SLOW']).stdout, 'SLOW: not running\n');
    assert.match(run(['jobs.mjs', 'run', 'NOPE'], 1).stderr, /\(unknown_job\)\n$/);
  });

  test('node.mjs', () => {
    // Without a cluster, as tests/cluster.rs runs Rust's: the node is the
    // primary, and the node's commands fail.
    assert.match(run(['node.mjs']).stdout, /^\S+ is PRIMARY \(epoch 0, settled\)\n$/);
    assert.equal(run(['node.mjs', 'where', 'PRICES']).stdout, 'not in a cluster\n');
    assert.match(run(['node.mjs', 'failover'], 1).stderr, /\(not_in_cluster\)\n$/);
    assert.match(run(['node.mjs', 'fail', 'WEB', 'the feed is gone'], 1).stderr, /\(not_in_cluster\)\n$/);
    assert.match(run(['node.mjs', 'nonsense']).stderr, /^usage: node /);
  });

  test('rex.mjs', () => {
    assert.equal(
      run(['rex.mjs']).stdout,
      "{ name: 'web-eu', port: 8081 }\n[[service]]\nname = \"WEB_EU\"\nport = 8081\n"
        + 'bad:1:1: cannot add int and string; hint: convert with str() (rex.type.operand)\n',
    );
    assert.equal(run(['rex.mjs', '[base, upper(region)]']).stdout, '[8080,"EU"]\n');
    assert.equal(run(['rex.mjs', '1 +'], 1).stdout, 'expr:1:4: expected an expression, found the end (rex.syntax.token)\n');
  });
});
