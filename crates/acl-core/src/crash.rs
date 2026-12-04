// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use std::{
    fmt, fs,
    io::{self, Seek, Write},
    path::{Path, PathBuf},
    process::ExitStatus,
    time::{Duration, SystemTime},
};

use acl_common::platform::is_flatpak;
use zip::ZipWriter;

use crate::{CoreError, ModLoader, mods::list_mods};
use crate::{Result, system::memory_info};
use std::fmt::Write as _;

const MAX_LOG_BYTES: u64 = 20 * 1024 * 1024; // 20 MiB

fn add_file_to_zip(
    zip: &mut zip::ZipWriter<fs::File>,
    entry_name: &str,
    src_path: &Path,
    options: zip::write::SimpleFileOptions,
) -> Result<()> {
    let mut src = fs::File::open(src_path).map_err(|source| CoreError::Io {
        path: src_path.to_path_buf(),
        source,
    })?;

    let len = src
        .metadata()
        .map_err(|source| CoreError::Io {
            path: src_path.to_path_buf(),
            source,
        })?
        .len();

    zip.start_file(entry_name, options)
        .map_err(|source| CoreError::Zip {
            path: src_path.to_path_buf(),
            source,
        })?;

    if len > MAX_LOG_BYTES {
        src.seek(io::SeekFrom::Start(len - MAX_LOG_BYTES))
            .map_err(|source| CoreError::Io {
                path: src_path.to_path_buf(),
                source,
            })?;
        zip.write_all(b"[Truncated: showing last 20 MiB]\n")
            .map_err(|source| CoreError::Io {
                path: src_path.to_path_buf(),
                source,
            })?;
    }

    io::copy(&mut src, zip).map_err(|source| CoreError::Io {
        path: src_path.to_path_buf(),
        source,
    })?;

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitReason {
    /// Process exited normally with a non-zero exit code (e.g., 1, 143).
    Code(i32),
    /// Process was terminated by an OS signal (e.g., 9 = SIGKILL, 11 = SIGSEGV).
    Signal(i32),
    /// Abnormal exit with neither exit code nor signal available.
    Unknown,
}

impl ExitReason {
    /// Returns `None` if the process exited cleanly (`status.success()`).
    pub fn from_status(status: ExitStatus) -> Option<Self> {
        if status.success() {
            return None;
        }

        if let Some(code) = status.code() {
            return Some(Self::Code(code));
        }

        #[cfg(unix)]
        if let Some(signal) = status.signal() {
            return Some(Self::Signal(signal));
        }

        Some(Self::Unknown)
    }

    pub fn signal_name(signal: i32) -> Option<&'static str> {
        match signal {
            2 => Some("SIGINT"),
            4 => Some("SIGILL"),
            6 => Some("SIGABRT"),
            7 => Some("SIGBUS"),
            8 => Some("SIGFPE"),
            9 => Some("SIGKILL"),
            11 => Some("SIGSEGV"),
            13 => Some("SIGPIPE"),
            15 => Some("SIGTERM"),
            _ => None,
        }
    }

    /// `SIGKILL` (9) on Linux is commonly caused by the OOM killer or `kill -9`.
    pub fn is_sigkill(self) -> bool {
        matches!(self, Self::Signal(9))
    }
}

impl fmt::Display for ExitReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Code(code) => write!(f, "Exit code {code}"),
            Self::Signal(sig) => match Self::signal_name(sig) {
                Some(name) => write!(f, "Terminated by signal {sig} ({name})"),
                None => write!(f, "Terminated by signal {sig}"),
            },
            Self::Unknown => write!(f, "Unknown exit status"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CrashContext {
    // Basic information of the instance
    pub instance_id: String,
    pub instance_name: String,
    pub game_version: String,
    pub mod_loader: ModLoader,
    pub mod_loader_version: Option<String>,

    pub game_dir: PathBuf,
    pub launcher_logs_dir: PathBuf,

    pub spawn_time: SystemTime,
    pub pid: Option<u32>,
    pub java_version: String,
    pub max_memory_mb: u32,

    pub exit_reason: ExitReason,
}

fn is_modified_since(path: &Path, since: SystemTime) -> bool {
    fs::metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .and_then(|m| m.modified().ok())
        .is_some_and(|mtime| mtime >= since)
}

fn find_latest_file(
    dir: &Path,
    since: Option<SystemTime>,
    predicate: impl Fn(&str) -> bool,
) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;

    entries
        .filter_map(std::result::Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;

            if !predicate(name) {
                return None;
            }

            let path = entry.path();
            let meta = fs::metadata(&path).ok()?;
            if !meta.is_file() {
                return None;
            }

            let mtime = meta.modified().ok()?;
            if since.is_some_and(|s| mtime < s) {
                return None;
            }

            Some((path, mtime))
        })
        .max_by_key(|(_, mtime)| *mtime)
        .map(|(path, _)| path)
}

const MTIME_GRACE_PERIOD: Duration = Duration::from_secs(1);

impl CrashContext {
    /// Allow a 1-second grace period on file mtime to avoid false negatives
    /// from coarse-grained Linux filesystem timestamps.
    fn mtime_cutoff(&self) -> SystemTime {
        self.spawn_time
            .checked_sub(MTIME_GRACE_PERIOD)
            .unwrap_or(self.spawn_time)
    }

    pub fn primary_log_path(&self) -> PathBuf {
        let since = self.mtime_cutoff();

        let logs_dir = self.game_dir.join("logs");

        let latest_log = logs_dir.join("latest.log");
        if is_modified_since(&latest_log, since) {
            return latest_log;
        }

        let output_log = logs_dir.join("game-output.log");
        if is_modified_since(&output_log, since) {
            return output_log;
        }

        if logs_dir.is_dir() {
            logs_dir
        } else {
            self.game_dir.clone()
        }
    }

    fn build_summary(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "Instance: {} ({})",
            self.instance_name, self.instance_id
        );
        let _ = writeln!(out, "Minecraft: {}", self.game_version);
        match &self.mod_loader_version {
            Some(ver) => {
                let _ = writeln!(out, "Mod Loader: {} {ver}", self.mod_loader.label());
            }
            None => {
                let _ = writeln!(out, "Mod Loader: {}", self.mod_loader.label());
            }
        }

        let _ = writeln!(out, "Java: {}", self.java_version);
        let _ = writeln!(out, "Max Memory: {} MiB", self.max_memory_mb);
        let _ = writeln!(out, "Exit Reason: {}", self.exit_reason);

        let session = std::env::var("XDG_SESSION_TYPE")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".to_string());
        let total_mem_mib = memory_info().total / (1024 * 1024);

        let _ = writeln!(out);
        let _ = writeln!(out, "Launcher: ACL {}", env!("CARGO_PKG_VERSION"));
        let _ = writeln!(
            out,
            "OS: {} ({})",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let _ = writeln!(out, "Flatpak: {}", is_flatpak());
        let _ = writeln!(out, "Session: {session}");
        let _ = writeln!(out, "System Memory: {total_mem_mib} MiB");

        let enabled_mods: Vec<String> = list_mods(&self.game_dir.join("mods"))
            .unwrap_or_default()
            .into_iter()
            .filter(|m| m.enabled)
            .map(|m| m.file_name)
            .collect();

        let _ = writeln!(out);

        if enabled_mods.is_empty() {
            let _ = writeln!(out, "Mods: None");
        } else {
            let _ = writeln!(out, "Mods ({}):", enabled_mods.len());
            for name in enabled_mods {
                let _ = writeln!(out, "- {name}");
            }
        }

        out
    }

    pub fn export_crash_bundle(&self, dest_zip: &Path) -> Result<()> {
        let file = fs::File::create(dest_zip).map_err(|source| CoreError::Io {
            path: dest_zip.to_path_buf(),
            source,
        })?;

        // Wrap in a closure to clean up the file on error
        let write_res = (|| -> Result<()> {
            let mut zip = ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);

            // summary.txt
            zip.start_file("summary.txt", options)
                .map_err(|source| CoreError::Zip {
                    path: dest_zip.to_path_buf(),
                    source,
                })?;
            zip.write_all(self.build_summary().as_bytes())
                .map_err(|source| CoreError::Io {
                    path: dest_zip.to_path_buf(),
                    source,
                })?;

            let since = self.mtime_cutoff();

            let logs_dir = self.game_dir.join("logs");

            // latest.log / debug.log
            let latest_log = logs_dir.join("latest.log");
            if is_modified_since(&latest_log, since) {
                add_file_to_zip(&mut zip, "latest.log", &latest_log, options)?;
            }

            let debug_log = logs_dir.join("debug.log");
            if is_modified_since(&debug_log, since) {
                add_file_to_zip(&mut zip, "debug.log", &debug_log, options)?;
            }

            // game-output.log
            let output_log = logs_dir.join("game-output.log");
            if fs::metadata(&output_log).is_ok_and(|m| {
                m.is_file() && m.len() > 0 && m.modified().is_ok_and(|mtime| mtime >= since)
            }) {
                add_file_to_zip(&mut zip, "game-output.log", &output_log, options)?;
            }

            // Latest crash-*.txt under crash-reports/ from this run
            if let Some(crash_report) =
                find_latest_file(&self.game_dir.join("crash-reports"), Some(since), |name| {
                    name.starts_with("crash-") && name.ends_with(".txt")
                })
                && let Some(name) = crash_report.file_name().and_then(|n| n.to_str())
            {
                add_file_to_zip(&mut zip, name, &crash_report, options)?;
            }

            // hs_err_pid*.log (match the exact PID from this run first, otherwise fall back to the most recent file)

            let hs_err = self
                .pid
                .map(|pid| self.game_dir.join(format!("hs_err_pid{pid}.log")))
                .filter(|path| path.is_file())
                .or_else(|| {
                    find_latest_file(&self.game_dir, Some(since), |name| {
                        name.starts_with("hs_err_pid") && name.ends_with(".log")
                    })
                });

            if let Some(hs_err) = hs_err
                && let Some(name) = hs_err.file_name().and_then(|n| n.to_str())
            {
                add_file_to_zip(&mut zip, name, &hs_err, options)?;
            }

            // Latest launcher log (acl.*.log)
            if let Some(launcher_log) = find_latest_file(&self.launcher_logs_dir, None, |name| {
                name.starts_with("acl.") && name.ends_with(".log")
            }) {
                add_file_to_zip(&mut zip, "launcher.log", &launcher_log, options)?;
            }

            zip.finish().map_err(|source| CoreError::Zip {
                path: dest_zip.to_path_buf(),
                source,
            })?;

            Ok(())
        })();

        if write_res.is_err() {
            let _ = fs::remove_file(dest_zip);
        }

        write_res
    }
}
