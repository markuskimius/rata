# 67. RMP in JavaScript

<!-- nav -->
[← 66. Evaluating REX](rex.md) · [Contents](../../README.md) · [68. Getting started with Java →](../java/getting-started.md)
<!-- /nav -->

RMP is one of the features of `rata-dev`, rata's library for JavaScript:
it has a client and a server for Node, on rata's own implementation, and
a client for browsers. [Getting started with
JavaScript](getting-started.md) covers installing it, setting up a
project, TypeScript, and bundlers. This chapter builds
the PRICES example service and its clients; the chapters of [RMP in
depth](../rmp/prices.md) explain the ideas behind each section, and each
section here links to its chapter there.

The complete programs are in [dev/examples/js](../../../dev/examples/js):
`prices_server.mjs`, `prices_client.mjs`, `browser_client.mjs`, and
`test_prices.mjs` (and `quickstart.mjs`, `commonjs.cjs`, and
`monitor_status.mjs`).

## A first service

A service with one topic, run by hand:

<!-- example: dev/examples/js/quickstart.mjs#server -->
```js
import { Server } from 'rata-dev';

const server = new Server({ service: 'HELLO', listen: [`127.0.0.1:${PORT}`] });

server.topic('hello', (req) => `hello, ${req.content}`);

await server.start(); // serves until server.stop(); handlers run on the event loop
```

And a client for it:

<!-- example: dev/examples/js/quickstart.mjs#client -->
```js
import { Client } from 'rata-dev';

const client = await Client.connect({ host: '127.0.0.1', port: PORT });
const reply = await client.request('hello', 'world');
console.log(reply.status, reply.content); // ok hello, world
client.close();
```

The rest of this chapter builds something closer to a real service.

## Connecting

([The ideas](../rmp/connecting.md).) By name, with the settings `rata
install` wrote for PRICES:

<!-- example: dev/examples/js/prices_client.mjs#connect -->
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

<!-- example: dev/examples/js/prices_client.mjs#connect-direct -->
```js
/** The same connection, with the options written out. */
function connectDirect(port) {
  const rata = process.env.RATA;
  return Client.connect({
    host: 'localhost',
    port,
    tls: 'default', // the system's authorities, plus ca.crt in ownCaDir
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

`tls: 'default'` trusts the operating system's authorities (its trust
store, as rata's own commands do), plus `ca.crt` in `ownCaDir`, this
install's own authority. Loading the system's authorities takes a while
(about a tenth of a second), so the library keeps them, per file, while
the file is unchanged.

Both return a promise of a `Client`; connecting runs on Node's thread
pool, so the event loop goes on meanwhile. `close()` closes the
connection: requests still waiting reject with `closed`, as does every
later call. What was sent before it still goes out first (it waits for
that, and for the service to close its side, at most 2 seconds in all).
JavaScript runs on one thread, so any code may use a client,
and its requests may overlap (see [Sending requests](#sending-requests)).
A thread of rata's reads and writes the connection and hands each reply
to the event loop; a client that is still open keeps Node running, so close it
when done.

### Browsers

`rata-dev/browser` is a client for browsers, in plain JavaScript (a
page can't load the addon), with the same `request`,
`send`, `recv`, `status`, and `close`:

<!-- example: dev/examples/js/browser_client.mjs#browser -->
```js
import { Client } from 'rata-dev/browser';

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
- Bundlers pick the browser client for `rata-dev` too (the `browser`
  export condition); without one, map `rata-dev/browser` to
  `node_modules/rata-dev/lib/browser.js` with an import map.

The tests run this example under Node, which has `WebSocket` too, against a
server without TLS; no test runs it in a browser.

## Sending requests

([The ideas](../rmp/sending-requests.md).) `request(topic, content, {
ignore })` sends a request and resolves with its reply. Content is any
value `JSON.stringify` accepts; leave it out (or pass `undefined`) to send
none.

<!-- example: dev/examples/js/prices_client.mjs#price -->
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
replies come. Sending only queues the message (the client's thread
writes it, in order), so a service that is slow to read never blocks the event
loop. So several in flight is `Promise.all`:

<!-- example: dev/examples/js/prices_client.mjs#pipeline -->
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

<!-- example: dev/examples/js/prices_client.mjs#send-recv -->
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
whose `code` is one of those in [Errors a client sees](../../reference/rmp-errors.md);
its `message` ends with the code, and `detail` is the text alone. A
request that times out (`timeout`) leaves the connection open, and its
reply, if it comes later, is dropped.
Replies with status `warn` or `error` are not rejections: they are
answers. The client's `main`:

<!-- example: dev/examples/js/prices_client.mjs#main -->
```js
async function main(args) {
  let client;
  try {
    const direct = args.indexOf('--direct');
    client = direct >= 0 ? await connectDirect(Number(args[direct + 1])) : await connect();
    showNode(client);
    await showPrice(client, 'AAPL');
    await showPrice(client, 'XYZ');
    await setPrice(client, 'AAPL', 250, args.includes('--yes'));
    await showPrices(client, ['AAPL', 'MSFT', 'NVDA']);
    await showPricesById(client, ['AAPL', 'MSFT', 'NVDA']);
    console.log('report:', JSON.stringify((await client.request('report')).content));
    await showStatus(client);
  } catch (e) {
    if (!(e instanceof RmpError)) throw e;
    console.error(`PRICES: ${e.message}`); // the message ends with e.code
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

<!-- example: dev/examples/js/prices_server.mjs#state -->
```js
/** The service's state. Handlers all run on the event loop, one at a
 * time, so they share it without a lock. */
export class Prices {
  table = new Map([['AAPL', 187.5], ['MSFT', 410.25], ['NVDA', 129.0]]);
  changed = performance.now(); // milliseconds, monotonic
}
```

A thread of rata's does the server's network work: it accepts
connections, does TLS, reads requests, and writes replies. It hands each
request to the event loop, where its handler runs. Handlers run one at a
time on the event loop, so they need no lock. But a handler that
`await`s lets others run in between: read the state again after an
`await` rather than trusting what it read before.

A `Server` takes options. In the service, they come from `rata install`'s
settings, by name (`Server.optionsForService('PRICES')`, see [Running
under rata](#running-under-rata)); in tests, they are written out.
`server` is the program the `info` topic reports, with its version
(by default, this library's, such as `rata-dev X.Y.Z (node)`):

<!-- example: dev/examples/js/prices_server.mjs#server -->
```js
const server = new Server({ ...options, server: 'prices-example 1.0' }); // `server`: what `info` reports as the program
```

`server.topic(name, handler)` registers a handler. It gets a request
(`content`, `contentJson`, `ignore`, `secret`: the name of the secret file
the client proved, or `null`; also `topic`, `id`, and `peer`, the
client's address, such as `'127.0.0.1:51234'`) and returns
any JSON value, or `undefined`, for an `ok` reply; or a `ServerReply`; or
a promise of either. `ServerReply.error(code, message, detail)` is a
reply with one error; `detail`, optional, is any JSON value, for programs
to read (here, the symbol), and the client sees it as the issue's
`detail`:

<!-- example: dev/examples/js/prices_server.mjs#price -->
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
reply with the error's message, and the server goes on; so does content
`JSON.stringify` can't write, and `ServerReply.raw` text that isn't JSON.
`await server.start()` listens, and rejects with `connect_failed` if an
address is taken; the server runs until `await server.stop()`.
`server.port(i)` is the port of listen address `i`, and
`server.addresses` lists every address with its port, which matters with
port 0.

## Warnings and errors

([The ideas](../rmp/warnings-and-errors.md).) `req.checks()` collects
problems; `finish()` returns `null` if the request may go ahead, or the
`ServerReply` to return: every error, and every warning the client didn't
ignore. `checks.warn(code, message, detail)` and `checks.error(…)` take a
`detail` too, as `ServerReply.error` does.

<!-- example: dev/examples/js/prices_server.mjs#set -->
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

<!-- example: dev/examples/js/prices_client.mjs#set -->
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
on this connection and others, while it waits. (The network work is on
rata's own thread either way, so a busy event loop delays answers but
never stops the server reading.)

<!-- example: dev/examples/js/prices_server.mjs#report -->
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

Every request counts toward its connection's `maxInflight` (64) from
when rata's thread hands it to the event loop until it is answered: while
it waits for the event loop, and while its handler's promise is
unsettled. Past that, rata's thread answers `busy` itself, and the
handler never sees the request. So a slow event loop, or a client that
sends far faster than the handlers answer, never piles up requests
without limit; a client that sends many at once should send at most
`maxInflight` before reading replies. Other connections have counts of
their own.

## Status

([The ideas](../rmp/status.md).) `server.status(handler)` registers the
status handler, which takes no arguments and returns a `ServiceStatus`, or
a promise of one. `ServiceStatus.ok`, `.warn`, and `.error` take the
summary and an object of the service's own fields:

<!-- example: dev/examples/js/prices_server.mjs#status -->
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

<!-- example: dev/examples/js/prices_client.mjs#status -->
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

- Client: `tls: 'default'` trusts the operating system's authorities
  and `ca.crt` in `ownCaDir`; `tls: '/path/ca.crt'` trusts only that file's; `tls:
  'plain'` (the default) turns TLS off. `secret` is the secret's text:
  `readSecret(path)` reads the first one in a `.secret` file, the one a
  client proves (see [Connecting](#connecting)).
- Server: `new Server({ tls: { cert, key }, secrets: [[name, text], ...]
  })`, with the certificate chain and key as PEM text or `Buffer`s;
  `name` is what `req.secret` reports. The PEM text is checked when the
  server starts: a certificate or key that isn't valid rejects with
  `invalid_argument`. `readSecrets(path)` reads every
  secret in a `.secret` file, so `readSecrets(path).map((t) =>
  ['prices.secret', t])` accepts any of them. `newSecret()` makes a
  secret's text.

## Testing

([The ideas](../rmp/testing.md).) `test_prices.mjs` starts the server in
each test, on a free port with no TLS or secret, and checks each topic
through a client, with `node:test`:

<!-- example: dev/examples/js/test_prices.mjs#test -->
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
cd dev/examples/js
npm install        # rata-dev, from ../../js
npm test           # node --test test_prices.mjs
```

`makeServer` builds the server without starting it or reading `$RATA`,
which is what lets the tests run it with their own options and state.

## Running under rata

([The ideas](../rmp/running-under-rata.md).) The program takes its settings
by name, starts the server, and stops it on `rata stop`:

<!-- example: dev/examples/js/prices_server.mjs#main -->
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

`Server.optionsForService('PRICES')` gives an object to read or change
(`service`, `listen`, `tls`, `secrets`, and the limits), and the server
started with it, or with a copy such as `{ ...options, server: '…' }`,
picks up new TLS settings and secrets from its next connection after
`rata install`, without a restart. Replace `tls` or `secrets` and it uses
yours instead, as given.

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
- `rata-dev` must be where Node looks from `$RATA/bin`: `npm install
  --prefix "$RATA" rata-dev` puts it in `$RATA/node_modules`.
- Name the file `.mjs`, so Node loads it as a module wherever it is. A
  `.js` file is one only inside a package with `"type": "module"`;
  elsewhere Node guesses from its syntax, and may warn.
- Node runs as started, so the process matches `start` with no `psline`.

Then `rata secret $RATA/core/private/prices.secret`, `rata install`, and
`rata start PRICES`. `rmp test PRICES status` and `rata status -v PRICES`
show its status.

## In a cluster

([The ideas](../rmp/following-the-primary.md).) In a
[cluster](../../design/cluster.md), a client connected by name to a
service with a `run_in`, such as PRICES with `run_in = ["primary"]`,
follows the primary: `clientOptionsForService` sets `want` to
`'primary'`, lists the service's other nodes in `alternates`, and sets
`reconnectTimeout`. `Client.connect` tries each place until one says it
is PRIMARY, and `client.node` says which answered:

<!-- example: dev/examples/js/prices_client.mjs#node -->
```js
/** Which node's copy of PRICES answers, in a cluster. */
function showNode(client) {
  const n = client.node;
  if (n) console.log(`PRICES on ${n.node} (${n.state}, epoch ${n.epoch})`);
  else console.log("PRICES isn't in a cluster");
}
```

`client.node` is `{ cluster, node, state, epoch, primary }` as of the
connection, or null when the service isn't in a cluster. A client that
follows the primary (`client.follows`) connects again by itself when its
connection ends, or a reply says `not_primary`: requests in flight
reject, and are never sent again, and new ones wait up to
`reconnectTimeout` milliseconds (then `no_primary`), or their own
`requestTimeout`, whichever comes first. Options written out take the
same fields: `want` (`'primary'`, `'local'` for this place's copy only,
whatever its state, or `'any'`), `alternates` (`[{ host, port }]`, tried
in order after `host` and `port`), and `reconnectTimeout` (null for no
reconnecting).

A server started with `Server.optionsForService` in a cluster install
follows its node's state, reports it to clients, and refuses those that
want the primary while its node isn't. A topic that only the primary may
serve says so with `server.primaryOnly`, after `server.topic`:

<!-- example: dev/examples/js/prices_server.mjs#primary-only -->
```js
// In a cluster, only the primary's copy changes prices: on any other
// node, `set` answers `not_primary`, and a client that follows the
// primary connects to it. Outside a cluster, this changes nothing.
server.primaryOnly('set');
```

A program can also read the node's state itself, and wait for it to
change: [The node in a cluster](cluster.md).

## API summary

| | |
|---|---|
| `Client.connect(opts)`, `Client.connectService(name, { rata })` | Connect directly, or by name from `$RATA` (or `rata`): a promise of a `Client` |
| `client.request(topic, content, { ignore })` | Send; a promise of the `Reply`. Requests may overlap |
| `client.send(topic, { id, content, ignore })`, `client.recv()` | Ids of your own; replies in any order |
| `client.status()` | The service's `ServiceStatus` |
| `client.close()` | Close the connection; waiting requests reject with `closed` |
| `Client` from `rata-dev/browser` | The same calls in a browser; `connect({ url })` or `{ host, port, tls }` |
| `clientOptionsForService(name, rata)` | The options `connectService` uses |
| `{ want, alternates, reconnectTimeout }`; `client.node`, `client.follows` | In a cluster: which node's copy, where else it is, reconnecting; which node answered |
| `new Server(opts)`, `await server.start()`, `await server.stop()`, `server.port(i)`, `server.addresses` | Run a server |
| `server.topic(name, handler)` | Register a handler: request → value, `ServerReply`, or a promise of either |
| `server.status(handler)` | Register the status handler: `() → ServiceStatus` (or a promise) |
| `server.primaryOnly(name)` | In a cluster: a topic only the primary serves (elsewhere `not_primary`) |
| `{ service, server, listen, tls, secrets, maxMessage, maxInflight, handshakeTimeout, ping, busyPoll }`, `Server.optionsForService(name, { rata })` | How to serve |
| `req.content`, `req.contentJson`, `req.ignore`, `req.secret`, `req.peer`, `req.checks()` | The request, in a handler |
| `checks.warn(code, msg, detail)`, `checks.error(…)`, `checks.finish()` | Collect problems; `null` or the reply |
| `ServerReply.ok(content)`, `ServerReply.raw(jsonText)`, `ServerReply.error(code, msg, detail)`, `ServerReply.issues([…])` | Replies a handler returns |
| `ServiceStatus.ok/warn/error(summary, fields)` | A status |
| `RmpError` (`code`, `message`, `detail`), a `RataError` | Every failure a client rejects with |
| `readSecret(path)`, `readSecrets(path)` | The first secret in a `.secret` file (what a client proves), or all of them |
| `newSecret()`, `proof(secret, nonce)` | A new secret's text; the proof a client sends |
| `IdGen`, `splitId(id)` | Request ids: make them as the client does, or read one |
| `defaultServerName()` | What `info` reports as `server` by default |

<!-- nav -->
[← 66. Evaluating REX](rex.md) · [Contents](../../README.md) · [68. Getting started with Java →](../java/getting-started.md)
<!-- /nav -->
