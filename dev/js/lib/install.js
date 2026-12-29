// A rata install: its folders, its services, their status, starting and
// stopping them, the monitor's and the scheduler's documents and jobs, and
// the node in a cluster, with the same code as rata's own commands.

import { RataError } from './messages.js';
import { call, native, wait } from './native.js';

/** The levels, best first. */
export const LEVELS = Object.freeze(['ok', 'warn', 'error']);

/** The folders and files `Install.path` names, each with the native name. */
const PATHS = {
  root: 'root', core: 'core', coreCfg: 'core_cfg', work: 'work', cfg: 'cfg', log: 'log', run: 'run',
  monitor: 'monitor', cron: 'cron', cronState: 'cron_state', cronLog: 'cron_log', cronRun: 'cron_run',
  serviceToml: 'service_toml', monitorToml: 'monitor_toml', archiveToml: 'archive_toml', cronToml: 'cron_toml',
  private: 'private', public: 'public',
};

/** The names `Install.path` takes. */
export const PATH_NAMES = Object.freeze(Object.keys(PATHS));

function names(n) {
  if (n == null) return [];
  if (typeof n === 'string') return [n];
  return [...n].map(String);
}

/** What happened to one service in a start, stop, or restart. */
export class ReportEntry {
  constructor(e) {
    /** "start" or "stop"; "restart" only for a service a restart skipped. */
    this.action = e.action;
    this.name = e.name;
    /** started, already_running, unmatched, start_failed, stopped,
     * not_running, stop_failed, skipped, or held. */
    this.outcome = e.outcome;
    /** What happened, in one line, as rata's commands say it. */
    this.message = e.message;
    /** The processes (the started one first, for a start). */
    this.pids = e.pids;
    /** A start's new log file, or null. */
    this.log = e.log ?? null;
  }

  /** Whether it went as asked: not unmatched, start_failed, or stop_failed. */
  get ok() {
    return !['unmatched', 'start_failed', 'stop_failed'].includes(this.outcome);
  }
}

/** What a start, stop, or restart did: one entry per service and action,
 * in the order they were done (a restart's stops, then its starts), then
 * the services it skipped. Iterable. */
export class Report {
  constructor(entries) {
    this.entries = entries;
  }

  /** Whether no service failed to start or stop (the commands' exit 0). */
  get ok() {
    return this.entries.every((e) => e.ok);
  }

  get length() {
    return this.entries.length;
  }

  [Symbol.iterator]() {
    return this.entries[Symbol.iterator]();
  }
}

/** A rata install: its root folder and its service configuration
 * (work/cfg/service.toml), read when it is opened and by `reload`. Reading
 * the configuration is synchronous; everything that scans processes, reads
 * the monitor's data, asks a service or the node's monitor, or waits
 * returns a Promise. */
export class Install {
  #n;

  /** Use Install.open. */
  constructor(n) {
    this.#n = n;
  }

  /** Open the install at `root` (an absolute path), or the one $RATA names.
   * Throws RataError: rata_not_set, rata_invalid, config_not_found,
   * config_invalid (with source, line, and column), or config_read. */
  static open(root) {
    return new Install(call(() => native.installOpen(root == null ? null : String(root))));
  }

  /** Read the service configuration again, as after `rata install`. On
   * failure the install is left as it was. */
  reload() {
    call(() => this.#n.reload());
  }

  /** The root folder. */
  get root() {
    return this.#n.root;
  }

  /** A folder or file of the install (it may not exist yet): log is
   * work/log, serviceToml is work/cfg/service.toml, and so on (PATH_NAMES). */
  path(name) {
    const p = Object.hasOwn(PATHS, name) ? this.#n.path(PATHS[name]) : null;
    if (p == null) throw new RataError('invalid_argument', `no path '${name}' (one of: ${PATH_NAMES.join(', ')})`);
    return p;
  }

  /** The services rata runs, in the configuration's order: {name,
   * description, start (the command, split, ${RATA} expanded), port,
   * explicitStart, explicitStop}. */
  services() {
    return JSON.parse(this.#n.services());
  }

  /** The service `name`: an exact match, or else the only one matching
   * ignoring case. Throws RataError unknown_service, ambiguous_service, or
   * remote_service. */
  service(name) {
    return JSON.parse(call(() => this.#n.service(String(name))));
  }

  /** The remote services: {name, description, host, port}. */
  remotes() {
    return JSON.parse(this.#n.remotes());
  }

  /** The remote service `name` (matched as `service` matches), or null. */
  remote(name) {
    const r = this.#n.remote(String(name));
    return r == null ? null : JSON.parse(r);
  }

  /** Which services are running (the ones named, or all), from the running
   * processes, as `rata status` shows them: {name, running, state
   * ("running", "stopped", "held" (kept stopped by the node's role in a
   * cluster), or "crashed" (it ended without a clean stop)), pids, uptime
   * (seconds, or null), log}. */
  async status(which) {
    return JSON.parse(await wait(this.#n.status(names(which))));
  }

  /** The document `rata status --json` prints: each service's state,
   * processes, and log, and what each running service with a port answered
   * on RMP's `status` topic (waiting at most 3 seconds). */
  async statusDocument(which) {
    return JSON.parse(await wait(this.#n.statusDocument(names(which))));
  }

  /** Start the services named, or every service except those that set
   * explicit_start (unless `all`), as `rata start` does, holding the
   * install's lock. Rejects only when it did nothing (an unknown name,
   * lock_busy); a service that fails to start is in the report. */
  start(which, { all = false } = {}) {
    return this.#act('start', which, all, undefined);
  }

  /** Stop the services named, or every service except those that set
   * explicit_stop (unless `all`), in reverse order, as `rata stop` does:
   * gracefully, then by force after `timeout` milliseconds (each service's
   * stop_timeout if not given). */
  stop(which, { all = false, timeout } = {}) {
    return this.#act('stop', which, all, timeout);
  }

  /** Stop the services, then start the ones that stopped, as `rata
   * restart` does. */
  restart(which, { all = false, timeout } = {}) {
    return this.#act('restart', which, all, timeout);
  }

  async #act(action, which, all, timeout) {
    const secs = timeout == null ? -1 : Number(timeout) / 1000;
    const entries = JSON.parse(await wait(call(() => this.#n.act(action, names(which), Boolean(all), secs))));
    return new Report(entries.map((e) => new ReportEntry(e)));
  }

  /** The document `rata mon --json` prints (and RATA_MONITOR serves on its
   * `status` topic): the system's level and summary, the checks, the
   * newest sample, the services (only those named, if any), and the jobs. */
  async monDocument(which) {
    return JSON.parse(await wait(this.#n.monDocument(names(which))));
  }

  /** The system's level, as `rata mon` shows it: the worst of the
   * monitor's checks, or "error" when its data is missing or out of date. */
  async monLevel() {
    const level = (await this.monDocument()).level;
    return level === 'ok' || level === 'warn' ? level : 'error';
  }

  /** The document `rata job --json` prints (and RATA_CRON serves on its
   * `status` topic): the jobs' level and summary, and each job (only those
   * named, if any). Rejects with RataError unknown_job or ambiguous_job. */
  async jobDocument(which) {
    return JSON.parse(await wait(this.#n.jobDocument(names(which))));
  }

  /** Start a run of the job `name`, as `rata job start` does, through a
   * runner (the rata-cron program, next to Node or on PATH). With `wait`,
   * resolve with its exit code (128 + n for a signal) when it ends; else
   * with null once it has started. Rejects with RataError unknown_job,
   * ambiguous_job, job_running, job_failed, or job_lost. */
  async jobStart(name, { wait: waitEnd = false } = {}) {
    return wait(this.#n.jobStart(String(name), Boolean(waitEnd)));
  }

  /** Stop the job's run, if one is going, as `rata job stop` does, and
   * wait until its end is recorded. Resolves with whether it stopped one. */
  async jobStop(name) {
    return wait(this.#n.jobStop(String(name)));
  }

  // The node in a cluster. Each call asks this node's monitor on the
  // cluster port. Without a cluster, the node is the primary: nodeState
  // and nodeWait give that, nodeDocument lists no other node, and the
  // node's commands reject with RataError not_in_cluster. The monitor's
  // refusals are RataError with its code (such as peer_unreachable,
  // role_taken, or not_tertiary), `warning` set when it only warned;
  // monitor_down when it can't be reached.

  /** The node's state document: {cluster, node, host, default_role,
   * start_role, state (such as "PRIMARY"), previous, phase, role,
   * writable, epoch, seq, since, reason, services, takeover, grant,
   * handoff, peers}. */
  async nodeState() {
    return JSON.parse(await wait(this.#n.nodeState()));
  }

  /** The document `rata node --json` prints: {node (the state document),
   * nodes (a row per node: node, host, port, state, default_role,
   * this_node, reachable, last_answer, ...)}. */
  async nodeDocument() {
    return JSON.parse(await wait(this.#n.nodeDocument()));
  }

  /** Wait for the node's state document to change past `after` (its
   * `seq`; 0 for the current state at once), up to `timeout`
   * milliseconds; then the document, changed or not, with `ack` (the
   * `service` named has state = "ack" and must acknowledge it with
   * nodeAck) and `deadline_ms` (how long the monitor waits for that). */
  async nodeWait({ after = 0, service = null, timeout = 60000 } = {}) {
    const svc = service == null ? null : String(service);
    return JSON.parse(await wait(call(() => this.#n.nodeWait(Number(after), svc, Number(timeout)))));
  }

  /** Acknowledge the state `seq` for `service` (one with state = "ack"):
   * it is ready in it. `warnings`, {code, message} objects or [code,
   * message] pairs, say on a secondary why it shouldn't take over now: a
   * failover without force then stops with them. */
  async nodeAck(service, seq, warnings = []) {
    const pairs = [...warnings].map((w) => (Array.isArray(w) ? [String(w[0]), String(w[1])] : [String(w.code), String(w.message)]));
    await wait(call(() => this.#n.nodeAck(String(service), Number(seq), JSON.stringify(pairs))));
  }

  /** Report that `service` failed in a way only a failover fixes. The
   * answer's `action` says what the monitor did: "failover" (with the
   * attempt's `txn`), "alert" (a primary with no secondary to hand over
   * to stays PRIMARY), "failed" (any other node goes to FAILED), or
   * "none" (the node is already stopped or failed). */
  async reportFailure(service, reason) {
    return JSON.parse(await wait(this.#n.nodeReportFailure(String(service), String(reason))));
  }

  /** Start the node, as `rata start` without names does in a cluster:
   * `role` ("primary", "secondary", or "tertiary") as --primary,
   * --secondary, or --tertiary, `force` as --force. Starts RATA_MONITOR
   * first if needed. Resolves with the node's state document. */
  async startNode({ role = null, force = false } = {}) {
    const r = role == null ? null : String(role);
    return JSON.parse(await wait(call(() => this.#n.nodeStart(r, Boolean(force)))));
  }

  /** Stop the node, as `rata stop` without names does in a cluster; with
   * `failover`, as `rata stop --failover`. */
  async stopNode({ failover = false } = {}) {
    return JSON.parse(await wait(this.#n.nodeStop(Boolean(failover))));
  }

  /** Fail over, as `rata failover [--force] [--reason TEXT]`. A warning
   * (nothing changed) rejects with a RataError whose `warning` is set. */
  async failover({ force = false, reason = null } = {}) {
    return JSON.parse(await wait(this.#n.nodeFailover(Boolean(force), reason == null ? null : String(reason))));
  }

  /** Make this TERTIARY the SECONDARY, as `rata promote [--force]`. */
  async promote({ force = false } = {}) {
    return JSON.parse(await wait(this.#n.nodePromote(Boolean(force))));
  }

  /** Where `service` runs on `node` (by name, as in cluster.toml): {host,
   * port}, from work/cfg/cluster.json; null if the node or the service
   * (with a port) isn't there, or the install isn't in a cluster. */
  async serviceOn(node, service) {
    const at = await wait(this.#n.nodeServiceOn(String(node), String(service)));
    if (at == null) return null;
    const [host, port] = JSON.parse(at);
    return { host, port };
  }

  toString() {
    return `Install(${this.root})`;
  }
}
