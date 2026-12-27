// REX, the rata expression language: evaluating a program to a JavaScript
// value, and rendering a TOML template, with the same code as `rata
// install`.

import { RataError } from './messages.js';
import { call, native, wait } from './native.js';

/** The limits `Env.setLimit` changes, each with the native name. */
const LIMITS = {
  depth: 'depth', nesting: 'nesting', steps: 'steps', stringBytes: 'string_bytes', entries: 'entries',
  regexBytes: 'regex_bytes', includeDepth: 'include_depth',
};

/** The names of the limits. */
export const LIMIT_NAMES = Object.freeze(Object.keys(LIMITS));

function json(value) {
  let s;
  try {
    s = JSON.stringify(value);
  } catch (e) {
    throw new RataError('rex.value.json', `the value isn't JSON: ${e.message}`);
  }
  if (s === undefined) throw new RataError('rex.value.json', "the value isn't JSON");
  return s;
}

/** A REX environment: the built-in functions (and the system functions
 * env, os, arch, hostname, and cpus), and the names a program sets or
 * defines. File access (glob(), a template's include) is off until
 * `fileRoot` is set.
 *
 * `eval`, `define`, and `render` run on the calling thread, as JSON.parse
 * does: REX is computation, bounded by the `steps` limit (plus the files
 * glob and include read). `evalAsync` and `renderAsync` run on Node's
 * thread pool instead. */
export class Env {
  #n = new native.RexEnv();
  #system = true;

  constructor({ fileRoot = null, systemFunctions = true, limits = {} } = {}) {
    this.fileRoot = fileRoot;
    this.systemFunctions = systemFunctions;
    for (const [name, value] of Object.entries(limits)) this.setLimit(name, value);
  }

  /** Give `name` a value, any JSON value (null, booleans, numbers,
   * strings, arrays, and plain objects), as templates are given `rata`. */
  set(name, value) {
    const text = json(value);
    call(() => this.#n.setJson(String(name), text));
  }

  /** Evaluate a program and keep the names it defines at its top level
   * (its consts) for later programs. `source` is what errors show as the
   * file. Defining a name twice is rex.name.duplicate. */
  define(text, source = 'defs') {
    call(() => this.#n.define(String(text), String(source)));
  }

  /** Evaluate a program (keeping nothing) and return its value: null, a
   * boolean, a number, a string, an array, or an object. A function, which
   * JSON can't hold, is rex.value.json. */
  eval(text, source = 'expr') {
    return JSON.parse(this.evalJson(text, source));
  }

  /** `eval`, with the value as compact JSON text (keys in REX's order, and
   * integers exact). */
  evalJson(text, source = 'expr') {
    return call(() => this.#n.evalJson(String(text), String(source)));
  }

  /** `eval` on Node's thread pool. */
  async evalAsync(text, source = 'expr') {
    return JSON.parse(await wait(this.#n.evalJsonAsync(String(text), String(source))));
  }

  /** Render a TOML template, with its {{ }} substitutions and {% %}
   * blocks, and return the TOML. Its include paths start from the file
   * root. */
  render(text, source = 'template') {
    return call(() => this.#n.render(String(text), String(source)));
  }

  /** `render` on Node's thread pool. */
  async renderAsync(text, source = 'template') {
    return wait(this.#n.renderAsync(String(text), String(source)));
  }

  /** The folder relative paths start from (absolute), or null when file
   * access is off. Setting a relative path throws RataError
   * invalid_argument. */
  get fileRoot() {
    return this.#n.fileRoot();
  }

  set fileRoot(root) {
    call(() => this.#n.setFileRoot(root == null ? null : String(root)));
  }

  /** Whether env, os, arch, hostname, and cpus are there. Turn them off
   * for expressions that must give the same value on every machine. */
  get systemFunctions() {
    return this.#system;
  }

  set systemFunctions(on) {
    this.#n.setSystemFunctions(Boolean(on));
    this.#system = Boolean(on);
  }

  /** Change a limit (LIMIT_NAMES): depth (how deep function calls nest,
   * default 256), nesting (how deep expressions and values nest, 256),
   * steps (evaluation steps per run, 10,000,000), stringBytes (16 MiB),
   * entries (in an array or object, 1,000,000), regexBytes (1 MiB), and
   * includeDepth (16). Reaching one is an ordinary rex.limit.* error.
   * Throws RataError invalid_argument for an unknown name or a value out
   * of range. */
  setLimit(name, value) {
    if (!Object.hasOwn(LIMITS, name)) {
      throw new RataError('invalid_argument', `no limit '${name}' (one of: ${LIMIT_NAMES.join(', ')})`);
    }
    call(() => this.#n.setLimit(LIMITS[name], Number(value)));
  }

  /** Every limit, by name. */
  get limits() {
    const l = JSON.parse(this.#n.limits());
    return Object.fromEntries(Object.entries(LIMITS).map(([js, n]) => [js, l[n]]));
  }
}
