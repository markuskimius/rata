// Tests for rata-rmp. Some use the rata and rmp binaries: set RATA_BIN and
// RMP_BIN, or build them (cargo build) so target/debug has them.

import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, describe, test } from 'node:test';
import { Client, RmpError, Server, ServerReply, ServiceStatus, newSecret, proof, readSecret, readSecrets, splitId } from '../src/index.js';
import { IdGen, defaultPrefix, parseSecrets, requestMessage, replyOk } from '../src/messages.js';
import { OP, acceptKey, decode, encode } from '../src/wire.js';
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

/** The conformance topics (rmp/conformance/README.md) in JavaScript. */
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

describe('wire', () => {
  test('the spec test vector', () => {
    assert.equal(proof(SECRET, 'ZGVmZ2hpamtsbW5vcHFycw'), 'yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y');
    assert.match(newSecret(), /^rmp1_[A-Za-z0-9_-]{43}$/);
    assert.deepEqual(parseSecrets('x', `# c\n${SECRET}\n`), [SECRET]);
  });
  test('accept key', () => assert.equal(acceptKey('dGhlIHNhbXBsZSBub25jZQ=='), 's3pPLMBiTxaQ9kYGzzhZRbK+xOo='));
  test('frames', () => {
    for (const n of [0, 5, 125, 126, 1000, 65535, 65536, 70000]) {
      const payload = Buffer.from(Array.from({ length: n }, (_, i) => i % 251));
      for (const mask of [false, true]) {
        const buf = Buffer.concat([encode(OP.TEXT, payload, mask), Buffer.from('next')]);
        const f = decode(buf, mask, 1 << 20);
        assert.equal(f.op, OP.TEXT);
        assert.deepEqual(f.payload, payload);
        assert.equal(buf.subarray(f.length).toString(), 'next');
      }
    }
    assert.throws(() => decode(Buffer.from([0x01, 0x80, 0, 0, 0, 0]), true, 100));
  });
  test('ids', () => {
    const p = defaultPrefix('CORP\\mark');
    assert.equal(p('status'), 'MAST');
    assert.equal(defaultPrefix('q')('x'), 'QXXX');
    const g = new IdGen({ prefix: p, partition: 'B' });
    const a = g.next('status');
    assert.notEqual(a, g.next('status'));
    assert.deepEqual([splitId(a).prefix, splitId(a).partition], ['MAST', 'B']);
  });
  test('messages', () => {
    assert.equal(requestMessage('status', '1', [], '{"host":false}'), '{"type":"request","topic":"status","id":"1","content":{"host":false}}');
    assert.equal(replyOk('ping', null), '{"type":"reply","topic":"ping","status":"ok"}');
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
    } finally {
      c.close();
    }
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
    // localhost: Node tries every address and throws an AggregateError with
    // an empty message; the error must still say why.
    await assert.rejects(
      Client.connect({ host: 'localhost', port: 1 }),
      (e) => e.code === 'connect_failed' && /localhost:1: \S/.test(e.message) && /ECONNREFUSED|EADDRNOTAVAIL|ENETUNREACH/.test(e.message),
    );
    await assert.rejects(Client.connect({ host: '127.0.0.1', port, tls: 'default' }), (e) => e instanceof RmpError && e.code === 'tls_mismatch');
  });
});

describe('server', () => {
  test('info names the program', async () => {
    const named = await new Server({ service: 'JSINFO', server: 'jsinfo 2.1', listen: ['127.0.0.1:0'] }).start();
    const plain = await new Server({ service: 'JSPLAIN', listen: ['127.0.0.1:0'] }).start();
    try {
      const { version } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));
      for (const [s, service, program] of [[named, 'JSINFO', 'jsinfo 2.1'], [plain, 'JSPLAIN', `rata-rmp ${version} (node)`]]) {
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
      writeFileSync(cfg, readFileSync(cfg, 'utf8').replace('port          = 7767', `port          = ${port}`));
      const r = spawnSync(binary('rata'), ['install'], { env: { ...process.env, RATA: root }, encoding: 'utf8' });
      assert.equal(r.status, 0, r.stdout + r.stderr);
      return root;
    };
    const root = init('a');
    const other = init('b');
    const server = new Server(Server.optionsForService('rata_monitor', { rata: root }));
    server.topic('echo', (req) => req.content);
    await server.start();
    try {
      const c = await Client.connectService('RATA_MONITOR', { rata: root });
      assert.equal((await c.request('echo', 'hi')).content, 'hi');
      c.close();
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
    const browser = await import('../src/browser.js');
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
