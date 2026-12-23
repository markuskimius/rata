// Options, TLS settings, and a rata install's RMP settings (work/cfg/rmp.json).

import { readFileSync } from 'node:fs';
import { userInfo } from 'node:os';
import { join } from 'node:path';
import { rootCertificates } from 'node:tls';
import { DEFAULT_PORT, RmpError, parseSecrets } from './messages.js';

/** The rata install's rmp.json (default: $RATA). */
export function loadRmpJson(rata = process.env.RATA) {
  if (!rata) throw new RmpError('invalid_argument', 'RATA is not set');
  const path = join(rata, 'work', 'cfg', 'rmp.json');
  try {
    return JSON.parse(readFileSync(path, 'utf8'));
  } catch (e) {
    throw new RmpError('invalid_argument', `${path}: ${e.message} (run rata install)`);
  }
}

/** [rmp.json, one service's entry]: an exact name, or the only one matching
 * when case is ignored. */
export function findService(name, rata) {
  const cfg = loadRmpJson(rata);
  const services = cfg.services || {};
  if (services[name]) return [cfg, services[name]];
  const folded = Object.keys(services).filter((k) => k.toLowerCase() === name.toLowerCase());
  if (folded.length === 1) return [cfg, services[folded[0]]];
  throw new RmpError('invalid_argument', `no RMP service '${name}' in ${cfg.root} (configured: ${Object.keys(services).join(', ') || 'none'})`);
}

export function readSecrets(dir, file) {
  let text;
  try {
    text = readFileSync(join(dir, file), 'utf8');
  } catch (e) {
    throw new RmpError('invalid_argument', `${join(dir, file)}: ${e.message}`);
  }
  return parseSecrets(file, text);
}

export function currentUser() {
  try {
    return process.env.USER || process.env.LOGNAME || process.env.USERNAME || userInfo().username;
  } catch {
    return '';
  }
}

export function envPartition() {
  const p = (process.env.RMP_PARTITION || '').trim();
  return /^[A-Z]$/.test(p) ? p : 'A';
}

/** The `ca` list for a client: only `caFile`'s authorities, or Node's
 * default authorities plus ca.crt in `ownCaDir`. */
export function clientCa({ tls, ownCaDir }) {
  if (tls === 'plain') return null;
  if (tls === 'default' || tls == null) {
    const ca = [...rootCertificates];
    if (ownCaDir) {
      try {
        ca.push(readFileSync(join(ownCaDir, 'ca.crt'), 'utf8'));
      } catch {
        // No own CA yet: the default authorities only.
      }
    }
    return ca;
  }
  return [readFileSync(tls, 'utf8')];
}

/** Client options for a service in a rata install's rmp.json. */
export function clientOptionsForService(name, rata) {
  const [cfg, svc] = findService(name, rata);
  const c = svc.connect;
  return {
    host: c.host,
    port: c.port,
    tls: c.tls === 'off' ? 'plain' : c.tls === 'default' ? 'default' : join(cfg.public, c.cert),
    ownCaDir: cfg.public,
    secret: c.secret ? readSecrets(cfg.private, c.secret)[0] : undefined,
    connectTimeout: c.connect_timeout_ms,
    requestTimeout: c.request_timeout_ms,
    maxMessage: c.max_message,
    nodelay: svc.tuning ? svc.tuning.nodelay !== false : true,
  };
}

/** Server options for a local service in a rata install's rmp.json. */
export function serverOptionsForService(name, rata) {
  const [cfg, svc] = findService(name, rata);
  const s = svc.serve;
  if (!s) throw new RmpError('invalid_argument', `${name} is a remote service`);
  const secrets = [];
  for (const f of s.secrets) for (const t of readSecrets(cfg.private, f)) secrets.push([f, t]);
  return {
    service: name,
    listen: s.listen,
    tls: s.tls ? { cert: readFileSync(join(cfg.private, 'host.crt')), key: readFileSync(join(cfg.private, 'host.key')) } : null,
    secrets,
    maxMessage: s.max_message,
    maxInflight: s.max_inflight,
    handshakeTimeout: s.handshake_timeout_ms,
    ping: s.ping_ms,
  };
}

export const CLIENT_DEFAULTS = {
  port: DEFAULT_PORT, tls: 'plain', connectTimeout: 5000, requestTimeout: 10000, maxMessage: 1 << 20, nodelay: true,
};

export const SERVER_DEFAULTS = {
  service: '', server: 'rata-rmp (node)', listen: [`127.0.0.1:${DEFAULT_PORT}`], tls: null, secrets: [],
  maxMessage: 1 << 20, maxInflight: 64, handshakeTimeout: 5000, ping: 30000,
};
