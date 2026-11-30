# How to Use BoxPilot TUI

**English** · [简体中文](usage.zh-CN.md) · [Русский](usage.ru.md) · [Back to README](../README.md)

This guide walks through setting up `boxpilot-tui` on a headless Linux or BSD machine, routing server tools (`curl`, `git`, `docker pull`, package managers) or whole-system traffic through `sing-box`, and automating updates.

## 1. First-run setup

`boxpilot-tui` is a single standalone binary with no external installer script. Copy it onto your server and run it:

```sh
chmod +x boxpilot-tui
./boxpilot-tui
```

On first launch (when `~/.config/boxpilot-tui` is not yet initialized), the **First-Run Setup Wizard** starts automatically:

1. **Language** — choose *System*, *English*, *简体中文*, *繁體中文*, or *Русский* (previewed live).
2. **Install to PATH & `bp` alias** — install into `/usr/local/bin` (system-wide, prompts for `sudo` password if needed) or `~/.local/bin` (no root required) and create the short **`bp`** symlink so you can open the console from anywhere by typing `bp`.
3. **Prepare `sing-box` core** — if `sing-box` is already installed via your package manager (`/usr/bin/sing-box`, `/usr/local/bin/sing-box`), `boxpilot-tui` detects it automatically. Otherwise, set an optional **GitHub Mirror** prefix (e.g. `https://ghfast.top/`) and download the latest official release right inside the wizard.
4. **Routing preset & proxy intake** — pick **Server & DevOps** (recommended for servers), toggle smart shell proxy injection, Docker daemon proxy, global TUN, and boot autostart (`systemd`, `OpenRC`, or BSD `rc.d`).
5. **Import subscription / node** — paste a subscription URL or share link to fetch nodes and start `sing-box` immediately (or press `Enter` on an empty field to configure later).

You can re-run the wizard anytime via `bp wizard` or **[8] Settings → Re-run First-Run Setup Wizard**.

## 2. Background service lifecycle

Unlike desktop apps that sit in a system tray, `boxpilot-tui` runs `sing-box` in an independent background session (`setsid`) with its PID stored in `~/.config/boxpilot-tui/run/sing-box.pid`:

- **Press `q` or `0`** on the main menu to close the TUI while keeping `sing-box` running in the background (safe to close your SSH session).
- **Press `Q` (`Shift+Q`)** on the main menu (or select **[1] Stop Proxy Service**, or run `bp stop`) to stop the background `sing-box` process.
- Re-opening `bp` automatically attaches to the running `sing-box` via its Clash API without interrupting active connections.

## 3. Main console navigation

Use number keys `1`–`9` (or `↑`/`↓`/`j`/`k` + `Enter`) to jump straight to any module:

- **`[1]` Start / Stop Proxy Service** (`r` reloads configuration)
- **`[2]` Switch Routing Mode** — cycles *Rule*, *Global*, and *Direct* live
- **`[3]` Select Nodes & Latency Test**
  - `Tab` / `←` / `→` switches between `Proxy`, `Auto`, and per-subscription groups
  - `Enter` selects the highlighted node
  - `t` runs concurrent URL latency tests; `T` measures real end-to-end HTTPS handshake latency
  - `s` runs an on-demand download speed test **only on the highlighted node** (preventing accidental multi-gigabyte bandwidth usage on metered VPS instances; press `s` again to cancel)
  - `a` cycles Auto strategy (*Quickest*, *Steady*, *List Order*, *Bandwidth*); `g` restricts Auto to a country/region
  - `/` filters nodes by name, protocol, or country code; `y` copies the node's share link via OSC 52
- **`[4]` Subscriptions & Local Nodes**
  - `a` adds a remote subscription URL (v2ray/Shadowrocket, Clash YAML, sing-box JSON)
  - `n` pastes individual share links (`vless://`, `vmess://`, `ss://`, `hy2://`, `trojan://`, `tuic://`, `wireguard://`…) into **Local nodes** (`l` opens the individual local-node list)
  - `u` updates the selected subscription; `U` updates all; `f` / `x` set include/exclude regex filters; `i` edits auto-update interval

## 4. Server routing rules (`[5]`)

Rules are evaluated strictly top to bottom: **Custom rules (`CustomRule.list`) → External rule-sets → Built-in CN/Ad rules → Fallback**.

- **Presets (`1` / `2` / `3`)**:
  - **`[1]` Server & DevOps (Recommended)**: routes container registries (Docker Hub, `ghcr.io`, `quay.io`, `gcr.io`, `k8s.io`, `nvcr.io`), code hosts (GitHub, GitLab), AI/ML services (HuggingFace, OpenAI, Claude, Gemini, OpenRouter, Groq), language package indexes (Crates.io/Rustup, Go, PyPI, npm, Nix, Deno, Bun), Telegram, and `geosite-geolocation-!cn` through the proxy, while keeping `geosite-cn`/`geoip-cn` and unmatched server traffic **direct** (`final_direct = true`).
  - **`[2]` Recommended Daily**: AI, YouTube, Telegram, GitHub + ad blocking & China bypass, unmatched via proxy.
  - **`[3]` Minimal Bypass CN**: only `geosite-cn` & `geoip-cn` go direct; everything else goes via proxy.
- **Edit `CustomRule.list` in `$EDITOR` (`e`)**: suspends the TUI, opens `~/.config/boxpilot-tui/CustomRule.list` in `$VISUAL` / `$EDITOR` (or `vim` / `nvim` / `nano` / `vi`), and automatically reloads `sing-box` once you save and exit. Format: `TYPE,VALUE,TARGET` (e.g. `DOMAIN-SUFFIX,registry.example.com,proxy`).
- **External Rule-Sets (`a`)**: import `.srs`, `.json`, Clash `payload:` YAML, or ACL4SSR `.list` from a URL or local path; press `t` to cycle target (`proxy` / `direct` / `reject`).

## 5. Connecting applications on a headless server (`[6]`)

You have three ways to route server traffic through `boxpilot-tui` (and can combine them):

1. **Smart Shell Proxy (`proxy.sh`)** — best for CLI tools (`curl`, `wget`, `git`, `cargo`, `pip`, `apt`, `pkg`):
   - Enable **Smart Shell Proxy Auto-Injection** in `[6]`. It writes `~/.config/boxpilot-tui/proxy.sh` and sources it in `~/.bashrc`, `~/.zshrc`, and `~/.profile`.
   - New shells check whether `sing-box` is actually running before exporting `http_proxy` / `https_proxy` / `all_proxy` — **if `sing-box` is stopped, new shells stay clean and never fail with `Connection refused`**.
   - Inside any shell, run `proxy_on`, `proxy_off`, or `proxy_status` manually, or run `eval "$(bp env)"` / `eval "$(bp env --unset)"`.
   - Press `c` in the TUI to copy the `export` snippet straight to your local clipboard over SSH via **OSC 52**.
2. **Docker Daemon Proxy** — for `docker pull` / `docker build` without TUN:
   - Toggle **Docker Daemon Proxy** in `[6]`. It writes `/etc/systemd/system/docker.service.d/boxpilot-proxy.conf` and restarts/reloads `docker.service` so the Docker daemon pulls images through `127.0.0.1:7890` even in environments without `/dev/net/tun`.
3. **Global TUN Mode** — captures all system TCP/UDP traffic transparently:
   - Toggle **Global TUN** in `[6]`. On Linux, `boxpilot-tui` grants `cap_net_admin,cap_net_raw,cap_net_bind_service+eip` to the `sing-box` binary via `sudo` (falling back to `setuid` root if `setcap` is absent). On FreeBSD/OpenBSD, it configures `setuid` root (`chown 0:0 && chmod u+s`) via `sudo` or `doas`. Re-grant once after updating the `sing-box` binary.

## 6. CLI subcommands & scheduled updates

```sh
bp start                 # Start sing-box in the background
bp stop                  # Stop background sing-box
bp restart               # Validate config and restart sing-box
bp status                # Show service PID, mode, node, port, TUN/Shell/Docker status
bp mode rule             # Switch mode: rule | global | direct
bp update                # Refresh all enabled subscriptions & rule-sets (ideal for cron)
eval "$(bp env)"         # Export proxy variables in the current shell
eval "$(bp env --unset)" # Unset proxy variables in the current shell
bp reset                 # Stop sing-box and wipe all configuration files (`--all` also deletes core)
```

Because no `boxpilot-tui` daemon stays in RAM when the TUI is closed, you can schedule periodic background subscription refreshes with a standard `crontab -e` entry:

```cron
15 */6 * * * /usr/local/bin/boxpilot-tui update >/dev/null 2>&1
```

## 7. Data directory & portable mode

- **Default**: `$XDG_CONFIG_HOME/boxpilot-tui` (`~/.config/boxpilot-tui`) — completely isolated from desktop `~/.config/BoxPilot`.
- **Portable mode**: create a `data/` directory next to the `boxpilot-tui` binary.
- **Custom path**: pass `--data-dir /path/to/dir` or set `BOXPILOT_TUI_DATA_DIR=/path/to/dir`.
