// A quick check that the package loads its native library and works:
// REX, the datetime format, and an RMP round trip on loopback.
//
//     node scripts/smoke.mjs [VERSION] [PACKAGE]
//
// PACKAGE is what to import (default: this checkout's lib/index.js; the
// publish workflow passes rata-dev, installed from the packed tarball).

import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';

const [want, pkg] = process.argv.slice(2);
const where = pkg ?? new URL('../lib/index.js', import.meta.url).href;
const rata = await import(pkg && !pkg.startsWith('.') && !pkg.startsWith('/') ? pkg : pkg ? pathToFileURL(pkg).href : where);

if (want) assert.equal(rata.version, want);
assert.equal(new rata.rex.Env().eval('1 + 2'), 3);
assert.equal(rata.datetime.parse(rata.datetime.now()).dst !== undefined, true);
const server = await new rata.Server({ listen: ['127.0.0.1:0'] }).topic('hello', (req) => `hello, ${req.content}`).start();
const client = await rata.Client.connect({ host: '127.0.0.1', port: server.port() });
assert.equal((await client.request('hello', 'world')).content, 'hello, world');
client.close();
await server.stop();
console.log(`rata-dev ${rata.version} works on ${process.platform}-${process.arch} (Node ${process.versions.node})`);
