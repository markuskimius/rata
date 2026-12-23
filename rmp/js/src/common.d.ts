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

/** An error with a code from docs/rmp.md, such as connect_failed,
 * untrusted_cert, auth_invalid, timeout, or closed. */
export declare class RmpError extends Error {
  constructor(code: string, message: string);
  readonly code: string;
  readonly detail: string;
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
