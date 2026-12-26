"""The example PRICES client with asyncio. RATA must name the rata install
that runs PRICES. docs/develop/languages/python.md walks through it."""

from __future__ import annotations

import asyncio
import sys

from rata_rmp import AsyncClient, RmpError


# [doc: async]
async def main() -> int:
    try:
        async with await AsyncClient.connect_service("PRICES") as client:
            reply = await client.request("price", "MSFT")
            print("MSFT:", reply.content["price"])

            # Several at once on the one connection: each reply goes to its own request.
            symbols = ["AAPL", "MSFT", "NVDA"]
            replies = await asyncio.gather(*(client.request("price", s) for s in symbols))
            print(", ".join(f"{s} {r.content['price']}" for s, r in zip(symbols, replies)))

            st = await client.status()
            print(f"status: {st.level} {st.summary}")
    except RmpError as e:
        print(f"PRICES: {e.message} ({e.code})", file=sys.stderr)
        return 1
    return 0
# [/doc]


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
