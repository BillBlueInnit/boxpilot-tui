//! Data directory resolution, first-run state, and system binary discovery on Linux & BSD.

use std::path::{Path, PathBuf};

use boxpilot_core::store::Paths;

pub const APP_DIR_NAME: &str = "boxpilot-tui";
const INIT_MARKER: &str = ".initialized";

/// Resolves the `boxpilot-tui` data folder:
/// 1. Explicit `--data-dir <path>` CLI override
/// 2. `BOXPILOT_TUI_DATA_DIR` environment variable
/// 3. Portable `data/` directory next to the running binary
/// 4. `$XDG_CONFIG_HOME/boxpilot-tui` (or `~/.config/boxpilot-tui`)
pub fn resolve_paths(cli_override: Option<&Path>) -> Paths {
    if let Some(p) = cli_override {
        return Paths::at(p.to_path_buf());
    }
    if let Some(env_dir) = std::env::var_os("BOXPILOT_TUI_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        return Paths::at(env_dir);
    }
    if let Some(portable) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("data")))
        .filter(|d| d.is_dir())
    {
        return Paths::at(portable);
    }
    Paths::at(config_home().join(APP_DIR_NAME))
}

fn config_home() -> PathBuf {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    };
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".config"))
}

/// Returns `true` only after the First-Run Setup Wizard has completed (or `start`
/// explicitly marked it). Notably does NOT check `settings.json`, because `Engine`
/// writes initial `settings.json` (`clash_api_secret`, `probe_port`) at startup!
pub fn is_initialized(paths: &Paths) -> bool {
    paths.root.join(INIT_MARKER).is_file()
}

pub fn mark_initialized(paths: &Paths) {
    let _ = std::fs::create_dir_all(&paths.root);
    let _ = std::fs::write(paths.root.join(INIT_MARKER), b"1\n");
}

pub fn clear_initialized(paths: &Paths) {
    let _ = std::fs::remove_file(paths.root.join(INIT_MARKER));
}

/// Searches standard Linux/BSD binary locations and `$PATH` for a pre-installed `sing-box`.
pub fn find_system_singbox(exclude: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![
        PathBuf::from("/usr/local/bin/sing-box"),
        PathBuf::from("/usr/bin/sing-box"),
        PathBuf::from("/bin/sing-box"),
    ];
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join("sing-box"));
        }
    }
    candidates.into_iter().find(|p| p.is_file() && p != exclude)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_override_wins() {
        let tmp = std::env::temp_dir().join("boxpilot-tui-path-test");
        let paths = resolve_paths(Some(&tmp));
        assert_eq!(paths.root, tmp);
    }

    #[test]
    fn settings_json_alone_does_not_skip_wizard() {
        let tmp = std::env::temp_dir().join("boxpilot-tui-init-marker-test");
        let _ = std::fs::remove_dir_all(&tmp);
        let paths = Paths::at(tmp.clone());
        paths.ensure().unwrap();
        std::fs::write(paths.settings_file(), b"{}").unwrap();
        assert!(!is_initialized(&paths));
        mark_initialized(&paths);
        assert!(is_initialized(&paths));
        clear_initialized(&paths);
        assert!(!is_initialized(&paths));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
