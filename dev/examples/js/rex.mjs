// The program of docs/develop/js/rex.md: evaluate REX, the rata expression
// language, in a program: an expression, a TOML template, and an error.
//
//     node rex.mjs              the three, as the chapter shows them
//     node rex.mjs EXPRESSION   evaluate one expression, print it as JSON
//
// Exit code: 0, or 1 if the expression has an error.

import { RataError, rex } from 'rata-dev';

// [doc: error]
/** A REX error: where it is, what is wrong, and its code. */
function printError(e) {
  if (!(e instanceof RataError)) throw e;
  console.log(e.message); // "source:line:column: text (code)"
}
// [/doc]

function main(args) {
  // [doc: env]
  const env = new rex.Env();
  // A name the program sets, from a JavaScript value, and a definition kept for later.
  env.set('region', 'eu');
  env.define('const base = 8080;');
  // [/doc]

  if (args.length === 1) {
    try {
      console.log(env.evalJson(args[0]));
    } catch (e) {
      printError(e);
      return 1;
    }
    return 0;
  }

  // [doc: eval]
  // One expression; its value comes back as a JavaScript value.
  const value = env.eval('{"name": "web-" + region, "port": base + 1}');
  console.log(value); // { name: 'web-eu', port: 8081 }
  // [/doc]

  // [doc: render]
  // A TOML template, as `rata install` renders the config.
  const template = '[[service]]\nname = "WEB_{{ upper(region) }}"\nport = {{ base + 1 }}\n';
  process.stdout.write(env.render(template, 'service.toml'));
  // [/doc]

  // [doc: fail]
  // An error: a RataError, with its code and where it is.
  try {
    env.eval('base + "x"', 'bad');
  } catch (e) {
    printError(e);
  }
  // [/doc]
  return 0;
}

process.exitCode = main(process.argv.slice(2));
