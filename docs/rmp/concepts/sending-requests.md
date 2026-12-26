# 28. Sending requests

<!-- nav -->
[← 27. Connecting](connecting.md) · [Contents](../../README.md) · [29. Serving topics →](serving-topics.md)
<!-- /nav -->

There are two ways to send:

- **Request and wait.** The library makes up an id, sends the request, and
  returns its reply. This is what most code needs.
- **Send now, read later.** Send several requests without waiting, then
  read the replies. Replies may come back **in any order**, so give each
  request its own `id` and match the replies by it. Ids are any string up
  to 128 bytes; the service copies them into the reply and gives them no
  other meaning.

A client waits `request_timeout` (10 s by default) for a reply, then fails
with `timeout`.

<!-- in-code -->
**In code:** [Rust](../../rmp/languages/rust.md#sending-requests) · [C](../../rmp/languages/c.md#sending-requests) · [C++](../../rmp/languages/cpp.md#sending-requests) · [Python](../../rmp/languages/python.md#sending-requests) · [JavaScript](../../rmp/languages/js.md#sending-requests) · [Java](../../rmp/languages/java.md#sending-requests)
<!-- /in-code -->

<!-- nav -->
[← 27. Connecting](connecting.md) · [Contents](../../README.md) · [29. Serving topics →](serving-topics.md)
<!-- /nav -->
