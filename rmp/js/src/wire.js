// WebSocket framing and the upgrade handshake for Node (RFC 6455, as RMP
// uses it: one complete message per text frame; no fragments, no
// extensions).

import { createHash, createHmac, randomBytes, timingSafeEqual } from 'node:crypto';
import { SUBPROTOCOL, b64url } from './messages.js';

export const OP = { TEXT: 0x1, BINARY: 0x2, CLOSE: 0x8, PING: 0x9, PONG: 0xa };
export const CLOSE = {
  NORMAL: 1000, GOING_AWAY: 1001, PROTOCOL: 1002, UNSUPPORTED: 1003, INVALID_DATA: 1007,
  POLICY: 1008, TOO_BIG: 1009, AUTH_FAILED: 4001, HANDSHAKE_TIMEOUT: 4002,
};
export const MAX_HEAD = 16 * 1024;
const GUID = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

export class FrameError extends Error {
  constructor(code, message, size = 0) {
    super(message);
    this.closeCode = code;
    this.size = size;
  }
}

export const acceptKey = (key) => createHash('sha1').update(key.trim() + GUID).digest('base64');

export function headEnd(buf) {
  const i = buf.indexOf('\r\n\r\n');
  return i < 0 ? -1 : i + 4;
}

function headers(text) {
  const h = {};
  for (const line of text.split('\r\n').slice(1)) {
    const i = line.indexOf(':');
    if (i > 0) h[line.slice(0, i).trim().toLowerCase()] = line.slice(i + 1).trim();
  }
  return h;
}

const hasToken = (v, t) => v != null && v.split(',').some((x) => x.trim().toLowerCase() === t);

/** Check a client's upgrade request: [ok, response bytes]. */
export function accept(head) {
  const text = head.toString('utf8');
  const bad = (status, why) => [false, Buffer.from(
    `HTTP/1.1 ${status}\r\nContent-Type: text/plain\r\nContent-Length: ${Buffer.byteLength(why)}\r\nConnection: close\r\n\r\n${why}`,
  )];
  if (!text.startsWith('GET ')) return bad('405 Method Not Allowed', 'RMP needs a WebSocket upgrade (GET)');
  const h = headers(text);
  if (!hasToken(h.upgrade, 'websocket') || !hasToken(h.connection, 'upgrade')) return bad('426 Upgrade Required', 'RMP is a WebSocket protocol');
  if (h['sec-websocket-version'] !== '13') return bad('426 Upgrade Required', 'WebSocket version 13 is required');
  if (!h['sec-websocket-key']) return bad('400 Bad Request', 'no Sec-WebSocket-Key');
  if (!hasToken(h['sec-websocket-protocol'], SUBPROTOCOL)) return bad('400 Bad Request', 'the client must offer subprotocol rmp.1+json');
  return [true, Buffer.from(
    'HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n' +
    `Sec-WebSocket-Accept: ${acceptKey(h['sec-websocket-key'])}\r\nSec-WebSocket-Protocol: ${SUBPROTOCOL}\r\n\r\n`,
  )];
}

export const request = (host, key) => Buffer.from(
  `GET / HTTP/1.1\r\nHost: ${host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n` +
  `Sec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: ${SUBPROTOCOL}\r\n\r\n`,
);

/** null if the server accepted the upgrade, else why not. */
export function checkResponse(head, body, key) {
  const text = head.toString('utf8');
  const status = text.split('\r\n', 1)[0];
  if (!status.startsWith('HTTP/1.1 101')) {
    const more = body.toString('utf8').trim();
    return more ? `${status}: ${more}` : status;
  }
  const h = headers(text);
  if (h['sec-websocket-accept'] !== acceptKey(key)) return "the server's Sec-WebSocket-Accept is wrong";
  if (h['sec-websocket-protocol'] !== SUBPROTOCOL) return "the server didn't confirm subprotocol rmp.1+json";
  return null;
}

function xor(data, mask) {
  const out = Buffer.allocUnsafe(data.length);
  for (let i = 0; i < data.length; i++) out[i] = data[i] ^ mask[i & 3];
  return out;
}

/** A frame. Clients mask; servers don't. */
export function encode(op, payload, mask) {
  const p = Buffer.isBuffer(payload) ? payload : Buffer.from(payload);
  const n = p.length;
  const m = mask ? 0x80 : 0;
  let head;
  if (n < 126) head = Buffer.from([0x80 | op, m | n]);
  else if (n <= 0xffff) {
    head = Buffer.alloc(4);
    head[0] = 0x80 | op;
    head[1] = m | 126;
    head.writeUInt16BE(n, 2);
  } else {
    head = Buffer.alloc(10);
    head[0] = 0x80 | op;
    head[1] = m | 127;
    head.writeBigUInt64BE(BigInt(n), 2);
  }
  if (!mask) return Buffer.concat([head, p]);
  const key = randomBytes(4);
  return Buffer.concat([head, key, xor(p, key)]);
}

/** One frame from the start of `buf`: {op, payload, length} or null if
 * incomplete. Throws FrameError for what RMP refuses. */
export function decode(buf, masked, maxSize) {
  if (buf.length < 2) return null;
  const b0 = buf[0];
  const b1 = buf[1];
  const fin = b0 & 0x80;
  const op = b0 & 0x0f;
  if (b0 & 0x70) throw new FrameError(CLOSE.PROTOCOL, "reserved bits set (extensions aren't used)");
  if (op === 0 || ((op === OP.TEXT || op === OP.BINARY) && !fin)) throw new FrameError(CLOSE.PROTOCOL, 'fragmented message');
  if (![OP.TEXT, OP.BINARY, OP.CLOSE, OP.PING, OP.PONG].includes(op)) throw new FrameError(CLOSE.PROTOCOL, 'unknown opcode');
  const control = op & 0x08;
  if (control && !fin) throw new FrameError(CLOSE.PROTOCOL, 'fragmented control frame');
  if (Boolean(b1 & 0x80) !== masked) throw new FrameError(CLOSE.PROTOCOL, masked ? 'client frame not masked' : 'server frame masked');
  let n = b1 & 0x7f;
  let pos = 2;
  if (n === 126) {
    if (buf.length < 4) return null;
    n = buf.readUInt16BE(2);
    pos = 4;
  } else if (n === 127) {
    if (buf.length < 10) return null;
    const big = buf.readBigUInt64BE(2);
    if (big > BigInt(maxSize)) throw new FrameError(CLOSE.TOO_BIG, `message of ${big} bytes exceeds ${maxSize}`, Number(big));
    n = Number(big);
    pos = 10;
  }
  if (control && n > 125) throw new FrameError(CLOSE.PROTOCOL, 'control frame too long');
  if (n > maxSize) throw new FrameError(CLOSE.TOO_BIG, `message of ${n} bytes exceeds ${maxSize}`, n);
  let key = null;
  if (masked) {
    if (buf.length < pos + 4) return null;
    key = buf.subarray(pos, pos + 4);
    pos += 4;
  }
  if (buf.length < pos + n) return null;
  const raw = buf.subarray(pos, pos + n);
  return { op, payload: key ? xor(raw, key) : Buffer.from(raw), length: pos + n };
}

export function closePayload(code, reason = '') {
  let r = Buffer.from(reason);
  if (r.length > 123) r = Buffer.from(r.subarray(0, 123).toString('utf8').replace(/\uFFFD$/, ''));
  const b = Buffer.alloc(2);
  b.writeUInt16BE(code);
  return Buffer.concat([b, r]);
}

export const closeCode = (p) => (p.length >= 2 ? p.readUInt16BE(0) : null);

// ---------------------------------------------------------------- secrets

export const nonce = () => b64url(randomBytes(16));
export const newSecret = () => `rmp1_${b64url(randomBytes(32))}`;
export const proof = (secret, n) => b64url(createHmac('sha256', secret).update(n).digest());

/** The name of the secret ([name, text] pairs) whose proof matches, or null. */
export function verify(secrets, n, given) {
  let found = null;
  const g = Buffer.from(String(given));
  for (const [name, text] of secrets) {
    const want = Buffer.from(proof(text, n));
    if (want.length === g.length && timingSafeEqual(want, g) && found === null) found = name;
  }
  return found;
}
