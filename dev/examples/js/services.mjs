// The program of docs/develop/js/install-and-services.md: list the services
// of the rata install in $RATA and whether each is running, or start, stop,
// or restart one, as rata's own commands do.
//
//     node services.mjs                  every service, and its state
//     node services.mjs start NAME       or stop, or restart
//
// Exit code: 0 if all went well; 1 if not.

import { Install, RataError } from 'rata-dev';

// [doc: list]
/** The services in service.toml: the ones rata runs, then remote ones. */
function listServices(inst) {
  console.log(`install ${inst.root}`);
  for (const svc of inst.services()) {
    let notes = svc.port ? ` [port ${svc.port}]` : '';
    if (svc.explicitStart) notes += ' [started only by name]';
    console.log(`  ${svc.name.padEnd(14)} ${svc.description ?? ''}${notes}`);
  }
  for (const remote of inst.remotes()) {
    console.log(`  ${remote.name.padEnd(14)} [remote, ${remote.host}:${remote.port}]`);
  }
}
// [/doc]

// [doc: status]
/** Whether each service is running: from the processes, as `rata status`. */
async function status(inst) {
  for (const st of await inst.status()) { // every service; or inst.status(['WEB', 'WORKER'])
    if (st.running) console.log(`${st.name.padEnd(14)} running  pid ${st.pids[0]}, up ${st.uptime}s`);
    else console.log(`${st.name.padEnd(14)} stopped`);
  }
  return 0;
}
// [/doc]

// [doc: act]
/** Start, stop, or restart one service, as `rata start NAME` does. */
async function act(inst, action, name) {
  let report;
  try {
    if (action === 'start') report = await inst.start(name);
    else if (action === 'stop') report = await inst.stop(name); // no timeout: its stop_timeout
    else report = await inst.restart(name);
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(`${name}: ${e.message}`); // nothing was done: an unknown name, or the lock is busy
    return 1;
  }
  for (const entry of report) console.log(`${entry.action} ${entry.name}: ${entry.message}`);
  return report.ok ? 0 : 1;
}
// [/doc]

// [doc: main]
async function main(args) {
  let inst;
  try {
    inst = Install.open(); // the install in $RATA
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(e.message); // the message ends with e.code
    return 1;
  }
  if (args.length === 2) return act(inst, args[0], args[1]);
  listServices(inst);
  return status(inst);
}
// [/doc]

process.exitCode = await main(process.argv.slice(2));
