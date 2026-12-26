"""The parts of WebSocket (RFC 6455) RMP uses, and RMP's message shapes.

No I/O here: callers feed bytes in and send what comes out. RMP sends one
complete JSON message per text frame, so fragmented frames are refused.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import json
import os
import struct
from typing import Any

SUBPROTOCOL = "rmp.1+json"
DEFAULT_PORT = 7767
MAX_HEAD = 16 * 1024
_GUID = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11"

OP_CONT, OP_TEXT, OP_BINARY, OP_CLOSE, OP_PING, OP_PONG = 0x0, 0x1, 0x2, 0x8, 0x9, 0xA

# Close codes (docs/reference/rmp-protocol.md, "Close codes").
CLOSE_NORMAL = 1000
CLOSE_GOING_AWAY = 1001
CLOSE_PROTOCOL = 1002
CLOSE_UNSUPPORTED = 1003
CLOSE_INVALID_DATA = 1007
CLOSE_POLICY = 1008
CLOSE_TOO_BIG = 1009
CLOSE_AUTH_FAILED = 4001
CLOSE_HANDSHAKE_TIMEOUT = 4002

SECRET_PREFIX = "rmp1_"


class FrameError(Exception):
    """A frame was refused: `code` is the close code to answer with."""

    def __init__(self, code: int, message: str, size: int = 0):
        super().__init__(message)
        self.code = code
        self.size = size


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def accept_key(key: str) -> str:
    return base64.b64encode(hashlib.sha1(key.strip().encode() + _GUID).digest()).decode()


def head_end(buf: bytes | bytearray) -> int:
    """Where an HTTP head ends (after the blank line), or -1."""
    i = buf.find(b"\r\n\r\n")
    return -1 if i < 0 else i + 4


def _headers(head: str) -> dict[str, str]:
    out = {}
    for line in head.split("\r\n")[1:]:
        if ":" in line:
            k, v = line.split(":", 1)
            out[k.strip().lower()] = v.strip()
    return out


def _has_token(value: str | None, token: str) -> bool:
    return value is not None and any(t.strip().lower() == token.lower() for t in value.split(","))


def accept(head: bytes) -> tuple[bool, bytes]:
    """Check a client's upgrade request. Returns (ok, response to send)."""

    def bad(status: str, why: str) -> tuple[bool, bytes]:
        body = why.encode()
        return False, (
            f"HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {len(body)}\r\n"
            f"Connection: close\r\n\r\n"
        ).encode() + body

    try:
        text = head.decode()
    except UnicodeDecodeError:
        return bad("400 Bad Request", "not UTF-8")
    if not text.startswith("GET "):
        return bad("405 Method Not Allowed", "RMP needs a WebSocket upgrade (GET)")
    h = _headers(text)
    if not _has_token(h.get("upgrade"), "websocket") or not _has_token(h.get("connection"), "upgrade"):
        return bad("426 Upgrade Required", "RMP is a WebSocket protocol")
    if h.get("sec-websocket-version") != "13":
        return bad("426 Upgrade Required", "WebSocket version 13 is required")
    key = h.get("sec-websocket-key")
    if not key:
        return bad("400 Bad Request", "no Sec-WebSocket-Key")
    if not _has_token(h.get("sec-websocket-protocol"), SUBPROTOCOL):
        return bad("400 Bad Request", "the client must offer subprotocol rmp.1+json")
    return True, (
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
        f"Sec-WebSocket-Accept: {accept_key(key)}\r\nSec-WebSocket-Protocol: {SUBPROTOCOL}\r\n\r\n"
    ).encode()


def request(host: str, key: str) -> bytes:
    return (
        f"GET / HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
        f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
        f"Sec-WebSocket-Protocol: {SUBPROTOCOL}\r\n\r\n"
    ).encode()


def check_response(head: bytes, body: bytes, key: str) -> str | None:
    """None if the server accepted the upgrade, else why not."""
    text = head.decode(errors="replace")
    status = text.split("\r\n", 1)[0]
    if not status.startswith("HTTP/1.1 101"):
        more = body.decode(errors="replace").strip()
        return f"{status}: {more}" if more else status
    h = _headers(text)
    if h.get("sec-websocket-accept") != accept_key(key):
        return "the server's Sec-WebSocket-Accept is wrong"
    if h.get("sec-websocket-protocol") != SUBPROTOCOL:
        return "the server didn't confirm subprotocol rmp.1+json"
    return None


def _xor(data: bytes, mask: bytes) -> bytes:
    if not data:
        return b""
    n = len(data)
    key = (mask * (n // 4 + 1))[:n]
    return (int.from_bytes(data, "big") ^ int.from_bytes(key, "big")).to_bytes(n, "big")


def encode(opcode: int, payload: bytes, mask: bool) -> bytes:
    """A frame. Clients mask; servers don't."""
    n = len(payload)
    m = 0x80 if mask else 0
    if n < 126:
        head = struct.pack("!BB", 0x80 | opcode, m | n)
    elif n <= 0xFFFF:
        head = struct.pack("!BBH", 0x80 | opcode, m | 126, n)
    else:
        head = struct.pack("!BBQ", 0x80 | opcode, m | 127, n)
    if mask:
        key = os.urandom(4)
        return head + key + _xor(payload, key)
    return head + payload


def decode(buf: bytearray, masked: bool, max_size: int) -> tuple[int, bytes] | None:
    """Take one frame from the start of `buf`: (opcode, payload), or None if
    it isn't complete. Raises FrameError for what RMP refuses."""
    if len(buf) < 2:
        return None
    b0, b1 = buf[0], buf[1]
    fin, op = b0 & 0x80, b0 & 0x0F
    if b0 & 0x70:
        raise FrameError(CLOSE_PROTOCOL, "reserved bits set (extensions aren't used)")
    if op == OP_CONT or (op in (OP_TEXT, OP_BINARY) and not fin):
        raise FrameError(CLOSE_PROTOCOL, "fragmented message")
    if op not in (OP_TEXT, OP_BINARY, OP_CLOSE, OP_PING, OP_PONG):
        raise FrameError(CLOSE_PROTOCOL, "unknown opcode")
    control = op & 0x08
    if control and not fin:
        raise FrameError(CLOSE_PROTOCOL, "fragmented control frame")
    if bool(b1 & 0x80) != masked:
        raise FrameError(CLOSE_PROTOCOL, "client frame not masked" if masked else "server frame masked")
    n, pos = b1 & 0x7F, 2
    if n == 126:
        if len(buf) < 4:
            return None
        n, pos = struct.unpack_from("!H", buf, 2)[0], 4
    elif n == 127:
        if len(buf) < 10:
            return None
        n, pos = struct.unpack_from("!Q", buf, 2)[0], 10
    if control and n > 125:
        raise FrameError(CLOSE_PROTOCOL, "control frame too long")
    if n > max_size:
        raise FrameError(CLOSE_TOO_BIG, f"message of {n} bytes exceeds {max_size}", n)
    key = b""
    if masked:
        if len(buf) < pos + 4:
            return None
        key, pos = bytes(buf[pos : pos + 4]), pos + 4
    end = pos + n
    if len(buf) < end:
        return None
    payload = bytes(buf[pos:end])
    del buf[:end]
    return op, _xor(payload, key) if masked else payload


def close_payload(code: int, reason: str = "") -> bytes:
    r = reason.encode()[:123]
    while r:
        try:
            r.decode()
            break
        except UnicodeDecodeError:
            r = r[:-1]
    return struct.pack("!H", code) + r


def close_code(payload: bytes) -> int | None:
    return struct.unpack_from("!H", payload)[0] if len(payload) >= 2 else None


# ---------------------------------------------------------------- messages


def dumps(obj: Any) -> str:
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"))


def request_message(topic: str, id: str | None, ignore: list[str], content_json: str | None) -> str:
    """A request, fields in the documented order. `content_json` must be JSON."""
    parts = ['{"type":"request","topic":', dumps(topic)]
    if id is not None:
        parts += [',"id":', dumps(id)]
    if ignore:
        parts += [',"ignore":', dumps(list(ignore))]
    if content_json is not None:
        parts += [',"content":', content_json]
    parts.append("}")
    return "".join(parts)


def reply_ok(topic: str | None, id: str | None, content_json: str | None) -> str:
    parts = ['{"type":"reply"']
    if topic is not None:
        parts += [',"topic":', dumps(topic)]
    if id is not None:
        parts += [',"id":', dumps(id)]
    parts.append(',"status":"ok"')
    if content_json is not None:
        parts += [',"content":', content_json]
    parts.append("}")
    return "".join(parts)


def reply_issues(topic: str | None, id: str | None, issues: list[dict[str, Any]]) -> str:
    status = "error" if any(i["level"] == "error" for i in issues) else "warn"
    ordered = sorted(issues, key=lambda i: 0 if i["level"] == "error" else 1)
    parts = ['{"type":"reply"']
    if topic is not None:
        parts += [',"topic":', dumps(topic)]
    if id is not None:
        parts += [',"id":', dumps(id)]
    parts += [f',"status":"{status}","error":', dumps(ordered), "}"]
    return "".join(parts)


def abort(code: str, message: str) -> str:
    return dumps({"type": "abort", "abort": [{"code": code, "message": message}]})


def challenge(nonce: str) -> str:
    return dumps({"type": "challenge", "nonce": nonce})


def response(proof: str) -> str:
    return dumps({"type": "response", "proof": proof})


# ---------------------------------------------------------------- secrets


def nonce() -> str:
    return b64url(os.urandom(16))


def new_secret() -> str:
    """A new secret: rmp1_ and 32 random bytes in base64url."""
    return SECRET_PREFIX + b64url(os.urandom(32))


def proof(secret: str, nonce_text: str) -> str:
    """HMAC-SHA256 keyed with the secret's text, of the nonce's text."""
    return b64url(hmac.new(secret.encode(), nonce_text.encode(), hashlib.sha256).digest())


def valid_secret(s: str) -> bool:
    rest = s[len(SECRET_PREFIX) :] if s.startswith(SECRET_PREFIX) else None
    ok = set("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_")
    return rest is not None and len(rest) == 43 and set(rest) <= ok


def parse_secrets(name: str, text: str) -> list[str]:
    """The secrets in a .secret file: one per line; # comments and blank
    lines ignored."""
    out = []
    for i, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if not valid_secret(line):
            raise ValueError(f"{name}:{i}: not an RMP secret (expected rmp1_ and 43 base64url characters)")
        out.append(line)
    if not out:
        raise ValueError(f"{name}: no secret in the file")
    return out


def verify(secrets: list[tuple[str, str]], nonce_text: str, proof_text: str) -> str | None:
    """The name of the secret (name, text) whose proof matches, or None."""
    found = None
    for name, text in secrets:
        if hmac.compare_digest(proof(text, nonce_text), proof_text) and found is None:
            found = name
    return found


def valid_topic(s: str) -> bool:
    return 0 < len(s) <= 128 and all(c.isascii() and (c.isalnum() or c == "_") for c in s)
