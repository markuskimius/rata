// Tests for Install (an install, its services, the monitor's and the
// scheduler's documents, and jobs), rex, and datetime, against scratch
// installs running testsvc services and jobs. They need the rata,
// rata-cron, rata-monitor, and testsvc binaries (scratch.js).

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { closeSync, mkdirSync, openSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, test } from 'node:test';
import { Install, PATH_NAMES, RataError, Report, datetime, rex } from '../lib/index.js';
import { Scratch, needs, pathWithCron } from './scratch.js';

const skip = needs();

describe('opening', () => {
  test('fails clearly', () => {
    assert.throws(() => Install.open('not/absolute'), (e) => e instanceof RataError && e.code === 'rata_invalid');
    const sc = new Scratch('open');
    try {
      assert.throws(() => Install.open(sc.root), { code: 'config_not_found' });
      sc.write('service.toml', '[[service]]\nname = "OK"\nstart = "x"\n\n[[service]]\nname = "9BAD"\nstart = "x"\n');
      let err;
      try {
        Install.open(sc.root);
      } catch (e) {
        err = e;
      }
      assert.deepEqual([err.code, err.line, err.column], ['config_invalid', 6, 8], err.message);
      assert.ok(err.source.endsWith('service.toml'));
      assert.match(err.detail, /9BAD/);
      assert.ok(err.message.startsWith(`${err.source}:6:8: `), err.message);
      assert.ok(err.message.endsWith(' (config_invalid)'), err.message);
      const old = process.env.RATA;
      delete process.env.RATA;
      try {
        assert.throws(() => Install.open(), { code: 'rata_not_set' });
      } finally {
        if (old !== undefined) process.env.RATA = old;
      }
    } finally {
      sc.close();
    }
  });
});

describe('configuration', { skip }, () => {
  test('an install and its configuration', () => {
    const sc = new Scratch('config');
    try {
      sc.write(
        'service.toml',
        '[[service]]\nname = "WEB"\ndescription = "Web server"\nstart = "${RATA}/bin/web --port 8080"\nport = 9001\n\n'
          + `[[service]]\nname = "IDLE"\nstart = ${sc.svc('IDLE')}\nexplicit_start = true\nexplicit_stop = true\n\n`
          + '[[service]]\nname = "FAR"\nhost = "far.example.com"\nport = 7767\n',
      );
      const old = process.env.RATA;
      process.env.RATA = sc.root;
      let inst;
      try {
        inst = Install.open(); // from $RATA
      } finally {
        if (old === undefined) delete process.env.RATA;
        else process.env.RATA = old;
      }
      assert.equal(inst.root, sc.root);
      assert.equal(inst.path('log'), join(sc.root, 'work', 'log'));
      assert.equal(inst.path('cronState'), join(sc.root, 'work', 'cron', 'state'));
      assert.equal(inst.path('serviceToml'), join(sc.root, 'work', 'cfg', 'service.toml'));
      assert.equal(inst.path('public'), join(sc.root, 'work', 'public'));
      assert.equal(PATH_NAMES.length, 18);
      for (const n of PATH_NAMES) assert.ok(inst.path(n).startsWith(sc.root), n);
      assert.throws(() => inst.path('nope'), { code: 'invalid_argument' });
      assert.throws(() => inst.path('core_cfg'), { code: 'invalid_argument' }); // camelCase in JavaScript

      const [web, idle] = inst.services();
      assert.deepEqual(web, {
        name: 'WEB', description: 'Web server', start: [`${sc.root}/bin/web`, '--port', '8080'], port: 9001,
        explicitStart: false, explicitStop: false,
      });
      assert.deepEqual([idle.description, idle.port, idle.explicitStart, idle.explicitStop], [null, null, true, true]);
      assert.deepEqual(inst.service('web'), web);
      assert.throws(() => inst.service('NOPE'), (e) => e.code === 'unknown_service' && /configured: WEB, IDLE/.test(e.message));
      assert.throws(() => inst.service('far'), { code: 'remote_service' });
      assert.deepEqual(inst.remotes(), [{ name: 'FAR', description: null, host: 'far.example.com', port: 7767 }]);
      assert.deepEqual(inst.remote('Far'), inst.remotes()[0]);
      assert.equal(inst.remote('WEB'), null);

      // Reload after a change; a broken file leaves it as it was.
      sc.write('service.toml', '[[service]]\nname = "ONLY"\nstart = "x"\n');
      inst.reload();
      assert.deepEqual(inst.services().map((s) => s.name), ['ONLY']);
      assert.deepEqual(inst.remotes(), []);
      sc.write('service.toml', '[[service]]\nname = "ONLY"\n');
      assert.throws(() => inst.reload(), { code: 'config_invalid' });
      assert.equal(inst.services().length, 1);
    } finally {
      sc.close();
    }
  });
});

describe('services', { skip }, () => {
  test('start, status, and stop', async () => {
    const sc = new Scratch('services');
    try {
      sc.write(
        'service.toml',
        `[[service]]\nname = "WEB"\nstart = ${sc.svc('WEB')}\n\n`
          + `[[service]]\nname = "IDLE"\nstart = ${sc.svc('IDLE')}\nexplicit_start = true\n\n`
          + `[[service]]\nname = "BROKEN"\nstart = ${sc.svc('BROKEN', '--exit-now', '3')}\nexplicit_start = true\n`,
      );
      sc.started = ['WEB', 'IDLE'];
      const inst = Install.open(sc.root);

      // Without names, explicit_start services are skipped.
      let r = await inst.start();
      assert.ok(r instanceof Report);
      assert.equal(r.length, 3);
      const [first, second, third] = r;
      assert.deepEqual([first.action, first.name, first.outcome], ['start', 'WEB', 'started']);
      assert.match(first.message, /^started, pid /);
      assert.ok(first.pids[0] > 0);
      assert.ok(first.log.startsWith(join(sc.root, 'work', 'log', 'WEB_')), first.log);
      assert.deepEqual([second.name, second.outcome, second.pids, second.log], ['IDLE', 'skipped', [], null]);
      assert.match(second.message, /explicit_start/);
      assert.equal(third.outcome, 'skipped');
      assert.ok(r.ok);

      // A failing service: the report says so.
      r = await inst.start('broken');
      assert.equal(r.entries[0].outcome, 'start_failed');
      assert.match(r.entries[0].message, /exited within/);
      assert.ok(!r.ok);
      assert.ok(!r.entries[0].ok);

      // Status: WEB running, the others stopped.
      const [web, idle] = await inst.status();
      assert.deepEqual([web.name, web.running, web.state, web.pids.length], ['WEB', true, 'running', 1]);
      assert.ok(web.uptime >= 0);
      assert.ok(web.log);
      assert.deepEqual([idle.running, idle.state, idle.pids, idle.uptime, idle.log], [false, 'stopped', [], null, null]);
      assert.deepEqual((await inst.status(['idle', 'web'])).map((s) => s.name), ['WEB', 'IDLE']);
      await assert.rejects(inst.status('nope'), (e) => e instanceof RataError && e.code === 'unknown_service');

      // The document `rata status --json` prints.
      const doc = await inst.statusDocument();
      assert.equal(doc.version, 1);
      assert.deepEqual([doc.services[0].name, doc.services[0].state], ['WEB', 'running']);
      assert.equal(doc.services[1].state, 'stopped');

      // Restart by name: stop, then start.
      r = await inst.restart('WEB', { timeout: 5000 });
      assert.deepEqual([...r].map((e) => [e.action, e.outcome]), [['stop', 'stopped'], ['start', 'started']]);
      // Start what is running; stop all (reverse order), then again.
      assert.equal((await inst.start(['WEB'])).entries[0].outcome, 'already_running');
      r = await inst.stop();
      assert.deepEqual([...r].map((e) => e.name), ['BROKEN', 'IDLE', 'WEB']);
      assert.deepEqual([r.entries[0].outcome, r.entries[2].outcome], ['not_running', 'stopped']);
      assert.ok(r.ok);
      assert.equal((await inst.stop('WEB')).entries[0].outcome, 'not_running');
      assert.equal((await inst.start(null, { all: true })).entries[0].name, 'WEB');
      await inst.stop(null, { all: true });
    } finally {
      sc.close();
    }
  });

  test('the event loop runs while services start', async () => {
    const sc = new Scratch('loop');
    try {
      sc.write('service.toml', `[[service]]\nname = "WEB"\nstart = ${sc.svc('WEB')}\n`);
      sc.started = ['WEB'];
      const inst = Install.open(sc.root);
      let ticks = 0;
      const timer = setInterval(() => (ticks += 1), 5);
      try {
        await inst.start();
        await inst.stop();
      } finally {
        clearInterval(timer);
      }
      assert.ok(ticks > 0, 'no timer ran while starting and stopping');
    } finally {
      sc.close();
    }
  });
});

describe('the node', { skip }, () => {
  // An install without a cluster: the node is always the primary, and
  // the node's commands reject with not_in_cluster.
  test('without a cluster', async () => {
    const sc = new Scratch('node');
    try {
      sc.write('service.toml', `[[service]]\nname = "WEB"\nstart = ${sc.svc('WEB')}\nport = 7770\n`);
      const inst = Install.open(sc.root);
      const st = await inst.nodeState();
      assert.deepEqual([st.cluster, st.state, st.phase, st.role, st.epoch, st.writable], ['', 'PRIMARY', 'settled', 'primary', 0, true]);
      const doc = await inst.nodeDocument();
      assert.deepEqual(doc.nodes, []);
      assert.equal(doc.node.state, 'PRIMARY');
      assert.equal(await inst.serviceOn(st.node, 'WEB'), null);

      // A wait with after 0 answers at once, with the state now.
      const t = Date.now();
      const w = await inst.nodeWait({ after: 0, service: 'WEB', timeout: 200 });
      assert.ok(Date.now() - t < 5000, `${Date.now() - t} ms`);
      assert.deepEqual([w.state, w.seq, w.ack, w.deadline_ms], ['PRIMARY', st.seq, false, 0]);

      const notInCluster = (e) => e instanceof RataError && e.code === 'not_in_cluster' && e.warning === false;
      await assert.rejects(inst.failover(), notInCluster);
      await assert.rejects(inst.failover({ force: true, reason: 'test' }), notInCluster);
      await assert.rejects(inst.startNode({ role: 'secondary' }), notInCluster);
      await assert.rejects(inst.stopNode({ failover: true }), notInCluster);
      await assert.rejects(inst.promote(), notInCluster);
      await assert.rejects(inst.nodeAck('WEB', st.seq, [{ code: 'lag', message: '4 s behind' }, ['x', 'y']]), notInCluster);
      await assert.rejects(inst.reportFailure('WEB', 'the feed is gone'), notInCluster);
      await assert.rejects(inst.startNode({ role: 'boss' }), { code: 'invalid_argument' });
      await assert.rejects(inst.nodeWait({ after: -1 }), { code: 'invalid_argument' });

      // stop() and start() without names move the standalone node as
      // rata stop and rata start do; with names, they leave it alone.
      sc.started = ['WEB'];
      assert.ok((await inst.stop()).ok);
      let now = await inst.nodeState();
      assert.deepEqual([now.state, now.previous], ['STOPPED', 'STOPPING_PRIMARY']);
      assert.match(now.reason, /^stopped \(rata stop by /);
      assert.ok((await inst.start()).ok);
      now = await inst.nodeState();
      assert.deepEqual([now.state, now.previous], ['PRIMARY', 'STARTING_PRIMARY']);
      assert.match(now.reason, /^started \(rata start by /);
      assert.ok((await inst.stop('WEB')).ok);
      assert.deepEqual([(await inst.nodeState()).state, (await inst.nodeState()).seq], ['PRIMARY', now.seq]);
    } finally {
      sc.close();
    }
  });

  test('services held by the role, and crashed ones', async () => {
    const sc = new Scratch('held');
    try {
      sc.write(
        'service.toml',
        `[[service]]\nname = "SPARE"\nstart = ${sc.svc('SPARE')}\nrun_in = ["secondary"]\n\n`
          + `[[service]]\nname = "SHORT"\nstart = ${sc.svc('SHORT', '--exit-after', '2')}\n`,
      );
      sc.started = ['SHORT'];
      const inst = Install.open(sc.root);
      // Standalone, the node is the primary: SPARE runs only on a secondary.
      assert.deepEqual((await inst.status('SPARE')).map((s) => [s.state, s.running]), [['held', false]]);
      // SHORT ends by itself after rata started it: crashed.
      assert.equal((await inst.start('SHORT')).entries[0].outcome, 'started', sc.logs());
      const deadline = Date.now() + 20000;
      let short;
      for (;;) {
        [short] = await inst.status('SHORT');
        if (short.state !== 'running' || Date.now() > deadline) break;
        await new Promise((r) => setTimeout(r, 200));
      }
      assert.deepEqual([short.state, short.running, short.pids], ['crashed', false, []]);
    } finally {
      sc.close();
    }
  });
});

describe('monitor and jobs', { skip }, () => {
  test('monitor documents', async () => {
    const sc = new Scratch('mon');
    try {
      sc.write('service.toml', `[[service]]\nname = "WEB"\nstart = ${sc.svc('WEB')}\n`);
      const inst = Install.open(sc.root);
      const doc = await inst.monDocument();
      assert.deepEqual([doc.version, doc.monitor, doc.level], [1, 'not configured', 'error']);
      assert.match(doc.summary, /rata-monitor/);
      assert.equal(await inst.monLevel(), 'error');
      assert.equal((await inst.monDocument('web')).services[0].name, 'WEB');
      await assert.rejects(inst.monDocument(['x']), { code: 'unknown_service' });
    } finally {
      sc.close();
    }
  });

  test('jobs: start, wait, and stop', async () => {
    const sc = new Scratch('jobs');
    const oldPath = process.env.PATH;
    process.env.PATH = pathWithCron(); // where the library finds rata-cron
    try {
      sc.write('service.toml', '');
      sc.write(
        'cron.toml',
        `[[job]]\nname = "OK"\ncommand = ${sc.svc('OK', '--exit-now', '0')}\n\n`
          + `[[job]]\nname = "FAIL"\ncommand = ${sc.svc('FAIL', '--exit-now', '4')}\n\n`
          + `[[job]]\nname = "SLOW"\ncommand = ${sc.svc('SLOW', '--exit-after', '60')}\nstop_timeout = "3s"\n`,
      );
      const inst = Install.open(sc.root);
      assert.equal((await inst.jobDocument()).summary, '3 jobs, none running');
      assert.equal(await inst.jobStart('ok', { wait: true }), 0, sc.logs());
      assert.equal(await inst.jobStart('FAIL', { wait: true }), 4);
      await assert.rejects(inst.jobStart('nope'), { code: 'unknown_job' });

      // A long run: started without waiting, refused a second time, stopped.
      assert.equal(await inst.jobStart('SLOW'), null);
      await assert.rejects(inst.jobStart('SLOW'), { code: 'job_running' });
      assert.equal((await inst.jobDocument('slow')).jobs[0].running, true);
      assert.equal(await inst.jobStop('slow'), true);
      assert.equal(await inst.jobStop('slow'), false);
      await assert.rejects(inst.jobStop('x'), { code: 'unknown_job' });
      assert.equal((await inst.jobDocument()).level, 'error'); // FAIL failed; SLOW was stopped
      await assert.rejects(inst.jobDocument(['slow', 'nope']), { code: 'unknown_job' });
    } finally {
      process.env.PATH = oldPath;
      sc.close();
    }
  });
});

describe('rex', () => {
  test('eval, set, define, and errors', async () => {
    const env = new rex.Env();
    assert.equal(env.eval('1 + 2'), 3);
    assert.deepEqual(env.eval('{"a": [1, 2.5, "x", null, true]}'), { a: [1, 2.5, 'x', null, true] });
    assert.equal(env.evalJson('{"b": 1, "a": 2}'), '{"b":1,"a":2}');
    assert.deepEqual(Object.keys(env.eval('{"b": 1, "a": 2}')), ['b', 'a']); // keys keep their order
    assert.equal(await env.evalAsync('6 * 7'), 42);
    env.set('region', 'eu');
    env.set('ports', [80, 443]);
    env.set('cfg', { on: true, n: null });
    assert.throws(() => env.set('bad', 1n), { code: 'rex.value.json' });
    assert.throws(() => env.set('bad', undefined), { code: 'rex.value.json' });
    env.define('const base = 8080;');
    assert.equal(env.eval('upper(region) + str(base + 1)'), 'EU8081');
    assert.equal(env.eval('ports[1]'), 443);
    assert.equal(env.eval('cfg.on'), true);
    assert.throws(() => env.define('const base = 1;', 'again'), { code: 'rex.name.duplicate' });

    let err;
    try {
      env.eval('base + "x"');
    } catch (e) {
      err = e;
    }
    assert.ok(err instanceof RataError);
    assert.deepEqual([err.code, err.source, err.line, err.column], ['rex.type.operand', 'expr', 1, 1]);
    assert.match(err.detail, /cannot add int and string/);
    assert.match(err.detail, /hint:/);
    try {
      env.eval('1 +\n  (2 *', 'calc.rex');
    } catch (e) {
      err = e;
    }
    assert.ok(err.code.startsWith('rex.syntax.'));
    assert.deepEqual([err.source, err.line], ['calc.rex', 2]);
    assert.throws(() => env.eval('fn(x) { x }'), { code: 'rex.value.json' });
    await assert.rejects(env.evalAsync('nope'), { code: 'rex.name.unknown' });
  });

  test('render, limits, system functions, and files', async () => {
    const env = new rex.Env();
    env.set('region', 'eu');
    env.define('const base = 8080;');
    const out = env.render('[[service]]\nname = "WEB_{{ upper(region) }}"\nport = {{ base + 1 }}\n', 'service.toml');
    assert.equal(out, '[[service]]\nname = "WEB_EU"\nport = 8081\n');
    assert.equal(await env.renderAsync('a = {{ base }}\n'), 'a = 8080\n');
    assert.throws(() => env.render('a = 1\nb = {{ nope }}\n'), (e) => e.code === 'rex.name.unknown' && e.source === 'template' && e.line === 2);

    env.setLimit('steps', 50);
    assert.equal(env.limits.steps, 50);
    assert.throws(() => env.eval('reduce(range(0, 1000), 0, fn(a, x) { a + x })'), { code: 'rex.limit.steps' });
    env.setLimit('steps', 10_000_000);
    assert.throws(() => env.setLimit('nope', 1), { code: 'invalid_argument' });
    assert.throws(() => env.setLimit('depth', 2 ** 40), { code: 'invalid_argument' });
    assert.throws(() => env.setLimit('depth', -1), { code: 'invalid_argument' });
    assert.equal(new rex.Env({ limits: { depth: 10 } }).limits.depth, 10);
    assert.deepEqual(Object.keys(env.limits), [...rex.LIMIT_NAMES]);

    assert.equal(typeof env.eval('os()'), 'string');
    env.systemFunctions = false;
    assert.equal(env.systemFunctions, false);
    assert.throws(() => env.eval('os()'), { code: 'rex.name.unknown' });
    assert.throws(() => env.eval('glob("*")'), { code: 'rex.io.disabled' });
    const sc = new Scratch('rex');
    try {
      writeFileSync(join(sc.root, 'a.toml'), '');
      env.fileRoot = sc.root;
      assert.equal(env.fileRoot, sc.root);
      assert.deepEqual(env.eval('glob("*.toml")'), ['a.toml']);
      assert.throws(() => (env.fileRoot = 'rel'), { code: 'invalid_argument' });
      env.fileRoot = null;
      assert.throws(() => env.eval('glob("*")'));
      assert.deepEqual(new rex.Env({ fileRoot: sc.root }).eval('glob("*.toml")'), ['a.toml']);
    } finally {
      sc.close();
    }
  });
});

describe('datetime', () => {
  test('round trips', () => {
    const now = datetime.now();
    assert.equal(now.length, datetime.LENGTH);
    for (const ns of [0n, 1_798_000_000_123_456_789n, -86_401n * 10n ** 9n + 5n]) {
      const text = datetime.formatNs(ns);
      const t = datetime.parse(text);
      assert.equal(t.unixNs, ns, text);
      assert.ok(t.offset % 60 === 0, String(t.offset));
      assert.equal(String(t), text);
      assert.equal(t.nanosecond, Number(((ns % 10n ** 9n) + 10n ** 9n) % 10n ** 9n));
    }
    // A Date, milliseconds, and nanoseconds.
    const when = new Date(Date.UTC(2026, 10, 26, 18, 30, 0, 123));
    const text = datetime.format(when);
    assert.ok(text.includes('.123000000 '), text);
    assert.ok(text.endsWith('s') || text.endsWith(' '), text);
    assert.equal(datetime.parse(text).date.getTime(), when.getTime());
    assert.equal(datetime.format(when.getTime()), text);
    assert.equal(datetime.format(BigInt(when.getTime()) * 1_000_000n), text);
    assert.equal(datetime.format(when.getTime() + 0.5), datetime.formatNs(BigInt(when.getTime()) * 1_000_000n + 500_000n));
    assert.throws(() => datetime.format('now'), TypeError);
    assert.throws(() => datetime.format(new Date(NaN)), { code: 'invalid_datetime' });

    const t = datetime.parse('2026-11-26 14:30:00.000000005 -0400s');
    assert.deepEqual([t.date.getTime(), t.offset, t.dst, t.nanosecond], [Date.UTC(2026, 10, 26, 18, 30), -4 * 3600, true, 5]);
    assert.throws(() => datetime.parse('yesterday'), (e) => e instanceof RataError && e.code === 'invalid_datetime');
  });
});

// The lock is held by Python's fcntl.flock, the lock rata takes on Unix.
const python = spawnSync('python3', ['--version']).status === 0;

describe('locking', { skip: skip || (process.platform === 'win32' && 'Unix only') || (!python && 'needs python3') }, () => {
  test('starting waits for the lock, without blocking the event loop', async () => {
    // Hold rata's lock (flock) from another process for a while.
    const sc = new Scratch('lock');
    try {
      sc.write('service.toml', `[[service]]\nname = "WEB"\nstart = ${sc.svc('WEB')}\n`);
      sc.started = ['WEB'];
      const run = join(sc.root, 'work', 'run');
      mkdirSync(run, { recursive: true });
      closeSync(openSync(join(run, 'rata.lock'), 'a'));
      const { spawn } = await import('node:child_process');
      const holder = spawn('python3', ['-c', `import fcntl,time,sys\nf=open(sys.argv[1],'a')\nfcntl.flock(f,fcntl.LOCK_EX)\nprint('held',flush=True)\ntime.sleep(0.8)`, join(run, 'rata.lock')], { stdio: ['ignore', 'pipe', 'inherit'] });
      await new Promise((resolve, reject) => {
        holder.stdout.once('data', resolve);
        holder.once('error', reject);
      });
      const inst = Install.open(sc.root);
      const t = performance.now();
      const r = await inst.start();
      assert.ok(performance.now() - t >= 500, 'it did not wait for the lock');
      assert.equal(r.entries[0].outcome, 'started');
      assert.equal((await inst.stop()).entries[0].outcome, 'stopped');
    } finally {
      sc.close();
    }
  });
});
