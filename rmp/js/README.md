# rata-rmp

RMP, the rata messaging protocol, for JavaScript: a client and a server for
Node 22 and later, and a client for browsers. No dependencies; TypeScript
declarations included.
[Getting started with JavaScript](https://github.com/markuskimius/rata/blob/main/docs/develop/js/getting-started.md)
walks through a complete example service and its clients; the protocol is
described in [the RMP book](https://github.com/markuskimius/rata/blob/main/docs/rmp/README.md).

```sh
npm install rata-rmp
```

The package is ES modules only. From CommonJS, use `await
import('rata-rmp')`, or, on Node 22.12 and later, `require('rata-rmp')`
(no flag needed; 22.12 prints an `ExperimentalWarning`, later versions
don't).

## Quick start

```js
import { Client, Server } from 'rata-rmp';

const server = new Server({ service: 'HELLO', listen: ['127.0.0.1:7771'] });
server.topic('hello', (req) => `hello, ${req.content}`);
await server.start();

const client = await Client.connect({ host: '127.0.0.1', port: 7771 });
const reply = await client.request('hello', 'world');
console.log(reply.status, reply.content); // ok hello, world
client.close();

await server.stop();
```

In a rata install, clients and servers take their settings by name from
`$RATA` (`Client.connectService('PRICES')`,
`Server.optionsForService('PRICES')`): host, port, TLS, and secrets.
To write the options out instead, `readSecret(path)` reads the secret a
client proves from a `.secret` file.

In browsers, `import { Client } from 'rata-rmp/browser'`. The browser does
TLS with its own trusted authorities, so install the service's `ca.crt` in
the browser or the operating system first.

## Documentation

- [Getting started with JavaScript](https://github.com/markuskimius/rata/blob/main/docs/develop/js/getting-started.md): installing, a project, a first program; then [RMP in JavaScript](https://github.com/markuskimius/rata/blob/main/docs/develop/js/rmp.md): connecting, sending requests,
  serving topics, warnings and `ignore`, slow handlers, the `status`
  topic, TLS and secrets, browsers, testing, running under rata, and an
  API summary, with a complete example service.
- [The RMP book](https://github.com/markuskimius/rata/blob/main/docs/rmp/README.md): the ideas, for every language, with a glossary and an index.
- [The protocol](https://github.com/markuskimius/rata/blob/main/docs/reference/rmp-protocol.md): the wire format.

## Tests

```sh
cargo build                     # the rata and rmp binaries, from the repository root
cd rmp/js && npm test
```

The tests run the conformance suite against a Node server, run both clients
against `rmp conformance-server`, and use scratch installs made by
`rata init` for TLS and `connectService`. They also run the examples in
`rmp/examples/js`, which the guide shows: their own tests, and the PRICES
service started by `rata start`, with its clients run against it.
