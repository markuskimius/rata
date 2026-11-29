//! The monitor configuration file, `$RATA/work/cfg/monitor.toml`.
//!
//! The file is optional; see `docs/monitor.example.toml` for every setting.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use toml::Spanned;

use super::check::{Check, RawCheck, Scope, duration_field};
use super::notify::{Heartbeat, Notifier, RawHeartbeat, RawNotifier};
use crate::env::Rata;
use crate::error::{Error, Result};

/// The only monitor config format version this release understands.
pub const MONITOR_CONFIG_VERSION: i64 = 1;

/// Seconds between samples by default.
pub const DEFAULT_INTERVAL: u64 = 30;

/// Smallest allowed `interval`, in seconds.
pub const MIN_INTERVAL: u64 = 5;

/// Largest allowed `interval`, in seconds.
pub const MAX_INTERVAL: u64 = 3600;

/// A loaded and validated `monitor.toml` (or the defaults, without one).
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorConfig {
    /// Where the config was read from, or would be.
    pub path: PathBuf,
    /// Whether the file exists. Without it, every setting is the default.
    pub exists: bool,
    /// Time between samples.
    pub interval: Duration,
    /// Whether to record host stats (system, disks, network).
    pub system: bool,
    /// Glob patterns of mount points to leave out.
    pub disk_exclude: Vec<String>,
    /// Glob patterns of network interfaces to leave out.
    pub net_exclude: Vec<String>,
    /// The name used for this host in notifications, instead of its host
    /// name.
    pub host: Option<String>,
    /// How long after the monitor starts no level can rise.
    pub startup_grace: Duration,
    /// The `[[check]]` entries (the built-in check is not included).
    pub checks: Vec<Check>,
    /// The `[[notify]]` entries.
    pub notifiers: Vec<Notifier>,
    /// The `[heartbeat]`, if set.
    pub heartbeat: Option<Heartbeat>,
}

impl MonitorConfig {
    /// The defaults, for a config file at `path` that does not exist.
    pub fn defaults(path: &Path) -> Self {
        MonitorConfig {
            path: path.to_path_buf(),
            exists: false,
            interval: Duration::from_secs(DEFAULT_INTERVAL),
            system: true,
            disk_exclude: Vec::new(),
            net_exclude: Vec::new(),
            host: None,
            startup_grace: Duration::ZERO,
            checks: Vec::new(),
            notifiers: Vec::new(),
            heartbeat: None,
        }
    }

    /// The name used for this host: `host`, or the machine's host name.
    pub fn host_name(&self) -> String {
        self.host
            .clone()
            .or_else(sysinfo::System::host_name)
            .unwrap_or_else(|| "localhost".into())
    }

    /// Load `$RATA/work/cfg/monitor.toml`, or the defaults if it is missing.
    pub fn load(rata: &Rata) -> Result<Self> {
        Self::load_from(&rata.monitor_config_path())
    }

    /// Load a monitor config from an explicit path, or the defaults if it is
    /// missing.
    pub fn load_from(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text, path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::defaults(path)),
            Err(e) => Err(Error::ConfigRead {
                path: path.to_path_buf(),
                source: e,
            }),
        }
    }

    /// Parse and validate monitor config text. `path` is used in messages.
    pub fn parse(text: &str, path: &Path) -> Result<Self> {
        let raw: Raw = toml::from_str(text).map_err(|e| Error::ConfigParse {
            path: path.to_path_buf(),
            message: e.to_string().trim_end().to_string(),
        })?;
        let invalid = |offset: usize, message: String| {
            let (line, column) = crate::config::line_col(text, offset);
            Error::ConfigInvalid {
                path: path.to_path_buf(),
                line,
                column,
                message,
            }
        };
        if let Some(v) = &raw.version
            && *v.get_ref() != MONITOR_CONFIG_VERSION
        {
            return Err(invalid(
                v.span().start,
                format!(
                    "unsupported config version {} (expected {MONITOR_CONFIG_VERSION})",
                    v.get_ref()
                ),
            ));
        }
        let interval = match &raw.interval {
            None => DEFAULT_INTERVAL,
            Some(i) => {
                let secs = *i.get_ref();
                if !(MIN_INTERVAL as i64..=MAX_INTERVAL as i64).contains(&secs) {
                    return Err(invalid(
                        i.span().start,
                        format!(
                            "interval must be between {MIN_INTERVAL} and {MAX_INTERVAL} seconds (got {secs})"
                        ),
                    ));
                }
                secs as u64
            }
        };
        let startup_grace = match &raw.startup_grace {
            Some(v) => duration_field(v, "startup_grace", &invalid)?,
            None => Duration::ZERO,
        };
        let checks = raw
            .check
            .into_iter()
            .map(|c| c.validate(&invalid))
            .collect::<Result<Vec<_>>>()?;
        let notifiers = raw
            .notify
            .into_iter()
            .map(|n| n.validate(&invalid))
            .collect::<Result<Vec<_>>>()?;
        let heartbeat = raw.heartbeat.map(|h| h.validate(&invalid)).transpose()?;
        Ok(MonitorConfig {
            path: path.to_path_buf(),
            exists: true,
            interval: Duration::from_secs(interval),
            system: raw.system.unwrap_or(true),
            disk_exclude: raw.disks.exclude,
            net_exclude: raw.net.exclude,
            host: raw.host.filter(|h| !h.is_empty()),
            startup_grace,
            checks,
            notifiers,
            heartbeat,
        })
    }

    /// Settings that are valid but will not do what they seem to: checks
    /// that will be skipped, and commands that are not found.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (i, c) in self.checks.iter().enumerate() {
            let what = format!("check {} ({})", i + 1, c.label());
            if !self.system && matches!(c.metric.scope(), Scope::Host | Scope::Disk | Scope::Net) {
                out.push(format!(
                    "{what}: host stats are off (system = false), so it is skipped"
                ));
            } else if !c.metric.available() {
                out.push(format!(
                    "{what}: {} is not available on this platform, so it is skipped",
                    c.metric.name()
                ));
            }
        }
        let commands = self
            .notifiers
            .iter()
            .enumerate()
            .map(|(i, n)| (format!("notify {}", i + 1), &n.command))
            .chain(
                self.heartbeat
                    .iter()
                    .map(|h| ("heartbeat".to_string(), &h.command)),
            );
        for (what, cmd) in commands {
            if !program_exists(&cmd[0]) {
                out.push(format!("{what}: {} not found", cmd[0]));
            }
        }
        out
    }

    /// Whether `mount` matches one of the `[disks] exclude` patterns.
    pub fn excludes_disk(&self, mount: &str) -> bool {
        self.disk_exclude.iter().any(|p| glob_match(p, mount))
    }

    /// Whether `iface` matches one of the `[net] exclude` patterns.
    pub fn excludes_net(&self, iface: &str) -> bool {
        self.net_exclude.iter().any(|p| glob_match(p, iface))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    version: Option<Spanned<i64>>,
    interval: Option<Spanned<i64>>,
    system: Option<bool>,
    #[serde(default)]
    disks: RawExclude,
    #[serde(default)]
    net: RawExclude,
    host: Option<String>,
    startup_grace: Option<Spanned<String>>,
    #[serde(default)]
    check: Vec<RawCheck>,
    #[serde(default)]
    notify: Vec<RawNotifier>,
    heartbeat: Option<RawHeartbeat>,
}

/// Whether `program` exists: as a path, or else on `PATH`.
fn program_exists(program: &str) -> bool {
    let p = Path::new(program);
    if p.components().count() > 1 || p.is_absolute() {
        return p.is_file();
    }
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat", ".com"]
    } else {
        &[""]
    };
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            exts.iter()
                .any(|e| dir.join(format!("{program}{e}")).is_file())
        })
    })
}

/// Parse a duration: a whole number and a unit, `s`, `m`, `h`, or `d`
/// (`30s`, `2m`, `1h`). These are elapsed times, unlike `rata archive`'s
/// calendar ages.
pub fn parse_duration(s: &str) -> std::result::Result<Duration, String> {
    let t = s.trim();
    let end = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let (num, unit) = t.split_at(end);
    let bad = || format!("'{s}' is not a duration such as \"30s\", \"2m\", \"1h\", or \"1d\"");
    let n: u64 = num.parse().map_err(|_| bad())?;
    let secs = match unit.trim() {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        _ => return Err(bad()),
    };
    n.checked_mul(secs).map(Duration::from_secs).ok_or_else(bad)
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawExclude {
    #[serde(default)]
    exclude: Vec<String>,
}

/// Match `text` against a glob `pattern`: `*` matches any run of
/// characters (including none), `?` matches one character, and everything
/// else matches itself. Case matters.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<MonitorConfig> {
        MonitorConfig::parse(text, Path::new("monitor.toml"))
    }

    #[test]
    fn defaults_and_full() {
        let d = parse("").unwrap();
        assert_eq!(d.interval, Duration::from_secs(30));
        assert!(d.system);
        let c = parse(
            "version = 1\ninterval = 60\nsystem = false\n[disks]\nexclude = [\"/Volumes/*\"]\n[net]\nexclude = [\"utun*\"]\n",
        )
        .unwrap();
        assert_eq!(c.interval, Duration::from_secs(60));
        assert!(!c.system);
        assert!(c.excludes_disk("/Volumes/Backup"));
        assert!(!c.excludes_disk("/"));
        assert!(c.excludes_net("utun3"));
    }

    #[test]
    fn example_file_is_valid_and_matches_defaults() {
        let c = parse(include_str!("../../docs/monitor.example.toml")).unwrap();
        let d = MonitorConfig::defaults(Path::new("monitor.toml"));
        assert_eq!((c.interval, c.system), (d.interval, d.system));
    }

    #[test]
    fn errors() {
        let e = parse("interval = 2\n").unwrap_err().to_string();
        assert_eq!(
            e,
            "monitor.toml:1:12: interval must be between 5 and 3600 seconds (got 2)"
        );
        assert!(
            parse("intervl = 30\n")
                .unwrap_err()
                .to_string()
                .contains("unknown field `intervl`")
        );
        assert!(
            parse("version = 2\n")
                .unwrap_err()
                .to_string()
                .contains("unsupported config version 2")
        );
        assert!(
            parse("[disks]\nexclud = []\n")
                .unwrap_err()
                .to_string()
                .contains("unknown field `exclud`")
        );
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("30s"), Ok(Duration::from_secs(30)));
        assert_eq!(parse_duration("2m"), Ok(Duration::from_secs(120)));
        assert_eq!(parse_duration("1h"), Ok(Duration::from_secs(3600)));
        assert_eq!(parse_duration("1d"), Ok(Duration::from_secs(86400)));
        assert_eq!(parse_duration("0s"), Ok(Duration::ZERO));
        for bad in ["", "30", "s", "1mo", "1.5h", "-1s", "1 w"] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
        let c = parse("startup_grace = \"2m\"\nhost = \"prod-web1\"\n").unwrap();
        assert_eq!(c.startup_grace, Duration::from_secs(120));
        assert_eq!(c.host_name(), "prod-web1");
        assert!(
            parse("startup_grace = \"2\"\n")
                .unwrap_err()
                .to_string()
                .contains("monitor.toml:1:17: startup_grace: '2' is not a duration")
        );
    }

    #[test]
    fn warnings() {
        let c = parse(
            "system = false\n[[check]]\nmetric = \"cpu.pct\"\nwarn = 1\n\
             [[check]]\nmetric = \"service.rss\"\nwarn = 1\n\
             [[notify]]\ncommand = [\"/nonexistent/x\"]\n\
             [heartbeat]\nevery = \"1m\"\ncommand = [\"no-such-program-rata\"]\n",
        )
        .unwrap();
        assert_eq!(
            c.warnings(),
            [
                "check 1 (cpu.pct): host stats are off (system = false), so it is skipped",
                "notify 1: /nonexistent/x not found",
                "heartbeat: no-such-program-rata not found",
            ]
        );
        let exe = std::env::current_exe().unwrap();
        let c = parse(&format!("[[notify]]\ncommand = ['{}']\n", exe.display())).unwrap();
        assert!(c.warnings().is_empty());
    }

    #[test]
    fn globs() {
        assert!(glob_match("*", ""));
        assert!(glob_match("a*c", "abbbc"));
        assert!(glob_match("a?c", "abc"));
        assert!(!glob_match("a?c", "ac"));
        assert!(glob_match("/System/Volumes/*", "/System/Volumes/VM"));
        assert!(!glob_match("lo", "lo0"));
        assert!(glob_match("*.*", "a.b"));
        assert!(!glob_match("abc", "ABC"));
    }
}
