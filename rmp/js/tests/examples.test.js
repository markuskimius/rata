// The examples in rmp/examples/js, which docs/develop/js/getting-started.md
// and rmp.md show: their own tests, the quick starts (the guide's and the
// README's), CommonJS, the browser client, then the PRICES service run by
// rata in a scratch install, with the clients and the first program
// (monitor_status.mjs) run against it as programs. Some need the rata and rmp
// binaries: set RATA_BIN and RMP_BIN, or build them (cargo build).

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, before, describe, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { Client } from '../src/index.js';
import { REPO, binary, freePorts, removeTree } from './helpers.js';

const EXAMPLES = join(REPO, 'rmp', 'examples', 'js');
const LIB = join(REPO, 'rmp', 'js');

/** Make `import ... from 'rata-rmp'` in `dir` find this checkout's library,
 * as `npm install rata-rmp` there would: a link at node_modules/rata-rmp
 * (a junction on Windows, which needs no privilege). */
function linkLibrary(dir) {
  const link = join(dir, 'node_modules', 'rata-rmp');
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
    // Run from the package's folder, where `rata-rmp` names the package itself.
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
    linkLibrary(root); // stands for `npm install --prefix "$RATA" rata-rmp`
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
    assert.match(r.stderr, /^NO_SUCH: no RMP service 'NO_SUCH' in .*\(invalid_argument\)\n$/);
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
