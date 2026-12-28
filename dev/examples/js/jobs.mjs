// The program of docs/develop/js/monitor-and-jobs.md: show the health of
// the rata install in $RATA, as the monitor judges it, and its jobs; or
// run a job and wait for it, or stop one.
//
//     node jobs.mjs                 the system's level, and the jobs'
//     node jobs.mjs run NAME        run a job, wait, and exit with its exit code
//     node jobs.mjs stop NAME       stop a job's run
//
// Exit code: as said, or 1 if something failed.

import { Install, RataError, datetime } from 'rata-dev';

// [doc: monitor]
/** The system's level, and the summary from the monitor's document. */
async function monitor(inst) {
  const level = await inst.monLevel();
  const doc = await inst.monDocument(); // what `rata mon --json` prints
  console.log(`system: ${level}  ${doc.summary}`);

  // The newest sample's time, a rata datetime (absent if there is none).
  if (doc.time) {
    const sampled = datetime.parse(doc.time);
    const ago = (Date.now() - sampled.date.getTime()) / 1000;
    console.log(`sampled: ${doc.time} (${ago.toFixed(0)}s ago)`);
  }
}
// [/doc]

// [doc: jobs]
/** The jobs' level and summary, from `rata job --json`'s document. */
async function jobs(inst) {
  const doc = await inst.jobDocument();
  console.log(`jobs: ${doc.level}  ${doc.summary}`);
}
// [/doc]

// [doc: run]
/** Run a job, as `rata job start --wait` does, and exit with its exit code. */
async function run(inst, name) {
  let exitCode;
  try {
    exitCode = await inst.jobStart(name, { wait: true });
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(e.message);
    return 1;
  }
  console.log(`${name} exited ${exitCode}`);
  return exitCode & 0xff;
}
// [/doc]

// [doc: stop]
/** Stop a job's run, if one is going. */
async function stop(inst, name) {
  let stopped;
  try {
    stopped = await inst.jobStop(name);
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(e.message);
    return 1;
  }
  console.log(`${name}: ${stopped ? 'stopped' : 'not running'}`);
  return 0;
}
// [/doc]

async function main(args) {
  let inst;
  try {
    inst = Install.open();
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(e.message);
    return 1;
  }
  if (args.length === 2 && args[0] === 'run') return run(inst, args[1]);
  if (args.length === 2 && args[0] === 'stop') return stop(inst, args[1]);
  await monitor(inst);
  await jobs(inst);
  return 0;
}

process.exitCode = await main(process.argv.slice(2));
