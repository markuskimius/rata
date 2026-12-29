//! Run records: `work/run/service/<NAME>.json`, one per service rata
//! started and hasn't stopped.
//!
//! `rata start` writes a record once the service is up: the PIDs that
//! match its command line, each process's start time, and the machine's
//! boot time. A clean `rata stop` deletes it once the processes are gone.
//! A record whose processes are gone (no process with that PID and start
//! time) means the service ended without a clean stop: it **crashed**,
//! was killed from outside rata, or the machine lost power.
//!
//! Records are written atomically (a temporary file, then a rename) and
//! the folder is synced, so a power cut doesn't lose one.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::env::Rata;
use crate::process::{ProcessInfo, ProcessTable};

/// A process start time read twice may differ by a second.
const START_SLACK: u64 = 2;

/// One process of a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedProcess {
    /// Its PID.
    pub pid: u32,
    /// When it started, in seconds since the Unix epoch.
    pub start: u64,
}

/// A run record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    /// The service.
    pub service: String,
    /// When rata started it, in the rata datetime format.
    pub started: String,
    /// The machine's boot time, in seconds since the Unix epoch.
    pub boot: u64,
    /// Its processes when it started.
    pub processes: Vec<RecordedProcess>,
}

/// `work/run/service`.
pub fn dir(rata: &Rata) -> PathBuf {
    rata.run_dir().join("service")
}

fn path(rata: &Rata, name: &str) -> PathBuf {
    dir(rata).join(format!("{name}.json"))
}

/// The machine's boot time, in seconds since the Unix epoch.
pub fn boot_time() -> u64 {
    sysinfo::System::boot_time()
}

/// Write `name`'s record for its running processes. Errors are ignored:
/// a missing record only means a crash can't be told from a stop.
pub fn write(rata: &Rata, name: &str, procs: &[&ProcessInfo]) {
    let rec = RunRecord {
        service: name.to_string(),
        started: crate::datetime::RataTime::now().to_string(),
        boot: boot_time(),
        processes: procs
            .iter()
            .map(|p| RecordedProcess {
                pid: p.pid,
                start: p.start_time,
            })
            .collect(),
    };
    let d = dir(rata);
    if fs::create_dir_all(&d).is_err() {
        return;
    }
    let tmp = d.join(format!(".{name}.json.tmp"));
    let text = serde_json::to_string_pretty(&rec).expect("a record is serializable") + "\n";
    let ok = fs::File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, path(rata, name)))
        .is_ok();
    if ok {
        sync_dir(&d);
    } else {
        let _ = fs::remove_file(&tmp);
    }
}

/// Delete `name`'s record (a clean stop).
pub fn remove(rata: &Rata, name: &str) {
    if fs::remove_file(path(rata, name)).is_ok() {
        sync_dir(&dir(rata));
    }
}

/// `name`'s record, if it has one.
pub fn read(rata: &Rata, name: &str) -> Option<RunRecord> {
    let text = fs::read_to_string(path(rata, name)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Every record.
pub fn all(rata: &Rata) -> Vec<RunRecord> {
    let mut out: Vec<RunRecord> = fs::read_dir(dir(rata))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let name = n.strip_suffix(".json").filter(|_| !n.starts_with('.'))?;
            read(rata, name)
        })
        .collect();
    out.sort_by(|a, b| a.service.cmp(&b.service));
    out
}

impl RunRecord {
    /// Whether any of the recorded processes still runs: the same PID,
    /// started at the same time, in the same boot.
    pub fn live(&self, table: &ProcessTable) -> bool {
        if self.boot.abs_diff(boot_time()) > START_SLACK {
            return false;
        }
        self.processes.iter().any(|r| {
            table
                .processes()
                .iter()
                .any(|p| p.pid == r.pid && p.start_time.abs_diff(r.start) <= START_SLACK)
        })
    }

    /// Whether the record is from this boot.
    pub fn this_boot(&self) -> bool {
        self.boot.abs_diff(boot_time()) <= START_SLACK
    }
}

#[cfg(unix)]
fn sync_dir(d: &std::path::Path) {
    if let Ok(f) = fs::File::open(d) {
        let _ = f.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_dir(_: &std::path::Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip_and_tell_crashes() {
        let tmp = tempfile::tempdir().unwrap();
        let rata = Rata::from_path(tmp.path()).unwrap();
        let me = ProcessInfo {
            pid: 4242,
            parent: None,
            name: "x".into(),
            cmdline: vec!["x".into()],
            start_time: 1_000,
        };
        write(&rata, "WEB", &[&me]);
        let r = read(&rata, "WEB").unwrap();
        assert_eq!(
            r.processes,
            [RecordedProcess {
                pid: 4242,
                start: 1_000
            }]
        );
        assert!(r.this_boot());
        let table = ProcessTable::from_processes(vec![me.clone()]);
        assert!(r.live(&table));
        let reused = ProcessInfo {
            start_time: 5_000,
            ..me
        };
        assert!(
            !r.live(&ProcessTable::from_processes(vec![reused])),
            "a reused PID"
        );
        assert!(!r.live(&ProcessTable::default()));
        assert_eq!(all(&rata).len(), 1);
        remove(&rata, "WEB");
        assert!(read(&rata, "WEB").is_none());
    }
}
