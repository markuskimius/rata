# 46. RMP in JavaScript

<!-- nav -->
[← 45. RMP in Python](python.md) · [Contents](../../README.md) · [47. RMP in Java →](java.md)
<!-- /nav -->

The `rata-rmp` package: a client and a server for Node 22 and later, and a
client for browsers, with no dependencies and with TypeScript declarations.
This chapter builds the PRICES example service and its clients; the
chapters of [Programming with RMP](../rmp/prices.md) explain the ideas
behind each section, and each section here links to its chapter there.

The complete programs are in [rmp/examples/js](../../../rmp/examples/js):
`prices_server.mjs`, `prices_client.mjs`, `browser_client.mjs`, and
`test_prices.mjs` (and `quickstart.mjs` and `commonjs.cjs`).

## Install

```sh
npm install rata-rmp
```

To connect to services by name, set `RATA` to the rata install (the
folder `rata init` made).

### CommonJS

The package is ES modules only. CommonJS code loads it with a dynamic
`import()`, which works on every Node version; or, on Node 22.12 and
later, with `require('rata-rmp')`, which needs no flag there (22.12 prints
an `ExperimentalWarning` the first time; 22.13 and later don't). Earlier,
`require` fails with `ERR_REQUIRE_ESM`.

<!-- example: rmp/examples/js/commonjs.cjs#commonjs -->
```js
/** Ask HELLO, on this machine at `port`, for "hello, world". */
async function hello(port) {
  const { Client } = await import('rata-rmp'); // a dynamic import() works on every Node
  const client = await Client.connect({ host: '127.0.0.1', port });
  try {
    return (await client.request('hello', 'world')).content;
  } finally {
    client.close();
  }
}

/** The package, by require() where Node can (22.12 and later), else null. */
function load() {
  try {
    return require('rata-rmp');
  } catch (e) {
    if (e.code === 'ERR_REQUIRE_ESM') return null; // Node 22.11 or earlier
    throw e;
  }
}
```

`commonjs.cjs` runs the quick start's service and asks it this way.
TypeScript finds the declarations with any `moduleResolution`, including
the old `node` (`node10`).

## Quick start

A service with one topic, run by hand:

<!-- example: rmp/examples/js/quickstart.mjs#server -->
```js
import { Server } from 'rata-rmp';

const server = new Server({ service: 'HELLO', listen: [`127.0.0.1:${PORT}`] });

server.topic('hello', (req) => `hello, ${req.content}`);

await server.start(); // serves on the event loop until server.stop()
```

And a client for it:

<!-- example: rmp/examples/js/quickstart.mjs#client -->
```js
import { Client } from 'rata-rmp';

const client = await Client.connect({ host: '127.0.0.1', port: PORT });
const reply = await client.request('hello', 'world');
console.log(reply.status, reply.content); // ok hello, world
client.close();
```

The rest of this chapter builds something closer to a real service.

## Connecting

([The ideas](../rmp/connecting.md).) By name, with the settings `rata
install` wrote for PRICES:

<!-- example: rmp/examples/js/prices_client.mjs#connect -->
```js
/** Connect to PRICES with its settings from the rata install in $RATA:
 * host, port, TLS, and the secret to prove. */
function connect() {
  return Client.connectService('PRICES');
}
```

Directly, with the options written out. This connects to the same
service; the TLS and secret settings are what connecting by name would
have used:

<!-- example: rmp/examples/js/prices_client.mjs#connect-direct -->
```js
/** The same connection, with the options written out. */
function connectDirect(port) {
  const rata = process.env.RATA;
  return Client.connect({
    host: 'localhost',
    port,
    tls: 'default', // Node's authorities, plus ca.crt in ownCaDir
    ownCaDir: join(rata, 'work', 'public'), // this install's own authority
    secret: readSecret(join(rata, 'work', 'private', 'prices.secret')), // the file's first secret
    requestTimeout: 5000, // milliseconds
  });
}
```

`Client.connect` options: `host`, `port` (7767), `tls` (`'plain'`, the
default; `'default'`; or a PEM file whose authorities alone are trusted),
`ownCaDir`, `secret` (the secret's text, `rmp1_…`), `connectTimeout` (5000
ms), `requestTimeout` (10000 ms), `maxMessage`, `partition` (for generated
ids), `nodelay`. Times are in milliseconds.

Both return a promise of a `Client`; `close()` closes the connection.
JavaScript runs on one thread, so any code may use a client, and its
requests may overlap (see [Sending requests](#sending-requests)).

### Browsers

`rata-rmp/browser` is a client for browsers, with the same `request`,
`send`, `recv`, `status`, and `close`:

<!-- example: rmp/examples/js/browser_client.mjs#browser -->
```js
import { Client } from 'rata-rmp/browser';

/** The price of `symbol`, or null if PRICES has none. */
export async function latestPrice(symbol, options = { host: 'prices.example.com', port: 7770 }) {
  const client = await Client.connect(options); // wss:// unless tls: false
  try {
    const reply = await client.request('price', symbol);
    return reply.status === 'ok' ? reply.content.price : null;
  } finally {
    client.close();
  }
}
```

Its options are `url` (such as `wss://host:7770/`), or `host`, `port`, and
`tls` (`true`, the default, for `wss://`; `false` for `ws://`); and
`secret`, `connectTimeout`, `requestTimeout`, `partition`, and `user` (for
generated ids). There is no `connectService`: a page can't read `$RATA`.

- **TLS is the browser's.** It trusts only its own authorities, so install
  the service's `ca.crt` (in `$RATA/work/public`) in the browser or the
  operating system first.
- **Browsers don't say why a connection failed.** An untrusted certificate
  and a service that isn't running both give `connect_failed`.
- **A secret in a page is visible** to whoever uses the page. Secrets work
  (by WebCrypto), but give a page one of its own, and check `req.secret`
  in the service.
- Bundlers pick the browser client for `rata-rmp` too (the `browser`
  export condition); without one, map `rata-rmp/browser` to
  `node_modules/rata-rmp/src/browser.js` with an import map.

The tests run this example under Node, which has `WebSocket` too, against a
server without TLS; no test runs it in a browser.

## Sending requests

([The ideas](../rmp/sending-requests.md).) `request(topic, content, {
ignore })` sends a request and resolves with its reply. Content is any
value `JSON.stringify` accepts; leave it out (or pass `undefined`) to send
none.

<!-- example: rmp/examples/js/prices_client.mjs#price -->
```js
async function showPrice(client, symbol) {
  const reply = await client.request('price', symbol);
  if (reply.status === 'ok') console.log(`${symbol}: ${reply.content.price}`);
  else printIssues(symbol, reply.error);
}

function printIssues(what, issues) {
  for (const i of issues) console.log(`${what}: ${i.level}: ${i.message} (${i.code})`);
}
```

A `Reply` has `status` (`'ok'`, `'warn'`, or `'error'`), `content`
(parsed; `undefined` if there is none), `contentJson` (the text received),
`error` (a list of issues: `level`, `code`, `message`, `detail`), `topic`,
and `id`.

Requests on one connection run concurrently: each `request` gets an id of
its own and resolves when its own reply arrives, in whatever order the
replies come. So several in flight is `Promise.all`:

<!-- example: rmp/examples/js/prices_client.mjs#pipeline -->
```js
/** Several requests in flight at once: each resolves with its own reply. */
async function showPrices(client, symbols) {
  const replies = await Promise.all(symbols.map((s) => client.request('price', s)));
  const prices = replies.map((r, i) => `${symbols[i]} ${r.status === 'ok' ? r.content.price : null}`);
  console.log(prices.join(', '));
}
```

To choose the ids yourself, `send` the requests, then `recv` the replies,
which come back in any order (`recv` never returns a reply a `request` is
waiting for):

<!-- example: rmp/examples/js/prices_client.mjs#send-recv -->
```js
/** The same with ids of your own: send every request, then read the
 * replies, which may come back in any order. */
async function showPricesById(client, symbols) {
  for (const symbol of symbols) client.send('price', { id: symbol, content: symbol });
  const prices = new Map();
  for (const _ of symbols) {
    const reply = await client.recv();
    prices.set(reply.id, reply.status === 'ok' ? reply.content.price : null);
  }
  console.log(symbols.map((s) => `${s} ${prices.get(s)}`).join(', '));
}
```

Anything that keeps a request from getting a reply (no connection, a
wrong secret, a timeout, the service stopping) rejects with `RmpError`,
whose `code` is one of those in [Errors a client sees](../../reference/rmp-errors.md).
Replies with status `warn` or `error` are not rejections: they are
answers. The client's `main`:

<!-- example: rmp/examples/js/prices_client.mjs#main -->
```js
async function main(args) {
  let client;
  try {
    const direct = args.indexOf('--direct');
    client = direct >= 0 ? await connectDirect(Number(args[direct + 1])) : await connect();
    await showPrice(client, 'AAPL');
    await showPrice(client, 'XYZ');
    await setPrice(client, 'AAPL', 250, args.includes('--yes'));
    await showPrices(client, ['AAPL', 'MSFT', 'NVDA']);
    await showPricesById(client, ['AAPL', 'MSFT', 'NVDA']);
    console.log('report:', JSON.stringify((await client.request('report')).content));
    await showStatus(client);
  } catch (e) {
    if (!(e instanceof RmpError)) throw e;
    console.error(`PRICES: ${e.message} (${e.code})`);
    return 1;
  } finally {
    client?.close();
  }
  return 0;
}
```

## Serving topics

([The ideas](../rmp/serving-topics.md).) The service's state, which every
handler shares:

<!-- example: rmp/examples/js/prices_server.mjs#state -->
```js
/** The service's state. Handlers all run on the event loop, one at a
 * time, so they share it without a lock. */
export class Prices {
  table = new Map([['AAPL', 187.5], ['MSFT', 410.25], ['NVDA', 129.0]]);
  changed = performance.now(); // milliseconds, monotonic
}
```

Handlers run one at a time on the event loop, so they need no lock. But a
handler that `await`s lets others run in between: read the state again
after an `await` rather than trusting what it read before.

A `Server` takes options. In the service, they come from `rata install`'s
settings, by name (`Server.optionsForService('PRICES')`, see [Running
under rata](#running-under-rata)); in tests, they are written out.
`server` is the program the `info` topic reports, with its version
(by default, this library's, such as `rata-rmp X.Y.Z (node)`):

<!-- example: rmp/examples/js/prices_server.mjs#server -->
```js
const server = new Server({ ...options, server: 'prices-example 1.0' }); // `server`: what `info` reports as the program
```

`server.topic(name, handler)` registers a handler. It gets a request
(`content`, `contentJson`, `ignore`, `secret`: the name of the secret file
the client proved, or `null`; also `topic`, `id`, and `peer`) and returns
any JSON value, or `undefined`, for an `ok` reply; or a `ServerReply`; or
a promise of either. `ServerReply.error(code, message, detail)` is a
reply with one error; `detail`, optional, is any JSON value, for programs
to read (here, the symbol), and the client sees it as the issue's
`detail`:

<!-- example: rmp/examples/js/prices_server.mjs#price -->
```js
server.topic('price', (req) => {
  const symbol = req.content;
  if (typeof symbol !== 'string') return ServerReply.error('invalid_content', 'send a symbol, such as "AAPL"');
  const price = prices.table.get(symbol);
  if (price === undefined) return ServerReply.error('unknown_symbol', `no price for ${symbol}`, { symbol });
  return { symbol, price };
});
```

A handler that throws, or whose promise rejects, gives a `handler_failed`
reply with the error's message, and the server goes on. `await
server.start()` listens; the server runs on the event loop until `await
server.stop()`.

## Warnings and errors

([The ideas](../rmp/warnings-and-errors.md).) `req.checks()` collects
problems; `finish()` returns `null` if the request may go ahead, or the
`ServerReply` to return: every error, and every warning the client didn't
ignore. `checks.warn(code, message, detail)` and `checks.error(…)` take a
`detail` too, as `ServerReply.error` does.

<!-- example: rmp/examples/js/prices_server.mjs#set -->
```js
server.topic('set', (req) => {
  const { symbol, price } = req.content ?? {};
  const checks = req.checks();
  if (typeof symbol !== 'string' || typeof price !== 'number' || !(price > 0)) {
    checks.error('invalid_content', 'send {"symbol": ..., "price": ...} with a positive price');
    return checks.finish();
  }
  const old = prices.table.get(symbol);
  if (old === undefined) {
    checks.warn('new_symbol', `${symbol} has no price yet`);
  } else if (Math.abs(price - old) / old > 0.1) {
    const pct = Math.round((Math.abs(price - old) / old) * 100);
    checks.warn('big_move', `${symbol} moves ${pct}%, from ${old} to ${price}`);
  }
  const stop = checks.finish();
  if (stop) return stop; // errors, or warnings the client didn't ignore
  prices.table.set(symbol, price);
  prices.changed = performance.now();
  return { symbol, price };
});
```

The client shows the warnings and, if the user agrees, sends the request
again with their codes in `ignore`:

<!-- example: rmp/examples/js/prices_client.mjs#set -->
```js
async function setPrice(client, symbol, price, confirmed) {
  const content = { symbol, price };
  let reply = await client.request('set', content);
  if (reply.status === 'warn') {
    // Not carried out. If the user agrees, send it again, ignoring the warnings.
    printIssues(symbol, reply.error);
    if (!confirmed) return false;
    reply = await client.request('set', content, { ignore: reply.error.map((i) => i.code) });
  }
  if (reply.status !== 'ok') {
    printIssues(symbol, reply.error);
    return false;
  }
  console.log(`${symbol}: set to ${reply.content.price}`);
  return true;
}
```

## Slow work

([The ideas](../rmp/slow-work.md).) One event loop runs every handler, so a
handler that blocks holds up every client of the service. There is no
`slow` flag and no worker pool: a handler that waits for anything returns
a promise (an `async` function), and the server answers other requests,
on this connection and others, while it waits.

<!-- example: rmp/examples/js/prices_server.mjs#report -->
```js
server.topic('report', async () => {
  await sleep(200); // stands for slow work: a database, a file, another service
  const values = [...prices.table.values()];
  const average = values.reduce((a, b) => a + b, 0) / values.length;
  return { count: values.length, average: Math.round(average * 100) / 100 };
});
```

Waiting must be asynchronous: `await` a timer, a file read, or a request
to another service; never a synchronous call such as `readFileSync` or a
long loop. Move CPU-heavy work to a `worker_threads` worker, and await its
answer.

A handler's promise counts toward the connection's `maxInflight` (64)
until it settles; past that, requests get `busy`.

## Status

([The ideas](../rmp/status.md).) `server.status(handler)` registers the
status handler, which takes no arguments and returns a `ServiceStatus`, or
a promise of one. `ServiceStatus.ok`, `.warn`, and `.error` take the
summary and an object of the service's own fields:

<!-- example: rmp/examples/js/prices_server.mjs#status -->
```js
server.status(() => {
  const count = prices.table.size;
  const age = (performance.now() - prices.changed) / 1000;
  const fields = { symbols: count, age_secs: Math.round(age) };
  if (age > STALE_AFTER) return ServiceStatus.warn(`prices stale: no change for ${age.toFixed(0)}s`, fields);
  return ServiceStatus.ok(`${count} prices, changed ${age.toFixed(0)}s ago`, fields);
});
```

A status handler that throws, or returns something else, gives
`handler_failed`.

`client.status()` resolves with the `ServiceStatus` (`level`, `summary`,
`fields`), or rejects with `RmpError`: `unknown_topic` if the service has
no `status` topic, `invalid_status` if its answer has no valid level.

<!-- example: rmp/examples/js/prices_client.mjs#status -->
```js
async function showStatus(client) {
  let st;
  try {
    st = await client.status();
  } catch (e) {
    if (!(e instanceof RmpError && e.code === 'unknown_topic')) throw e;
    console.log('PRICES has no status topic');
    return;
  }
  console.log(`status: ${st.level} ${st.summary} ${JSON.stringify(st.fields)}`);
}
```

## TLS and secrets

([The ideas](../../rmp/tls-and-secrets.md).) By name, both come from `rata
install`'s settings, on both ends. Written out:

- Client: `tls: 'default'` trusts Node's authorities and `ca.crt` in
  `ownCaDir`; `tls: '/path/ca.crt'` trusts only that file's; `tls:
  'plain'` (the default) turns TLS off. `secret` is the secret's text:
  `readSecret(path)` reads the first one in a `.secret` file, the one a
  client proves (see [Connecting](#connecting)).
- Server: `new Server({ tls: { cert, key }, secrets: [[name, text], ...]
  })`, with the certificate chain and key as PEM text or `Buffer`s;
  `name` is what `req.secret` reports. `readSecrets(path)` reads every
  secret in a `.secret` file, so `readSecrets(path).map((t) =>
  ['prices.secret', t])` accepts any of them. `newSecret()` makes a
  secret's text.

## Testing

([The ideas](../rmp/testing.md).) `test_prices.mjs` starts the server in
each test, on a free port with no TLS or secret, and checks each topic
through a client, with `node:test`:

<!-- example: rmp/examples/js/test_prices.mjs#test -->
```js
describe('PRICES', () => {
  let prices, server, client;

  beforeEach(async () => {
    // Port 0: the system picks a free port. No TLS and no secret.
    prices = new Prices();
    server = await makeServer({ service: 'PRICES', listen: ['127.0.0.1:0'] }, prices).start();
    client = await Client.connect({ host: '127.0.0.1', port: server.port() });
  });

  afterEach(async () => {
    client.close();
    await server.stop();
  });

  test('info names the program', async () => {
    const info = (await client.request('info')).content;
    assert.deepEqual([info.service, info.server], ['PRICES', 'prices-example 1.0']);
  });

  test('price', async () => {
    const reply = await client.request('price', 'AAPL');
    assert.equal(reply.status, 'ok');
    assert.deepEqual(reply.content, { symbol: 'AAPL', price: 187.5 });
  });

  test('unknown symbol', async () => {
    const reply = await client.request('price', 'XYZ');
    assert.equal(reply.status, 'error');
    assert.equal(reply.error[0].code, 'unknown_symbol');
    assert.deepEqual(reply.error[0].detail, { symbol: 'XYZ' });
  });

  test('a big move needs confirming', async () => {
    const change = { symbol: 'AAPL', price: 250 };
    let reply = await client.request('set', change);
    assert.deepEqual([reply.status, reply.error.map((i) => i.code)], ['warn', ['big_move']]);
    assert.equal((await client.request('price', 'AAPL')).content.price, 187.5); // unchanged

    reply = await client.request('set', change, { ignore: ['big_move'] });
    assert.equal(reply.status, 'ok');
    assert.equal((await client.request('price', 'AAPL')).content.price, 250);
  });

  test('status', async () => {
    assert.equal((await client.status()).level, 'ok');
    prices.changed = performance.now() - (STALE_AFTER + 1) * 1000;
    const st = await client.status();
    assert.equal(st.level, 'warn');
    assert.match(st.summary, /stale/);
  });
});
```

```sh
cd rmp/examples/js
npm install        # rata-rmp, from ../../js
npm test           # node --test test_prices.mjs
```

`makeServer` builds the server without starting it or reading `$RATA`,
which is what lets the tests run it with their own options and state.

## Running under rata

([The ideas](../rmp/running-under-rata.md).) The program takes its settings
by name, starts the server, and stops it on `rata stop`:

<!-- example: rmp/examples/js/prices_server.mjs#main -->
```js
async function main() {
  const server = makeServer(Server.optionsForService('PRICES')); // settings from $RATA
  await server.start();
  console.log(`PRICES serving on port ${server.port()}`);

  const stop = async () => {
    await server.stop(); // clients get an abort with `shutdown`
  };
  process.once('SIGTERM', stop); // `rata stop` on Unix
  process.once('SIGINT', stop); // Ctrl-C
  if (process.platform === 'win32') process.once('SIGBREAK', stop); // `rata stop` on Windows
}
```

Once the server has stopped, nothing is left on the event loop, and the
process exits.

In `$RATA/core/cfg/service.toml`, with the program copied to
`$RATA/bin`:

```toml
[[service]]
name   = "PRICES"
start  = ["node", "${RATA}/bin/prices_server.mjs"]
port   = 7770
secret = "prices.secret"
```

- `node` must be on `PATH` for rata; or give its full path.
- `rata-rmp` must be where Node looks from `$RATA/bin`: `npm install
  --prefix "$RATA" rata-rmp` puts it in `$RATA/node_modules`.
- Name the file `.mjs`, so Node loads it as a module wherever it is. A
  `.js` file is one only inside a package with `"type": "module"`;
  elsewhere Node guesses from its syntax, and may warn.
- Node runs as started, so the process matches `start` with no `psline`.

Then `rata secret $RATA/core/private/prices.secret`, `rata install`, and
`rata start PRICES`. `rmp test PRICES status` and `rata status -v PRICES`
show its status.

## API summary

| | |
|---|---|
| `Client.connect(opts)`, `Client.connectService(name, { rata })` | Connect directly, or by name from `$RATA` (or `rata`): a promise of a `Client` |
| `client.request(topic, content, { ignore })` | Send; a promise of the `Reply`. Requests may overlap |
| `client.send(topic, { id, content, ignore })`, `client.recv()` | Ids of your own; replies in any order |
| `client.status()` | The service's `ServiceStatus` |
| `client.close()` | Close the connection |
| `Client` from `rata-rmp/browser` | The same calls in a browser; `connect({ url })` or `{ host, port, tls }` |
| `clientOptionsForService(name, rata)` | The options `connectService` uses |
| `new Server(opts)`, `await server.start()`, `await server.stop()`, `server.port(i)` | Run a server |
| `server.topic(name, handler)` | Register a handler: request → value, `ServerReply`, or a promise of either |
| `server.status(handler)` | Register the status handler: `() → ServiceStatus` (or a promise) |
| `{ service, server, listen, tls, secrets, maxMessage, maxInflight, … }`, `Server.optionsForService(name, { rata })` | How to serve |
| `req.content`, `req.contentJson`, `req.ignore`, `req.secret`, `req.checks()` | The request, in a handler |
| `checks.warn(code, msg, detail)`, `checks.error(…)`, `checks.finish()` | Collect problems; `null` or the reply |
| `ServerReply.ok(content)`, `ServerReply.raw(jsonText)`, `ServerReply.error(code, msg, detail)`, `ServerReply.issues([…])` | Replies a handler returns |
| `ServiceStatus.ok/warn/error(summary, fields)` | A status |
| `RmpError` (`code`, `message`) | Every failure a client rejects with |
| `readSecret(path)`, `readSecrets(path)` | The first secret in a `.secret` file (what a client proves), or all of them |
| `newSecret()` | A new secret's text |

<!-- nav -->
[← 45. RMP in Python](python.md) · [Contents](../../README.md) · [47. RMP in Java →](java.md)
<!-- /nav -->
