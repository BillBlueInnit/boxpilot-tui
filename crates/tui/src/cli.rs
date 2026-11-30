//! Command-line argument parsing and non-interactive subcommands (`start`, `stop`,
//! `restart`, `status`, `mode`, `update`, `env`, `wizard`, `--smoke-test`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use boxpilot_core::Engine;
use boxpilot_core::model::ProxyMode;

use crate::host::{force_stop_processes, running_pid, stop_detached};
use crate::paths::{clear_initialized, find_system_singbox, mark_initialized};
use crate::server::{
    DockerProxyState, docker_proxy_state, env_export_snippet, is_boot_service_enabled,
    is_shell_proxy_enabled, set_boot_service, set_docker_proxy, set_shell_proxy_enabled,
    write_proxy_script,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandAction {
    Tui,
    Wizard,
    Start,
    Stop,
    Restart,
    Status,
    Mode(ProxyMode),
    Update,
    Env { unset: bool },
    Reset { purge_core: bool },
    SmokeTest,
    Help,
    Version,
}

#[derive(Debug, Clone)]
pub struct CliArgs {
    pub data_dir: Option<PathBuf>,
    pub skip_wizard: bool,
    pub action: CommandAction,
}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CliArgs> {
    let mut it = args.into_iter().skip(1);
    let mut data_dir = None;
    let mut skip_wizard = false;
    let mut action = CommandAction::Tui;

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" | "help" => {
                action = CommandAction::Help;
                break;
            }
            "-V" | "--version" | "version" => {
                action = CommandAction::Version;
                break;
            }
            "--data-dir" | "-d" => {
                let val = it.next().ok_or_else(|| anyhow::anyhow!("--data-dir requires a path"))?;
                data_dir = Some(PathBuf::from(val));
            }
            "--skip-wizard" => skip_wizard = true,
            "--smoke-test" => action = CommandAction::SmokeTest,
            "wizard" | "--wizard" | "init" | "--init" => action = CommandAction::Wizard,
            "start" | "--start" | "on" => action = CommandAction::Start,
            "stop" | "--stop" | "off" => action = CommandAction::Stop,
            "restart" | "--restart" | "reload" => action = CommandAction::Restart,
            "status" | "--status" => action = CommandAction::Status,
            "update" | "--update" => action = CommandAction::Update,
            "mode" => {
                let raw = it
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("expected mode: rule | global | direct"))?;
                let mode = ProxyMode::parse(&raw)
                    .ok_or_else(|| anyhow::anyhow!("unknown mode `{raw}` (expected rule, global, or direct)"))?;
                action = CommandAction::Mode(mode);
            }
            "env" => {
                let unset = it.any(|a| a == "--unset" || a == "-u" || a == "off");
                action = CommandAction::Env { unset };
            }
            "reset" | "--reset" => {
                let purge_core = it.any(|a| a == "--all" || a == "--purge");
                action = CommandAction::Reset { purge_core };
                break;
            }
            other => bail!("unknown argument `{other}` (run with --help for usage)"),
        }
    }

    Ok(CliArgs { data_dir, skip_wizard, action })
}

pub fn print_help() {
    println!(
        "boxpilot-tui {} — Headless sing-box proxy manager for Linux & BSD\n\n\
         USAGE:\n  \
           boxpilot-tui [OPTIONS] [COMMAND]\n\n\
         COMMANDS:\n  \
           (none)                   Open the interactive TUI console (runs setup wizard on first launch)\n  \
           start                    Start sing-box in the background\n  \
           stop                     Force-stop sing-box, TUI instances, and clear system/transparent proxies\n  \
           restart                  Reload configuration and restart sing-box\n  \
           status                   Print proxy, port, node, transparent mode and environment status\n  \
           mode <rule|global|direct> Switch routing mode live\n  \
           update                   Update all enabled subscriptions and rule-sets (ideal for cron)\n  \
           env [--unset]            Print shell export/unset lines: eval \"$(boxpilot-tui env)\"\n  \
           reset [--all]            Stop everything and wipe all configuration files (--all also removes core)\n  \
           init / wizard            Reset configuration and force-open the interactive setup wizard\n\n\
         OPTIONS:\n  \
           -d, --data-dir <PATH>    Use a custom configuration/data directory\n  \
               --stop               Force-stop sing-box & TUI and clean up system/transparent proxies\n  \
               --init, --wizard     Reset configuration and force-open the setup wizard\n  \
               --reset [--all]      Alias for the `reset` command\n  \
               --skip-wizard        Open main console directly without first-run wizard\n  \
           -h, --help               Print help\n  \
           -V, --version            Print version",
        env!("CARGO_PKG_VERSION")
    );
}

/// Force-stops background `sing-box`, any running `boxpilot-tui` / `bp` instances,
/// and cleans up all system / transparent / shell / Docker proxy configurations.
pub fn force_stop_all(paths: &boxpilot_core::store::Paths) -> (usize, usize) {
    let counts = force_stop_processes(paths);
    let _ = boxpilot_core::sys::clear_system_proxy();
    let _ = std::fs::remove_file(paths.run_dir.join("sysproxy.applied"));
    if paths.root.exists() {
        let _ = set_shell_proxy_enabled(paths, 7890, boxpilot_core::model::DEFAULT_BYPASS, false);
    }
    if matches!(docker_proxy_state(), DockerProxyState::Enabled(_)) {
        let _ = set_docker_proxy(false, 7890, boxpilot_core::model::DEFAULT_BYPASS, None);
    }
    counts
}

/// Stops background `sing-box` & TUI instances, removes shell/Docker/autostart/TProxy hooks,
/// and wipes all configuration files in `paths` (keeping downloaded `core/sing-box` unless `purge_core` is true).
pub fn wipe_configuration(paths: &boxpilot_core::store::Paths, purge_core: bool) {
    let _ = force_stop_all(paths);
    if is_boot_service_enabled() {
        let _ = set_boot_service(false, paths, None);
    }
    clear_initialized(paths);
    for file in [
        paths.settings_file(),
        paths.root.join("settings.broken.json"),
        paths.custom_rules_file(),
        paths.custom_rule_groups_file(),
        paths.subs_file(),
        paths.rules_file(),
        paths.root.join("proxy.sh"),
        paths.root.join("proxy.fish"),
        paths.root.join("shell_proxy.enabled"),
        paths.root.join("active_preset.txt"),
    ] {
        let _ = std::fs::remove_file(file);
    }
    for dir in [&paths.subs_dir, &paths.run_dir, &paths.root.join("geoip")] {
        let _ = std::fs::remove_dir_all(dir);
    }
    if purge_core || !paths.default_core_path().is_file() {
        let _ = std::fs::remove_dir_all(&paths.root);
    }
}

pub fn ensure_system_core_fallback(engine: &Arc<Engine>) {
    if !engine.core_installed()
        && let Some(sys_bin) = find_system_singbox(&engine.paths().default_core_path())
    {
        engine.clone().update_settings(|s| {
            s.core_path = sys_bin.to_string_lossy().into_owned();
        });
    }
}

pub async fn run_cli_command(engine: &Arc<Engine>, action: CommandAction) -> Result<()> {
    ensure_system_core_fallback(engine);
    match action {
        CommandAction::Start => {
            engine.refresh_core_version().await;
            if engine.clone().attach_running_core().await {
                let pid = running_pid(engine.paths()).map(|p| format!(" (PID {p})")).unwrap_or_default();
                println!("sing-box is already running{pid}.");
                return Ok(());
            }
            if engine.total_nodes() == 0 {
                bail!("no proxy nodes configured yet — run `boxpilot-tui` to import a subscription first");
            }
            engine.clone().start_async().await?;
            mark_initialized(engine.paths());
            let s = engine.settings();
            let _ = write_proxy_script(engine.paths(), s.mixed_port, &s.sysproxy_bypass);
            let pid = running_pid(engine.paths()).map(|p| format!(" (PID {p})")).unwrap_or_default();
            println!("sing-box started{pid} on 127.0.0.1:{} [{}].", s.mixed_port, s.mode.as_str());
        }
        CommandAction::Stop => {
            if engine.clone().attach_running_core().await {
                engine.clone().stop();
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            stop_detached(engine.paths());
            println!("sing-box stopped.");
        }
        CommandAction::Restart => {
            engine.refresh_core_version().await;
            let _ = engine.clone().attach_running_core().await;
            engine.clone().restart_async().await?;
            let s = engine.settings();
            let _ = write_proxy_script(engine.paths(), s.mixed_port, &s.sysproxy_bypass);
            let pid = running_pid(engine.paths()).map(|p| format!(" (PID {p})")).unwrap_or_default();
            println!("sing-box restarted{pid} on 127.0.0.1:{} [{}].", s.mixed_port, s.mode.as_str());
        }
        CommandAction::Status => {
            engine.refresh_core_version().await;
            let running = engine.clone().attach_running_core().await;
            let s = engine.settings();
            let pid = running_pid(engine.paths());
            let core_ver = engine
                .core_version()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "not installed".into());
            let active_node = engine
                .groups()
                .into_iter()
                .find(|g| g.name == boxpilot_core::config::TAG_PROXY)
                .map(|g| g.now)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "-".into());
            println!(
                "Service:      {}",
                match (running, pid) {
                    (true, Some(p)) => format!("running (PID {p})"),
                    (true, None) => "running (external)".into(),
                    (false, _) => "stopped".into(),
                }
            );
            println!("Core:         sing-box {core_ver} ({})", engine.core_path().display());
            println!("Mode:         {}", s.mode.as_str());
            println!("Selected:     {active_node}");
            println!(
                "Mixed Port:   {}:{} (HTTP & SOCKS5)",
                if s.allow_lan { "0.0.0.0" } else { "127.0.0.1" },
                s.mixed_port
            );
            println!(
                "Transparent:  {}",
                if s.tun_enabled {
                    "TUN enabled".to_string()
                } else if s.tproxy_enabled {
                    format!(
                        "Linux TProxy (port {}, rules: {})",
                        s.tproxy_port,
                        if crate::tproxy::is_tproxy_active() { "active" } else { "inactive" }
                    )
                } else {
                    "off (ports / shell env only)".into()
                }
            );
            println!(
                "Shell Proxy:  {}",
                if is_shell_proxy_enabled(engine.paths()) { "auto-injected" } else { "off" }
            );
            println!(
                "Docker Proxy: {}",
                match docker_proxy_state() {
                    DockerProxyState::Enabled(u) => format!("enabled ({u})"),
                    DockerProxyState::Disabled => "disabled".into(),
                    DockerProxyState::Unavailable => "n/a".into(),
                }
            );
            println!(
                "Autostart:    {}",
                if is_boot_service_enabled() { "enabled" } else { "disabled" }
            );
            println!("Nodes:        {} across {} subscription(s)", engine.total_nodes(), engine.subscriptions().len());
            println!("Data Dir:     {}", engine.paths().root.display());
        }
        CommandAction::Mode(mode) => {
            let running = engine.clone().attach_running_core().await;
            engine.clone().set_mode(mode);
            if running {
                let _ = engine.api().set_mode(mode.as_str()).await;
            }
            println!("Mode set to {}.", mode.as_str());
        }
        CommandAction::Update => {
            let _ = engine.clone().attach_running_core().await;
            engine.clone().update_all();
            engine.clone().update_all_rule_providers();
            // Wait until subscription updates settle.
            tokio::time::sleep(Duration::from_millis(200)).await;
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while engine.any_updating() && std::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            // Allow any debounced core reload (1.2s debounce) to complete if running.
            if engine.status().is_running() {
                tokio::time::sleep(Duration::from_millis(1600)).await;
            }
            println!(
                "Updated subscriptions and rule-sets ({} total nodes).",
                engine.total_nodes()
            );
        }
        CommandAction::Env { unset } => {
            let s = engine.settings();
            print!("{}", env_export_snippet(s.mixed_port, &s.sysproxy_bypass, unset));
        }
        CommandAction::Reset { purge_core } => {
            let paths = engine.paths().clone();
            let s = engine.settings();
            if engine.clone().attach_running_core().await {
                engine.clone().stop();
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            stop_detached(&paths);
            let _ = set_shell_proxy_enabled(&paths, s.mixed_port, &s.sysproxy_bypass, false);
            if matches!(docker_proxy_state(), DockerProxyState::Enabled(_)) {
                let _ = set_docker_proxy(false, s.mixed_port, &s.sysproxy_bypass, None);
            }
            if is_boot_service_enabled() {
                let _ = set_boot_service(false, &paths, None);
            }
            clear_initialized(&paths);
            engine.reset_blocking(boxpilot_core::ResetScope::ALL);
            for extra in ["proxy.sh", "shell_proxy.enabled", "active_preset.txt"] {
                let _ = std::fs::remove_file(paths.root.join(extra));
            }
            if purge_core {
                let _ = std::fs::remove_dir_all(&paths.root);
                println!("Reset complete: stopped sing-box and removed {}", paths.root.display());
            } else {
                // Remove empty root directory if no downloaded core binary exists inside `core/`.
                let has_core = paths.default_core_path().is_file();
                if !has_core {
                    let _ = std::fs::remove_dir_all(&paths.root);
                }
                println!(
                    "Reset complete: wiped all configuration, subscriptions, and rule-sets in {}{}.",
                    paths.root.display(),
                    if has_core { " (kept downloaded sing-box core; pass `reset --all` to remove it too)" } else { "" }
                );
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_subcommands_and_options() {
        let a = parse_args(["bp", "--data-dir", "/tmp/bp", "mode", "global"].map(String::from)).unwrap();
        assert_eq!(a.data_dir, Some(PathBuf::from("/tmp/bp")));
        assert_eq!(a.action, CommandAction::Mode(ProxyMode::Global));

        let b = parse_args(["bp", "env", "--unset"].map(String::from)).unwrap();
        assert_eq!(b.action, CommandAction::Env { unset: true });

        let c = parse_args(["bp"].map(String::from)).unwrap();
        assert_eq!(c.action, CommandAction::Tui);

        let d = parse_args(["bp", "--reset"].map(String::from)).unwrap();
        assert_eq!(d.action, CommandAction::Reset { purge_core: false });

        let e = parse_args(["bp", "reset", "--all"].map(String::from)).unwrap();
        assert_eq!(e.action, CommandAction::Reset { purge_core: true });

        let f = parse_args(["bp", "--init"].map(String::from)).unwrap();
        assert_eq!(f.action, CommandAction::Wizard);

        let g = parse_args(["bp", "--stop"].map(String::from)).unwrap();
        assert_eq!(g.action, CommandAction::Stop);
    }
}
