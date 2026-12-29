# 96. RMP errors a client sees

<!-- nav -->
[← 95. The RMP protocol](rmp-protocol.md) · [Contents](../README.md) · [97. The monitor's topics →](monitor-topics.md)
<!-- /nav -->

Every library reports a failed call with an error code, and a failed
request with a reply whose status is `error`. This chapter says what each
code means to a client and what to do about it; the
[protocol](rmp-protocol.md#error-codes) defines them.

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
| `not_primary` | In a cluster: this server's node isn't the PRIMARY, for a client that wants the primary or a topic only the primary serves | A client that follows the primary reconnects by itself; send the request again |
| `no_primary` | In a cluster: no node serves the service as the primary, or none was found within `reconnect_timeout` | Check `rata node`; a failover may be under way |
| `invalid_argument` | A bad argument or setting, found before anything is sent: an unknown service name, `RATA` not set, an unreadable `.secret` file | Fix the call or the install's settings |

`unknown_topic`, `busy`, and `handler_failed` come back as replies with
status `error`, and `status()` raises them, with `invalid_status`, as
errors. The others fail the connection or the call itself.

<!-- nav -->
[← 95. The RMP protocol](rmp-protocol.md) · [Contents](../README.md) · [97. The monitor's topics →](monitor-topics.md)
<!-- /nav -->
