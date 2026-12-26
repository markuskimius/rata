"""Errors and replies shared by the client and the server."""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from typing import Any, Literal

Level = Literal["ok", "warn", "error"]
"""A level: a reply's status, or a service's (ServiceStatus.level)."""
LEVELS: tuple[Level, ...] = ("ok", "warn", "error")
"""The levels, best first."""
IssueLevel = Literal["warn", "error"]
"""An issue's level."""


class RmpError(Exception):
    """An error with a code from docs/rmp/reference/protocol.md (`connect_failed`,
    `auth_invalid`, ...) and a message for people."""

    def __init__(self, code: str, message: str):
        super().__init__(f"{message} ({code})")
        self.code = code
        self.message = message


@dataclass
class Issue:
    """One entry of a reply's error list."""

    level: IssueLevel
    code: str
    message: str
    detail: Any = None

    def to_json(self) -> dict[str, Any]:
        d: dict[str, Any] = {"level": self.level, "code": self.code, "message": self.message}
        if self.detail is not None:
            d["detail"] = self.detail
        return d


_MISSING = object()


@dataclass
class Reply:
    """A reply. On a client, what came back; in a handler, what to send."""

    status: Level = "ok"
    topic: str | None = None
    id: str | None = None
    content_json: str | None = None
    error: list[Issue] = field(default_factory=list)

    @property
    def content(self) -> Any:
        """The content, parsed (None if there is none)."""
        return None if self.content_json is None else json.loads(self.content_json)

    @staticmethod
    def ok(content: Any = _MISSING) -> "Reply":
        """An ok reply, with `content` (any JSON value) if given."""
        return Reply("ok", content_json=None if content is _MISSING else json.dumps(content, ensure_ascii=False))

    @staticmethod
    def raw(content_json: str) -> "Reply":
        """An ok reply whose content is already JSON (sent as is)."""
        return Reply("ok", content_json=content_json)

    @staticmethod
    def failure(code: str, message: str, detail: Any = None) -> "Reply":
        """A reply with one error."""
        return Reply.issues([Issue("error", code, message, detail)])

    @staticmethod
    def issues(issues: list[Issue]) -> "Reply":
        """A reply with these issues: status `error` if any is an error,
        else `warn` (`ok` if there are none)."""
        if not issues:
            return Reply.ok()
        status: Level = "error" if any(i.level == "error" for i in issues) else "warn"
        return Reply(status, error=list(issues))
