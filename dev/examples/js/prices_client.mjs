// Ask the example PRICES service for prices, change one, and read its status.
//
// docs/develop/js/rmp.md walks through it. RATA must name the rata install that
// runs PRICES.
//
//     node prices_client.mjs                # connect by name, from $RATA
//     node prices_client.mjs --yes          # also confirm warnings
//     node prices_client.mjs --direct PORT  # build the options by hand

import { join } from 'node:path';
import { Client, RmpError, readSecret } from 'rata-dev';

// [doc: connect]
/** Connect to PRICES with its settings from the rata install in $RATA:
 * host, port, TLS, and the secret to prove. */
function connect() {
  return Client.connectService('PRICES');
}
// [/doc]

// [doc: connect-direct]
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
// [/doc]

// [doc: price]
async function showPrice(client, symbol) {
  const reply = await client.request('price', symbol);
  if (reply.status === 'ok') console.log(`${symbol}: ${reply.content.price}`);
  else printIssues(symbol, reply.error);
}

function printIssues(what, issues) {
  for (const i of issues) console.log(`${what}: ${i.level}: ${i.message} (${i.code})`);
}
// [/doc]

// [doc: set]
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
// [/doc]

// [doc: pipeline]
/** Several requests in flight at once: each resolves with its own reply. */
async function showPrices(client, symbols) {
  const replies = await Promise.all(symbols.map((s) => client.request('price', s)));
  const prices = replies.map((r, i) => `${symbols[i]} ${r.status === 'ok' ? r.content.price : null}`);
  console.log(prices.join(', '));
}
// [/doc]

// [doc: send-recv]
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
// [/doc]

// [doc: status]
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
// [/doc]

// [doc: node]
/** Which node's copy of PRICES answers, in a cluster. */
function showNode(client) {
  const n = client.node;
  if (n) console.log(`PRICES on ${n.node} (${n.state}, epoch ${n.epoch})`);
  else console.log("PRICES isn't in a cluster");
}
// [/doc]

// [doc: main]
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
// [/doc]

process.exitCode = await main(process.argv.slice(2));
