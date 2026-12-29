// Tests for RMP in rata-dev for Node. Some use the rata and rmp binaries:
// set RATA_BIN and RMP_BIN, or build them (cargo build) so target/debug has
// them. The native addon must be built first (npm run build:debug).

import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, describe, test } from 'node:test';
import {
  Client, IdGen, RataError, RmpError, Server, ServerReply, ServiceStatus, clientOptionsForService, newSecret, proof, readSecret,
  readSecrets, splitId,
} from '../lib/index.js';
import { requestMessage } from '../lib/messages.js';
import { defaultPrefix } from '../lib/rmp.js';
import { binary, freePorts, removeTree } from './helpers.js';

const SECRET = 'rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8';

/** Start rmp conformance-server on port and port+1; resolves with the
 * process once it says it is serving. (Probing the port isn't enough on
 * Windows, where a port-probing listener that is closing can still accept.) */
function conformanceProcess(port) {
  return new Promise((resolve, reject) => {
    const p = spawn(binary('rmp'), ['conformance-server', '--port', String(port)], { stdio: ['ignore', 'pipe', 'pipe'] });
    let out = '';
    const timer = setTimeout(() => {
      p.kill();
      reject(new Error(`the conformance server didn't start: ${out}`));
    }, 10000);
    const seen = (d) => {
      out += d;
      if (out.includes('conformance server: open on')) {
        clearTimeout(timer);
        resolve(p);
      }
    };
    p.stdout.on('data', seen);
    p.stderr.on('data', seen);
    p.once('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`the conformance server exited ${code}: ${out}`));
    });
  });
}

/** The conformance topics (dev/conformance/README.md) in JavaScript. */
function conformanceServer(port, secret) {
  const s = new Server({
    service: secret ? 'JS_SECRET' : 'JS',
    listen: [`127.0.0.1:${port}`],
    secrets: secret ? [['conformance.secret', SECRET]] : [],
    maxMessage: 65536,
    maxInflight: 4,
    handshakeTimeout: 2000,
  });
  s.topic('echo', (req) => (req.contentJson === undefined ? undefined : ServerReply.raw(req.contentJson)));
  s.topic('warn', (req) => {
    const checks = req.checks();
    if (req.content === 'error') checks.error('e1', 'error one');
    checks.warn('w1', 'warning one');
    return checks.finish() ?? 'done';
  });
  s.topic('slow', (req) => {
    const ms = req.content ?? 0;
    return new Promise((r) => setTimeout(() => r(ms), Math.min(ms, 10000)));
  });
  s.topic('fail', () => {
    throw new Error('the fail topic always fails');
  });
  return s.start();
}

describe('secrets and ids', () => {
  test('the spec test vector', () => {
    assert.equal(proof(SECRET, 'ZGVmZ2hpamtsbW5vcHFycw'), 'yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y');
    assert.match(newSecret(), /^rmp1_[A-Za-z0-9_-]{43}$/);
  });
  test('ids', () => {
    const p = defaultPrefix('CORP\\mark');
    assert.equal(p('status'), 'MAST');
    assert.equal(defaultPrefix('q')('x'), 'QXXX');
    const g = new IdGen({ prefix: p, partition: 'B' });
    const a = g.next('status');
    const b = new IdGen({ prefix: () => 'ZZ99' }).next('x');
    // One counter for the process: a later id has a larger counter.
    assert.ok(Number(splitId(b).counter) > Number(splitId(a).counter));
    assert.deepEqual([splitId(a).prefix, splitId(a).partition], ['MAST', 'B']);
    assert.throws(() => new IdGen({ partition: 'b' }), { code: 'invalid_argument' });
    assert.throws(() => new IdGen({ prefix: () => 'toolong' }).next('x'), (e) => e instanceof RmpError && e.code === 'invalid_argument');
  });
  test('browser messages', () => {
    assert.equal(requestMessage('status', '1', [], '{"host":false}'), '{"type":"request","topic":"status","id":"1","content":{"host":false}}');
  });
});

describe('conformance', { skip: !binary('rmp') && 'needs the rmp binary' }, () => {
  test('the JavaScript server passes', async () => {
    const [open, secret] = await freePorts(2);
    const a = await conformanceServer(open, false);
    const b = await conformanceServer(secret, true);
    try {
      const out = await new Promise((resolve) => {
        const p = spawn(binary('rmp'), ['conformance', `127.0.0.1:${open}`, '--secret-addr', `127.0.0.1:${secret}`]);
        let text = '';
        p.stdout.on('data', (d) => (text += d));
        p.stderr.on('data', (d) => (text += d));
        p.on('close', (code) => resolve({ code, text }));
      });
      assert.equal(out.code, 0, out.text);
      assert.match(out.text, / passed, 0 failed, 0 skipped/);
    } finally {
      await a.stop();
      await b.stop();
    }
  });
});

describe('client', { skip: !binary('rmp') && 'needs the rmp binary' }, () => {
  let proc;
  let port;
  let secretPort;
  before(async () => {
    [port, secretPort] = await freePorts(2);
    proc = await conformanceProcess(port);
  });
  after(() => proc.kill());

  test('requests', async () => {
    const c = await Client.connect({ host: '127.0.0.1', port, partition: 'P' });
    try {
      let r = await c.request('echo', { a: [1, 'two'] });
      assert.deepEqual([r.status, r.topic, r.content], ['ok', 'echo', { a: [1, 'two'] }]);
      assert.ok(r.id.endsWith('P'));
      r = await c.request('warn');
      assert.deepEqual([r.status, r.contentJson, r.error[0].code], ['warn', undefined, 'w1']);
      assert.equal((await c.request('warn', undefined, { ignore: ['w1'] })).content, 'done');
      r = await c.request('warn', 'error', { ignore: ['w1', 'e1'] });
      assert.deepEqual(r.error.map((i) => i.level), ['error']);
      assert.equal((await c.request('nope')).error[0].code, 'unknown_topic');
      assert.equal((await c.request('fail')).error[0].code, 'handler_failed');
      assert.equal((await c.request('info')).content.max_inflight, 4);
      // Concurrent requests resolve as their replies arrive.
      const order = [];
      await Promise.all([
        c.request('slow', 300).then(() => order.push('slow')),
        c.request('echo', 1).then(() => order.push('echo')),
      ]);
      assert.deepEqual(order, ['echo', 'slow']);
      c.send('slow', { id: 'a', content: 200 });
      c.send('echo', { id: 'b', content: 1 });
      assert.deepEqual([(await c.recv()).id, (await c.recv()).id], ['b', 'a']);
      await assert.rejects(c.request('echo', 1n), { code: 'invalid_content' });
      assert.throws(() => c.send('echo', { content: () => 1 }), { code: 'invalid_content' });
      // Many requests at once on one connection.
      const many = await Promise.all(Array.from({ length: 200 }, (_, i) => c.request('echo', i)));
      assert.deepEqual(many.map((r) => r.content), Array.from({ length: 200 }, (_, i) => i));
    } finally {
      c.close();
    }
  });

  test('close and timeouts', async () => {
    const c = await Client.connect({ host: '127.0.0.1', port, requestTimeout: 300 });
    // A request still waiting when the client closes rejects with closed.
    const waiting = c.request('slow', 2000);
    c.close();
    await assert.rejects(waiting, { code: 'closed' });
    await assert.rejects(c.request('ping'), { code: 'closed' });
    assert.throws(() => c.send('ping'), { code: 'closed' });
    const d = await Client.connect({ host: '127.0.0.1', port, requestTimeout: 300 });
    await assert.rejects(d.request('slow', 2000), (e) => e.code === 'timeout' && e instanceof RmpError && e instanceof RataError);
    await assert.rejects(d.recv(), { code: 'timeout' });
    // The connection is still good.
    assert.equal((await d.request('ping')).status, 'ok');
    d.close();
  });

  test('secrets', async () => {
    const c = await Client.connect({ host: '127.0.0.1', port: secretPort, secret: SECRET });
    assert.ok(c.challenged);
    assert.equal((await c.request('ping')).status, 'ok');
    c.close();
    const wrong = await Client.connect({ host: '127.0.0.1', port: secretPort, secret: newSecret() });
    await assert.rejects(wrong.request('ping'), { code: 'auth_invalid' });
    const none = await Client.connect({ host: '127.0.0.1', port: secretPort });
    await assert.rejects(none.request('ping'), { code: 'auth_required' });
  });

  test('status', async () => {
    const c = await Client.connect({ host: '127.0.0.1', port });
    const st = await c.status();
    assert.ok(st instanceof ServiceStatus);
    assert.deepEqual([st.level, st.summary, st.fields], ['warn', 'conformance server status', { answer: 42 }]);
    c.close();
    const s = await Client.connect({ host: '127.0.0.1', port: secretPort, secret: SECRET });
    await assert.rejects(s.status(), { code: 'unknown_topic' });
    s.close();
  });

  test('errors', async () => {
    await assert.rejects(Client.connect({ host: '127.0.0.1', port: 1 }), { code: 'connect_failed' });
    await assert.rejects(Client.connect({ host: 'localhost', port: 1 }), (e) => e.code === 'connect_failed' && /\S/.test(e.detail));
    await assert.rejects(Client.connect({ host: '127.0.0.1', port, tls: 'default' }), (e) => e instanceof RmpError && e.code === 'tls_mismatch');
    await assert.rejects(Client.connect({ host: '127.0.0.1', port, secret: 'hunter2' }), { code: 'invalid_argument' });
    await assert.rejects(Client.connect({ host: '127.0.0.1', port, tls: 42 }), { code: 'invalid_argument' });
    await assert.rejects(Client.connect({ host: '127.0.0.1', port, tls: '/no/such/ca.crt' }), { code: 'invalid_argument' });
  });
});

describe('server', () => {
  test('info names the program', async () => {
    const named = await new Server({ service: 'JSINFO', server: 'jsinfo 2.1', listen: ['127.0.0.1:0'] }).start();
    const plain = await new Server({ service: 'JSPLAIN', listen: ['127.0.0.1:0'] }).start();
    try {
      const { version } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));
      for (const [s, service, program] of [[named, 'JSINFO', 'jsinfo 2.1'], [plain, 'JSPLAIN', `rata-dev ${version} (node)`]]) {
        const c = await Client.connect({ host: '127.0.0.1', port: s.port() });
        const info = (await c.request('info')).content;
        c.close();
        assert.deepEqual([info.service, info.server], [service, program]);
      }
    } finally {
      await Promise.all([named.stop(), plain.stop()]);
    }
  });

  test('issue detail', async () => {
    const s = new Server({ listen: ['127.0.0.1:0'] });
    s.topic('one', () => ServerReply.error('bad_symbol', 'no such symbol', { symbol: 'XYZ', near: ['XY'] }));
    s.topic('none', () => ServerReply.error('plain', 'no detail'));
    s.topic('checks', (req) => req.checks().warn('w', 'a warning', 7).error('e', 'an error', { at: 'price' }).finish());
    await s.start();
    const c = await Client.connect({ host: '127.0.0.1', port: s.port() });
    try {
      let r = await c.request('one');
      assert.deepEqual(r.error, [{ level: 'error', code: 'bad_symbol', message: 'no such symbol', detail: { symbol: 'XYZ', near: ['XY'] } }]);
      r = await c.request('none');
      assert.equal(r.error[0].detail, undefined);
      r = await c.request('checks');
      assert.equal(r.status, 'error');
      assert.deepEqual(r.error.map((i) => [i.code, i.detail]), [['e', { at: 'price' }], ['w', 7]]);
    } finally {
      c.close();
      await s.stop();
    }
  });
});

describe('in a cluster', () => {
  test('outside one: no node, and primary-only topics answer', async () => {
    const s = new Server({ listen: ['127.0.0.1:0'] });
    s.topic('set', (req) => req.content).primaryOnly('set');
    assert.throws(() => s.primaryOnly('nope'), { code: 'invalid_argument', message: /no topic 'nope'/ });
    await s.start();
    assert.throws(() => s.primaryOnly('set'), { code: 'invalid_argument' });
    const c = await Client.connect({ host: '127.0.0.1', port: s.port(), want: 'primary' });
    try {
      assert.deepEqual([c.node, c.follows], [null, false]);
      assert.equal((await c.request('set', 1)).content, 1); // a server that follows no node serves every topic
    } finally {
      c.close();
      await s.stop();
    }
    await assert.rejects(Client.connect({ host: '127.0.0.1', port: 1, want: 'boss' }), { code: 'invalid_argument', message: /want must be/ });
    await assert.rejects(Client.connect({ host: '127.0.0.1', port: 1, alternates: [{ host: 'x' }] }), { code: 'invalid_argument' });
  });

  test('a client that follows: requests wait for a primary, then fail', async () => {
    const s = new Server({ listen: ['127.0.0.1:0'] });
    s.topic('echo', (req) => req.content);
    await s.start();
    const c = await Client.connect({
      host: '127.0.0.1', port: s.port(), alternates: [{ host: '127.0.0.1', port: 1 }], reconnectTimeout: 300, requestTimeout: 10000,
    });
    try {
      assert.equal(c.follows, true);
      assert.equal((await c.request('echo', 'hi')).content, 'hi');
      await s.stop();
      await new Promise((r) => setTimeout(r, 200));
      // Held while it looks for a primary, then no_primary (not the
      // client's own timeout), and the client stays usable.
      const t = Date.now();
      await assert.rejects(c.request('echo', 'again'), { code: 'no_primary' });
      assert.ok(Date.now() - t < 5000);
      await assert.rejects(c.request('echo', 'more'), { code: 'no_primary' });
    } finally {
      c.close();
    }
    await assert.rejects(c.request('echo'), { code: 'closed' });
  });
});

describe('handlers', () => {
  test('requests count toward maxInflight per connection until answered', async () => {
    let release;
    const gate = new Promise((r) => (release = r));
    const s = new Server({ listen: ['127.0.0.1:0'], maxInflight: 2 });
    s.topic('quick', (req) => req.content);
    s.topic('held', () => gate.then(() => 'released'));
    s.topic('raw', (req) => ServerReply.raw(req.content));
    s.topic('throws', () => {
      throw new Error('it broke');
    });
    s.topic('rejects', async () => {
      throw new Error('it broke later');
    });
    s.topic('unjson', () => () => 1);
    s.topic('peer', (req) => [req.peer, req.secret, req.id, req.ignored('w'), req.topic]);
    assert.throws(() => s.topic('quick', () => 1), { code: 'invalid_argument', message: /already defined/ });
    assert.throws(() => s.topic('ping', () => 1), { code: 'invalid_argument', message: /built-in/ });
    assert.throws(() => s.topic('a.b', () => 1), { code: 'invalid_argument', message: /not a valid topic/ });
    await s.start();
    assert.throws(() => s.topic('late', () => 1), { code: 'invalid_argument' });
    assert.deepEqual(s.addresses, [`127.0.0.1:${s.port()}`]);
    const c = await Client.connect({ host: '127.0.0.1', port: s.port() });
    const other = await Client.connect({ host: '127.0.0.1', port: s.port() });
    try {
      // Far more pipelined requests than maxInflight, even quick ones: the
      // network thread hands two to the event loop, and the rest, sent
      // before the loop answers any, get busy without reaching a handler.
      for (let i = 0; i < 300; i++) c.send('quick', { id: `q${i}`, content: i });
      const got = new Map();
      for (let i = 0; i < 300; i++) {
        const r = await c.recv();
        got.set(r.id, r);
      }
      const answered = [...got.values()].filter((r) => r.status === 'ok').map((r) => r.content);
      const busy = [...got.values()].filter((r) => r.status === 'error');
      assert.ok(answered.length >= 2, `${answered.length} answered`);
      assert.ok(busy.length > 0, 'some are busy');
      assert.equal(answered.length + busy.length, 300);
      assert.ok(busy.every((r) => r.error[0].code === 'busy' && r.error[0].message === '2 requests already waiting'));
      assert.deepEqual(answered.slice(0, 2), [0, 1]); // the first two always go
      // Up to maxInflight at a time, all are answered, in order.
      for (let i = 0; i < 300; i += 2) {
        c.send('quick', { id: `r${i}`, content: i });
        c.send('quick', { id: `r${i + 1}`, content: i + 1 });
        const pair = [await c.recv(), await c.recv()];
        assert.deepEqual(pair.map((r) => r.content), [i, i + 1]);
      }
      // Two held Promises on one connection: a third is busy, and so is a
      // quick one while both are held; another connection has its own
      // count.
      const held = [c.request('held'), c.request('held')];
      let r = await c.request('held');
      assert.deepEqual([r.status, r.error[0].code], ['error', 'busy']);
      r = await c.request('quick', 1);
      assert.deepEqual([r.status, r.error[0].code], ['error', 'busy']);
      assert.equal((await c.request('ping')).status, 'ok'); // built-in topics still go
      const theirs = other.request('held');
      release();
      assert.deepEqual((await Promise.all([...held, theirs])).map((r) => r.content), ['released', 'released', 'released']);
      assert.equal((await c.request('quick', 1)).content, 1); // places freed
      r = await c.request('raw', '{"a": [1]}');
      assert.deepEqual(r.content, { a: [1] });
      r = await c.request('raw', '{nope');
      assert.deepEqual([r.status, r.error[0].code], ['error', 'handler_failed']);
      assert.match(r.error[0].message, /not JSON/);
      for (const [topic, why] of [['throws', /^it broke$/], ['rejects', /^it broke later$/], ['unjson', /isn't JSON/]]) {
        r = await c.request(topic);
        assert.equal(r.error[0].code, 'handler_failed', topic);
        assert.match(r.error[0].message, why, topic);
      }
      r = await c.request('peer', undefined, { ignore: ['w'] });
      const [peer, secret, id, ignored, topic] = r.content;
      assert.match(peer, /^127\.0\.0\.1:\d+$/);
      assert.deepEqual([secret, id, ignored, topic], [null, r.id, true, 'peer']);
    } finally {
      c.close();
      other.close();
      await s.stop();
    }
  });

  test('a stopped server and a closed client let Node exit', () => {
    // A child that serves, connects, closes, and stops, then must exit by
    // itself: nothing native may keep its event loop alive.
    const code = `
      import { Client, Server } from ${JSON.stringify(new URL('../lib/index.js', import.meta.url).href)};
      const s = await new Server({ listen: ['127.0.0.1:0'] }).topic('x', () => 1).start();
      const c = await Client.connect({ host: '127.0.0.1', port: s.port() });
      await c.request('x');
      const d = await Client.connect({ host: '127.0.0.1', port: s.port() });
      c.close();
      await s.stop(); // d ends from the server's side
      await d.request('x').catch((e) => console.log(e.code));
      console.log('done');
    `;
    const r = spawnSync(process.execPath, ['--input-type=module', '-e', code], { encoding: 'utf8', timeout: 20000 });
    assert.equal(r.signal, null, `the child didn't exit: ${r.stdout}${r.stderr}`);
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /^(shutdown|closed)\ndone\n$/);
  });
});

describe('secret files', () => {
  test('readSecret and readSecrets', () => {
    const dir = mkdtempSync(join(tmpdir(), 'rmp-js-secret-'));
    try {
      const other = newSecret();
      const path = join(dir, 'two.secret');
      writeFileSync(path, `# made by rata secret\r\n\n  ${SECRET}  \n${other}\n`);
      assert.equal(readSecret(path), SECRET);
      assert.deepEqual(readSecrets(path), [SECRET, other]);
      writeFileSync(join(dir, 'empty.secret'), '# nothing\n');
      assert.throws(() => readSecret(join(dir, 'empty.secret')), { code: 'invalid_argument', message: /no secret/ });
      writeFileSync(join(dir, 'bad.secret'), `${SECRET}\nhunter2\n`);
      assert.throws(() => readSecrets(join(dir, 'bad.secret')), { code: 'invalid_argument', message: /bad\.secret:2: not an RMP secret/ });
      assert.throws(() => readSecret(join(dir, 'missing.secret')), { code: 'invalid_argument', message: /missing\.secret/ });
      assert.throws(() => readSecret(join(dir, 'missing.secret')), (e) => e instanceof RmpError && e instanceof RataError);
    } finally {
      removeTree(dir);
    }
  });
});

describe('status', () => {
  test('values', () => {
    const st = ServiceStatus.warn('feed\n  behind ', { lag_ms: 4120, level: 'ok', summary: 'x' });
    assert.deepEqual(st.toJSON(), { lag_ms: 4120, level: 'warn', summary: 'feed behind' });
    assert.deepEqual(JSON.parse(JSON.stringify(ServiceStatus.ok())), { level: 'ok', summary: '' });
    assert.equal(ServiceStatus.error('down').level, 'error');
    assert.throws(() => new ServiceStatus('bad'), { code: 'invalid_argument' });
    const p = ServiceStatus.parse({ level: 'ok', summary: 3, n: 1 });
    assert.deepEqual([p.level, p.summary, p.fields], ['ok', '', { n: 1 }]);
    for (const bad of [null, undefined, [1], 'x', { summary: 'x' }, { level: 'fine' }]) {
      assert.throws(() => ServiceStatus.parse(bad), { code: 'invalid_status' });
    }
  });

  test('server', async () => {
    let calls = 0;
    const s = new Server({ service: 'JSSTATUS', listen: ['127.0.0.1:0'] });
    s.status(() => ServiceStatus.error('db down', { tries: ++calls }));
    assert.throws(() => s.status(() => ServiceStatus.ok()), { code: 'invalid_argument' });
    const later = new Server({ service: 'JSLATER', listen: ['127.0.0.1:0'] });
    later.status(async () => {
      await new Promise((r) => setTimeout(r, 20));
      return ServiceStatus.ok('later');
    });
    const bad = new Server({ service: 'JSBAD', listen: ['127.0.0.1:0'] });
    bad.status(() => ({ level: 'ok' }));
    const broken = new Server({ service: 'JSBROKEN', listen: ['127.0.0.1:0'] });
    broken.topic('status', () => ({ summary: 'no level' }));
    await Promise.all([s.start(), later.start(), bad.start(), broken.start()]);
    try {
      const c = await Client.connect({ host: '127.0.0.1', port: s.port() });
      const st = await c.status();
      assert.deepEqual([st.level, st.summary, st.fields], ['error', 'db down', { tries: 1 }]);
      assert.deepEqual((await c.request('status')).content, { tries: 2, level: 'error', summary: 'db down' });
      assert.ok((await c.request('info')).content.topics.includes('status'));
      c.close();
      const l = await Client.connect({ host: '127.0.0.1', port: later.port() });
      assert.equal((await l.status()).summary, 'later');
      l.close();
      const b = await Client.connect({ host: '127.0.0.1', port: bad.port() });
      await assert.rejects(b.status(), { code: 'handler_failed' });
      b.close();
      const k = await Client.connect({ host: '127.0.0.1', port: broken.port() });
      await assert.rejects(k.status(), { code: 'invalid_status' });
      k.close();
      // The Rust client reads the JavaScript server's status.
      if (binary('rmp')) {
        // Asynchronously: this process's server must keep answering.
        const out = await new Promise((resolve) => {
          const p = spawn(binary('rmp'), ['test', `127.0.0.1:${s.port()}`, 'status', '--plain', '--json']);
          let stdout = '';
          let stderr = '';
          p.stdout.on('data', (d) => (stdout += d));
          p.stderr.on('data', (d) => (stderr += d));
          p.on('close', (status) => resolve({ status, stdout, stderr }));
        });
        assert.equal(out.status, 0, out.stderr);
        assert.equal(JSON.parse(out.stdout).level, 'error');
      }
    } finally {
      await Promise.all([s.stop(), later.stop(), bad.stop(), broken.stop()]);
    }
  });
});

describe('install', { skip: !binary('rata') && 'needs the rata binary' }, () => {
  test('TLS and connectService', async () => {
    const [port] = await freePorts(1);
    const tmp = mkdtempSync(join(tmpdir(), 'rmp-js-'));
    const init = (name) => {
      const root = join(tmp, name);
      execFileSync(binary('rata'), ['init', root], { stdio: 'ignore' });
      const cfg = join(root, 'core', 'cfg', 'service.toml');
      writeFileSync(cfg, readFileSync(cfg, 'utf8').replace('port          = "+67"', `port          = ${port}`));
      const r = spawnSync(binary('rata'), ['install'], { env: { ...process.env, RATA: root }, encoding: 'utf8' });
      assert.equal(r.status, 0, r.stdout + r.stderr);
      return root;
    };
    const root = init('a');
    const other = init('b');
    const opts = Server.optionsForService('rata_monitor', { rata: root });
    assert.equal(opts.service, 'RATA_MONITOR');
    assert.match(opts.tls.cert, /BEGIN CERTIFICATE/);
    assert.ok(opts.listen.includes(`127.0.0.1:${port}`), opts.listen);
    const copts = clientOptionsForService('rata_monitor', root);
    assert.deepEqual([copts.host, copts.port, copts.tls, copts.ownCaDir], ['localhost', port, 'default', join(root, 'work', 'public')]);
    // Outside a cluster: no node to want, nowhere else, no reconnecting.
    assert.deepEqual(['want', 'alternates', 'reconnectTimeout'].filter((k) => k in copts), []);
    assert.throws(() => clientOptionsForService('NOPE', root), { code: 'invalid_argument', message: /unknown service "NOPE"/ });
    const server = new Server({ ...opts, server: 'spread 1.0' }); // a copy keeps the install's TLS
    server.topic('echo', (req) => req.content);
    await server.start();
    try {
      const c = await Client.connectService('RATA_MONITOR', { rata: root });
      assert.equal((await c.request('echo', 'hi')).content, 'hi');
      assert.equal((await c.request('info')).content.server, 'spread 1.0');
      c.close();
      // TLS given as PEM text works as well.
      const pem = new Server({ listen: ['127.0.0.1:0'], tls: { cert: Buffer.from(opts.tls.cert), key: opts.tls.key } });
      await pem.start();
      const p = await Client.connect({ host: 'localhost', port: pem.port(), tls: join(root, 'work', 'public', 'ca.crt') });
      assert.equal((await p.request('ping')).status, 'ok');
      p.close();
      await pem.stop();
      await assert.rejects(new Server({ tls: { cert: 'x', key: 'y' } }).start(), { code: 'invalid_argument' });
      const ca = join(root, 'work', 'public', 'ca.crt');
      const d = await Client.connect({ host: 'localhost', port, tls: ca });
      assert.equal((await d.request('ping')).status, 'ok');
      d.close();
      const plain = await Client.connect({ host: '127.0.0.1', port });
      assert.equal((await plain.request('ping')).status, 'ok');
      plain.close();
      await assert.rejects(
        Client.connect({ host: 'localhost', port, tls: join(other, 'work', 'public', 'ca.crt') }),
        { code: 'untrusted_cert' },
      );
    } finally {
      await server.stop();
      removeTree(tmp);
    }
  });
});

describe('browser client', { skip: (!binary('rmp') || typeof WebSocket === 'undefined') && 'needs the rmp binary and WebSocket' }, () => {
  test('requests, secrets, and errors', async () => {
    const browser = await import('../lib/browser.js');
    const [port, secretPort] = await freePorts(2);
    const proc = await conformanceProcess(port);
    try {
      assert.equal(await browser.proof(SECRET, 'ZGVmZ2hpamtsbW5vcHFycw'), 'yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y');
      const c = await browser.Client.connect({ host: '127.0.0.1', port, tls: false, user: 'mark' });
      const r = await c.request('echo', { a: 1 });
      assert.deepEqual([r.status, r.content], ['ok', { a: 1 }]);
      assert.ok(r.id.startsWith('MAEC'));
      const order = [];
      await Promise.all([
        c.request('slow', 200).then(() => order.push('slow')),
        c.request('echo', 1).then(() => order.push('echo')),
      ]);
      assert.deepEqual(order, ['echo', 'slow']);
      assert.equal((await c.request('warn', undefined, { ignore: ['w1'] })).content, 'done');
      const st = await c.status();
      assert.ok(st instanceof browser.ServiceStatus);
      assert.deepEqual([st.level, st.fields], ['warn', { answer: 42 }]);
      c.close();
      const s = await browser.Client.connect({ url: `ws://127.0.0.1:${secretPort}/`, secret: SECRET });
      assert.ok(s.challenged);
      assert.equal((await s.request('ping')).status, 'ok');
      s.close();
      const wrong = await browser.Client.connect({ url: `ws://127.0.0.1:${secretPort}/`, secret: newSecret() });
      await assert.rejects(wrong.request('ping'), { code: 'auth_invalid' });
      await assert.rejects(browser.Client.connect({ host: '127.0.0.1', port: 1, tls: false }), { code: 'connect_failed' });
    } finally {
      proc.kill();
    }
  });
});
