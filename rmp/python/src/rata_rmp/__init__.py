"""RMP, the rata messaging protocol: a client and a server.

The protocol is described in docs/rmp/reference/protocol.md in the rata repository, and
this package in its README.md.
"""

from ._wire import DEFAULT_PORT, SUBPROTOCOL, new_secret, proof
from .client import AsyncClient, Client
from .config import ClientOptions, ServerOptions, client_tls, read_secrets, server_tls
from .errors import LEVELS, Issue, IssueLevel, Level, Reply, RmpError
from .ids import IdGen
from .server import Checks, Handler, Request, Server, StatusHandler
from .status import ServiceStatus

__all__ = [
    "AsyncClient",
    "Checks",
    "Client",
    "ClientOptions",
    "DEFAULT_PORT",
    "Handler",
    "IdGen",
    "Issue",
    "IssueLevel",
    "LEVELS",
    "Level",
    "Reply",
    "Request",
    "RmpError",
    "SUBPROTOCOL",
    "Server",
    "ServerOptions",
    "ServiceStatus",
    "StatusHandler",
    "client_tls",
    "new_secret",
    "proof",
    "read_secrets",
    "server_tls",
]

__version__ = "0.0.6"
