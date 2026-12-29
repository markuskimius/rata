"""The exceptions rata raises (the native module raises them too)."""

from __future__ import annotations


class Error(Exception):
    """A failure: a `code` a program can test (such as `unknown_service`,
    `config_invalid`, `rex.type.operand`, or one of RMP's codes), a `message`
    for people, and, for an error in a file or a text (an invalid config, a
    REX error), where it is: `source` (a path, or the name given with the
    text), `line`, and `column` (1-based), or None.

    `message` and `detail` are the same text alone; `str(e)` is the whole
    line, `source:line:column: message (code)`. `detail` is the name the
    JavaScript and Java libraries use for the text alone (their `message`
    is the whole line), so code can use one name in every language.

    `warning` is True when a cluster node's monitor only warned (such as a
    `failover` stopped by a secondary that isn't ready): nothing changed,
    and the same call with `force` would go ahead."""

    def __init__(
        self,
        code: str,
        message: str,
        source: str | None = None,
        line: int | None = None,
        column: int | None = None,
        warning: bool = False,
    ) -> None:
        super().__init__(code, message, source, line, column, warning)
        self.code = code
        self.message = message
        self.source = source
        self.line = line
        self.column = column
        self.warning = warning

    @property
    def detail(self) -> str:
        """The text alone, without the position and code: the same as
        `message`, by the name the JavaScript and Java libraries use."""
        return self.message

    def __str__(self) -> str:
        where = f"{self.source}:{self.line}:{self.column}: " if self.source and self.line else ""
        return f"{where}{self.message} ({self.code})"


class RmpError(Error):
    """An RMP failure: a code from docs/reference/rmp-errors.md
    (`connect_failed`, `auth_invalid`, ...) and a message. When the server
    aborts, the code is the abort's."""
