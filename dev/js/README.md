# rata-dev

rata's library for Node 22 and later, part of rata-dev, rata's libraries
for developers, with an RMP client for browsers. On Node it is a native
addon over the Rust code that rata itself runs, so a program gets the same
behavior as rata's own commands:

- **A rata install and its services** (`Install`): its configuration,
  which services are running, and starting, stopping, and restarting them,
  as `rata status`, `rata start`, `rata stop`, and `rata restart` do.
- **The monitor and jobs**: the documents `rata mon --json` and `rata job
  --json` print, and starting and stopping jobs, as `rata job` does.
- **The node in a cluster**: its state, waiting for it to change,
  acknowledging it, reporting a failure, and the node's commands, as `rata
  node`, `rata failover`, and `rata promote` do.
- **REX** (`rex`): evaluating an expression, and rendering a TOML template,
  as `rata install` does; and the rata datetime format (`datetime`).
- **RMP**, the rata messaging protocol: a client and a server, TLS and
  secrets, connecting to a service by its name in a rata install (in a
  cluster, to the primary's copy, followed across failovers), and the
  `status` topic. In browsers, `rata-dev/browser` is an RMP client in plain
  JavaScript.

```sh
npm install rata-dev
```

The package holds the native library for Linux (x86-64 and ARM64, glibc
and musl), macOS (Intel and Apple silicon), and Windows (x86-64 and ARM64),
and loads the one for the machine it runs on; nothing is downloaded or
compiled when it is installed. It is ES modules with TypeScript
declarations; from CommonJS, use `await import('rata-dev')`, or, on Node
22.12 and later, `require('rata-dev')`.

## Quick start

```js
import { Client, Server } from 'rata-dev';

const server = new Server({ service: 'HELLO', listen: ['127.0.0.1:7771'] });
server.topic('hello', (req) => `hello, ${req.content}`);
await server.start();

const client = await Client.connect({ host: '127.0.0.1', port: 7771 });
const reply = await client.request('hello', 'world');
console.log(reply.status, reply.content); // ok hello, world
client.close();

await server.stop();
```

With a rata install in `$RATA`:

```js
import { Install } from 'rata-dev';

const inst = Install.open();
for (const st of await inst.status()) console.log(st.name, st.state);
console.log(await inst.monLevel(), (await inst.monDocument()).summary);
```

## Documentation

- [Getting started with JavaScript](https://github.com/markuskimius/rata/blob/main/docs/develop/js/getting-started.md):
  installing, a project, a first program; then [The install and its
  services](https://github.com/markuskimius/rata/blob/main/docs/develop/js/install-and-services.md),
  [The monitor and jobs](https://github.com/markuskimius/rata/blob/main/docs/develop/js/monitor-and-jobs.md),
  [The node in a cluster](https://github.com/markuskimius/rata/blob/main/docs/develop/js/cluster.md),
  [Evaluating REX](https://github.com/markuskimius/rata/blob/main/docs/develop/js/rex.md), and
  [RMP in JavaScript](https://github.com/markuskimius/rata/blob/main/docs/develop/js/rmp.md), each with
  an API summary.
- [The rata book](https://github.com/markuskimius/rata/blob/main/docs/README.md): rata itself, REX, and RMP, with a glossary and an index.

## Building and testing

Building needs Rust 1.89 or later (and, for the TLS library, CMake and a
C compiler). From the repository root:

```sh
(cd dev/js && npm run build)          # the native library, into dev/js/native (build:debug is quicker)
cargo build --bin rata --bin rmp --bin rata-cron --bin rata-monitor --example testsvc
(cd dev/js && npm test)
```

The tests run the RMP conformance suite against a Node server, run the
clients against `rmp conformance-server`, start and stop services and jobs
in scratch installs, and run the examples in `dev/examples/js`, which the
book shows. `npm run typecheck` (with `typescript` and `@types/node`
installed) checks the declarations. In `dev/js`, `cargo fmt --check` and
`cargo clippy --all-targets -- -D warnings` check the addon's code.
