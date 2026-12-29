export declare const SUBPROTOCOL: 'rmp.1+json';
export declare const DEFAULT_PORT: 7767;

export type Status = 'ok' | 'warn' | 'error';
export type Level = 'warn' | 'error';

/** One problem with a request. */
export interface Issue {
  level: Level;
  code: string;
  message: string;
  detail?: unknown;
}

/** A failure: a `code` a program can test (such as unknown_service,
 * config_invalid, rex.type.operand, or one of RMP's codes), the text for
 * people (`detail`), and, for an error in a file or a text, where it is
 * (`source`, `line`, `column`, 1-based; else null). `message` has them all:
 * "source:line:column: text (code)". */
export declare class RataError extends Error {
  constructor(
    code: string,
    message: string,
    where?: { source?: string | null; line?: number | null; column?: number | null; warning?: boolean },
  );
  readonly code: string;
  readonly detail: string;
  readonly source: string | null;
  readonly line: number | null;
  readonly column: number | null;
  /** In a cluster: the node's monitor only warned, and nothing changed
   * (the same call with `force` goes ahead). */
  readonly warning: boolean;
}

/** An RMP failure, with a code from docs/reference/rmp-errors.md, such as
 * connect_failed, untrusted_cert, auth_invalid, timeout, or closed. */
export declare class RmpError extends RataError {
  constructor(code: string, message: string);
}

/** A reply as a client sees it. */
export declare class Reply {
  readonly status: Status;
  readonly topic: string | null;
  readonly id: string | null;
  /** The content as received; undefined unless the status is ok and there is content. */
  readonly contentJson: string | undefined;
  readonly error: Issue[];
  /** The content, parsed. */
  readonly content: any;
}

export interface RequestOptions {
  /** Warning codes to go ahead despite. */
  ignore?: string[];
}

export interface SendOptions extends RequestOptions {
  id?: string;
  content?: unknown;
}

export interface IdParts {
  prefix: string;
  counter: string;
  partition: string;
}

/** Makes ids: a 4-character prefix, a counter of 8 or more digits, and a partition letter. */
export declare class IdGen {
  constructor(options?: { prefix?: (topic: string) => string; partition?: string });
  next(topic: string): string;
}

export declare function splitId(id: string): IdParts | null;

export type ServiceLevel = 'ok' | 'warn' | 'error';

/** A service's status, by the `status` topic convention: its level, a
 * one-line summary, and its own fields (never level or summary). */
export declare class ServiceStatus {
  constructor(level: ServiceLevel, summary?: string, fields?: Record<string, unknown>);
  static ok(summary?: string, fields?: Record<string, unknown>): ServiceStatus;
  static warn(summary?: string, fields?: Record<string, unknown>): ServiceStatus;
  static error(summary?: string, fields?: Record<string, unknown>): ServiceStatus;
  /** Read a status reply's content; throws RmpError invalid_status without a valid level. */
  static parse(content: unknown): ServiceStatus;
  readonly level: ServiceLevel;
  readonly summary: string;
  readonly fields: Record<string, unknown>;
  /** The object the status topic returns. */
  toJSON(): Record<string, unknown>;
}
