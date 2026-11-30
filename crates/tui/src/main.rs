//! `boxpilot-tui`: Headless sing-box proxy manager for Linux & BSD.

#[cfg(not(all(unix, not(target_os = "macos"))))]
compile_error!("boxpilot-tui only supports Linux and BSD.");

mod cli;
mod clipboard;
mod host;
mod i18n;
mod paths;
mod self_update;
mod server;
mod tproxy;
mod tui;

use anyhow::Result;
use boxpilot_core::Engine;
use boxpilot_core::model::UpdateMode;

use crate::cli::{
    CommandAction, ensure_system_core_fallback, force_stop_all, parse_args, print_help,
    run_cli_command, wipe_configuration,
};
use crate::host::DetachedCoreHost;
use crate::i18n::set_language;
use crate::paths::{is_initialized, resolve_paths};

fn main() -> Result<()> {
    let cli = match parse_args(std::env::args()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e:#}");
            std::process::exit(2);
        }
    };

    match cli.action {
        CommandAction::Help => {
            print_help();
            return Ok(());
        }
        CommandAction::Version => {
            println!("boxpilot-tui {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }

    let paths = resolve_paths(cli.data_dir.as_deref());

    if cli.action == CommandAction::Stop {
        let (sb_cnt, tui_cnt) = force_stop_all(&paths);
        println!(
            "Stopped proxy service and cleaned up system/transparent proxy settings (sing-box stopped: {sb_cnt}, TUI closed: {tui_cnt})."
        );
        return Ok(());
    }

    if let CommandAction::Reset { purge_core } = cli.action {
        let had_core = paths.default_core_path().is_file();
        wipe_configuration(&paths, purge_core);
        if purge_core {
            println!("Reset complete: stopped sing-box and removed {}", paths.root.display());
        } else {
            println!(
                "Reset complete: wiped all configuration files in {}{}.",
                paths.root.display(),
                if had_core { " (kept downloaded sing-box core; pass `reset --all` to remove it too)" } else { "" }
            );
        }
        return Ok(());
    }

    if cli.action == CommandAction::Wizard {
        // `--init` / `--wizard` resets configuration first, then opens the setup wizard fresh.
        wipe_configuration(&paths, false);
    }

    let first_run = !is_initialized(&paths);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("boxpilot-tui")
        .enable_all()
        .build()?;

    let host = DetachedCoreHost::new(paths.clone());
    let (engine, events) = Engine::with_host(runtime.handle().clone(), paths, host)?;

    // Sanitize desktop-only settings so BoxPilot desktop updater/tray/gsettings never fire.
    engine.clone().update_settings(|s| {
        s.system_proxy = false;
        s.launch_at_login = false;
        s.update_mode = UpdateMode::Off;
    });
    ensure_system_core_fallback(&engine);
    set_language(engine.settings().language);

    match cli.action {
        CommandAction::SmokeTest => {
            tui::run_headless_smoke_test(engine, events)?;
        }
        CommandAction::Tui => {
            engine.clone().startup_headless(!first_run);
            runtime.block_on(async {
                tokio::task::block_in_place(|| {
                    tui::run_interactive(engine, events, first_run, cli.skip_wizard)
                })
            })?;
        }
        CommandAction::Wizard => {
            engine.clone().startup_headless(false);
            runtime.block_on(async {
                tokio::task::block_in_place(|| tui::run_interactive(engine, events, true, false))
            })?;
        }
        other => {
            runtime.block_on(run_cli_command(&engine, other))?;
        }
    }

    Ok(())
}
