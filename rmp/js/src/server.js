// The RMP server for Node.

import net from 'node:net';
import { Duplex } from 'node:stream';
import tls from 'node:tls';
import { SERVER_DEFAULTS, defaultServerName, serverOptionsForService } from './config.js';
import { RmpError, STATUS_TOPIC, ServiceStatus, abortMessage, challengeMessage, replyIssues, replyOk, validTopic } from './messages.js';
import { CLOSE, OP, MAX_HEAD, FrameError, accept, closeCode, closePayload, decode, encode, headEnd, nonce, verify } from './wire.js';

export const BUILTIN_TOPICS = ['info', 'ping'];

/** Warnings and errors found while checking a request. Check everything
 * first, then call `finish`, and act only if it returns null. */
export class Checks {
  #ignore;
  constructor(ignore) {
    this.#ignore = ignore;
    this.issues = [];
  }
  warn(code, message, detail) {
    this.issues.push({ level: 'warn', code, message, detail });
    return this;
  }
  error(code, message, detail) {
    this.issues.push({ level: 'error', code, message, detail });
    return this;
  }
  /** null if the request may go ahead, else the Reply to return. */
  finish() {
    const left = this.issues.filter((i) => i.level === 'error' || !this.#ignore.includes(i.code));
    return left.length ? ServerReply.issues(left) : null;
  }
}

/** What a handler may return instead of a plain value. */
export class ServerReply {
  constructor(issues, contentJson) {
    this.issues = issues;
    this.contentJson = contentJson;
  }
  /** ok, with content (any JSON value) or none. */
  static ok(content) {
    return new ServerReply([], content === undefined ? undefined : JSON.stringify(content));
  }
  /** ok, with content that is already JSON. */
  static raw(contentJson) {
    return new ServerReply([], contentJson);
  }
  static error(code, message, detail) {
    return new ServerReply([{ level: 'error', code, message, detail }]);
  }
  static issues(list) {
    return new ServerReply(list);
  }
}

class Request {
  constructor(topic, id, contentJson, ignore, secret, peer) {
    Object.assign(this, { topic, id, contentJson, ignore, secret, peer });
  }
  /** The content, parsed (undefined if there is none). */
  get content() {
    return this.contentJson === undefined ? undefined : JSON.parse(this.contentJson);
  }
  ignored(code) {
    return this.ignore.includes(code);
  }
  checks() {
    return new Checks(this.ignore);
  }
}

function parseAddr(a) {
  const i = a.lastIndexOf(':');
  return [a.slice(0, i).replace(/^\[|\]$/g, ''), Number(a.slice(i + 1))];
}

/** A stream over `sock` whose reads start with `first`. */
function replay(sock, first) {
  const d = new Duplex({
    read() {
      sock.resume();
    },
    write(chunk, _enc, cb) {
      sock.write(chunk, cb);
    },
    final(cb) {
      sock.end();
      cb();
    },
    destroy(err, cb) {
      sock.destroy();
      cb(err);
    },
  });
  d.push(first);
  sock.on('data', (chunk) => {
    if (!d.push(chunk)) sock.pause();
  });
  sock.on('end', () => d.push(null));
  sock.on('close', () => d.destroy());
  return d;
}

const loopback = (addr) => /^(127\.|::1$|::ffff:127\.)/.test(addr || '');

/** An RMP server. Handlers may return a value, a ServerReply, or a Promise
 * of either; one still running counts toward max_inflight. A handler that
 * throws gets a handler_failed reply. */
export class Server {
  #opts;
  #topics = new Map();
  #listeners = [];
  #conns = new Set();
  #info = '{}';
  #secure = null;

  constructor(options = {}) {
    this.#opts = { ...SERVER_DEFAULTS, server: defaultServerName(), ...options };
  }

  /** Options for a local service from $RATA's rmp.json. */
  static optionsForService(name, { rata } = {}) {
    return serverOptionsForService(name, rata);
  }

  /** Answer `name` with `handler(request)`. */
  topic(name, handler) {
    if (!validTopic(name)) throw new RmpError('invalid_argument', `'${name}' is not a valid topic name (letters, digits, and _)`);
    if (BUILTIN_TOPICS.includes(name)) throw new RmpError('invalid_argument', `'${name}' is a built-in topic`);
    if (this.#topics.has(name)) throw new RmpError('invalid_argument', `topic '${name}' is already defined`);
    this.#topics.set(name, handler);
    return this;
  }

  /** Answer the `status` topic with what `handler()` returns: a
   * ServiceStatus, or a Promise of one. Anything else, or a throw, gives a
   * handler_failed reply. */
  status(handler) {
    return this.topic(STATUS_TOPIC, async () => {
      const st = await handler();
      if (!(st instanceof ServiceStatus)) throw new RmpError('handler_failed', 'the status handler must return a ServiceStatus');
      return st.toJSON();
    });
  }

  async start() {
    const o = this.#opts;
    if (o.tls) this.#secure = tls.createSecureContext({ cert: o.tls.cert, key: o.tls.key, minVersion: 'TLSv1.2' });
    this.#info = JSON.stringify({
      service: o.service, server: o.server, max_message: o.maxMessage, max_inflight: o.maxInflight,
      topics: [...this.#topics.keys(), ...BUILTIN_TOPICS].sort(),
    });
    for (const a of o.listen) {
      const [host, port] = parseAddr(a);
      const srv = net.createServer({ noDelay: true }, (s) => this.#accept(s));
      await new Promise((resolve, reject) => {
        srv.once('error', reject);
        srv.listen({ host, port, exclusive: true, ipv6Only: host.includes(':') }, resolve);
      }).catch(async (e) => {
        await this.stop();
        throw e;
      });
      this.#listeners.push(srv);
    }
    return this;
  }

  /** The port of listen address `index`. */
  port(index = 0) {
    return this.#listeners[index].address().port;
  }

  /** Stop: clients get an abort (shutdown); connections close. */
  async stop() {
    const what = this.#opts.service ? `${this.#opts.service} is stopping` : 'the service is stopping';
    for (const c of this.#conns) c.abort('shutdown', what, CLOSE.GOING_AWAY);
    await Promise.all(this.#listeners.map((l) => new Promise((r) => l.close(() => r()))));
    this.#listeners = [];
  }

  #accept(sock) {
    const o = this.#opts;
    sock.setNoDelay(true);
    sock.on('error', () => {});
    const timer = setTimeout(() => sock.destroy(), o.handshakeTimeout);
    sock.once('data', (first) => {
      if (first[0] === 0x16) {
        if (!this.#secure) return sock.destroy(); // A TLS client: close so it can tell.
        // TLS would read the socket's handle directly and miss the bytes
        // already read, so it reads through a stream that starts with them.
        const t = new tls.TLSSocket(replay(sock, first), { isServer: true, secureContext: this.#secure });
        t.on('error', () => sock.destroy());
        this.#conn(t, sock.remoteAddress, timer);
      } else if (this.#secure && !loopback(sock.remoteAddress)) {
        sock.destroy(); // Plain is only for clients on this machine.
      } else {
        this.#conn(sock, sock.remoteAddress, timer, first);
      }
    });
  }

  #conn(sock, peer, timer, first) {
    const o = this.#opts;
    const c = {
      sock, peer, open: false, closing: false, pending: null, secret: null, inflight: 0, buf: first || Buffer.alloc(0),
      send: (data) => {
        if (!c.closing) sock.write(data);
      },
      message: (text) => c.send(encode(OP.TEXT, text, false)),
      close: (code, reason = '') => {
        if (c.closing) return;
        sock.end(encode(OP.CLOSE, closePayload(code, reason), false));
        c.closing = true;
        clearTimeout(timer);
        // Keep reading (so unread input doesn't reset the connection before
        // the client reads the close), but not for long.
        setTimeout(() => sock.destroy(), 2000).unref();
      },
      abort: (code, message, closeCodeValue) => {
        c.message(abortMessage(code, message));
        c.close(closeCodeValue, message);
      },
    };
    this.#conns.add(c);
    sock.on('close', () => {
      this.#conns.delete(c);
      clearTimeout(timer);
    });
    sock.on('data', (d) => {
      if (c.closing) return;
      c.buf = Buffer.concat([c.buf, d]);
      this.#process(c, timer);
    });
    if (o.ping > 0) {
      sock.setTimeout(o.ping, () => {
        if (c.open && !c.closing && !c.pending) c.send(encode(OP.PING, Buffer.alloc(0), false));
      });
    }
    if (c.buf.length) this.#process(c, timer);
  }

  #process(c, timer) {
    const o = this.#opts;
    if (!c.open) {
      const end = headEnd(c.buf);
      if (end < 0) {
        if (c.buf.length > MAX_HEAD) c.sock.end('HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n');
        return;
      }
      const [ok, resp] = accept(c.buf.subarray(0, end));
      c.buf = c.buf.subarray(end);
      if (!ok) return c.sock.end(resp);
      c.open = true;
      clearTimeout(timer);
      if (o.secrets.length) {
        c.pending = nonce();
        c.send(Buffer.concat([resp, encode(OP.TEXT, challengeMessage(c.pending), false)]));
        const deadline = setTimeout(() => {
          if (c.pending) c.close(CLOSE.HANDSHAKE_TIMEOUT, 'no response to the challenge');
        }, o.handshakeTimeout);
        c.sock.on('close', () => clearTimeout(deadline));
      } else c.send(resp);
    }
    while (!c.closing) {
      let f;
      try {
        f = decode(c.buf, true, o.maxMessage);
      } catch (e) {
        if (e instanceof FrameError && e.closeCode === CLOSE.TOO_BIG) c.abort('too_large', `message of ${e.size} bytes exceeds ${o.maxMessage}`, CLOSE.TOO_BIG);
        else c.close(e.closeCode || CLOSE.PROTOCOL, e.message);
        return;
      }
      if (!f) return;
      c.buf = c.buf.subarray(f.length);
      if (f.op === OP.TEXT) this.#message(c, f.payload);
      else if (f.op === OP.PING) c.send(encode(OP.PONG, f.payload, false));
      else if (f.op === OP.CLOSE) return c.close(closeCode(f.payload) || CLOSE.NORMAL);
      else if (f.op === OP.BINARY) return c.close(CLOSE.UNSUPPORTED, 'RMP uses text frames only');
    }
  }

  #message(c, payload) {
    let m;
    try {
      m = JSON.parse(payload.toString('utf8'));
    } catch (e) {
      return c.abort('invalid_json', e.message, CLOSE.INVALID_DATA);
    }
    const kind = m && typeof m === 'object' && !Array.isArray(m) ? m.type : undefined;
    if (kind === 'response') {
      if (!c.pending) return;
      const name = typeof m.proof === 'string' ? verify(this.#opts.secrets, c.pending, m.proof) : null;
      if (name === null) return c.abort('auth_invalid', 'no secret matches the response', CLOSE.AUTH_FAILED);
      c.pending = null;
      c.secret = name;
    } else if (kind === 'request') {
      if (c.pending) return c.abort('auth_required', 'this service requires a secret', CLOSE.AUTH_FAILED);
      this.#request(c, m);
    } else {
      c.abort('unknown_type', typeof kind === 'string' ? `unknown message type '${kind}'` : 'a message without a string type', CLOSE.POLICY);
    }
  }

  #request(c, m) {
    const o = this.#opts;
    const { topic, id } = m;
    const ignore = m.ignore ?? [];
    const rid = typeof id === 'string' ? id : null;
    const rtopic = typeof topic === 'string' ? topic : null;
    const bad = (why) => c.message(replyIssues(rtopic, rid, [{ level: 'error', code: 'invalid_message', message: why }]));
    if (topic === undefined) return bad("'topic' is missing");
    if (rtopic === null) return bad("'topic' must be a string");
    if (id !== undefined && rid === null) return bad("'id' must be a string");
    if (!Array.isArray(ignore) || !ignore.every((x) => typeof x === 'string')) return bad("'ignore' must be a list of strings");
    if (topic === 'ping') return c.message(replyOk(topic, rid));
    if (topic === 'info') return c.message(replyOk(topic, rid, this.#info));
    const handler = this.#topics.get(topic);
    if (!handler) return c.message(replyIssues(topic, rid, [{ level: 'error', code: 'unknown_topic', message: `no topic '${topic}'` }]));
    const req = new Request(topic, rid, 'content' in m ? JSON.stringify(m.content) : undefined, ignore, c.secret, c.peer);
    const send = (result) => {
      const r = result instanceof ServerReply ? result : ServerReply.ok(result ?? undefined);
      c.message(r.issues.length ? replyIssues(topic, rid, r.issues) : replyOk(topic, rid, r.contentJson));
    };
    const failed = (e) => send(ServerReply.error('handler_failed', (e && e.message) || `the '${topic}' handler failed`));
    let result;
    try {
      result = handler(req);
    } catch (e) {
      return failed(e);
    }
    if (!(result && typeof result.then === 'function')) return send(result);
    if (c.inflight >= o.maxInflight) {
      result.catch(() => {});
      return c.message(replyIssues(topic, rid, [{ level: 'error', code: 'busy', message: `${o.maxInflight} requests already waiting` }]));
    }
    c.inflight += 1;
    result.then(send, failed).finally(() => {
      c.inflight -= 1;
    });
  }
}
