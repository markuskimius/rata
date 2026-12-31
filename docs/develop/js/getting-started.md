# 62. Getting started with JavaScript

<!-- nav -->
[← 61. RMP in Python](../python/rmp.md) · [Contents](../../README.md) · [63. The install and its services →](install-and-services.md)
<!-- /nav -->

rata-dev for JavaScript is rata's library for Node, part of rata-dev,
rata's libraries for developers, with an RMP client for browsers. On Node
it is a native addon over the Rust code that rata itself runs, so a
program gets the same behavior as rata's own commands. This chapter
installs the library, writes and runs a first program, and sets up a
project. The chapters after it cover what the library offers.

## The library

On Node, the library offers what the [rata crate](../rust/crate.md)
offers Rust programs, as `librata` does for C:

- **A rata install and its services** (`Install`): its folders and its
  `service.toml`, which services are running, and starting, stopping,
  and restarting them, as `rata status`, `rata start`, `rata stop`, and
  `rata restart` do ([The install and its
  services](install-and-services.md)).
- **The monitor and jobs**: the documents `rata mon --json` and `rata job
  --json` print, and starting and stopping jobs, as `rata job` does ([The
  monitor and jobs](monitor-and-jobs.md)).
- **The node in a cluster**: its state, waiting for it to change,
  acknowledging it, reporting a failure, and the node's commands, as
  `rata node`, `rata failover`, and `rata promote` do ([The node in a
  cluster](cluster.md)).
- **REX** (`rex`): evaluating an expression, and rendering a TOML
  template, as `rata install` does ([Evaluating REX](rex.md)). The [rata
  datetime format](../../intro/conventions.md#the-rata-datetime-format)
  too (`datetime`).
- **[RMP](../../rmp/what-is-rmp.md)**, the rata messaging protocol: a
  client and a server, TLS and secrets, connecting to a service by its
  name in a rata install, and the [`status` topic](../../rmp/status.md)
  ([RMP in JavaScript](rmp.md)).

In browsers, `rata-dev/browser` is an RMP client written in plain
JavaScript, since a page can't load native code ([Browsers and
bundlers](#browsers-and-bundlers)).

The package is `rata-dev` on npm. Every failure is a `RataError`, with a
`code` a program can test, a `message` for people, and, for an error in a
file or a text, where it is; RMP's are `RmpError`, a subclass.

## Requirements

- **Node 22 or later**, with npm, which comes with Node, on Linux (x86-64
  and ARM64, with glibc or musl), macOS 11 and later (Intel and Apple
  silicon), or Windows (x86-64 and ARM64). `node --version` shows which
  you have.
- **A browser**, for the browser client: one with `WebSocket` and
  WebCrypto. Browsers offer WebCrypto only on secure pages (`https:`, or
  `http://localhost`), and the client needs it to prove a secret.
- **A rata install**, for programs that work with one, as the first
  program here does, with `RATA` set to its folder (the one `rata init`
  made). The first program needs its monitor, RATA_MONITOR, running.
  [Installing rata](../../intro/installing.md) and [the
  tour](../../intro/tour.md) set one up. Tests that start their own
  server need no install.

## Installing

Make a folder for the project, and install the library into it:

```sh
mkdir monitor-status && cd monitor-status
npm init -y
npm pkg set type=module
npm install rata-dev
```

`npm install` puts the library in `node_modules/rata-dev` and adds it to
`package.json`'s `dependencies`. [The project](#the-project) explains
`type=module`.

**The native library comes with the package.** One package holds the
addon built for each platform Node 22 runs on with rata: Linux on x86-64
and ARM64, for glibc and for musl (Alpine); macOS on Intel and Apple
silicon; and Windows on x86-64 and ARM64. When it is first imported, the
library loads the one for the machine it runs on (`native/rata.<platform>.node`,
such as `rata.linux-x64-gnu.node`). Nothing is downloaded or compiled
when the package is installed, so it installs the same way offline, from
a mirror, or with `--ignore-scripts`. Check it:

```console
$ node -e "import('rata-dev').then((r) => console.log(r.version))"
0.13.1
```

The library is young: before 1.0, any release may change its API. Pin
the version you test with, and read the [changelog](../../../CHANGELOG.md)
before moving to a newer one.

**Upgrading from `rata-rmp`.** Up to 0.0.6, the JavaScript library was
`rata-rmp`, RMP only, in plain JavaScript. Its API lives on in
`rata-dev`; [Upgrading JavaScript programs to
rata-dev](../../upgrading.md#upgrading-javascript-programs-to-rata-dev)
lists what changed.

### From source

On a platform the package has no addon for, importing it fails with an
error that says so. Build the addon from a checkout of the rata
repository: it needs Rust 1.89 or later, and CMake and a C compiler for
the TLS library.

```sh
git clone https://github.com/markuskimius/rata
cd rata/dev/js
npm run build                   # native/rata.<platform>.node, from the Rust code
```

`npm run build:debug` builds faster, for working on the library itself.
To use an addon built elsewhere, set `RATA_DEV_NATIVE` to its path: the
library loads that file instead of its own, whatever its name (cargo's
own `librata_dev_js.so`, `.dylib`, or `rata_dev_js.dll` works too).

Set `RATA` in the shell that runs the program:

```sh
export RATA=/opt/rata            # bash/zsh
$env:RATA = "C:\rata"            # PowerShell
```

## A first program

`monitor_status.mjs` asks a service for its status, by name, and prints
its level and summary:

<!-- example: dev/examples/js/monitor_status.mjs#main -->
```js
import { Client, RmpError } from 'rata-dev';

const name = process.argv[2] ?? 'RATA_MONITOR';

try {
  // Host, port, TLS, and secret: the settings `rata install` wrote for it.
  const client = await Client.connectService(name);
  try {
    const status = await client.status(); // its `status` topic
    console.log(`${name}: ${status.level}  ${status.summary}`);
  } finally {
    client.close();
  }
} catch (e) {
  if (!(e instanceof RmpError)) throw e; // a bug: let Node report it
  console.error(`${name}: ${e.message}`); // the message ends with e.code
  process.exitCode = 1;
}
```

- `Client.connectService(name)` reads the service's settings from the
  install in `$RATA` (its `work/cfg/service.toml`, and its secret from
  `work/private`), as `rata` does, and connects. The program names a
  service; it never names a host, a port, a certificate, or a secret.
  The name matches without regard to case when only one service has it.
- `client.status()` asks the service's [`status`
  topic](../../rmp/status.md) and resolves with a `ServiceStatus`: its
  `level` (`ok`, `warn`, or `error`), its `summary`, and its own `fields`.
- The library reports errors as `RmpError`s, each with a `code`, such as
  `connect_failed` or `invalid_argument`, from [RMP errors a client
  sees](../../reference/rmp-errors.md). Its `message` ends with the code;
  `detail` is the text alone. A `warn` or `error` level is not an error:
  it is the service's answer.
- It exits 0 when the service answered, whatever its level, and 1 if it
  couldn't ask.

Run it, with the monitor running:

```text
$ node monitor_status.mjs
RATA_MONITOR: ok  4 checks ok
$ node monitor_status.mjs RATA_CRON
RATA_CRON: ok  1 job, none running
```

The monitor's status covers the whole install. With RATA_CRON stopped, it
reports an error, and the program still exits 0, since it got an answer:

```text
$ node monitor_status.mjs
RATA_MONITOR: error  RATA_CRON not running
```

A name the install doesn't have exits 1, and so does a service that is
configured but not running:

```text
$ node monitor_status.mjs PRICE
PRICE: unknown service "PRICE" (RMP services: RATA_MONITOR, RATA_CRON, PRICES) (invalid_argument)
$ node monitor_status.mjs RATA_CRON
RATA_CRON: localhost:7768: Connection refused (os error 61) (connect_failed)
```

A monitor that has just started reports `error`, with `no samples
recorded yet`, until it takes its first sample. `rmp test RATA_MONITOR
status` asks the same question from the command line ([Trying services
with rmp test](../../rmp/rmp-test.md)).

The program is in the repository as
[dev/examples/js/monitor_status.mjs](../../../dev/examples/js/monitor_status.mjs),
and the library's tests run it against a service under rata. To run it
from a checkout, with the addon built:

```sh
cd dev/examples/js
npm install                      # rata-dev, from ../../js
node monitor_status.mjs
```

## The project

After the commands in [Installing](#installing), and with the program
saved, the folder holds:

```text
monitor-status/
  package.json
  package-lock.json              exact versions; commit it
  node_modules/rata-dev/         the library; don't commit it
  monitor_status.mjs
```

Its `package.json`, trimmed to what matters here (`npm init` writes
other fields too; `engines` and `scripts` are worth adding):

```json
{
  "name": "monitor-status",
  "type": "module",
  "engines": { "node": ">=22" },
  "scripts": { "test": "node --test" },
  "dependencies": { "rata-dev": "^0.13.1" }
}
```

- **`"type": "module"`** makes the project's `.js` files ES modules, so
  they can `import`. A `.mjs` file is a module wherever it is, which is
  why the examples use `.mjs`; a `.js` file outside such a package is
  CommonJS, or Node guesses from its syntax.
- **The version range.** Before 1.0, npm's `^` doesn't cross the first
  digit that isn't zero (`^0.11.0` accepts 0.11.1 but not 0.12.0), so
  `npm update` takes patch releases but doesn't move to the next minor
  release: run `npm install rata-dev@latest` to upgrade.
- **Where Node finds the library.** Node looks in `node_modules` folders
  from the program's own folder upward, not from the current folder. A
  service that rata runs from `$RATA/bin` needs the library in
  `$RATA/node_modules`; see [Running under rata](rmp.md#running-under-rata).
- **Other machines.** `npm install` on another platform gets the same
  package, with that platform's addon in it; `node_modules` can even be
  copied between machines, as long as the package is the same version.

## ES modules and CommonJS

The package is ES modules only. CommonJS code loads it with a dynamic
`import()`, which works on every Node version; or, on Node 22.12 and
later, with `require('rata-dev')`, which needs no flag there (22.12 prints
an `ExperimentalWarning` the first time; 22.13 and later don't). Earlier,
`require` fails with `ERR_REQUIRE_ESM`.

<!-- example: dev/examples/js/commonjs.cjs#commonjs -->
```js
/** Ask HELLO, on this machine at `port`, for "hello, world". */
async function hello(port) {
  const { Client } = await import('rata-dev'); // a dynamic import() works on every Node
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
    return require('rata-dev');
  } catch (e) {
    if (e.code === 'ERR_REQUIRE_ESM') return null; // Node 22.11 or earlier
    throw e;
  }
}
```

`commonjs.cjs` runs the [first service](rmp.md#a-first-service) of RMP in
JavaScript and asks it this way.

## TypeScript

The package includes its declarations, for Node (`rata-dev`) and for
browsers (`rata-dev/browser`). Install TypeScript and Node's types; the
declarations use Node's `Buffer`, so they need `@types/node`:

```sh
npm install --save-dev typescript @types/node
```

A `tsconfig.json` for a Node project with `"type": "module"`, its sources
in `src`:

```json
{
  "compilerOptions": {
    "module": "nodenext",
    "target": "es2022",
    "strict": true,
    "types": ["node"],
    "rootDir": "src",
    "outDir": "dist"
  },
  "include": ["src"]
}
```

- **`module: nodenext`** also sets `moduleResolution` to `nodenext`,
  which reads the package's `exports`, as Node does. `bundler` works too,
  for code a bundler builds. TypeScript 5's old `node` (`node10`)
  resolution finds the declarations through `types` and `typesVersions`;
  TypeScript 7 no longer has it.
- **`types: ["node"]`**: TypeScript 7 loads no `@types` package unless
  `types` lists it.
- **`"type": "module"`** in `package.json` matters to TypeScript too: it
  compiles a `.ts` file in a CommonJS package as CommonJS, where `import`
  of an ES module and `await` at the top of a file are errors.

`monitor_status.mjs`, copied to `src/monitor_status.ts`, compiles as it
is: `status.level` is a `ServiceLevel`, and `e instanceof RmpError` gives
`e` its type in the `catch`. Build with `npx tsc`, and run `node
dist/monitor_status.js`. Node 22.18 and later can also run a `.ts` file
directly, by stripping its types, without checking them.

The documents (`inst.monDocument()` and the like), a reply's `content`,
and a REX value are whatever JSON they hold, so their type is `any`:
check their shape before you use them.

## Browsers and bundlers

In a browser, import `Client` from `rata-dev/browser`, the browser
client. It has the Node client's `request`, `send`, `recv`, `status`, and
`close`, but no `connectService`, since a page can't read `$RATA`: give
it a `url`, or a `host` and `port`. It offers only RMP: `Install`, `rex`,
and `datetime` need the addon, which only Node loads. [Browsers](rmp.md#browsers)
in RMP in JavaScript shows an example and what differs: TLS, errors, and
secrets.

**With a bundler** (esbuild, webpack, Vite, Rollup), `rata-dev` itself
becomes the browser client in a browser build, through the package's
`browser` export condition. Import `rata-dev/browser` anyway: for
`rata-dev`, TypeScript reads the Node declarations, which list
`connectService` and the rest.

**Without a bundler**, an import map in the page names the file:

```html
<script type="importmap">
  { "imports": { "rata-dev/browser": "/node_modules/rata-dev/lib/browser.js" } }
</script>
```

The browser client imports only `messages.js`, beside it, so serving
those two files of `node_modules/rata-dev/lib` is enough.

## Testing

Node's own test runner, `node:test`, is all the tests need; the library
uses it, and so do its examples. With `"test": "node --test"` in
`package.json`'s `scripts`:

```sh
npm test         # node --test: files such as *.test.js and *.test.mjs, and those in test folders
```

A test that starts its own server, on a free port with no TLS or secret,
needs no rata install and no `RATA`; [Testing](rmp.md#testing) in RMP in
JavaScript shows one. A test of a program that works with an install,
like the first program here, needs one: make a scratch install with
`rata init` in a temporary folder (or write its `work/cfg` files
directly), start what it needs by name, and set `RATA` for the program.
The library's own tests do this for the examples, in
[dev/js/tests/examples.test.js](../../../dev/js/tests/examples.test.js).

## Where next

- [The install and its services](install-and-services.md): an
  install's configuration, and its services' state.
- [The monitor and jobs](monitor-and-jobs.md): the system's health, and
  running jobs.
- [The node in a cluster](cluster.md): the node's state, and following
  it.
- [Evaluating REX](rex.md): expressions and templates in a program.
- [RMP in JavaScript](rmp.md): a first service, then a complete one,
  PRICES, with its clients and tests.
- [RMP in depth](../rmp/prices.md): the ideas behind each part, for
  every language.

<!-- nav -->
[← 61. RMP in Python](../python/rmp.md) · [Contents](../../README.md) · [63. The install and its services →](install-and-services.md)
<!-- /nav -->
