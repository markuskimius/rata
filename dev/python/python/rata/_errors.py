"""The exceptions rata raises (the native module raises them too)."""

from __future__ import annotations


class Error(Exception):
    """A failure: a `code` a program can test (such as `unknown_service`,
    `config_invalid`, `rex.type.operand`, or one of RMP's codes), a `message`
    for people, and, for an error in a file or a text (an invalid config, a
    REX error), where it is: `source` (a path, or the name given with the
    text), `line`, and `column` (1-based), or None."""

    def __init__(
        self,
        code: str,
        message: str,
        source: str | None = None,
        line: int | None = None,
        column: int | None = None,
    ) -> None:
        super().__init__(code, message, source, line, column)
        self.code = code
        self.message = message
        self.source = source
        self.line = line
        self.column = column

    def __str__(self) -> str:
        where = f"{self.source}:{self.line}:{self.column}: " if self.source and self.line else ""
        return f"{where}{self.message} ({self.code})"


class RmpError(Error):
    """An RMP failure: a code from docs/reference/rmp-errors.md
    (`connect_failed`, `auth_invalid`, ...) and a message. When the server
    aborts, the code is the abort's."""
