# 50. Warnings and errors

<!-- nav -->
[← 49. Serving topics](serving-topics.md) · [Contents](../../README.md) · [51. Slow work →](slow-work.md)
<!-- /nav -->

Use an **error** for a request that can't be carried out: bad content, an
unknown symbol. Use a **warning** for a request that *could* be carried
out but probably shouldn't without a second look: a price that moves 33%,
a query over a year of data. A warning gives the client a choice:

```text
→ set {"symbol": "AAPL", "price": 250}
← warn   big_move: AAPL moves 33%, from 187.5 to 250
→ set {"symbol": "AAPL", "price": 250}   ignore ["big_move"]
← ok     {"symbol": "AAPL", "price": 250}
```

The client sends the request again with the warning's code in `ignore`.
The service keeps nothing between the two: the second request is checked
from the start, so a different warning still stops it.

Every library has a **checks** helper for this. Check everything first,
recording each problem as a warning or an error, then ask the helper
whether to go on. It returns nothing if the request may go ahead, or the
reply to send: every error and every warning not in `ignore`, errors
first, whatever order they were found in. So a client sees all the
problems at once, not one per attempt.

Codes are your own, except for the [standard ones](../../reference/rmp-protocol.md#error-codes):
use `invalid_content` for content that doesn't fit the topic.

<!-- in-code -->
**In code:** [Rust](../rust/rmp.md#warnings-and-errors) · [C](../c/rmp.md#warnings-and-errors) · [C++](../cpp/rmp.md#warnings-and-errors) · [Python](../python/rmp.md#warnings-and-errors) · [JavaScript](../js/rmp.md#warnings-and-errors) · [Java](../java/rmp.md#warnings-and-errors)
<!-- /in-code -->

<!-- nav -->
[← 49. Serving topics](serving-topics.md) · [Contents](../../README.md) · [51. Slow work →](slow-work.md)
<!-- /nav -->
