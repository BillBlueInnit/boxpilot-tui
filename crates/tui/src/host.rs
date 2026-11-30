//! Detached background `sing-box` host:
//! `sing-box` runs independently in its own session (`setsid`), surviving TUI exits
//! and SSH disconnects with zero resident `boxpilot-tui` memory overhead.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

use anyhow::{Context, Result, bail};
use boxpilot_core::config::CoreVersion;
use boxpilot_core::engine::CoreHost;
use boxpilot_core::store::{Paths, Store, write_atomic};
use futures_util::future::BoxFuture;

const BG_PID_FILE: &str = "sing-box.pid";
const BG_LOG_FILE: &str = "sing-box.log";
/// Cap persistent core log file before rotating so small VPS/routers never fill `/`.
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

pub struct DetachedCoreHost {
    paths: Paths,
    cached_version: Mutex<CoreVersion>,
}

impl DetachedCoreHost {
    pub fn new(paths: Paths) -> Arc<Self> {
        Arc::new(Self {
            paths,
            cached_version: Mutex::new(CoreVersion { major: 1, minor: 14, patch: 0 }),
        })
    }

    pub fn pid_file(paths: &Paths) -> PathBuf {
        paths.run_dir.join(BG_PID_FILE)
    }

    pub fn log_file(paths: &Paths) -> PathBuf {
        paths.run_dir.join(BG_LOG_FILE)
    }

    fn resolve_core_binary(&self) -> PathBuf {
        let store = Store::new(self.paths.clone()).ok();
        let custom = store
            .map(|s| s.load_settings().core_path)
            .unwrap_or_default();
        if !custom.trim().is_empty() {
            PathBuf::from(custom.trim())
        } else {
            self.paths.default_core_path()
        }
    }
}

impl CoreHost for DetachedCoreHost {
    fn version(&self) -> CoreVersion {
        *self.cached_version.lock().unwrap()
    }

    fn is_embedded(&self) -> bool {
        false
    }

    fn start(&self, config: String) -> BoxFuture<'static, Result<()>> {
        let paths = self.paths.clone();
        let core = self.resolve_core_binary();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || spawn_detached(&paths, &core, &config)).await?
        })
    }

    fn stop(&self) -> BoxFuture<'static, ()> {
        let paths = self.paths.clone();
        Box::pin(async move {
            let _ = tokio::task::spawn_blocking(move || stop_detached(&paths)).await;
        })
    }
}

/// Checks if a background `sing-box` PID recorded in `sing-box.pid` is alive.
pub fn running_pid(paths: &Paths) -> Option<u32> {
    let text = std::fs::read_to_string(DetachedCoreHost::pid_file(paths)).ok()?;
    let pid: u32 = text.trim().parse().ok()?;
    if pid == 0 {
        return None;
    }
    is_singbox_pid_alive(pid).then_some(pid)
}

pub fn is_singbox_pid_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        let sig = unsafe { libc::kill(pid as i32, 0) };
        if sig != 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EPERM) {
            return false;
        }
        if let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm")) {
            return comm.contains("sing-box");
        }
        true
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        // FreeBSD / OpenBSD / NetBSD / macOS: check signal 0 + `ps` comm name
        let sig = unsafe { libc::kill(pid as i32, 0) };
        if sig != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EPERM) {
                return false;
            }
        }
        Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .output()
            .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("sing-box"))
            .unwrap_or(true)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let filter = format!("PID eq {pid}");
        Command::new("tasklist")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .creation_flags(boxpilot_core::sys::CREATE_NO_WINDOW)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("sing-box"))
            .unwrap_or(false)
    }
}

fn rotate_log_if_needed(log_path: &Path) {
    if let Ok(meta) = std::fs::metadata(log_path)
        && meta.len() > MAX_LOG_BYTES
    {
        let prev = log_path.with_extension("log.old");
        let _ = std::fs::remove_file(&prev);
        let _ = std::fs::rename(log_path, &prev);
    }
}

pub fn spawn_detached(paths: &Paths, core: &Path, config: &str) -> Result<()> {
    paths.ensure()?;
    if !core.is_file() {
        bail!("sing-box binary not found at {}", core.display());
    }
    // Stop any previous background instance cleanly before starting the new one.
    stop_detached(paths);

    let cfg_path = paths.config_file();
    write_atomic(&cfg_path, config.as_bytes())?;

    let log_path = DetachedCoreHost::log_file(paths);
    rotate_log_if_needed(&log_path);
    let stdout_file: File = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("open {}", log_path.display()))?;
    let stderr_file = stdout_file.try_clone().context("clone log file handle")?;

    let mut cmd = Command::new(core);
    cmd.arg("run")
        .arg("-c")
        .arg(&cfg_path)
        .arg("-D")
        .arg(&paths.run_dir)
        .arg("--disable-color")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file));

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        unsafe {
            cmd.pre_exec(|| {
                // Create a new session so closing the TUI or SSH session never sends SIGHUP
                // to sing-box (intentionally NO PR_SET_PDEATHSIG here).
                let _ = libc::setsid();
                Ok(())
            });
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(
            boxpilot_core::sys::CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
    }

    let child = cmd.spawn().with_context(|| format!("spawn {}", core.display()))?;
    let pid = child.id();
    let _ = std::fs::write(DetachedCoreHost::pid_file(paths), format!("{pid}\n"));
    Ok(())
}

pub fn stop_detached(paths: &Paths) {
    let pid_file = DetachedCoreHost::pid_file(paths);
    let Some(pid) = running_pid(paths) else {
        let _ = std::fs::remove_file(&pid_file);
        return;
    };

    #[cfg(unix)]
    {
        // Ask gracefully with SIGTERM so TUN routes/rules are torn down cleanly.
        unsafe {
            let _ = libc::kill(pid as i32, libc::SIGTERM);
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            if !is_singbox_pid_alive(pid) {
                let _ = std::fs::remove_file(&pid_file);
                return;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        unsafe {
            let _ = libc::kill(pid as i32, libc::SIGKILL);
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .creation_flags(boxpilot_core::sys::CREATE_NO_WINDOW)
            .output();
    }

    let _ = std::fs::remove_file(&pid_file);
}

/// Reads the last `max_lines` from the persistent `sing-box.log` file on disk
/// so opening TUI shows historical logs even before `/logs` emits new entries.
pub fn tail_persistent_logs(paths: &Paths, max_lines: usize) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(DetachedCoreHost::log_file(paths)) else {
        return Vec::new();
    };
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = all.len().saturating_sub(max_lines);
    all[start..].iter().map(|s| (*s).to_string()).collect()
}
