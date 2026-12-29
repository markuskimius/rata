"""PRICES: an example RMP service that keeps a table of prices.

docs/develop/python/rmp.md walks through it. Run it under rata (see "Running under
rata" there), or by hand with RATA set to a rata install whose
service.toml has a PRICES service with a port:

    python prices_server.py
"""

from __future__ import annotations

import signal
import threading
import time

from typing import Any

from rata.rmp import Reply, Request, Server, ServerOptions, ServiceStatus

STALE_AFTER = 60.0  # seconds without a change before `status` warns


# [doc: state]
class Prices:
    """The service's state. Handlers run on several threads at once, so
    every use of it holds the lock."""

    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.table = {"AAPL": 187.5, "MSFT": 410.25, "NVDA": 129.0}
        self.changed = time.monotonic()
# [/doc]


def make_server(options: ServerOptions, prices: Prices | None = None) -> Server:
    """The PRICES server with its topics, not yet started."""
    prices = prices or Prices()
    # [doc: server]
    options.server = "prices-example 1.0"  # what `info` reports as the program
    server = Server(options)
    # [/doc]

    # [doc: price]
    @server.topic("price")
    def price(req: Request) -> Reply | dict[str, Any]:
        symbol = req.content
        if not isinstance(symbol, str):
            return Reply.failure("invalid_content", 'send a symbol, such as "AAPL"')
        with prices.lock:
            value = prices.table.get(symbol)
        if value is None:
            return Reply.failure("unknown_symbol", f"no price for {symbol}", {"symbol": symbol})
        return {"symbol": symbol, "price": value}
    # [/doc]

    # [doc: set]
    @server.topic("set")
    def set_price(req: Request) -> Reply | dict[str, Any] | None:
        content = req.content if isinstance(req.content, dict) else {}
        symbol, value = content.get("symbol"), content.get("price")
        checks = req.checks()
        if not isinstance(symbol, str) or isinstance(value, bool) or not isinstance(value, (int, float)) or value <= 0:
            checks.error("invalid_content", 'send {"symbol": ..., "price": ...} with a positive price')
            return checks.finish()
        with prices.lock:
            old = prices.table.get(symbol)
            if old is None:
                checks.warn("new_symbol", f"{symbol} has no price yet")
            elif abs(value - old) / old > 0.10:
                checks.warn("big_move", f"{symbol} moves {abs(value - old) / old:.0%}, from {old} to {value}")
            if (stop := checks.finish()) is not None:
                return stop  # errors, or warnings the client didn't ignore
            prices.table[symbol] = value
            prices.changed = time.monotonic()
        return {"symbol": symbol, "price": value}
    # [/doc]

    # [doc: primary-only]
    # In a cluster, only the primary's copy changes prices: on any other
    # node, `set` answers `not_primary`, and a client that follows the
    # primary connects to it. Outside a cluster, this changes nothing.
    server.primary_only("set")
    # [/doc]

    # [doc: report]
    @server.topic("report", slow=True)
    def report(req: Request) -> dict[str, Any]:
        time.sleep(0.2)  # stands for slow work: a database, a file, another service
        with prices.lock:
            values = list(prices.table.values())
        return {"count": len(values), "average": round(sum(values) / len(values), 2)}
    # [/doc]

    # [doc: status]
    @server.status
    def status() -> ServiceStatus:
        with prices.lock:
            count, age = len(prices.table), time.monotonic() - prices.changed
        if age > STALE_AFTER:
            return ServiceStatus.warn(f"prices stale: no change for {age:.0f}s", symbols=count, age_secs=round(age))
        return ServiceStatus.ok(f"{count} prices, changed {age:.0f}s ago", symbols=count, age_secs=round(age))
    # [/doc]

    return server


# [doc: main]
def main() -> None:
    server = make_server(ServerOptions.for_service("PRICES"))  # settings from $RATA

    stop = threading.Event()
    signal.signal(signal.SIGTERM, lambda *_: stop.set())  # `rata stop` on Unix
    if hasattr(signal, "SIGBREAK"):
        signal.signal(signal.SIGBREAK, lambda *_: stop.set())  # `rata stop` on Windows

    server.start()
    print(f"PRICES serving on port {server.port()}", flush=True)
    try:
        while not stop.wait(1):  # a timeout, so Windows delivers signals
            pass
    except KeyboardInterrupt:
        pass
    server.stop()  # clients get an abort with `shutdown`
# [/doc]


if __name__ == "__main__":
    main()
