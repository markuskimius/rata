// PRICES: an example RMP service that keeps a table of prices.
//
// docs/develop/js/rmp.md walks through it. Run it under rata (see "Running under
// rata" there), or by hand with RATA set to a rata install whose
// service.toml has a PRICES service with a port:
//
//     node prices_server.mjs

import { realpathSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { Server, ServerReply, ServiceStatus } from 'rata-dev';

export const STALE_AFTER = 60; // seconds without a change before `status` warns

// [doc: state]
/** The service's state. Handlers all run on the event loop, one at a
 * time, so they share it without a lock. */
export class Prices {
  table = new Map([['AAPL', 187.5], ['MSFT', 410.25], ['NVDA', 129.0]]);
  changed = performance.now(); // milliseconds, monotonic
}
// [/doc]

/** The PRICES server with its topics, not yet started. */
export function makeServer(options, prices = new Prices()) {
  // [doc: server]
  const server = new Server({ ...options, server: 'prices-example 1.0' }); // `server`: what `info` reports as the program
  // [/doc]

  // [doc: price]
  server.topic('price', (req) => {
    const symbol = req.content;
    if (typeof symbol !== 'string') return ServerReply.error('invalid_content', 'send a symbol, such as "AAPL"');
    const price = prices.table.get(symbol);
    if (price === undefined) return ServerReply.error('unknown_symbol', `no price for ${symbol}`, { symbol });
    return { symbol, price };
  });
  // [/doc]

  // [doc: set]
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
  // [/doc]

  // [doc: primary-only]
  // In a cluster, only the primary's copy changes prices: on any other
  // node, `set` answers `not_primary`, and a client that follows the
  // primary connects to it. Outside a cluster, this changes nothing.
  server.primaryOnly('set');
  // [/doc]

  // [doc: report]
  server.topic('report', async () => {
    await sleep(200); // stands for slow work: a database, a file, another service
    const values = [...prices.table.values()];
    const average = values.reduce((a, b) => a + b, 0) / values.length;
    return { count: values.length, average: Math.round(average * 100) / 100 };
  });
  // [/doc]

  // [doc: status]
  server.status(() => {
    const count = prices.table.size;
    const age = (performance.now() - prices.changed) / 1000;
    const fields = { symbols: count, age_secs: Math.round(age) };
    if (age > STALE_AFTER) return ServiceStatus.warn(`prices stale: no change for ${age.toFixed(0)}s`, fields);
    return ServiceStatus.ok(`${count} prices, changed ${age.toFixed(0)}s ago`, fields);
  });
  // [/doc]

  return server;
}

// [doc: main]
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
// [/doc]

// Run main only when this file is the program, not when a test imports it.
const program = process.argv[1] && realpathSync(process.argv[1]);
if (program === realpathSync(fileURLToPath(import.meta.url))) await main();
