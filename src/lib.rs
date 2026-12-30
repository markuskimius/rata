//! # rata
//!
//! Start, stop, and monitor long-running services.
//!
//! This crate is both the `rata` command-line tool and a library for
//! programs that work with rata installs.
//!
//! Services are defined in `$RATA/work/cfg/service.toml`. A service is
//! running when a process owned by the current user has a command line that
//! exactly matches the service's `psline` (or its `start` command). See
//! [`cmdline`] for the exact matching rules.
//!
//! ## Features
//!
//! | Feature | Default | Provides |
//! |---|---|---|
//! | *(none)* | | [`env`](mod@env), [`config`], [`cmdline`], [`logfile`], [`datetime`], [`init`], [`Error`] |
//! | `service` | | `process`, `service`, `lock`: finding, starting, and stopping processes |
//! | `monitor` | | [`monitor`](mod@monitor) and the `rata-monitor` binary (implies `service`) |
//! | `archive` | | [`archive`](mod@archive): compressing, moving, and deleting old files (implies `monitor`) |
//! | `cron` | | [`cron`](mod@cron): scheduled jobs and the `rata-cron` binary (implies `monitor`) |
//! | `rex` | | [`rex`](mod@rex): the rata expression language, and [`install`](mod@install) |
//! | `rmp` | | [`rmp`](mod@rmp): the rata messaging protocol, server and client |
//! | `cluster` | | [`cluster`]'s state machine and the monitor's part in a cluster (implies `monitor` and `rmp`) |
//! | `cli` | yes | `cli` and the `rata` and `rmp` binaries (implies `service`, `monitor`, `archive`, `cron`, `rex`, `rmp`, and `cluster`) |
//!
//! Library users that do not need the CLI can turn the default off, as in
//! `rata = { version = "0.13", default-features = false, features = ["service"] }`.
//! The rata book (`docs/README.md` in the repository) covers the library in
//! its Part IV (`docs/develop/rust/crate.md`), with RMP in Rust and embedding REX.

#![warn(missing_docs)]
// On docs.rs, show the feature each gated item needs.
#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod cluster;
pub mod cmdline;
pub mod config;
pub mod datetime;
pub mod env;
pub mod error;
pub mod init;
#[cfg(feature = "rex")]
pub mod install;
pub mod logfile;

#[cfg(feature = "archive")]
pub mod archive;
#[cfg(feature = "cron")]
pub mod cron;
#[cfg(any(feature = "archive", feature = "rex", feature = "rmp"))]
pub mod glob;
#[cfg(feature = "service")]
pub mod lock;
#[cfg(feature = "monitor")]
pub mod monitor;
#[cfg(feature = "service")]
pub mod process;
#[cfg(feature = "rex")]
pub mod rex;
#[cfg(feature = "rmp")]
pub mod rmp;
#[cfg(feature = "service")]
pub mod runrec;
#[cfg(feature = "service")]
pub mod service;

#[cfg(feature = "cli")]
pub mod cli;

pub use config::{CommandSpec, Config, Service};
pub use env::Rata;
pub use error::{Error, Result};
