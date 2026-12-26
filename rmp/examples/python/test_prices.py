"""Tests for the example PRICES service, run in-process with no rata install.
docs/develop/languages/python.md shows them under "Testing".

    python -m unittest test_prices
"""

from __future__ import annotations

import time
import unittest

from rata_rmp import Client, ClientOptions, RmpError, ServerOptions

from prices_server import STALE_AFTER, Prices, make_server


# [doc: test]
class PricesTest(unittest.TestCase):
    def setUp(self) -> None:
        # Port 0: the system picks a free port. No TLS and no secret.
        self.prices = Prices()
        self.server = make_server(ServerOptions(service="PRICES", listen=["127.0.0.1:0"]), self.prices)
        self.server.start()
        self.client = Client.connect(ClientOptions("127.0.0.1", self.server.port()))

    def tearDown(self) -> None:
        self.client.close()
        self.server.stop()

    def test_price(self) -> None:
        reply = self.client.request("price", "AAPL")
        self.assertEqual(reply.status, "ok")
        self.assertEqual(reply.content, {"symbol": "AAPL", "price": 187.5})

    def test_unknown_symbol(self) -> None:
        reply = self.client.request("price", "XYZ")
        self.assertEqual(reply.status, "error")
        self.assertEqual(reply.error[0].code, "unknown_symbol")

    def test_big_move_needs_confirming(self) -> None:
        change = {"symbol": "AAPL", "price": 250}
        reply = self.client.request("set", change)
        self.assertEqual((reply.status, [i.code for i in reply.error]), ("warn", ["big_move"]))
        self.assertEqual(self.client.request("price", "AAPL").content["price"], 187.5)  # unchanged

        reply = self.client.request("set", change, ignore=["big_move"])
        self.assertEqual(reply.status, "ok")
        self.assertEqual(self.client.request("price", "AAPL").content["price"], 250)

    def test_status(self) -> None:
        self.assertEqual(self.client.status().level, "ok")
        self.prices.changed = time.monotonic() - STALE_AFTER - 1
        st = self.client.status()
        self.assertEqual(st.level, "warn")
        self.assertIn("stale", st.summary)
# [/doc]

    def test_invalid_content(self) -> None:
        for content in [None, {"symbol": "AAPL"}, {"symbol": "AAPL", "price": True}, {"symbol": "AAPL", "price": -1}]:
            reply = self.client.request("set", content)
            self.assertEqual((reply.status, reply.error[0].code), ("error", "invalid_content"), content)
        self.assertEqual(self.client.request("price", 42).error[0].code, "invalid_content")

    def test_new_symbol_warns(self) -> None:
        change = {"symbol": "TSLA", "price": 300}
        self.assertEqual(self.client.request("set", change).error[0].code, "new_symbol")
        self.assertEqual(self.client.request("set", change, ignore=["new_symbol"]).status, "ok")
        self.assertEqual(self.client.request("price", "TSLA").content["price"], 300)

    def test_small_move_needs_no_confirming(self) -> None:
        self.assertEqual(self.client.request("set", {"symbol": "MSFT", "price": 420}).status, "ok")

    def test_report_and_info(self) -> None:
        self.assertEqual(self.client.request("report").content, {"count": 3, "average": 242.25})
        info = self.client.request("info").content
        self.assertEqual(info["server"], "prices-example 1.0")
        self.assertEqual(info["topics"], ["info", "ping", "price", "report", "set", "status"])

    def test_unknown_topic(self) -> None:
        reply = self.client.request("nope")
        self.assertEqual((reply.status, reply.error[0].code), ("error", "unknown_topic"))

    def test_stop_aborts_clients(self) -> None:
        self.server.stop()
        with self.assertRaises(RmpError) as e:
            self.client.request("price", "AAPL")
        # Usually the abort; on Windows a reset can arrive first and lose it.
        self.assertIn(e.exception.code, ("shutdown", "closed", "connect_failed"))


if __name__ == "__main__":
    unittest.main()
