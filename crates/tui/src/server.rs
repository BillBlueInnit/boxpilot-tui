//! Headless Linux & BSD server integrations:
//! - Server / DevOps routing preset (Docker Hub, ghcr.io, quay.io, k8s, GitHub, HuggingFace, AI, etc.)
//! - Smart shell proxy script (`proxy.sh` + `.bashrc` / `.zshrc` / `.profile` injection)
//! - Docker daemon proxy (`/etc/systemd/system/docker.service.d/boxpilot-proxy.conf`)
//! - Native boot autostart service (`systemd`, `OpenRC`, FreeBSD/OpenBSD `rc.d`)
//! - Self-installation into `$PATH` (`/usr/local/bin` or `~/.local/bin`) with `bp` short alias

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use boxpilot_core::Engine;
use boxpilot_core::rules::RuleProfile;
use boxpilot_core::store::{Paths, write_atomic};
#[cfg(unix)]
use boxpilot_core::sys::{NEEDS_PASSWORD, WRONG_PASSWORD};

use crate::host::DetachedCoreHost;

const RC_BEGIN: &str = "# >>> boxpilot-tui >>>";
const RC_END: &str = "# <<< boxpilot-tui <<<";
const SHELL_PROXY_MARKER: &str = "shell_proxy.enabled";
const PRESET_MARKER: &str = "active_preset.txt";
const SERVER_GROUP_NAME: &str = "Server-DevOps";

const DOCKER_DROPIN_DIR: &str = "/etc/systemd/system/docker.service.d";
const DOCKER_DROPIN_FILE: &str = "/etc/systemd/system/docker.service.d/boxpilot-proxy.conf";

/// Curated domain suffixes frequently blocked or rate-limited on mainland servers
/// without reliable public mirrors (container registries, developer packages, AI/ML hubs).
const SERVER_DEVOPS_RULES: &[&str] = &[
    // Container registries (Docker Hub, GitHub Container Registry, Quay, K8s, GCR, NVIDIA)
    "DOMAIN-SUFFIX,docker.io,proxy",
    "DOMAIN-SUFFIX,docker.com,proxy",
    "DOMAIN-SUFFIX,dockerstatic.com,proxy",
    "DOMAIN-SUFFIX,ghcr.io,proxy",
    "DOMAIN-SUFFIX,quay.io,proxy",
    "DOMAIN-SUFFIX,gcr.io,proxy",
    "DOMAIN-SUFFIX,k8s.io,proxy",
    "DOMAIN-SUFFIX,nvcr.io,proxy",
    "DOMAIN-SUFFIX,mcr.microsoft.com,proxy",
    // Code hosting & CI artifacts
    "DOMAIN-SUFFIX,github.com,proxy",
    "DOMAIN-SUFFIX,githubusercontent.com,proxy",
    "DOMAIN-SUFFIX,githubassets.com,proxy",
    "DOMAIN-SUFFIX,github.io,proxy",
    "DOMAIN-SUFFIX,gitlab.com,proxy",
    // AI / ML models & APIs
    "DOMAIN-SUFFIX,huggingface.co,proxy",
    "DOMAIN-SUFFIX,hf.co,proxy",
    "DOMAIN-SUFFIX,openai.com,proxy",
    "DOMAIN-SUFFIX,chatgpt.com,proxy",
    "DOMAIN-SUFFIX,anthropic.com,proxy",
    "DOMAIN-SUFFIX,claude.ai,proxy",
    "DOMAIN-SUFFIX,generativelanguage.googleapis.com,proxy",
    "DOMAIN-SUFFIX,openrouter.ai,proxy",
    "DOMAIN-SUFFIX,groq.com,proxy",
    "DOMAIN-SUFFIX,x.ai,proxy",
    // Language toolchains, Linux repos & bot APIs without reliable mirrors
    "DOMAIN-SUFFIX,crates.io,proxy",
    "DOMAIN-SUFFIX,rust-lang.org,proxy",
    "DOMAIN-SUFFIX,rustup.rs,proxy",
    "DOMAIN-SUFFIX,golang.org,proxy",
    "DOMAIN-SUFFIX,pkg.go.dev,proxy",
    "DOMAIN-SUFFIX,storage.googleapis.com,proxy",
    "DOMAIN-SUFFIX,dl.google.com,proxy",
    "DOMAIN-SUFFIX,packages.cloud.google.com,proxy",
    "DOMAIN-SUFFIX,cache.nixos.org,proxy",
    "DOMAIN-SUFFIX,apt.llvm.org,proxy",
    "DOMAIN-SUFFIX,launchpadcontent.net,proxy",
    "DOMAIN-SUFFIX,npmjs.org,proxy",
    "DOMAIN-SUFFIX,pypi.org,proxy",
    "DOMAIN-SUFFIX,pythonhosted.org,proxy",
    "DOMAIN-SUFFIX,deno.land,proxy",
    "DOMAIN-SUFFIX,jsr.io,proxy",
    "DOMAIN-SUFFIX,bun.sh,proxy",
    "DOMAIN-SUFFIX,telegram.org,proxy",
    "DOMAIN-SUFFIX,t.me,proxy",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiRulePreset {
    /// Tailored for headless servers: Docker/OCI, GitHub, AI, HuggingFace, and package managers via proxy.
    ServerDevOps,
    /// Recommended Daily preset (AI, YouTube, Google, Telegram, GitHub + ad blocking).
    Daily,
    /// Pure mode: no preset rule-sets loaded; relies solely on `CustomRule.list` and the chosen FallbackPolicy.
    CustomOnly,
}

impl TuiRulePreset {
    pub fn id(self) -> &'static str {
        match self {
            Self::ServerDevOps => "server",
            Self::Daily => "daily",
            Self::CustomOnly => "custom",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim() {
            "server" => Some(Self::ServerDevOps),
            "daily" => Some(Self::Daily),
            "custom" | "minimal" => Some(Self::CustomOnly),
            _ => None,
        }
    }
}

/// Unified bottom-layer fallback policy for traffic not matched by upper-layer preset/custom rules.
/// Eliminates conflicts between `bypass_cn` and `final_direct` by combining them into one clear choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackPolicy {
    /// Mainland China (`geosite-cn` & `geoip-cn`) goes direct; all other unmatched traffic goes via proxy.
    BypassCn,
    /// Strict whitelist: unmatched traffic goes direct (only explicitly matched upper-layer rules use proxy).
    DirectOnly,
    /// Global proxy fallback: all unmatched traffic goes via proxy (even domestic unless matched by custom rules).
    ProxyAll,
}

impl FallbackPolicy {
    pub fn from_settings(s: &boxpilot_core::model::Settings) -> Self {
        if s.final_direct {
            Self::DirectOnly
        } else if s.bypass_cn {
            Self::BypassCn
        } else {
            Self::ProxyAll
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::BypassCn => Self::DirectOnly,
            Self::DirectOnly => Self::ProxyAll,
            Self::ProxyAll => Self::BypassCn,
        }
    }
}

pub fn apply_fallback_policy(engine: &Arc<Engine>, policy: FallbackPolicy) {
    engine.clone().update_settings(|s| match policy {
        FallbackPolicy::BypassCn => {
            s.bypass_cn = true;
            s.final_direct = false;
        }
        FallbackPolicy::DirectOnly => {
            s.bypass_cn = false;
            s.final_direct = true;
        }
        FallbackPolicy::ProxyAll => {
            s.bypass_cn = false;
            s.final_direct = false;
        }
    });
}

pub fn active_preset(engine: &Engine) -> TuiRulePreset {
    if let Ok(s) = std::fs::read_to_string(engine.paths().root.join(PRESET_MARKER))
        && let Some(p) = TuiRulePreset::from_id(&s)
    {
        return p;
    }
    match engine.active_rule_profile() {
        Some(RuleProfile::Daily) => TuiRulePreset::Daily,
        Some(RuleProfile::MinimalBypassCn) => TuiRulePreset::CustomOnly,
        _ => {
            if engine.settings().custom_rules.contains(&format!("#!group {SERVER_GROUP_NAME}")) {
                TuiRulePreset::ServerDevOps
            } else {
                TuiRulePreset::CustomOnly
            }
        }
    }
}

/// Applies the upper-layer rule preset while preserving the user's chosen `FallbackPolicy`
/// (unless `fallback_override` is explicitly provided, e.g. from the Setup Wizard).
pub fn apply_tui_preset(
    engine: &Arc<Engine>,
    preset: TuiRulePreset,
    fallback_override: Option<FallbackPolicy>,
) -> Result<()> {
    let saved_fallback = fallback_override.unwrap_or_else(|| FallbackPolicy::from_settings(&engine.settings()));
    let existing = engine.rule_providers();
    let preset_ids: Vec<String> = existing
        .iter()
        .filter(|p| p.preset.is_some())
        .map(|p| p.id.clone())
        .collect();
    if !preset_ids.is_empty() {
        engine.clone().remove_rule_providers(&preset_ids);
    }

    match preset {
        TuiRulePreset::ServerDevOps => {
            for svc in ["github", "ai", "google", "telegram"] {
                let _ = engine.clone().add_service_preset(svc);
            }
            let current_text = engine.settings().custom_rules;
            let updated_text = upsert_server_devops_section(&current_text);
            engine.clone().set_custom_rules(updated_text)?;
            engine.clone().update_settings(|s| {
                s.block_ads = false;
            });
        }
        TuiRulePreset::Daily => {
            strip_server_devops_section(engine)?;
            for svc in ["ai", "youtube", "google", "telegram", "github"] {
                let _ = engine.clone().add_service_preset(svc);
            }
            engine.clone().update_settings(|s| {
                s.block_ads = true;
            });
        }
        TuiRulePreset::CustomOnly => {
            strip_server_devops_section(engine)?;
            engine.clone().update_settings(|s| {
                s.block_ads = false;
            });
        }
    }
    apply_fallback_policy(engine, saved_fallback);
    let _ = std::fs::write(engine.paths().root.join(PRESET_MARKER), preset.id());
    Ok(())
}

fn upsert_server_devops_section(existing: &str) -> String {
    let cleaned = remove_group_section(existing, SERVER_GROUP_NAME);
    let mut out = cleaned.trim_end().to_string();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(&format!("#!group {SERVER_GROUP_NAME}\n"));
    for rule in SERVER_DEVOPS_RULES {
        out.push_str(rule);
        out.push('\n');
    }
    out
}

fn strip_server_devops_section(engine: &Arc<Engine>) -> Result<()> {
    let current = engine.settings().custom_rules;
    let cleaned = remove_group_section(&current, SERVER_GROUP_NAME);
    if cleaned != current {
        engine.clone().set_custom_rules(cleaned)?;
    }
    Ok(())
}

fn remove_group_section(text: &str, group_name: &str) -> String {
    let header = format!("#!group {group_name}");
    let mut out = Vec::new();
    let mut skipping = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("#!group ") {
            skipping = rest.trim().eq_ignore_ascii_case(group_name);
            if !skipping {
                out.push(line);
            }
            continue;
        }
        if !skipping || trimmed == header {
            if !skipping {
                out.push(line);
            }
        }
    }
    let joined = out.join("\n");
    if joined.trim().is_empty() {
        String::new()
    } else {
        format!("{}\n", joined.trim_end())
    }
}

// ------------------------------------------------------------ Shell Proxy

pub fn proxy_script_path(paths: &Paths) -> PathBuf {
    paths.root.join("proxy.sh")
}

pub fn fish_proxy_script_path(paths: &Paths) -> PathBuf {
    paths.root.join("proxy.fish")
}

pub fn normalize_no_proxy(bypass: &str) -> String {
    if bypass.trim().is_empty() || bypass == boxpilot_core::model::DEFAULT_BYPASS {
        return "localhost,127.0.0.1,::1,127.0.0.0/8,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,.local".into();
    }
    let mut out: Vec<String> = Vec::new();
    let mut push_unique = |val: &str| {
        if !out.iter().any(|x| x == val) {
            out.push(val.to_string());
        }
    };
    for raw in bypass.split([';', ',']).map(str::trim).filter(|s| !s.is_empty()) {
        match raw {
            "<local>" => push_unique(".local"),
            "127.*" => {
                push_unique("127.0.0.1");
                push_unique("::1");
                push_unique("127.0.0.0/8");
            }
            "10.*" => push_unique("10.0.0.0/8"),
            "192.168.*" => push_unique("192.168.0.0/16"),
            s if s.starts_with("172.") && s.ends_with(".*") => push_unique("172.16.0.0/12"),
            s => {
                let cleaned = s.trim_start_matches('*');
                if !cleaned.is_empty() {
                    push_unique(cleaned);
                }
            }
        }
    }
    if out.is_empty() {
        "localhost,127.0.0.1,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,.local".into()
    } else {
        out.join(",")
    }
}

/// Prints shell `export` (or `unset`) statements suitable for `eval "$(boxpilot-tui env)"`.
pub fn env_export_snippet(port: u16, bypass: &str, unset: bool) -> String {
    if unset {
        return "unset http_proxy https_proxy all_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY no_proxy NO_PROXY\n".into();
    }
    let no_proxy = normalize_no_proxy(bypass);
    format!(
        "export http_proxy=\"http://127.0.0.1:{port}\"\n\
         export https_proxy=\"http://127.0.0.1:{port}\"\n\
         export all_proxy=\"socks5h://127.0.0.1:{port}\"\n\
         export HTTP_PROXY=\"http://127.0.0.1:{port}\"\n\
         export HTTPS_PROXY=\"http://127.0.0.1:{port}\"\n\
         export ALL_PROXY=\"socks5h://127.0.0.1:{port}\"\n\
         export no_proxy=\"{no_proxy}\"\n\
         export NO_PROXY=\"{no_proxy}\"\n"
    )
}

/// Writes `<data_dir>/proxy.sh` containing `proxy_on`, `proxy_off`, `proxy_status`
/// and smart auto-export (activates ONLY when `sing-box` is actually alive, so stopping
/// the core never breaks `curl` / `git` / `apt` / `pkg` in new shells).
pub fn write_proxy_script(paths: &Paths, port: u16, bypass: &str) -> Result<PathBuf> {
    paths.ensure()?;
    let script_path = proxy_script_path(paths);
    let pid_file = DetachedCoreHost::pid_file(paths);
    let marker_file = paths.root.join(SHELL_PROXY_MARKER);
    let no_proxy = normalize_no_proxy(bypass);
    let content = format!(
        r#"# Generated by boxpilot-tui — source this file in ~/.bashrc or ~/.zshrc
proxy_on() {{
    export http_proxy="http://127.0.0.1:{port}"
    export https_proxy="http://127.0.0.1:{port}"
    export all_proxy="socks5h://127.0.0.1:{port}"
    export HTTP_PROXY="http://127.0.0.1:{port}"
    export HTTPS_PROXY="http://127.0.0.1:{port}"
    export ALL_PROXY="socks5h://127.0.0.1:{port}"
    export no_proxy="{no_proxy}"
    export NO_PROXY="{no_proxy}"
}}

proxy_off() {{
    unset http_proxy https_proxy all_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY no_proxy NO_PROXY
}}

proxy_status() {{
    if [ -n "${{http_proxy:-}}" ]; then
        echo "shell proxy: ON ($http_proxy)"
    else
        echo "shell proxy: OFF"
    fi
}}

# Auto-enable in new shells only when enabled AND background sing-box PID is alive
if [ -f "{marker}" ] && [ -f "{pid}" ]; then
    _bp_pid="$(cat "{pid}" 2>/dev/null || true)"
    if [ -n "$_bp_pid" ] && kill -0 "$_bp_pid" 2>/dev/null; then
        proxy_on
    fi
    unset _bp_pid
fi
"#,
        port = port,
        no_proxy = no_proxy,
        marker = marker_file.display(),
        pid = pid_file.display(),
    );
    write_atomic(&script_path, content.as_bytes())?;

    let fish_path = fish_proxy_script_path(paths);
    let fish_content = format!(
        r#"# Generated by boxpilot-tui — source this file in ~/.config/fish/config.fish
function proxy_on
    set -gx http_proxy "http://127.0.0.1:{port}"
    set -gx https_proxy "http://127.0.0.1:{port}"
    set -gx all_proxy "socks5h://127.0.0.1:{port}"
    set -gx HTTP_PROXY "http://127.0.0.1:{port}"
    set -gx HTTPS_PROXY "http://127.0.0.1:{port}"
    set -gx ALL_PROXY "socks5h://127.0.0.1:{port}"
    set -gx no_proxy "{no_proxy}"
    set -gx NO_PROXY "{no_proxy}"
end

function proxy_off
    set -e http_proxy https_proxy all_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY no_proxy NO_PROXY
end

function proxy_status
    if set -q http_proxy; and test -n "$http_proxy"
        echo "shell proxy: ON ($http_proxy)"
    else
        echo "shell proxy: OFF"
    end
end

if test -f "{marker}"; and test -f "{pid}"
    set -l _bp_pid (string trim (cat "{pid}" 2>/dev/null))
    if test -n "$_bp_pid"; and kill -0 "$_bp_pid" 2>/dev/null
        proxy_on
    end
end
"#,
        port = port,
        no_proxy = no_proxy,
        marker = marker_file.display(),
        pid = pid_file.display(),
    );
    write_atomic(&fish_path, fish_content.as_bytes())?;

    Ok(script_path)
}

fn shell_rc_targets() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for name in [".bashrc", ".zshrc", ".profile"] {
        let p = home.join(name);
        if p.is_file() {
            files.push(p);
        }
    }
    if files.is_empty() {
        // Ensure at least ~/.profile (and ~/.bashrc on Linux) gets created if none exist yet.
        files.push(home.join(".profile"));
        if cfg!(target_os = "linux") {
            files.push(home.join(".bashrc"));
        }
    }
    files
}

pub fn is_shell_proxy_enabled(paths: &Paths) -> bool {
    paths.root.join(SHELL_PROXY_MARKER).is_file()
}

pub fn set_shell_proxy_enabled(paths: &Paths, port: u16, bypass: &str, enabled: bool) -> Result<Vec<PathBuf>> {
    let script = write_proxy_script(paths, port, bypass)?;
    let fish_script = fish_proxy_script_path(paths);
    let marker = paths.root.join(SHELL_PROXY_MARKER);
    let targets = shell_rc_targets();
    let snippet = format!(
        "{RC_BEGIN}\n[ -f \"{}\" ] && . \"{}\"\n{RC_END}",
        script.display(),
        script.display()
    );
    let fish_snippet = format!(
        "{RC_BEGIN}\ntest -f \"{}\"; and source \"{}\"\n{RC_END}",
        fish_script.display(),
        fish_script.display()
    );
    let fish_rc = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/fish/config.fish"));
    let has_fish = fish_rc.as_ref().is_some_and(|p| p.is_file() || p.parent().is_some_and(Path::is_dir))
        || std::env::var("SHELL").is_ok_and(|s| s.ends_with("fish"));

    let mut touched = Vec::new();
    if enabled {
        write_atomic(&marker, b"1\n")?;
        for rc in targets {
            let existing = std::fs::read_to_string(&rc).unwrap_or_default();
            let stripped = strip_rc_block(&existing);
            let mut updated = stripped.trim_end().to_string();
            if !updated.is_empty() {
                updated.push_str("\n\n");
            }
            updated.push_str(&snippet);
            updated.push('\n');
            write_atomic(&rc, updated.as_bytes())?;
            touched.push(rc);
        }
        if has_fish
            && let Some(frc) = fish_rc
        {
            if let Some(parent) = frc.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let existing = std::fs::read_to_string(&frc).unwrap_or_default();
            let stripped = strip_rc_block(&existing);
            let mut updated = stripped.trim_end().to_string();
            if !updated.is_empty() {
                updated.push_str("\n\n");
            }
            updated.push_str(&fish_snippet);
            updated.push('\n');
            write_atomic(&frc, updated.as_bytes())?;
            touched.push(frc);
        }
    } else {
        let _ = std::fs::remove_file(&marker);
        let mut all_rcs = targets;
        if let Some(frc) = fish_rc {
            all_rcs.push(frc);
        }
        for rc in all_rcs {
            if let Ok(existing) = std::fs::read_to_string(&rc) {
                let stripped = strip_rc_block(&existing);
                if stripped != existing {
                    write_atomic(&rc, stripped.as_bytes())?;
                    touched.push(rc);
                }
            }
        }
    }
    Ok(touched)
}

fn strip_rc_block(content: &str) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    for line in content.lines() {
        if line.trim() == RC_BEGIN {
            inside = true;
            continue;
        }
        if line.trim() == RC_END {
            inside = false;
            continue;
        }
        if !inside {
            out.push(line);
        }
    }
    let joined = out.join("\n");
    if joined.trim().is_empty() {
        String::new()
    } else {
        format!("{}\n", joined.trim_end())
    }
}

// ------------------------------------------------------------ Privileged helper (`root` / `sudo` / `doas`)

fn find_tool(name: &str) -> Option<PathBuf> {
    ["/usr/sbin", "/sbin", "/usr/bin", "/bin", "/usr/local/sbin", "/usr/local/bin"]
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.is_file())
}

/// Runs a shell script as `root`: directly if `euid == 0`, else via `sudo -n` / `doas -n`,
/// or `sudo -S` when `password` is supplied. Returns `Err(NEEDS_PASSWORD)` when a password
/// is needed so the TUI can pop up a password input modal.
pub fn run_root_script(script: &str, password: Option<&str>) -> Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write as _;
        if boxpilot_core::sys::is_elevated() {
            let out = Command::new("/bin/sh")
                .args(["-eu", "-c", script])
                .output()
                .context("run root shell")?;
            if !out.status.success() {
                bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
            }
            return Ok(());
        }

        if let Some(pw) = password {
            let sudo = find_tool("sudo").ok_or_else(|| anyhow!("sudo is not installed"))?;
            let mut child = Command::new(sudo)
                .args(["-S", "-p", "", "--", "/bin/sh", "-eu", "-c", script])
                .env("LC_ALL", "C")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .context("spawn sudo")?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(format!("{pw}\n").as_bytes());
            }
            let out = child.wait_with_output().context("wait sudo")?;
            if out.status.success() {
                return Ok(());
            }
            let err = String::from_utf8_lossy(&out.stderr);
            if err.contains("incorrect password")
                || err.contains("Sorry, try again")
                || err.contains("no password was provided")
            {
                bail!(WRONG_PASSWORD);
            }
            bail!("sudo: {}", err.trim());
        }

        if let Some(sudo) = find_tool("sudo") {
            let quiet = Command::new(sudo)
                .args(["-n", "--", "/bin/sh", "-eu", "-c", script])
                .stdin(Stdio::null())
                .output();
            if quiet.is_ok_and(|o| o.status.success()) {
                return Ok(());
            }
            bail!(NEEDS_PASSWORD);
        }

        if let Some(doas) = find_tool("doas") {
            let quiet = Command::new(doas)
                .args(["-n", "--", "/bin/sh", "-eu", "-c", script])
                .stdin(Stdio::null())
                .output();
            if quiet.is_ok_and(|o| o.status.success()) {
                return Ok(());
            }
            bail!("doas requires running boxpilot-tui as root or configuring nopass");
        }

        bail!("root privileges required (neither sudo nor doas found)")
    }
    #[cfg(not(unix))]
    {
        let _ = (script, password);
        bail!("only supported on Linux and BSD")
    }
}

// ------------------------------------------------------------ Docker Daemon Proxy

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockerProxyState {
    /// No systemd Docker service detected on this host.
    Unavailable,
    Disabled,
    Enabled(String),
}

pub fn docker_proxy_state() -> DockerProxyState {
    if !cfg!(target_os = "linux") || !Path::new("/run/systemd/system").is_dir() {
        return DockerProxyState::Unavailable;
    }
    let has_docker = find_tool("docker").is_some()
        || Path::new("/lib/systemd/system/docker.service").is_file()
        || Path::new("/usr/lib/systemd/system/docker.service").is_file()
        || Path::new("/etc/systemd/system/docker.service").is_file();
    if !has_docker {
        return DockerProxyState::Unavailable;
    }
    if let Ok(text) = std::fs::read_to_string(DOCKER_DROPIN_FILE)
        && let Some(line) = text.lines().find(|l| l.contains("HTTP_PROXY="))
    {
        let url = line
            .split("HTTP_PROXY=")
            .nth(1)
            .unwrap_or("")
            .trim_matches('"')
            .to_string();
        return DockerProxyState::Enabled(url);
    }
    DockerProxyState::Disabled
}

pub fn set_docker_proxy(enabled: bool, port: u16, bypass: &str, password: Option<&str>) -> Result<()> {
    let script = if enabled {
        let no_proxy = normalize_no_proxy(bypass);
        format!(
            "mkdir -p '{dir}'\n\
             cat > '{file}' <<'EOF'\n\
             [Service]\n\
             Environment=\"HTTP_PROXY=http://127.0.0.1:{port}\"\n\
             Environment=\"HTTPS_PROXY=http://127.0.0.1:{port}\"\n\
             Environment=\"NO_PROXY={no_proxy}\"\n\
             EOF\n\
             systemctl daemon-reload\n\
             if systemctl is-active --quiet docker; then systemctl restart docker; fi\n",
            dir = DOCKER_DROPIN_DIR,
            file = DOCKER_DROPIN_FILE,
        )
    } else {
        format!(
            "rm -f '{file}'\n\
             rmdir --ignore-fail-on-non-empty '{dir}' 2>/dev/null || true\n\
             systemctl daemon-reload\n\
             if systemctl is-active --quiet docker; then systemctl restart docker; fi\n",
            dir = DOCKER_DROPIN_DIR,
            file = DOCKER_DROPIN_FILE,
        )
    };
    run_root_script(&script, password)
}

// ------------------------------------------------------------ Boot Service (`systemd` / `OpenRC` / BSD `rc.d`)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitSystem {
    Systemd,
    OpenRc,
    FreeBsdRc,
    OpenBsdRc,
}

impl InitSystem {
    pub fn label(self) -> &'static str {
        match self {
            Self::Systemd => "systemd",
            Self::OpenRc => "OpenRC",
            Self::FreeBsdRc => "FreeBSD rc.d",
            Self::OpenBsdRc => "OpenBSD rc.d",
        }
    }
}

pub fn detect_init_system() -> Option<InitSystem> {
    if cfg!(target_os = "freebsd") || Path::new("/etc/rc.subr").is_file() && Path::new("/usr/local/etc/rc.d").is_dir() {
        return Some(InitSystem::FreeBsdRc);
    }
    if cfg!(target_os = "openbsd") || (Path::new("/etc/rc.d/rc.subr").is_file() && find_tool("rcctl").is_some()) {
        return Some(InitSystem::OpenBsdRc);
    }
    if Path::new("/run/systemd/system").is_dir() {
        return Some(InitSystem::Systemd);
    }
    if Path::new("/sbin/openrc-run").is_file() || find_tool("rc-update").is_some() {
        return Some(InitSystem::OpenRc);
    }
    None
}

pub fn is_boot_service_enabled() -> bool {
    match detect_init_system() {
        Some(InitSystem::Systemd) => {
            if Path::new("/etc/systemd/system/multi-user.target.wants/boxpilot-tui.service").exists() {
                return true;
            }
            if !Path::new("/etc/systemd/system/boxpilot-tui.service").is_file() {
                return false;
            }
            // Always capture stdout & stderr (`.output()`) so systemctl never writes to the TUI terminal!
            Command::new("systemctl")
                .args(["is-enabled", "--quiet", "boxpilot-tui.service"])
                .stdin(Stdio::null())
                .output()
                .is_ok_and(|o| o.status.success())
        }
        Some(InitSystem::OpenRc) => Path::new("/etc/runlevels/default/boxpilot-tui").exists(),
        Some(InitSystem::FreeBsdRc) => std::fs::read_to_string("/etc/rc.conf.d/boxpilot_tui")
            .is_ok_and(|s| s.contains("YES")),
        Some(InitSystem::OpenBsdRc) => {
            Path::new("/etc/rc.d/boxpilot_tui").is_file()
                && Command::new("rcctl")
                    .args(["get", "boxpilot_tui", "status"])
                    .stdin(Stdio::null())
                    .output()
                    .is_ok_and(|o| o.status.success())
        }
        None => false,
    }
}

pub fn set_boot_service(enabled: bool, paths: &Paths, password: Option<&str>) -> Result<InitSystem> {
    let init = detect_init_system().ok_or_else(|| anyhow!("no supported init system detected (systemd / OpenRC / rc.d)"))?;
    let exe = std::env::current_exe().context("locate boxpilot-tui executable")?;
    let exe_str = sh_quote(&exe.to_string_lossy());
    let data_str = sh_quote(&paths.root.to_string_lossy());
    let pid_str = sh_quote(&DetachedCoreHost::pid_file(paths).to_string_lossy());
    let user = std::env::var("SUDO_USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| std::env::var("USER").ok().filter(|u| !u.is_empty()))
        .unwrap_or_else(|| "root".into());

    let script = match (init, enabled) {
        (InitSystem::Systemd, true) => format!(
            "cat > /etc/systemd/system/boxpilot-tui.service <<'EOF'\n\
             [Unit]\n\
             Description=BoxPilot TUI (sing-box proxy service)\n\
             After=network-online.target\n\
             Wants=network-online.target\n\
             \n\
             [Service]\n\
             Type=forking\n\
             User={user}\n\
             PIDFile={pid}\n\
             ExecStart={exe} --data-dir {data} start\n\
             ExecStop={exe} --data-dir {data} stop\n\
             Restart=on-failure\n\
             RestartSec=3\n\
             \n\
             [Install]\n\
             WantedBy=multi-user.target\n\
             EOF\n\
             systemctl daemon-reload\n\
             systemctl enable boxpilot-tui.service\n",
            user = user,
            pid = DetachedCoreHost::pid_file(paths).display(),
            exe = exe_str,
            data = data_str,
        ),
        (InitSystem::Systemd, false) => {
            "systemctl disable boxpilot-tui.service 2>/dev/null || true\n\
             rm -f /etc/systemd/system/boxpilot-tui.service\n\
             systemctl daemon-reload\n"
                .into()
        }
        (InitSystem::OpenRc, true) => format!(
            "cat > /etc/init.d/boxpilot-tui <<'EOF'\n\
             #!/sbin/openrc-run\n\
             name=\"boxpilot-tui\"\n\
             description=\"BoxPilot TUI sing-box service\"\n\
             pidfile={pid_str}\n\
             depend() {{ need net; }}\n\
             start() {{\n\
                 ebegin \"Starting boxpilot-tui\"\n\
                 {exe_str} --data-dir {data_str} start\n\
                 eend $?\n\
             }}\n\
             stop() {{\n\
                 ebegin \"Stopping boxpilot-tui\"\n\
                 {exe_str} --data-dir {data_str} stop\n\
                 eend $?\n\
             }}\n\
             EOF\n\
             chmod 0755 /etc/init.d/boxpilot-tui\n\
             rc-update add boxpilot-tui default\n"
        ),
        (InitSystem::OpenRc, false) => {
            "rc-update del boxpilot-tui default 2>/dev/null || true\n\
             rm -f /etc/init.d/boxpilot-tui\n"
                .into()
        }
        (InitSystem::FreeBsdRc, true) => format!(
            "mkdir -p /usr/local/etc/rc.d /etc/rc.conf.d\n\
             cat > /usr/local/etc/rc.d/boxpilot_tui <<'EOF'\n\
             #!/bin/sh\n\
             # PROVIDE: boxpilot_tui\n\
             # REQUIRE: NETWORKING\n\
             . /etc/rc.subr\n\
             name=\"boxpilot_tui\"\n\
             rcvar=\"boxpilot_tui_enable\"\n\
             pidfile={pid_str}\n\
             start_cmd=\"{exe_str} --data-dir {data_str} start\"\n\
             stop_cmd=\"{exe_str} --data-dir {data_str} stop\"\n\
             load_rc_config $name\n\
             run_rc_command \"$1\"\n\
             EOF\n\
             chmod 0755 /usr/local/etc/rc.d/boxpilot_tui\n\
             printf 'boxpilot_tui_enable=\"YES\"\\n' > /etc/rc.conf.d/boxpilot_tui\n"
        ),
        (InitSystem::FreeBsdRc, false) => {
            "rm -f /etc/rc.conf.d/boxpilot_tui /usr/local/etc/rc.d/boxpilot_tui\n".into()
        }
        (InitSystem::OpenBsdRc, true) => format!(
            "cat > /etc/rc.d/boxpilot_tui <<'EOF'\n\
             #!/bin/ksh\n\
             daemon=\"{exe}\"\n\
             daemon_flags=\"--data-dir {data} start\"\n\
             . /etc/rc.d/rc.subr\n\
             rc_reload=NO\n\
             rc_cmd $1\n\
             EOF\n\
             chmod 0755 /etc/rc.d/boxpilot_tui\n\
             rcctl enable boxpilot_tui\n",
            exe = exe.display(),
            data = paths.root.display(),
        ),
        (InitSystem::OpenBsdRc, false) => {
            "rcctl disable boxpilot_tui 2>/dev/null || true\n\
             rm -f /etc/rc.d/boxpilot_tui\n"
                .into()
        }
    };
    run_root_script(&script, password)?;
    Ok(init)
}

fn sh_quote(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+=".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

// ------------------------------------------------------------ Self-Install + `bp` Alias

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallTarget {
    /// `/usr/local/bin` (system-wide, recommended when root or sudo available).
    UsrLocalBin,
    /// `~/.local/bin` (user-local, requires no root).
    HomeLocalBin,
}

pub fn is_installed_in_path() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    exe.starts_with("/usr/local/bin")
        || exe.starts_with("/usr/bin")
        || std::env::var_os("HOME").is_some_and(|h| exe.starts_with(PathBuf::from(h).join(".local/bin")))
}

pub fn has_bp_alias() -> bool {
    if Path::new("/usr/local/bin/bp").exists() {
        return true;
    }
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".local/bin/bp").exists())
        .unwrap_or(false)
}

pub fn install_self_binary(target: InstallTarget, create_bp_alias: bool, password: Option<&str>) -> Result<PathBuf> {
    let exe = std::env::current_exe().context("locate running binary")?;
    match target {
        InstallTarget::HomeLocalBin => {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| anyhow!("HOME is not set"))?;
            let bin_dir = home.join(".local").join("bin");
            std::fs::create_dir_all(&bin_dir)?;
            let dest = bin_dir.join("boxpilot-tui");
            if exe != dest {
                let tmp = bin_dir.join(".boxpilot-tui.tmp");
                std::fs::copy(&exe, &tmp)?;
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
                }
                std::fs::rename(&tmp, &dest)?;
            }
            if create_bp_alias {
                let alias = bin_dir.join("bp");
                if !alias.exists() {
                    let _ = std::os::unix::fs::symlink("boxpilot-tui", &alias);
                }
            }
            Ok(dest)
        }
        InstallTarget::UsrLocalBin => {
            let dest = PathBuf::from("/usr/local/bin/boxpilot-tui");
            let exe_q = sh_quote(&exe.to_string_lossy());
            let alias_cmd = if create_bp_alias {
                "if [ ! -e /usr/local/bin/bp ] || [ -L /usr/local/bin/bp ]; then ln -sf boxpilot-tui /usr/local/bin/bp; fi\n"
            } else {
                ""
            };
            let script = format!(
                "mkdir -p /usr/local/bin\n\
                 if [ {exe_q} != '/usr/local/bin/boxpilot-tui' ]; then\n\
                     cp {exe_q} /usr/local/bin/.boxpilot-tui.new\n\
                     chmod 0755 /usr/local/bin/.boxpilot-tui.new\n\
                     mv -f /usr/local/bin/.boxpilot-tui.new /usr/local/bin/boxpilot-tui\n\
                 fi\n\
                 {alias_cmd}"
            );
            run_root_script(&script, password)?;
            Ok(dest)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rc_block_insertion_and_removal_is_idempotent() {
        let original = "export PATH=\"$HOME/bin:$PATH\"\n";
        let with_block = format!(
            "{original}\n{RC_BEGIN}\n[ -f \"/tmp/proxy.sh\" ] && . \"/tmp/proxy.sh\"\n{RC_END}\n"
        );
        assert_eq!(strip_rc_block(&with_block), original);
        assert_eq!(strip_rc_block(original), original);
    }

    #[test]
    fn server_devops_section_upserts_cleanly() {
        let user = "DOMAIN-SUFFIX,mycompany.internal,direct\n";
        let once = upsert_server_devops_section(user);
        let twice = upsert_server_devops_section(&once);
        assert_eq!(once, twice);
        assert!(twice.contains("DOMAIN-SUFFIX,mycompany.internal,direct"));
        assert!(twice.contains("DOMAIN-SUFFIX,docker.io,proxy"));
        assert!(twice.contains("DOMAIN-SUFFIX,ghcr.io,proxy"));
        assert!(twice.contains("DOMAIN-SUFFIX,huggingface.co,proxy"));
        assert_eq!(remove_group_section(&twice, SERVER_GROUP_NAME), user);
    }

    #[test]
    fn converts_wininet_wildcards_to_posix_cidr_no_proxy() {
        let s = normalize_no_proxy(boxpilot_core::model::DEFAULT_BYPASS);
        assert!(s.contains("127.0.0.1"));
        assert!(s.contains("10.0.0.0/8"));
        assert!(s.contains("172.16.0.0/12"));
        assert!(s.contains("192.168.0.0/16"));
        assert!(!s.contains("127.*"));
    }
}
