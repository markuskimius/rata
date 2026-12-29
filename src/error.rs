//! Error types shared by every rata module.

use std::io;
use std::path::PathBuf;

/// Convenience alias for results returned by rata.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Errors that stop a rata command before it acts on any service.
///
/// Every variant maps to exit code 2 in the `rata` CLI.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// `RATA` is not set (or is empty).
    #[error(
        "the RATA environment variable is not set\n\
         Set RATA to the root directory of your rata install, for example:\n  \
         export RATA=/opt/rata          (bash/zsh)\n  \
         $env:RATA = \"C:\\rata\"          (PowerShell)"
    )]
    RataNotSet,

    /// `RATA` is set to a relative path.
    #[error("RATA must be an absolute path (got \"{0}\")")]
    RataNotAbsolute(String),

    /// `RATA` contains characters that are not valid Unicode.
    #[error("RATA must be valid Unicode (got {0:?})")]
    RataNotUnicode(PathBuf),

    /// `RATA` points at something that does not exist.
    #[error("RATA directory does not exist: {}", .0.display())]
    RataMissing(PathBuf),

    /// `RATA` points at something that is not a directory.
    #[error("RATA is not a directory: {}", .0.display())]
    RataNotDir(PathBuf),

    /// `rata init` got no directory and `RATA` is not set.
    #[error(
        "rata init needs a directory: pass one (rata init /opt/rata) or set the RATA environment variable"
    )]
    InitNoDir,

    /// The directory for `rata init` is a relative path.
    #[error("{what} must be an absolute path (got \"{path}\")")]
    InitNotAbsolute {
        /// `DIR` or `RATA`: where the path came from.
        what: &'static str,
        /// The path as given.
        path: String,
    },

    /// The directory for `rata init` exists and is not a directory.
    #[error("not a directory: {}", .0.display())]
    InitNotDir(PathBuf),

    /// The directory for `rata init` has visible entries.
    #[error("{} is not empty (found {found}); rata init only sets up a new, empty directory", dir.display())]
    InitNotEmpty {
        /// The directory.
        dir: PathBuf,
        /// The first visible entry, with a trailing `/` for directories.
        found: String,
    },

    /// `$RATA/work/cfg/service.toml` does not exist.
    #[error("config file not found: {}", .0.display())]
    ConfigNotFound(PathBuf),

    /// The config file exists but could not be read.
    #[error("cannot read config file {}: {source}", path.display())]
    ConfigRead {
        /// Path of the config file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },

    /// The config file is not valid TOML, or does not match the expected shape.
    #[error("{}: {message}", path.display())]
    ConfigParse {
        /// Path of the config file.
        path: PathBuf,
        /// Parser message, including line and column.
        message: String,
    },

    /// The config file parsed, but a value is not allowed.
    #[error("{}:{line}:{column}: {message}", path.display())]
    ConfigInvalid {
        /// Path of the config file.
        path: PathBuf,
        /// 1-based line of the offending value.
        line: usize,
        /// 1-based column of the offending value.
        column: usize,
        /// What is wrong.
        message: String,
    },

    /// `rata install` cannot run, or found problems; the message says why.
    #[error("{0}")]
    Install(String),

    /// A service named on the command line is not in the config.
    #[error("unknown service \"{name}\" (configured: {})", if configured.is_empty() { "none".to_string() } else { configured.join(", ") })]
    UnknownService {
        /// The name that was asked for.
        name: String,
        /// All configured service names, in config order.
        configured: Vec<String>,
    },

    /// A service named on the command line matches several services when
    /// case is ignored, and none exactly.
    #[error("service name \"{name}\" is ambiguous: it matches {} (type the name exactly)", matches.join(", "))]
    AmbiguousService {
        /// The name that was asked for.
        name: String,
        /// The services it matches ignoring case, in config order.
        matches: Vec<String>,
    },

    /// A service named on the command line is a remote service, which rata
    /// doesn't start, stop, or watch.
    #[error(
        "\"{0}\" is a remote service (it has no start): rata only starts, stops, and checks services it runs"
    )]
    RemoteService(String),

    /// An RMP server couldn't start (for example, its port is in use).
    #[error("cannot serve RMP: {0}")]
    Rmp(String),

    /// In a cluster: this node's monitor refused a request (`code` is its
    /// code, such as `peer_unreachable` or `role_taken`; `warning` when it
    /// only warned, and nothing changed), or it couldn't be reached
    /// (`monitor_down`); or the install isn't in a cluster
    /// (`not_in_cluster`).
    #[error("{message}")]
    Cluster {
        /// A stable code.
        code: &'static str,
        /// For people.
        message: String,
        /// The monitor only warned: nothing changed, and the request with
        /// `force` would go ahead.
        warning: bool,
    },

    /// A job named on the command line is not in `cron.toml`.
    #[error("unknown job \"{name}\" (configured: {})", if configured.is_empty() { "none".to_string() } else { configured.join(", ") })]
    UnknownJob {
        /// The name that was asked for.
        name: String,
        /// All configured job names, in config order.
        configured: Vec<String>,
    },

    /// A job named on the command line matches several jobs when case is
    /// ignored, and none exactly.
    #[error("job name \"{name}\" is ambiguous: it matches {} (type the name exactly)", matches.join(", "))]
    AmbiguousJob {
        /// The name that was asked for.
        name: String,
        /// The jobs it matches ignoring case, in config order.
        matches: Vec<String>,
    },

    /// Another rata command held the lock for longer than the wait limit.
    #[error("another rata command is running (lock: {})", .0.display())]
    LockBusy(PathBuf),

    /// Another `rata archive` holds the archive lock.
    #[error("another rata archive is running (lock: {})", .0.display())]
    ArchiveBusy(PathBuf),

    /// Any other I/O failure, with a description of what rata was doing.
    #[error("{context}: {source}")]
    Io {
        /// What rata was doing.
        context: String,
        /// Underlying I/O error.
        source: io::Error,
    },
}

impl Error {
    /// A short, stable code for the kind of error, for programs to test
    /// (the message is for people and may be reworded): `rata_not_set`,
    /// `rata_invalid` (RATA is relative, not Unicode, missing, or not a
    /// folder), `init_invalid`, `config_not_found`, `config_read`,
    /// `config_invalid` (a parse error or a value that is not allowed),
    /// `install_failed`, `unknown_service`, `ambiguous_service`,
    /// `remote_service`, `rmp_failed`, `unknown_job`, `ambiguous_job`,
    /// `lock_busy`, `archive_busy`, or `io`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::RataNotSet => "rata_not_set",
            Error::RataNotAbsolute(_)
            | Error::RataNotUnicode(_)
            | Error::RataMissing(_)
            | Error::RataNotDir(_) => "rata_invalid",
            Error::InitNoDir
            | Error::InitNotAbsolute { .. }
            | Error::InitNotDir(_)
            | Error::InitNotEmpty { .. } => "init_invalid",
            Error::ConfigNotFound(_) => "config_not_found",
            Error::ConfigRead { .. } => "config_read",
            Error::ConfigParse { .. } | Error::ConfigInvalid { .. } => "config_invalid",
            Error::Install(_) => "install_failed",
            Error::UnknownService { .. } => "unknown_service",
            Error::AmbiguousService { .. } => "ambiguous_service",
            Error::RemoteService(_) => "remote_service",
            Error::Rmp(_) => "rmp_failed",
            Error::Cluster { code, .. } => code,
            Error::UnknownJob { .. } => "unknown_job",
            Error::AmbiguousJob { .. } => "ambiguous_job",
            Error::LockBusy(_) => "lock_busy",
            Error::ArchiveBusy(_) => "archive_busy",
            Error::Io { .. } => "io",
        }
    }

    /// Where in a config file the error is, as a 1-based line and
    /// column, when it is known.
    pub fn line_column(&self) -> Option<(usize, usize)> {
        match self {
            Error::ConfigInvalid { line, column, .. } => Some((*line, *column)),
            _ => None,
        }
    }

    /// Wrap an I/O error with a description of what rata was doing.
    pub fn io(context: impl Into<String>, source: io::Error) -> Self {
        Error::Io {
            context: context.into(),
            source,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_positions() {
        assert_eq!(Error::RataNotSet.code(), "rata_not_set");
        assert_eq!(Error::RataMissing("/x".into()).code(), "rata_invalid");
        let e = Error::UnknownService {
            name: "X".into(),
            configured: vec![],
        };
        assert_eq!(e.code(), "unknown_service");
        assert_eq!(e.line_column(), None);
        let e = Error::ConfigInvalid {
            path: "service.toml".into(),
            line: 3,
            column: 9,
            message: "bad".into(),
        };
        assert_eq!(e.code(), "config_invalid");
        assert_eq!(e.line_column(), Some((3, 9)));
        assert_eq!(Error::LockBusy("/l".into()).code(), "lock_busy");
        let io = Error::io("reading", io::Error::other("x"));
        assert_eq!(io.code(), "io");
    }
}
