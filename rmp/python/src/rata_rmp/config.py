"""TLS contexts and reading a rata install's RMP settings (work/cfg/rmp.json,
written by `rata install`)."""

from __future__ import annotations

import json
import os
import ssl
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from . import _wire
from .errors import RmpError


def client_tls(ca_file: str | None = None, own_dir: str | None = None) -> ssl.SSLContext:
    """TLS for a client. With `ca_file`, trust only the authorities in it;
    otherwise the operating system's, plus ca.crt in `own_dir` if given."""
    if ca_file is not None:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        ctx.load_verify_locations(cafile=ca_file)
    else:
        ctx = ssl.create_default_context()
        own = Path(own_dir or "", "ca.crt")
        if own_dir and own.is_file():
            ctx.load_verify_locations(cafile=str(own))
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.check_hostname = True
    return ctx


def server_tls(cert_file: str, key_file: str) -> ssl.SSLContext:
    """TLS for a server, from a PEM certificate chain and private key."""
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.load_cert_chain(cert_file, key_file)
    return ctx


def load(rata: str | None = None) -> dict[str, Any]:
    """work/cfg/rmp.json of the rata install in `rata` (default: $RATA)."""
    root = rata or os.environ.get("RATA")
    if not root:
        raise RmpError("invalid_argument", "RATA is not set")
    path = Path(root, "work", "cfg", "rmp.json")
    try:
        cfg: dict[str, Any] = json.loads(path.read_text())
        return cfg
    except OSError as e:
        raise RmpError("invalid_argument", f"{path}: {e.strerror} (run rata install)") from None


def service(name: str, rata: str | None = None) -> tuple[dict[str, Any], dict[str, Any]]:
    """(the whole rmp.json, one service's entry), the name matching exactly or,
    if only one does, ignoring case."""
    cfg = load(rata)
    services = cfg.get("services", {})
    if name in services:
        return cfg, services[name]
    folded = [k for k in services if k.lower() == name.lower()]
    if len(folded) == 1:
        return cfg, services[folded[0]]
    raise RmpError("invalid_argument", f"no RMP service {name!r} in {cfg.get('root')} (configured: {', '.join(services) or 'none'})")


def read_secrets(path: str | os.PathLike[str]) -> list[str]:
    """The secrets in a .secret file (one per line; # comments and blank
    lines ignored), in order. A client proves the first; a server accepts
    any. Raises RmpError `invalid_argument` if the file can't be read, holds
    no secret, or holds a line that isn't one."""
    return _read_secrets(Path(path), str(path))


def _read_secrets(path: Path, name: str) -> list[str]:
    try:
        return _wire.parse_secrets(name, path.read_text(encoding="utf-8"))
    except OSError as e:
        raise RmpError("invalid_argument", f"{path}: {e.strerror}") from None
    except UnicodeDecodeError:
        raise RmpError("invalid_argument", f"{name}: not UTF-8 text") from None
    except ValueError as e:
        raise RmpError("invalid_argument", str(e)) from None


def read_secret(private: str, file: str, first_only: bool = True) -> list[str]:
    """The secrets in `file`, in the folder `private` (rmp.json names them so)."""
    secrets = _read_secrets(Path(private, file), file)
    return secrets[:1] if first_only else secrets


@dataclass
class ClientOptions:
    """How a client connects.

    `tls` is "plain" (no TLS), "default" (the operating system's authorities,
    plus ca.crt in `own_ca_dir`), or the path of a PEM file whose authorities
    alone are trusted.
    """

    host: str
    port: int = _wire.DEFAULT_PORT
    tls: str = "plain"
    own_ca_dir: str | None = None
    secret: str | None = None
    connect_timeout: float = 5.0
    request_timeout: float = 10.0
    max_message: int = 1 << 20
    partition: str | None = None
    nodelay: bool = True

    def ssl_context(self) -> ssl.SSLContext | None:
        if self.tls == "plain":
            return None
        if self.tls == "default":
            return client_tls(own_dir=self.own_ca_dir)
        return client_tls(ca_file=self.tls)

    @staticmethod
    def for_service(name: str, rata: str | None = None) -> "ClientOptions":
        """Options for a service in a rata install's rmp.json."""
        cfg, svc = service(name, rata)
        c = svc["connect"]
        tls = {"off": "plain", "default": "default"}.get(c["tls"]) or str(Path(cfg["public"], c["cert"]))
        secret = read_secret(cfg["private"], c["secret"])[0] if c.get("secret") else None
        return ClientOptions(
            host=c["host"],
            port=c["port"],
            tls=tls,
            own_ca_dir=cfg["public"],
            secret=secret,
            connect_timeout=c["connect_timeout_ms"] / 1000,
            request_timeout=c["request_timeout_ms"] / 1000,
            max_message=c["max_message"],
            nodelay=svc.get("tuning", {}).get("nodelay", True),
        )


def _default_server() -> str:
    from . import __version__  # here, once the package has loaded

    return f"rata-rmp {__version__} (python)"


@dataclass
class ServerOptions:
    """How a server runs."""

    service: str = ""
    server: str = field(default_factory=_default_server)  # what `info` reports
    listen: list[str] = field(default_factory=lambda: [f"127.0.0.1:{_wire.DEFAULT_PORT}"])
    tls: ssl.SSLContext | None = None
    secrets: list[tuple[str, str]] = field(default_factory=list)  # (name, secret)
    max_message: int = 1 << 20
    max_inflight: int = 64
    handshake_timeout: float = 5.0
    ping: float = 30.0
    workers: int = 2

    @staticmethod
    def for_service(name: str, rata: str | None = None) -> "ServerOptions":
        """Options for a local service in a rata install's rmp.json."""
        cfg, svc = service(name, rata)
        s = svc.get("serve")
        if s is None:
            raise RmpError("invalid_argument", f"{name} is a remote service")
        private = cfg["private"]
        secrets = [(f, text) for f in s["secrets"] for text in read_secret(private, f, first_only=False)]
        tls = server_tls(str(Path(private, "host.crt")), str(Path(private, "host.key"))) if s["tls"] else None
        return ServerOptions(
            service=name,
            listen=s["listen"],
            tls=tls,
            secrets=secrets,
            max_message=s["max_message"],
            max_inflight=s["max_inflight"],
            handshake_timeout=s["handshake_timeout_ms"] / 1000,
            ping=s["ping_ms"] / 1000,
            workers=max(1, s["workers"]),
        )
