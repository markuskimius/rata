//! Scheduling options for a server's network thread: CPU pinning
//! (`cpu`), real-time priority (`realtime`), and locking the process's
//! memory (`lock_memory`). Linux only; elsewhere asking for one is an
//! error, so a setting is never silently ignored.

use std::io;

/// Pin the calling thread to `cpu`.
pub fn pin_current_thread(cpu: usize) -> io::Result<()> {
    imp::pin(cpu)
}

/// Run the calling thread under `SCHED_FIFO` at `priority` (1 to 99).
pub fn realtime_current_thread(priority: u8) -> io::Result<()> {
    imp::realtime(priority)
}

/// Lock the process's memory, now and as it grows, so it is never paged
/// out (`mlockall`).
pub fn lock_memory() -> io::Result<()> {
    imp::lock_memory()
}

#[cfg(target_os = "linux")]
mod imp {
    use std::io;

    pub fn pin(cpu: usize) -> io::Result<()> {
        let max = 8 * std::mem::size_of::<libc::cpu_set_t>();
        if cpu >= max {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("cannot run on CPU {cpu}: CPUs go up to {}", max - 1),
            ));
        }
        // SAFETY: cpu_set_t is plain data; cpu is in range.
        let rc = unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            libc::CPU_ZERO(&mut set);
            libc::CPU_SET(cpu, &mut set);
            libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set)
        };
        if rc == 0 {
            Ok(())
        } else {
            let e = io::Error::last_os_error();
            Err(io::Error::new(
                e.kind(),
                format!("cannot run on CPU {cpu}: {e}"),
            ))
        }
    }

    pub fn realtime(priority: u8) -> io::Result<()> {
        // Zeroed, then the priority: musl's sched_param has more fields than
        // glibc's (for SCHED_SPORADIC), which a struct literal can't cover.
        // SAFETY: sched_param is plain old data; all zeros is a valid value.
        let mut param: libc::sched_param = unsafe { std::mem::zeroed() };
        param.sched_priority = libc::c_int::from(priority);
        // SAFETY: param is valid; 0 is the calling thread.
        if unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &param) } == 0 {
            Ok(())
        } else {
            let e = io::Error::last_os_error();
            Err(io::Error::new(
                e.kind(),
                format!(
                    "cannot use real-time priority {priority}: {e} (needs CAP_SYS_NICE or an rtprio limit)"
                ),
            ))
        }
    }

    pub fn lock_memory() -> io::Result<()> {
        // SAFETY: no pointers.
        if unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) } == 0 {
            Ok(())
        } else {
            let e = io::Error::last_os_error();
            Err(io::Error::new(
                e.kind(),
                format!("cannot lock memory: {e} (needs CAP_IPC_LOCK or a memlock limit)"),
            ))
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use std::io;

    fn unsupported(what: &str) -> io::Error {
        io::Error::new(
            io::ErrorKind::Unsupported,
            format!("{what} is supported only on Linux"),
        )
    }

    pub fn pin(_cpu: usize) -> io::Result<()> {
        Err(unsupported("cpu"))
    }

    pub fn realtime(_priority: u8) -> io::Result<()> {
        Err(unsupported("realtime"))
    }

    pub fn lock_memory() -> io::Result<()> {
        Err(unsupported("lock_memory"))
    }
}
