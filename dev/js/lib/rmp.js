// RMP for Node on rata's own implementation (the rata crate, through the
// native addon): a client, a server, secrets, ids, and a rata install's
// settings. The protocol is described in docs/reference/rmp-protocol.md
// in the rata repository, and this module in docs/develop/js/rmp.md.

import { DEFAULT_PORT, Reply, RmpError, STATUS_TOPIC, ServiceStatus, replyStatus } from './messages.js';
import { call, native, wait } from './native.js';

export const BUILTIN_TOPICS = Object.freeze(['info', 'ping']);

/** Settings a rata install's configuration gives that the options don't
 * show (TCP tuning, and a server's own TLS and secrets, which follow `rata
 * install`). Spreading the options keeps them. */
const BASE = Symbol('rata-dev base settings');

const CLIENT_DEFAULTS = {
  port: DEFAULT_PORT, tls: 'plain', connectTimeout: 5000, requestTimeout: 10000, maxMessage: 1 << 20, nodelay: true,
};

const SERVER_DEFAULTS = {
  service: '', listen: [`127.0.0.1:${DEFAULT_PORT}`], tls: null, secrets: [],
  maxMessage: 1 << 20, maxInflight: 64, handshakeTimeout: 5000, ping: 30000, busyPoll: false,
};

function contentJson(content) {
  if (content === undefined) return null;
  let s;
  try {
    s = JSON.stringify(content);
  } catch (e) {
    throw new RmpError('invalid_content', `the content isn't JSON: ${e.message}`);
  }
  if (s === undefined) throw new RmpError('invalid_content', "the content isn't JSON");
  return s;
}

function toReply(d) {
  return new Reply({
    status: d.status,
    topic: d.topic ?? null,
    id: d.id ?? null,
    contentJson: d.contentJson ?? undefined,
    error: d.errorJson ? JSON.parse(d.errorJson).map((i) => ({ level: i.level, code: i.code, message: i.message, detail: i.detail })) : [],
  });
}

// ---------------------------------------------------------------- secrets, ids, settings

/** A new secret's text (rmp1_...). */
export function newSecret() {
  return native.newSecret();
}

/** The proof of `secret` for a challenge's `nonce`. */
export function proof(secret, nonce) {
  return native.proof(String(secret), String(nonce));
}

/** Every secret in a .secret file (one per line; # comments and blank lines
 * ignored), in order. Throws RmpError invalid_argument if the file can't be
 * read, has a line that isn't a secret, or has none. */
export function readSecrets(path) {
  return call(() => native.readSecrets(String(path)));
}

/** The first secret in a .secret file: the one a client proves. */
export function readSecret(path) {
  return readSecrets(path)[0];
}

/** The placeholder default prefix of generated ids: two characters from
 * the user account (this process's if not given) and two from the topic. */
export function defaultPrefix(user) {
  return (topic) => native.defaultIdPrefix(user == null ? null : String(user), String(topic));
}

/** Makes request ids: a 4-character prefix, a counter of 8 or more digits
 * (one per process, which every client's generated ids share), and a
 * partition letter (default $RMP_PARTITION, or A). Nothing should read
 * meaning from a prefix. */
export class IdGen {
  constructor({ prefix, partition } = {}) {
    const p = partition ?? native.envPartition();
    if (!/^[A-Z]$/.test(p)) throw new RmpError('invalid_argument', 'partition must be A to Z');
    this.prefix = prefix || defaultPrefix();
    this.partition = p;
  }

  next(topic) {
    return call(() => native.nextId(this.prefix(topic), this.partition));
  }
}

/** Client options for a service in a rata install (default: $RATA): a
 * remote service's host, or localhost for a local one; its port, TLS, the
 * secret to prove, and timeouts; in a cluster, also which node's copy it
 * wants (`want`), where else it is (`alternates`), and, following the
 * primary, `reconnectTimeout`. Throws RmpError invalid_argument if there
 * is no such service, or it doesn't serve RMP. */
export function clientOptionsForService(name, rata) {
  const o = JSON.parse(call(() => native.clientSettings(rata == null ? null : String(rata), String(name))));
  const { tuning, ...shown } = o;
  for (const k of ['secret', 'want', 'reconnectTimeout']) if (shown[k] == null) delete shown[k];
  if (!shown.alternates?.length) delete shown.alternates;
  return Object.defineProperty(shown, BASE, { value: tuning, enumerable: true });
}

/** Server options for a local service in a rata install (default: $RATA):
 * where to listen, TLS, secrets, and limits. A server started with them
 * (or with a copy, such as `{ ...options, server: 'prices 1.0' }`) picks up
 * new TLS settings and secrets from its next connection after `rata
 * install`, as long as `tls` and `secrets` are the ones given here. */
export function serverOptionsForService(name, rata) {
  const base = call(() => native.serverSettings(rata == null ? null : String(rata), String(name)));
  const o = JSON.parse(base.view);
  return Object.defineProperty(o, BASE, { value: { native: base, tls: o.tls, secrets: o.secrets }, enumerable: true });
}

// ---------------------------------------------------------------- client

/** A connection to an RMP service. Requests run concurrently: each
 * `request` resolves when its own reply arrives. */
export class Client {
  /** Connect, upgrade, and answer the challenge if the service sends one. */
  static async connect(options) {
    const opts = { ...CLIENT_DEFAULTS, ...options };
    if (typeof opts.tls !== 'string') throw new RmpError('invalid_argument', "tls must be 'plain', 'default', or the path of a PEM file");
    const c = new Client(opts);
    const settings = {
      host: opts.host, port: opts.port, tls: opts.tls, ownCaDir: opts.ownCaDir ?? null, secret: opts.secret ?? null,
      connectTimeout: opts.connectTimeout, requestTimeout: opts.requestTimeout, maxMessage: opts.maxMessage,
      partition: opts.partition ?? null, nodelay: opts.nodelay !== false, want: opts.want ?? null,
      alternates: opts.alternates == null ? null : [...opts.alternates].map((a) => ({ host: a.host, port: a.port })),
      reconnectTimeout: opts.reconnectTimeout ?? null, tuning: opts[BASE] ?? null,
    };
    c.#attach(await wait(native.clientConnect(JSON.stringify(settings), (ev) => c.#event(ev))));
    return c;
  }

  /** Connect to a service by name, with its settings from $RATA (or the
   * install in `rata`): `clientOptionsForService`, then `connect`. */
  static async connectService(name, { rata } = {}) {
    return Client.connect(clientOptionsForService(name, rata));
  }

  #n = null;
  #timeout;
  #byId = new Map(); // id -> {resolve, reject, timer}
  #arrived = []; // replies no request waits for
  #waiters = []; // recv() calls waiting
  #dead = null;

  /** Use Client.connect or Client.connectService. */
  constructor(opts) {
    this.#timeout = opts.requestTimeout;
  }

  #attach(n) {
    this.#n = n;
    if (this.#dead) n.close(); // It ended while connecting.
  }

  /** Whether the service asked for a secret. */
  get challenged() {
    return this.#n ? this.#n.challenged : false;
  }

  /** In a cluster, the node of the server connected to, as of its
   * connection: {cluster, node, state (such as "PRIMARY"), epoch,
   * primary}; null outside a cluster. */
  get node() {
    const n = this.#n?.node();
    return n == null ? null : JSON.parse(n);
  }

  /** Whether the client follows the primary (in a cluster, by name, to a
   * service with run_in; or with `reconnectTimeout`): when its connection
   * ends, or a reply says not_primary, it connects again to whichever
   * node is PRIMARY. Requests in flight then reject, and new ones wait for
   * the new connection, up to `reconnectTimeout` (then no_primary). */
  get follows() {
    return this.#n ? this.#n.follows : false;
  }

  #event(ev) {
    if (ev.code != null) {
      const err = new RmpError(ev.code, ev.message ?? '');
      if (ev.request == null) return this.#fail(err);
      // One request's failure, in a client that follows the primary.
      const w = this.#byId.get(ev.request);
      if (w) {
        this.#byId.delete(ev.request);
        clearTimeout(w.timer);
        w.reject(err);
      }
      return;
    }
    const reply = toReply(ev.reply);
    if (ev.request != null) {
      const w = this.#byId.get(ev.request);
      if (w) {
        this.#byId.delete(ev.request);
        clearTimeout(w.timer);
        w.resolve(reply);
      }
      return;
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
    this.#n?.close(); // let go of the connection's resources
  }

  /** Send a request without waiting for its reply (see `recv`). */
  send(topic, { id, content, ignore = [] } = {}) {
    if (this.#dead) throw this.#dead;
    const cj = contentJson(content);
    call(() => this.#n.send(String(topic), id == null ? null : String(id), cj, [...ignore]));
  }

  /** The next reply not claimed by a `request`, in the order replies arrive. */
  recv() {
    if (this.#arrived.length) return Promise.resolve(this.#arrived.shift());
    if (this.#dead) return Promise.reject(this.#dead);
    return new Promise((resolve, reject) => {
      const w = { resolve, reject, timer: null };
      w.timer = setTimeout(() => {
        this.#waiters = this.#waiters.filter((x) => x !== w);
        reject(new RmpError('timeout', 'timed out waiting for a reply'));
      }, this.#timeout);
      this.#waiters.push(w);
    });
  }

  /** Send a request with a generated id; resolves with its reply. */
  request(topic, content, { ignore = [] } = {}) {
    if (this.#dead) return Promise.reject(this.#dead);
    let id;
    try {
      const cj = contentJson(content);
      id = call(() => this.#n.request(String(topic), cj, [...ignore]));
    } catch (e) {
      return Promise.reject(e);
    }
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#byId.delete(id);
        this.#n.cancel(id); // a reply that comes later is dropped
        reject(new RmpError('timeout', `timed out waiting for the reply to '${topic}'`));
      }, this.#timeout);
      this.#byId.set(id, { resolve, reject, timer });
    });
  }

  /** Ask for the service's status (the `status` topic convention).
   * Rejects with RmpError unknown_topic if it offers none, invalid_status
   * if its answer has no valid level. */
  async status() {
    return replyStatus(await this.request(STATUS_TOPIC));
  }

  /** Close the connection. Waiting requests reject with RmpError `closed`,
   * as does every later call. */
  close() {
    this.#fail(new RmpError('closed', 'the connection is closed'));
  }
}

// ---------------------------------------------------------------- server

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

  /** null if the request may go ahead, else the reply to return: every
   * error, and every warning the client didn't ignore. */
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
    return new ServerReply([], content === undefined ? undefined : contentJson(content));
  }

  /** ok, with content that is already JSON text (checked, then sent as is). */
  static raw(json) {
    return new ServerReply([], json);
  }

  static error(code, message, detail) {
    return new ServerReply([{ level: 'error', code, message, detail }]);
  }

  static issues(list) {
    return new ServerReply(list);
  }
}

/** A request, as a handler sees it. */
class Request {
  constructor(r) {
    this.topic = r.topic;
    this.id = r.id ?? null;
    this.contentJson = r.contentJson ?? undefined;
    this.ignore = r.ignore;
    this.secret = r.secret ?? null;
    this.peer = r.peer;
  }

  /** The content, parsed (undefined if there is none). */
  get content() {
    return this.contentJson === undefined ? undefined : JSON.parse(this.contentJson);
  }

  /** Whether the client asked to ignore warnings with `code`. */
  ignored(code) {
    return this.ignore.includes(code);
  }

  checks() {
    return new Checks(this.ignore);
  }
}

function issuesJson(issues) {
  return JSON.stringify(issues.map((i) => {
    const o = { level: i.level, code: i.code, message: i.message };
    if (i.detail !== undefined && i.detail !== null) o.detail = i.detail;
    return o;
  }));
}

/** What `info` reports as `server` unless the options say: this library
 * and its version, such as "rata-dev 1.2.3 (node)". */
export function defaultServerName() {
  return native.defaultServerName();
}

/** An RMP server. Its network thread (rata's) reads requests and writes
 * replies; handlers run on Node's event loop, one at a time, and may return
 * a value, a ServerReply, or a Promise of either. A request counts toward
 * maxInflight on its connection from when the network thread hands it to
 * the event loop until it is answered, so more than maxInflight waiting
 * (queued for the loop, or on an unsettled Promise) get `busy`, and never
 * reach a handler. A handler that throws (or rejects) gets a
 * handler_failed reply. */
export class Server {
  #opts;
  #topics = new Map();
  #primaryOnly = new Set();
  #n = null;
  #addrs = [];

  constructor(options = {}) {
    this.#opts = { ...SERVER_DEFAULTS, server: defaultServerName(), ...options };
  }

  /** Options for a local service from $RATA (or the install in `rata`). */
  static optionsForService(name, { rata } = {}) {
    return serverOptionsForService(name, rata);
  }

  /** Answer `name` with `handler(request)`. Throws RmpError
   * invalid_argument for a name that isn't valid (letters, digits, and _),
   * is built in, or is already defined. */
  topic(name, handler) {
    if (this.#n) throw new RmpError('invalid_argument', 'the server was already started; add topics before start()');
    const why = native.NativeServer.checkTopic(String(name));
    if (why) throw new RmpError('invalid_argument', why);
    if (this.#topics.has(name)) throw new RmpError('invalid_argument', `topic '${name}' is already defined`);
    if (typeof handler !== 'function') throw new RmpError('invalid_argument', `the handler of '${name}' is not a function`);
    this.#topics.set(name, handler);
    return this;
  }

  /** In a cluster, answer the topic `name` (added already) only while
   * the server's node is PRIMARY: on any other node it gets not_primary,
   * and its handler isn't called; a client that follows the primary
   * reconnects when it gets that. Outside a cluster (a server that
   * follows no node: one whose options didn't come from
   * `optionsForService` in a cluster install), this changes nothing. */
  primaryOnly(name) {
    if (this.#n) throw new RmpError('invalid_argument', 'the server was already started; mark topics before start()');
    if (!this.#topics.has(name)) throw new RmpError('invalid_argument', `no topic '${name}' to make primary-only`);
    this.#primaryOnly.add(name);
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

  /** Listen and serve until `stop`. Rejects with RmpError connect_failed
   * if it can't listen (an address in use). */
  async start() {
    if (this.#n) throw new RmpError('invalid_argument', 'the server was already started');
    const o = this.#opts;
    const base = o[BASE];
    const pemText = (v) => (typeof v === 'string' ? v : Buffer.isBuffer(v) || v instanceof Uint8Array ? Buffer.from(v).toString('utf8') : v);
    const tls = base && o.tls === base.tls ? 'base' : o.tls ? { cert: pemText(o.tls.cert), key: pemText(o.tls.key) } : null;
    const settings = {
      service: o.service, server: o.server, listen: o.listen, tls,
      secrets: base && o.secrets === base.secrets ? 'base' : (o.secrets ?? []),
      maxMessage: o.maxMessage, maxInflight: o.maxInflight, handshakeTimeout: o.handshakeTimeout, ping: o.ping,
      busyPoll: o.busyPoll === true,
    };
    const n = new native.NativeServer();
    const topics = [...this.#topics.keys()];
    call(() => n.start(JSON.stringify(settings), base ? base.native : null, topics, [...this.#primaryOnly], (r) => this.#dispatch(r)));
    this.#n = n;
    this.#addrs = n.addrs();
    return this;
  }

  /** The port of listen address `index`. */
  port(index = 0) {
    const a = this.#addrs[index];
    if (a === undefined) throw new RmpError('invalid_argument', `no listen address ${index}`);
    return Number(a.slice(a.lastIndexOf(':') + 1));
  }

  /** The addresses listened on, such as "127.0.0.1:7767" or "[::1]:7767",
   * with the ports given for port 0. */
  get addresses() {
    return [...this.#addrs];
  }

  /** Stop: clients get an abort (shutdown); connections close. A handler
   * still running can't reply. */
  async stop() {
    this.#n?.stop();
  }

  #dispatch(r) {
    const n = this.#n;
    if (!n) return;
    const handler = this.#topics.get(r.topic);
    const send = (result) => {
      try {
        if (result instanceof ServerReply) {
          if (result.issues.length) n.respondIssues(r.token, issuesJson(result.issues));
          else n.respond(r.token, result.contentJson ?? null);
        } else if (result === undefined || result === null) {
          n.respond(r.token, null);
        } else {
          n.respond(r.token, contentJson(result));
        }
      } catch (e) {
        failed(e);
      }
    };
    const failed = (e) => {
      const message = (e && e.message) || `the '${r.topic}' handler failed`;
      n.respondIssues(r.token, issuesJson([{ level: 'error', code: 'handler_failed', message }]));
    };
    let result;
    try {
      result = handler(new Request(r));
    } catch (e) {
      return failed(e);
    }
    if (!(result && typeof result.then === 'function')) return send(result);
    // Counted toward maxInflight by the network thread until answered.
    Promise.resolve(result).then(send, failed);
  }
}
