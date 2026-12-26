"""The example PRICES client with asyncio. RATA must name the rata install
that runs PRICES. docs/rmp/languages/python.md walks through it."""

from __future__ import annotations

import asyncio
import sys

from rata_rmp import AsyncClient, RmpError


# [doc: async]
async def main() -> int:
    try:
        client = await AsyncClient.connect_service("PRICES")
    except RmpError as e:
        print(f"PRICES: {e.message} ({e.code})", file=sys.stderr)
        return 1
    try:
        reply = await client.request("price", "MSFT")
        print("MSFT:", reply.content["price"])

        # Several at once: send them all, then read the replies.
        symbols = ["AAPL", "MSFT", "NVDA"]
        for symbol in symbols:
            await client.send("price", id=symbol, content=symbol)
        replies = [await client.recv() for _ in symbols]
        print(", ".join(f"{r.id} {r.content['price']}" for r in sorted(replies, key=lambda r: r.id)))

        st = await client.status()
        print(f"status: {st.level} {st.summary}")
    finally:
        await client.close()
    return 0
# [/doc]


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
