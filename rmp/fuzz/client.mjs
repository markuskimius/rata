// Fuzz rata-dev's Node client (the Rust client through the addon, which
// dev/js must have built: npm run build:debug there) and, where Node has
// WebSocket, the browser client (plain JavaScript) against a hostile server.
//
//   rmp-fuzz hostile --port P --seconds N &     (examples/rmp-fuzz.rs)
//   node rmp/fuzz/client.mjs P N
//
// Every attempt must end with a reply or an RmpError: any other error, an
// uncaught exception, or an attempt that doesn't end within 15 s is a
// finding (exit status 1).

import { Client, RmpError } from '../../dev/js/lib/index.js';

const SECRET = 'rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8';
const [port, seconds] = [Number(process.argv[2]), Number(process.argv[3])];
const browser = typeof WebSocket === 'undefined' ? null : await import('../../dev/js/lib/browser.js');
const outcomes = {};
let found = 0;
process.on('uncaughtException', (e) => { found += 1; console.error('FOUND uncaught exception:', e); });
process.on('unhandledRejection', (e) => { found += 1; console.error('FOUND unhandled rejection:', e); });

async function attempt(n) {
  const secret = n % 3 === 0 ? SECRET : undefined;
  if (browser && n % 4 === 0) {
    const c = await browser.Client.connect({ host: '127.0.0.1', port, tls: false, secret, connectTimeout: 2000, requestTimeout: 2000 });
    try { return (await c.request('echo', n)).status; } finally { c.close(); }
  }
  const c = await Client.connect({ host: '127.0.0.1', port, secret, connectTimeout: 2000, requestTimeout: 2000 });
  try { return (await c.request('echo', n)).status; } finally { c.close(); }
}

const end = Date.now() + seconds * 1000;
let n = 0;
while (Date.now() < end) {
  n += 1;
  let timer;
  const hang = new Promise((resolve) => { timer = setTimeout(() => resolve('HANG'), 15000); });
  let r;
  try {
    r = await Promise.race([attempt(n).then((s) => `reply ${s}`), hang]);
  } catch (e) {
    r = e instanceof RmpError ? e.code : `FOUND ${e && e.stack}`;
  }
  clearTimeout(timer);
  if (r === 'HANG') { found += 1; console.error(`FOUND node client: attempt ${n} didn't end in 15 s`); }
  else if (r.startsWith('FOUND')) { found += 1; console.error(`FOUND node client, attempt ${n}: ${r.slice(6)}`); }
  else outcomes[r] = (outcomes[r] || 0) + 1;
}
console.log(`node client${browser ? ' (and browser client)' : ''}: ${n} attempts, ${found} finding(s); outcomes:`, JSON.stringify(outcomes));
process.exit(found ? 1 : 0);
