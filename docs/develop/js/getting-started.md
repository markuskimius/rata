# 42. Getting started with JavaScript

<!-- nav -->
[← 41. RMP in Python](../python/rmp.md) · [Contents](../../README.md) · [43. RMP in JavaScript →](rmp.md)
<!-- /nav -->

`rata-rmp` is rata's library for JavaScript. Today it offers RMP: a
client and a server for Node, and a client for browsers. A later release
will offer more of rata, under a new name.

This chapter sets up a project, installs the library, and runs a first
program: one that asks a service of your rata install for its status.
[RMP in JavaScript](rmp.md) then covers writing services and clients.

## Requirements

- **Node 22 or later**, with npm, which comes with Node. `node --version`
  shows which you have.
- **A browser**, for the browser client: one with `WebSocket` and
  WebCrypto. Browsers offer WebCrypto only on secure pages (`https:`, or
  `http://localhost`), and the client needs it to prove a secret.
- **A rata install**, with `RATA` set to its folder (the one `rata init`
  made), to connect to services by name. The first program needs its
  monitor, RATA_MONITOR, running. [A tour of rata](../../intro/tour.md)
  sets one up.

The library has no dependencies and no build step. TypeScript is
optional: the declarations come with it.

## Installing

Make a folder for the project, and install the library into it:

```sh
mkdir monitor-status && cd monitor-status
npm init -y
npm pkg set type=module
npm install rata-rmp
```

`npm install` puts the library in `node_modules/rata-rmp` and adds it to
`package.json`'s `dependencies`. [The project](#the-project) explains
`type=module`.

Set `RATA` in the shell that runs the program:

```sh
export RATA=/opt/rata            # bash/zsh
$env:RATA = "C:\rata"            # PowerShell
```

## A first program

`monitor_status.mjs` asks a service for its status, by name, and prints
its level and summary:

<!-- example: rmp/examples/js/monitor_status.mjs#main -->
```js
import { Client, RmpError } from 'rata-rmp';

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

- `Client.connectService(name)` reads the service's settings from
  `$RATA/work/cfg/rmp.json`, which `rata install` writes, and its secret
  from `$RATA/work/private`. The program names a service; it never names a
  host, a port, a certificate, or a secret. The name matches without
  regard to case when only one service has it.
- `client.status()` asks the service's [`status`
  topic](../../rmp/status.md) and resolves with a `ServiceStatus`: its
  `level` (`ok`, `warn`, or `error`), its `summary`, and its own `fields`.
- The library reports errors as `RmpError`s, each with a `code`, such as
  `connect_failed` or `invalid_argument`.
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

A name the install doesn't have, or no `RATA`, exits 1:

```text
$ node monitor_status.mjs PRICE
PRICE: no RMP service 'PRICE' in /opt/rata (configured: RATA_CRON, RATA_MONITOR) (invalid_argument)
$ RATA= node monitor_status.mjs
RATA_MONITOR: RATA is not set (invalid_argument)
```

A service that is configured but not running gives `connect_failed`. A
monitor that has just started reports `error`, with `no samples recorded
yet`, until it takes its first sample.

The program is in the repository as
[rmp/examples/js/monitor_status.mjs](../../../rmp/examples/js/monitor_status.mjs).
To run it from a checkout:

```sh
cd rmp/examples/js
npm install                      # rata-rmp, from ../../js
node monitor_status.mjs
```

## The project

After the commands in [Installing](#installing), and with the program
saved, the folder holds:

```text
monitor-status/
  package.json
  package-lock.json              exact versions; commit it
  node_modules/rata-rmp/         the library; don't commit it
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
  "dependencies": { "rata-rmp": "^0.0.6" }
}
```

- **`"type": "module"`** makes the project's `.js` files ES modules, so
  they can `import`. A `.mjs` file is a module wherever it is, which is
  why the examples use `.mjs`; a `.js` file outside such a package is
  CommonJS, or Node guesses from its syntax.
- **The version range.** Before 1.0, npm's `^0.0.6` accepts only 0.0.6
  itself, so `npm update` doesn't move to the next release: run `npm
  install rata-rmp@latest` to upgrade.
- **Where Node finds the library.** Node looks in `node_modules` folders
  from the program's own folder upward, not from the current folder. A
  service that rata runs from `$RATA/bin` needs the library in
  `$RATA/node_modules`; see [Running under rata](rmp.md#running-under-rata).

## ES modules and CommonJS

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

`commonjs.cjs` runs the [first service](rmp.md#a-first-service) of RMP in
JavaScript and asks it this way.

## TypeScript

The package includes its declarations, for Node (`rata-rmp`) and for
browsers (`rata-rmp/browser`). Install TypeScript and Node's types; the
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

## Browsers and bundlers

In a browser, import `Client` from `rata-rmp/browser`, the browser
client. It has the Node client's `request`, `send`, `recv`, `status`, and
`close`, but no `connectService`, since a page can't read `$RATA`: give
it a `url`, or a `host` and `port`. [Browsers](rmp.md#browsers) in RMP in
JavaScript shows an example and what differs: TLS, errors, and secrets.

**With a bundler** (esbuild, webpack, Vite, Rollup), `rata-rmp` itself
becomes the browser client in a browser build, through the package's
`browser` export condition. Import `rata-rmp/browser` anyway: for
`rata-rmp`, TypeScript reads the Node declarations, which list
`connectService`.

**Without a bundler**, an import map in the page names the file:

```html
<script type="importmap">
  { "imports": { "rata-rmp/browser": "/node_modules/rata-rmp/src/browser.js" } }
</script>
```

The browser client imports only `messages.js`, beside it, so serving
`node_modules/rata-rmp/src` is enough.

## Testing

Node's own test runner, `node:test`, is all the tests need; the library
uses it, and so do its examples. With `"test": "node --test"` in
`package.json`'s `scripts`:

```sh
npm test         # node --test: files such as *.test.js and *.test.mjs, and those in test folders
```

[Testing](rmp.md#testing) in RMP in JavaScript tests a service by
starting it in each test on a free port, with no TLS and no secret, so
tests need no rata install. A test that runs a program against a real
install, as the repository's tests run `monitor_status.mjs` against a
service in a scratch install, needs `RATA` set for the program.

## Where next

- [RMP in JavaScript](rmp.md): a first service, then a complete one,
  PRICES, with its clients and tests.
- [Developing with rata](../overview.md): what each language's library
  offers.
- [What is RMP?](../../rmp/what-is-rmp.md): the protocol's ideas.

<!-- nav -->
[← 41. RMP in Python](../python/rmp.md) · [Contents](../../README.md) · [43. RMP in JavaScript →](rmp.md)
<!-- /nav -->
