//! TCP settings applied to RMP connections.

use socket2::{SockRef, TcpKeepalive};
use std::io::{self, Read, Write};
use std::time::Duration;

/// A socket whose writes never raise SIGPIPE when the peer has gone.
///
/// A plain `write` on a std or mio socket passes `MSG_NOSIGNAL` (Linux and
/// the BSDs), but `write_vectored` is `writev`, which can't: writing to a
/// connection the peer closed then raises SIGPIPE, which kills a program
/// that hasn't ignored it. Rust programs ignore it from the start, but C
/// and C++ programs using librata_rmp don't, and rustls writes vectored.
/// So every TLS write goes through this, whose vectored write is one plain
/// write (of the first non-empty buffer). On Apple systems, `apply` sets
/// `SO_NOSIGPIPE` instead, since their `send` has no `MSG_NOSIGNAL`.
pub(crate) struct NoSigpipe<S>(pub S);

impl<S: Read> Read for NoSigpipe<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<S: Write> Write for NoSigpipe<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    // No write_vectored: the default writes the first non-empty buffer with `write`.
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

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
        #[cfg(target_vendor = "apple")]
        let _ = s.set_nosigpipe(true); // see NoSigpipe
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

/// A listening socket for `addr`, ready for mio. On Windows it uses
/// `SO_EXCLUSIVEADDRUSE`, so no other socket can bind the same address and
/// take over its connections (Windows lets a socket with `SO_REUSEADDR` do
/// that otherwise); elsewhere `SO_REUSEADDR`, so a restart can bind while
/// old connections linger in `TIME_WAIT`. IPv6 sockets are IPv6 only, so a
/// service can listen on `0.0.0.0` and `::` with the same port.
pub fn listen(addr: std::net::SocketAddr) -> std::io::Result<mio::net::TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::for_address(addr), Type::STREAM, Some(Protocol::TCP))?;
    #[cfg(windows)]
    s.set_exclusive_address(true)?;
    #[cfg(not(windows))]
    s.set_reuse_address(true)?;
    if addr.is_ipv6() {
        s.set_only_v6(true)?;
    }
    s.set_nonblocking(true)?;
    s.bind(&addr.into())?;
    s.listen(1024)?;
    Ok(mio::net::TcpListener::from_std(s.into()))
}

#[cfg(test)]
mod listen_tests {
    use super::listen;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

    #[test]
    fn a_bound_address_cannot_be_taken() {
        for ip in [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ] {
            let Ok(a) = listen(SocketAddr::new(ip, 0)) else {
                continue; // No IPv6 here.
            };
            let addr = a.local_addr().unwrap();
            assert!(listen(addr).is_err(), "{addr} was bound twice");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NoSigpipe;
    use std::io::{self, IoSlice, Write};

    /// Records how it was written to.
    #[derive(Default)]
    struct Spy {
        writes: Vec<Vec<u8>>,
        vectored: usize,
    }

    impl Write for Spy {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.writes.push(buf.to_vec());
            Ok(buf.len())
        }
        fn write_vectored(&mut self, _: &[IoSlice<'_>]) -> io::Result<usize> {
            self.vectored += 1;
            Ok(0)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn vectored_writes_are_plain_writes() {
        // rustls writes TLS records with write_vectored; it must reach the
        // socket as `write` (send with MSG_NOSIGNAL), never writev.
        let mut spy = Spy::default();
        let mut w = NoSigpipe(&mut spy);
        let n = w
            .write_vectored(&[IoSlice::new(b""), IoSlice::new(b"abc"), IoSlice::new(b"de")])
            .unwrap();
        assert_eq!(n, 3);
        w.write_all(b"xyz").unwrap();
        assert_eq!(spy.vectored, 0);
        assert_eq!(spy.writes, vec![b"abc".to_vec(), b"xyz".to_vec()]);
    }
}
