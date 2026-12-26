// rata-rmp from CommonJS: the "CommonJS" section of docs/develop/languages/js.md.
// Runs the quick start's HELLO service and client, loading the package
// with import(), and with require() where Node can.
//
//     node commonjs.cjs [PORT]

const PORT = Number(process.argv[2] ?? 7771);

// [doc: commonjs]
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
// [/doc]

async function main() {
  const { Server } = await import('rata-rmp');
  const server = new Server({ service: 'HELLO', listen: [`127.0.0.1:${PORT}`] });
  server.topic('hello', (req) => `hello, ${req.content}`);
  await server.start();
  try {
    console.log(await hello(PORT));
    const rmp = load();
    console.log(rmp ? `require: ${rmp.Server === Server}` : 'require: not on this Node');
  } finally {
    await server.stop();
  }
}

main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
