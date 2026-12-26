// Tests for the example PRICES service, run in-process with no rata install.
// docs/develop/languages/js.md shows them under "Testing".
//
//     node --test test_prices.mjs

import assert from 'node:assert/strict';
import { afterEach, beforeEach, describe, test } from 'node:test';
import { Client, RmpError } from 'rata-rmp';
import { Prices, STALE_AFTER, makeServer } from './prices_server.mjs';

// [doc: test]
describe('PRICES', () => {
  let prices, server, client;

  beforeEach(async () => {
    // Port 0: the system picks a free port. No TLS and no secret.
    prices = new Prices();
    server = await makeServer({ service: 'PRICES', listen: ['127.0.0.1:0'] }, prices).start();
    client = await Client.connect({ host: '127.0.0.1', port: server.port() });
  });

  afterEach(async () => {
    client.close();
    await server.stop();
  });

  test('info names the program', async () => {
    const info = (await client.request('info')).content;
    assert.deepEqual([info.service, info.server], ['PRICES', 'prices-example 1.0']);
  });

  test('price', async () => {
    const reply = await client.request('price', 'AAPL');
    assert.equal(reply.status, 'ok');
    assert.deepEqual(reply.content, { symbol: 'AAPL', price: 187.5 });
  });

  test('unknown symbol', async () => {
    const reply = await client.request('price', 'XYZ');
    assert.equal(reply.status, 'error');
    assert.equal(reply.error[0].code, 'unknown_symbol');
    assert.deepEqual(reply.error[0].detail, { symbol: 'XYZ' });
  });

  test('a big move needs confirming', async () => {
    const change = { symbol: 'AAPL', price: 250 };
    let reply = await client.request('set', change);
    assert.deepEqual([reply.status, reply.error.map((i) => i.code)], ['warn', ['big_move']]);
    assert.equal((await client.request('price', 'AAPL')).content.price, 187.5); // unchanged

    reply = await client.request('set', change, { ignore: ['big_move'] });
    assert.equal(reply.status, 'ok');
    assert.equal((await client.request('price', 'AAPL')).content.price, 250);
  });

  test('status', async () => {
    assert.equal((await client.status()).level, 'ok');
    prices.changed = performance.now() - (STALE_AFTER + 1) * 1000;
    const st = await client.status();
    assert.equal(st.level, 'warn');
    assert.match(st.summary, /stale/);
  });
});
// [/doc]

describe('PRICES, more cases', () => {
  let server, client; // set up as above

  beforeEach(async () => {
    server = await makeServer({ service: 'PRICES', listen: ['127.0.0.1:0'] }).start();
    client = await Client.connect({ host: '127.0.0.1', port: server.port() });
  });

  afterEach(async () => {
    client.close();
    await server.stop();
  });

  test('invalid content', async () => {
    for (const content of [undefined, { symbol: 'AAPL' }, { symbol: 'AAPL', price: true }, { symbol: 'AAPL', price: -1 }]) {
      const reply = await client.request('set', content);
      assert.deepEqual([reply.status, reply.error[0].code], ['error', 'invalid_content'], JSON.stringify(content));
    }
    assert.equal((await client.request('price', 42)).error[0].code, 'invalid_content');
  });

  test('a new symbol warns', async () => {
    const change = { symbol: 'TSLA', price: 300 };
    assert.equal((await client.request('set', change)).error[0].code, 'new_symbol');
    assert.equal((await client.request('set', change, { ignore: ['new_symbol'] })).status, 'ok');
    assert.equal((await client.request('price', 'TSLA')).content.price, 300);
  });

  test('a small move needs no confirming', async () => {
    assert.equal((await client.request('set', { symbol: 'MSFT', price: 420 })).status, 'ok');
  });

  test('big_move says how far', async () => {
    const reply = await client.request('set', { symbol: 'AAPL', price: 250 });
    assert.equal(reply.error[0].message, 'AAPL moves 33%, from 187.5 to 250');
  });

  test('report and info', async () => {
    assert.deepEqual((await client.request('report')).content, { count: 3, average: 242.25 });
    const info = (await client.request('info')).content;
    assert.equal(info.server, 'prices-example 1.0');
    assert.deepEqual(info.topics, ['info', 'ping', 'price', 'report', 'set', 'status']);
  });

  test('a slow report holds up nothing', async () => {
    const order = [];
    await Promise.all([
      client.request('report').then(() => order.push('report')),
      client.request('price', 'AAPL').then(() => order.push('price')),
    ]);
    assert.deepEqual(order, ['price', 'report']);
  });

  test('unknown topic', async () => {
    const reply = await client.request('nope');
    assert.deepEqual([reply.status, reply.error[0].code], ['error', 'unknown_topic']);
  });

  test('stop aborts clients', async () => {
    await server.stop();
    await assert.rejects(client.request('price', 'AAPL'), (e) => e instanceof RmpError && ['shutdown', 'closed'].includes(e.code));
  });
});
