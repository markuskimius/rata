//! Waiting for a stop request: `rata stop`, ^C, or the system shutting
//! down, so a service can stop its server politely (clients then get an
//! `abort` with `shutdown` instead of a dropped connection).
//!
//! ```no_run
//! use rata::rmp::{server, signal};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let server = server::start(server::ServerOptions::default(), server::Topics::new())?;
//! signal::wait_for_stop()?; // until `rata stop` or ^C
//! server.stop();
//! # Ok(())
//! # }
//! ```
//!
//! What counts as a stop request:
//!
//! * Unix: SIGTERM (what `rata stop` and a system shutdown send) and
//!   SIGINT (^C).
//! * Windows: CTRL_BREAK (what `rata stop` sends) and CTRL_C.
//!
//! The first call to [`catch_stop`] (which [`wait_for_stop`] and
//! [`stop_requested`] make) replaces the default action of those signals,
//! which ends the process, for the rest of the process's life. Catch them
//! early, before starting the server, so a stop during startup isn't lost.
//! A request is never forgotten: once one arrives, every wait returns at
//! once.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static STOP: AtomicBool = AtomicBool::new(false);

/// Catch stop requests from now on, instead of letting them end the
/// process. Calling it again does nothing.
pub fn catch_stop() -> io::Result<()> {
    imp::install()
}

/// Whether a stop has been requested. Catches stop requests from now on
/// (see [`catch_stop`]).
pub fn stop_requested() -> bool {
    let _ = catch_stop();
    STOP.load(Ordering::SeqCst)
}

/// Request a stop, as `rata stop` would: wakes every [`wait_for_stop`].
/// For a program that decides to stop itself, such as on a topic that asks
/// it to, or for tests.
pub fn request_stop() {
    STOP.store(true, Ordering::SeqCst);
    imp::wake();
}

/// Block until a stop is requested. Returns at once if one already was.
pub fn wait_for_stop() -> io::Result<()> {
    catch_stop()?;
    while !wait(None)? {}
    Ok(())
}

/// Block until a stop is requested or `timeout` passes, for a service that
/// does periodic work between waits. `true` if a stop was requested.
pub fn wait_for_stop_timeout(timeout: Duration) -> io::Result<bool> {
    catch_stop()?;
    let deadline = Instant::now().checked_add(timeout);
    loop {
        let left = deadline.map(|d| d.saturating_duration_since(Instant::now()));
        // No deadline (too far to represent): wait without one.
        if wait(left)? {
            return Ok(true);
        }
        if left.is_some_and(|l| l.is_zero()) {
            return Ok(false);
        }
    }
}

/// Wait at most `left` (or forever); `true` if a stop was requested.
fn wait(left: Option<Duration>) -> io::Result<bool> {
    if STOP.load(Ordering::SeqCst) {
        return Ok(true);
    }
    imp::wait(left)?;
    Ok(STOP.load(Ordering::SeqCst))
}

#[cfg(unix)]
mod imp {
    //! A self-pipe: the handler writes a byte; waiters poll the read end
    //! without reading, so it stays readable and wakes every waiter.

    use super::STOP;
    use std::io;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::time::Duration;

    static WRITE_FD: AtomicI32 = AtomicI32::new(-1);
    static READ_FD: OnceLock<io::Result<libc::c_int>> = OnceLock::new();

    extern "C" fn handler(_sig: libc::c_int) {
        // Only async-signal-safe calls: an atomic store and write(2).
        STOP.store(true, Ordering::SeqCst);
        wake();
    }

    pub(super) fn wake() {
        let fd = WRITE_FD.load(Ordering::SeqCst);
        if fd >= 0 {
            let b = 1u8;
            // SAFETY: writing one byte from a valid buffer; the write end is
            // non-blocking, so a full pipe (already readable) just fails.
            unsafe {
                libc::write(fd, (&b as *const u8).cast(), 1);
            }
        }
    }

    fn setup() -> io::Result<libc::c_int> {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: pipe(2) fills two descriptors.
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        for fd in fds {
            // SAFETY: fcntl on descriptors this function owns.
            unsafe {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            }
        }
        // SAFETY: as above.
        unsafe {
            let fl = libc::fcntl(fds[1], libc::F_GETFL);
            libc::fcntl(fds[1], libc::F_SETFL, fl | libc::O_NONBLOCK);
        }
        WRITE_FD.store(fds[1], Ordering::SeqCst);
        if STOP.load(Ordering::SeqCst) {
            wake(); // requested before the pipe existed
        }
        for sig in [libc::SIGTERM, libc::SIGINT] {
            // SAFETY: a zeroed sigaction is valid; the handler only does
            // async-signal-safe work.
            unsafe {
                let mut sa: libc::sigaction = std::mem::zeroed();
                sa.sa_sigaction = handler as *const () as libc::sighandler_t;
                sa.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut sa.sa_mask);
                if libc::sigaction(sig, &sa, std::ptr::null_mut()) != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
        }
        Ok(fds[0])
    }

    fn read_fd() -> io::Result<libc::c_int> {
        match READ_FD.get_or_init(setup) {
            Ok(fd) => Ok(*fd),
            Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
        }
    }

    pub(super) fn install() -> io::Result<()> {
        read_fd().map(|_| ())
    }

    pub(super) fn wait(left: Option<Duration>) -> io::Result<()> {
        let mut p = libc::pollfd {
            fd: read_fd()?,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = left.map_or(-1, |d| {
            // Round up, so a short wait doesn't spin.
            d.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as libc::c_int
        });
        // SAFETY: polling one valid pollfd.
        if unsafe { libc::poll(&mut p, 1, ms) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    //! The console control handler runs on a thread of its own, so it may
    //! use a condition variable.

    use super::STOP;
    use std::io;
    use std::sync::atomic::Ordering;
    use std::sync::{Condvar, Mutex, OnceLock};
    use std::time::Duration;
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };

    static LOCK: Mutex<()> = Mutex::new(());
    static WOKEN: Condvar = Condvar::new();
    static INSTALLED: OnceLock<Result<(), i32>> = OnceLock::new();

    unsafe extern "system" fn handler(ctrl: u32) -> windows_sys::core::BOOL {
        match ctrl {
            CTRL_C_EVENT | CTRL_BREAK_EVENT => {
                STOP.store(true, Ordering::SeqCst);
                wake();
                1
            }
            // Others (closing the console, logging off, shutting down):
            // the default, which ends the process.
            _ => 0,
        }
    }

    pub(super) fn wake() {
        let _g = LOCK.lock();
        WOKEN.notify_all();
    }

    pub(super) fn install() -> io::Result<()> {
        let r = INSTALLED.get_or_init(|| {
            // SAFETY: registering a handler that touches only statics.
            if unsafe { SetConsoleCtrlHandler(Some(handler), 1) } == 0 {
                Err(io::Error::last_os_error().raw_os_error().unwrap_or(0))
            } else {
                Ok(())
            }
        });
        r.map_err(io::Error::from_raw_os_error)
    }

    pub(super) fn wait(left: Option<Duration>) -> io::Result<()> {
        let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if STOP.load(Ordering::SeqCst) {
            return Ok(());
        }
        match left {
            None => drop(WOKEN.wait(g)),
            Some(d) => drop(WOKEN.wait_timeout(g, d)),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test: a stop request is never forgotten, so the order matters.
    #[test]
    fn stop_requests_wake_waiters() {
        catch_stop().unwrap();
        catch_stop().unwrap();
        assert!(!stop_requested());
        let t = Instant::now();
        assert!(!wait_for_stop_timeout(Duration::from_millis(50)).unwrap());
        assert!(t.elapsed() >= Duration::from_millis(50));
        assert!(!wait_for_stop_timeout(Duration::ZERO).unwrap());

        let waiters: Vec<_> = (0..3)
            .map(|_| std::thread::spawn(|| wait_for_stop().map(|_| Instant::now())))
            .collect();
        std::thread::sleep(Duration::from_millis(100));
        let sent = Instant::now();
        #[cfg(unix)]
        // SAFETY: raising a signal whose handler is installed.
        unsafe {
            libc::raise(libc::SIGTERM);
        }
        #[cfg(not(unix))]
        request_stop();
        for w in waiters {
            let woke = w.join().unwrap().unwrap();
            assert!(woke >= sent);
        }
        assert!(stop_requested());
        assert!(wait_for_stop_timeout(Duration::from_secs(60)).unwrap());
        wait_for_stop().unwrap();
        request_stop(); // again: harmless
        assert!(stop_requested());
    }
}
