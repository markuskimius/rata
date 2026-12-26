"""RMP, the rata messaging protocol: a client and a server.

The protocol is described in docs/rmp/reference/protocol.md in the rata repository, and
this package in its README.md.
"""

from ._wire import DEFAULT_PORT, SUBPROTOCOL, new_secret, proof
from .client import AsyncClient, Client
from .config import ClientOptions, ServerOptions, client_tls, server_tls
from .errors import Issue, Reply, RmpError
from .ids import IdGen
from .server import Checks, Request, Server
from .status import ServiceStatus

__all__ = [
    "AsyncClient",
    "Checks",
    "Client",
    "ClientOptions",
    "DEFAULT_PORT",
    "IdGen",
    "Issue",
    "Reply",
    "Request",
    "RmpError",
    "SUBPROTOCOL",
    "Server",
    "ServerOptions",
    "ServiceStatus",
    "client_tls",
    "new_secret",
    "proof",
    "server_tls",
]

__version__ = "0.0.6"
