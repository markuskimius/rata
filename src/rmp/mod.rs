//! RMP, the rata messaging protocol: JSON messages over WebSocket over TCP,
//! with optional TLS. See `docs/reference/rmp-protocol.md` for the protocol and
//! `docs/design/rmp.md` for the reasons behind it. `docs/develop/rust/rmp.md` is the
//! programming guide, with tested examples.
//!
//! - [`server`]: a server that answers requests on topics.
//! - [`client`]: a blocking client; [`shared`]: a client many threads
//!   can use at once, each waiting for its own reply.
//! - [`msg`]: the messages; [`ws`]: WebSocket framing; [`auth`]: secrets
//!   and the challenge/response; [`id`]: generated request ids.
//! - [`status`]: the `status` topic convention (`level` and `summary`).
//! - [`signal`]: waiting for `rata stop` (SIGTERM, CTRL_BREAK) or ^C.
//! - [`setup`]: options from a rata install's configuration (also
//!   [`ClientOptions::for_service`](client::ClientOptions::for_service),
//!   [`ServerOptions::for_service`](server::ServerOptions::for_service), and
//!   [`Client::connect_service`](client::Client::connect_service)).
//! - [`Error`]: what the client and the by-name helpers fail with: a code
//!   and a message.
//!
//! Status: the protocol is a draft and may change before release.

pub mod auth;
pub mod client;
pub mod conformance;
pub mod id;
pub mod keys;
pub mod msg;
pub mod node;
pub mod owner;
pub mod pki;
pub mod sched;
pub mod server;
pub mod setup;
pub mod shared;
pub mod signal;
pub mod sock;
pub mod status;
pub mod ws;

pub use client::Error;

#[cfg(test)]
mod tests;
