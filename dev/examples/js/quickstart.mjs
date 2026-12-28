// The quick start in docs/develop/js/rmp.md: a service with one topic, and a
// client asking it, in one program.
//
//     node quickstart.mjs [PORT]

const PORT = Number(process.argv[2] ?? 7771);

// [doc: server]
import { Server } from 'rata-dev';

const server = new Server({ service: 'HELLO', listen: [`127.0.0.1:${PORT}`] });

server.topic('hello', (req) => `hello, ${req.content}`);

await server.start(); // serves until server.stop(); handlers run on the event loop
// [/doc]

// [doc: client]
import { Client } from 'rata-dev';

const client = await Client.connect({ host: '127.0.0.1', port: PORT });
const reply = await client.request('hello', 'world');
console.log(reply.status, reply.content); // ok hello, world
client.close();
// [/doc]

await server.stop();
