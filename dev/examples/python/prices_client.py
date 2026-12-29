"""Ask the example PRICES service for prices, change one, and read its status.

docs/develop/python/rmp.md walks through it. RATA must name the rata install that
runs PRICES.

    python prices_client.py              # connect by name, from $RATA
    python prices_client.py --yes        # also confirm warnings
    python prices_client.py --direct     # build the options by hand
"""

from __future__ import annotations

import os
import sys

from rata.rmp import Client, ClientOptions, Issue, RmpError, read_secrets


# [doc: connect]
def connect() -> Client:
    """Connect to PRICES with its settings from the rata install in $RATA:
    host, port, TLS, and the secret to prove."""
    return Client.connect_service("PRICES")
# [/doc]


# [doc: connect-direct]
def connect_direct(port: int) -> Client:
    """The same connection, with the options written out."""
    public = os.path.join(os.environ["RATA"], "work", "public")
    secret_file = os.path.join(os.environ["RATA"], "work", "private", "prices.secret")
    opts = ClientOptions(
        "localhost",
        port,
        tls="default",  # the OS's authorities, plus ca.crt in own_ca_dir
        own_ca_dir=public,  # this install's own authority
        secret=read_secrets(secret_file)[0],  # a client proves the first one
        request_timeout=5.0,
    )
    return Client.connect(opts)
# [/doc]


# [doc: price]
def show_price(client: Client, symbol: str) -> None:
    reply = client.request("price", symbol)
    if reply.status == "ok":
        print(f"{symbol}: {reply.content['price']}")
    else:
        print_issues(symbol, reply.error)


def print_issues(what: str, issues: list[Issue]) -> None:
    for issue in issues:
        print(f"{what}: {issue.level}: {issue.message} ({issue.code})")
# [/doc]


# [doc: set]
def set_price(client: Client, symbol: str, price: float, confirmed: bool) -> bool:
    content = {"symbol": symbol, "price": price}
    reply = client.request("set", content)
    if reply.status == "warn":
        # Not carried out. If the user agrees, send it again, ignoring the warnings.
        print_issues(symbol, reply.error)
        if not confirmed:
            return False
        reply = client.request("set", content, ignore=[i.code for i in reply.error])
    if reply.status != "ok":
        print_issues(symbol, reply.error)
        return False
    print(f"{symbol}: set to {reply.content['price']}")
    return True
# [/doc]


# [doc: pipeline]
def show_prices(client: Client, symbols: list[str]) -> None:
    """Send every request first, then read the replies. They may come back
    in any order, so each request gets its own id."""
    for symbol in symbols:
        client.send("price", id=symbol, content=symbol)
    prices: dict[str | None, float | None] = {}  # by id
    for _ in symbols:
        reply = client.recv()
        prices[reply.id] = reply.content["price"] if reply.status == "ok" else None
    print(", ".join(f"{s} {prices[s]}" for s in symbols))
# [/doc]


# [doc: status]
def show_status(client: Client) -> None:
    try:
        st = client.status()
    except RmpError as e:
        if e.code != "unknown_topic":
            raise
        print("PRICES has no status topic")
        return
    print(f"status: {st.level} {st.summary} {st.fields}")
# [/doc]


# [doc: node]
def show_node(client: Client) -> None:
    """Which node's copy of PRICES answers, in a cluster."""
    node = client.node
    if node is None:
        print("PRICES isn't in a cluster")
    else:
        print(f"PRICES on {node.node} ({node.state}, epoch {node.epoch})")
# [/doc]


# [doc: main]
def main(argv: list[str]) -> int:
    try:
        client = connect_direct(int(argv[argv.index("--direct") + 1])) if "--direct" in argv else connect()
        with client:
            show_node(client)
            show_price(client, "AAPL")
            show_price(client, "XYZ")
            set_price(client, "AAPL", 250.0, confirmed="--yes" in argv)
            show_prices(client, ["AAPL", "MSFT", "NVDA"])
            print("report:", client.request("report").content)
            show_status(client)
    except RmpError as e:
        print(f"PRICES: {e.message} ({e.code})", file=sys.stderr)
        return 1
    return 0
# [/doc]


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
