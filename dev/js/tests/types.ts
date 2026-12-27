// Type-checked in CI (tsc -p tests); never run.
import {
  Client, Install, RataError, Report, Server, ServerReply, ServiceStatus, RmpError, datetime, readSecret, readSecrets, rex,
  version, type HealthLevel, type Issue, type PathName, type Reply, type Service, type ServiceLevel, type ServiceState,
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
