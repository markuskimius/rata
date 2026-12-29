"""rata-dev for Python: rata's library, on the same code as rata itself.

- `rata.Install`: a rata install, its services, their status, starting and
  stopping them, the monitor's and the scheduler's documents and jobs, and
  the node in a cluster.
- `rata.rex`: REX, the rata expression language.
- `rata.datetime`: the rata datetime format.
- `rata.rmp`: RMP, the rata messaging protocol (clients and servers).

Every failure is a `rata.Error`, with a `code` and a `message` (RMP's are
`rata.rmp.RmpError`, a subclass).
"""

from . import datetime, rex, rmp
from ._errors import Error, RmpError
from ._install import (
    LEVELS,
    Install,
    Level,
    Outcome,
    PathName,
    Remote,
    Report,
    ReportEntry,
    Role,
    Service,
    ServiceState,
    State,
)
from ._rata import version

__version__: str = version()
"""This library's version, such as "X.Y.Z"."""

__all__ = [
    "Error",
    "Install",
    "LEVELS",
    "Level",
    "Outcome",
    "PathName",
    "Remote",
    "Report",
    "ReportEntry",
    "RmpError",
    "Role",
    "Service",
    "ServiceState",
    "State",
    "datetime",
    "rex",
    "rmp",
    "version",
]
