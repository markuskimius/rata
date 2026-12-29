import type { Issue, Reply, RequestOptions, SendOptions, ServiceStatus } from './common.js';

export { DEFAULT_PORT, IdGen, Issue, Level, RataError, Reply, RequestOptions, RmpError, SendOptions, ServiceLevel, ServiceStatus, Status, SUBPROTOCOL, splitId } from './common.js';

/** This library's version, such as "1.2.3". */
export declare const version: string;

// ---------------------------------------------------------------- an install

/** A level: how rata (or a service) judges health. */
export type HealthLevel = 'ok' | 'warn' | 'error';

/** The levels, best first. */
export declare const LEVELS: readonly HealthLevel[];

/** The folders and files `Install.path` names. */
export type PathName =
  | 'root' | 'core' | 'coreCfg' | 'work' | 'cfg' | 'log' | 'run' | 'monitor' | 'cron' | 'cronState' | 'cronLog'
  | 'cronRun' | 'serviceToml' | 'monitorToml' | 'archiveToml' | 'cronToml' | 'private' | 'public';

export declare const PATH_NAMES: readonly PathName[];

/** A service rata runs: a [[service]] with `start`. */
export interface Service {
  name: string;
  description: string | null;
  /** The start command, split, with ${RATA} expanded; the program first. */
  start: string[];
  /** The port it serves RMP on, or null. */
  port: number | null;
  /** A start or restart without names leaves it out. */
  explicitStart: boolean;
  /** A stop or restart without names leaves it out. */
  explicitStop: boolean;
}

/** A remote service: a [[service]] without `start`, reached over RMP. */
export interface Remote {
  name: string;
  description: string | null;
  host: string;
  port: number;
}

/** Whether a service is running, from the processes. (The `status`
 * topic's answer is a ServiceStatus.) */
export interface ServiceState {
  name: string;
  running: boolean;
  /** "held": kept stopped by the node's role in a cluster (its run_in
   * leaves the role out); "crashed": it ended without a clean stop. */
  state: 'running' | 'stopped' | 'held' | 'crashed';
  /** The processes that match it. */
  pids: number[];
  /** How long the first has been running, in seconds; null when stopped. */
  uptime: number | null;
  /** Its newest log file, or null. */
  log: string | null;
}

/** What happened to one service in a start, stop, or restart. */
export type Outcome =
  | 'started' | 'already_running' | 'unmatched' | 'start_failed' | 'stopped' | 'not_running' | 'stop_failed' | 'skipped' | 'held';

export declare class ReportEntry {
  /** "restart" only for a service a restart skipped. */
  readonly action: 'start' | 'stop' | 'restart';
  readonly name: string;
  readonly outcome: Outcome;
  /** What happened, in one line, as rata's commands say it. */
  readonly message: string;
  /** The started process first, for a start. */
  readonly pids: number[];
  /** A start's new log file, or null. */
  readonly log: string | null;
  /** Whether it went as asked: not unmatched, start_failed, or stop_failed. */
  readonly ok: boolean;
}

/** What a start, stop, or restart did, in order. */
export declare class Report implements Iterable<ReportEntry> {
  readonly entries: ReportEntry[];
  /** Whether no service failed to start or stop. */
  readonly ok: boolean;
  readonly length: number;
  [Symbol.iterator](): Iterator<ReportEntry>;
}

/** One name, several, or none (all). */
export type Names = string | Iterable<string> | null | undefined;

/** A node's role in its cluster. */
export type NodeRole = 'primary' | 'secondary' | 'tertiary';

/** The node's state document, as the monitor keeps it. */
export interface NodeState {
  /** The cluster's name; "" for a standalone install. */
  cluster: string;
  node: string;
  host: string;
  default_role: NodeRole;
  start_role: NodeRole | null;
  /** Such as "PRIMARY", "STARTING_SECONDARY", "STOPPED", or "FAILED". */
  state: string;
  previous: string | null;
  /** prestarting, starting, settled, stopping, stopped, or failed. */
  phase: string;
  /** The role it has or is taking; null when STOPPED or FAILED. */
  role: NodeRole | null;
  writable: boolean;
  epoch: number;
  /** Counts changes to the document. */
  seq: number;
  /** A rata datetime. */
  since: string;
  reason: string;
  /** services, takeover, grant, handoff, peers. */
  [field: string]: any;
}

/** What `nodeWait` resolves with: the state document, and whether the
 * service that asked must acknowledge it. */
export interface NodeChange extends NodeState {
  ack: boolean;
  /** How long the monitor waits for acknowledgements, in milliseconds. */
  deadline_ms: number;
}

/** A row of `rata node`. */
export interface NodeRow {
  node: string;
  host: string;
  /** Its cluster port. */
  port: number;
  state: string;
  default_role: NodeRole;
  this_node: boolean;
  reachable: boolean | null;
  last_answer: string | null;
  [field: string]: any;
}

/** What `rata node --json` prints. */
export interface NodeDocument {
  node: NodeState;
  /** None without a cluster. */
  nodes: NodeRow[];
}

/** A warning for `nodeAck`: an object, or a [code, message] pair. */
export type NodeWarning = { code: string; message: string } | [string, string];

/** A rata install. Reading its configuration is synchronous; everything
 * that scans processes, reads the monitor's data, asks a service, or waits
 * returns a Promise. Errors are RataError. */
export declare class Install {
  private constructor();
  /** Open the install at `root` (absolute), or the one $RATA names. */
  static open(root?: string | null): Install;
  /** Read the service configuration again. */
  reload(): void;
  readonly root: string;
  /** A folder or file of the install (it may not exist yet). */
  path(name: PathName): string;
  services(): Service[];
  /** Matched as rata's commands match names; throws RataError
   * unknown_service, ambiguous_service, or remote_service. */
  service(name: string): Service;
  remotes(): Remote[];
  remote(name: string): Remote | null;
  /** As `rata status` shows it, from the processes. */
  status(names?: Names): Promise<ServiceState[]>;
  /** What `rata status --json` prints. */
  statusDocument(names?: Names): Promise<any>;
  /** As `rata start` does. */
  start(names?: Names, options?: { all?: boolean }): Promise<Report>;
  /** As `rata stop` does; `timeout` in milliseconds (default: each
   * service's stop_timeout). */
  stop(names?: Names, options?: { all?: boolean; timeout?: number }): Promise<Report>;
  /** As `rata restart` does. */
  restart(names?: Names, options?: { all?: boolean; timeout?: number }): Promise<Report>;
  /** What `rata mon --json` prints. */
  monDocument(names?: Names): Promise<any>;
  /** The system's level, as `rata mon` shows it. */
  monLevel(): Promise<HealthLevel>;
  /** What `rata job --json` prints. */
  jobDocument(names?: Names): Promise<any>;
  /** As `rata job start [-w]` does: with `wait`, the run's exit code;
   * else null once it has started. */
  jobStart(name: string, options?: { wait?: boolean }): Promise<number | null>;
  /** As `rata job stop` does: whether a run was stopped. */
  jobStop(name: string): Promise<boolean>;
  /** The node's state document (standalone: the primary). */
  nodeState(): Promise<NodeState>;
  /** What `rata node --json` prints. */
  nodeDocument(): Promise<NodeDocument>;
  /** The state once its `seq` passes `after` (0: at once), or after
   * `timeout` milliseconds (default 60000), as `service`. */
  nodeWait(options?: { after?: number; service?: string | null; timeout?: number }): Promise<NodeChange>;
  /** Ready in the state `seq`. */
  nodeAck(service: string, seq: number, warnings?: Iterable<NodeWarning>): Promise<void>;
  /** A failure only a failover fixes; the answer's `action` says what the
   * monitor did. */
  reportFailure(service: string, reason: string): Promise<any>;
  /** As `rata start` without names does in a cluster. */
  startNode(options?: { role?: NodeRole | null; force?: boolean }): Promise<any>;
  /** As `rata stop [--failover]` without names does in a cluster. */
  stopNode(options?: { failover?: boolean }): Promise<any>;
  /** As `rata failover [--force] [--reason TEXT]`; a warning rejects with
   * `warning` set. */
  failover(options?: { force?: boolean; reason?: string | null }): Promise<any>;
  /** As `rata promote [--force]`. */
  promote(options?: { force?: boolean }): Promise<any>;
  /** Where `service` runs on `node`, or null. */
  serviceOn(node: string, service: string): Promise<{ host: string; port: number } | null>;
}

// ---------------------------------------------------------------- REX

export declare namespace rex {
  type LimitName = 'depth' | 'nesting' | 'steps' | 'stringBytes' | 'entries' | 'regexBytes' | 'includeDepth';
  const LIMIT_NAMES: readonly LimitName[];

  interface EnvOptions {
    /** An absolute folder: turns on file access (glob, include). */
    fileRoot?: string | null;
    /** env, os, arch, hostname, and cpus; default true. */
    systemFunctions?: boolean;
    limits?: Partial<Record<LimitName, number>>;
  }

  /** A REX environment. Errors are RataError with rex.* codes and where
   * (source, line, column). */
  class Env {
    constructor(options?: EnvOptions);
    /** Give `name` a JSON value. */
    set(name: string, value: unknown): void;
    /** Evaluate a program and keep its top-level names. */
    define(text: string, source?: string): void;
    /** Evaluate a program: its value. */
    eval(text: string, source?: string): any;
    /** Its value as compact JSON text. */
    evalJson(text: string, source?: string): string;
    /** `eval` on Node's thread pool. */
    evalAsync(text: string, source?: string): Promise<any>;
    /** Render a TOML template. */
    render(text: string, source?: string): string;
    /** `render` on Node's thread pool. */
    renderAsync(text: string, source?: string): Promise<string>;
    fileRoot: string | null;
    systemFunctions: boolean;
    setLimit(name: LimitName, value: number): void;
    readonly limits: Record<LimitName, number>;
  }
}

// ---------------------------------------------------------------- datetime

export declare namespace datetime {
  /** The length of a rata datetime, in characters. */
  const LENGTH: 36;

  /** A rata datetime, read. */
  class RataTime {
    /** The instant, in nanoseconds since the Unix epoch. */
    readonly unixNs: bigint;
    /** The UTC offset, in seconds east of UTC. */
    readonly offset: number;
    /** Whether daylight saving time was in effect. */
    readonly dst: boolean;
    /** The instant as a Date (to the millisecond). */
    readonly date: Date;
    /** The nanoseconds within the second. */
    readonly nanosecond: number;
    /** The rata datetime, in this system's time zone. */
    toString(): string;
  }

  /** The time now, in the system's time zone. */
  function now(): string;
  /** A Date, milliseconds since the epoch, or nanoseconds (a BigInt). */
  function format(when: Date | number | bigint): string;
  function formatNs(unixNs: bigint): string;
  /** Throws RataError invalid_datetime. */
  function parse(text: string): RataTime;
}

// ---------------------------------------------------------------- RMP

export interface ClientOptions {
  host: string;
  /** Default 7767. */
  port?: number;
  /** "plain" (the default), "default" (the operating system's authorities
   * plus ca.crt in ownCaDir), or the path of a PEM file whose authorities
   * alone are trusted. */
  tls?: 'plain' | 'default' | string;
  ownCaDir?: string;
  secret?: string;
  /** Milliseconds; default 5000. */
  connectTimeout?: number;
  /** Milliseconds; default 10000. */
  requestTimeout?: number;
  /** Bytes; default 1 MiB. */
  maxMessage?: number;
  /** "A" to "Z"; default $RMP_PARTITION or "A". */
  partition?: string;
  nodelay?: boolean;
  /** In a cluster: which node's copy of the service ("primary": the
   * PRIMARY node's; "local": this place's, whatever its state; "any");
   * null sends nothing. */
  want?: 'primary' | 'local' | 'any' | null;
  /** Other places the service may be, tried in order after host and
   * port until one serves what `want` asks for. */
  alternates?: { host: string; port: number }[];
  /** Follow the primary: milliseconds new requests wait while the client
   * reconnects (then no_primary); null for no reconnecting. */
  reconnectTimeout?: number | null;
}

/** In a cluster, the node of the server a client is connected to. */
export interface NodeInfo {
  cluster: string;
  node: string;
  /** Such as "PRIMARY". */
  state: string;
  epoch: number;
  /** The node that is PRIMARY, if the server said. */
  primary: string | null;
}

/** A connection to an RMP service. Requests run concurrently. */
export declare class Client {
  private constructor();
  static connect(options: ClientOptions): Promise<Client>;
  /** Connect to a service by name, with its settings from $RATA (or `rata`). */
  static connectService(name: string, options?: { rata?: string }): Promise<Client>;
  /** Whether the service sent a challenge. */
  readonly challenged: boolean;
  /** The server's node, as of the connection; null outside a cluster. */
  readonly node: NodeInfo | null;
  /** Whether the client follows the primary, reconnecting as needed. */
  readonly follows: boolean;
  /** Send a request with a generated id; resolves with its reply. */
  request(topic: string, content?: unknown, options?: RequestOptions): Promise<Reply>;
  /** Send a request without waiting for its reply. */
  send(topic: string, options?: SendOptions): void;
  /** The next reply not claimed by `request`, in arrival order. */
  recv(): Promise<Reply>;
  /** The service's status; rejects with unknown_topic if it offers none,
   * invalid_status if its answer has no valid level. */
  status(): Promise<ServiceStatus>;
  /** Waiting requests reject with closed. */
  close(): void;
}

export interface ServerOptions {
  /** The service's name, which `info` reports; default "". */
  service?: string;
  /** The program, which `info` reports as `server`, such as "prices 1.2";
   * default this library's, such as "rata-dev 1.2.3 (node)". */
  server?: string;
  /** Addresses such as "127.0.0.1:7767" or "[::1]:7767"; port 0 picks one. */
  listen?: string[];
  /** PEM certificate chain and key; null for no TLS. */
  tls?: { cert: string | Buffer; key: string | Buffer } | null;
  /** [file name, secret] pairs; any one is accepted. */
  secrets?: [string, string][];
  maxMessage?: number;
  /** Requests per connection handed to handlers and not yet answered
   * (queued for the event loop, or on an unsettled Promise); more get
   * busy. */
  maxInflight?: number;
  /** Milliseconds. */
  handshakeTimeout?: number;
  /** Milliseconds; 0 for none. */
  ping?: number;
  /** Spin instead of sleeping while waiting for the network. */
  busyPoll?: boolean;
}

/** Warnings and errors found while checking a request. */
export declare class Checks {
  readonly issues: Issue[];
  warn(code: string, message: string, detail?: unknown): this;
  error(code: string, message: string, detail?: unknown): this;
  /** null if the request may go ahead, else the reply to return. */
  finish(): ServerReply | null;
}

/** What a handler may return instead of a plain value. */
export declare class ServerReply {
  static ok(content?: unknown): ServerReply;
  /** ok, with content that is already JSON text. */
  static raw(contentJson: string): ServerReply;
  static error(code: string, message: string, detail?: unknown): ServerReply;
  static issues(issues: Issue[]): ServerReply;
}

export interface Request {
  readonly topic: string;
  readonly id: string | null;
  readonly contentJson: string | undefined;
  readonly content: any;
  readonly ignore: string[];
  /** The name of the secret file the client proved, if any. */
  readonly secret: string | null;
  /** The client's address, such as "127.0.0.1:51234". */
  readonly peer: string;
  ignored(code: string): boolean;
  checks(): Checks;
}

export type Handler = (request: Request) => unknown | ServerReply | Promise<unknown | ServerReply>;

export declare const BUILTIN_TOPICS: readonly string[];

/** An RMP server. Handlers run on the event loop; every request counts
 * toward maxInflight on its connection until it is answered (beyond it,
 * busy); one that throws gets a handler_failed reply. */
export declare class Server {
  constructor(options?: ServerOptions);
  /** Options for a local service from $RATA (or `rata`). */
  static optionsForService(name: string, options?: { rata?: string }): ServerOptions;
  topic(name: string, handler: Handler): this;
  /** In a cluster, answer the topic (added already) only while the
   * server's node is PRIMARY; elsewhere not_primary. */
  primaryOnly(name: string): this;
  /** Answer the status topic with what `handler` returns. */
  status(handler: () => ServiceStatus | Promise<ServiceStatus>): this;
  start(): Promise<this>;
  port(index?: number): number;
  /** The addresses listened on, with the ports given. */
  readonly addresses: string[];
  /** Clients get an abort (shutdown); connections close. */
  stop(): Promise<void>;
}

export declare function newSecret(): string;
export declare function proof(secret: string, nonce: string): string;
/** Every secret in a .secret file (one per line; # comments ignored).
 * Throws RmpError invalid_argument if the file can't be read, has a line
 * that isn't a secret, or has none. */
export declare function readSecrets(path: string): string[];
/** The first secret in a .secret file: the one a client proves. */
export declare function readSecret(path: string): string;
export declare function clientOptionsForService(name: string, rata?: string): ClientOptions;
export declare function serverOptionsForService(name: string, rata?: string): ServerOptions;
/** What `info` reports as `server` unless the options say. */
export declare function defaultServerName(): string;
