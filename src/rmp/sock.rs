//! TCP settings applied to RMP connections.

use socket2::{SockRef, TcpKeepalive};
use std::time::Duration;

/// TCP settings for a connection. The defaults are RMP's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tuning {
    /// `TCP_NODELAY`: send small messages at once. Default on.
    pub nodelay: bool,
    /// Linux `TCP_QUICKACK`: acknowledge at once (set again after each
    /// read). Default off.
    pub quickack: bool,
    /// TCP keepalive idle time; probes follow every third of it, 3 times.
    /// `None` turns it off. Default 30 s.
    pub keepalive: Option<Duration>,
    /// Linux `TCP_USER_TIMEOUT`. `None` leaves the system's. Default 30 s.
    pub user_timeout: Option<Duration>,
    /// Socket send buffer, in bytes; `None` leaves the system's.
    pub send_buffer: Option<usize>,
    /// Socket receive buffer, in bytes; `None` leaves the system's.
    pub recv_buffer: Option<usize>,
    /// DSCP traffic class, 0 to 63.
    pub dscp: Option<u8>,
}

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning {
            nodelay: true,
            quickack: false,
            keepalive: Some(Duration::from_secs(30)),
            user_timeout: Some(Duration::from_secs(30)),
            send_buffer: None,
            recv_buffer: None,
            dscp: None,
        }
    }
}

impl Tuning {
    /// Apply to a connected socket. Settings a platform lacks are skipped.
    pub fn apply(&self, s: SockRef<'_>) {
        let _ = s.set_tcp_nodelay(self.nodelay);
        if let Some(idle) = self.keepalive.filter(|d| !d.is_zero()) {
            let ka = TcpKeepalive::new().with_time(idle);
            #[cfg(any(
                target_os = "linux",
                target_os = "macos",
                target_os = "windows",
                target_os = "freebsd"
            ))]
            let ka = ka.with_interval((idle / 3).max(Duration::from_secs(1)));
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
            let ka = ka.with_retries(3);
            let _ = s.set_tcp_keepalive(&ka);
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Some(t) = self.user_timeout {
            let _ = s.set_tcp_user_timeout(Some(t));
        }
        if let Some(n) = self.send_buffer {
            let _ = s.set_send_buffer_size(n);
        }
        if let Some(n) = self.recv_buffer {
            let _ = s.set_recv_buffer_size(n);
        }
        if let Some(d) = self.dscp {
            let tos = u32::from(d) << 2;
            match s.local_addr().ok().and_then(|a| a.as_socket()) {
                Some(std::net::SocketAddr::V6(_)) => {
                    #[cfg(any(
                        target_os = "linux",
                        target_os = "android",
                        target_os = "macos",
                        target_os = "freebsd"
                    ))]
                    let _ = s.set_tclass_v6(tos);
                }
                _ => {
                    #[cfg(not(any(
                        target_os = "fuchsia",
                        target_os = "redox",
                        target_os = "solaris",
                        target_os = "illumos"
                    )))]
                    let _ = s.set_tos_v4(tos);
                }
            }
        }
        self.after_read(s);
    }

    /// Settings that must be set again after each read (Linux quick ack).
    pub fn after_read(&self, s: SockRef<'_>) {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if self.quickack {
            let _ = s.set_tcp_quickack(true);
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let _ = s;
    }
}
