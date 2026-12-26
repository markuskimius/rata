// RMP messages and secrets, shared by Node and browsers (docs/rmp/reference/protocol.md).

export const SUBPROTOCOL = 'rmp.1+json';
export const DEFAULT_PORT = 7767;

/** An error with a code from docs/rmp/reference/protocol.md and a message for people. */
export class RmpError extends Error {
  constructor(code, message) {
    super(`${message} (${code})`);
    this.name = 'RmpError';
    this.code = code;
    this.detail = message;
  }
}

const json = (v) => JSON.stringify(v);

/** A request, fields in the documented order. `contentJson` must be JSON. */
export function requestMessage(topic, id, ignore, contentJson) {
  let s = `{"type":"request","topic":${json(topic)}`;
  if (id != null) s += `,"id":${json(id)}`;
  if (ignore && ignore.length) s += `,"ignore":${json(ignore)}`;
  if (contentJson !== undefined) s += `,"content":${contentJson}`;
  return s + '}';
}

export function replyOk(topic, id, contentJson) {
  let s = '{"type":"reply"';
  if (topic != null) s += `,"topic":${json(topic)}`;
  if (id != null) s += `,"id":${json(id)}`;
  s += ',"status":"ok"';
  if (contentJson !== undefined) s += `,"content":${contentJson}`;
  return s + '}';
}

export function replyIssues(topic, id, issues) {
  const status = issues.some((i) => i.level === 'error') ? 'error' : 'warn';
  const ordered = [...issues].sort((a, b) => (a.level === 'error' ? 0 : 1) - (b.level === 'error' ? 0 : 1));
  let s = '{"type":"reply"';
  if (topic != null) s += `,"topic":${json(topic)}`;
  if (id != null) s += `,"id":${json(id)}`;
  return s + `,"status":"${status}","error":${json(ordered.map(issueJson))}}`;
}

function issueJson(i) {
  const o = { level: i.level, code: i.code, message: i.message };
  if (i.detail !== undefined && i.detail !== null) o.detail = i.detail;
  return o;
}

export const abortMessage = (code, message) => json({ type: 'abort', abort: [{ code, message }] });
export const challengeMessage = (nonce) => json({ type: 'challenge', nonce });
export const responseMessage = (proof) => json({ type: 'response', proof });

/** A reply as a client sees it. */
export class Reply {
  constructor({ status = 'ok', topic = null, id = null, contentJson = undefined, error = [] } = {}) {
    this.status = status;
    this.topic = topic;
    this.id = id;
    this.contentJson = contentJson;
    this.error = error;
  }
  /** The content, parsed (undefined if there is none). */
  get content() {
    return this.contentJson === undefined ? undefined : JSON.parse(this.contentJson);
  }
}

/** Turn a received text frame into ['reply', Reply] or ['challenge', nonce];
 * throws RmpError for an abort or something unexpected. */
export function parseServerMessage(text) {
  let m;
  try {
    m = JSON.parse(text);
  } catch (e) {
    throw new RmpError('invalid_message', `not JSON from the server: ${e.message}`);
  }
  if (m.type === 'reply') {
    if (!['ok', 'warn', 'error'].includes(m.status)) throw new RmpError('invalid_message', 'a reply without a valid status');
    return ['reply', new Reply({
      status: m.status,
      topic: m.topic ?? null,
      id: m.id ?? null,
      contentJson: 'content' in m ? JSON.stringify(m.content) : undefined,
      error: (m.error || []).map((i) => ({ level: i.level, code: i.code, message: i.message, detail: i.detail })),
    })];
  }
  if (m.type === 'challenge') return ['challenge', m.nonce || ''];
  if (m.type === 'abort') {
    const first = (m.abort || [])[0] || {};
    throw new RmpError(first.code || 'closed', first.message || 'the server aborted the connection');
  }
  throw new RmpError('invalid_message', `the server sent a '${m.type}' message`);
}

export function validTopic(s) {
  return typeof s === 'string' && s.length > 0 && s.length <= 128 && /^[A-Za-z0-9_]+$/.test(s);
}

const SECRET_RE = /^rmp1_[A-Za-z0-9_-]{43}$/;

export function validSecret(s) {
  return SECRET_RE.test(s);
}

/** The secrets in a .secret file's text: one per line; # comments ignored. */
export function parseSecrets(name, text) {
  const out = [];
  text.split(/\r?\n/).forEach((line, i) => {
    const l = line.trim();
    if (!l || l.startsWith('#')) return;
    if (!validSecret(l)) throw new RmpError('invalid_argument', `${name}:${i + 1}: not an RMP secret`);
    out.push(l);
  });
  if (!out.length) throw new RmpError('invalid_argument', `${name}: no secret in the file`);
  return out;
}

export function b64url(bytes) {
  let s = '';
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

// ---------------------------------------------------------------- ids

let counter = 0;

function two(s) {
  const chars = [...(s || '')].filter((c) => /[A-Za-z0-9]/.test(c)).slice(0, 2).map((c) => c.toUpperCase());
  return chars.join('').padEnd(2, 'X');
}

/** The placeholder default prefix: two characters from the user account
 * and two from the topic. Nothing should read meaning from a prefix. */
export function defaultPrefix(user) {
  const first = two(String(user || '').split('\\').pop());
  return (topic) => first + two(topic);
}

/** Makes ids: a 4-character prefix, a counter of 8 or more digits (one per
 * process), and a partition letter. */
export class IdGen {
  constructor({ prefix, partition = 'A' } = {}) {
    if (!/^[A-Z]$/.test(partition)) throw new RmpError('invalid_argument', 'partition must be A to Z');
    this.prefix = prefix || defaultPrefix('');
    this.partition = partition;
  }
  next(topic) {
    counter += 1;
    return `${this.prefix(topic)}${String(counter).padStart(8, '0')}${this.partition}`;
  }
}

export function splitId(id) {
  const m = /^([A-Za-z0-9]{4})([0-9]{8,})([A-Z])$/.exec(id);
  return m ? { prefix: m[1], counter: m[2], partition: m[3] } : null;
}

// ---------------------------------------------------------------- status

/** The `status` topic: a rata convention, not a built-in topic. */
export const STATUS_TOPIC = 'status';
const LEVELS = ['ok', 'warn', 'error'];
const oneLine = (s) => String(s).split(/\s+/).filter(Boolean).join(' ');

/** A service's status: its level ("ok", "warn", or "error"), a one-line
 * summary, and its own fields (never level or summary). */
export class ServiceStatus {
  constructor(level, summary = '', fields = {}) {
    if (!LEVELS.includes(level)) throw new RmpError('invalid_argument', `level must be ok, warn, or error, not '${level}'`);
    this.level = level;
    this.summary = oneLine(summary);
    this.fields = {};
    for (const [k, v] of Object.entries(fields ?? {})) {
      if (k !== 'level' && k !== 'summary') this.fields[k] = v;
    }
  }

  static ok(summary, fields) {
    return new ServiceStatus('ok', summary, fields);
  }

  static warn(summary, fields) {
    return new ServiceStatus('warn', summary, fields);
  }

  static error(summary, fields) {
    return new ServiceStatus('error', summary, fields);
  }

  /** The object the `status` topic returns. */
  toJSON() {
    return { ...this.fields, level: this.level, summary: this.summary };
  }

  /** Read a `status` reply's content (parsed). Throws RmpError
   * invalid_status without a valid level. */
  static parse(content) {
    if (content === null || typeof content !== 'object' || Array.isArray(content)) {
      throw new RmpError('invalid_status', 'the status reply is not a JSON object');
    }
    if (!LEVELS.includes(content.level)) {
      throw new RmpError('invalid_status', 'the status reply has no level (ok, warn, or error)');
    }
    return new ServiceStatus(content.level, typeof content.summary === 'string' ? content.summary : '', content);
  }
}

/** The ServiceStatus in a reply to `status`, or the RmpError of its first
 * issue (unknown_topic when the service offers none). */
export function replyStatus(reply) {
  if (reply.status !== 'ok') {
    const first = reply.error[0];
    throw first ? new RmpError(first.code, first.message) : new RmpError('handler_failed', 'the status request failed');
  }
  let content;
  try {
    content = reply.content;
  } catch {
    content = undefined;
  }
  return ServiceStatus.parse(content);
}
