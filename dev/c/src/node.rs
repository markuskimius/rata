//! The node in a cluster, as a program sees it: the node's state, waiting
//! for it to change and acknowledging it, reporting a failure, the node's
//! commands (`rata start`, `stop`, `failover`, `promote`), and where a
//! service runs. It wraps `rata_rs::cluster::node`.
//!
//! In an install without a cluster, the node is always the primary:
//! rata_node_state and rata_node_wait give that, rata_node_document lists
//! no other node, and the commands fail with `not_in_cluster`.

use rata_rs::cluster::Role;
use rata_rs::cluster::node;
use std::ffi::{c_char, c_int};
use std::time::Duration;

use crate::install::rata_install;
use crate::{Fail, bad_arg, fail, guard, owned, rata_error, text};

/// A warning a service gives when it acknowledges a state
/// (rata_node_ack): a code and a message. The strings are the caller's.
#[repr(C)]
pub struct rata_warning {
    /// The code, such as "replication_lag".
    pub code: *const c_char,
    /// The message, for people.
    pub message: *const c_char,
}

/// An error from a node call, noting in `warning` (if not NULL) whether
/// the monitor only warned.
fn node_fail(e: rata_rs::Error, warning: *mut c_int) -> Fail {
    if let rata_rs::Error::Cluster { warning: w, .. } = &e
        && let Some(out) = unsafe { warning.as_mut() }
    {
        *out = c_int::from(*w);
    }
    Fail::from(e)
}

/// `p` as an optional string: None if NULL, an error if not UTF-8.
unsafe fn opt_text<'a>(p: *const c_char, what: &str) -> Result<Option<&'a str>, Fail> {
    if p.is_null() {
        return Ok(None);
    }
    unsafe { text(p) }.map(Some).ok_or_else(|| bad_arg(what))
}

/// Run a node command: `warning`, if not NULL, starts at 0 and is set to
/// 1 when the monitor only warned.
unsafe fn command(
    err: *mut rata_error,
    warning: *mut c_int,
    f: impl FnOnce() -> Result<serde_json::Value, Fail>,
) -> *mut c_char {
    if let Some(w) = unsafe { warning.as_mut() } {
        *w = 0;
    }
    unsafe { guard(err, std::ptr::null_mut(), || Ok(owned(&f()?.to_string()))) }
}

/// The node's state document, as JSON text: `node`, `state` (such as
/// "PRIMARY"), `role` (null when STOPPED or FAILED), `phase`, `epoch`,
/// `seq`, `since`, `reason`, `peers`, and more. From the node's monitor
/// in a cluster (`monitor_down` if it can't be reached); the standalone
/// node's otherwise. NULL on failure; release the result with
/// rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_state(
    i: *const rata_install,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let st = node::state(&i.rata)?;
            Ok(owned(&st.to_json().to_string()))
        })
    }
}

/// The document `rata node --json` prints, as JSON text: `node`, this
/// node's state document, and `nodes`, a row per node (none without a
/// cluster) with `node`, `host`, `port`, `state`, `default_role`,
/// `this_node`, `reachable`, and `last_answer`. NULL on failure; release
/// the result with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_document(
    i: *const rata_install,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let doc = node::document(&i.rata)?;
            Ok(owned(&doc.to_string()))
        })
    }
}

/// Wait for the node's state document to change past `after` (a
/// document's `seq`; 0 answers at once), up to `timeout_ms` milliseconds;
/// then the document, changed or not, as JSON text, with two more fields:
/// `ack`, true when `service` (which may be NULL) has `state = "ack"` and
/// must acknowledge this state with rata_node_ack, and `deadline_ms`, how
/// long the monitor waits for that. NULL on failure; release the result
/// with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_wait(
    i: *const rata_install,
    after: u64,
    service: *const c_char,
    timeout_ms: u64,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let service = opt_text(service, "service")?;
            let change = node::wait(&i.rata, after, service, Duration::from_millis(timeout_ms))?;
            let mut doc = change.state.to_json();
            doc["ack"] = change.ack.into();
            doc["deadline_ms"] = u64::try_from(change.deadline.as_millis())
                .unwrap_or(u64::MAX)
                .into();
            Ok(owned(&doc.to_string()))
        })
    }
}

/// Acknowledge the state `seq` for `service` (one with `state = "ack"`):
/// the service is ready in it. `warnings` (`n_warnings` of them, a code
/// and a message each), on a secondary, say why it shouldn't take over
/// now (such as replication lag): a `rata failover` without `--force`
/// then stops with them. Returns 0, or -1 on failure (`not_in_cluster`,
/// `stale_seq`, `monitor_down`, ...).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_ack(
    i: *const rata_install,
    service: *const c_char,
    seq: u64,
    warnings: *const rata_warning,
    n_warnings: usize,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let service = text(service).ok_or_else(|| bad_arg("service"))?;
            let mut list = Vec::new();
            if n_warnings > 0 {
                if warnings.is_null() {
                    return Err(bad_arg("the warnings"));
                }
                for k in 0..n_warnings {
                    let w = &*warnings.add(k);
                    let code = text(w.code).ok_or_else(|| bad_arg("a warning's code"))?;
                    let message = text(w.message).ok_or_else(|| bad_arg("a warning's message"))?;
                    list.push((code.to_string(), message.to_string()));
                }
            }
            node::ack(&i.rata, service, seq, &list)?;
            Ok(0)
        })
    }
}

/// Report that `service` failed in a way only a failover fixes. The
/// monitor's answer, as JSON text: its `action` says what it did:
/// "failover" (the primary hands over to the secondary), "alert" (a
/// primary with no secondary to hand over to stays PRIMARY and alerts),
/// "failed" (any other node goes to FAILED), or "none" (the node is
/// already stopped or failed). NULL on failure (such as
/// `not_in_cluster`); release the result with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_report_failure(
    i: *const rata_install,
    service: *const c_char,
    reason: *const c_char,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let service = text(service).ok_or_else(|| bad_arg("service"))?;
            let reason = text(reason).ok_or_else(|| bad_arg("reason"))?;
            let done = node::report_failure(&i.rata, service, reason)?;
            Ok(owned(&done.to_string()))
        })
    }
}

/// Start the node, as `rata start` without names does in a cluster: in
/// `role` ("primary", "secondary", or "tertiary", as `--primary` and the
/// like; NULL for the node's own choice), with `force` nonzero as
/// `--force`. It starts RATA_MONITOR first if it isn't running. The
/// node's state document once it has started, as JSON text. NULL on
/// failure: the monitor's code (such as `role_taken` or
/// `peer_unreachable`), `monitor_down`, or `not_in_cluster`; `warning`,
/// if not NULL, is set to 1 when the monitor only warned (nothing
/// changed; `force` would go ahead), else 0. Release the result with
/// rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_start(
    i: *const rata_install,
    role: *const c_char,
    force: c_int,
    warning: *mut c_int,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        command(err, warning, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let role = match opt_text(role, "role")? {
                None => None,
                Some(r) => Some(Role::parse(r).ok_or_else(|| {
                    fail(
                        "invalid_argument",
                        format!("'{r}' is not a role (primary, secondary, or tertiary)"),
                    )
                })?),
            };
            node::start(&i.rata, role, force != 0).map_err(|e| node_fail(e, warning))
        })
    }
}

/// Stop the node, as `rata stop` without names does in a cluster; with
/// `failover` nonzero, as `rata stop --failover`. The monitor's answer,
/// as JSON text. NULL on failure, as for rata_node_start (`warning` too).
/// Release the result with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_stop(
    i: *const rata_install,
    failover: c_int,
    warning: *mut c_int,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        command(err, warning, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            node::stop(&i.rata, failover != 0).map_err(|e| node_fail(e, warning))
        })
    }
}

/// Fail over, as `rata failover [--force] [--reason TEXT]` does: with
/// `force` nonzero, past the monitor's warnings; `reason` may be NULL.
/// The monitor's answer, as JSON text (`primary` names the new primary).
/// NULL on failure, as for rata_node_start: a warning (such as a
/// secondary that isn't ready) sets `warning` to 1. Release the result
/// with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_failover(
    i: *const rata_install,
    force: c_int,
    reason: *const c_char,
    warning: *mut c_int,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        command(err, warning, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let reason = opt_text(reason, "reason")?;
            node::failover(&i.rata, force != 0, reason).map_err(|e| node_fail(e, warning))
        })
    }
}

/// Make this TERTIARY the SECONDARY, as `rata promote [--force]` does.
/// The monitor's answer, as JSON text. NULL on failure, as for
/// rata_node_start (such as `not_tertiary`). Release the result with
/// rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_promote(
    i: *const rata_install,
    force: c_int,
    warning: *mut c_int,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        command(err, warning, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            node::promote(&i.rata, force != 0).map_err(|e| node_fail(e, warning))
        })
    }
}

/// Where `service` runs on the node `node` (by name, as in
/// `cluster.toml`), from `work/cfg/cluster.json`: its host into `host`
/// (if not NULL; release it with rata_string_free) and its port into
/// `port` (if not NULL). Returns 1 if found, 0 if the node or the service
/// (with a port) isn't there or the install isn't in a cluster, or -1 on
/// failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_node_service_on(
    i: *const rata_install,
    node: *const c_char,
    service: *const c_char,
    host: *mut *mut c_char,
    port: *mut u16,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let name = text(node).ok_or_else(|| bad_arg("node"))?;
            let service = text(service).ok_or_else(|| bad_arg("service"))?;
            let Some((h, p)) = node::service_on(&i.rata, name, service) else {
                return Ok(0);
            };
            if let Some(out) = host.as_mut() {
                *out = owned(&h);
            }
            if let Some(out) = port.as_mut() {
                *out = p;
            }
            Ok(1)
        })
    }
}
