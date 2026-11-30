//! Detached background `sing-box` host:
//! `sing-box` runs independently in its own session (`setsid`), surviving TUI exits
//! and SSH disconnects with zero resident `boxpilot-tui` memory overhead.

use std::fs::{File, OpenOptions};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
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
    let sig = unsafe { libc::kill(pid as i32, 0) };
    if sig != 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EPERM) {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm")) {
            return comm.contains("sing-box");
        }
        true
    }
    #[cfg(not(target_os = "linux"))]
    {
        // FreeBSD / OpenBSD / NetBSD: verify process command name via `ps`
        Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .stdin(Stdio::null())
            .output()
            .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("sing-box"))
            .unwrap_or(true)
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

    unsafe {
        cmd.pre_exec(|| {
            // Create a new session so closing the TUI or SSH session never sends SIGHUP
            // to sing-box (intentionally NO PR_SET_PDEATHSIG here).
            let _ = libc::setsid();
            Ok(())
        });
    }

    let child = cmd.spawn().with_context(|| format!("spawn {}", core.display()))?;
    let pid = child.id();
    let _ = std::fs::write(DetachedCoreHost::pid_file(paths), format!("{pid}\n"));

    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(config) {
        if let Some(tproxy_in) = parsed["inbounds"]
            .as_array()
            .and_then(|arr| arr.iter().find(|i| i["type"] == "tproxy"))
        {
            let port = tproxy_in["listen_port"].as_u64().unwrap_or(7893) as u16;
            let ipv6 = parsed["dns"]["strategy"].as_str() != Some("ipv4_only");
            std::thread::sleep(Duration::from_millis(120));
            if !is_singbox_pid_alive(pid) {
                let _ = std::fs::remove_file(DetachedCoreHost::pid_file(paths));
                bail!("sing-box exited immediately on startup (check [9] Logs for details)");
            }
            if let Err(e) = crate::tproxy::apply_tproxy_rules(port, ipv6, None) {
                stop_detached(paths);
                return Err(e.context("apply Linux TProxy firewall rules"));
            }
        } else if parsed["route"]["default_mark"].is_u64() {
            crate::tproxy::apply_nat_bypass_only_quiet();
        }
    }

    Ok(())
}

pub fn stop_detached(paths: &Paths) {
    crate::tproxy::cleanup_tproxy_quiet();
    let pid_file = DetachedCoreHost::pid_file(paths);
    let Some(pid) = running_pid(paths) else {
        let _ = std::fs::remove_file(&pid_file);
        return;
    };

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
    let _ = std::fs::remove_file(&pid_file);
}

/// Force-stops both the tracked `sing-box.pid` process and any orphaned `sing-box` processes
/// referencing `paths.root`, plus any other running `boxpilot-tui` / `bp` TUI instances.
pub fn force_stop_processes(paths: &Paths) -> (usize, usize) {
    let my_pid = std::process::id();
    let mut singbox_pids = Vec::new();
    if let Some(p) = running_pid(paths) {
        singbox_pids.push(p);
    }

    let mut tui_pids = Vec::new();
    let root_needle = paths.root.to_string_lossy().into_owned();

    #[cfg(target_os = "linux")]
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if pid == 0 || pid == my_pid {
                continue;
            }
            let comm = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
            let comm = comm.trim();
            let cmdline_bytes = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
            let cmdline: String = cmdline_bytes
                .split(|b| *b == 0)
                .map(|s| String::from_utf8_lossy(s))
                .collect::<Vec<_>>()
                .join(" ");

            if comm == "sing-box"
                && (cmdline.contains(&root_needle) || cmdline.contains("boxpilot-tui"))
                && !singbox_pids.contains(&pid)
            {
                singbox_pids.push(pid);
            } else if (comm == "boxpilot-tui" || comm == "bp") && !tui_pids.contains(&pid) {
                tui_pids.push(pid);
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        if let Ok(out) = Command::new("ps")
            .args(["-ax", "-o", "pid=,comm=,args="])
            .stdin(Stdio::null())
            .output()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let mut parts = line.split_whitespace();
                let Some(Ok(pid)) = parts.next().map(str::parse::<u32>) else { continue };
                if pid == 0 || pid == my_pid {
                    continue;
                }
                let comm = parts.next().unwrap_or("");
                let rest: Vec<&str> = parts.collect();
                let args = rest.join(" ");
                if comm.contains("sing-box") && (args.contains(&root_needle) || args.contains("boxpilot-tui")) {
                    if !singbox_pids.contains(&pid) {
                        singbox_pids.push(pid);
                    }
                } else if (comm == "boxpilot-tui" || comm == "bp") && !tui_pids.contains(&pid) {
                    tui_pids.push(pid);
                }
            }
        }
    }

    // Send SIGTERM first so TUI restores raw mode and sing-box closes sockets cleanly.
    for &pid in singbox_pids.iter().chain(tui_pids.iter()) {
        unsafe {
            let _ = libc::kill(pid as i32, libc::SIGTERM);
        }
    }

    let deadline = std::time::Instant::now() + Duration::from_millis(800);
    while std::time::Instant::now() < deadline {
        let any_alive = singbox_pids
            .iter()
            .chain(tui_pids.iter())
            .any(|&p| unsafe { libc::kill(p as i32, 0) == 0 });
        if !any_alive {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    for &pid in singbox_pids.iter().chain(tui_pids.iter()) {
        unsafe {
            if libc::kill(pid as i32, 0) == 0 {
                let _ = libc::kill(pid as i32, libc::SIGKILL);
            }
        }
    }

    let _ = std::fs::remove_file(DetachedCoreHost::pid_file(paths));
    crate::tproxy::cleanup_tproxy_quiet();
    (singbox_pids.len(), tui_pids.len())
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
