# 53. Testing a service

<!-- nav -->
[← 52. Reporting status](status.md) · [Contents](../../README.md) · [54. Running your service under rata →](running-under-rata.md)
<!-- /nav -->

Test a service in two layers:

1. **In-process tests.** Start the server inside the test, listening on
   `127.0.0.1` port 0 (the system picks a free port) with no TLS and no
   secret, and connect a client to it directly. Test each topic through
   the client, as other programs will use it: content, warnings and
   `ignore`, errors, and `status`.
2. **By hand, against the running service.** `rmp test` sends one request
   to any service by name and prints the reply:

   ```text
   $ rmp test PRICES price '"AAPL"'
   $ rmp test PRICES set '{"symbol":"AAPL","price":250}' --ignore big_move
   $ rmp test PRICES status -v
   ```

   Its exit code follows the reply's status, so scripts can use it too.
   [Trying services with rmp test](../../rmp/rmp-test.md) shows it in full.

The Testing section of each language chapter shows in-process tests of
PRICES.

<!-- in-code -->
**In code:** [Rust](../rust/rmp.md#testing) · [C](../c/rmp.md#testing) · [C++](../cpp/rmp.md#testing) · [Python](../python/rmp.md#testing) · [JavaScript](../js/rmp.md#testing) · [Java](../java/rmp.md#testing)
<!-- /in-code -->

<!-- nav -->
[← 52. Reporting status](status.md) · [Contents](../../README.md) · [54. Running your service under rata →](running-under-rata.md)
<!-- /nav -->
