// The RMP client for browsers (and any runtime with WebSocket and WebCrypto).
// The browser handles TLS: use wss:// for a service with TLS. A browser
// trusts only its own authorities, so the service's CA (ca.crt) must be
// installed in the browser or the operating system.

import {
  DEFAULT_PORT, IdGen, RmpError, STATUS_TOPIC, SUBPROTOCOL, b64url, parseServerMessage, replyStatus, requestMessage,
  responseMessage,
} from './messages.js';

export { DEFAULT_PORT, IdGen, RataError, Reply, RmpError, SUBPROTOCOL, ServiceStatus, splitId } from './messages.js';

async function hmacProof(secret, nonce) {
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey('raw', enc.encode(secret), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  return b64url(new Uint8Array(await crypto.subtle.sign('HMAC', key, enc.encode(nonce))));
}

/** HMAC-SHA256 proof of a secret for a nonce (docs/reference/rmp-protocol.md). */
export const proof = hmacProof;

/** A connection to an RMP service from a browser. */
export class Client {
  /**
   * Connect. Options: `url` (such as wss://host:7767/), or `host`, `port`,
   * and `tls` (default true); `secret`; `connectTimeout` and
   * `requestTimeout` in ms; `partition`; `user` (for generated ids).
   */
  static async connect(options = {}) {
    const o = { port: DEFAULT_PORT, tls: true, connectTimeout: 5000, requestTimeout: 10000, ...options };
    const url = o.url || `${o.tls ? 'wss' : 'ws'}://${o.host.includes(':') ? `[${o.host}]` : o.host}:${o.port}/`;
    const c = new Client(o);
    await c.#open(url);
    return c;
  }

  #opts;
  #ws = null;
  #ids;
  #byId = new Map();
  #arrived = [];
  #waiters = [];
  #onChallenge = null;
  #dead = null;
  #pending = Promise.resolve();
  challenged = false;

  constructor(opts) {
    this.#opts = opts;
    const two = (s) => [...(s || '')].filter((ch) => /[A-Za-z0-9]/.test(ch)).slice(0, 2).join('').toUpperCase().padEnd(2, 'X');
    const user = two(String(opts.user || '').split('\\').pop());
    this.#ids = new IdGen({ prefix: (topic) => user + two(topic), partition: opts.partition || 'A' });
  }

  #open(url) {
    const o = this.#opts;
    return new Promise((resolve, reject) => {
      let ws;
      try {
        ws = new WebSocket(url, [SUBPROTOCOL]);
      } catch (e) {
        reject(new RmpError('connect_failed', `${url}: ${e.message}`));
        return;
      }
      this.#ws = ws;
      const timer = setTimeout(() => {
        ws.close();
        reject(new RmpError('timeout', 'timed out connecting'));
      }, o.connectTimeout);
      ws.onerror = () => {
        clearTimeout(timer);
        // Browsers don't say why (an untrusted certificate looks the same as
        // a refused connection).
        reject(new RmpError('connect_failed', `could not connect to ${url}`));
      };
      ws.onopen = () => {
        clearTimeout(timer);
        ws.onerror = null;
        if (ws.protocol !== SUBPROTOCOL) {
          ws.close();
          reject(new RmpError('connect_failed', "the server didn't confirm subprotocol rmp.1+json"));
          return;
        }
        ws.onmessage = (ev) => this.#message(ev.data);
        ws.onclose = (ev) => this.#fail(new RmpError('closed', `the server closed the connection (${ev.code}) ${ev.reason}`.trim()));
        if (!o.secret) return resolve();
        const wait = setTimeout(() => {
          this.#onChallenge = null;
          resolve();
        }, Math.min(1000, o.connectTimeout));
        this.#onChallenge = () => {
          clearTimeout(wait);
          resolve();
        };
      };
    }).then(() => this.#pending).then(() => {
      if (this.#dead) throw this.#dead;
    });
  }

  #message(data) {
    if (typeof data !== 'string') return this.#fail(new RmpError('invalid_message', 'the server sent a binary frame'));
    let kind;
    let value;
    try {
      [kind, value] = parseServerMessage(data);
    } catch (e) {
      return this.#fail(e);
    }
    if (kind === 'challenge') {
      this.challenged = true;
      if (this.#opts.secret) {
        // Requests wait until the response is sent, so it goes first.
        this.#pending = hmacProof(this.#opts.secret, value).then((p) => this.#ws.send(responseMessage(p)));
      }
      const f = this.#onChallenge;
      this.#onChallenge = null;
      if (f) f();
      return;
    }
    const w = value.id != null && this.#byId.get(value.id);
    if (w) {
      this.#byId.delete(value.id);
      clearTimeout(w.timer);
      return w.resolve(value);
    }
    const r = this.#waiters.shift();
    if (r) {
      clearTimeout(r.timer);
      r.resolve(value);
    } else this.#arrived.push(value);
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
    const f = this.#onChallenge;
    this.#onChallenge = null;
    if (f) f();
  }

  #wait(id) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        if (id != null) this.#byId.delete(id);
        else this.#waiters = this.#waiters.filter((x) => x.timer !== timer);
        reject(new RmpError('timeout', 'timed out waiting for a reply'));
      }, this.#opts.requestTimeout);
      const w = { resolve, reject, timer };
      if (id != null) this.#byId.set(id, w);
      else this.#waiters.push(w);
    });
  }

  static #json(content) {
    if (content === undefined) return undefined;
    let s;
    try {
      s = JSON.stringify(content);
    } catch (e) {
      throw new RmpError('invalid_content', `the content isn't JSON: ${e.message}`);
    }
    if (s === undefined) throw new RmpError('invalid_content', "the content isn't JSON");
    return s;
  }

  /** Send a request without waiting for its reply (see `recv`). */
  send(topic, { id, content, ignore = [] } = {}) {
    if (this.#dead) throw this.#dead;
    const msg = requestMessage(topic, id, ignore, Client.#json(content));
    this.#pending = this.#pending.then(() => this.#ws.send(msg));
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
    try {
      this.send(topic, { id, content, ignore });
    } catch (e) {
      return Promise.reject(e);
    }
    return this.#wait(id);
  }

  /** Ask for the service's status; see the Node client's status(). */
  async status() {
    return replyStatus(await this.request(STATUS_TOPIC));
  }

  close() {
    if (!this.#dead) {
      this.#dead = new RmpError('closed', 'the connection is closed');
      this.#ws.close(1000);
    }
  }
}
