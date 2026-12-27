// The rata datetime format, which rata uses for every timestamp it writes:
// "2026-11-26 14:30:00.000000000 -0400s", local time with nanoseconds, the
// UTC offset, and "s" when daylight saving time is in effect (a space when
// it isn't). A Date holds milliseconds; nanoseconds go as a BigInt.

import { RataError } from './messages.js';
import { call, native } from './native.js';

/** The length of a rata datetime, in characters. */
export const LENGTH = 36;

const NS_PER_MS = 1_000_000n;

/** A rata datetime, read. */
export class RataTime {
  constructor(unixNs, offset, dst) {
    /** The instant, in nanoseconds since the Unix epoch (a BigInt). */
    this.unixNs = unixNs;
    /** The UTC offset, in seconds east of UTC. */
    this.offset = offset;
    /** Whether daylight saving time was in effect. */
    this.dst = dst;
  }

  /** The instant as a Date (to the millisecond: `nanosecond` has the rest). */
  get date() {
    const ms = this.unixNs / NS_PER_MS - (this.unixNs % NS_PER_MS < 0n ? 1n : 0n);
    return new Date(Number(ms));
  }

  /** The nanoseconds within the second, 0 to 999,999,999. */
  get nanosecond() {
    const n = this.unixNs % 1_000_000_000n;
    return Number(n < 0n ? n + 1_000_000_000n : n);
  }

  /** The instant in the rata datetime format, in this system's time zone
   * (which may differ from where it was written). */
  toString() {
    return formatNs(this.unixNs);
  }
}

/** The time now, in the system's time zone, with nanoseconds. */
export function now() {
  return native.datetimeNow();
}

/** The instant `when`, in the system's time zone: a Date, milliseconds
 * since the Unix epoch (a number, as Date.now() gives), or nanoseconds (a
 * BigInt). */
export function format(when) {
  if (when instanceof Date) {
    const ms = when.getTime();
    if (Number.isNaN(ms)) throw new RataError('invalid_datetime', 'an invalid Date');
    return formatNs(BigInt(ms) * NS_PER_MS);
  }
  if (typeof when === 'bigint') return formatNs(when);
  if (typeof when === 'number' && Number.isFinite(when)) {
    const ms = Math.floor(when);
    return formatNs(BigInt(ms) * NS_PER_MS + BigInt(Math.round((when - ms) * 1e6)));
  }
  throw new TypeError(`format takes a Date, milliseconds, or nanoseconds (a BigInt), not ${typeof when}`);
}

/** The instant `unixNs` (a BigInt) nanoseconds after the Unix epoch, in
 * the system's time zone. */
export function formatNs(unixNs) {
  return call(() => native.datetimeFormat(BigInt(unixNs).toString()));
}

/** Read a rata datetime. A missing final flag reads as standard time.
 * Throws RataError invalid_datetime. */
export function parse(text) {
  const [ns, offset, dst] = call(() => native.datetimeParse(String(text)));
  return new RataTime(BigInt(ns), Number(offset), dst === '1');
}
