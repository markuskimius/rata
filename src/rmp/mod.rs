//! RMP, the rata messaging protocol: JSON messages over WebSocket over TCP,
//! with optional TLS. See `docs/rmp/reference/protocol.md` for the protocol and
//! `docs/design/rmp.md` for the reasons behind it. `docs/rmp/languages/rust.md` is the
//! programming guide, with tested examples.
//!
//! - [`server`]: a server that answers requests on topics.
//! - [`client`]: a blocking client.
//! - [`msg`]: the messages; [`ws`]: WebSocket framing; [`auth`]: secrets
//!   and the challenge/response; [`id`]: generated request ids.
//! - [`status`]: the `status` topic convention (`level` and `summary`).
//!
//! Status: the protocol is a draft and may change before release.

pub mod auth;
pub mod client;
pub mod conformance;
pub mod id;
pub mod keys;
pub mod msg;
pub mod owner;
pub mod pki;
pub mod sched;
pub mod server;
pub mod setup;
pub mod sock;
pub mod status;
pub mod ws;

#[cfg(test)]
mod tests;
