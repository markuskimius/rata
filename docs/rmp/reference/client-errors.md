# 18. Errors a client sees

<!-- nav -->
[← 17. The protocol](protocol.md) · [Contents](../README.md) · [Appendix A. Glossary →](../glossary.md)
<!-- /nav -->

Every library reports a failed call with an error code, and a failed
request with a reply whose status is `error`. This chapter says what each
code means to a client and what to do about it; the
[protocol](protocol.md#error-codes) defines them.

A library raises or returns an error with a code. Codes are stable; test
them, not the messages.

| Code | Meaning | What to do |
|---|---|---|
| `connect_failed` | No connection: wrong host or port, or the service isn't running | Check `rata status`; retry later |
| `tls_mismatch` | One end uses TLS and the other doesn't | Match `cert` on both ends |
| `untrusted_cert` | The server's certificate isn't from a trusted authority | Copy its `ca.crt` and name it in `cert` |
| `cert_name` | The certificate doesn't name the host connected to | Connect by a name in it, or add one with `cert_names` |
| `auth_required`, `auth_invalid` | No secret, or the wrong one | Copy the service's `.secret` file |
| `timeout` | No reply within `request_timeout` | The reply may still come later; to be safe, connect again |
| `closed`, `shutdown` | The connection is over | Connect again |
| `unknown_topic` | The service has no such topic | |
| `busy` | Too many requests waiting on this connection | Wait for replies before sending more |
| `handler_failed` | The service failed while handling the request | See the service's log |
| `invalid_status` | A `status` answer without a valid `level` | |

The first group fails the connection or the call; the last four come back
as replies with status `error` (from `status()`, as errors).

<!-- nav -->
[← 17. The protocol](protocol.md) · [Contents](../README.md) · [Appendix A. Glossary →](../glossary.md)
<!-- /nav -->
