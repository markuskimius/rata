// The first program of docs/develop/js/getting-started.md: ask a service of
// the rata install in $RATA for its status, by name, and print its level
// and summary. Exits 0 when the service answered, and 1 if it couldn't
// ask.
//
//     node monitor_status.mjs [SERVICE]      (default RATA_MONITOR)

// [doc: main]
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
// [/doc]
