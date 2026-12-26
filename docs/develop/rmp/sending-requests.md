# 48. Sending requests

<!-- nav -->
[← 47. Connecting](connecting.md) · [Contents](../../README.md) · [49. Serving topics →](serving-topics.md)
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
**In code:** [Rust](../rust/rmp.md#sending-requests) · [C](../c/rmp.md#sending-requests) · [C++](../cpp/rmp.md#sending-requests) · [Python](../python/rmp.md#sending-requests) · [JavaScript](../js/rmp.md#sending-requests) · [Java](../java/rmp.md#sending-requests)
<!-- /in-code -->

<!-- nav -->
[← 47. Connecting](connecting.md) · [Contents](../../README.md) · [49. Serving topics →](serving-topics.md)
<!-- /nav -->
