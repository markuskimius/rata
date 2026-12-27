"""The rata datetime format, which rata uses for every timestamp it writes:
`2026-11-26 14:30:00.000000000 -0400s`, local time with nanoseconds, the
UTC offset, and `s` when daylight saving time is in effect (a space when it
isn't).

    rata.datetime.now()                      # '2026-11-26 14:30:00.031275000 -0500 '
    rata.datetime.format(some_datetime)      # the same format, for any instant
    t = rata.datetime.parse(text)            # a RataTime
    t.datetime                               # an aware datetime.datetime
"""

from __future__ import annotations

import datetime as _dt
from dataclasses import dataclass

from . import _rata
from ._errors import Error

LENGTH = 36
"""The length of a rata datetime, in characters."""


@dataclass(frozen=True)
class RataTime:
    """A rata datetime, read: the instant, its UTC offset, and whether
    daylight saving time was in effect."""

    unix_ns: int
    """The instant, in nanoseconds since the Unix epoch."""
    offset: int
    """The UTC offset, in seconds east of UTC."""
    dst: bool
    """Whether daylight saving time was in effect."""

    @property
    def datetime(self) -> _dt.datetime:
        """The instant as an aware `datetime.datetime` with its UTC offset
        (to the microsecond: `nanosecond` has the rest)."""
        tz = _dt.timezone(_dt.timedelta(seconds=self.offset))
        epoch = _dt.datetime(1970, 1, 1, tzinfo=_dt.timezone.utc)
        return (epoch + _dt.timedelta(microseconds=self.unix_ns // 1000)).astimezone(tz)

    @property
    def timestamp(self) -> float:
        """The instant, in seconds since the Unix epoch."""
        return self.unix_ns / 1e9

    @property
    def nanosecond(self) -> int:
        """The nanoseconds within the second, 0 to 999,999,999."""
        return self.unix_ns % 1_000_000_000

    def __str__(self) -> str:
        """The instant in the rata datetime format, in this system's time
        zone (which may differ from where it was written)."""
        return format_ns(self.unix_ns)


def now() -> str:
    """The time now, in the system's time zone."""
    return _rata.datetime_now()


def format(when: _dt.datetime | float | int) -> str:
    """The instant `when`, in the system's time zone: an aware
    `datetime.datetime` (a naive one is taken as local time, as
    `datetime.timestamp()` takes it), or seconds since the Unix epoch."""
    if isinstance(when, _dt.datetime):
        # Exact to the microsecond, without float rounding.
        aware = when if when.tzinfo is not None else when.astimezone()
        delta = aware - _dt.datetime(1970, 1, 1, tzinfo=_dt.timezone.utc)
        us = (delta.days * 86_400 + delta.seconds) * 1_000_000 + delta.microseconds
        return format_ns(us * 1000)
    if isinstance(when, bool) or not isinstance(when, (int, float)):
        raise TypeError(f"format takes a datetime or seconds, not {type(when).__name__}")
    if isinstance(when, int):
        return format_ns(when * 1_000_000_000)
    return format_ns(round(when * 1e9))


def format_ns(unix_ns: int) -> str:
    """The instant `unix_ns` nanoseconds after the Unix epoch, in the
    system's time zone."""
    secs, ns = divmod(unix_ns, 1_000_000_000)
    return _rata.datetime_format(secs, ns)


def parse(text: str) -> RataTime:
    """Read a rata datetime. A missing final flag reads as standard time.
    Raises `rata.Error` `invalid_datetime`."""
    secs, ns, offset, dst = _rata.datetime_parse(text)
    return RataTime(secs * 1_000_000_000 + ns, offset, dst)


__all__ = ["Error", "LENGTH", "RataTime", "format", "format_ns", "now", "parse"]
