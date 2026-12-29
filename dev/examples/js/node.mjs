// The program of docs/develop/js/cluster.md: this node of a cluster, as a
// program sees it, in the rata install in $RATA.
//
//     node node.mjs                       this node's state, and every node's
//     node node.mjs where SERVICE         where SERVICE runs on each node
//     node node.mjs watch SERVICE [N]     print each change of state (N of them)
//     node node.mjs fail SERVICE REASON   report a failure only a failover fixes
//     node node.mjs failover [--force]    fail over, as `rata failover` does
//
// Exit code: 0, or 1 if the monitor refused or couldn't be reached.

import { Install, RataError } from 'rata-dev';

// [doc: state]
/** This node's state, and every node of the cluster. */
async function show(inst) {
  const st = await inst.nodeState();
  console.log(`${st.node} is ${st.state} (epoch ${st.epoch}, ${st.phase})`);
  // What `rata node --json` prints: this node, and a row per node.
  const doc = await inst.nodeDocument();
  for (const n of doc.nodes) {
    console.log(`  ${n.node} ${n.state} DEFAULT_${n.default_role.toUpperCase()}`);
  }
}
// [/doc]

// [doc: where]
/** Where a service runs on each node: its host and port. */
async function whereIs(inst, service) {
  const doc = await inst.nodeDocument();
  const names = doc.nodes.map((n) => n.node);
  if (names.length === 0) console.log('not in a cluster');
  for (const name of names) {
    const at = await inst.serviceOn(name, service);
    console.log(at ? `${name}: ${at.host}:${at.port}` : `${name}: not there`);
  }
}
// [/doc]

// [doc: watch]
/** Print each new state of the node (`states` of them), as `service`; a
 * service with `state = "ack"` says it is ready each time. */
async function watch(inst, service, states) {
  let [seq, last, seen] = [0, null, 0];
  while (seen < states) {
    // At once the first time (seq 0), then when the document changes;
    // after a minute without a change, the same document again.
    const st = await inst.nodeWait({ after: seq, service, timeout: 60000 });
    if (st.seq === seq) continue;
    seq = st.seq;
    if (st.ack) await inst.nodeAck(service, st.seq);
    // The document also changes within a state (during a failover, say):
    // print only new states.
    if (last !== st.state) {
      last = st.state;
      seen += 1;
      console.log(`${st.node} is ${st.state} (role ${st.role ?? 'none'}): ${st.reason}`);
    }
  }
}
// [/doc]

// [doc: fail]
/** Report a failure that only a failover fixes, and say what the monitor
 * did: `failover` (the primary hands over to the secondary), `alert` (a
 * primary with no secondary to hand over to stays PRIMARY), `failed` (any
 * other node goes to FAILED), or `none` (already stopped or failed). */
async function fail(inst, service, reason) {
  const done = await inst.reportFailure(service, reason);
  console.log(`reported: ${done.action}`);
}
// [/doc]

// [doc: failover]
/** Fail over, as `rata failover [--force]`. A warning (such as a secondary
 * that isn't ready) stops it unless `force`. */
async function failover(inst, force) {
  try {
    const doc = await inst.failover({ force, reason: 'node example' });
    console.log(`the primary is ${doc.primary ?? 'this node'}`);
  } catch (e) {
    if (!(e instanceof RataError && e.warning)) throw e;
    console.log(`stopped by a warning: ${e.detail}; --force goes ahead`);
  }
}
// [/doc]

async function run(inst, a) {
  if (a.length === 0) return show(inst);
  if (a.length === 2 && a[0] === 'where') return whereIs(inst, a[1]);
  if (a.length === 2 && a[0] === 'watch') return watch(inst, a[1], Infinity);
  if (a.length === 3 && a[0] === 'watch') {
    const n = Number(a[2]);
    return watch(inst, a[1], Number.isInteger(n) && n >= 0 ? n : 1);
  }
  if (a.length === 3 && a[0] === 'fail') return fail(inst, a[1], a[2]);
  if (a.length === 1 && a[0] === 'failover') return failover(inst, false);
  if (a.length === 2 && a[0] === 'failover' && a[1] === '--force') return failover(inst, true);
  console.error('usage: node [where SERVICE | watch SERVICE [N] | fail SERVICE REASON | failover [--force]]');
}

async function main(args) {
  try {
    await run(Install.open(), args);
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(e.message); // the message ends with e.code
    return 1;
  }
  return 0;
}

process.exitCode = await main(process.argv.slice(2));
