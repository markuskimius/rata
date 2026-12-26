# 34. Testing

<!-- nav -->
[← 33. TLS and secrets](tls-and-secrets.md) · [Contents](../../README.md) · [35. Running under rata →](running-under-rata.md)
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

   It exits 0, 1, or 2 for a reply whose status is `ok`, `warn`, or
   `error`, and 3 if the request couldn't be made, so scripts can use it
   too.

<!-- in-code -->
**In code:** [Rust](../../rmp/languages/rust.md#testing) · [C](../../rmp/languages/c.md#testing) · [C++](../../rmp/languages/cpp.md#testing) · [Python](../../rmp/languages/python.md#testing) · [JavaScript](../../rmp/languages/js.md#testing) · [Java](../../rmp/languages/java.md#testing)
<!-- /in-code -->

<!-- nav -->
[← 33. TLS and secrets](tls-and-secrets.md) · [Contents](../../README.md) · [35. Running under rata →](running-under-rata.md)
<!-- /nav -->
