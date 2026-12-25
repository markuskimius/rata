// Type-checked in CI (tsc -p tests); never run.
import { Client, Server, ServerReply, ServiceStatus, RmpError, type Reply, type ServiceLevel } from 'rata-rmp';
import * as B from 'rata-rmp/browser';

async function main(): Promise<void> {
  const c = await Client.connect({ host: 'localhost', tls: 'default' });
  const r: Reply = await c.request('status', { a: 1 }, { ignore: ['x'] });
  if (r.status === 'warn') console.log(r.error[0].code);
  c.send('x', { id: '1', content: 2 });
  const s = new Server({ listen: ['127.0.0.1:0'] });
  s.topic('hello', (req) => {
    const ch = req.checks().warn('w', 'm');
    return ch.finish() ?? ServerReply.ok(req.content);
  });
  s.topic('later', async () => 5);
  s.status(() => ServiceStatus.warn('behind', { lag_ms: 1 }));
  s.status(async () => new ServiceStatus('ok'));
  const st = await c.status();
  const lv: ServiceLevel = st.level;
  console.log(lv, st.summary, st.fields.lag_ms, ServiceStatus.parse({ level: 'ok' }).toJSON());
  await s.start();
  console.log(s.port());
  const b = await B.Client.connect({ url: 'wss://x:7767/' });
  const p: string = await B.proof('a', 'b');
  console.log(p, (await b.request('ping')).status, (await b.status()).level);
  try { await c.request('x'); } catch (e) { if (e instanceof RmpError) console.log(e.code); }
}
export { main };
