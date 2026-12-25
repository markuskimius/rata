# rata-rmp

RMP, the rata messaging protocol, for JavaScript: a client and a server for
Node 22 and later, and a client for browsers. No dependencies; TypeScript
declarations included. The protocol is described in
[docs/rmp.md](https://github.com/markuskimius/rata/blob/main/docs/rmp.md).

```sh
npm install rata-rmp
```

## Client (Node)

```js
import { Client } from 'rata-rmp';

// By name, from the rata install in $RATA (host, port, TLS, secret):
const c = await Client.connectService('RATA_MONITOR');
const st = await c.status();                     // see "Status" below
console.log(st.level, st.summary);

// Or directly. Requests run concurrently; each resolves with its own reply.
const d = await Client.connect({ host: 'prod2.example.com', tls: '/path/prod2.crt', secret: 'rmp1_...' });
let r = await d.request('history', { days: 400 });
if (r.status === 'warn') {                       // not carried out: confirm and resend
  r = await d.request('history', { days: 400 }, { ignore: r.error.map((i) => i.code) });
}
d.close();
```

`tls` is `'plain'` (the default), `'default'` (Node's authorities, plus
`ca.crt` in `ownCaDir`), or the path of a PEM file whose authorities alone
are trusted.

- `request(topic, content, { ignore })` sends a request with a generated id
  and resolves with its reply.
- `send(topic, { id, content, ignore })` and `recv()` give you the ids and
  the replies in arrival order.
- A `Reply` has `status` (`'ok'`, `'warn'`, `'error'`), `content` (parsed),
  `contentJson`, `error` (a list of issues), `topic`, and `id`.
- Failures reject with `RmpError`, whose `code` comes from docs/rmp.md, such
  as `connect_failed`, `untrusted_cert`, `auth_invalid`, or `timeout`.

## Server (Node)

```js
import { Server, ServerReply } from 'rata-rmp';

const server = new Server({ service: 'HELLO', listen: ['127.0.0.1:7768'] });

server.topic('hello', (req) => {
  const checks = req.checks();
  if (req.content === undefined) checks.warn('empty', 'no name given');
  return checks.finish() ?? `hello, ${req.content}`;   // any JSON value, or a ServerReply
});

server.topic('report', async (req) => {               // a Promise counts toward max_inflight
  return await buildReport(req.content);
});

await server.start();
```

`Server.optionsForService('NAME')` takes a service's listen addresses, TLS,
secrets, and limits from the rata install in `$RATA`. A handler that throws
(or rejects) gets a `handler_failed` reply. A server with TLS also accepts
plain connections, but only from this machine.

## Status

By a rata convention (not a built-in topic), a service's `status` topic
returns an object with `level` (`'ok'`, `'warn'`, or `'error'`: how the
service judges its own health) and a one-line `summary`, next to fields of
its own. rata-monitor asks every local service with a port for it, so
answering it is how a service reports its health
([docs/rmp.md](https://github.com/markuskimius/rata/blob/main/docs/rmp.md#the-status-topic)).

```js
import { ServiceStatus } from 'rata-rmp';

server.status(() =>                              // may also return a Promise
  lagMs() > 3000
    ? ServiceStatus.warn(`price feed ${Math.floor(lagMs() / 1000)}s behind`, { lag_ms: lagMs() })
    : ServiceStatus.ok('price feed current'));

const st = await client.status();                // { level, summary, fields }
```

`ServiceStatus.ok`, `.warn`, and `.error` take the summary and an object of
the service's own fields (`level` and `summary` among them are ignored);
line breaks in a summary become spaces. A status handler that throws, or
returns something other than a `ServiceStatus`, gives a `handler_failed`
reply. `client.status()` rejects with `RmpError`: `unknown_topic` when the
service offers no `status`, `invalid_status` when its answer has no valid
`level`. The browser client has `status()` too.

## Browsers

```js
import { Client } from 'rata-rmp/browser';

const c = await Client.connect({ host: 'prod2.example.com', port: 7767 });   // wss://
console.log((await c.request('status')).content);
```

The browser does TLS itself, with its own trusted authorities: install the
service's `ca.crt` in the browser or the operating system first. Browsers
don't say why a connection failed, so an untrusted certificate shows up as
`connect_failed`. Secrets work (WebCrypto), but a secret in a web page is
visible to whoever uses it.

## Tests

```sh
cargo build                     # the rata and rmp binaries, from the repository root
cd rmp/js && npm test
```

The tests run the conformance suite against a Node server, run both clients
against `rmp conformance-server`, and use scratch installs made by
`rata init` for TLS and `connectService`.
