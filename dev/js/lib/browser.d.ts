import type { Reply, RequestOptions, SendOptions, ServiceStatus } from './common.js';

export { DEFAULT_PORT, IdGen, Issue, Level, RataError, Reply, RequestOptions, RmpError, SendOptions, ServiceLevel, ServiceStatus, Status, SUBPROTOCOL, splitId } from './common.js';

export interface ClientOptions {
  /** Such as wss://host:7767/; or give host, port, and tls. */
  url?: string;
  host?: string;
  port?: number;
  /** wss (true, the default) or ws. */
  tls?: boolean;
  secret?: string;
  connectTimeout?: number;
  requestTimeout?: number;
  partition?: string;
  /** The user account, for generated ids. */
  user?: string;
}

/** A connection to an RMP service from a browser. */
export declare class Client {
  static connect(options: ClientOptions): Promise<Client>;
  readonly challenged: boolean;
  request(topic: string, content?: unknown, options?: RequestOptions): Promise<Reply>;
  send(topic: string, options?: SendOptions): void;
  recv(): Promise<Reply>;
  status(): Promise<ServiceStatus>;
  close(): void;
}

export declare function proof(secret: string, nonce: string): Promise<string>;
