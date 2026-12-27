"""REX, the rata expression language: evaluating a program to a Python
value, and rendering a TOML template, with the same code as `rata install`.

    env = rata.rex.Env()
    env.set("region", "eu")
    env.define("const base = 8080;")
    env.eval('{"name": "web-" + region, "port": base + 1}')
    # {'name': 'web-eu', 'port': 8081}

Errors are `rata.Error`, with a `rex.<category>.<kind>` code and where the
error is (`source`, `line`, `column`).
"""

from __future__ import annotations

import json
import os
from typing import Any, Literal

from . import _rata
from ._errors import Error

Limit = Literal["depth", "nesting", "steps", "string_bytes", "entries", "regex_bytes", "include_depth"]
"""The limits `Env.set_limit` changes: how deep function calls may nest
(`depth`, default 256), how deep expressions may nest in the source and in
values set (`nesting`, 256), evaluation steps per run (`steps`, 10,000,000),
the longest string in bytes (`string_bytes`, 16 MiB), the most entries in an
array or object (`entries`, 1,000,000), the largest compiled regex in bytes
(`regex_bytes`, 1 MiB), and how deep template `include`s may nest
(`include_depth`, 16)."""


def _json(value: Any) -> str:
    try:
        return json.dumps(value, ensure_ascii=False, allow_nan=False)
    except (TypeError, ValueError) as e:
        raise Error("rex.value.json", f"the value isn't JSON: {e}") from None


class Env:
    """A REX environment: the built-in functions (and the system functions
    `env`, `os`, `arch`, `hostname`, and `cpus`), and the names a program
    sets or defines. File access (`glob()`, a template's `include`) is off
    until `file_root` is set. Use an environment from one thread at a time
    (calls from several take turns)."""

    def __init__(
        self,
        *,
        file_root: str | os.PathLike[str] | None = None,
        system_functions: bool = True,
        **limits: int,
    ) -> None:
        self._env = _rata.RexEnv()
        self._system = True
        self.file_root = None if file_root is None else os.fspath(file_root)
        self.system_functions = system_functions
        for name, value in limits.items():
            self.set_limit(name, value)  # type: ignore[arg-type]

    def set(self, name: str, value: Any) -> None:
        """Give `name` a value, any JSON-compatible Python value (None,
        bool, int, float, str, lists, tuples, and dicts with str keys), as
        templates are given `rata`. Expressions can read it."""
        self._env.set_json(name, _json(value))

    def define(self, text: str, source: str = "defs") -> None:
        """Evaluate a program and keep the names it defines at its top level
        (its `const`s) for later programs. `source` is what errors show as
        the file. Defining a name twice is `rex.name.duplicate`."""
        self._env.define(text, source)

    def eval(self, text: str, source: str = "expr") -> Any:
        """Evaluate a program (keeping nothing) and return its value: None,
        bool, int, float, str, list, or dict (keys in order). A function,
        which JSON can't hold, is `rex.value.json`."""
        return json.loads(self._env.eval_json(text, source))

    def eval_json(self, text: str, source: str = "expr") -> str:
        """`eval`, with the value as compact JSON text."""
        return self._env.eval_json(text, source)

    def render(self, text: str, source: str = "template") -> str:
        """Render a TOML template, with its `{{ }}` substitutions and `{% %}`
        blocks, and return the TOML. Its `include` paths start from the
        file root."""
        return self._env.render(text, source)

    @property
    def file_root(self) -> str | None:
        """The folder relative paths start from (absolute), or None when
        file access is off."""
        return self._env.file_root()

    @file_root.setter
    def file_root(self, root: str | os.PathLike[str] | None) -> None:
        self._env.set_file_root(None if root is None else os.fspath(root))

    @property
    def system_functions(self) -> bool:
        """Whether `env`, `os`, `arch`, `hostname`, and `cpus` are there.
        Turn them off for expressions that must give the same value on
        every machine."""
        return self._system

    @system_functions.setter
    def system_functions(self, on: bool) -> None:
        self._env.set_system_functions(on)
        self._system = on

    def set_limit(self, name: Limit, value: int) -> None:
        """Change a limit. Reaching one is an ordinary `rex.limit.*` error."""
        self._env.set_limit(name, value)

    @property
    def limits(self) -> dict[str, int]:
        """Every limit, by name."""
        return dict(self._env.limits())


__all__ = ["Env", "Error", "Limit"]
