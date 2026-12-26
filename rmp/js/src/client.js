// The RMP client for Node.

import { randomBytes } from 'node:crypto';
import net from 'node:net';
import tls from 'node:tls';
import { CLIENT_DEFAULTS, clientCa, clientOptionsForService, currentUser, envPartition } from './config.js';
import { IdGen, RmpError, STATUS_TOPIC, defaultPrefix, parseServerMessage, replyStatus, requestMessage, responseMessage } from './messages.js';
import { CLOSE, OP, MAX_HEAD, FrameError, checkResponse, closeCode, closePayload, decode, encode, headEnd, proof, request } from './wire.js';

const UNTRUSTED = new Set([
  'UNABLE_TO_VERIFY_LEAF_SIGNATURE', 'SELF_SIGNED_CERT_IN_CHAIN', 'DEPTH_ZERO_SELF_SIGNED_CERT',
  'UNABLE_TO_GET_ISSUER_CERT_LOCALLY', 'UNABLE_TO_GET_ISSUER_CERT', 'CERT_SIGNATURE_FAILURE', 'CERT_UNTRUSTED',
]);

function connectError(e, opts) {
  if (e instanceof RmpError) return e;
  if (e.code === 'ERR_TLS_CERT_ALTNAME_INVALID') return new RmpError('cert_name', `the server's certificate doesn't name this host: ${e.message}`);
  if (UNTRUSTED.has(e.code)) return new RmpError('untrusted_cert', `the server's certificate isn't trusted: ${e.message}`);
  if (/SSL|TLS|EPROTO|wrong version/i.test(`${e.code} ${e.message}`)) return new RmpError('tls_mismatch', `TLS failed (${e.message}); the server may not use TLS`);
  if (e.code === 'ECONNRESET' && opts.tls !== 'plain') return new RmpError('tls_mismatch', 'the server closed the connection during TLS; it may not use TLS');
  return new RmpError('connect_failed', `${opts.host}:${opts.port}: ${reason(e)}`);
}

/** Why a connection failed. Node tries every address of a name like
 * `localhost`, and when all fail it throws an AggregateError whose own
 * message is empty: give the reasons of the attempts instead. */
function reason(e) {
  if (e instanceof AggregateError && e.errors?.length) {
    const why = [...new Set(e.errors.map((x) => x.message || x.code || String(x)))];
    return why.join('; ');
  }
  return e.message || e.code || String(e);
}

/** A connection to an RMP service. Requests run concurrently: each
 * `request` resolves when its own reply arrives. */
export class Client {
  /** Connect, upgrade, and answer the challenge if the service sends one. */
  static async connect(options) {
    const opts = { ...CLIENT_DEFAULTS, ...options };
    const c = new Client(opts);
    try {
      await c.#open();
    } catch (e) {
      c.#sock?.destroy();
      throw connectError(e, opts);
    }
    return c;
  }

  /** Connect to a service by name, with its settings from $RATA's rmp.json. */
  static async connectService(name, { rata } = {}) {
    return Client.connect(clientOptionsForService(name, rata));
  }

  #opts;
  #sock = null;
  #buf = Buffer.alloc(0);
  #ids;
  #byId = new Map(); // id -> {resolve, reject, timer}
  #arrived = []; // replies nobody waits for by id
  #waiters = []; // recv() calls waiting
  #onChallenge = null;
  #dead = null;
  challenged = false;

  constructor(opts) {
    this.#opts = opts;
    this.#ids = new IdGen({ prefix: defaultPrefix(currentUser()), partition: opts.partition || envPartition() });
  }

  async #open() {
    const o = this.#opts;
    const ca = clientCa(o);
    this.#sock = await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new RmpError('timeout', 'timed out connecting')), o.connectTimeout);
      const s = ca
        ? tls.connect({ host: o.host, port: o.port, ca, servername: net.isIP(o.host) ? undefined : o.host, minVersion: 'TLSv1.2' })
        : net.connect({ host: o.host, port: o.port });
      s.once(ca ? 'secureConnect' : 'connect', () => {
        clearTimeout(timer);
        resolve(s);
      });
      s.once('error', (e) => {
        clearTimeout(timer);
        reject(e);
      });
    });
    this.#sock.setNoDelay(o.nodelay !== false);
    const key = randomBytes(16).toString('base64');
    this.#sock.write(request(`${o.host}:${o.port}`, key));
    const head = await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new RmpError('timeout', 'timed out connecting')), o.connectTimeout);
      const onData = (d) => {
        this.#buf = Buffer.concat([this.#buf, d]);
        const end = headEnd(this.#buf);
        if (end >= 0 || this.#buf.length > MAX_HEAD) {
          done();
          resolve(end);
        }
      };
      const onEnd = () => {
        done();
        reject(new RmpError('tls_mismatch', `the server closed the connection while connecting; ${o.tls === 'plain' ? 'it may require TLS' : 'it may not use TLS'}`));
      };
      const onError = (e) => {
        done();
        reject(e);
      };
      const done = () => {
        clearTimeout(timer);
        this.#sock.off('data', onData).off('end', onEnd).off('error', onError);
      };
      this.#sock.on('data', onData).once('end', onEnd).once('error', onError);
    });
    if (head < 0) throw new RmpError('connect_failed', "the server's upgrade response is too long");
    const why = checkResponse(this.#buf.subarray(0, head), this.#buf.subarray(head), key);
    if (why) throw new RmpError('connect_failed', `the server refused the upgrade: ${why}`);
    this.#buf = this.#buf.subarray(head);
    this.#sock.on('data', (d) => this.#data(d));
    this.#sock.on('close', () => this.#fail(new RmpError('closed', 'the server closed the connection')));
    this.#sock.on('error', (e) => this.#fail(new RmpError('connect_failed', reason(e))));
    if (!o.secret) this.#data(Buffer.alloc(0));
    if (o.secret) {
      // A service that accepts secrets sends its challenge with the upgrade
      // response; wait briefly for it.
      await new Promise((resolve) => {
        const timer = setTimeout(() => {
          this.#onChallenge = null;
          resolve();
        }, Math.min(1000, o.connectTimeout));
        this.#onChallenge = () => {
          clearTimeout(timer);
          resolve();
        };
        this.#data(Buffer.alloc(0));
      });
      if (this.#dead) throw this.#dead;
    }
  }

  #data(d) {
    if (d.length) this.#buf = Buffer.concat([this.#buf, d]);
    for (;;) {
      let f;
      try {
        f = decode(this.#buf, false, this.#opts.maxMessage);
      } catch (e) {
        return this.#fail(new RmpError(e instanceof FrameError && e.closeCode === CLOSE.TOO_BIG ? 'too_large' : 'invalid_message', e.message));
      }
      if (!f) return;
      this.#buf = this.#buf.subarray(f.length);
      if (f.op === OP.PING) this.#sock.write(encode(OP.PONG, f.payload, true));
      else if (f.op === OP.CLOSE) {
        const code = closeCode(f.payload);
        return this.#fail(new RmpError('closed', `the server closed the connection (${code}) ${f.payload.subarray(2).toString()}`.trim()));
      } else if (f.op === OP.TEXT) {
        let kind;
        let value;
        try {
          [kind, value] = parseServerMessage(f.payload.toString('utf8'));
        } catch (e) {
          return this.#fail(e);
        }
        if (kind === 'challenge') this.#answer(value);
        else this.#deliver(value);
      }
    }
  }

  #answer(n) {
    this.challenged = true;
    if (this.#opts.secret) this.#sock.write(encode(OP.TEXT, responseMessage(proof(this.#opts.secret, n)), true));
    if (this.#onChallenge) {
      const f = this.#onChallenge;
      this.#onChallenge = null;
      f();
    }
  }

  #deliver(reply) {
    const w = reply.id != null && this.#byId.get(reply.id);
    if (w) {
      this.#byId.delete(reply.id);
      clearTimeout(w.timer);
      return w.resolve(reply);
    }
    const r = this.#waiters.shift();
    if (r) {
      clearTimeout(r.timer);
      r.resolve(reply);
    } else this.#arrived.push(reply);
  }

  #fail(err) {
    if (this.#dead) return;
    this.#dead = err;
    for (const w of [...this.#byId.values(), ...this.#waiters]) {
      clearTimeout(w.timer);
      w.reject(err);
    }
    this.#byId.clear();
    this.#waiters = [];
    if (this.#onChallenge) this.#onChallenge();
    this.#sock?.destroy();
  }

  #wait(map, key) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        if (map) map.delete(key);
        else this.#waiters = this.#waiters.filter((w) => w.timer !== timer);
        reject(new RmpError('timeout', 'timed out waiting for a reply'));
      }, this.#opts.requestTimeout);
      const w = { resolve, reject, timer };
      if (map) map.set(key, w);
      else this.#waiters.push(w);
    });
  }

  #contentJson(content) {
    if (content === undefined) return undefined;
    try {
      const s = JSON.stringify(content);
      if (s === undefined) throw new Error('not representable');
      return s;
    } catch (e) {
      throw new RmpError('invalid_content', `the content isn't JSON: ${e.message}`);
    }
  }

  /** Send a request without waiting for its reply (see `recv`). */
  send(topic, { id, content, ignore = [] } = {}) {
    if (this.#dead) throw this.#dead;
    this.#sock.write(encode(OP.TEXT, requestMessage(topic, id, ignore, this.#contentJson(content)), true));
  }

  /** The next reply not claimed by a `request`, in the order replies arrive. */
  recv() {
    if (this.#arrived.length) return Promise.resolve(this.#arrived.shift());
    if (this.#dead) return Promise.reject(this.#dead);
    return this.#wait(null);
  }

  /** Send a request with a generated id; resolves with its reply. */
  request(topic, content, { ignore = [] } = {}) {
    if (this.#dead) return Promise.reject(this.#dead);
    const id = this.#ids.next(topic);
    let msg;
    try {
      msg = requestMessage(topic, id, ignore, this.#contentJson(content));
    } catch (e) {
      return Promise.reject(e);
    }
    const p = this.#wait(this.#byId, id);
    this.#sock.write(encode(OP.TEXT, msg, true));
    return p;
  }

  /** Ask for the service's status (the `status` topic convention).
   * Rejects with RmpError unknown_topic if it offers none, invalid_status
   * if its answer has no valid level. */
  async status() {
    return replyStatus(await this.request(STATUS_TOPIC));
  }

  /** Close the connection. */
  close() {
    if (!this.#dead && this.#sock) {
      this.#sock.end(encode(OP.CLOSE, closePayload(CLOSE.NORMAL), true));
      this.#dead = new RmpError('closed', 'the connection is closed');
    }
  }
}
