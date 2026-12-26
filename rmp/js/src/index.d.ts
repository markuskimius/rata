import type { Issue, Reply, RequestOptions, SendOptions, ServiceStatus } from './common.js';

export { DEFAULT_PORT, IdGen, Issue, Level, Reply, RequestOptions, RmpError, SendOptions, ServiceLevel, ServiceStatus, Status, SUBPROTOCOL, splitId } from './common.js';

export interface ClientOptions {
  host: string;
  /** Default 7767. */
  port?: number;
  /** "plain" (the default), "default" (Node's authorities plus ca.crt in
   * ownCaDir), or the path of a PEM file whose authorities alone are trusted. */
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
}

/** A connection to an RMP service. Requests run concurrently. */
export declare class Client {
  static connect(options: ClientOptions): Promise<Client>;
  /** Connect to a service by name, with its settings from $RATA's work/cfg/rmp.json. */
  static connectService(name: string, options?: { rata?: string }): Promise<Client>;
  /** Whether the service sent a challenge. */
  readonly challenged: boolean;
  /** Send a request with a generated id; resolves with its reply. */
  request(topic: string, content?: unknown, options?: RequestOptions): Promise<Reply>;
  /** Send a request without waiting for its reply. */
  send(topic: string, options?: SendOptions): void;
  /** The next reply not claimed by `request`, in arrival order. */
  recv(): Promise<Reply>;
  /** The service's status; rejects with unknown_topic if it offers none,
   * invalid_status if its answer has no valid level. */
  status(): Promise<ServiceStatus>;
  close(): void;
}

export interface ServerOptions {
  /** The service's name, which `info` reports; default "". */
  service?: string;
  /** The program, which `info` reports as `server`, such as "prices 1.2";
   * default this library's, such as "rata-rmp 0.0.6 (node)". */
  server?: string;
  /** Addresses such as "127.0.0.1:7767" or "[::1]:7767". */
  listen?: string[];
  /** PEM certificate chain and key; null for no TLS. */
  tls?: { cert: string | Buffer; key: string | Buffer } | null;
  /** [file name, secret] pairs; any one is accepted. */
  secrets?: [string, string][];
  maxMessage?: number;
  maxInflight?: number;
  /** Milliseconds. */
  handshakeTimeout?: number;
  /** Milliseconds; 0 for none. */
  ping?: number;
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
  readonly peer: string | undefined;
  ignored(code: string): boolean;
  checks(): Checks;
}

export type Handler = (request: Request) => unknown | ServerReply | Promise<unknown | ServerReply>;

export declare const BUILTIN_TOPICS: readonly string[];

/** An RMP server. A handler returning a Promise counts toward maxInflight
 * until it settles; one that throws gets a handler_failed reply. */
export declare class Server {
  constructor(options?: ServerOptions);
  /** Options for a local service from $RATA's work/cfg/rmp.json. */
  static optionsForService(name: string, options?: { rata?: string }): ServerOptions;
  topic(name: string, handler: Handler): this;
  /** Answer the status topic with what `handler` returns. */
  status(handler: () => ServiceStatus | Promise<ServiceStatus>): this;
  start(): Promise<this>;
  port(index?: number): number;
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
