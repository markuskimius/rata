// Type-checked in CI (tsc -p tests); never run.
import {
  Client, Install, RataError, Report, Server, ServerReply, ServiceStatus, RmpError, datetime, readSecret, readSecrets, rex,
  version, type HealthLevel, type Issue, type NodeChange, type NodeDocument, type NodeInfo, type NodeState, type PathName,
  type Reply, type Service, type ServiceLevel, type ServiceState,
} from 'rata-dev';
import * as B from 'rata-dev/browser';

async function main(): Promise<void> {
  const secret: string = readSecret('/rata/work/private/x.secret');
  const all: string[] = readSecrets('/rata/work/private/x.secret');
  const c = await Client.connect({ host: 'localhost', tls: 'default', secret });
  const r: Reply = await c.request('status', { a: 1 }, { ignore: ['x'] });
  if (r.status === 'warn') console.log(r.error[0].code);
  const issue: Issue = r.error[0];
  console.log(issue.detail, all, version);
  c.send('x', { id: '1', content: 2 });
  const s = new Server({ service: 'X', server: 'x 1.0', listen: ['127.0.0.1:0'], secrets: all.map((t): [string, string] => ['x.secret', t]) });
  s.topic('hello', (req) => {
    const ch = req.checks().warn('w', 'm').error('e', 'm', { at: 1 });
    return ch.finish() ?? ServerReply.ok(req.content);
  });
  s.topic('later', async () => 5);
  s.topic('bad', () => ServerReply.error('bad', 'no', { symbol: 'X' }));
  s.status(() => ServiceStatus.warn('behind', { lag_ms: 1 }));
  s.status(async () => new ServiceStatus('ok'));
  const st = await c.status();
  const lv: ServiceLevel = st.level;
  console.log(lv, st.summary, st.fields.lag_ms, ServiceStatus.parse({ level: 'ok' }).toJSON());
  await s.start();
  console.log(s.port(), s.addresses[0]);
  const b = await B.Client.connect({ url: 'wss://x:7767/' });
  const p: string = await B.proof('a', 'b');
  console.log(p, (await b.request('ping')).status, (await b.status()).level);
  try { await c.request('x'); } catch (e) { if (e instanceof RmpError) console.log(e.code, e.detail); }

  // An install.
  const inst = Install.open();
  const where: PathName = 'cronState';
  const svc: Service = inst.service('WEB');
  console.log(inst.root, inst.path(where), svc.start[0], svc.port ?? 0, inst.remote('FAR')?.host);
  const states: ServiceState[] = await inst.status(['WEB']);
  const report: Report = await inst.stop('WEB', { timeout: 5000 });
  for (const e of report) console.log(e.outcome, e.ok, e.pids);
  console.log(states[0].uptime, report.ok, (await inst.statusDocument()).services);
  const level: HealthLevel = await inst.monLevel();
  const code: number | null = await inst.jobStart('BACKUP', { wait: true });
  const stopped: boolean = await inst.jobStop('BACKUP');
  console.log(level, code, stopped, (await inst.jobDocument('BACKUP')).jobs);
  const held: ServiceState['state'][] = ['running', 'stopped', 'held', 'crashed'];

  // The node in a cluster, and RMP in one.
  const nst: NodeState = await inst.nodeState();
  const doc: NodeDocument = await inst.nodeDocument();
  const change: NodeChange = await inst.nodeWait({ after: nst.seq, service: 'PRICES', timeout: 60000 });
  if (change.ack) await inst.nodeAck('PRICES', change.seq, [{ code: 'lag', message: '4 s behind' }, ['x', 'y']]);
  const at = await inst.serviceOn(doc.nodes[0]?.node ?? 'NY1', 'PRICES');
  console.log(held, nst.role ?? 'none', change.deadline_ms, at?.host, at?.port, (await inst.reportFailure('PRICES', 'gone')).action);
  await inst.startNode({ role: 'secondary', force: true });
  await inst.stopNode({ failover: true });
  await inst.promote({ force: false });
  try { await inst.failover({ force: false, reason: 'test' }); } catch (e) { if (e instanceof RataError && e.warning) console.log(e.detail); }
  const fc = await Client.connect({ host: 'ny1', want: 'primary', alternates: [{ host: 'ny2', port: 7770 }], reconnectTimeout: 30000 });
  const info: NodeInfo | null = fc.node;
  console.log(info?.node, info?.epoch, fc.follows);
  s.topic('set', () => 1).primaryOnly('set');

  // REX and datetime.
  const env = new rex.Env({ fileRoot: '/rata', systemFunctions: false, limits: { steps: 1000 } });
  env.set('region', 'eu');
  env.define('const base = 8080;');
  console.log(env.eval('base + 1'), env.render('a = {{ base }}\n'), await env.evalAsync('1'), env.limits.stringBytes);
  const t: datetime.RataTime = datetime.parse(datetime.now());
  const ns: bigint = t.unixNs;
  console.log(t.date.toISOString(), ns, datetime.format(new Date()), datetime.format(1n), t.dst);
  try { env.eval('x'); } catch (e) { if (e instanceof RataError) console.log(e.source, e.line, e.column); }
}
export { main };
