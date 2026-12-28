"""The program of docs/develop/python/rex.md: evaluate REX, the rata
expression language, in a program: an expression, a TOML template, and an
error.

    python rex.py              the three, as the chapter shows them
    python rex.py EXPRESSION   evaluate one expression, print it as JSON

Exit code: 0, or 1 if the expression has an error.
"""

from __future__ import annotations

import json
import sys

import rata


# [doc: error]
def print_error(e: rata.Error) -> None:
    """A REX error: where it is, what is wrong, and its code."""
    where = f"{e.source}:{e.line}:{e.column}: " if e.line else ""
    print(f"{where}{e.message} ({e.code})")
# [/doc]


def main(argv: list[str]) -> int:
    # [doc: env]
    env = rata.rex.Env()
    # A name the program sets, from a Python value, and a definition kept for later.
    env.set("region", "eu")
    env.define("const base = 8080;")
    # [/doc]

    if len(argv) == 2:
        try:
            print(json.dumps(env.eval(argv[1])))
        except rata.Error as e:
            print_error(e)
            return 1
        return 0

    # [doc: eval]
    # One expression; its value comes back as a Python value.
    value = env.eval('{"name": "web-" + region, "port": base + 1}')
    print(value)  # {'name': 'web-eu', 'port': 8081}
    # [/doc]

    # [doc: render]
    # A TOML template, as `rata install` renders the config.
    template = '[[service]]\nname = "WEB_{{ upper(region) }}"\nport = {{ base + 1 }}\n'
    print(env.render(template, "service.toml"), end="")
    # [/doc]

    # [doc: fail]
    # An error: rata.Error, with its code and where it is.
    try:
        env.eval('base + "x"', "bad")
    except rata.Error as e:
        print_error(e)
    # [/doc]
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
