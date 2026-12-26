"""The `status` topic: a rata convention, not a built-in topic (docs/reference/rmp-protocol.md,
"The `status` topic"). A service that offers it returns an object with
`level` ("ok", "warn", or "error": how it judges its own health) and
`summary` (one line for people), next to fields of its own.

    @server.status
    def status():
        return ServiceStatus.warn("price feed 4s behind", lag_ms=4120)

    client.status()   # ServiceStatus(level="warn", summary="price feed 4s behind", ...)
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from typing import Any

from .errors import LEVELS, Level, RmpError

TOPIC = "status"
__all__ = ["LEVELS", "Level", "ServiceStatus", "TOPIC", "reply_status"]


def _one_line(s: str) -> str:
    return " ".join(s.split())


@dataclass
class ServiceStatus:
    """A service's status: its level, a one-line summary, and its own
    fields (never `level` or `summary`)."""

    level: Level
    summary: str = ""
    fields: dict[str, Any] = field(default_factory=dict)

    def __post_init__(self) -> None:
        if self.level not in LEVELS:
            raise ValueError(f"level must be one of {', '.join(LEVELS)}, not {self.level!r}")
        self.summary = _one_line(str(self.summary))
        self.fields = {k: v for k, v in self.fields.items() if k not in ("level", "summary")}

    @staticmethod
    def ok(summary: str = "", /, **fields: Any) -> "ServiceStatus":
        return ServiceStatus("ok", summary, fields)

    @staticmethod
    def warn(summary: str = "", /, **fields: Any) -> "ServiceStatus":
        return ServiceStatus("warn", summary, fields)

    @staticmethod
    def error(summary: str = "", /, **fields: Any) -> "ServiceStatus":
        return ServiceStatus("error", summary, fields)

    def to_json(self) -> dict[str, Any]:
        """The object the `status` topic returns."""
        return {**self.fields, "level": self.level, "summary": self.summary}

    @staticmethod
    def parse(content: Any) -> "ServiceStatus":
        """Read a `status` reply's content (already parsed from JSON).
        Raises RmpError `invalid_status` without a valid `level`."""
        if not isinstance(content, dict):
            raise RmpError("invalid_status", "the status reply is not a JSON object")
        level = content.get("level")
        if level not in LEVELS:
            raise RmpError("invalid_status", "the status reply has no level (ok, warn, or error)")
        summary = content.get("summary")
        return ServiceStatus(level, summary if isinstance(summary, str) else "", dict(content))


def reply_status(reply: Any) -> ServiceStatus:
    """The ServiceStatus in a reply to `status`, or the RmpError of its first issue
    (`unknown_topic` when the service offers none)."""
    if reply.status != "ok":
        first = reply.error[0] if reply.error else None
        if first is None:
            raise RmpError("handler_failed", "the status request failed")
        raise RmpError(first.code, first.message)
    try:
        content = reply.content
    except json.JSONDecodeError:
        content = None
    return ServiceStatus.parse(content)
