// The browser client in docs/develop/languages/js.md: a page's module asking PRICES for
// a price. The tests run it under Node, which has WebSocket and WebCrypto
// too, against a server without TLS.

// [doc: browser]
import { Client } from 'rata-rmp/browser';

/** The price of `symbol`, or null if PRICES has none. */
export async function latestPrice(symbol, options = { host: 'prices.example.com', port: 7770 }) {
  const client = await Client.connect(options); // wss:// unless tls: false
  try {
    const reply = await client.request('price', symbol);
    return reply.status === 'ok' ? reply.content.price : null;
  } finally {
    client.close();
  }
}
// [/doc]
